//! Servidor TURN falso dos testes, no loopback, que retransmite de verdade.
//!
//! Confere o que um servidor de verdade confere (FINGERPRINT, USERNAME, REALM, NONCE e o
//! MESSAGE-INTEGRITY com a cópia dele da senha) e devolve ao teste um relatório do que viu. Um
//! assert que falhe dentro dele chega ao teste com a mensagem dele.
//!
//! Cada alocação ganha um socket de relay próprio no loopback, e o endereço dele é o
//! XOR-RELAYED-ADDRESS. O ChannelData do cliente sai cru pelo socket de relay para o par ligado ao
//! canal; um datagrama que chega ao socket de relay vindo desse par volta ao cliente como
//! ChannelData no mesmo canal. O que chega de outra origem é descartado, e nada é ecoado.
//!
//! Como um servidor de verdade, responde ao Binding sem credencial (o socket quente da partida
//! manda um a cada 15 s). Os contadores de [`Live`] valem enquanto o servidor roda, para o teste
//! ver o que já chegou sem parar o servidor.
//!
//! Também traz o dono de socket dos testes de caixa de entrada: uma task que é a única leitora do
//! socket do cliente e separa o STUN do servidor TURN do resto do tráfego.

use std::collections::HashMap;
use std::future::Future;
use std::io::ErrorKind;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use netplay_transport::stun::{
    decode_xor_address, encode_error_code, encode_xor_address, long_term_key, Class, Message,
    MessageBuilder, ATTR_ERROR_CODE, ATTR_MESSAGE_INTEGRITY, ATTR_NONCE, ATTR_REALM, ATTR_USERNAME,
    ATTR_XOR_MAPPED_ADDRESS, BINDING,
};
use netplay_transport::turn::{
    TurnClient, ALLOCATE, ATTR_CHANNEL_NUMBER, ATTR_LIFETIME, ATTR_REQUESTED_TRANSPORT,
    ATTR_XOR_PEER_ADDRESS, ATTR_XOR_RELAYED_ADDRESS, CHANNEL_BIND, CREATE_PERMISSION, REFRESH,
};
use tokio::net::UdpSocket;
use tokio::sync::{mpsc, oneshot};
use tokio::task::{JoinError, JoinHandle};

pub const USERNAME: &str = "jogador-de-teste";
pub const PASSWORD: &str = "senha-do-teste";
pub const REALM: &str = "reemu.test";
pub const GRANTED_LIFETIME: u32 = 600;

/// Capacidade da caixa de entrada do dono de socket dos testes, a mesma do levantamento.
const INBOX_CAPACITY: usize = 32;

/// Como o servidor falso se comporta.
#[derive(Clone, Copy)]
pub struct Options {
    /// Senha com que o servidor confere o MESSAGE-INTEGRITY.
    pub password: &'static str,
    /// Quantos pedidos autenticados recebem `438` com um nonce novo antes de o servidor aceitar.
    pub stale_nonces: u32,
    /// Tempo de vida, em segundos, que o `Allocate` e o `Refresh` concedem.
    pub lifetime: u32,
}

pub const HONEST: Options = Options {
    password: PASSWORD,
    stale_nonces: 0,
    lifetime: GRANTED_LIFETIME,
};

/// Contadores que o teste lê com o servidor rodando.
#[derive(Debug, Default)]
pub struct Live {
    /// Binding sem credencial respondidos.
    pub bindings: AtomicU32,
    /// `Refresh` aceitos.
    pub refreshes: AtomicU32,
    /// `ChannelBind` aceitos, por endereço do cliente.
    pub channel_binds: Mutex<HashMap<SocketAddr, u32>>,
}

impl Live {
    /// Quantos `ChannelBind` cada cliente fez até agora, sem ordem.
    pub fn channel_binds_per_client(&self) -> Vec<u32> {
        self.channel_binds
            .lock()
            .unwrap()
            .values()
            .copied()
            .collect()
    }
}

/// O que o servidor falso viu, entregue ao teste no fim.
#[derive(Debug, Default)]
pub struct Report {
    /// `Allocate` sem credencial respondidos com o desafio `401`.
    pub challenges: u32,
    /// Pedidos autenticados recusados com `401` (integridade errada).
    pub refusals: u32,
    /// Pedidos autenticados respondidos com `438`.
    pub stale: u32,
    pub allocations: u32,
    pub refreshes: u32,
    pub permissions: Vec<SocketAddr>,
    pub channels: Vec<(u16, SocketAddr)>,
    /// ChannelData do cliente cuja carga saiu crua pelo socket de relay para o par do canal.
    pub relayed_out: u32,
    /// Datagramas do par do canal que voltaram ao cliente como ChannelData.
    pub relayed_in: u32,
    /// Nonce de cada pedido autenticado, na ordem de chegada.
    pub nonces: Vec<String>,
    /// Respostas STUN mandadas (sem contar o ChannelData).
    pub stun_answers: u32,
}

/// Uma alocação: o socket de relay, o endereço dele e os canais ligados nela.
struct Allocation {
    relay: Arc<UdpSocket>,
    relayed: SocketAddr,
    /// Canais ligados, cada um ao seu par.
    channels: HashMap<u16, SocketAddr>,
    reader: JoinHandle<()>,
}

/// O que fazer com um datagrama vindo de um cliente.
enum Outcome {
    /// Resposta STUN para quem perguntou.
    Reply(Vec<u8>),
    /// Carga de um ChannelData, a sair pelo socket de relay para o par do canal.
    Forward {
        relay: Arc<UdpSocket>,
        peer: SocketAddr,
        payload: Vec<u8>,
    },
}

/// Datagrama que chegou a um socket de relay: (endereço de relay, origem, dados).
type Arrival = (SocketAddr, SocketAddr, Vec<u8>);

/// Estado do servidor falso entre um datagrama e outro.
pub struct FakeTurn {
    options: Options,
    nonce: String,
    generation: u32,
    stale_left: u32,
    /// Alocações por endereço do cliente.
    allocations: HashMap<SocketAddr, Allocation>,
    /// Por onde as tasks dos sockets de relay entregam o que recebem.
    arrivals: mpsc::UnboundedSender<Arrival>,
    report: Report,
    live: Arc<Live>,
}

impl FakeTurn {
    fn new(options: Options, arrivals: mpsc::UnboundedSender<Arrival>, live: Arc<Live>) -> Self {
        Self {
            options,
            nonce: "nonce-1".to_owned(),
            generation: 1,
            stale_left: options.stale_nonces,
            allocations: HashMap::new(),
            arrivals,
            report: Report::default(),
            live,
        }
    }

    /// Atende um datagrama de cliente: ChannelData vira carga para o par do canal, pedido STUN
    /// vira resposta.
    fn answer(&mut self, dados: &[u8], origem: SocketAddr) -> Outcome {
        if !TurnClient::is_stun(dados) {
            let (canal, carga) = TurnClient::unframe_channel_data(dados)
                .expect("datagrama nem STUN nem ChannelData");
            assert_eq!(
                dados.len() % 4,
                0,
                "ChannelData sem preenchimento até 4 bytes"
            );
            let alocacao = self
                .allocations
                .get(&origem)
                .expect("ChannelData de quem não tem alocação");
            let Some(par) = alocacao.channels.get(&canal).copied() else {
                panic!("ChannelData no canal {canal:#x}, que não passou por ChannelBind");
            };
            return Outcome::Forward {
                relay: Arc::clone(&alocacao.relay),
                peer: par,
                payload: carga.to_vec(),
            };
        }

        let pedido = Message::parse(dados).expect("pedido STUN malformado");
        assert_eq!(pedido.class, Class::Request);
        if pedido.method == BINDING {
            // O Binding não tem credencial nem FINGERPRINT: responde com o endereço de origem.
            self.live.bindings.fetch_add(1, Ordering::SeqCst);
            return Outcome::Reply(
                MessageBuilder::new(BINDING, Class::Success, pedido.txid)
                    .attribute(
                        ATTR_XOR_MAPPED_ADDRESS,
                        &encode_xor_address(origem, pedido.txid),
                    )
                    .fingerprint()
                    .build()
                    .unwrap(),
            );
        }
        assert!(pedido.fingerprint_matches(), "FINGERPRINT errado");
        if attribute(&pedido, ATTR_MESSAGE_INTEGRITY).is_none() {
            assert_eq!(
                pedido.method, ALLOCATE,
                "só o primeiro Allocate vem sem credencial"
            );
            assert_eq!(
                attribute(&pedido, ATTR_REQUESTED_TRANSPORT),
                Some(&[17u8, 0, 0, 0][..])
            );
            self.report.challenges += 1;
            return Outcome::Reply(self.error(&pedido, 401, "Unauthorized"));
        }

        assert_eq!(attribute(&pedido, ATTR_USERNAME), Some(USERNAME.as_bytes()));
        assert_eq!(attribute(&pedido, ATTR_REALM), Some(REALM.as_bytes()));
        let nonce = attribute(&pedido, ATTR_NONCE).expect("pedido autenticado sem NONCE");
        self.report
            .nonces
            .push(String::from_utf8(nonce.to_vec()).unwrap());
        if nonce != self.nonce.as_bytes() || self.stale_left > 0 {
            self.stale_left = self.stale_left.saturating_sub(1);
            self.generation += 1;
            self.nonce = format!("nonce-{}", self.generation);
            self.report.stale += 1;
            return Outcome::Reply(self.error(&pedido, 438, "Stale Nonce"));
        }
        let chave = long_term_key(
            USERNAME.as_bytes(),
            REALM.as_bytes(),
            self.options.password.as_bytes(),
        );
        if !pedido.integrity_matches(&chave) {
            self.report.refusals += 1;
            return Outcome::Reply(self.error(&pedido, 401, "Unauthorized"));
        }

        let txid = pedido.txid;
        let sucesso = MessageBuilder::new(pedido.method, Class::Success, txid);
        let sucesso = match pedido.method {
            ALLOCATE => {
                assert_eq!(
                    attribute(&pedido, ATTR_REQUESTED_TRANSPORT),
                    Some(&[17u8, 0, 0, 0][..])
                );
                assert!(
                    attribute(&pedido, ATTR_LIFETIME).is_some(),
                    "Allocate sem LIFETIME"
                );
                self.report.allocations += 1;
                let relayed = self.allocate(origem);
                sucesso
                    .attribute(ATTR_XOR_RELAYED_ADDRESS, &encode_xor_address(relayed, txid))
                    .attribute(ATTR_XOR_MAPPED_ADDRESS, &encode_xor_address(origem, txid))
                    .attribute(ATTR_LIFETIME, &self.options.lifetime.to_be_bytes())
            }
            REFRESH => {
                assert!(
                    attribute(&pedido, ATTR_LIFETIME).is_some(),
                    "Refresh sem LIFETIME"
                );
                self.report.refreshes += 1;
                self.live.refreshes.fetch_add(1, Ordering::SeqCst);
                sucesso.attribute(ATTR_LIFETIME, &self.options.lifetime.to_be_bytes())
            }
            CREATE_PERMISSION => {
                let par = peer_of(&pedido);
                self.report.permissions.push(par);
                sucesso
            }
            CHANNEL_BIND => {
                let numero = attribute(&pedido, ATTR_CHANNEL_NUMBER).expect("sem CHANNEL-NUMBER");
                assert_eq!(numero.len(), 4);
                assert_eq!(&numero[2..4], &[0, 0], "bytes reservados do CHANNEL-NUMBER");
                let canal = u16::from_be_bytes([numero[0], numero[1]]);
                let par = peer_of(&pedido);
                self.report.channels.push((canal, par));
                *self
                    .live
                    .channel_binds
                    .lock()
                    .unwrap()
                    .entry(origem)
                    .or_default() += 1;
                self.allocations
                    .get_mut(&origem)
                    .expect("ChannelBind de quem não tem alocação")
                    .channels
                    .insert(canal, par);
                sucesso
            }
            outro => panic!("método inesperado {outro:#x}"),
        };
        Outcome::Reply(
            sucesso
                .message_integrity(&chave)
                .fingerprint()
                .build()
                .unwrap(),
        )
    }

    /// O endereço de relay da alocação de `cliente`, criando o socket de relay na primeira vez.
    fn allocate(&mut self, cliente: SocketAddr) -> SocketAddr {
        if let Some(alocacao) = self.allocations.get(&cliente) {
            return alocacao.relayed;
        }
        let padrao = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        padrao.set_nonblocking(true).unwrap();
        let relay = Arc::new(UdpSocket::from_std(padrao).unwrap());
        let relayed = relay.local_addr().unwrap();
        let reader = tokio::spawn(read_relay(Arc::clone(&relay), self.arrivals.clone()));
        self.allocations.insert(
            cliente,
            Allocation {
                relay,
                relayed,
                channels: HashMap::new(),
                reader,
            },
        );
        relayed
    }

    /// Um datagrama que chegou ao socket de relay `relayed` vindo de `origem`: se `origem` é o par
    /// ligado ao canal, vira ChannelData para o cliente da alocação; senão é descartado.
    fn deliver(
        &mut self,
        relayed: SocketAddr,
        origem: SocketAddr,
        dados: &[u8],
    ) -> Option<(SocketAddr, Vec<u8>)> {
        let (cliente, alocacao) = self
            .allocations
            .iter()
            .find(|(_, alocacao)| alocacao.relayed == relayed)?;
        let canal = alocacao
            .channels
            .iter()
            .find(|(_, par)| **par == origem)
            .map(|(canal, _)| *canal)?;
        let cliente = *cliente;
        self.report.relayed_in += 1;
        Some((cliente, channel_data(canal, dados)))
    }

    /// Resposta de erro com REALM e o NONCE corrente, como o desafio de longo prazo pede.
    fn error(&self, pedido: &Message<'_>, code: u16, reason: &str) -> Vec<u8> {
        MessageBuilder::new(pedido.method, Class::Error, pedido.txid)
            .attribute(ATTR_ERROR_CODE, &encode_error_code(code, reason))
            .attribute(ATTR_REALM, REALM.as_bytes())
            .attribute(ATTR_NONCE, self.nonce.as_bytes())
            .fingerprint()
            .build()
            .unwrap()
    }

    /// Fecha os sockets de relay e devolve o relatório.
    fn finish(self) -> Report {
        for alocacao in self.allocations.values() {
            alocacao.reader.abort();
        }
        self.report
    }
}

fn attribute<'a>(mensagem: &Message<'a>, tipo: u16) -> Option<&'a [u8]> {
    mensagem.attribute(tipo).expect("atributo truncado")
}

fn peer_of(pedido: &Message<'_>) -> SocketAddr {
    let valor = attribute(pedido, ATTR_XOR_PEER_ADDRESS).expect("sem XOR-PEER-ADDRESS");
    decode_xor_address(valor, pedido.txid).expect("XOR-PEER-ADDRESS malformado")
}

/// ChannelData montado à mão: canal, tamanho, carga e preenchimento até múltiplo de 4.
fn channel_data(canal: u16, carga: &[u8]) -> Vec<u8> {
    let tamanho = u16::try_from(carga.len()).expect("carga acima de 64 KiB");
    let mut quadro = Vec::with_capacity(carga.len() + 8);
    quadro.extend_from_slice(&canal.to_be_bytes());
    quadro.extend_from_slice(&tamanho.to_be_bytes());
    quadro.extend_from_slice(carga);
    quadro.resize(quadro.len().next_multiple_of(4), 0);
    quadro
}

/// Lê um socket de relay e entrega cada datagrama ao laço do servidor.
async fn read_relay(relay: Arc<UdpSocket>, chegadas: mpsc::UnboundedSender<Arrival>) {
    let relayed = relay.local_addr().unwrap();
    let mut buf = [0u8; 1500];
    loop {
        let (n, origem) = match relay.recv_from(&mut buf).await {
            Ok(chegada) => chegada,
            Err(erro) if erro.kind() == ErrorKind::ConnectionReset => continue,
            Err(erro) => panic!("recv do socket de relay: {erro}"),
        };
        if chegadas.send((relayed, origem, buf[..n].to_vec())).is_err() {
            return;
        }
    }
}

/// Laço do servidor falso: atende até o teste mandar parar.
pub async fn serve(socket: UdpSocket, options: Options, parar: oneshot::Receiver<()>) -> Report {
    serve_live(socket, options, Arc::default(), parar).await
}

/// Como [`serve`], contando em `live` o que chega enquanto roda.
pub async fn serve_live(
    socket: UdpSocket,
    options: Options,
    live: Arc<Live>,
    mut parar: oneshot::Receiver<()>,
) -> Report {
    let (avisos, mut chegadas) = mpsc::unbounded_channel();
    let mut estado = FakeTurn::new(options, avisos, live);
    let mut buf = [0u8; 1500];
    loop {
        tokio::select! {
            _ = &mut parar => return estado.finish(),
            recebido = socket.recv_from(&mut buf) => {
                let (n, origem) = match recebido {
                    Ok(chegada) => chegada,
                    // ChannelData entregue a um cliente que já fechou o socket volta como ICMP:
                    // no Windows, o recv_from seguinte devolve ConnectionReset.
                    Err(erro) if erro.kind() == ErrorKind::ConnectionReset => continue,
                    Err(erro) => panic!("recv do servidor falso: {erro}"),
                };
                match estado.answer(&buf[..n], origem) {
                    Outcome::Reply(resposta) => {
                        estado.report.stun_answers += 1;
                        socket.send_to(&resposta, origem).await.unwrap();
                    }
                    Outcome::Forward { relay, peer, payload } => {
                        relay.send_to(&payload, peer).await.unwrap();
                        estado.report.relayed_out += 1;
                    }
                }
            }
            Some((relayed, origem, dados)) = chegadas.recv() => {
                if let Some((cliente, quadro)) = estado.deliver(relayed, origem, &dados) {
                    socket.send_to(&quadro, cliente).await.unwrap();
                }
            }
        }
    }
}

/// Repassa ao teste a falha da task do servidor falso, com a mensagem original do panic.
fn propagate(erro: JoinError) -> ! {
    if erro.is_panic() {
        std::panic::resume_unwind(erro.into_panic());
    }
    panic!("tarefa do servidor falso: {erro}");
}

/// Sobe o servidor falso, roda o cenário do cliente e devolve a saída dele junto com o relatório.
/// Se o servidor falhar no meio, a falha dele interrompe o cenário e chega ao teste.
pub async fn with_fake_turn<T, C>(
    options: Options,
    cenario: impl FnOnce(SocketAddr) -> C,
) -> (T, Report)
where
    C: Future<Output = T>,
{
    let socket = UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let endereco = socket.local_addr().unwrap();
    let (parar, sinal) = oneshot::channel();
    let mut tarefa = tokio::spawn(serve(socket, options, sinal));
    let saida = tokio::select! {
        saida = cenario(endereco) => saida,
        fim = &mut tarefa => match fim {
            Ok(_) => panic!("o servidor falso parou sem ser mandado"),
            Err(erro) => propagate(erro),
        },
    };
    let _ = parar.send(());
    let relatorio = match tarefa.await {
        Ok(relatorio) => relatorio,
        Err(erro) => propagate(erro),
    };
    (saida, relatorio)
}

pub async fn client_socket() -> Arc<UdpSocket> {
    Arc::new(UdpSocket::bind("127.0.0.1:0").await.unwrap())
}

/// Datagramas que o dono do socket não entrega à caixa de entrada, com a origem de cada um.
pub type Others = mpsc::UnboundedReceiver<(SocketAddr, Vec<u8>)>;

/// Faz o papel do dono do socket da partida: é o único leitor de `socket`, põe na caixa de entrada
/// o STUN que vem de `servidor` e manda todo o resto para `Others`. Segue o contrato do dono:
/// `try_send` numa caixa limitada, que descarta quando está cheia, e a caixa fechada não para a
/// leitura. O contador diz quantos datagramas foram para a caixa: se for igual ao número de
/// respostas que o servidor mandou, nenhuma resposta foi lida do socket por outra pessoa.
pub fn spawn_socket_owner(
    socket: Arc<UdpSocket>,
    servidor: SocketAddr,
) -> (mpsc::Receiver<Vec<u8>>, Others, Arc<AtomicU32>) {
    let (caixa, entrada) = mpsc::channel(INBOX_CAPACITY);
    let (outros, saida) = mpsc::unbounded_channel();
    let encaminhados = Arc::new(AtomicU32::new(0));
    let contador = Arc::clone(&encaminhados);
    tokio::spawn(async move {
        let mut buf = [0u8; 1500];
        loop {
            let (n, origem) = socket
                .recv_from(&mut buf)
                .await
                .expect("recv do dono do socket");
            let dados = buf[..n].to_vec();
            if origem == servidor && TurnClient::is_stun(&dados) {
                contador.fetch_add(1, Ordering::SeqCst);
                let _ = caixa.try_send(dados);
            } else {
                let _ = outros.send((origem, dados));
            }
        }
    });
    (entrada, saida, encaminhados)
}

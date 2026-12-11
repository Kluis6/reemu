//! TURN sobre UDP (RFC 8656), só o subconjunto que o netplay usa: Allocate, Refresh,
//! CreatePermission, ChannelBind e ChannelData, com a autenticação de longo prazo da RFC 8489
//! (seção 9.2).
//!
//! O cliente envia pelo socket da partida e recebe ou do próprio socket, quando é o único leitor
//! dele, ou de uma caixa de entrada que o dono do socket alimenta. Cada pedido é uma transação
//! STUN com reenvio a cada 500 ms, o mesmo laço do Binding. Quem usa o cliente agenda o `Refresh`
//! na metade do tempo de vida da alocação. SASLprep fica de fora: as credenciais TURN são ASCII.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::time::Instant;

use crate::stun::{
    decode_error_code, decode_xor_address, encode_xor_address, exchange, has_stun_header,
    long_term_key, new_transaction_id, Class, Inbound, Message, MessageBuilder, StunError,
    TransactionId, ATTR_ERROR_CODE, ATTR_NONCE, ATTR_REALM, ATTR_USERNAME,
};

/// Método Allocate.
pub const ALLOCATE: u16 = 0x003;
/// Método Refresh.
pub const REFRESH: u16 = 0x004;
/// Método CreatePermission.
pub const CREATE_PERMISSION: u16 = 0x008;
/// Método ChannelBind.
pub const CHANNEL_BIND: u16 = 0x009;

/// Atributo CHANNEL-NUMBER: o canal em 16 bits e dois bytes reservados.
pub const ATTR_CHANNEL_NUMBER: u16 = 0x000C;
/// Atributo LIFETIME: segundos em 32 bits.
pub const ATTR_LIFETIME: u16 = 0x000D;
/// Atributo XOR-PEER-ADDRESS.
pub const ATTR_XOR_PEER_ADDRESS: u16 = 0x0012;
/// Atributo XOR-RELAYED-ADDRESS.
pub const ATTR_XOR_RELAYED_ADDRESS: u16 = 0x0016;
/// Atributo REQUESTED-TRANSPORT: o protocolo e três bytes reservados.
pub const ATTR_REQUESTED_TRANSPORT: u16 = 0x0019;

/// REQUESTED-TRANSPORT com o protocolo 17 (UDP).
const TRANSPORT_UDP: [u8; 4] = [17, 0, 0, 0];
/// Tempo de vida pedido no Allocate e em cada Refresh: os 10 minutos padrão da RFC 8656.
const REQUESTED_LIFETIME: u32 = 600;
/// O único canal que o cliente liga: a partida tem um par só.
const CHANNEL: u16 = 0x4000;
const CHANNEL_DATA_HEADER: usize = 4;
const UNAUTHORIZED: u16 = 401;
const STALE_NONCE: u16 = 438;

/// Falhas do cliente TURN.
#[derive(Debug, thiserror::Error)]
pub enum TurnError {
    /// O primeiro Allocate não voltou com o desafio `401` com REALM e NONCE.
    #[error("401 sem realm/nonce")]
    NoChallenge,
    /// Resposta de erro do servidor (um `438` só chega aqui depois da única repetição).
    #[error("erro {code}: {reason}")]
    Server { code: u16, reason: String },
    #[error("resposta malformada")]
    Malformed,
    #[error("tempo esgotado")]
    Timeout,
    #[error("io: {0}")]
    Io(String),
    /// Canal fora da faixa que a RFC 8656 reserva ao ChannelBind, sem pedido ao servidor.
    #[error("canal {0:#x} fora da faixa 0x4000 a 0x7FFF")]
    InvalidChannel(u16),
}

impl From<StunError> for TurnError {
    fn from(erro: StunError) -> Self {
        match erro {
            StunError::Timeout => TurnError::Timeout,
            StunError::Io(texto) => TurnError::Io(texto),
            StunError::Malformed | StunError::WrongTransaction | StunError::NoMappedAddress => {
                TurnError::Malformed
            }
        }
    }
}

/// Alocação concedida: o endereço de relay que o par vê e quanto tempo ela vive sem `Refresh`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Allocation {
    pub relayed: SocketAddr,
    pub lifetime: Duration,
}

/// Cliente de uma alocação TURN.
///
/// O envio é sempre direto pelo socket partilhado. A recepção tem dois modos:
///
/// - Criado por [`TurnClient::allocate`], o cliente lê o próprio socket e descarta tudo o que não
///   for a resposta que espera. Só serve quando ele é o único leitor do socket.
/// - Criado por [`TurnClient::allocate_with_inbox`], o cliente nunca lê o socket: `refresh`,
///   `create_permission` e `channel_bind` esperam a resposta na caixa de entrada.
///
/// Contrato do dono do socket no segundo modo: ele é o único leitor e põe na caixa de entrada todo
/// datagrama que passa em [`TurnClient::is_stun`] e veio do endereço do servidor TURN. O
/// ChannelData do servidor é dele, para abrir com [`TurnClient::unframe_channel_data`], e o resto
/// também (sondas, QUIC). Na caixa, uma mensagem que não é a resposta esperada (outro txid, outro
/// método ou classe) é descartada pela transação.
///
/// O dono separa por endereço de ORIGEM (servidor TURN ou par), nunca pelo primeiro byte: um
/// pacote QUIC de cabeçalho curto começa com `0b01xxxxxx`, a mesma faixa `0x40` a `0x7F` do
/// ChannelData.
pub struct TurnClient {
    socket: Arc<UdpSocket>,
    /// Caixa de entrada das respostas; `None` quando o cliente lê o próprio socket.
    inbox: Option<mpsc::Receiver<Vec<u8>>>,
    server: SocketAddr,
    username: String,
    password: String,
    realm: Vec<u8>,
    nonce: Vec<u8>,
    channel: Option<u16>,
    /// Prazo de cada transação depois da alocação: o mesmo dado ao `allocate`.
    timeout: Duration,
}

/// Pedido autenticado, com o que cada método leva além das credenciais.
#[derive(Debug, Clone, Copy)]
enum Request {
    Allocate,
    Refresh,
    CreatePermission(SocketAddr),
    ChannelBind(u16, SocketAddr),
}

impl Request {
    fn method(self) -> u16 {
        match self {
            Request::Allocate => ALLOCATE,
            Request::Refresh => REFRESH,
            Request::CreatePermission(_) => CREATE_PERMISSION,
            Request::ChannelBind(..) => CHANNEL_BIND,
        }
    }

    /// Os atributos próprios do método; recodificados a cada tentativa porque o XOR do endereço
    /// do par depende do transaction id.
    fn attributes(self, pedido: MessageBuilder, txid: TransactionId) -> MessageBuilder {
        let lifetime = REQUESTED_LIFETIME.to_be_bytes();
        match self {
            Request::Allocate => pedido
                .attribute(ATTR_REQUESTED_TRANSPORT, &TRANSPORT_UDP)
                .attribute(ATTR_LIFETIME, &lifetime),
            Request::Refresh => pedido.attribute(ATTR_LIFETIME, &lifetime),
            Request::CreatePermission(par) => {
                pedido.attribute(ATTR_XOR_PEER_ADDRESS, &encode_xor_address(par, txid))
            }
            Request::ChannelBind(canal, par) => {
                let [alto, baixo] = canal.to_be_bytes();
                pedido
                    .attribute(ATTR_CHANNEL_NUMBER, &[alto, baixo, 0, 0])
                    .attribute(ATTR_XOR_PEER_ADDRESS, &encode_xor_address(par, txid))
            }
        }
    }
}

impl TurnClient {
    /// Aloca um relay UDP em `server`, lendo as respostas do próprio socket.
    ///
    /// Só serve quando o cliente é o único leitor do socket: o que chegar de outra origem é
    /// descartado. Com outro leitor no mesmo socket, use [`TurnClient::allocate_with_inbox`].
    ///
    /// O primeiro Allocate vai sem credencial e volta com o desafio `401` (REALM e NONCE); o
    /// segundo leva USERNAME, REALM, NONCE, REQUESTED-TRANSPORT, LIFETIME, MESSAGE-INTEGRITY e
    /// FINGERPRINT. Um `438` (nonce vencido) troca o nonce e repete uma vez. `timeout` vale para a
    /// alocação inteira e, depois, para cada transação seguinte.
    pub async fn allocate(
        socket: Arc<UdpSocket>,
        server: SocketAddr,
        username: &str,
        password: &str,
        timeout: Duration,
    ) -> Result<(Self, Allocation), TurnError> {
        Self::allocate_from(socket, None, server, username, password, timeout).await
    }

    /// Como [`TurnClient::allocate`], mas as respostas chegam por `inbox`, e o cliente nunca lê o
    /// socket, nem nesta alocação nem nas transações seguintes. O dono do socket cumpre o contrato
    /// descrito em [`TurnClient`]. A caixa fechada encerra a transação com `Io`.
    pub async fn allocate_with_inbox(
        socket: Arc<UdpSocket>,
        inbox: mpsc::Receiver<Vec<u8>>,
        server: SocketAddr,
        username: &str,
        password: &str,
        timeout: Duration,
    ) -> Result<(Self, Allocation), TurnError> {
        Self::allocate_from(socket, Some(inbox), server, username, password, timeout).await
    }

    async fn allocate_from(
        socket: Arc<UdpSocket>,
        mut inbox: Option<mpsc::Receiver<Vec<u8>>>,
        server: SocketAddr,
        username: &str,
        password: &str,
        timeout: Duration,
    ) -> Result<(Self, Allocation), TurnError> {
        let prazo = Instant::now() + timeout;
        let txid = new_transaction_id()?;
        let pedido = MessageBuilder::new(ALLOCATE, Class::Request, txid)
            .attribute(ATTR_REQUESTED_TRANSPORT, &TRANSPORT_UDP)
            .fingerprint()
            .build()
            .ok_or_else(too_long)?;
        let entrada = inbound(&mut inbox);
        let resposta = transact(&socket, entrada, server, &pedido, txid, ALLOCATE, prazo).await?;
        let (realm, nonce) = challenge(&Message::parse(&resposta)?)?;

        let mut cliente = Self {
            socket,
            inbox,
            server,
            username: username.to_owned(),
            password: password.to_owned(),
            realm,
            nonce,
            channel: None,
            timeout,
        };
        let resposta = cliente.authenticated(Request::Allocate, prazo).await?;
        let sucesso = Message::parse(&resposta)?;
        let relayed = sucesso
            .attribute(ATTR_XOR_RELAYED_ADDRESS)?
            .ok_or(TurnError::Malformed)?;
        let relayed = decode_xor_address(relayed, sucesso.txid)?;
        let lifetime = lifetime_of(&sucesso)?;
        Ok((cliente, Allocation { relayed, lifetime }))
    }

    /// Abre a permissão para o IP de `peer` (a porta não conta). Dura 5 minutos no servidor.
    pub async fn create_permission(&mut self, peer: SocketAddr) -> Result<(), TurnError> {
        let prazo = Instant::now() + self.timeout;
        self.authenticated(Request::CreatePermission(peer), prazo)
            .await?;
        Ok(())
    }

    /// Liga o canal `0x4000` a `peer`, o que também abre a permissão. Chamar de novo com o mesmo
    /// par renova a ligação, que dura 10 minutos no servidor.
    pub async fn channel_bind(&mut self, peer: SocketAddr) -> Result<u16, TurnError> {
        let prazo = Instant::now() + self.timeout;
        let canal = self.channel.unwrap_or(CHANNEL);
        self.authenticated(Request::ChannelBind(canal, peer), prazo)
            .await?;
        self.channel = Some(canal);
        Ok(canal)
    }

    /// Liga `channel` a `peer` na mesma alocação, o que também abre a permissão, para ter vários
    /// pares ao mesmo tempo. Chamar de novo com o mesmo par renova a ligação. Não toca no canal de
    /// [`TurnClient::channel_bind`]. Um canal fora de `0x4000..=0x7FFF` volta como
    /// [`TurnError::InvalidChannel`] sem mandar nada ao servidor.
    pub async fn channel_bind_on(
        &mut self,
        peer: SocketAddr,
        channel: u16,
    ) -> Result<(), TurnError> {
        if !(0x4000..=0x7FFF).contains(&channel) {
            return Err(TurnError::InvalidChannel(channel));
        }
        let prazo = Instant::now() + self.timeout;
        self.authenticated(Request::ChannelBind(channel, peer), prazo)
            .await?;
        Ok(())
    }

    /// Renova a alocação pedindo de novo 10 minutos; devolve o tempo de vida concedido.
    pub async fn refresh(&mut self) -> Result<Duration, TurnError> {
        let prazo = Instant::now() + self.timeout;
        let resposta = self.authenticated(Request::Refresh, prazo).await?;
        lifetime_of(&Message::parse(&resposta)?)
    }

    /// O canal ligado por [`TurnClient::channel_bind`], ou `None` antes da primeira ligação.
    pub fn channel(&self) -> Option<u16> {
        self.channel
    }

    /// Enquadra `payload` em ChannelData no canal ligado, por
    /// [`TurnClient::frame_channel_data_for`]. Sem canal ligado, `out` fica vazio.
    pub fn frame_channel_data(&self, payload: &[u8], out: &mut Vec<u8>) {
        match self.channel {
            Some(canal) => Self::frame_channel_data_for(canal, payload, out),
            None => out.clear(),
        }
    }

    /// Enquadra `payload` em ChannelData no `channel` dado, sem precisar do cliente: canal,
    /// tamanho, carga e preenchimento até múltiplo de 4. `out` é limpo antes; com carga acima de
    /// 65535 bytes (o campo de tamanho tem 16 bits) fica vazio. É o envio do socket de relay da
    /// partida, que guarda o número do canal e deixa o cliente com a task do `Refresh`.
    pub fn frame_channel_data_for(channel: u16, payload: &[u8], out: &mut Vec<u8>) {
        out.clear();
        let Ok(tamanho) = u16::try_from(payload.len()) else {
            return;
        };
        out.extend_from_slice(&channel.to_be_bytes());
        out.extend_from_slice(&tamanho.to_be_bytes());
        out.extend_from_slice(payload);
        out.resize(out.len() + (4 - payload.len() % 4) % 4, 0);
    }

    /// Lê um ChannelData: canal entre `0x4000` e `0x7FFF` e a carga do tamanho declarado (o
    /// preenchimento, se vier, é ignorado). `None` se não for um.
    pub fn unframe_channel_data(bytes: &[u8]) -> Option<(u16, &[u8])> {
        let cabecalho = bytes.get(..CHANNEL_DATA_HEADER)?;
        let canal = u16::from_be_bytes([cabecalho[0], cabecalho[1]]);
        if !(0x4000..=0x7FFF).contains(&canal) {
            return None;
        }
        let tamanho = usize::from(u16::from_be_bytes([cabecalho[2], cabecalho[3]]));
        let carga = bytes.get(CHANNEL_DATA_HEADER..CHANNEL_DATA_HEADER + tamanho)?;
        Some((canal, carga))
    }

    /// Diz se o datagrama é STUN: cabeçalho inteiro, dois bits altos em zero e o cookie. Um
    /// ChannelData começa com `0x40` a `0x7F`, então os dois nunca se confundem.
    pub fn is_stun(bytes: &[u8]) -> bool {
        has_stun_header(bytes)
    }

    /// Faz um pedido autenticado e devolve a resposta de sucesso. Num `438` adota o NONCE (e o
    /// REALM, se vier) da resposta e repete uma vez; qualquer outro erro sai como `Server`.
    async fn authenticated(
        &mut self,
        pedido: Request,
        prazo: Instant,
    ) -> Result<Vec<u8>, TurnError> {
        let mut repetiu = false;
        loop {
            let txid = new_transaction_id()?;
            let bytes = self.encode(pedido, txid)?;
            let resposta = transact(
                &self.socket,
                inbound(&mut self.inbox),
                self.server,
                &bytes,
                txid,
                pedido.method(),
                prazo,
            )
            .await?;
            let mensagem = Message::parse(&resposta)?;
            if mensagem.class == Class::Success {
                return Ok(resposta);
            }
            let (code, reason) = error_of(&mensagem)?;
            match mensagem.attribute(ATTR_NONCE)? {
                Some(nonce) if code == STALE_NONCE && !repetiu => {
                    self.nonce = nonce.to_vec();
                    if let Some(realm) = mensagem.attribute(ATTR_REALM)? {
                        self.realm = realm.to_vec();
                    }
                    repetiu = true;
                }
                _ => return Err(TurnError::Server { code, reason }),
            }
        }
    }

    /// Monta o pedido com as credenciais, MESSAGE-INTEGRITY e FINGERPRINT.
    fn encode(&self, pedido: Request, txid: TransactionId) -> Result<Vec<u8>, TurnError> {
        let chave = long_term_key(
            self.username.as_bytes(),
            &self.realm,
            self.password.as_bytes(),
        );
        let base = MessageBuilder::new(pedido.method(), Class::Request, txid)
            .attribute(ATTR_USERNAME, self.username.as_bytes())
            .attribute(ATTR_REALM, &self.realm)
            .attribute(ATTR_NONCE, &self.nonce);
        pedido
            .attributes(base, txid)
            .message_integrity(&chave)
            .fingerprint()
            .build()
            .ok_or_else(too_long)
    }
}

/// A fonte das respostas: a caixa de entrada, se houver, ou o próprio socket.
fn inbound(inbox: &mut Option<mpsc::Receiver<Vec<u8>>>) -> Inbound<'_> {
    match inbox {
        Some(caixa) => Inbound::Inbox(caixa),
        None => Inbound::Socket,
    }
}

/// Uma transação: devolve a cópia da primeira resposta (sucesso ou erro) de `method` com `txid`.
async fn transact(
    socket: &UdpSocket,
    entrada: Inbound<'_>,
    server: SocketAddr,
    pedido: &[u8],
    txid: TransactionId,
    method: u16,
    prazo: Instant,
) -> Result<Vec<u8>, TurnError> {
    let resposta = exchange(socket, entrada, server, pedido, prazo, |bytes| {
        let mensagem = Message::parse(bytes).ok()?;
        let e_resposta = matches!(mensagem.class, Class::Success | Class::Error);
        (e_resposta && mensagem.txid == txid && mensagem.method == method).then(|| bytes.to_vec())
    })
    .await?;
    Ok(resposta)
}

/// Lê o desafio da primeira resposta: um `401` com REALM e NONCE. Um sucesso sem credencial
/// também é `NoChallenge`: sem realm e nonce não há como autenticar o que vem depois.
fn challenge(resposta: &Message<'_>) -> Result<(Vec<u8>, Vec<u8>), TurnError> {
    if resposta.class != Class::Error {
        return Err(TurnError::NoChallenge);
    }
    let (code, reason) = error_of(resposta)?;
    if code != UNAUTHORIZED {
        return Err(TurnError::Server { code, reason });
    }
    match (
        resposta.attribute(ATTR_REALM)?,
        resposta.attribute(ATTR_NONCE)?,
    ) {
        (Some(realm), Some(nonce)) => Ok((realm.to_vec(), nonce.to_vec())),
        _ => Err(TurnError::NoChallenge),
    }
}

/// O ERROR-CODE de uma resposta de erro, que é obrigatório nela.
fn error_of(resposta: &Message<'_>) -> Result<(u16, String), TurnError> {
    let valor = resposta
        .attribute(ATTR_ERROR_CODE)?
        .ok_or(TurnError::Malformed)?;
    Ok(decode_error_code(valor)?)
}

/// O LIFETIME de uma resposta de sucesso, que é obrigatório nela.
fn lifetime_of(resposta: &Message<'_>) -> Result<Duration, TurnError> {
    let valor = resposta
        .attribute(ATTR_LIFETIME)?
        .ok_or(TurnError::Malformed)?;
    let segundos = <[u8; 4]>::try_from(valor).map_err(|_| TurnError::Malformed)?;
    Ok(Duration::from_secs(u64::from(u32::from_be_bytes(segundos))))
}

/// Um pedido cujo tamanho não cabe em 16 bits também não caberia num datagrama UDP.
fn too_long() -> TurnError {
    TurnError::Io("pedido STUN maior que o máximo de uma mensagem".to_owned())
}

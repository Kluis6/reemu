//! Link de loopback: um `UdpSocket` só, sem cifra, para os testes de dois
//! filhos e para o modo de desenvolvimento no loopback de um PC. Os links de
//! rede local e de internet chegam no PR 4.
//!
//! Cada pacote começa por um byte de tipo; inteiros em little-endian:
//!
//! ```text
//! 0x00  datagrama           [0x00][carga]
//! 0x01  pedaço de controle  [0x01][u32 seq][u16 índice][u16 total][até 1.200 B]
//! 0x02  ack                 [0x02][u32 seq]
//! ```
//!
//! O controle usa um ARQ parar-e-esperar com janela 1. Cada mensagem ganha um
//! `seq` (de 0 em diante, com volta) e é cortada em pedaços de 1.200 B, o
//! último com o resto (o UDP não leva mais que ~65 KB num datagrama); todos os
//! pedaços saem de uma vez e a mensagem fica guardada, reenviada inteira a
//! cada [`ARQ_RESEND`] até chegar o ack do seu `seq`; só então sai a próxima.
//! Cada pedaço é montado na hora de sair, de um buffer só, sem uma segunda
//! cópia da mensagem. A cada reenvio a ordem dos pedaços gira uma posição,
//! para que uma perda periódica não acerte sempre o mesmo pedaço. O receptor
//! junta os pedaços do `seq` esperado, entrega a mensagem quando o último
//! chega e manda o ack; um pedaço de mensagem já entregue ganha o ack de novo
//! (o primeiro pode ter se perdido) e é descartado. Carga acima de
//! [`MAX_CONTROL_BYTES`] vira [`LinkError::Oversize`] em `Link::errors` e não
//! chega ao socket; do outro lado, o pedaço que passaria do teto (pelo total
//! declarado ou pela posição dele) é recusado antes de guardar qualquer byte.
//! Pacote malformado ou truncado é registrado em `debug` e ignorado: nunca
//! derruba uma thread.
//!
//! Duas threads por link. `netplay-link-recv` lê o socket, com tempo limite de
//! leitura para enxergar o fim, entrega o que chega e responde os acks.
//! `netplay-link-send` drena `dgram_tx` e `ctrl_tx` e cuida do reenvio; como o
//! `std::sync::mpsc` não tem `select`, ela espera o próximo datagrama por no
//! máximo `POLL` (5 ms) e olha o controle e os acks entre uma espera e outra.
//!
//! O link acaba no `stop` ou quando o dono solta um dos `Sender` de saída
//! (soltar o `Link` solta os dois). No `stop` e com o `dgram_tx` solto, o
//! controle que já estava na fila ainda sai e espera o ack por até
//! `CLOSE_LINGER` (500 ms), contados de quando o envio vê o pedido, mesmo no
//! meio de uma transmissão: o pedaço seguinte já não sai depois do prazo. A
//! leitura segue viva para receber os acks: o `Bye` do motor é a última
//! mensagem antes do fim. Com só o `ctrl_tx` solto, o link acaba quando o
//! controle que faltava tiver ack. Datagramas param na hora.
//!
//! O socket fica conectado ao par (`UdpSocket::connect`), e o sistema descarta
//! o que vier de outro endereço.
//!
//! Duas falhas injetáveis, só para teste (`BoundLoopback::connect`): perder um
//! pacote de saída a cada n, e um interruptor que, ligado, corta o link nas
//! duas direções, como uma rede que caiu.

use crate::{Link, LinkError, MAX_CONTROL_BYTES};
use std::io::ErrorKind;
use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

/// Intervalo de reenvio de uma mensagem de controle ainda sem ack.
pub const ARQ_RESEND: Duration = Duration::from_millis(100);

/// Maior espera da thread de envio por um datagrama antes de olhar o controle,
/// os acks e o `stop` de novo.
const POLL: Duration = Duration::from_millis(5);

/// Prazo para o controle já enfileirado sair e ter ack depois do `stop`.
const CLOSE_LINGER: Duration = Duration::from_millis(500);

/// Tempo limite de leitura do socket: o fim do envio leva no máximo isso
/// para ser visto pela thread de leitura.
const READ_TIMEOUT: Duration = Duration::from_millis(50);

/// Carga de um pedaço de controle.
const CHUNK_BYTES: usize = 1200;

/// Pedaços de uma mensagem de [`MAX_CONTROL_BYTES`].
const MAX_CHUNKS: usize = MAX_CONTROL_BYTES.div_ceil(CHUNK_BYTES);
const _: () = assert!(
    MAX_CHUNKS <= u16::MAX as usize,
    "o total de pedaços cabe no u16"
);

/// Maior datagrama UDP com folga; nada que chega passa disso.
const RECV_BUFFER: usize = 65_536;

const TYPE_DGRAM: u8 = 0x00;
const TYPE_CHUNK: u8 = 0x01;
const TYPE_ACK: u8 = 0x02;

/// Abre o socket do link.
pub struct LoopbackLink;

impl LoopbackLink {
    /// Abre um `UdpSocket` em `127.0.0.1:0` (ou no `bind` dado) e devolve o
    /// endereço para o código de conexão.
    pub fn bind(bind: SocketAddr) -> Result<(BoundLoopback, SocketAddr), LinkError> {
        let socket = UdpSocket::bind(bind)?;
        let addr = socket.local_addr()?;
        Ok((BoundLoopback { socket }, addr))
    }
}

/// Socket aberto, ainda sem par.
pub struct BoundLoopback {
    socket: UdpSocket,
}

impl BoundLoopback {
    /// Conecta ao par e sobe as duas threads (leitura e reenvio do ARQ). Os
    /// dois últimos parâmetros são só de teste (`None` fora deles):
    /// - `drop_every`: `Some(n)` descarta o n-ésimo pacote de saída, o
    ///   2n-ésimo e assim por diante, sejam datagramas, pedaços ou acks
    ///   (`Some(0)` não descarta nada).
    /// - `drop_switch`: enquanto ligado, o link descarta tudo o que chega e
    ///   tudo o que sairia, nas duas direções; para o par, a rede caiu. Quem
    ///   chama guarda um clone do `Arc` e liga quando quiser (o filho liga
    ///   depois do frame de `REEMU_NETPLAY_TEST_DROP_AFTER`), e não desliga. O
    ///   `stop` continua no prazo: o controle na fila nunca terá ack, e o
    ///   fecho espera só os 500 ms.
    pub fn connect(
        self,
        peer: SocketAddr,
        drop_every: Option<u32>,
        drop_switch: Option<Arc<AtomicBool>>,
    ) -> Result<Link, LinkError> {
        self.socket.connect(peer)?;
        self.socket.set_read_timeout(Some(READ_TIMEOUT))?;
        let wire = Arc::new(Wire {
            socket: self.socket,
            drop_every,
            sent: AtomicU32::new(0),
            cut: drop_switch,
        });
        let closing = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let (dgram_tx, dgram_out) = mpsc::channel();
        let (ctrl_tx, ctrl_out) = mpsc::channel();
        let (dgram_in, dgram_rx) = mpsc::channel();
        let (ctrl_in, ctrl_rx) = mpsc::channel();
        let (acks_in, acks_out) = mpsc::channel();
        let (errors_in, errors) = mpsc::channel();

        let reader = RecvLoop {
            wire: Arc::clone(&wire),
            closing: Arc::clone(&closing),
            done: Arc::clone(&done),
            dgram_in,
            ctrl_in,
            acks: acks_in,
            errors: errors_in.clone(),
        };
        let reader = thread::Builder::new()
            .name("netplay-link-recv".into())
            .spawn(move || reader.run())?;
        let sender = SendLoop {
            wire,
            closing: Arc::clone(&closing),
            done: Arc::clone(&done),
            dgram_out,
            ctrl_out,
            acks: acks_out,
            errors: errors_in,
        };
        let sender = match thread::Builder::new()
            .name("netplay-link-send".into())
            .spawn(move || sender.run())
        {
            Ok(handle) => handle,
            Err(e) => {
                done.store(true, Ordering::Release);
                let _ = reader.join();
                return Err(e.into());
            }
        };

        Ok(Link {
            dgram_tx,
            dgram_rx,
            ctrl_tx,
            ctrl_rx,
            errors,
            stop: Box::new(move || {
                closing.store(true, Ordering::Release);
                let _ = sender.join();
                // O envio marca `done` ao sair; marcar aqui cobre um pânico dele.
                done.store(true, Ordering::Release);
                let _ = reader.join();
            }),
        })
    }
}

/// O socket e as falhas injetadas, compartilhados pelas duas threads.
struct Wire {
    socket: UdpSocket,
    drop_every: Option<u32>,
    /// Pacotes de saída até aqui, descartados inclusive.
    sent: AtomicU32,
    /// Interruptor de teste (`drop_switch` do `connect`): ligado, nada sai nem
    /// entra.
    cut: Option<Arc<AtomicBool>>,
}

impl Wire {
    /// O interruptor de teste está ligado. Só um aviso entre threads, sem
    /// dado nenhum publicado por ele: `Relaxed` basta.
    fn is_cut(&self) -> bool {
        self.cut.as_ref().is_some_and(|c| c.load(Ordering::Relaxed))
    }

    fn send(&self, packet: &[u8]) {
        if self.is_cut() {
            return;
        }
        let n = self.sent.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        if matches!(self.drop_every, Some(k) if k > 0 && n.is_multiple_of(k)) {
            return;
        }
        // UDP não garante entrega: um envio que falha é uma perda como outra, e
        // o ARQ cuida do controle.
        if let Err(e) = self.socket.send(packet) {
            log::debug!("netplay-link: envio de {} B falhou: {e}", packet.len());
        }
    }
}

fn dgram_packet(payload: &[u8]) -> Vec<u8> {
    let mut packet = Vec::with_capacity(1 + payload.len());
    packet.push(TYPE_DGRAM);
    packet.extend_from_slice(payload);
    packet
}

fn ack_packet(seq: u32) -> [u8; 5] {
    let s = seq.to_le_bytes();
    [TYPE_ACK, s[0], s[1], s[2], s[3]]
}

/// Pacote recebido, já separado do cabeçalho.
enum Packet<'a> {
    Datagram(&'a [u8]),
    Chunk(Chunk<'a>),
    Ack(u32),
}

struct Chunk<'a> {
    seq: u32,
    index: u16,
    total: u16,
    data: &'a [u8],
}

fn parse(packet: &[u8]) -> Result<Packet<'_>, &'static str> {
    let (&kind, rest) = packet.split_first().ok_or("pacote vazio")?;
    match kind {
        TYPE_DGRAM => Ok(Packet::Datagram(rest)),
        TYPE_CHUNK => {
            let (seq, rest) = rest.split_first_chunk::<4>().ok_or("pedaço truncado")?;
            let (index, rest) = rest.split_first_chunk::<2>().ok_or("pedaço truncado")?;
            let (total, data) = rest.split_first_chunk::<2>().ok_or("pedaço truncado")?;
            Ok(Packet::Chunk(Chunk {
                seq: u32::from_le_bytes(*seq),
                index: u16::from_le_bytes(*index),
                total: u16::from_le_bytes(*total),
                data,
            }))
        }
        TYPE_ACK => {
            let seq = <[u8; 4]>::try_from(rest).map_err(|_| "ack com tamanho errado")?;
            Ok(Packet::Ack(u32::from_le_bytes(seq)))
        }
        _ => Err("tipo desconhecido"),
    }
}

/// O que o receptor faz com um pedaço.
enum Accepted {
    /// Faltam pedaços da mensagem.
    Partial,
    /// A mensagem do `seq` esperado ficou completa: entregar e mandar o ack.
    Complete(Vec<u8>),
    /// Pedaço de mensagem já entregue: mandar o ack de novo.
    Duplicate,
    Rejected(&'static str),
}

/// Junta os pedaços do `seq` esperado.
#[derive(Default)]
struct Reassembly {
    expected: u32,
    partial: Option<Partial>,
}

struct Partial {
    total: u16,
    pieces: Vec<Option<Vec<u8>>>,
    have: usize,
}

impl Reassembly {
    fn accept(&mut self, chunk: &Chunk<'_>) -> Accepted {
        if chunk.index >= chunk.total {
            return Accepted::Rejected("índice fora do total");
        }
        if usize::from(chunk.total) > MAX_CHUNKS {
            return Accepted::Rejected("total acima do teto de 64 MiB");
        }
        let last = chunk.index + 1 == chunk.total;
        if chunk.data.len() > CHUNK_BYTES || (!last && chunk.data.len() != CHUNK_BYTES) {
            return Accepted::Rejected("pedaço com tamanho errado");
        }
        // `MAX_CHUNKS` pedaços cheios passam do teto em 1.136 B: o fim deste
        // pedaço na mensagem também tem de caber.
        if usize::from(chunk.index) * CHUNK_BYTES + chunk.data.len() > MAX_CONTROL_BYTES {
            return Accepted::Rejected("pedaço passa do teto de 64 MiB");
        }
        if chunk.seq != self.expected {
            // Com janela 1 o par só repete o que já foi entregue (o ack se
            // perdeu); `seq` adiante do esperado não existe.
            let behind = self.expected.wrapping_sub(chunk.seq);
            return if behind <= u32::MAX / 2 {
                Accepted::Duplicate
            } else {
                Accepted::Rejected("seq adiante do esperado")
            };
        }
        let total = chunk.total;
        let partial = self.partial.get_or_insert_with(|| Partial {
            total,
            pieces: vec![None; usize::from(total)],
            have: 0,
        });
        if partial.total != total {
            return Accepted::Rejected("total diferente do primeiro pedaço");
        }
        let slot = &mut partial.pieces[usize::from(chunk.index)];
        if slot.is_none() {
            *slot = Some(chunk.data.to_vec());
            partial.have += 1;
        }
        if partial.have < usize::from(total) {
            return Accepted::Partial;
        }
        let mut message = Vec::with_capacity(partial.pieces.iter().flatten().map(Vec::len).sum());
        for piece in partial.pieces.iter().flatten() {
            message.extend_from_slice(piece);
        }
        self.partial = None;
        self.expected = self.expected.wrapping_add(1);
        Accepted::Complete(message)
    }
}

/// Thread de leitura: entrega o que chega e responde os acks.
struct RecvLoop {
    wire: Arc<Wire>,
    /// Marcada aqui quando o socket quebra, para o envio encerrar também.
    closing: Arc<AtomicBool>,
    /// O envio acabou: a leitura não tem mais ack a esperar.
    done: Arc<AtomicBool>,
    dgram_in: Sender<Vec<u8>>,
    ctrl_in: Sender<Vec<u8>>,
    acks: Sender<u32>,
    errors: Sender<LinkError>,
}

impl RecvLoop {
    fn run(self) {
        let mut buf = vec![0u8; RECV_BUFFER];
        let mut reassembly = Reassembly::default();
        while !self.done.load(Ordering::Acquire) {
            let len = match self.wire.socket.recv(&mut buf) {
                Ok(len) => len,
                Err(e) => match e.kind() {
                    // Fim do tempo limite: Unix devolve `WouldBlock`, Windows `TimedOut`.
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted => {
                        continue
                    }
                    // ICMP de porta inalcançável (o par ainda não abriu ou já
                    // fechou): o socket segue bom.
                    ErrorKind::ConnectionReset | ErrorKind::ConnectionRefused => {
                        log::debug!("netplay-link: par inalcançável: {e}");
                        continue;
                    }
                    _ => {
                        let _ = self.errors.send(LinkError::Io(e));
                        self.closing.store(true, Ordering::Release);
                        break;
                    }
                },
            };
            if self.wire.is_cut() {
                continue;
            }
            self.handle(&buf[..len], &mut reassembly);
        }
    }

    fn handle(&self, packet: &[u8], reassembly: &mut Reassembly) {
        let why = match parse(packet) {
            Ok(Packet::Datagram(payload)) => {
                let _ = self.dgram_in.send(payload.to_vec());
                return;
            }
            Ok(Packet::Ack(seq)) => {
                let _ = self.acks.send(seq);
                return;
            }
            Ok(Packet::Chunk(chunk)) => match reassembly.accept(&chunk) {
                Accepted::Partial => return,
                Accepted::Complete(message) => {
                    let _ = self.ctrl_in.send(message);
                    self.wire.send(&ack_packet(chunk.seq));
                    return;
                }
                Accepted::Duplicate => {
                    self.wire.send(&ack_packet(chunk.seq));
                    return;
                }
                Accepted::Rejected(why) => why,
            },
            Err(why) => why,
        };
        log::debug!(
            "netplay-link: pacote de {} B ignorado ({why}), tipo {:02x?}",
            packet.len(),
            packet.first()
        );
    }
}

/// Mensagem de controle em voo, guardada até o ack.
struct Pending {
    seq: u32,
    /// A mensagem, de até [`MAX_CONTROL_BYTES`]; os pedaços saem dela.
    msg: Vec<u8>,
    /// Pedaços da mensagem; a vazia é um pedaço vazio.
    total: u16,
    /// Primeiro pedaço da próxima transmissão; gira a cada reenvio.
    rotation: usize,
    deadline: Instant,
}

impl Pending {
    fn new(seq: u32, msg: Vec<u8>) -> Self {
        // Cabe: msg.len() <= MAX_CONTROL_BYTES, logo o total <= MAX_CHUNKS <= u16::MAX.
        let total = msg.len().div_ceil(CHUNK_BYTES).max(1) as u16;
        Self {
            seq,
            msg,
            total,
            rotation: 0,
            deadline: Instant::now(),
        }
    }

    /// O pacote do pedaço `index` em `packet`, que é esvaziado antes.
    fn chunk_into(&self, index: usize, packet: &mut Vec<u8>) {
        let start = index * CHUNK_BYTES;
        let end = (start + CHUNK_BYTES).min(self.msg.len());
        packet.clear();
        packet.push(TYPE_CHUNK);
        packet.extend_from_slice(&self.seq.to_le_bytes());
        // Cabe: index < total <= u16::MAX.
        packet.extend_from_slice(&(index as u16).to_le_bytes());
        packet.extend_from_slice(&self.total.to_le_bytes());
        packet.extend_from_slice(&self.msg[start..end]);
    }

    /// Manda os pedaços, a partir da rotação. `over` é olhado antes de cada
    /// pedaço: no fecho, passado o prazo, o resto não sai (uma mensagem de 64
    /// MiB são ~56 mil pedaços, perto de um segundo de envio).
    fn transmit(&mut self, wire: &Wire, mut over: impl FnMut() -> bool) {
        let n = usize::from(self.total);
        let mut packet = Vec::with_capacity(9 + CHUNK_BYTES);
        for k in 0..n {
            if over() {
                break;
            }
            self.chunk_into((self.rotation + k) % n, &mut packet);
            wire.send(&packet);
        }
        self.rotation = (self.rotation + 1) % n;
        self.deadline = Instant::now() + ARQ_RESEND;
    }
}

/// Thread de envio: drena os canais de saída e reenvia o controle sem ack.
struct SendLoop {
    wire: Arc<Wire>,
    /// `stop` pedido (ou socket quebrado): só o controle já na fila sai.
    closing: Arc<AtomicBool>,
    /// Marcada na saída, para a leitura parar.
    done: Arc<AtomicBool>,
    dgram_out: Receiver<Vec<u8>>,
    ctrl_out: Receiver<Vec<u8>>,
    acks: Receiver<u32>,
    errors: Sender<LinkError>,
}

impl SendLoop {
    /// Começa o prazo do fecho na primeira vez que vê o `closing` e diz se ele
    /// já acabou.
    fn linger_over(&self, linger: &mut Option<Instant>) -> bool {
        if linger.is_none() && self.closing.load(Ordering::Acquire) {
            *linger = Some(Instant::now() + CLOSE_LINGER);
        }
        linger.is_some_and(|end| Instant::now() >= end)
    }

    fn run(self) {
        let mut next_seq: u32 = 0;
        let mut pending: Option<Pending> = None;
        // Encerrando: prazo para o controle enfileirado sair e ter ack.
        let mut linger: Option<Instant> = None;
        loop {
            if self.linger_over(&mut linger) {
                break;
            }
            while let Ok(seq) = self.acks.try_recv() {
                if pending.as_ref().is_some_and(|p| p.seq == seq) {
                    pending = None;
                }
            }
            if pending.is_none() {
                match self.ctrl_out.try_recv() {
                    Ok(msg) if msg.len() > MAX_CONTROL_BYTES => {
                        let _ = self.errors.send(LinkError::Oversize(msg.len()));
                    }
                    Ok(msg) => {
                        let mut p = Pending::new(next_seq, msg);
                        next_seq = next_seq.wrapping_add(1);
                        p.transmit(&self.wire, || self.linger_over(&mut linger));
                        pending = Some(p);
                    }
                    // Encerrando, com todo o controle entregue.
                    Err(_) if linger.is_some() => break,
                    Err(TryRecvError::Empty) => {}
                    // O dono soltou `ctrl_tx` e a fila está vazia: nada mais a entregar.
                    Err(TryRecvError::Disconnected) => break,
                }
            }
            let mut wait = POLL;
            if let Some(p) = pending.as_mut() {
                if Instant::now() >= p.deadline {
                    p.transmit(&self.wire, || self.linger_over(&mut linger));
                }
                wait = wait.min(p.deadline.saturating_duration_since(Instant::now()));
            }
            if linger.is_some() {
                thread::sleep(wait);
                continue;
            }
            match self.dgram_out.recv_timeout(wait) {
                Ok(payload) => self.wire.send(&dgram_packet(&payload)),
                Err(RecvTimeoutError::Timeout) => {}
                // O dono soltou `dgram_tx`: entrega o controle que falta e encerra.
                Err(RecvTimeoutError::Disconnected) => {
                    linger = Some(Instant::now() + CLOSE_LINGER);
                }
            }
        }
        self.done.store(true, Ordering::Release);
    }
}

//! O socket que o QUIC da partida usa quando o caminho escolhido é o relay TURN.
//!
//! [`RelaySocket`] é um `quinn::AsyncUdpSocket` sobre o socket da partida. Para o QUIC, o outro
//! jogador está no endereço de relay dele; por baixo, todo datagrama vai ao nosso servidor TURN
//! dentro de ChannelData, no canal que a sonda ligou a esse endereço, e o servidor o entrega ao
//! relay do outro lado.
//!
//! Na recepção, o socket de relay é o leitor único do socket da partida (o QUIC lê por ele) e
//! separa o que chega pela ORIGEM, nunca pelo primeiro byte (o cabeçalho curto do QUIC cai na
//! mesma faixa do ChannelData):
//!
//! - do servidor TURN, STUN vai para a caixa de entrada do cliente TURN com `try_send` (as
//!   respostas do `Refresh` e do `ChannelBind`, que a task dona do cliente espera);
//! - do servidor TURN, ChannelData no nosso canal vira o datagrama do outro jogador, apresentado
//!   ao QUIC como vindo do endereço de relay dele;
//! - todo o resto é descartado: outra origem, outro canal, e cargas de até 16 bytes, que são as
//!   palavras da sonda e nunca um pacote QUIC.
//!
//! O envio não trava nada: o número do canal fica guardado na construção e o enquadramento é o de
//! [`TurnClient::frame_channel_data_for`], sem o cliente, que fica com a task do `Refresh`.

use std::fmt;
use std::future::Future;
use std::io::{self, IoSliceMut};
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{ready, Context, Poll};

use quinn::udp::{RecvMeta, Transmit};
use quinn::{AsyncUdpSocket, UdpPoller};
use tokio::io::ReadBuf;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;

use crate::candidates::{canonical, send_address};
use crate::probe::PROBE_BYTES;
use crate::stun::is_stale_receive_error;
use crate::turn::TurnClient;

/// Cabeçalho do ChannelData: canal e tamanho, dois bytes cada.
const CHANNEL_DATA_HEADER: usize = 4;

/// O socket da partida visto pelo QUIC quando o caminho é o relay.
pub(crate) struct RelaySocket {
    socket: Arc<UdpSocket>,
    /// O servidor TURN como o socket o alcança (mapeado num socket dual-stack).
    server: SocketAddr,
    /// O mesmo servidor, canônico, para comparar origens.
    server_canonical: SocketAddr,
    /// O endereço de relay do outro jogador, canônico.
    peer: SocketAddr,
    /// O mesmo endereço na forma que o QUIC usa neste socket: é a origem dos datagramas entregues.
    presented: SocketAddr,
    /// O canal ligado ao relay do outro jogador.
    channel: u16,
    /// A caixa de entrada do cliente TURN.
    inbox: mpsc::Sender<Vec<u8>>,
}

impl RelaySocket {
    /// O socket de relay até `peer` (o endereço de relay do outro jogador) pelo servidor `server`,
    /// no canal `channel` já ligado a ele. Falha quando o socket não alcança a família de `peer`.
    pub(crate) fn new(
        socket: Arc<UdpSocket>,
        server: SocketAddr,
        inbox: mpsc::Sender<Vec<u8>>,
        channel: u16,
        peer: SocketAddr,
    ) -> io::Result<Self> {
        let local = socket.local_addr()?;
        let presented = send_address(local, peer).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::AddrNotAvailable,
                format!("o socket {local} não alcança o relay {peer}"),
            )
        })?;
        Ok(Self {
            socket,
            server,
            server_canonical: canonical(server),
            peer: canonical(peer),
            presented,
            channel,
            inbox,
        })
    }
}

impl fmt::Debug for RelaySocket {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RelaySocket")
            .field("server", &self.server)
            .field("peer", &self.peer)
            .field("channel", &self.channel)
            .finish_non_exhaustive()
    }
}

impl AsyncUdpSocket for RelaySocket {
    fn create_io_poller(self: Arc<Self>) -> Pin<Box<dyn UdpPoller>> {
        Box::pin(Writable {
            socket: Arc::clone(&self.socket),
            waiting: None,
        })
    }

    /// Um datagrama para o relay do outro jogador sai enquadrado ao servidor; para outro destino
    /// é descartado (o QUIC da partida só fala com um par).
    fn try_send(&self, transmit: &Transmit) -> io::Result<()> {
        if canonical(transmit.destination) != self.peer {
            log::debug!(
                "relay: datagrama para {} descartado, o par é {}",
                transmit.destination,
                self.peer
            );
            return Ok(());
        }
        let mut frame = Vec::with_capacity(transmit.contents.len() + CHANNEL_DATA_HEADER + 3);
        TurnClient::frame_channel_data_for(self.channel, transmit.contents, &mut frame);
        if frame.is_empty() {
            return Ok(());
        }
        self.socket.try_send_to(&frame, self.server).map(drop)
    }

    fn poll_recv(
        &self,
        cx: &mut Context,
        bufs: &mut [IoSliceMut<'_>],
        meta: &mut [RecvMeta],
    ) -> Poll<io::Result<usize>> {
        let (Some(buf), Some(meta)) = (bufs.first_mut(), meta.first_mut()) else {
            return Poll::Ready(Ok(0));
        };
        let buf: &mut [u8] = buf;
        loop {
            let mut read = ReadBuf::new(&mut *buf);
            let origin = match self.socket.poll_recv_from(cx, &mut read) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(Ok(origin)) => origin,
                Poll::Ready(Err(erro)) if is_stale_receive_error(&erro) => continue,
                Poll::Ready(Err(erro)) => return Poll::Ready(Err(erro)),
            };
            let received = read.filled().len();
            if canonical(origin) != self.server_canonical {
                continue;
            }
            let bytes = &buf[..received];
            if TurnClient::is_stun(bytes) {
                let _ = self.inbox.try_send(bytes.to_vec());
                continue;
            }
            let payload = match TurnClient::unframe_channel_data(bytes) {
                Some((channel, payload)) if channel == self.channel => payload.len(),
                _ => continue,
            };
            if payload <= PROBE_BYTES {
                continue;
            }
            buf.copy_within(CHANNEL_DATA_HEADER..CHANNEL_DATA_HEADER + payload, 0);
            *meta = RecvMeta {
                addr: self.presented,
                len: payload,
                stride: payload,
                ecn: None,
                dst_ip: None,
            };
            return Poll::Ready(Ok(1));
        }
    }

    fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }
}

/// O `UdpPoller` do socket de relay: espera o socket da partida ficar gravável.
struct Writable {
    socket: Arc<UdpSocket>,
    waiting: Option<Pin<Box<dyn Future<Output = io::Result<()>> + Send + Sync>>>,
}

impl fmt::Debug for Writable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Writable").finish_non_exhaustive()
    }
}

impl UdpPoller for Writable {
    fn poll_writable(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<io::Result<()>> {
        let this = &mut *self;
        let waiting = this.waiting.get_or_insert_with(|| {
            let socket = Arc::clone(&this.socket);
            Box::pin(async move { socket.writable().await })
        });
        let result = ready!(waiting.as_mut().poll(cx));
        this.waiting = None;
        Poll::Ready(result)
    }
}

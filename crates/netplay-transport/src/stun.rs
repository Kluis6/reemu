//! STUN (RFC 5389/8489): o codec de mensagens que o TURN também usa, e o método Binding.
//!
//! O codec confere o cabeçalho de 20 bytes, percorre os atributos com o preenchimento de 4 bytes,
//! calcula o MESSAGE-INTEGRITY (HMAC-SHA1) e o FINGERPRINT (CRC-32) e codifica endereços com XOR.
//! O Binding serve para o jogador descobrir o endereço público (reflexivo) do próprio socket UDP.

use std::io::ErrorKind;
use std::net::{IpAddr, SocketAddr};
use std::time::Duration;

use hmac::{Hmac, KeyInit, Mac};
use md5::{Digest, Md5};
use sha1::Sha1;
use tokio::net::UdpSocket;
use tokio::sync::mpsc;
use tokio::time::{timeout, Instant};

/// Cookie mágico fixo do STUN (RFC 5389 seção 6).
pub const MAGIC_COOKIE: u32 = 0x2112_A442;

/// Identificador de transação de 96 bits que casa pedido e resposta.
pub type TransactionId = [u8; 12];

/// Método Binding.
pub const BINDING: u16 = 0x001;

/// Atributo USERNAME (RFC 8489 seção 14.3).
pub const ATTR_USERNAME: u16 = 0x0006;
/// Atributo MESSAGE-INTEGRITY: HMAC-SHA1 de 20 bytes (RFC 8489 seção 14.5).
pub const ATTR_MESSAGE_INTEGRITY: u16 = 0x0008;
/// Atributo ERROR-CODE (RFC 8489 seção 14.8).
pub const ATTR_ERROR_CODE: u16 = 0x0009;
/// Atributo REALM, texto UTF-8 (RFC 8489 seção 14.9).
pub const ATTR_REALM: u16 = 0x0014;
/// Atributo NONCE (RFC 8489 seção 14.10).
pub const ATTR_NONCE: u16 = 0x0015;
/// Atributo XOR-MAPPED-ADDRESS (RFC 8489 seção 14.2).
pub const ATTR_XOR_MAPPED_ADDRESS: u16 = 0x0020;
/// Atributo FINGERPRINT: CRC-32 XOR `0x5354554e`, sempre o último (RFC 8489 seção 14.7).
pub const ATTR_FINGERPRINT: u16 = 0x8028;

const ATTR_MAPPED_ADDRESS: u16 = 0x0001;
const HEADER_LEN: usize = 20;
const ATTR_HEADER_LEN: usize = 4;
const INTEGRITY_LEN: usize = 20;
const FINGERPRINT_LEN: usize = 4;
const FINGERPRINT_XOR: u32 = 0x5354_554e;
const FAMILY_IPV4: u8 = 0x01;
const FAMILY_IPV6: u8 = 0x02;
/// Intervalo fixo entre reenvios do pedido (o RTO inicial da RFC 5389, sem dobrar).
const RETRANSMIT: Duration = Duration::from_millis(500);
/// Buffer de recepção: um datagrama do tamanho da MTU Ethernet.
pub(crate) const RECV_BUFFER: usize = 1500;
/// WSAEMSGSIZE: o Windows devolve este erro quando o datagrama não coube no buffer.
const WSAEMSGSIZE: i32 = 10040;
/// WSAENETRESET: o Windows devolve este erro no UDP quando um envio anterior voltou como ICMP de
/// TTL expirado no caminho.
const WSAENETRESET: i32 = 10052;

/// Falhas do STUN.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum StunError {
    /// Cabeçalho, tamanho, atributo ou endereço fora do formato.
    #[error("mensagem STUN malformada")]
    Malformed,
    #[error("transaction id não bate")]
    WrongTransaction,
    #[error("sem endereço mapeado")]
    NoMappedAddress,
    #[error("tempo esgotado")]
    Timeout,
    #[error("io: {0}")]
    Io(String),
}

/// Classe de uma mensagem: os bits C1 e C0 do tipo (RFC 8489 seção 5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Request,
    Indication,
    Success,
    Error,
}

impl Class {
    fn bits(self) -> u16 {
        match self {
            Class::Request => 0b00,
            Class::Indication => 0b01,
            Class::Success => 0b10,
            Class::Error => 0b11,
        }
    }

    fn from_bits(bits: u16) -> Self {
        match bits & 0b11 {
            0b00 => Class::Request,
            0b01 => Class::Indication,
            0b10 => Class::Success,
            _ => Class::Error,
        }
    }
}

/// Junta o método de 12 bits e a classe no tipo de 14 bits: C0 vai no bit 4 e C1 no bit 8.
fn message_type(method: u16, class: Class) -> u16 {
    let classe = class.bits();
    (method & 0x000F)
        | ((method & 0x0070) << 1)
        | ((method & 0x0F80) << 2)
        | ((classe & 0b01) << 4)
        | ((classe & 0b10) << 7)
}

/// Separa o tipo de 14 bits em método e classe.
fn split_message_type(tipo: u16) -> (u16, Class) {
    let metodo = (tipo & 0x000F) | ((tipo >> 1) & 0x0070) | ((tipo >> 2) & 0x0F80);
    let classe = Class::from_bits(((tipo >> 4) & 0b01) | ((tipo >> 7) & 0b10));
    (metodo, classe)
}

/// Os dois bits altos do primeiro byte em zero e o cookie nos bytes 4 a 8, num cabeçalho inteiro.
pub(crate) fn has_stun_header(bytes: &[u8]) -> bool {
    bytes.len() >= HEADER_LEN && bytes[0] & 0xC0 == 0 && bytes[4..8] == MAGIC_COOKIE.to_be_bytes()
}

/// Mensagem STUN com o cabeçalho já conferido.
#[derive(Debug, Clone, Copy)]
pub struct Message<'a> {
    pub method: u16,
    pub class: Class,
    pub txid: TransactionId,
    bytes: &'a [u8],
}

impl<'a> Message<'a> {
    /// Confere o cabeçalho: pelo menos 20 bytes, os dois bits altos do tipo em zero, o cookie, e o
    /// tamanho declarado múltiplo de 4 e igual ao corpo que veio.
    pub fn parse(bytes: &'a [u8]) -> Result<Self, StunError> {
        if !has_stun_header(bytes) {
            return Err(StunError::Malformed);
        }
        let declarado = usize::from(u16::from_be_bytes([bytes[2], bytes[3]]));
        if declarado % 4 != 0 || HEADER_LEN + declarado != bytes.len() {
            return Err(StunError::Malformed);
        }
        let (method, class) = split_message_type(u16::from_be_bytes([bytes[0], bytes[1]]));
        let mut txid = [0u8; 12];
        txid.copy_from_slice(&bytes[8..HEADER_LEN]);
        Ok(Self {
            method,
            class,
            txid,
            bytes,
        })
    }

    /// Os atributos do corpo, na ordem em que vieram.
    pub fn attributes(&self) -> Attributes<'a> {
        Attributes {
            corpo: &self.bytes[HEADER_LEN..],
            pos: 0,
        }
    }

    /// Valor do primeiro atributo do tipo pedido; um atributo truncado antes dele é `Malformed`.
    pub fn attribute(&self, kind: u16) -> Result<Option<&'a [u8]>, StunError> {
        for atributo in self.attributes() {
            let (tipo, valor) = atributo?;
            if tipo == kind {
                return Ok(Some(valor));
            }
        }
        Ok(None)
    }

    /// Confere o MESSAGE-INTEGRITY com `key`: HMAC-SHA1 da mensagem até o atributo, com o tamanho
    /// do cabeçalho contando até o fim dele (um FINGERPRINT depois fica de fora). Falso se faltar.
    pub fn integrity_matches(&self, key: &[u8]) -> bool {
        let Some((inicio, valor)) = self.locate(ATTR_MESSAGE_INTEGRITY) else {
            return false;
        };
        let corpo = inicio - HEADER_LEN + ATTR_HEADER_LEN + INTEGRITY_LEN;
        integrity_mac(&self.bytes[..inicio], corpo, key)
            .is_some_and(|mac| mac.verify_slice(valor).is_ok())
    }

    /// Confere o FINGERPRINT, que tem de ser o último atributo. Falso se faltar.
    pub fn fingerprint_matches(&self) -> bool {
        let Some((inicio, valor)) = self.locate(ATTR_FINGERPRINT) else {
            return false;
        };
        if inicio + ATTR_HEADER_LEN + FINGERPRINT_LEN != self.bytes.len() {
            return false;
        }
        let Ok(valor) = <[u8; FINGERPRINT_LEN]>::try_from(valor) else {
            return false;
        };
        fingerprint_value(&self.bytes[..inicio], self.bytes.len() - HEADER_LEN)
            == Some(u32::from_be_bytes(valor))
    }

    /// Posição na mensagem e valor do primeiro atributo do tipo; `None` se faltar ou se o corpo
    /// quebrar antes dele.
    fn locate(&self, kind: u16) -> Option<(usize, &'a [u8])> {
        let mut atributos = self.attributes();
        loop {
            let inicio = HEADER_LEN + atributos.pos;
            match atributos.next()? {
                Ok((tipo, valor)) if tipo == kind => return Some((inicio, valor)),
                Ok(_) => {}
                Err(_) => return None,
            }
        }
    }
}

/// Percorre os atributos como (tipo, valor), pulando o preenchimento até múltiplo de 4 bytes.
///
/// Um atributo truncado (cabeçalho incompleto ou valor além do corpo) sai como `Malformed`, e o
/// percurso para ali.
#[derive(Debug, Clone)]
pub struct Attributes<'a> {
    corpo: &'a [u8],
    pos: usize,
}

impl<'a> Iterator for Attributes<'a> {
    type Item = Result<(u16, &'a [u8]), StunError>;

    fn next(&mut self) -> Option<Self::Item> {
        let resto = self.corpo.get(self.pos..)?;
        if resto.is_empty() {
            return None;
        }
        let Some(cabecalho) = resto.get(..ATTR_HEADER_LEN) else {
            self.pos = self.corpo.len();
            return Some(Err(StunError::Malformed));
        };
        let tipo = u16::from_be_bytes([cabecalho[0], cabecalho[1]]);
        let tamanho = usize::from(u16::from_be_bytes([cabecalho[2], cabecalho[3]]));
        let ocupado = ATTR_HEADER_LEN + padded(tamanho);
        if ocupado > resto.len() {
            self.pos = self.corpo.len();
            return Some(Err(StunError::Malformed));
        }
        self.pos += ocupado;
        let fim = ATTR_HEADER_LEN + tamanho;
        Some(Ok((tipo, &resto[ATTR_HEADER_LEN..fim])))
    }
}

/// Tamanho com o preenchimento até múltiplo de 4.
fn padded(tamanho: usize) -> usize {
    tamanho + (4 - tamanho % 4) % 4
}

/// Monta uma mensagem STUN: cabeçalho, atributos com preenchimento em zero, e no fim, se pedidos,
/// MESSAGE-INTEGRITY e FINGERPRINT (nessa ordem).
#[derive(Debug, Clone)]
pub struct MessageBuilder {
    bytes: Vec<u8>,
    /// Falso quando algum tamanho passou de 16 bits; aí `build` não devolve nada.
    cabe: bool,
}

impl MessageBuilder {
    /// Começa pelo cabeçalho, com o tamanho em zero até o `build`.
    pub fn new(method: u16, class: Class, txid: TransactionId) -> Self {
        let mut bytes = Vec::with_capacity(128);
        bytes.extend_from_slice(&message_type(method, class).to_be_bytes());
        bytes.extend_from_slice(&[0, 0]);
        bytes.extend_from_slice(&MAGIC_COOKIE.to_be_bytes());
        bytes.extend_from_slice(&txid);
        Self { bytes, cabe: true }
    }

    /// Acrescenta um atributo, preenchido com zeros até múltiplo de 4 bytes.
    pub fn attribute(mut self, kind: u16, value: &[u8]) -> Self {
        let Ok(tamanho) = u16::try_from(value.len()) else {
            self.cabe = false;
            return self;
        };
        self.bytes.extend_from_slice(&kind.to_be_bytes());
        self.bytes.extend_from_slice(&tamanho.to_be_bytes());
        self.bytes.extend_from_slice(value);
        let preenchimento = padded(value.len()) - value.len();
        self.bytes.resize(self.bytes.len() + preenchimento, 0);
        self
    }

    /// Acrescenta o MESSAGE-INTEGRITY: HMAC-SHA1 com `key` sobre a mensagem até aqui, com o
    /// tamanho do cabeçalho já contando o próprio atributo (RFC 8489 seção 14.5).
    pub fn message_integrity(mut self, key: &[u8]) -> Self {
        let corpo = self.bytes.len() - HEADER_LEN + ATTR_HEADER_LEN + INTEGRITY_LEN;
        match integrity_mac(&self.bytes, corpo, key) {
            Some(mac) => {
                let valor = mac.finalize().into_bytes();
                self.attribute(ATTR_MESSAGE_INTEGRITY, &valor)
            }
            None => {
                self.cabe = false;
                self
            }
        }
    }

    /// Acrescenta o FINGERPRINT: CRC-32 da mensagem até aqui, com o tamanho já contando o próprio
    /// atributo, XOR `0x5354554e` (RFC 8489 seção 14.7).
    pub fn fingerprint(mut self) -> Self {
        let corpo = self.bytes.len() - HEADER_LEN + ATTR_HEADER_LEN + FINGERPRINT_LEN;
        match fingerprint_value(&self.bytes, corpo) {
            Some(crc) => self.attribute(ATTR_FINGERPRINT, &crc.to_be_bytes()),
            None => {
                self.cabe = false;
                self
            }
        }
    }

    /// A mensagem com o tamanho final no cabeçalho; `None` se o corpo ou um valor passou de 16 bits.
    pub fn build(mut self) -> Option<Vec<u8>> {
        let corpo = u16::try_from(self.bytes.len() - HEADER_LEN).ok()?;
        if !self.cabe {
            return None;
        }
        self.bytes[2..4].copy_from_slice(&corpo.to_be_bytes());
        Some(self.bytes)
    }
}

/// HMAC-SHA1 de `prefixo` (a mensagem até antes do MESSAGE-INTEGRITY) com o campo de tamanho
/// trocado por `corpo`; `None` se `corpo` não cabe em 16 bits.
fn integrity_mac(prefixo: &[u8], corpo: usize, key: &[u8]) -> Option<Hmac<Sha1>> {
    let corpo = u16::try_from(corpo).ok()?;
    let mut mac = Hmac::<Sha1>::new_from_slice(key).ok()?;
    mac.update(prefixo.get(..2)?);
    mac.update(&corpo.to_be_bytes());
    mac.update(prefixo.get(4..)?);
    Some(mac)
}

/// CRC-32 de `prefixo` (a mensagem até antes do FINGERPRINT) com o campo de tamanho trocado por
/// `corpo`, XOR `0x5354554e`; `None` se `corpo` não cabe em 16 bits.
fn fingerprint_value(prefixo: &[u8], corpo: usize) -> Option<u32> {
    let corpo = u16::try_from(corpo).ok()?;
    let mut crc = crc32fast::Hasher::new();
    crc.update(prefixo.get(..2)?);
    crc.update(&corpo.to_be_bytes());
    crc.update(prefixo.get(4..)?);
    Some(crc.finalize() ^ FINGERPRINT_XOR)
}

/// Chave de longo prazo: `MD5(username ":" realm ":" password)` sobre os bytes como vêm
/// (RFC 8489 seção 9.2.2; sem SASLprep, as credenciais do netplay são ASCII).
pub fn long_term_key(username: &[u8], realm: &[u8], password: &[u8]) -> [u8; 16] {
    let mut md5 = Md5::new();
    md5.update(username);
    md5.update(b":");
    md5.update(realm);
    md5.update(b":");
    md5.update(password);
    md5.finalize().into()
}

/// Valor de um ERROR-CODE: dois bytes reservados, a centena em 3 bits, o resto da divisão por
/// 100 num byte e o motivo em UTF-8 (RFC 8489 seção 14.8). `code` vai de 100 a 699.
pub fn encode_error_code(code: u16, reason: &str) -> Vec<u8> {
    debug_assert!((100..=699).contains(&code));
    // Depois do resto da divisão os dois valores cabem num byte.
    let classe = ((code / 100) % 8) as u8;
    let numero = (code % 100) as u8;
    let mut valor = vec![0, 0, classe, numero];
    valor.extend_from_slice(reason.as_bytes());
    valor
}

/// Lê um ERROR-CODE como (código, motivo); classe fora de 1 a 6 ou número acima de 99 é
/// `Malformed`.
pub fn decode_error_code(value: &[u8]) -> Result<(u16, String), StunError> {
    if value.len() < 4 {
        return Err(StunError::Malformed);
    }
    let classe = value[2] & 0x07;
    let numero = value[3];
    if !(1..=6).contains(&classe) || numero > 99 {
        return Err(StunError::Malformed);
    }
    let motivo = String::from_utf8_lossy(&value[4..]).into_owned();
    Ok((u16::from(classe) * 100 + u16::from(numero), motivo))
}

/// Codifica um endereço com XOR, como em XOR-MAPPED-ADDRESS, XOR-PEER-ADDRESS e
/// XOR-RELAYED-ADDRESS: a porta e o IPv4 com o cookie, o IPv6 com o cookie e o `txid`.
pub fn encode_xor_address(addr: SocketAddr, txid: TransactionId) -> Vec<u8> {
    let mascarado = xor_mask(addr, txid);
    let mut valor = vec![0, 0];
    valor.extend_from_slice(&mascarado.port().to_be_bytes());
    match mascarado.ip() {
        IpAddr::V4(ip) => {
            valor[1] = FAMILY_IPV4;
            valor.extend_from_slice(&ip.octets());
        }
        IpAddr::V6(ip) => {
            valor[1] = FAMILY_IPV6;
            valor.extend_from_slice(&ip.octets());
        }
    }
    valor
}

/// Lê um endereço codificado com XOR; família desconhecida ou tamanho errado é `Malformed`.
pub fn decode_xor_address(value: &[u8], txid: TransactionId) -> Result<SocketAddr, StunError> {
    decode_address(value).map(|mascarado| xor_mask(mascarado, txid))
}

/// Lê família, porta e endereço sem XOR: 8 bytes para IPv4, 20 para IPv6.
fn decode_address(value: &[u8]) -> Result<SocketAddr, StunError> {
    let ip = match (value.get(1), value.len()) {
        (Some(&FAMILY_IPV4), 8) => IpAddr::from([value[4], value[5], value[6], value[7]]),
        (Some(&FAMILY_IPV6), 20) => {
            let mut octetos = [0u8; 16];
            octetos.copy_from_slice(&value[4..20]);
            IpAddr::from(octetos)
        }
        _ => return Err(StunError::Malformed),
    };
    let porta = u16::from_be_bytes([value[2], value[3]]);
    Ok(SocketAddr::new(ip, porta))
}

/// Aplica (ou desfaz: é a mesma conta) o XOR do STUN: porta com a metade alta do cookie, IPv4
/// com o cookie, IPv6 com o cookie seguido do `txid`.
fn xor_mask(addr: SocketAddr, txid: TransactionId) -> SocketAddr {
    let cookie = MAGIC_COOKIE.to_be_bytes();
    let porta = addr.port() ^ u16::from_be_bytes([cookie[0], cookie[1]]);
    let ip = match addr.ip() {
        IpAddr::V4(ip) => {
            let mut octetos = ip.octets();
            for (octeto, mascara) in octetos.iter_mut().zip(cookie) {
                *octeto ^= mascara;
            }
            IpAddr::from(octetos)
        }
        IpAddr::V6(ip) => {
            let mut octetos = ip.octets();
            for (octeto, mascara) in octetos.iter_mut().zip(cookie.iter().chain(txid.iter())) {
                *octeto ^= mascara;
            }
            IpAddr::from(octetos)
        }
    };
    SocketAddr::new(ip, porta)
}

/// Monta um Binding Request sem atributos: cabeçalho de 20 bytes.
pub fn binding_request(txid: TransactionId) -> [u8; 20] {
    let mut pedido = [0u8; HEADER_LEN];
    pedido[0..2].copy_from_slice(&message_type(BINDING, Class::Request).to_be_bytes());
    // Tamanho da mensagem (bytes 2..4) fica em zero: não há atributos.
    pedido[4..8].copy_from_slice(&MAGIC_COOKIE.to_be_bytes());
    pedido[8..20].copy_from_slice(&txid);
    pedido
}

/// Lê o endereço mapeado de uma resposta de Binding: `XOR-MAPPED-ADDRESS`, ou `MAPPED-ADDRESS`
/// como reserva quando o XOR não vem.
///
/// Cabeçalho ou atributo fora do formato, um `XOR-MAPPED-ADDRESS` inválido, um `MAPPED-ADDRESS`
/// inválido quando o XOR não vem, ou uma mensagem que não é resposta de Binding são `Malformed`;
/// outro transaction id é `WrongTransaction`; uma resposta de erro, ou de sucesso sem endereço, é
/// `NoMappedAddress`. Atributos desconhecidos são ignorados.
pub fn parse_mapped_address(response: &[u8], txid: TransactionId) -> Result<SocketAddr, StunError> {
    let mensagem = Message::parse(response)?;
    if mensagem.txid != txid {
        return Err(StunError::WrongTransaction);
    }
    match (mensagem.method, mensagem.class) {
        (BINDING, Class::Success) => {}
        (BINDING, Class::Error) => return Err(StunError::NoMappedAddress),
        _ => return Err(StunError::Malformed),
    }
    let mut xor = None;
    let mut simples = None;
    for atributo in mensagem.attributes() {
        match atributo? {
            (ATTR_XOR_MAPPED_ADDRESS, valor) if xor.is_none() => {
                xor = Some(decode_xor_address(valor, txid)?);
            }
            (ATTR_MAPPED_ADDRESS, valor) if simples.is_none() => simples = Some(valor),
            _ => {}
        }
    }
    // O MAPPED-ADDRESS só é lido quando o XOR não vem: com o XOR presente ele nem é decodificado.
    match (xor, simples) {
        (Some(endereco), _) => Ok(endereco),
        (None, Some(valor)) => decode_address(valor),
        (None, None) => Err(StunError::NoMappedAddress),
    }
}

/// Pergunta a `server` qual é o endereço público de `socket`, lendo a resposta do próprio socket.
///
/// Só serve quando esta chamada é a única leitora do socket: o que chegar de outra origem é
/// descartado. Com outro leitor no mesmo socket, use [`reflexive_address_with_inbox`].
///
/// Reenvia o mesmo pedido a cada 500 ms fixos até o `timeout_total`. O intervalo não dobra como o
/// RTO da RFC 5389 (seção 7.2.1): a janela de levantar candidatos é de no máximo 2 s, e nela o
/// intervalo fixo faz até 4 pedidos de 20 bytes por servidor, contra 3 com a dobra.
///
/// Seguem esperando, sem encerrar: datagramas de outra origem, respostas malformadas, respostas de
/// outra transação, e os erros de recepção que o Windows entrega por envios anteriores do mesmo
/// socket (`ConnectionReset` do ICMP de uma porta fechada, 10040 de um datagrama maior que o
/// buffer). Encerram antes do prazo: `NoMappedAddress`, quando o servidor responde a esta
/// transação sem endereço ou com erro, e `Io`, quando o envio falha ou a recepção dá outro erro.
pub async fn reflexive_address(
    socket: &UdpSocket,
    server: SocketAddr,
    timeout_total: Duration,
) -> Result<SocketAddr, StunError> {
    binding(socket, Inbound::Socket, server, timeout_total).await
}

/// Como [`reflexive_address`], mas a resposta chega pela caixa de entrada `inbox`, e o socket só
/// envia.
///
/// Quem é dono do socket põe em `inbox` os datagramas STUN que vieram de `server`; os que não forem
/// a resposta deste pedido são descartados. A caixa fechada encerra a espera com `Io`.
pub async fn reflexive_address_with_inbox(
    socket: &UdpSocket,
    inbox: &mut mpsc::Receiver<Vec<u8>>,
    server: SocketAddr,
    timeout_total: Duration,
) -> Result<SocketAddr, StunError> {
    binding(socket, Inbound::Inbox(inbox), server, timeout_total).await
}

/// O Binding de [`reflexive_address`], com a resposta vinda de `inbound`.
async fn binding(
    socket: &UdpSocket,
    inbound: Inbound<'_>,
    server: SocketAddr,
    timeout_total: Duration,
) -> Result<SocketAddr, StunError> {
    let txid = new_transaction_id()?;
    let pedido = binding_request(txid);
    let limite = Instant::now() + timeout_total;
    exchange(
        socket,
        inbound,
        server,
        &pedido,
        limite,
        |resposta| match parse_mapped_address(resposta, txid) {
            Ok(endereco) => Some(Ok(endereco)),
            Err(StunError::NoMappedAddress) => Some(Err(StunError::NoMappedAddress)),
            Err(_) => None,
        },
    )
    .await?
}

/// De onde chegam as respostas de uma transação. O envio é sempre pelo socket.
pub(crate) enum Inbound<'a> {
    /// O próprio socket, quando a transação é a única leitora dele.
    Socket,
    /// A caixa de entrada que o dono do socket alimenta com o STUN vindo do servidor.
    Inbox(&'a mut mpsc::Receiver<Vec<u8>>),
}

/// O que uma espera na fonte trouxe.
enum Arrival {
    /// A rodada acabou sem nada.
    RoundOver,
    /// Algo que não é deste servidor, ou um erro de recepção que não fala desta troca.
    Skip,
    /// Datagrama de `server` nos primeiros bytes do buffer.
    InBuffer(usize),
    /// Datagrama entregue pela caixa de entrada.
    Owned(Vec<u8>),
}

impl Inbound<'_> {
    /// Espera o próximo datagrama por até `espera`.
    async fn receive(
        &mut self,
        socket: &UdpSocket,
        server: SocketAddr,
        buf: &mut [u8],
        espera: Duration,
    ) -> Result<Arrival, StunError> {
        match self {
            Inbound::Socket => match timeout(espera, socket.recv_from(buf)).await {
                Err(_) => Ok(Arrival::RoundOver),
                Ok(Err(e)) if is_stale_receive_error(&e) => Ok(Arrival::Skip),
                Ok(Err(e)) => Err(StunError::Io(e.to_string())),
                Ok(Ok((_, origem))) if origem != server => Ok(Arrival::Skip),
                Ok(Ok((n, _))) => Ok(Arrival::InBuffer(n)),
            },
            Inbound::Inbox(caixa) => match timeout(espera, caixa.recv()).await {
                Err(_) => Ok(Arrival::RoundOver),
                Ok(None) => Err(StunError::Io("caixa de entrada fechada".to_owned())),
                Ok(Some(datagrama)) => Ok(Arrival::Owned(datagrama)),
            },
        }
    }
}

/// Uma transação STUN sobre UDP: envia `request` a `server` e reenvia a cada 500 ms até `accept`
/// aceitar um datagrama ou `deadline` passar.
///
/// `accept` vê cada datagrama de `server` que a fonte entrega e devolve `None` para ignorá-lo e
/// seguir esperando. Lendo o socket, datagramas de outra origem são descartados sem passar por ele,
/// assim como os erros de recepção de `is_stale_receive_error`. Só sai erro `Io` (no envio, em
/// outro erro de recepção ou com a caixa de entrada fechada) ou `Timeout`.
pub(crate) async fn exchange<R>(
    socket: &UdpSocket,
    mut inbound: Inbound<'_>,
    server: SocketAddr,
    request: &[u8],
    deadline: Instant,
    mut accept: impl FnMut(&[u8]) -> Option<R>,
) -> Result<R, StunError> {
    let mut buf = [0u8; RECV_BUFFER];
    loop {
        socket
            .send_to(request, server)
            .await
            .map_err(|e| StunError::Io(e.to_string()))?;
        let rodada = (Instant::now() + RETRANSMIT).min(deadline);
        loop {
            let restante = rodada.saturating_duration_since(Instant::now());
            let chegada = inbound.receive(socket, server, &mut buf, restante).await?;
            let entregue;
            let datagrama: &[u8] = match chegada {
                Arrival::RoundOver => break,
                Arrival::Skip => continue,
                Arrival::InBuffer(n) => &buf[..n],
                Arrival::Owned(dados) => {
                    entregue = dados;
                    &entregue
                }
            };
            if let Some(aceito) = accept(datagrama) {
                return Ok(aceito);
            }
        }
        if Instant::now() >= deadline {
            return Err(StunError::Timeout);
        }
    }
}

/// Erros de recepção que não falam desta troca: no Windows, o ICMP de porta inalcançável de um
/// envio anterior do mesmo socket volta como `ConnectionReset` (10054), o ICMP de TTL expirado
/// como WSAENETRESET (10052), e um datagrama maior que o buffer volta como WSAEMSGSIZE (10040), já
/// descartado pelo sistema.
pub(crate) fn is_stale_receive_error(erro: &std::io::Error) -> bool {
    erro.kind() == ErrorKind::ConnectionReset
        || matches!(erro.raw_os_error(), Some(WSAEMSGSIZE | WSAENETRESET))
}

/// Transaction id imprevisível, tirado do gerador criptográfico do provedor aws-lc-rs do rustls.
pub(crate) fn new_transaction_id() -> Result<TransactionId, StunError> {
    let mut txid = [0u8; 12];
    rustls::crypto::aws_lc_rs::default_provider()
        .secure_random
        .fill(&mut txid)
        .map_err(|_| StunError::Io("gerador aleatório do sistema falhou".to_owned()))?;
    Ok(txid)
}

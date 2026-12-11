//! Erro público da crate.
//!
//! Nenhuma variante carrega SDP, usuário ou senha do TURN: o SDP leva as credenciais do ICE e a
//! impressão digital do DTLS, e a configuração do relay leva a credencial do TURN. `Sdp` e `Rtc`
//! não levam texto da biblioteca WebRTC, que pode citar o SDP.

/// Falhas ao abrir ou manter o canal de controle de um assento.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SeatError {
    /// Nenhuma das URLs da configuração é um `turn:` sobre UDP.
    #[error("nenhuma URL turn: sobre UDP na configuração do relay")]
    NoTurnUrl,
    /// O nome do servidor TURN não resolveu para nenhum endereço.
    #[error("não foi possível resolver o endereço do servidor TURN")]
    Resolve,
    /// Falha local do relay: o socket (abrir, ler o endereço) ou a manutenção que parou sem aviso.
    #[error("erro de rede no relay: {0}")]
    Io(String),
    /// O servidor TURN recusou um pedido ou não respondeu a tempo (o texto é o do cliente TURN,
    /// que nunca cita a credencial).
    #[error("falha no servidor TURN: {0}")]
    Turn(String),
    /// A outra ponta não mandou nenhum candidato de relay que este lado consiga alcançar.
    #[error("a outra ponta não mandou nenhum candidato de relay utilizável")]
    NoRelayCandidate,
    /// O SDP não pôde ser lido ou aplicado.
    #[error("o SDP não pôde ser lido ou aplicado")]
    Sdp,
    /// Falha interna da conexão WebRTC.
    #[error("falha interna da conexão WebRTC")]
    Rtc,
}

//! Erro público da crate.
//!
//! Nenhuma variante carrega texto da biblioteca WebRTC nem trecho de SDP: o SDP leva as
//! credenciais do ICE e não pode aparecer em mensagens, logs ou `Debug`.

/// Falhas ao preparar ou iniciar a publicação.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PublishError {
    /// Esta máquina não tem rota de rede até o endereço do servidor de mídia.
    #[error("esta máquina não tem rota de rede até o servidor de mídia")]
    NoRoute,
    /// Não foi possível reservar as portas RTP locais em 127.0.0.1 (um par vizinho de portas
    /// UDP para o vídeo e outro para o áudio).
    #[error("não foi possível reservar as portas locais de vídeo e áudio em 127.0.0.1")]
    LocalPorts,
    /// A abertura do socket de rede falhou.
    #[error("não foi possível abrir o socket de rede: {0}")]
    Socket(std::io::ErrorKind),
    /// A oferta WebRTC não pôde ser montada.
    #[error("não foi possível montar a oferta WebRTC")]
    Offer,
    /// A resposta do servidor não pôde ser lida ou aplicada.
    #[error("a resposta do servidor não pôde ser lida ou aplicada")]
    AnswerRejected,
    /// O servidor não deixou nenhum H.264 utilizável.
    #[error("o servidor não aceitou H.264 Constrained Baseline com packetization-mode=1")]
    NoH264,
    /// O servidor não aceitou áudio Opus.
    #[error("o servidor não aceitou áudio Opus")]
    NoOpus,
}

#[cfg(test)]
mod tests {
    use super::PublishError;

    #[test]
    fn messages_never_quote_input() {
        let all = [
            PublishError::NoRoute,
            PublishError::LocalPorts,
            PublishError::Socket(std::io::ErrorKind::AddrInUse),
            PublishError::Offer,
            PublishError::AnswerRejected,
            PublishError::NoH264,
            PublishError::NoOpus,
        ];
        for err in all {
            let text = err.to_string();
            assert!(!text.contains("ice-pwd"), "{text}");
            assert!(!text.contains("fingerprint"), "{text}");
        }
    }
}

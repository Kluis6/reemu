//! O que a publicação conta a quem a usa: eventos de conexão, falhas e estatísticas.
//!
//! Nenhum destes tipos carrega texto da biblioteca WebRTC nem trecho de SDP: o SDP leva as
//! credenciais do ICE e não pode aparecer em eventos, logs ou `Debug`.

/// Algo que aconteceu com a publicação.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublisherEvent {
    /// A mídia está chegando ao servidor: a primeira conexão, ou a volta depois de um
    /// `Disconnected`.
    Connected,
    /// O caminho até o servidor parou de responder. A publicação continua tentando e avisa
    /// com um novo `Connected` se ele voltar.
    Disconnected,
    /// A publicação acabou sem que quem a usa pedisse. Nada mais é enviado.
    Failed(FailReason),
    /// Os contadores da publicação, emitidos a cada intervalo de estatísticas.
    Stats(PublishStats),
}

/// Por que a publicação acabou sozinha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailReason {
    /// O servidor de mídia encerrou a sessão.
    Closed,
    /// A biblioteca WebRTC encontrou um erro do qual a sessão não se recupera.
    Engine,
}

/// Contadores da publicação desde o começo da sessão.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PublishStats {
    /// Pacotes de vídeo entregues à rede. Não há confirmação de que chegaram ao servidor: com
    /// a rede muda o número continua crescendo, antes e depois do `Disconnected`.
    pub video_packets: u64,
    /// Pacotes de áudio entregues à rede, sem confirmação de chegada (como `video_packets`).
    pub audio_packets: u64,
    /// Bytes de payload RTP entregues à rede desde o começo da sessão (sem cabeçalhos), sem
    /// confirmação de chegada (como `video_packets`).
    pub bytes: u64,
    /// Taxa de payload no último intervalo de estatísticas, em kbit/s (0 antes do primeiro).
    pub kbps: u32,
    /// Pedidos de quadro-chave que o servidor fez ao vídeo.
    pub keyframe_requests: u64,
    /// Pacotes locais que não foram enviados: chegaram antes da conexão ou depois do fim da
    /// sessão, não eram mídia, passavam de 1500 bytes, vinham de outra origem que a da trilha
    /// nesta sessão ou foram recusados pela fila.
    pub dropped: u64,
    /// Pacotes que o codificador numerou e que nunca chegaram à leitura local: os buracos na
    /// sequência RTP de cada trilha na entrada, as duas trilhas somadas. Deve ficar em zero;
    /// acima de zero quer dizer perda entre o codificador e esta biblioteca.
    pub missing: u64,
    /// Datagramas que o sistema recusou ao enviar para a rede enquanto a sessão estava
    /// conectada (de um `Connected` até o `Disconnected` seguinte). Deve ficar em zero. Antes
    /// da conexão, envios recusados a candidatos que não se alcançam são normais e não contam.
    pub send_failures: u64,
    /// Pacotes repassados que saíram carimbados pela hora em que chegaram, e não pelo tempo de
    /// mídia: as duas trilhas somadas, sem a origem do tempo de mídia ou com o tempo de mídia
    /// adiantado em relação ao relógio (o carimbo nunca passa de agora). Numa transmissão
    /// saudável fica em zero; um valor que cresce quer dizer que a origem do tempo de mídia não
    /// chegou à sessão, ou que o tempo de mídia anda à frente do relógio.
    pub arrival_stamped: u64,
}

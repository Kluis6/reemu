//! Mensagens trocadas entre `emu-session` (pai) e `reemu-core-host` (filho).
//! Corpo serializado com `bincode`; fds (memfd do anel de frame, dma_buf de
//! interop) viajam FORA de banda como `SCM_RIGHTS` — nunca inline aqui.

use domain::core_loader::{ControllerPortState, DiskControlState, SystemAvInfo};
use domain::core_options::CoreOptionDefinition;
use domain::frame_source::{FrameMetadata, SoftwarePixelFormat};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Pai → filho.
#[derive(Debug, Serialize, Deserialize)]
pub enum ToChild {
    /// Carrega o core + a ROM. Mesma convenção de `core_id`/`cores_dir` que
    /// `DesktopCoreLoader::resolve_path` já aceita (id bare resolvido contra
    /// `cores_dir`, ou caminho absoluto direto — os testes usam absoluto).
    /// `initial_option_values` são os valores salvos no DB (o core pede via
    /// `GET_VARIABLE` já durante o load).
    Load {
        core_id: String,
        rom_path: String,
        cores_dir: PathBuf,
        system_dir: PathBuf,
        save_dir: PathBuf,
        initial_option_values: HashMap<String, String>,
        /// Bytes da `.srm` do jogo, se existir — o pai lê o arquivo (ele é
        /// quem sabe o `save_dir`/convenção de nome) e manda junto pra o
        /// filho restaurar ANTES do 1º frame, mesma garantia de ordem que
        /// existia quando os dois lados eram o mesmo processo.
        initial_save_ram: Option<Vec<u8>>,
        /// Modificadores DRM que o Vulkan do pai importa (negociação do
        /// `VK_EXT_image_drm_format_modifier`) — o GBM do interop GL aloca
        /// só com eles. Vazio = pai sem Vulkan / não informou.
        #[serde(default)]
        dmabuf_modifiers: Vec<u64>,
        /// Identidade e extensões do Vulkan do pai pro interop GL → Vulkan
        /// no Windows (B1: o filho só detecta e registra). `None` = pai sem
        /// Vulkan / não informou.
        #[serde(default)]
        // `Box`: sem ele a variante `Load` fica grande demais perto das
        // outras (clippy::large_enum_variant).
        vk_interop: Option<Box<domain::gpu_interop::VkInteropId>>,
        /// C3: core Vulkan roda NESTE processo filho (device próprio), não
        /// in-process no pai — ver `DesktopCoreLoader::vulkan_in_child`.
        #[serde(default)]
        vulkan_in_child: bool,
    },
    SetPaused(bool),
    /// Configura o buffer circular de rewind em RAM deste processo (doc 17, fase 3).
    ConfigureRewind {
        enabled: bool,
        budget_bytes: usize,
        stride: u32,
    },
    /// Liga ou desliga o retrocesso quadro a quadro (atalho de segurar).
    SetRewinding(bool),
    /// Descarta todo o histórico de rewind em RAM.
    ClearRewind,
    /// Define quantos quadros especulativos de Run-Ahead (`0..=2`) rodar em cores de software.
    SetRunAhead(u8),
    /// Consulta o estado atual da bandeja e dos discos registrados pelo core.
    GetDiskState,
    /// Troca para o disco `index` (`0..num_images`) na thread do core.
    SwitchDisk {
        index: u32,
    },
    /// Consulta as portas e subtipos de controle anunciados em `SET_CONTROLLER_INFO`.
    GetControllerPorts,
    /// Altera o dispositivo emulado na porta `port` (`0..4`).
    SetControllerPortDevice {
        port: u32,
        device_id: u32,
    },
    SaveState,
    RestoreState(Vec<u8>),
    /// Lista de cheats do jogo (doc 17): o filho troca a do core.
    SetCheats(Vec<domain::cheats::CheatCode>),
    /// Save RAM (battery) — lida periodicamente pelo pai pra flush em disco.
    GetSaveRam,
    SetSaveRam(Vec<u8>),
    /// Snapshot completo do RetroPad (todas as portas) — enviado toda vez que
    /// o pai reamostra o input (~60Hz), não diffado (mensagem é minúscula).
    Input {
        ports: [PortInput; 4],
    },
    /// Toque na tela (`RETRO_DEVICE_POINTER`, `libretro.h`): o mouse sobre a
    /// imagem do jogo, `x` e `y` em `[-0x7fff, 0x7fff]`. Mandado só quando
    /// muda; fica de fora do netplay.
    Pointer {
        x: i16,
        y: i16,
        pressed: bool,
    },
    /// Evento de teclado físico (`RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK`,
    /// `libretro.h` comando 12) encaminhado a cores que registram o callback.
    KeyboardEvent {
        down: bool,
        keycode: u32,
        character: u32,
        key_modifiers: u16,
    },
    SetCoreOption {
        key: String,
        value: String,
    },
    GetCoreOptions,
    /// Período do monitor medido pelo pai, mandado uma vez por segundo
    /// (tarefa A4 do TASKS). Se bater com o fps do core, o filho casa o
    /// ritmo do `Pacer` com ele (`RateMatch`).
    DisplayPeriod {
        period_ns: u64,
    },
    /// Resposta ao `ToParent::InteropRequest` (B2, Windows): o anel de
    /// imagens Vulkan exportáveis, com os handles NT JÁ duplicados pro
    /// processo do filho (o número vale lá). O filho importa no GL (B3) e
    /// fecha os handles.
    InteropImages {
        width: u32,
        height: u32,
        /// Alocação dedicada (`VkMemoryDedicatedAllocateInfo`): o GL pede
        /// `DEDICATED_MEMORY_OBJECT_EXT` no import.
        dedicated: bool,
        images: Vec<InteropImage>,
        /// `VkImageCreateFlags`/`VkImageUsageFlags` com que o app criou as
        /// imagens: um filho Vulkan recria a `VkImage` com os mesmos
        /// parâmetros pra importar a memória (C3b).
        #[serde(default)]
        image_flags: u32,
        #[serde(default)]
        image_usage: u32,
    },
    /// B5 (Windows): o app terminou de ler o slot `slot` do anel e já
    /// submeteu o `free` dele — o filho pode desenhar nele de novo (e espera
    /// esse `free` no GL antes). Sem este aviso, o GL esperaria um semáforo
    /// sem sinal enviado, o que a spec deixa indefinido.
    InteropSlotFree {
        slot: u32,
    },
    /// Resposta ao `ToParent::D3d11InteropRequest`: o app importou o anel
    /// `width`×`height` e copia de lá na GPU. Os slots voltam pelo mesmo
    /// `InteropSlotFree`. Vale para o anel do D3D11 e do D3D12.
    D3d11InteropReady {
        width: u32,
        height: u32,
    },
    /// Inicia a sessão do RetroAchievements na memória do core já aberto.
    InitAchievements(Box<achievements::RaSessionConfig>),
    /// Entrega ao `rcheevos` a resposta de um `ToParent::RaHttpRequest`.
    RaHttpResponse {
        request_id: u64,
        status_code: i32,
        body: Vec<u8>,
    },
    /// Pai para filho: prepara a partida de netplay no core já carregado (o pai
    /// manda depois do `Load`): papel, sistema, máscara de botões da ficha do
    /// core, servidores STUN e relay opcional (`relay_only` força uso do relay).
    NetplayPrepare {
        request_id: u64,
        session_id: String,
        role: netplay::Role,
        system: String,
        buttons: u16,
        forced_options: Vec<(String, String)>,
        stun_servers: Vec<String>,
        relay: Option<RelayCredentials>,
        relay_only: bool,
    },
    /// Pai para filho: impressão digital e candidatos de rede do outro jogador,
    /// recebidos pelo código de conexão ou pelo servidor de sinalização.
    NetplayPeer {
        fingerprint: String,
        candidates: Vec<String>,
    },
    /// Pai para filho: inicia a partida depois de `NetplayEvent::Connected`.
    /// `input_delay` vazio deixa o motor escolher pelo RTT; `local_port` é a
    /// porta do controle local (0 host, 1 convidado).
    NetplayStart {
        input_delay: Option<u8>,
        local_port: u8,
    },
    /// Pai para filho: o jogador mudou o atraso de input durante a partida (0 a 4).
    NetplaySetInputDelay(u8),
    /// Pai para filho: inverte as portas de controle 0 e 1 entre host e convidado.
    NetplaySwapSides,
    /// Pai para filho: o jogador pausou (`true`) ou retomou (`false`) a partida.
    NetplayPause(bool),
    /// Pai para filho: encerra a partida de netplay pelo motivo dado.
    NetplayStop {
        reason: netplay::EndReason,
    },
    Shutdown,
}

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct PortInput {
    /// Bit N = `libretro_joypad_id` do botão N pressionado.
    pub joypad_mask: u16,
    /// `[esquerdo, direito]`, cada um `(x, y)` em `[-0x8000, 0x7fff]`.
    pub sticks: [(i16, i16); 2],
    /// Pressão de `(L2, R2)` em `[0, 0x7fff]` (0 = solto ou sem analógico).
    pub triggers: (u16, u16),
    /// A vibração desta porta chega a algum lugar (hoje, um convidado de
    /// assento ao vivo): o `set_rumble_state` do core responde `true` só assim.
    pub rumble: bool,
}

/// Filho → pai.
#[derive(Debug, Serialize, Deserialize)]
pub enum ToParent {
    /// Resposta do `Load`. O fd do anel de frame (memfd) viaja junto, fora de
    /// banda, só quando `Ok`.
    Loaded(Result<SystemAvInfo, String>),
    /// Quirks de serialização do core (`domain::core_loader::serialization_quirk`),
    /// mandados logo antes do `Loaded`.
    SerializationQuirks(u64),
    /// Caminho da ROM/imagem extraída em diretório temporário pelo filho (quando
    /// o arquivo original era `.zip`/`.7z`), para o pai reutilizar no hash RA.
    ExtractedContentPath(Option<PathBuf>),
    FrameReady {
        slot: u32,
        meta: FrameMetadata,
        kind: FrameKind,
    },
    AudioBatch {
        samples: Vec<i16>,
        sample_rate: u32,
    },
    /// Atualização de vibração (`RETRO_ENVIRONMENT_GET_RUMBLE_INTERFACE`) em uma porta (`0..4`).
    Rumble {
        port: u8,
        strong: u16,
        weak: u16,
    },
    /// O core mudou fps/sample_rate em runtime (`SET_SYSTEM_AV_INFO`).
    AvInfoChanged {
        fps: f64,
        sample_rate: f64,
    },
    SaveStateResult(Option<Vec<u8>>),
    RestoreStateResult(bool),
    SaveRamResult(Option<Vec<u8>>),
    /// Resultado de restaurar a `.srm` no load (`Some` só se havia arquivo).
    SaveRamRestored(Option<bool>),
    CoreOptionsSnapshot {
        schema: Vec<CoreOptionDefinition>,
        values: HashMap<String, String>,
    },
    SetCoreOptionResult(bool),
    DiskStateResult(Option<DiskControlState>),
    SwitchDiskResult(Result<DiskControlState, String>),
    ControllerPortsResult(Vec<ControllerPortState>),
    SetControllerPortDeviceResult(bool),
    /// Confirmação do `SetPaused`, mandada DEPOIS de aplicar. Tudo que o
    /// filho mandou antes (um `FrameReady` do frame que estava rodando) chega
    /// antes dela no canal — o pai espera por ela, então quando o
    /// `set_paused(true)` retorna não chega mais frame nenhum. Quando `applied`
    /// é `false`, o intervalo anti-pause-spam do `rcheevos` (`rc_client_can_pause`)
    /// recusou a pausa em modo Hardcore pelos próximos `frames_remaining` quadros.
    PausedAck {
        applied: bool,
        frames_remaining: u32,
    },
    /// Erro fatal que não impede o processo de seguir vivo (loga no pai).
    Warn(String),
    /// O contexto GL do filho é compatível com o Vulkan do pai e o interop
    /// está ligado (padrão; `REEMU_GL_INTEROP=0` desliga): o filho quer o anel de imagens
    /// (B2, Windows) do tamanho máximo do core.
    InteropRequest {
        max_w: u32,
        max_h: u32,
        /// C3b: quem vai escrever no anel é um core Vulkan no filho (não o
        /// GL) — o app faz o *acquire* de `VK_QUEUE_FAMILY_EXTERNAL` antes de
        /// amostrar.
        #[serde(default)]
        vulkan: bool,
    },
    /// Cópia zero do Direct3D 11 ou 12 (Windows): o filho criou
    /// `handles.len()` texturas compartilhadas (handles NT, valores no
    /// processo do filho — o app duplica) e pede que o app as importe no
    /// Vulkan. Sem resposta, o filho segue lendo pela CPU.
    D3d11InteropRequest {
        width: u32,
        height: u32,
        /// `DXGI_FORMAT`.
        format: u32,
        handles: Vec<u64>,
        /// Direct3D 12: uma fence compartilhada por slot que o filho sinaliza
        /// depois de copiar o quadro (`ready_fences`) e uma que o app
        /// sinaliza depois de ler (`free_fences`), com o número de usos do
        /// slot como valor. Vazias = Direct3D 11 (keyed mutex).
        #[serde(default)]
        ready_fences: Vec<u64>,
        #[serde(default)]
        free_fences: Vec<u64>,
    },
    /// O core leu o analógico pela 1ª vez (`RETRO_DEVICE_ANALOG`). Mandado
    /// uma vez: a partir daí o pai para de dobrar o stick esquerdo como
    /// d-pad (senão mexer o stick aperta/solta as setas junto).
    AnalogUsed,
    /// Indica se o core carregado registrou `RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK`.
    KeyboardCallbackActive(bool),
    /// O core trocou uma opção dele (`RETRO_ENVIRONMENT_SET_VARIABLE`) — o
    /// pai guarda, pra valer nas próximas sessões.
    CoreOptionSet {
        key: String,
        value: String,
    },
    /// Pedido HTTPS construído pelo `rcheevos` para o processo principal executar.
    RaHttpRequest(achievements::OutboundHttpRequest),
    /// Conjunto de conquistas carregado e sessão iniciada no `rcheevos`.
    RaGameLoaded(Box<achievements::RaLoadedSnapshot>),
    /// Evento em tempo real disparado pelo `rcheevos` (`AchievementTriggered`, etc.).
    RaEvent(Box<achievements::AchievementEvent>),
    /// Filho para pai: impressão digital e candidatos locais, mandados depois de
    /// `NetplayPrepare` (amarrados pelo mesmo `request_id`) para o pai entregar
    /// ao outro jogador.
    NetplayLocal {
        request_id: u64,
        fingerprint: String,
        candidates: Vec<String>,
    },
    /// Filho para pai: evento da partida de netplay (conexão, progresso, stats, fim).
    NetplayEvent(NetplayEvent),
    /// Sessão de conquistas encerrada sem jogo ativo (`RC_NO_GAME_LOADED` ou erro).
    RaSessionInactive,
}

/// Credenciais TURN do relay, entregues pelo pai em `ToChild::NetplayPrepare`.
///
/// O `Debug` mostra só as `urls`: `username` e `credential` saem como
/// `<redigido>`, para um `{:?}` do preparo ou de um comando nunca levar a
/// senha (nem o usuário, que no TURN costuma carregar quem é o jogador) a um
/// log.
#[derive(Clone, Serialize, Deserialize)]
pub struct RelayCredentials {
    /// URLs do servidor TURN (`turn:host:porta`), na ordem de tentativa.
    pub urls: Vec<String>,
    /// Usuário da autenticação de longo prazo do TURN.
    pub username: String,
    /// Senha temporária que acompanha o `username`.
    pub credential: String,
}

impl std::fmt::Debug for RelayCredentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RelayCredentials")
            .field("urls", &self.urls)
            .field("username", &"<redigido>")
            .field("credential", &"<redigido>")
            .finish()
    }
}

/// Caminho de rede escolhido para a partida.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PathKind {
    /// Direto entre os dois, por IPv6.
    Direct6,
    /// Direto entre os dois, por IPv4.
    Direct4,
    /// Pelo relay TURN.
    Relay,
    /// Link de loopback dos testes e do modo de desenvolvimento, sem cifra.
    Loopback,
}

/// O que está sendo transferido entre os jogadores.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransferWhat {
    /// Estado do frame 0 do host, com a SRAM.
    InitialState,
    /// Estado da ressincronização depois de um desync.
    ResyncState,
}

/// Eventos do filho sobre a partida de netplay (`ToParent::NetplayEvent`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum NetplayEvent {
    /// O filho começou a sondar os caminhos de rede.
    Probing,
    /// O filho escolheu o caminho e mediu o RTT.
    PathSelected { kind: PathKind, rtt_ms: u32 },
    /// O filho conectou com o outro jogador e espera `NetplayStart`.
    Connected,
    /// O filho não tem o jogo carregado: o pai precisa abrir o conteúdo do manifesto.
    NeedsLoad {
        options: Vec<(String, String)>,
        manifest: Box<netplay::handshake::Manifest>,
    },
    /// O filho informa o avanço de uma transferência (estado inicial ou ressinc).
    TransferProgress {
        what: TransferWhat,
        received: u64,
        total: u64,
    },
    /// O filho entrou em partida com o atraso de input efetivo.
    Running { input_delay: u8 },
    /// O filho manda os números do HUD a cada segundo.
    Stats(netplay::Stats),
    /// O filho entrou (`true`) ou saiu (`false`) de stall por rollback fundo.
    Stalled(bool),
    /// O filho detectou divergência de checksum no frame dado.
    Desync { frame: u32 },
    /// O filho concluiu a ressincronização depois de um desync.
    Resynced,
    /// O outro jogador pausou (`true`) ou retomou (`false`).
    PeerPaused(bool),
    /// As portas 0 e 1 foram trocadas; `local_port` é a nova porta deste lado (0 = P1, 1 = P2).
    SidesSwapped { local_port: u8 },
    /// O outro jogador saiu da partida.
    PeerLeft,
    /// A partida terminou pelo motivo dado.
    Ended { reason: netplay::EndReason },
    /// Erro do filho no netplay, em texto para o pai mostrar.
    Error(String),
}

#[derive(Debug, Serialize, Deserialize)]
pub enum FrameKind {
    Software {
        pitch: u32,
        format: SoftwarePixelFormat,
    },
    /// Frame de HW render já importado como `dma_buf`. `plane` vem junto (+ o
    /// fd fora de banda) só na 1ª vez que este `slot` aparece — depois o pai
    /// já tem a textura importada e cacheada. No Windows (B5), `slot` é o
    /// índice do anel do interop (`InteropImages`), sem plano nem fence: o
    /// `done` do slot faz o papel da fence.
    Hardware {
        flip_y: bool,
        plane: Option<HwPlaneMeta>,
        /// Uma fence de fim de render (`sync_file`) veio junto, fora de
        /// banda, DEPOIS do fd do plano (se houver). O consumidor espera por
        /// ela antes de amostrar (no lugar do `glFinish` do produtor).
        #[serde(default)]
        sync: bool,
    },
}

/// Espelha `domain::frame_source::DmabufPlaneInfo` sem o `fd` (que viaja fora
/// de banda via `SCM_RIGHTS`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct HwPlaneMeta {
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub offset: u32,
    pub modifier: u64,
    pub fourcc: u32,
}

/// Uma imagem do anel do interop GL → Vulkan (ver `ToChild::InteropImages`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InteropImage {
    /// Handle NT da memória, já válido no processo do filho.
    pub handle: u64,
    /// Tamanho da alocação (o `size` do `glImportMemoryWin32HandleEXT`).
    pub alloc_size: u64,
    /// Handle NT do semáforo que o GL sinaliza quando termina de desenhar
    /// nesta imagem (o app espera antes de amostrar) — B4.
    pub done_sem: u64,
    /// Handle NT do semáforo que o app sinaliza quando termina de ler esta
    /// imagem (o GL espera antes de desenhar de novo) — B4.
    pub free_sem: u64,
    /// `memoryTypeIndex` da alocação: o import Vulkan (C3b) tem que repetir
    /// (VUID-VkMemoryAllocateInfo-allocationSize-01743).
    #[serde(default)]
    pub memory_type: u32,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip<T: Serialize + serde::de::DeserializeOwned>(value: &T) -> T {
        let cfg = bincode::config::standard();
        let bytes = bincode::serde::encode_to_vec(value, cfg).unwrap();
        let (back, read): (T, usize) = bincode::serde::decode_from_slice(&bytes, cfg).unwrap();
        assert_eq!(read, bytes.len());
        back
    }

    #[test]
    fn relay_debug_hides_the_username_and_the_credential() {
        let relay = RelayCredentials {
            urls: vec!["turn:relay.exemplo:3478".into()],
            username: "1700000000:jogador-secreto".into(),
            credential: "senha-secreta".into(),
        };
        let msg = ToChild::NetplayPrepare {
            request_id: 7,
            session_id: "s1".into(),
            role: netplay::Role::Host,
            system: "snes".into(),
            buttons: 0x0fff,
            forced_options: Vec::new(),
            stun_servers: Vec::new(),
            relay: Some(relay.clone()),
            relay_only: true,
        };
        for shown in [
            format!("{relay:?}"),
            format!("{msg:?}"),
            format!("{msg:#?}"),
        ] {
            assert!(shown.contains("turn:relay.exemplo:3478"), "{shown}");
            assert!(shown.contains("<redigido>"), "{shown}");
            assert!(!shown.contains("secret"), "{shown}");
        }
        let back = round_trip(&relay);
        assert_eq!(back.username, relay.username, "o fio leva o usuário");
        assert_eq!(back.credential, relay.credential, "e a senha");
    }

    #[test]
    fn netplay_messages_round_trip_through_bincode() {
        let to_child = ToChild::NetplayPrepare {
            request_id: 42,
            session_id: "s1".into(),
            role: netplay::Role::Guest,
            system: "snes".into(),
            buttons: 0x0fff,
            forced_options: vec![("sameboy_rtc".into(), "accurate".into())],
            stun_servers: vec![
                "stun.cloudflare.com:3478".into(),
                "stun.l.google.com:19302".into(),
            ],
            relay: None,
            relay_only: false,
        };
        let ToChild::NetplayPrepare {
            request_id,
            session_id,
            role,
            system,
            buttons,
            forced_options,
            stun_servers,
            relay,
            relay_only,
        } = round_trip(&to_child)
        else {
            panic!("variante trocada no caminho");
        };
        assert_eq!(request_id, 42);
        assert_eq!(session_id, "s1");
        assert_eq!(role, netplay::Role::Guest);
        assert_eq!(system, "snes");
        assert_eq!(buttons, 0x0fff);
        assert_eq!(
            forced_options,
            vec![("sameboy_rtc".to_owned(), "accurate".to_owned())]
        );
        assert_eq!(
            stun_servers,
            ["stun.cloudflare.com:3478", "stun.l.google.com:19302"]
        );
        assert!(relay.is_none());
        assert!(!relay_only);

        let ev = ToParent::NetplayEvent(NetplayEvent::PathSelected {
            kind: PathKind::Direct6,
            rtt_ms: 23,
        });
        assert!(matches!(
            round_trip(&ev),
            ToParent::NetplayEvent(NetplayEvent::PathSelected {
                kind: PathKind::Direct6,
                rtt_ms: 23
            })
        ));

        // `NeedsLoad` leva o manifesto numa `Box`.
        let manifest = netplay::handshake::Manifest {
            system: "snes".into(),
            rom_size: 1_048_576,
            crc32: 0xdead_beef,
            md5: "0123456789abcdef0123456789abcdef".into(),
            sha1: Some("0123456789abcdef0123456789abcdef01234567".into()),
            bios: vec![("bios.bin".into(), "fedcba9876543210fedcba9876543210".into())],
        };
        let ev = ToParent::NetplayEvent(NetplayEvent::NeedsLoad {
            options: vec![("snes9x_region".into(), "auto".into())],
            manifest: Box::new(manifest.clone()),
        });
        let ToParent::NetplayEvent(NetplayEvent::NeedsLoad {
            options,
            manifest: back,
        }) = round_trip(&ev)
        else {
            panic!("variante trocada no caminho");
        };
        assert_eq!(options, [("snes9x_region".to_string(), "auto".to_string())]);
        assert_eq!(*back, manifest);

        let stats = netplay::Stats {
            frame: 1_234,
            rtt_us: 41_000,
            rollback_frames_avg: 1.5,
            rollback_max: 7,
            stalls: 2,
            resyncs: 1,
            input_delay: 2,
            drift_frames: -0.25,
            silent_us: 16_667,
            dropped_packets: 3,
        };
        let ToParent::NetplayEvent(NetplayEvent::Stats(back)) =
            round_trip(&ToParent::NetplayEvent(NetplayEvent::Stats(stats)))
        else {
            panic!("variante trocada no caminho");
        };
        assert_eq!(back, stats);
    }
}

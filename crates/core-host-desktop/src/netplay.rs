//! Anfitrião do motor de netplay no filho (`reemu-core-host`). O
//! [`NetplayHost`] é dono da [`Session`] do motor e do [`Link`] com o outro
//! jogador; a cada período de frame, [`NetplayHost::frame`] drena o link, chama
//! o `tick` e transforma cada [`Action`] numa chamada ao [`DesktopCore`]. O
//! motor não faz I/O e o core não sabe que há rede: este módulo é a ponte.
//!
//! Mapa ação → core (a doc de [`Action`] na crate `netplay` é a fonte):
//! - `SaveState { frame }`: `serialize_rewind_into` (contexto RUNAHEAD) no buffer
//!   de `Session::ring_slot(frame)`, dimensionado por `rewind_serialize_size` a
//!   cada vez (um core `CORE_VARIABLE_SIZE` muda de tamanho).
//! - `LoadState { frame }`: `restore_rewind_state(Session::state_bytes(frame))`;
//!   estado fora do anel é falha (`RingMiss`).
//! - `RunFrame { inputs, live }`: `retropad().set_mask` nas portas 0 e 1, com os
//!   botões fora de `buttons` zerados de novo (R1: o input remoto também é
//!   mascarado ao chegar; os bits 16 a 31 são reservados, D203); depois
//!   `next_frame` (ao vivo: imagem e som saem em [`FrameOutcome::Live`]) ou
//!   `run_headless_frame`. Os dois rodam com o `reference` do core.
//! - `Checksum { frame }`: xxh32 da RAM do sistema ou, sem ela, do estado
//!   serializado em contexto normal (`checksum_source`) → `report_checksum`.
//! - `ServeInitialState` (host): `serialize_state` e `save_ram` → [`pack_initial`]
//!   → `provide_initial_state(0, ..)` com as opções da config (D204: o frame 0
//!   leva a SRAM).
//! - `ServeResync { frame }` (host): o mesmo pacote, já no estado do frame
//!   servido → `provide_resync_state`. O convidado recebe os dois pelo mesmo
//!   `LoadExternalState`, então o formato é um só.
//! - `LoadExternalState` (convidado): [`unpack_initial`]; na primeira vez, guarda a
//!   SRAM própria; `restore_state` (contexto normal) e `restore_save_ram` com a
//!   do host.
//! - `LookUpContent(m)` (convidado): `provide_content(Some(manifesto local))` se
//!   `md5` e `rom_size` batem com [`manifest_for`], senão `None`.
//! - `ApplyOptions` (convidado): `set_core_option` por par; chave que o core não
//!   aceita vai ao log e a partida segue (D219: a ressinc é a rede de segurança).
//! - `Send` → `dgram_tx`; `SendControl` → `encode_control` → `ctrl_tx`.
//! - `Slowdown(f)` → `FrameOutcome::Live.slowdown`; `Stall` → [`FrameOutcome::Stalled`].
//! - `Notify(n)` → o `NetplayEvent` correspondente ([`event_for`]); `Ended(r)` →
//!   a SRAM do convidado volta ao core e sai [`FrameOutcome::Ended`].
//!
//! As ações que `report_checksum` e os `provide_*` devolvem rodam antes das que
//! restavam no lote (contrato do motor). Toda falha (o core recusou um estado,
//! o link caiu, mensagem de controle ilegível) vira `NetplayEvent::Error` e
//! `Session::leave`, que manda o `Bye` ao par; o resto do lote é descartado.
//! Depois do fim, falha do link é esperada e só vai ao log.
//!
//! Um período ([`NetplayHost::frame`]): o que ficou das chamadas sem core
//! (`leave`, `set_paused`, `set_input_delay`, `start`), o que o portão do
//! `start` segurava, o controle, os datagramas, os erros do link, o `tick` com
//! o input local, o evento `Running` na entrada da partida e os `Stats` a cada
//! 1 s. O relógio do motor é `started.elapsed()` em microssegundos.
//!
//! Portão do `NetplayStart` ([`StartGate`]): o `new` já começa o handshake,
//! mas a partida só entra depois do `start` deste lado. O host segura o
//! `ServeInitialState` e o convidado segura o `Control::State` (e o que vier
//! depois dele, até [`MAX_HELD`] controles fora os `InputDelay`, e até 64 MiB
//! no total) até o próprio `start`; o `Bye` passa sempre. O `tick` segue nos
//! dois lados (no handshake ele só manda Ping), então o par não vê silêncio, e
//! o `frame` devolve `Stalled` enquanto espera.
//!
//! Save do convidado (D214): o convidado guarda a própria SRAM no primeiro
//! `LoadExternalState`, joga com a do host e, no fim (qualquer motivo,
//! inclusive `leave`), devolve a própria ao core antes de entregar o
//! `FrameOutcome::Ended`. Enquanto isso, a SRAM que o pai lê para o `.srm`
//! ([`NetplayHost::disk_save_ram`]) é a própria, não a da partida. As opções
//! do core também voltam: o convidado jogou com as do host (`ApplyOptions`) e,
//! no fim, o core volta aos valores de antes do handshake (lidos no
//! `NetplayPeer`). Se o core recusar a SRAM própria de volta, o anfitrião a
//! entrega ao laço ([`NetplayHost::take_unrestored_sram`]), que segue
//! respondendo o `GetSaveRam` com ela até o próximo `Load`.
//!
//! O laço do filho (`main.rs`), do `NetplayPeer` ao fim, chama
//! [`NetplayHost::frame`] a cada período no lugar do frame normal e tranca o
//! que mudaria o jogo de um lado só: `SaveState` responde `None` e
//! `RestoreState` responde `false`; `SetCheats`, `ConfigureRewind`,
//! `SetRewinding`, `ClearRewind`, `SetSaveRam` e `SetCoreOption` respondem
//! `Warn` (e `SetCoreOptionResult(false)`); o rewind é desligado e limpo no
//! `start`; o `RateMatch` fica desligado (D216) e o período do `Pacer` é o do core,
//! esticado pelo `slowdown`; o `Input` do pai vira [`NetplayHost::set_local_input`]
//! no lugar de `apply_input`, e o `SetPaused` vira [`NetplayHost::set_paused`].
//! Todo fim pedido pelo laço (`NetplayStop`, `Load`, `Shutdown`) passa por
//! [`NetplayHost::close`], que manda o `Bye` e devolve a SRAM antes de o
//! anfitrião ser derrubado.
//!
//! Só para teste: `REEMU_NETPLAY_TEST_DROP_AFTER=<frame>` no ambiente do
//! filho, lida uma vez no `NetplayPeer` ([`LinkCut::from_env`]), corta o link
//! de loopback nas duas direções depois do frame ao vivo `<frame>` e para
//! sempre: o motor deste lado e o do outro veem o par sumir (stall e, sem
//! pacote por 15 s, `PeerLost`). Sem a variável, nada muda; um valor que não é
//! número de frame vira `Warn` ao pai e a partida segue sem corte.

use core_ipc::NetplayEvent;
use core_loader_desktop::DesktopCore;
use domain::frame_source::{Frame as CoreFrame, FrameSource};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use library_scan::FileRomHasher;
use netplay::checksum::{checksum_source, xxh32, ChecksumSource};
use netplay::handshake::{Hello, Manifest};
use netplay::proto::{decode_control, encode_control, Control, ProtoError};
use netplay::{
    Action, Config, EndReason, Frame, Input, Notice, Role, Session, State, MAX_PORTS, MAX_ROLLBACK,
    PROTOCOL_VERSION,
};
use netplay_link::{Link, LinkError, MAX_CONTROL_BYTES};
use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::TryRecvError;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Intervalo dos `Stats` para o pai.
const STATS_EVERY: Duration = Duration::from_secs(1);

/// Mensagens lidas de cada canal por período: um par que inunda o link não
/// prende o laço, e o resto fica no canal para o período seguinte.
const MAX_DRAIN: usize = 64;

/// Candidatos aceitos do outro jogador.
const MAX_CANDIDATES: usize = 16;

/// Período de frame usado quando o fps da config não serve (60 fps).
const FALLBACK_FRAME_US: u32 = 16_667;

/// Controles que o convidado segura antes do próprio `start`, fora os
/// `InputDelay`. Um host de verdade manda o `State` e o `Ready`; mais que isso
/// é um par enchendo a memória (cada controle pode ter até 64 MiB). O
/// `InputDelay` não conta aqui: o host pode mudar o atraso quantas vezes
/// quiser enquanto espera o convidado, e cada mudança é um controle. Ele conta
/// no teto em bytes, [`MAX_HELD_BYTES`].
const MAX_HELD: usize = 8;

/// Teto, em bytes, de tudo o que o convidado segura antes do próprio `start`
/// ([`held_cost`]): o de uma mensagem de controle.
const MAX_HELD_BYTES: usize = MAX_CONTROL_BYTES;

/// Variável só de teste que corta o link depois de um frame ao vivo.
const TEST_DROP_AFTER: &str = "REEMU_NETPLAY_TEST_DROP_AFTER";

/// O que o filho sabe do jogo aberto e da partida pedida.
pub struct NetplayConfig {
    pub role: Role,
    pub session_id: String,
    /// `system_id` do catálogo: o manifesto e a tabela de BIOS.
    pub system: String,
    /// Botões verificados do core (`NetplayVerified::buttons`, R1).
    pub buttons: u16,
    pub core_id: String,
    pub library_version: String,
    pub rom_path: String,
    pub system_dir: PathBuf,
    pub fps: f64,
    pub sample_rate: f64,
    /// `serialization_quirks()` do core carregado.
    pub quirks: u64,
    /// Opções do core: o host as manda no handshake.
    pub options: Vec<(String, String)>,
}

/// O que um período de frame produziu.
pub enum FrameOutcome {
    /// Rodou o frame ao vivo: imagem (se o core produziu), som e a fração a
    /// somar ao período do `Pacer` (0,0 a 0,02).
    Live {
        frame: Option<CoreFrame>,
        audio: Vec<i16>,
        slowdown: f32,
    },
    /// Nenhum frame ao vivo neste período: handshake, pausa, stall ou ressinc.
    Stalled,
    /// A partida acabou; a SRAM do convidado já voltou ao core.
    Ended(EndReason),
}

/// Motivo de uma falha do anfitrião; o texto vai ao pai em `NetplayEvent::Error`.
#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("core com render por hardware não joga online: o rollback re-simula sem saída")]
    HardwareRender,
    #[error("o core não serializa o estado: sem savestate não há rollback")]
    NoSavestate,
    #[error("não deu para ler a ROM ou a BIOS: {0}")]
    Content(io::Error),
    #[error("o core não salvou o estado do frame {0}")]
    SaveState(Frame),
    #[error("o estado do frame {0} não está no anel (RingMiss)")]
    RingMiss(Frame),
    #[error("o core recusou o estado do frame {0}")]
    LoadState(Frame),
    #[error("o core não rodou o frame {0} sem saída")]
    Headless(Frame),
    #[error("o core não expõe mais a RAM do sistema (checksum do frame {0})")]
    NoSystemRam(Frame),
    #[error("o core não serializou o estado")]
    Serialize,
    #[error("estado recebido ilegível: {0}")]
    Unpack(String),
    #[error("o core recusou o estado recebido do frame {0}")]
    Restore(Frame),
    #[error("a SRAM do host não coube no core")]
    HostSram,
    #[error("a SRAM do convidado não voltou ao core")]
    OwnSram,
    #[error("o link com o outro jogador caiu")]
    LinkClosed,
    #[error("link: {0}")]
    Link(LinkError),
    #[error("mensagem de controle ilegível: {0}")]
    Decode(ProtoError),
    #[error("porta local {asked} pedida, mas o papel joga na porta {fixed}")]
    Port { asked: u8, fixed: usize },
    #[error(
        "o host mandou mais de {MAX_HELD} controles, ou mais de 64 MiB, antes do início da partida"
    )]
    HeldOverflow,
}

/// O que um período produziu até aqui.
#[derive(Default)]
struct Progress {
    /// O frame ao vivo e o som dele.
    live: Option<(Option<CoreFrame>, Vec<i16>)>,
    slowdown: f32,
}

/// Custo de um controle guardado no portão: o tamanho dele no fio, nunca
/// menos que o lugar que ele ocupa na fila. Sem o piso, um `InputDelay` (3 B
/// no fio) contaria quase nada, e milhões deles passariam do teto em memória
/// sem passar do teto em bytes.
fn held_cost(wire_len: usize) -> usize {
    wire_len.max(std::mem::size_of::<Control>())
}

/// Portão do `NetplayStart`: a partida espera o `NetplayStart` deste lado,
/// enquanto o handshake e o Ping seguem correndo. O host segura o
/// `ServeInitialState`; o convidado segura o `Control::State` do host e tudo o
/// que vem depois dele, em ordem, até [`MAX_HELD`] controles (os `InputDelay`
/// não contam) e [`MAX_HELD_BYTES`] no total. O `Bye` passa sempre. O `tick`
/// continua (no handshake ele só manda Ping e conta o silêncio, não roda
/// frame), então o par não vê silêncio enquanto um lado espera o outro.
struct StartGate {
    open: bool,
    /// Só o convidado segura controles: o host não recebe estado.
    holds_controls: bool,
    /// Host: o motor pediu o estado inicial antes do `start`.
    serve_pending: bool,
    /// Convidado: o `State` do host e o que chegou depois dele.
    held: VecDeque<Control>,
    /// Guardados que contam em [`MAX_HELD`] (todos menos os `InputDelay`).
    held_counted: usize,
    /// Soma de [`held_cost`] dos guardados.
    held_bytes: usize,
}

impl StartGate {
    fn new(role: Role) -> Self {
        Self {
            open: false,
            holds_controls: role == Role::Guest,
            serve_pending: false,
            held: VecDeque::new(),
            held_counted: 0,
            held_bytes: 0,
        }
    }

    /// Controle do par, com o tamanho dele no fio: `Some` entra no motor
    /// agora, `None` ficou guardado. Passar de [`MAX_HELD`] guardados (fora
    /// os `InputDelay`) ou de [`MAX_HELD_BYTES`] é falha.
    fn admit(&mut self, msg: Control, wire_len: usize) -> Result<Option<Control>, Failure> {
        let hold = self.holds_controls
            && !self.open
            && !matches!(msg, Control::Bye { .. })
            && (!self.held.is_empty() || matches!(msg, Control::State { .. }));
        if !hold {
            return Ok(Some(msg));
        }
        let counted = !matches!(msg, Control::InputDelay { .. });
        let bytes = self.held_bytes.saturating_add(held_cost(wire_len));
        if (counted && self.held_counted >= MAX_HELD) || bytes > MAX_HELD_BYTES {
            return Err(Failure::HeldOverflow);
        }
        self.held_counted += usize::from(counted);
        self.held_bytes = bytes;
        self.held.push_back(msg);
        Ok(None)
    }

    /// Host: `true` se o `ServeInitialState` tem de esperar o `start`.
    fn defer_serve(&mut self) -> bool {
        if self.open {
            return false;
        }
        self.serve_pending = true;
        true
    }

    fn open(&mut self) {
        self.open = true;
    }

    /// Aberto: o que esperava (o pedido do estado inicial e os controles
    /// guardados, em ordem), uma vez só. Fechado: nada.
    fn take_released(&mut self) -> (bool, Vec<Control>) {
        if !self.open {
            return (false, Vec::new());
        }
        let serve = std::mem::take(&mut self.serve_pending);
        self.held_counted = 0;
        self.held_bytes = 0;
        (serve, std::mem::take(&mut self.held).into())
    }
}

/// Corte de teste do link (`REEMU_NETPLAY_TEST_DROP_AFTER`): o interruptor do
/// `LoopbackLink` e o frame ao vivo depois do qual ele liga.
pub struct LinkCut {
    after: Frame,
    switch: Arc<AtomicBool>,
}

impl LinkCut {
    /// Lê a variável (uma vez, no `NetplayPeer`). Sem ela, `Ok(None)`; com um
    /// valor que não é número de frame, `Err` com o aviso para o pai, e a
    /// partida segue sem corte.
    pub fn from_env() -> Result<Option<Self>, String> {
        let Some(raw) = std::env::var_os(TEST_DROP_AFTER) else {
            return Ok(None);
        };
        let after = raw.to_str().and_then(parse_drop_after).ok_or_else(|| {
            format!("{TEST_DROP_AFTER}={raw:?} não é um número de frame; ignorada")
        })?;
        Ok(Some(Self {
            after,
            switch: Arc::new(AtomicBool::new(false)),
        }))
    }

    /// O interruptor, para o `connect` do link.
    pub fn switch(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.switch)
    }
}

/// O frame de `REEMU_NETPLAY_TEST_DROP_AFTER`; espaços em volta não contam.
fn parse_drop_after(raw: &str) -> Option<Frame> {
    raw.trim().parse().ok()
}

/// A sessão de netplay deste lado, ligada ao core e ao link.
pub struct NetplayHost {
    session: Session,
    link: Link,
    cfg: NetplayConfig,
    /// Manifesto do conteúdo aberto: o do host no handshake, o que o convidado
    /// compara no `LookUpContent`.
    manifest: Manifest,
    /// Porta do controle local no motor (D203).
    local_port: usize,
    has_system_ram: bool,
    /// Input local do próximo `tick`, já mascarado por `buttons`.
    local_mask: Input,
    /// Atraso pedido no `start`, à espera de valer (o convidado só pede já na partida).
    wanted_delay: Option<u8>,
    /// A partida só começa depois do `start` deste lado.
    gate: StartGate,
    /// Convidado: a SRAM própria, guardada no primeiro `LoadExternalState`.
    guest_sram: Option<Vec<u8>>,
    guest_sram_saved: bool,
    /// Convidado: a SRAM própria que o core recusou de volta no fim, para o
    /// laço ([`NetplayHost::take_unrestored_sram`]).
    unrestored_sram: Option<Vec<u8>>,
    /// Teste: corta o link depois de um frame ao vivo (`REEMU_NETPLAY_TEST_DROP_AFTER`).
    cut: Option<LinkCut>,
    running_sent: bool,
    finished: bool,
    /// Ações das chamadas sem core, para o próximo período.
    pending: Vec<Action>,
    /// Falhas das chamadas sem `emit`, para o próximo período.
    pending_failures: Vec<Failure>,
    started: Instant,
    last_stats: Instant,
}

impl NetplayHost {
    /// Monta a sessão do motor (D203: o host na porta 0, o convidado na 1), o
    /// `Hello` por [`hello_for`] e o manifesto por [`manifest_for`], e começa o
    /// handshake (`Session::begin`, que manda o `Hello`). `cut` é só de teste:
    /// o interruptor do `link` e o frame depois do qual ele liga.
    pub fn new(
        cfg: NetplayConfig,
        link: Link,
        cut: Option<LinkCut>,
        core: &mut DesktopCore,
    ) -> Result<Self, String> {
        // `set_headless` recusa core de render por hardware, que não tem o
        // frame sem saída da re-simulação.
        if !core.set_headless(false) {
            return Err(Failure::HardwareRender.to_string());
        }
        let state_size = core.rewind_serialize_size();
        let hello_size = u32::try_from(state_size)
            .ok()
            .filter(|&size| size > 0)
            .ok_or_else(|| Failure::NoSavestate.to_string())?;
        let manifest = manifest_for(&cfg).map_err(|e| Failure::Content(e).to_string())?;
        let has_system_ram = core.system_ram().is_some();
        let local_port = port_for(cfg.role);
        let session = Session::new(Config {
            role: cfg.role,
            local_port,
            ports: MAX_PORTS,
            input_delay: None,
            frame_us: frame_us(cfg.fps),
            state_size_hint: state_size,
            has_system_ram,
            max_rollback: MAX_ROLLBACK,
            manifest: manifest.clone(),
            options: cfg.options.clone(),
        });
        let hello = hello_for(&cfg, hello_size);
        log::info!(
            "netplay: sessão {} como {:?}, estado de {state_size} B",
            cfg.session_id,
            cfg.role
        );
        let gate = StartGate::new(cfg.role);
        let now = Instant::now();
        let mut host = Self {
            session,
            link,
            cfg,
            manifest,
            local_port,
            has_system_ram,
            local_mask: 0,
            wanted_delay: None,
            gate,
            guest_sram: None,
            guest_sram_saved: false,
            unrestored_sram: None,
            cut,
            running_sent: false,
            finished: false,
            pending: Vec::new(),
            pending_failures: Vec::new(),
            started: now,
            last_stats: now,
        };
        let mut out = Vec::new();
        host.session.begin(hello, host.now_us(), &mut out);
        host.run_detached(out);
        Ok(host)
    }

    /// `NetplayStart`: abre o portão da partida ([`StartGate`]). Antes dele o
    /// handshake corre, mas o host não serve o estado inicial e o convidado não
    /// o carrega, então nenhum frame roda. O motor fixa a porta local no `new`,
    /// antes do `Hello` (D203): uma porta diferente da do papel encerra com
    /// erro, sem abrir o portão, em vez de trocar os controles em silêncio. O
    /// atraso pedido vale no host no período seguinte, antes de servir o estado;
    /// no convidado vira pedido ao host quando a partida começa (o motor só
    /// aceita o pedido dele na partida).
    pub fn start(&mut self, input_delay: Option<u8>, local_port: u8) {
        if usize::from(local_port) != self.local_port {
            self.pending_failures.push(Failure::Port {
                asked: local_port,
                fixed: self.local_port,
            });
            return;
        }
        self.wanted_delay = input_delay;
        self.gate.open();
    }

    /// Input local dos próximos frames: o `joypad_mask` do primeiro controle
    /// do jogador, que entra no motor só com os botões verificados do core (R1).
    pub fn set_local_input(&mut self, mask: u16) {
        self.local_mask = mask_input(mask, self.cfg.buttons);
    }

    /// `NetplaySetInputDelay`: no host vale na hora; no convidado é pedido ao host.
    pub fn set_input_delay(&mut self, frames: u8) {
        let mut out = Vec::new();
        self.session.set_input_delay(frames, &mut out);
        self.run_detached(out);
    }

    /// `NetplayPause`: pausa ou retoma a partida dos dois lados.
    pub fn set_paused(&mut self, on: bool) {
        let mut out = Vec::new();
        self.session.set_paused(on, &mut out);
        self.run_detached(out);
    }

    /// Sai da partida e fecha o período: o `Bye` sai já, a SRAM própria do
    /// convidado e as opções de antes voltam ao core, e os avisos do fim saem
    /// por `emit`. Devolve o motivo; o laço manda o `NetplayEvent::Ended` e só
    /// então derruba o anfitrião (o `Drop` sozinho não manda o `Bye`).
    pub fn close(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
    ) -> EndReason {
        self.leave();
        match self.frame(core, emit) {
            FrameOutcome::Ended(reason) => reason,
            // O `leave` deixa a sessão em `Ended` (o motor encerra na hora), e
            // o `frame` lê o fim do estado antes de devolver qualquer outra
            // coisa: este braço não acontece.
            FrameOutcome::Live { .. } | FrameOutcome::Stalled => EndReason::LocalLeft,
        }
    }

    /// A SRAM que o pai pode gravar no `.srm` deste lado: a do core, menos no
    /// convidado depois que a do host entrou, quando é a própria guardada
    /// (D214). Assim o `GetSaveRam` do `unload` no meio da partida nunca grava
    /// o save do host no do convidado.
    pub fn disk_save_ram(&self, core: &DesktopCore) -> Option<Vec<u8>> {
        if self.guest_sram_saved && !self.finished {
            self.guest_sram.clone()
        } else {
            core.save_ram()
        }
    }

    /// Depois do fim: a SRAM própria do convidado que o core recusou de volta,
    /// se foi o caso (uma vez). O laço responde o `GetSaveRam` com ela até o
    /// próximo `Load`; sem isso, o `.srm` do convidado receberia a SRAM que
    /// ficou no core, a do host (D214).
    pub fn take_unrestored_sram(&mut self) -> Option<Vec<u8>> {
        self.unrestored_sram.take()
    }

    /// Sai da partida: o `Bye` sai já; o `FrameOutcome::Ended` sai no próximo
    /// [`NetplayHost::frame`], que devolve a SRAM do convidado ao core antes.
    fn leave(&mut self) {
        let mut out = Vec::new();
        self.session.leave(&mut out);
        self.run_detached(out);
    }

    /// Um período de frame: drena o link, `tick`, executa as ações. Emite
    /// eventos ao pai por `emit`.
    pub fn frame(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
    ) -> FrameOutcome {
        let now = self.now_us();
        let mut progress = Progress::default();
        for why in std::mem::take(&mut self.pending_failures) {
            self.fail(core, emit, why, &mut progress);
        }
        let pending = std::mem::take(&mut self.pending);
        self.run(core, emit, pending, &mut progress);
        self.apply_wanted_delay(core, emit, &mut progress);
        self.release_gate(core, emit, now, &mut progress);
        self.drain_control(core, emit, now, &mut progress);
        self.drain_datagrams(core, emit, now, &mut progress);
        self.drain_errors(core, emit, &mut progress);
        if !self.ended() {
            let mut out = Vec::new();
            self.session.tick(self.local_mask, now, &mut out);
            self.run(core, emit, out, &mut progress);
        }

        if let State::Ended(reason) = self.session.state() {
            let reason = reason.clone();
            self.finish(core, emit, &reason);
            return FrameOutcome::Ended(reason);
        }
        if in_match(self.session.state()) {
            if !self.running_sent {
                self.running_sent = true;
                emit(NetplayEvent::Running {
                    input_delay: self.session.stats().input_delay,
                });
            }
            if self.last_stats.elapsed() >= STATS_EVERY {
                self.last_stats = Instant::now();
                emit(NetplayEvent::Stats(self.session.stats()));
            }
        }
        match progress.live {
            Some((frame, audio)) => FrameOutcome::Live {
                frame,
                audio,
                slowdown: progress.slowdown,
            },
            None => FrameOutcome::Stalled,
        }
    }

    fn now_us(&self) -> u64 {
        self.started.elapsed().as_micros() as u64
    }

    fn ended(&self) -> bool {
        matches!(self.session.state(), State::Ended(_))
    }

    /// O atraso do `start`: o host aplica em qualquer fase; o convidado, na partida.
    fn apply_wanted_delay(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
        progress: &mut Progress,
    ) {
        let ready = self.cfg.role == Role::Host || in_match(self.session.state());
        let Some(frames) = self.wanted_delay.filter(|_| ready) else {
            return;
        };
        self.wanted_delay = None;
        let mut out = Vec::new();
        self.session.set_input_delay(frames, &mut out);
        self.run(core, emit, out, progress);
    }

    /// Depois do `start`: o estado inicial que o host segurou e os controles
    /// que o convidado guardou, na ordem em que chegaram.
    fn release_gate(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
        now: u64,
        progress: &mut Progress,
    ) {
        if self.ended() {
            return;
        }
        let (serve, held) = self.gate.take_released();
        if serve {
            self.run(core, emit, vec![Action::ServeInitialState], progress);
        }
        for msg in held {
            if self.ended() {
                return;
            }
            let mut out = Vec::new();
            self.session.receive_control(msg, now, &mut out);
            self.run(core, emit, out, progress);
        }
    }

    fn drain_control(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
        now: u64,
        progress: &mut Progress,
    ) {
        for _ in 0..MAX_DRAIN {
            if self.ended() {
                return;
            }
            let bytes = match self.link.ctrl_rx.try_recv() {
                Ok(bytes) => bytes,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    return self.fail(core, emit, Failure::LinkClosed, progress);
                }
            };
            match decode_control(&bytes) {
                Ok(msg) => match self.gate.admit(msg, bytes.len()) {
                    Ok(Some(msg)) => {
                        let mut out = Vec::new();
                        self.session.receive_control(msg, now, &mut out);
                        self.run(core, emit, out, progress);
                    }
                    Ok(None) => {}
                    Err(why) => return self.fail(core, emit, why, progress),
                },
                Err(e) => return self.fail(core, emit, Failure::Decode(e), progress),
            }
        }
    }

    fn drain_datagrams(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
        now: u64,
        progress: &mut Progress,
    ) {
        for _ in 0..MAX_DRAIN {
            if self.ended() {
                return;
            }
            match self.link.dgram_rx.try_recv() {
                Ok(bytes) => {
                    let mut out = Vec::new();
                    self.session.receive(&bytes, now, &mut out);
                    self.run(core, emit, out, progress);
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    return self.fail(core, emit, Failure::LinkClosed, progress);
                }
            }
        }
    }

    fn drain_errors(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
        progress: &mut Progress,
    ) {
        while let Ok(err) = self.link.errors.try_recv() {
            self.fail(core, emit, Failure::Link(err), progress);
        }
    }

    /// Executa um lote em ordem. As ações que uma ação devolve (os `provide_*`
    /// e o `report_checksum`) entram na frente do que restava; uma falha
    /// descarta o resto do lote e sai da partida.
    fn run(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
        actions: Vec<Action>,
        progress: &mut Progress,
    ) {
        let mut queue = VecDeque::from(actions);
        while let Some(action) = queue.pop_front() {
            let mut follow = Vec::new();
            match self.apply(core, emit, action, &mut follow, progress) {
                Ok(()) => {
                    for next in follow.into_iter().rev() {
                        queue.push_front(next);
                    }
                }
                Err(why) => {
                    queue.clear();
                    self.fail(core, emit, why, progress);
                }
            }
        }
    }

    /// Avisa o pai e sai da partida. Depois do fim, só registra: o `Bye` que
    /// não saiu porque o link caiu não é notícia.
    fn fail(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
        why: Failure,
        progress: &mut Progress,
    ) {
        if self.ended() {
            log::debug!("netplay: depois do fim: {why}");
            return;
        }
        log::warn!("netplay: {why}");
        emit(NetplayEvent::Error(why.to_string()));
        let mut out = Vec::new();
        self.session.leave(&mut out);
        self.run(core, emit, out, progress);
    }

    /// Lote de uma chamada sem core (`new`, `leave`, `set_paused`,
    /// `set_input_delay`): o que vai ao link sai já, para o `Bye` não esperar
    /// o próximo período; o resto (avisos, o `Ended`) fica para o `frame`.
    fn run_detached(&mut self, actions: Vec<Action>) {
        for action in actions {
            let sent = match action {
                Action::Send(bytes) => self.link.dgram_tx.send(bytes).is_ok(),
                Action::SendControl(msg) => self.link.ctrl_tx.send(encode_control(&msg)).is_ok(),
                other => {
                    self.pending.push(other);
                    true
                }
            };
            if !sent {
                self.pending_failures.push(Failure::LinkClosed);
            }
        }
    }

    /// Uma ação do motor vira chamadas ao core ou ao link.
    fn apply(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
        action: Action,
        follow: &mut Vec<Action>,
        progress: &mut Progress,
    ) -> Result<(), Failure> {
        match action {
            Action::SaveState { frame } => self.save_state(core, frame),
            Action::LoadState { frame } => {
                let bytes = self
                    .session
                    .state_bytes(frame)
                    .ok_or(Failure::RingMiss(frame))?;
                if core.restore_rewind_state(bytes) {
                    Ok(())
                } else {
                    Err(Failure::LoadState(frame))
                }
            }
            Action::RunFrame {
                frame,
                inputs,
                live,
            } => self.run_frame(core, frame, inputs, live, progress),
            Action::Checksum { frame } => {
                let checksum = self.checksum(core, frame)?;
                self.session.report_checksum(frame, checksum, follow);
                Ok(())
            }
            Action::ServeInitialState => {
                if self.gate.defer_serve() {
                    return Ok(());
                }
                let bytes = pack_current(core)?;
                let options = self.cfg.options.clone();
                self.session
                    .provide_initial_state(0, bytes, options, follow);
                Ok(())
            }
            Action::ServeResync { frame } => {
                let bytes = pack_current(core)?;
                self.session.provide_resync_state(frame, bytes, follow);
                Ok(())
            }
            Action::LoadExternalState { frame, bytes } => self.load_external(core, frame, &bytes),
            Action::LookUpContent(remote) => {
                let local = &self.manifest;
                let found = (remote.md5 == local.md5 && remote.rom_size == local.rom_size)
                    .then(|| local.clone());
                self.session.provide_content(found, follow);
                Ok(())
            }
            Action::ApplyOptions(options) => {
                for (key, value) in &options {
                    if !core_loader_desktop::set_core_option(key, value) {
                        log::warn!("netplay: o core recusou a opção do host {key}={value}");
                    }
                }
                Ok(())
            }
            Action::Send(bytes) => self
                .link
                .dgram_tx
                .send(bytes)
                .map_err(|_| Failure::LinkClosed),
            Action::SendControl(msg) => self
                .link
                .ctrl_tx
                .send(encode_control(&msg))
                .map_err(|_| Failure::LinkClosed),
            Action::Slowdown(fraction) => {
                progress.slowdown = fraction;
                Ok(())
            }
            Action::Notify(notice) => {
                if let Some(event) = event_for(notice) {
                    emit(event);
                }
                Ok(())
            }
            // O `Stall` é a ausência do frame ao vivo; o fim é lido do estado da
            // sessão no fecho do período, mesmo que um `Ended` se perca num lote
            // descartado.
            Action::Stall | Action::Ended(_) => Ok(()),
        }
    }

    fn save_state(&mut self, core: &mut DesktopCore, frame: Frame) -> Result<(), Failure> {
        let size = core.rewind_serialize_size();
        let slot = self.session.ring_slot(frame);
        slot.resize(size, 0);
        if core.serialize_rewind_into(slot) {
            Ok(())
        } else {
            // Slot vazio conta como ausente no anel: nunca restaurar lixo.
            slot.clear();
            Err(Failure::SaveState(frame))
        }
    }

    fn run_frame(
        &mut self,
        core: &mut DesktopCore,
        frame: Frame,
        inputs: [Input; MAX_PORTS],
        live: bool,
        progress: &mut Progress,
    ) -> Result<(), Failure> {
        let pad = core_loader_desktop::retropad();
        for (port, input) in inputs.into_iter().enumerate() {
            // `as u16` solta os bits 16 a 31, reservados (D203).
            pad.set_mask(port, mask_input(input as u16, self.cfg.buttons) as u16);
        }
        if live {
            let produced = core.next_frame();
            progress.live = Some((produced, core.drain_audio()));
            self.cut_link_after(frame);
            Ok(())
        } else if core.run_headless_frame() {
            Ok(())
        } else {
            Err(Failure::Headless(frame))
        }
    }

    /// Teste (`REEMU_NETPLAY_TEST_DROP_AFTER`): passado o frame ao vivo
    /// pedido, liga o interruptor do link, uma vez e para sempre.
    fn cut_link_after(&mut self, frame: Frame) {
        if self.cut.as_ref().is_some_and(|cut| frame >= cut.after) {
            if let Some(cut) = self.cut.take() {
                cut.switch.store(true, Ordering::Relaxed);
                log::warn!("netplay: teste: link cortado depois do frame {frame}");
            }
        }
    }

    fn checksum(&self, core: &mut DesktopCore, frame: Frame) -> Result<u32, Failure> {
        let bytes = match checksum_source(self.has_system_ram) {
            ChecksumSource::SystemRam => core.system_ram().ok_or(Failure::NoSystemRam(frame))?,
            ChecksumSource::SerializedState => core.serialize_state().ok_or(Failure::Serialize)?,
        };
        Ok(xxh32(&bytes))
    }

    /// Convidado: o estado do host (frame 0 ou ressinc), com a SRAM dele.
    fn load_external(
        &mut self,
        core: &mut DesktopCore,
        frame: Frame,
        bytes: &[u8],
    ) -> Result<(), Failure> {
        let (state, sram) = unpack_initial(bytes).map_err(Failure::Unpack)?;
        if !self.guest_sram_saved {
            self.guest_sram = core.save_ram();
            self.guest_sram_saved = true;
        }
        if !core.restore_state(&state) {
            return Err(Failure::Restore(frame));
        }
        match sram {
            Some(sram) if !core.restore_save_ram(&sram) => Err(Failure::HostSram),
            _ => Ok(()),
        }
    }

    /// Fecho da partida, uma vez: a SRAM própria volta ao core (D214; se o
    /// core recusar, ela fica em `unrestored_sram` para o laço), as opções do
    /// convidado voltam às de antes do handshake e o `PeerLeft` sai antes do
    /// `Ended` que o laço manda.
    fn finish(
        &mut self,
        core: &mut DesktopCore,
        emit: &mut dyn FnMut(NetplayEvent),
        reason: &EndReason,
    ) {
        if self.finished {
            return;
        }
        self.finished = true;
        if let Some(own) = self.guest_sram.take() {
            if !core.restore_save_ram(&own) {
                log::warn!("netplay: {}", Failure::OwnSram);
                emit(NetplayEvent::Error(Failure::OwnSram.to_string()));
                self.unrestored_sram = Some(own);
            }
        }
        if self.cfg.role == Role::Guest {
            restore_options(&self.cfg.options);
        }
        if *reason == EndReason::PeerLeft {
            emit(NetplayEvent::PeerLeft);
        }
    }
}

impl Drop for NetplayHost {
    /// Encerra o transporte esperando as threads: o controle já na fila (o
    /// `Bye`) ainda sai, por até 500 ms (contrato do `Link`).
    fn drop(&mut self) {
        let stop = std::mem::replace(&mut self.link.stop, Box::new(|| {}));
        stop();
    }
}

/// Convidado no fim da partida: o core volta aos valores de antes do
/// handshake (`NetplayConfig::options`, lidos no `NetplayPeer`), que o
/// `ApplyOptions` trocou pelos do host. Só o que mudou é escrito.
fn restore_options(before: &[(String, String)]) {
    let now = core_loader_desktop::core_option_values();
    for (key, value) in before {
        if now.get(key) != Some(value) && !core_loader_desktop::set_core_option(key, value) {
            log::warn!("netplay: a opção {key}={value} não voltou ao core");
        }
    }
}

/// Já passou do handshake e ainda não acabou.
fn in_match(state: &State) -> bool {
    matches!(
        state,
        State::Running | State::Stalled | State::Paused | State::Resyncing
    )
}

/// D203: o host na porta 0 (a porta 1 do jogo), o convidado na 1.
fn port_for(role: Role) -> usize {
    match role {
        Role::Host => 0,
        Role::Guest => 1,
    }
}

/// Período nominal do frame, em microssegundos.
fn frame_us(fps: f64) -> u32 {
    if fps.is_finite() && fps > 0.0 {
        (1_000_000.0 / fps).round() as u32
    } else {
        FALLBACK_FRAME_US
    }
}

/// Estado e SRAM do core agora, empacotados para cruzar o fio.
fn pack_current(core: &mut DesktopCore) -> Result<Vec<u8>, Failure> {
    let state = core.serialize_state().ok_or(Failure::Serialize)?;
    Ok(pack_initial(&state, core.save_ram().as_deref()))
}

/// Aviso do motor → evento ao pai. `Unstable` e `Stable` não têm evento: o pai
/// lê `silent_us` nos `Stats`. `InputDelay` também não: o atraso vai nos
/// `Stats`. `VersionWarning` vai ao log (o lobby compara as versões antes).
fn event_for(notice: Notice) -> Option<NetplayEvent> {
    match notice {
        Notice::Stalled => Some(NetplayEvent::Stalled(true)),
        Notice::Resumed => Some(NetplayEvent::Stalled(false)),
        Notice::Desync { frame } => Some(NetplayEvent::Desync { frame }),
        Notice::Resynced { .. } => Some(NetplayEvent::Resynced),
        Notice::PeerPaused { .. } => Some(NetplayEvent::PeerPaused(true)),
        Notice::PeerResumed => Some(NetplayEvent::PeerPaused(false)),
        Notice::Unstable { silent_us } => {
            log::info!("netplay: {silent_us} µs sem pacote do outro jogador");
            None
        }
        Notice::Stable => None,
        Notice::InputDelay(frames) => {
            log::info!("netplay: atraso de input em {frames} frames");
            None
        }
        Notice::VersionWarning { local, remote } => {
            log::warn!("netplay: versões do core diferentes (local {local}, outro {remote})");
            None
        }
    }
}

/// O `Hello` deste lado: identidade do core e do app, timing e papel.
pub fn hello_for(cfg: &NetplayConfig, state_size: u32) -> Hello {
    Hello {
        protocol_version: PROTOCOL_VERSION,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os: std::env::consts::OS.to_string(),
        arch: std::env::consts::ARCH.to_string(),
        core_id: cfg.core_id.clone(),
        library_version: cfg.library_version.clone(),
        serialization_quirks: cfg.quirks,
        state_size,
        fps: cfg.fps,
        sample_rate: cfg.sample_rate,
        role: cfg.role,
    }
}

/// Manifesto do conteúdo aberto: hashes da ROM e as BIOS obrigatórias do
/// sistema (`bios_files_for_system`, só `required`) presentes em `system_dir`,
/// como (`[subpasta/]nome`, md5 do arquivo). BIOS obrigatória ausente fica de
/// fora: se o outro lado tiver, o handshake recusa pelo nome dela. Entrada
/// "qualquer um destes" vale pelo primeiro arquivo presente. Sem oferta de
/// ROM (D221, plano 4).
pub fn manifest_for(cfg: &NetplayConfig) -> io::Result<Manifest> {
    let rom = FileRomHasher::hash_file(&cfg.rom_path)?;
    let crc32 = u32::from_str_radix(&rom.crc32, 16)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let mut bios = Vec::new();
    for file in domain::bios::bios_files_for_system(&cfg.system) {
        if !file.required {
            continue;
        }
        let dir = file
            .subfolder
            .map_or_else(|| cfg.system_dir.clone(), |sub| cfg.system_dir.join(sub));
        let candidates: Vec<&str> = if file.any_of.is_empty() {
            vec![file.filename]
        } else {
            file.any_of.iter().map(|(name, _)| *name).collect()
        };
        let Some(name) = candidates.into_iter().find(|name| dir.join(name).is_file()) else {
            continue;
        };
        let label = file
            .subfolder
            .map_or_else(|| name.to_string(), |sub| format!("{sub}/{name}"));
        bios.push((label, md5_of(&dir.join(name))?));
    }
    Ok(Manifest {
        system: cfg.system.clone(),
        rom_size: rom.size,
        crc32,
        md5: rom.md5,
        sha1: Some(rom.sha1),
        bios,
        rom_offer: false,
    })
}

/// Manifesto vazio do `NeedsLoad` que o filho manda quando o `NetplayPrepare`
/// chega sem jogo aberto. O fluxo com oferta de ROM (plano 4) preenche.
pub fn empty_manifest() -> Manifest {
    Manifest {
        system: String::new(),
        rom_size: 0,
        crc32: 0,
        md5: String::new(),
        sha1: None,
        bios: Vec::new(),
        rom_offer: false,
    }
}

fn md5_of(path: &Path) -> io::Result<String> {
    let path = path.to_str().ok_or_else(|| {
        io::Error::new(io::ErrorKind::InvalidInput, "caminho da BIOS não é UTF-8")
    })?;
    Ok(FileRomHasher::hash_file(path)?.md5)
}

/// `[u32 LE tamanho do estado][estado][SRAM]`, comprimido com Deflate (nível
/// padrão). Sem SRAM, o pacote termina no estado.
pub fn pack_initial(state: &[u8], sram: Option<&[u8]>) -> Vec<u8> {
    let sram = sram.unwrap_or_default();
    // Estado acima de 4 GiB não existe (o teto do controle é 64 MiB); se
    // existisse, o tamanho errado faria o outro lado recusar o pacote.
    let len = u32::try_from(state.len()).unwrap_or(u32::MAX);
    let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
    let packed = enc
        .write_all(&len.to_le_bytes())
        .and_then(|()| enc.write_all(state))
        .and_then(|()| enc.write_all(sram))
        .and_then(|()| enc.finish());
    match packed {
        Ok(bytes) => bytes,
        Err(e) => {
            // Escrever num `Vec` não falha; se falhasse, o pacote vazio seria
            // recusado do outro lado com erro, nunca carregado.
            log::error!("netplay: Deflate do estado falhou: {e}");
            Vec::new()
        }
    }
}

/// Desfaz [`pack_initial`]. Recusa o que infla além de [`MAX_CONTROL_BYTES`],
/// o Deflate corrompido ou cortado e o tamanho declarado maior que o que veio.
pub fn unpack_initial(bytes: &[u8]) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    unpack_capped(bytes, MAX_CONTROL_BYTES)
}

fn unpack_capped(bytes: &[u8], cap: usize) -> Result<(Vec<u8>, Option<Vec<u8>>), String> {
    let mut raw = Vec::new();
    let limit = u64::try_from(cap).unwrap_or(u64::MAX).saturating_add(1);
    DeflateDecoder::new(bytes)
        .take(limit)
        .read_to_end(&mut raw)
        .map_err(|e| format!("Deflate inválido: {e}"))?;
    if raw.len() > cap {
        return Err(format!("o estado inflado passa de {cap} bytes"));
    }
    let Some(&[a, b, c, d]) = raw.get(..4) else {
        return Err("o estado não traz o tamanho".into());
    };
    let len = u32::from_le_bytes([a, b, c, d]) as usize;
    let end = 4usize
        .checked_add(len)
        .filter(|&end| end <= raw.len())
        .ok_or_else(|| format!("o estado declara {len} bytes e traz {}", raw.len() - 4))?;
    let sram = raw.split_off(end);
    raw.drain(..4);
    Ok((raw, (!sram.is_empty()).then_some(sram)))
}

/// Input local para o motor: só os botões verificados do core (R1), com os
/// bits 16 a 31 zerados (D203).
pub fn mask_input(mask: u16, buttons: u16) -> u32 {
    u32::from(mask & buttons)
}

/// Candidatos do outro jogador, na ordem: ignora o que não parseia como
/// `SocketAddr`, endereço multicast, não especificado e porta 0, e fica com
/// no máximo 16. Um IPv4 escrito como IPv6 (`[::ffff:224.0.0.1]`) é julgado
/// como o IPv4 que é.
pub fn parse_candidates(raw: &[String]) -> Vec<SocketAddr> {
    raw.iter()
        .filter_map(|s| s.parse::<SocketAddr>().ok())
        .filter(|addr| {
            let ip = addr.ip().to_canonical();
            addr.port() != 0 && !ip.is_unspecified() && !ip.is_multicast()
        })
        .take(MAX_CANDIDATES)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> NetplayConfig {
        NetplayConfig {
            role: Role::Guest,
            session_id: "s1".into(),
            system: "snes".into(),
            buttons: 0x0fff,
            core_id: "snes9x".into(),
            library_version: "1.62.3".into(),
            rom_path: String::new(),
            system_dir: PathBuf::new(),
            fps: 60.098_8,
            sample_rate: 32_040.5,
            quirks: netplay::handshake::CORE_VARIABLE_SIZE,
            options: vec![("snes9x_region".into(), "auto".into())],
        }
    }

    /// Deflate de bytes crus, para montar pacotes que o `pack_initial` não monta.
    fn deflate(raw: &[u8]) -> Vec<u8> {
        let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
        enc.write_all(raw).unwrap();
        enc.finish().unwrap()
    }

    #[test]
    fn initial_state_packs_and_unpacks_with_and_without_sram() {
        let state: Vec<u8> = (0..1_000u32).map(|i| (i * 7 % 251) as u8).collect();
        let sram: Vec<u8> = (0..32u8).map(|i| i ^ 0x5a).collect();

        let packed = pack_initial(&state, Some(&sram));
        assert_eq!(
            unpack_initial(&packed).unwrap(),
            (state.clone(), Some(sram.clone()))
        );
        let packed = pack_initial(&state, None);
        assert_eq!(unpack_initial(&packed).unwrap(), (state.clone(), None));

        // Corrompidos: lixo que não é Deflate, stream sem o último byte (a
        // SRAM sairia curta sem a checagem do fim do Deflate), tamanho
        // declarado maior que o que veio e menos de 4 bytes.
        assert!(unpack_initial(&[0xff; 32]).is_err());
        let packed = pack_initial(&state, Some(&sram));
        assert!(unpack_initial(&packed[..packed.len() - 1]).is_err());
        let mut lying = 5_000u32.to_le_bytes().to_vec();
        lying.extend_from_slice(&[1; 10]);
        assert!(unpack_initial(&deflate(&lying)).is_err());
        assert!(unpack_initial(&deflate(&[1, 2])).is_err());
        // Passa do teto ao inflar: recusado sem ler o resto.
        assert!(unpack_capped(&deflate(&[0; 4_096]), 1_024).is_err());
        assert!(unpack_capped(&deflate(&[0; 1_024]), 1_024).is_ok());
    }

    #[test]
    fn mask_input_drops_buttons_outside_the_verified_mask() {
        assert_eq!(mask_input(0xffff, 0x0dfd), 0x0dfd);
        assert_eq!(mask_input(0x0202, 0x0dfd), 0);
        assert_eq!(mask_input(0x0101, 0x0dfd), 0x0101);
    }

    #[test]
    fn hello_carries_the_core_identity_and_timing() {
        let cfg = cfg();
        let hello = hello_for(&cfg, 13_776);
        assert_eq!(hello.protocol_version, PROTOCOL_VERSION);
        assert_eq!(hello.core_id, "snes9x");
        assert_eq!(hello.library_version, "1.62.3");
        assert_eq!(hello.state_size, 13_776);
        assert_eq!(hello.fps, 60.098_8);
        assert_eq!(hello.sample_rate, 32_040.5);
        assert_eq!(
            hello.serialization_quirks,
            netplay::handshake::CORE_VARIABLE_SIZE
        );
        assert_eq!(hello.role, Role::Guest);
        assert_eq!(hello.app_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(hello.os, std::env::consts::OS);
        assert_eq!(hello.arch, std::env::consts::ARCH);
    }

    #[test]
    fn candidates_parse_ignores_garbage_and_caps_at_16() {
        let valid: Vec<String> = (0..30)
            .map(|i| {
                if i % 2 == 0 {
                    format!("192.0.2.{}:{}", i + 1, 40_000 + i)
                } else {
                    format!("[2001:db8::{:x}]:{}", i + 1, 40_000 + i)
                }
            })
            .collect();
        let bad = [
            "x",
            "224.0.0.1:5",
            "0.0.0.0:7",
            "10.0.0.1:0",
            // IPv4 escrito como IPv6: o mesmo multicast e o mesmo não especificado.
            "[::ffff:224.0.0.1]:5",
            "[::ffff:0.0.0.0]:7",
        ];
        // Os ruins antes e no meio dos válidos, para o teto não escondê-los.
        let mut raw: Vec<String> = bad.iter().map(|s| s.to_string()).collect();
        raw.extend(valid[..5].iter().cloned());
        raw.extend(bad.iter().map(|s| s.to_string()));
        raw.extend(valid[5..].iter().cloned());

        let parsed = parse_candidates(&raw);
        assert_eq!(parsed.len(), 16);
        let expected: Vec<SocketAddr> = valid[..16].iter().map(|s| s.parse().unwrap()).collect();
        assert_eq!(parsed, expected);
        for addr in &parsed {
            assert_ne!(addr.port(), 0);
            assert!(!addr.ip().to_canonical().is_multicast());
            assert!(!addr.ip().to_canonical().is_unspecified());
        }
    }

    #[test]
    fn start_gate_holds_the_match_until_start() {
        let mut gate = StartGate::new(Role::Guest);
        // O handshake passa antes do `start`.
        let hello = Control::Hello(hello_for(&cfg(), 1));
        assert_eq!(gate.admit(hello.clone(), 64).unwrap(), Some(hello));
        assert_eq!(
            gate.admit(Control::ContentOk, 1).unwrap(),
            Some(Control::ContentOk)
        );
        // O pedido do estado inicial (só o motor do host o faz) espera o `start`.
        assert!(gate.defer_serve());
        // Convidado: o `State` espera, e o que vem depois dele também, em ordem.
        let state = Control::State {
            frame: 0,
            bytes: vec![1, 2, 3],
        };
        let delay = Control::InputDelay {
            frames: 2,
            manual: true,
        };
        assert_eq!(gate.admit(state.clone(), 1_000).unwrap(), None);
        assert_eq!(gate.admit(delay.clone(), 3).unwrap(), None);
        // O `Bye` passa na hora, mesmo com o portão fechado.
        let bye = Control::Bye {
            reason: EndReason::PeerLeft,
        };
        assert_eq!(gate.admit(bye.clone(), 2).unwrap(), Some(bye.clone()));
        // Fechado, nada sai.
        assert_eq!(gate.take_released(), (false, Vec::new()));
        gate.open();
        assert_eq!(
            gate.take_released(),
            (true, vec![state.clone(), delay.clone()])
        );
        assert_eq!(gate.take_released(), (false, Vec::new()));
        // Aberto, nada mais espera.
        assert!(!gate.defer_serve());
        assert_eq!(
            gate.admit(state.clone(), 1_000).unwrap(),
            Some(state.clone())
        );

        // Convidado: até `MAX_HELD` guardados; o seguinte é falha, mas o
        // `Bye` ainda passa com a fila cheia.
        let mut gate = StartGate::new(Role::Guest);
        assert_eq!(gate.admit(state.clone(), 1_000).unwrap(), None);
        for _ in 1..MAX_HELD {
            assert_eq!(gate.admit(Control::ContentOk, 1).unwrap(), None);
        }
        assert!(matches!(
            gate.admit(Control::ContentOk, 1),
            Err(Failure::HeldOverflow)
        ));
        assert_eq!(gate.admit(bye.clone(), 2).unwrap(), Some(bye));
        gate.open();
        assert_eq!(gate.take_released().1.len(), MAX_HELD);

        // Host: nunca segura controle, nem um `State` vindo do par; só o
        // próprio estado inicial espera o `start`.
        let mut gate = StartGate::new(Role::Host);
        assert_eq!(
            gate.admit(state.clone(), 1_000).unwrap(),
            Some(state.clone())
        );
        for _ in 0..2 * MAX_HELD {
            assert_eq!(
                gate.admit(Control::ContentOk, 1).unwrap(),
                Some(Control::ContentOk)
            );
        }
        assert!(gate.defer_serve());
        assert_eq!(gate.take_released(), (false, Vec::new()));
        gate.open();
        assert_eq!(gate.take_released(), (true, Vec::new()));

        // Convidado: o host muda o atraso quantas vezes quiser enquanto
        // espera; os `InputDelay` não contam no teto por contagem.
        let mut gate = StartGate::new(Role::Guest);
        assert_eq!(gate.admit(state.clone(), 1_000).unwrap(), None);
        for _ in 0..4 * MAX_HELD {
            assert_eq!(gate.admit(delay.clone(), 3).unwrap(), None);
        }
        let ready = Control::Ready { rtt_us: 16_000 };
        assert_eq!(gate.admit(ready.clone(), 5).unwrap(), None);
        gate.open();
        let (_, held) = gate.take_released();
        assert_eq!(held.len(), 4 * MAX_HELD + 2);
        assert_eq!(held.first(), Some(&state));
        assert_eq!(held.last(), Some(&ready));

        // Teto em bytes: dois controles de pouco mais de 32 MiB não cabem,
        // nem um `InputDelay` gordo depois de um `State` de 64 MiB.
        let mut gate = StartGate::new(Role::Guest);
        let half = MAX_HELD_BYTES / 2 + 1;
        assert_eq!(gate.admit(state.clone(), half).unwrap(), None);
        assert!(matches!(
            gate.admit(Control::ContentOk, half),
            Err(Failure::HeldOverflow)
        ));
        let mut gate = StartGate::new(Role::Guest);
        assert_eq!(gate.admit(state.clone(), MAX_HELD_BYTES - 1).unwrap(), None);
        assert!(matches!(
            gate.admit(delay.clone(), 3),
            Err(Failure::HeldOverflow)
        ));
        // Depois de soltar, a conta recomeça.
        gate.open();
        assert_eq!(gate.take_released().1.len(), 1);
        assert_eq!(gate.held_bytes, 0);

        // O piso do custo: um controle pequeno no fio conta o lugar que ocupa
        // na fila, para milhões de `InputDelay` não passarem do teto.
        let floor = std::mem::size_of::<Control>();
        assert_eq!(held_cost(3), floor);
        assert_eq!(held_cost(1 << 20), 1 << 20);
        assert!(MAX_HELD_BYTES / floor < 1_000_000);
    }

    #[test]
    fn drop_after_reads_a_frame_number_or_nothing() {
        assert_eq!(parse_drop_after("300"), Some(300));
        assert_eq!(
            parse_drop_after(
                " 42
"
            ),
            Some(42)
        );
        assert_eq!(parse_drop_after("0"), Some(0));
        for bad in ["", "x", "-1", "1.5", "99999999999"] {
            assert_eq!(parse_drop_after(bad), None, "{bad:?}");
        }
    }
}

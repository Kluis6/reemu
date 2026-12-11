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
//! `start` segurava, o progresso das transferências do link (o último par
//! `(recebidos, total)` vira `TransferProgress`, do estado inicial antes da
//! partida e da ressinc depois), o controle, os datagramas, os erros do link,
//! o `tick` com o input local, o evento `Running` na entrada da partida e os
//! `Stats` a cada 1 s. O relógio do motor é `started.elapsed()` em
//! microssegundos.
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

mod wire;

use core_ipc::{NetplayEvent, TransferWhat};
use core_loader_desktop::DesktopCore;
use domain::frame_source::{Frame as CoreFrame, FrameSource};
use netplay::checksum::{checksum_source, xxh32, ChecksumSource};
use netplay::handshake::Manifest;
use netplay::proto::{decode_control, encode_control, Control, ProtoError};
use netplay::{
    Action, Config, EndReason, Frame, Input, Role, Session, State, MAX_PORTS, MAX_ROLLBACK,
};
use netplay_link::{Link, LinkError, MAX_CONTROL_BYTES};
use std::collections::VecDeque;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant};
pub use wire::{empty_manifest, manifest_for, verify_offered_rom};
use wire::{
    event_for, frame_us, held_cost, hello_for, in_match, mask_input, pack_initial,
    parse_drop_after, port_for, read_offered_rom, unpack_initial,
};

/// Intervalo dos `Stats` para o pai.
const STATS_EVERY: Duration = Duration::from_secs(1);

/// Mensagens lidas de cada canal por período: um par que inunda o link não
/// prende o laço, e o resto fica no canal para o período seguinte.
const MAX_DRAIN: usize = 64;

/// Controles que o convidado segura antes do próprio `start`, fora os
/// `InputDelay`. Um host de verdade manda o `State` e o `Ready`; mais que isso
/// é um par enchendo a memória (cada controle pode ter até 64 MiB). O
/// `InputDelay` não conta aqui: o host pode mudar o atraso quantas vezes
/// quiser enquanto espera o convidado, e cada mudança é um controle. Ele conta
/// no teto em bytes, [`MAX_HELD_BYTES`].
const MAX_HELD: usize = 8;

/// Teto, em bytes, de tudo o que o convidado segura antes do próprio `start`
/// ([`held_cost`]): o de uma mensagem de controle. Igual a ele porque o único
/// controle grande que o convidado segura é o `State` do host, que o link já
/// limita a esse teto (e um estado de verdade fica muito abaixo dele), e o que
/// vem depois (`Ready`, `InputDelay`) cabe em bytes; passar disso é um host
/// enchendo a memória, não uma partida.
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
    /// Opções determinísticas forçadas durante a partida (`NetplayVerified::forced_options`).
    pub forced_options: Vec<(String, String)>,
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
    /// Host oferece os bytes da ROM no handshake (até 64 MiB).
    pub rom_offer: bool,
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
    #[error("não deu para servir a ROM oferecida: {0}")]
    OfferRom(String),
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
        "o host mandou mais de {MAX_HELD} controles, ou mais de {} MiB, antes do início da partida",
        MAX_HELD_BYTES >> 20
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

/// A sessão de netplay deste lado, ligada ao core e ao link.
pub struct NetplayHost {
    session: Session,
    link: Link,
    cfg: NetplayConfig,
    /// Opções locais de antes da partida, restauradas ao sair quando o convidado
    /// adotou as do host ou quando `forced_options` sobrescreveu alguma opção no host.
    saved_options: Vec<(String, String)>,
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
    /// Progresso dos blobs de controle que o link recebe, quando o link o dá
    /// ([`NetplayHost::watch_transfers`]).
    transfers: Option<Receiver<(u64, u64)>>,
    running_sent: bool,
    finished: bool,
    /// Ações das chamadas sem core, para o próximo período.
    pending: Vec<Action>,
    /// Falhas das chamadas sem `emit`, para o próximo período.
    pending_failures: Vec<Failure>,
    started: Instant,
    last_stats: Instant,
}

/// Envia `Control::Bye { reason: EndReason::LocalLeft }` ao par (mesmo controle
/// que `Session::leave` manda em `NetplayHost::fail`) antes de soltar um [`Link`]
/// já conectado quando a abertura da partida falha localmente (`NetplayHost::new`
/// ou `fetch_offered_rom`), evitando que o outro lado espere os 15 s de `PeerLost`.
pub(crate) fn send_error_bye(link: &Link) {
    let _ = link.ctrl_tx.send(encode_control(&Control::Bye {
        reason: EndReason::LocalLeft,
    }));
}

impl NetplayHost {
    /// Monta a sessão do motor (D203: o host na porta 0, o convidado na 1), o
    /// `Hello` por [`hello_for`] e o manifesto por [`manifest_for`], e começa o
    /// handshake (`Session::begin`, que manda o `Hello`). `cut` é só de teste:
    /// o interruptor do `link` e o frame depois do qual ele liga.
    #[allow(dead_code)]
    pub fn new(
        cfg: NetplayConfig,
        link: Link,
        cut: Option<LinkCut>,
        core: &mut DesktopCore,
    ) -> Result<Self, String> {
        Self::new_with_manifest(cfg, None, link, cut, core)
    }

    /// Como [`Self::new`], mas reaproveita um [`Manifest`] já calculado fora do
    /// laço de quadros no `NetplayPrepare`. Se a inicialização falhar, envia um
    /// `Bye(Error)` pelo `link` antes de soltá-lo.
    pub fn new_with_manifest(
        mut cfg: NetplayConfig,
        precomputed_manifest: Option<Manifest>,
        link: Link,
        cut: Option<LinkCut>,
        core: &mut DesktopCore,
    ) -> Result<Self, String> {
        // `set_headless` recusa core de render por hardware, que não tem o
        // frame sem saída da re-simulação.
        if !core.set_headless(false) {
            send_error_bye(&link);
            return Err(Failure::HardwareRender.to_string());
        }
        let saved_options = cfg.options.clone();
        if cfg.role == Role::Host && !cfg.forced_options.is_empty() {
            let mut changed = false;
            for (key, value) in &cfg.forced_options {
                if core_loader_desktop::core_option_values().get(key) != Some(value) {
                    if core_loader_desktop::set_core_option(key, value) {
                        changed = true;
                    } else {
                        log::warn!("netplay: o core recusou a opção forçada {key}={value}");
                    }
                }
            }
            cfg.options = merge_forced_options(&cfg.options, &cfg.forced_options);
            if changed {
                let _ = core.run_headless_frame();
            }
        }
        let state_size = core.rewind_serialize_size();
        let Some(hello_size) = u32::try_from(state_size).ok().filter(|&size| size > 0) else {
            restore_options(&saved_options);
            send_error_bye(&link);
            return Err(Failure::NoSavestate.to_string());
        };
        let mut manifest = match precomputed_manifest {
            Some(m) => m,
            None => match manifest_for(&cfg) {
                Ok(m) => m,
                Err(e) => {
                    restore_options(&saved_options);
                    send_error_bye(&link);
                    return Err(Failure::Content(e).to_string());
                }
            },
        };
        if !cfg.rom_offer {
            manifest.rom_offer = false;
        }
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
            saved_options,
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
            transfers: None,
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

    /// Convidado que já recebeu o `Hello` do host durante a transferência da
    /// ROM antes de abrir o core: alimenta o `Hello` guardado na sessão recém
    /// iniciada para concluir o handshake sem pedir outro `Hello` ao host.
    pub fn accept_early_hello(&mut self, remote: netplay::handshake::Hello) {
        let mut out = Vec::new();
        self.session
            .receive_control(Control::Hello(remote), self.now_us(), &mut out);
        self.run_detached(out);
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

    /// O progresso dos blobs de controle que o link recebe (`(recebidos,
    /// total)`, o `transfers` do link QUIC): a cada período o último par vai
    /// ao pai como `TransferProgress`.
    pub fn watch_transfers(&mut self, transfers: Receiver<(u64, u64)>) {
        self.transfers = Some(transfers);
    }

    /// `NetplaySetInputDelay`: no host vale na hora; no convidado é pedido ao host.
    pub fn set_input_delay(&mut self, frames: u8) {
        let mut out = Vec::new();
        self.session.set_input_delay(frames, &mut out);
        self.run_detached(out);
    }

    /// `NetplaySwapSides`: no host agenda a troca das portas 0 e 1; no convidado pede ao host.
    pub fn swap_sides(&mut self) {
        let mut out = Vec::new();
        self.session.swap_sides(&mut out);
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
        self.report_transfers(emit);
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

    /// O progresso das transferências desde o período anterior: só o último
    /// par vai ao pai, do estado inicial antes da partida e da ressinc depois.
    fn report_transfers(&mut self, emit: &mut dyn FnMut(NetplayEvent)) {
        let Some((received, total)) = self
            .transfers
            .as_ref()
            .and_then(|transfers| transfers.try_iter().last())
        else {
            return;
        };
        let what = if self.running_sent {
            TransferWhat::ResyncState
        } else {
            TransferWhat::InitialState
        };
        emit(NetplayEvent::TransferProgress {
            what,
            received,
            total,
        });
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
            Action::ServeRom => {
                let bytes = read_offered_rom(&self.cfg.rom_path, &self.manifest)
                    .map_err(Failure::OfferRom)?;
                self.session.provide_rom(bytes, follow);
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
                let mut changed = false;
                let current = core_loader_desktop::core_option_values();
                for (key, value) in &options {
                    if current.get(key) != Some(value) {
                        if core_loader_desktop::set_core_option(key, value) {
                            changed = true;
                        } else {
                            log::warn!("netplay: o core recusou a opção do host {key}={value}");
                        }
                    }
                }
                if changed {
                    let _ = core.run_headless_frame();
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
        if self.cfg.role == Role::Guest || !self.cfg.forced_options.is_empty() {
            restore_options(&self.saved_options);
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

/// Mescla `forced` sobre `base`, preservando a ordem por chave e sem duplicatas.
fn merge_forced_options(
    base: &[(String, String)],
    forced: &[(String, String)],
) -> Vec<(String, String)> {
    let mut map: std::collections::BTreeMap<String, String> = base.iter().cloned().collect();
    for (k, v) in forced {
        map.insert(k.clone(), v.clone());
    }
    map.into_iter().collect()
}

/// Estado e SRAM do core agora, empacotados para cruzar o fio.
fn pack_current(core: &mut DesktopCore) -> Result<Vec<u8>, Failure> {
    let state = core.serialize_state().ok_or(Failure::Serialize)?;
    Ok(pack_initial(&state, core.save_ram().as_deref()))
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn cfg() -> NetplayConfig {
        NetplayConfig {
            role: Role::Guest,
            session_id: "s1".into(),
            system: "snes".into(),
            buttons: 0x0fff,
            forced_options: Vec::new(),
            core_id: "snes9x".into(),
            library_version: "1.62.3".into(),
            rom_path: String::new(),
            system_dir: PathBuf::new(),
            fps: 60.098_8,
            sample_rate: 32_040.5,
            quirks: netplay::handshake::CORE_VARIABLE_SIZE,
            options: vec![("snes9x_region".into(), "auto".into())],
            rom_offer: false,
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
    fn merge_forced_options_overwrites_and_sorts_by_key() {
        let base = vec![
            ("z_opt".to_owned(), "1".to_owned()),
            ("sameboy_rtc".to_owned(), "sync to system clock".to_owned()),
        ];
        let forced = vec![
            ("sameboy_rtc".to_owned(), "accurate".to_owned()),
            ("a_opt".to_owned(), "on".to_owned()),
        ];
        let merged = merge_forced_options(&base, &forced);
        assert_eq!(
            merged,
            vec![
                ("a_opt".to_owned(), "on".to_owned()),
                ("sameboy_rtc".to_owned(), "accurate".to_owned()),
                ("z_opt".to_owned(), "1".to_owned()),
            ]
        );
    }

    #[test]
    fn send_error_bye_delivers_error_bye_to_connected_peer() {
        use netplay_link::LoopbackLink;
        use std::net::{Ipv4Addr, SocketAddr};

        let (sock_a, addr_a) =
            LoopbackLink::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
        let (sock_b, addr_b) =
            LoopbackLink::bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0))).unwrap();
        let link_a = sock_a.connect(addr_b, None, None).unwrap();
        let link_b = sock_b.connect(addr_a, None, None).unwrap();

        send_error_bye(&link_a);
        drop(link_a);

        let raw = link_b
            .ctrl_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("o par deve receber o Bye no caminho de erro");
        let msg = decode_control(&raw).expect("controle válido");
        assert_eq!(
            msg,
            Control::Bye {
                reason: EndReason::LocalLeft
            }
        );
    }
}

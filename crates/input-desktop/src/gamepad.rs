//! Gamepad físico: os eventos vêm de [`crate::pad_source`] (SDL3 no
//! Windows, `gilrs` nos outros), já normalizados. `GamepadPoller` é confinado
//! a uma thread — a fonte não é `Sync`.
//!
//! Escopo: botões digitais + d-pad → `RetroPadState`, primeira controle
//! conectada = porta 0, a próxima = porta 1, etc. Eixos analógicos e a UI de
//! binding vêm depois.

use crate::pad_source::{Axis, Button, PadEvent, PadId, Source};
use crate::{capture, held, mappings};
use core_loader_desktop::{AnalogState, RetroPadState};
use domain::input::{RawInputEvent, RetroPadButton};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Fora deste módulo do centro, o stick esquerdo conta como direção do d-pad.
const STICK_THRESHOLD: f32 = 0.5;

/// Navegação de menu: atraso antes de a direção segurada começar a repetir, e
/// intervalo entre repetições.
const NAV_REPEAT_DELAY: Duration = Duration::from_millis(380);
const NAV_REPEAT_EVERY: Duration = Duration::from_millis(150);
const NAV_REPEAT_FAST: Duration = Duration::from_millis(75);
static NAV_ACCELERATION: AtomicBool = AtomicBool::new(false);

/// Preferência de navegação dos menus compartilhada com a thread de leitura.
pub fn set_nav_acceleration(enabled: bool) {
    NAV_ACCELERATION.store(enabled, Ordering::Relaxed);
}

#[derive(Default)]
struct DirectionRepeat {
    next: Option<Instant>,
    repeats: u8,
}

impl DirectionRepeat {
    fn pulse(&mut self, held: bool, now: Instant, accelerate: bool) -> bool {
        if !held {
            *self = Self::default();
            return false;
        }
        let interval = match self.next {
            None => NAV_REPEAT_DELAY,
            Some(next) if now < next => return false,
            Some(_) => {
                self.repeats = self.repeats.saturating_add(1);
                if accelerate && self.repeats >= 4 {
                    NAV_REPEAT_FAST
                } else {
                    NAV_REPEAT_EVERY
                }
            }
        };
        self.next = Some(now + interval);
        true
    }
}

/// Rolagem pelo stick direito (pedido do usuário, 2026-11-14): fora desta
/// fração do raio o stick rola a tela, um pulso por intervalo, mais rápido
/// quanto mais inclinado (de `SCROLL_SLOW` no limiar a `SCROLL_FAST` no fim).
const SCROLL_THRESHOLD: f32 = 0.25;
const SCROLL_SLOW: Duration = Duration::from_millis(140);
const SCROLL_FAST: Duration = Duration::from_millis(30);

/// Intervalo entre pulsos de rolagem para a inclinação `y` (módulo, 0..1).
fn scroll_interval(y: f32) -> Duration {
    let t = ((y - SCROLL_THRESHOLD) / (1.0 - SCROLL_THRESHOLD)).clamp(0.0, 1.0);
    SCROLL_SLOW.mul_f32(1.0 - t) + SCROLL_FAST.mul_f32(t)
}

/// Pulso de navegação de menu derivado do gamepad (d-pad / stick esquerdo / A /
/// B), já com edge-detection e auto-repeat. O shell emite pro frontend como
/// evento `menu-nav` — a Gamepad API do WebKitGTK não enxerga o controle nesse
/// setup, então a navegação da UI passa por aqui.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NavPulse {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    /* Y (North) = busca · Start (☰) = menu de contexto — como no dashboard Xbox */
    Search,
    Context,
    /// X (West): ação secundária do item focado (ex.: claro/escuro no card
    /// de tema em Configurações › Aparência).
    Action,
    /// LB / RB: aba anterior / próxima.
    TabPrev,
    TabNext,
    /// LT / RT: sobe / desce cerca de uma tela.
    PageUp,
    PageDown,
    /// View: leva o foco à barra lateral.
    View,
    /// Stick direito para cima / para baixo: rola a área do item focado, sem
    /// mover o foco (repetição mais rápida quanto mais inclinado).
    ScrollUp,
    ScrollDown,
}

/// Índices de d-pad (numeração de [`button_index`]) que o stick esquerdo
/// implica agora, dado `(x, y)` normalizado (Y positivo = cima). O limiar de
/// 50% dispensa zona morta aqui.
fn stick_dpad(x: f32, y: f32) -> Vec<u32> {
    let mut v = Vec::new();
    if y >= STICK_THRESHOLD {
        v.push(15); // Up
    } else if y <= -STICK_THRESHOLD {
        v.push(16); // Down
    }
    if x <= -STICK_THRESHOLD {
        v.push(17); // Left
    } else if x >= STICK_THRESHOLD {
        v.push(18); // Right
    }
    v
}

/// `f32` normalizado da fonte (`-1.0..=1.0`) → eixo libretro
/// (`-0x8000..=0x7fff`).
/// Zona morta RADIAL dos analógicos. O mapeamento SDL do `gilrs` não traz
/// zona morta pra todo controle (DualSense: `deadzone = 0.0`), e um stick
/// parado mandava (6%, 10%) pro jogo. Abaixo de `STICK_DEADZONE` do raio vira
/// zero; acima, reescala pra começar do 0 sem salto (sem perder a direção).
const STICK_DEADZONE: f32 = 0.15;

/// Gatilho analógico (L2/R2) com o "zero" calibrado. O DualSense medido no
/// app (hid-playstation, `ABS_Z`/`ABS_RZ` 0–255) ficava em 168/173 SOLTO —
/// ~66% do curso: com o limiar de 25% os dois gatilhos contavam como
/// apertados o tempo todo (no MSR: freio + acelerador juntos, o carro não
/// saía). O zero é o menor valor já visto; o aperto é medido a partir dele e
/// reescalado pra 0..1. Controle com zero em 0 (o normal) não muda nada.
#[derive(Debug, Clone, Copy)]
struct TriggerCal {
    rest: f32,
    pressed: bool,
    /// Pressão atual já calibrada, `0..=1`.
    level: f32,
}

/// Limiares de aperto do gatilho (sobre o valor já calibrado), com histerese.
const TRIGGER_PRESS: f32 = 0.25;
const TRIGGER_RELEASE: f32 = 0.15;
/// Abaixo disto a pressão analógica mandada ao core é 0.
const TRIGGER_DEADZONE: f32 = 0.04;

impl TriggerCal {
    /// 1º valor visto vira o zero — mesmo 1.0. Um DualSense no relatório
    /// estendido do Bluetooth (0x31) mandava L2/R2 = 255 soltos (2026-10-24,
    /// lido no HID cru): com "1.0 = zero em 0" os dois ficavam apertados para
    /// sempre. Gatilho segurado na conexão só conta depois de solto uma vez
    /// (o zero desce pro menor valor visto).
    fn new(first: f32) -> Self {
        Self {
            rest: first,
            pressed: false,
            level: 0.0,
        }
    }

    /// Atualiza com um valor novo; devolve `Some(apertado)` se o estado mudou.
    fn update(&mut self, value: f32) -> Option<bool> {
        self.rest = self.rest.min(value);
        let span = 1.0 - self.rest;
        let eff = if span < 0.05 {
            0.0
        } else {
            ((value - self.rest) / span).clamp(0.0, 1.0)
        };
        // zona morta curta: ruído perto do zero não vira pressão
        self.level = if eff < TRIGGER_DEADZONE { 0.0 } else { eff };
        let now = if self.pressed {
            eff > TRIGGER_RELEASE
        } else {
            eff >= TRIGGER_PRESS
        };
        (now != self.pressed).then(|| {
            self.pressed = now;
            now
        })
    }
}

fn is_analog_trigger(b: Button) -> bool {
    matches!(b, Button::LeftTrigger2 | Button::RightTrigger2)
}

fn radial_deadzone((x, y): (f32, f32)) -> (f32, f32) {
    let r = (x * x + y * y).sqrt();
    if r < STICK_DEADZONE {
        return (0.0, 0.0);
    }
    let scaled = ((r - STICK_DEADZONE) / (1.0 - STICK_DEADZONE)).min(1.0);
    (x / r * scaled, y / r * scaled)
}

fn to_axis(v: f32) -> i16 {
    (v.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

/// `[u8;16]` (GUID do gamepad no formato do SDL) → string hex minúscula, o
/// `device_guid` que vai em `RawInputEvent` e na tabela `controller_mappings`.
pub fn guid_hex(uuid: [u8; 16]) -> String {
    use std::fmt::Write;
    uuid.iter().fold(String::with_capacity(32), |mut s, b| {
        let _ = write!(s, "{b:02x}");
        s
    })
}

/// Índice estável do botão normalizado (ver [`crate::pad_source`])
/// para uso em `RawInputEvent::GamepadButton`. É a nossa própria numeração —
/// só precisa ser consistente entre captura e resolução.
pub fn button_index(b: Button) -> u32 {
    match b {
        Button::South => 0,
        Button::East => 1,
        Button::North => 2,
        Button::West => 3,
        Button::C => 4,
        Button::Z => 5,
        Button::LeftTrigger => 6,
        Button::LeftTrigger2 => 7,
        Button::RightTrigger => 8,
        Button::RightTrigger2 => 9,
        Button::Select => 10,
        Button::Start => 11,
        Button::Mode => 12,
        Button::LeftThumb => 13,
        Button::RightThumb => 14,
        Button::DPadUp => 15,
        Button::DPadDown => 16,
        Button::DPadLeft => 17,
        Button::DPadRight => 18,
    }
}

/// Inverso de [`button_index`] + [`button_to_retropad`]: índice
/// físico → RetroPad no mapa fixo. `None` p/ `C`/`Z`/`Mode` (4/5/12).
pub fn retropad_from_index(i: u32) -> Option<RetroPadButton> {
    use RetroPadButton::*;
    Some(match i {
        0 => B,
        1 => A,
        2 => X,
        3 => Y,
        6 => L1,
        7 => L2,
        8 => R1,
        9 => R2,
        10 => Select,
        11 => Start,
        13 => L3,
        14 => R3,
        15 => Up,
        16 => Down,
        17 => Left,
        18 => Right,
        _ => return None,
    })
}

/// [`Button`] (já normalizado) → RetroPad. `None` = não mapeia
/// (ex: `Mode`/`C`/`Z`). Convenção libretro: South→B, East→A, West→Y, North→X.
pub fn button_to_retropad(b: Button) -> Option<RetroPadButton> {
    use RetroPadButton::*;
    Some(match b {
        Button::South => B,
        Button::East => A,
        Button::West => Y,
        Button::North => X,
        Button::LeftTrigger => L1,
        Button::RightTrigger => R1,
        Button::LeftTrigger2 => L2,
        Button::RightTrigger2 => R2,
        Button::LeftThumb => L3,
        Button::RightThumb => R3,
        Button::Select => Select,
        Button::Start => Start,
        Button::DPadUp => Up,
        Button::DPadDown => Down,
        Button::DPadLeft => Left,
        Button::DPadRight => Right,
        _ => return None,
    })
}

pub struct GamepadPoller {
    source: Source,
    /// `PadId` (a CONEXÃO física — não confundir com o GUID do
    /// SDL_GameControllerDB, que é por MODELO) → porta RetroPad (0..3).
    /// Atribuída na 1ª conexão. Duas unidades idênticas (mesmo GUID) têm
    /// `PadId`s distintos, então cada uma ganha a sua própria porta —
    /// indexar por GUID aqui fazia as duas colidirem na mesma porta e
    /// misturar os botões de uma no estado da outra.
    ports: HashMap<PadId, usize>,
    next_port: usize,
    /// Botões físicos (numeração de [`button_index`]) segurados agora,
    /// por conexão física — base pra recompor o RetroPad a cada evento.
    down: HashMap<PadId, Vec<u32>>,
    /// Posição atual `(x, y)` do stick esquerdo, por conexão física — vira
    /// direção de d-pad em [`Self::held_indices`] (só quando o core não lê
    /// analógico) e vai sempre pro `RETRO_DEVICE_ANALOG` esquerdo.
    stick: HashMap<PadId, (f32, f32)>,
    /// Idem para o stick direito → `RETRO_DEVICE_ANALOG` direito.
    rstick: HashMap<PadId, (f32, f32)>,
    /// Posição atual `(x, y)` do d-pad quando ele chega como eixo/hat (ex:
    /// DualSense) em vez de botões. Mesma convenção do stick (Y+ = cima).
    hat: HashMap<PadId, (f32, f32)>,
    /// Último conjunto RetroPad aplicado por porta — pro diff de press/release.
    applied: HashMap<usize, HashSet<RetroPadButton>>,
    /// Cada direção do menu tem seu próprio atraso e ritmo de repetição.
    nav_repeat: [DirectionRepeat; 4],
    scroll_repeat: HashMap<NavPulse, Instant>,
    /// Estado anterior de A/B (confirm/back) — pulso só na borda de subida.
    nav_confirm_down: bool,
    nav_search_down: bool,
    nav_context_down: bool,
    nav_page_up_down: bool,
    nav_page_down_down: bool,
    nav_view_down: bool,
    nav_action_down: bool,
    nav_tab_prev_down: bool,
    nav_tab_next_down: bool,
    nav_back_down: bool,
    /// Zero calibrado de L2/R2 por conexão física (ver [`TriggerCal`]).
    triggers: HashMap<(PadId, Button), TriggerCal>,
}

/// O que o poll observou de interessante além do RetroPad (pro caller
/// tratar hotkey de menu no gamepad, por ex.).
#[derive(Debug, Default, PartialEq)]
pub struct PollOutcome {
    /// Botão `Mode`/guide pressionado nesta rodada (candidato a "abrir menu").
    pub menu_pressed: bool,
    /// Eventos brutos capturados nesta rodada (só quando `capture::is_capturing()`);
    /// vão pro frontend em vez de irem pro RetroPad.
    pub captured: Vec<RawInputEvent>,
    /// Gamepads conectados agora: `(guid_hex, nome)`. Sempre preenchido.
    pub gamepads: Vec<(String, String)>,
    /// Pulsos de navegação de menu (d-pad/stick/A/B) desta rodada. O shell só
    /// age neles quando a UI está em menu (fora do jogo ou pausado).
    pub nav: Vec<NavPulse>,
    /// Gamepads que conectaram NESTA rodada: `(guid_hex, nome)`. O shell
    /// emite cada um pro frontend (toast + ícone na topbar).
    pub connected: Vec<(String, String)>,
    /// Guids que desconectaram NESTA rodada.
    pub disconnected: Vec<String>,
}

impl GamepadPoller {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            source: Source::new()?,
            ports: HashMap::new(),
            next_port: 0,
            down: HashMap::new(),
            stick: HashMap::new(),
            rstick: HashMap::new(),
            hat: HashMap::new(),
            applied: HashMap::new(),
            nav_repeat: Default::default(),
            scroll_repeat: HashMap::new(),
            nav_confirm_down: false,
            nav_search_down: false,
            nav_context_down: false,
            nav_page_up_down: false,
            nav_page_down_down: false,
            nav_view_down: false,
            nav_action_down: false,
            nav_tab_prev_down: false,
            nav_tab_next_down: false,
            nav_back_down: false,
            triggers: HashMap::new(),
        })
    }

    /// Deriva os pulsos de navegação de menu do estado segurado (união de
    /// todos os gamepads): d-pad/stick → setas (com auto-repeat), A/B →
    /// confirm/back (borda de subida). Chamado uma vez por `poll`.
    fn nav_pulses(&mut self) -> Vec<NavPulse> {
        let ids = self.source.pads();
        let mut held: HashSet<u32> = HashSet::new();
        for id in ids {
            // Navegação de menu: o stick esquerdo sempre conta como direção.
            held.extend(self.held_indices(id, true));
        }
        let mut out = Vec::new();
        let now = Instant::now();
        let accelerate = NAV_ACCELERATION.load(Ordering::Relaxed);
        let directions = [
            (15u32, NavPulse::Up),
            (16, NavPulse::Down),
            (17, NavPulse::Left),
            (18, NavPulse::Right),
        ];
        for (repeat, (idx, dir)) in self.nav_repeat.iter_mut().zip(directions) {
            if repeat.pulse(held.contains(&idx), now, accelerate) {
                out.push(dir);
            }
        }
        let confirm = held.contains(&0);
        if confirm && !self.nav_confirm_down {
            out.push(NavPulse::Confirm);
        }
        self.nav_confirm_down = confirm;
        let back = held.contains(&1);
        if back && !self.nav_back_down {
            out.push(NavPulse::Back);
        }
        self.nav_back_down = back;

        let search = held.contains(&2); // North / Y
        if search && !self.nav_search_down {
            out.push(NavPulse::Search);
        }
        self.nav_search_down = search;
        let context = held.contains(&11); // Start / ☰
        if context && !self.nav_context_down {
            out.push(NavPulse::Context);
        }
        self.nav_context_down = context;
        let action = held.contains(&3); // West / X
        if action && !self.nav_action_down {
            out.push(NavPulse::Action);
        }
        self.nav_action_down = action;
        let tab_prev = held.contains(&6); // LB
        if tab_prev && !self.nav_tab_prev_down {
            out.push(NavPulse::TabPrev);
        }
        self.nav_tab_prev_down = tab_prev;
        let tab_next = held.contains(&8); // RB
        if tab_next && !self.nav_tab_next_down {
            out.push(NavPulse::TabNext);
        }
        self.nav_tab_next_down = tab_next;
        let page_up = held.contains(&7); // LT
        if page_up && !self.nav_page_up_down {
            out.push(NavPulse::PageUp);
        }
        self.nav_page_up_down = page_up;
        let page_down = held.contains(&9); // RT
        if page_down && !self.nav_page_down_down {
            out.push(NavPulse::PageDown);
        }
        self.nav_page_down_down = page_down;
        let view = held.contains(&10); // Select / View
        if view && !self.nav_view_down {
            out.push(NavPulse::View);
        }
        self.nav_view_down = view;

        // Stick direito: rolagem. Vale o mais inclinado entre os controles.
        let ry = self.rstick.values().map(|&(_, y)| y).fold(0.0f32, |a, y| {
            if y.abs() > a.abs() {
                y
            } else {
                a
            }
        });
        for (dir, active) in [
            (NavPulse::ScrollUp, ry >= SCROLL_THRESHOLD),
            (NavPulse::ScrollDown, ry <= -SCROLL_THRESHOLD),
        ] {
            if !active {
                self.scroll_repeat.remove(&dir);
                continue;
            }
            match self.scroll_repeat.get(&dir) {
                Some(&next) if now < next => {}
                _ => {
                    out.push(dir);
                    self.scroll_repeat
                        .insert(dir, now + scroll_interval(ry.abs()));
                }
            }
        }
        out
    }

    /// Botões físicos segurados + d-pad-como-eixo (hat), para esta conexão
    /// (`PadId`). O stick esquerdo só entra como d-pad quando
    /// `stick_as_dpad` (menu, ou core sem analógico) — no jogo com analógico
    /// ele vai só pro `RETRO_DEVICE_ANALOG`.
    fn held_indices(&self, id: PadId, stick_as_dpad: bool) -> Vec<u32> {
        let mut v = self.down.get(&id).cloned().unwrap_or_default();
        let mut sticks = vec![self.hat.get(&id)];
        if stick_as_dpad {
            sticks.push(self.stick.get(&id));
        }
        for pos in sticks.into_iter().flatten() {
            for i in stick_dpad(pos.0, pos.1) {
                if !v.contains(&i) {
                    v.push(i);
                }
            }
        }
        v
    }

    /// Manda a posição atual dos dois sticks pro `RETRO_DEVICE_ANALOG` da porta.
    fn push_analog(&mut self, id: PadId, uuid: [u8; 16], analog: &AnalogState) {
        let port = self.port_for(id, uuid);
        let (lx, ly) = radial_deadzone(self.stick.get(&id).copied().unwrap_or((0.0, 0.0)));
        let (rx, ry) = radial_deadzone(self.rstick.get(&id).copied().unwrap_or((0.0, 0.0)));
        // fonte: Y+ = cima; libretro: Y+ = baixo → inverte Y.
        analog.set_stick(port, 0, to_axis(lx), to_axis(-ly));
        analog.set_stick(port, 1, to_axis(rx), to_axis(-ry));
    }

    /// `id` identifica a conexão física (uma porta por `PadId`, mesmo se
    /// duas unidades tiverem o mesmo `uuid`/GUID); `uuid` só entra pra achar
    /// a atribuição FIXA salva pelo usuário (`device_port_assignment`), que é
    /// por modelo — duas unidades idênticas com override salvo ainda
    /// competem pela mesma porta preferida, mas isso é inerente ao GUID do
    /// SDL não ter número de série (mesma limitação do RetroArch).
    fn port_for(&mut self, id: PadId, uuid: [u8; 16]) -> usize {
        // Atribuição fixa do usuário vence a ordem de conexão.
        if let Some(p) = mappings::port_for(&guid_hex(uuid)) {
            self.ports.insert(id, p);
            return p;
        }
        let next = &mut self.next_port;
        *self.ports.entry(id).or_insert_with(|| {
            let p = (*next).min(3);
            *next += 1;
            p
        })
    }

    /// Recompõe o RetroPad da `port` a partir dos índices segurados: usa o
    /// override do `guid` (`mappings`) se houver, senão o mapa fixo.
    /// Faz o diff contra o último estado aplicado (trata combinação e release).
    fn recompute(&mut self, id: PadId, uuid: [u8; 16], pad: &RetroPadState, analog: &AnalogState) {
        let port = self.port_for(id, uuid);
        // Core lendo analógico (N64…): o stick esquerdo não dobra como d-pad.
        let stick_as_dpad = !analog.is_used();
        let down = self.held_indices(id, stick_as_dpad);
        let desired: HashSet<RetroPadButton> = mappings::resolve(&guid_hex(uuid), &down)
            .unwrap_or_else(|| {
                down.iter()
                    .filter_map(|i| retropad_from_index(*i))
                    .collect()
            });
        let prev = self.applied.entry(port).or_default();
        for b in prev.difference(&desired) {
            pad.set(port, *b, false);
        }
        for b in desired.difference(prev) {
            pad.set(port, *b, true);
        }
        *prev = desired;
    }

    /// Drena os eventos pendentes e reflete em `pad`/`analog`. Chame ~120Hz.
    pub fn poll(&mut self, pad: &RetroPadState, analog: &AnalogState) -> PollOutcome {
        let mut out = PollOutcome::default();
        let capturing = capture::is_capturing();
        static DEBUG: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let debug = *DEBUG.get_or_init(|| std::env::var_os("REEMU_INPUT_DEBUG").is_some());
        self.source.refresh();
        while let Some((id, event)) = self.source.next_event() {
            let uuid = self.source.uuid(id);
            // Diagnóstico: evento já normalizado (botão/eixo + valor) — pra
            // ver o que um controle manda de verdade.
            if debug && !matches!(event, PadEvent::AxisChanged(_, v) if v.abs() < 0.05) {
                log::info!("controle {}: {event:?}", self.source.name(id));
            }
            match event {
                PadEvent::Connected => {
                    out.connected.push((guid_hex(uuid), self.source.name(id)));
                }
                PadEvent::Disconnected => {
                    out.disconnected.push(guid_hex(uuid));
                    self.down.remove(&id);
                    self.stick.remove(&id);
                    self.rstick.remove(&id);
                    self.hat.remove(&id);
                    self.triggers.retain(|(g, _), _| *g != id);
                    if let Some(&port) = self.ports.get(&id) {
                        analog.set_stick(port, 0, 0, 0);
                        analog.set_stick(port, 1, 0, 0);
                        analog.set_triggers(port, 0, 0);
                    }
                    held::clear();
                    if let Some(port) = self.ports.get(&id).copied() {
                        for b in self.applied.remove(&port).unwrap_or_default() {
                            pad.set(port, b, false);
                        }
                    }
                }
                // Stick esquerdo e d-pad-como-eixo → d-pad. Só fora do modo
                // de captura (só botão).
                PadEvent::AxisChanged(axis, value) if !capturing => {
                    match axis {
                        Axis::LeftStickX => self.stick.entry(id).or_insert((0.0, 0.0)).0 = value,
                        Axis::LeftStickY => self.stick.entry(id).or_insert((0.0, 0.0)).1 = value,
                        Axis::RightStickX => self.rstick.entry(id).or_insert((0.0, 0.0)).0 = value,
                        Axis::RightStickY => self.rstick.entry(id).or_insert((0.0, 0.0)).1 = value,
                        Axis::DPadX => self.hat.entry(id).or_insert((0.0, 0.0)).0 = value,
                        Axis::DPadY => self.hat.entry(id).or_insert((0.0, 0.0)).1 = value,
                    }
                    self.push_analog(id, uuid, analog);
                    self.recompute(id, uuid, pad, analog);
                }
                // L2/R2: aperto decidido aqui, pelo valor com o zero calibrado
                // — o press/release da fonte usa o valor cru.
                PadEvent::ButtonChanged(btn, value) if is_analog_trigger(btn) => {
                    let changed = match self.triggers.entry((id, btn)) {
                        std::collections::hash_map::Entry::Vacant(e) => {
                            e.insert(TriggerCal::new(value)).update(value)
                        }
                        std::collections::hash_map::Entry::Occupied(mut e) => {
                            e.get_mut().update(value)
                        }
                    };
                    if !capturing {
                        self.push_triggers(id, uuid, analog);
                    }
                    if let Some(pressed) = changed {
                        self.button_edge(id, uuid, btn, pressed, capturing, &mut out, pad, analog);
                    }
                }
                PadEvent::ButtonPressed(btn) | PadEvent::ButtonReleased(btn)
                    if is_analog_trigger(btn) => {}
                PadEvent::ButtonPressed(btn) | PadEvent::ButtonReleased(btn) => {
                    let pressed = matches!(event, PadEvent::ButtonPressed(..));
                    self.button_edge(id, uuid, btn, pressed, capturing, &mut out, pad, analog);
                }
                _ => {}
            }
        }
        out.nav = self.nav_pulses();
        out.gamepads = self
            .source
            .pads()
            .into_iter()
            .map(|id| (guid_hex(self.source.uuid(id)), self.source.name(id)))
            .collect();
        out
    }

    /// Pressão calibrada de L2/R2 desta conexão → `analog` da porta dela.
    fn push_triggers(&mut self, id: PadId, uuid: [u8; 16], analog: &AnalogState) {
        let port = self.port_for(id, uuid);
        let level = |b| {
            self.triggers
                .get(&(id, b))
                .map_or(0, |t: &TriggerCal| (t.level * 32767.0).round() as u16)
        };
        analog.set_triggers(
            port,
            level(Button::LeftTrigger2),
            level(Button::RightTrigger2),
        );
    }

    /// Botão físico apertado/solto: captura de binding, conjunto segurado e
    /// recomposição do RetroPad.
    #[allow(clippy::too_many_arguments)]
    fn button_edge(
        &mut self,
        id: PadId,
        uuid: [u8; 16],
        btn: Button,
        pressed: bool,
        capturing: bool,
        out: &mut PollOutcome,
        pad: &RetroPadState,
        analog: &AnalogState,
    ) {
        let index = button_index(btn);
        if capturing {
            // Em captura, só o press interessa (o frontend agrupa a
            // combinação); nada vai pro RetroPad.
            if pressed {
                out.captured.push(RawInputEvent::GamepadButton {
                    device_guid: guid_hex(uuid),
                    index,
                });
            }
            return;
        }
        // Conjunto segurado — físico (recompor RetroPad) + global
        // (`held`, pra resolução de hotkey de combinação).
        let slot = self.down.entry(id).or_default();
        slot.retain(|i| *i != index);
        let ev = RawInputEvent::GamepadButton {
            device_guid: guid_hex(uuid),
            index,
        };
        if pressed {
            slot.push(index);
            held::press(ev);
        } else {
            held::release(&ev);
        }
        if btn == Button::Mode && pressed {
            out.menu_pressed = true;
        }
        self.recompute(id, uuid, pad, analog);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direcao_acelera_so_depois_de_quatro_repeticoes_e_reinicia_ao_soltar() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        for accelerate in [false, true] {
            let mut dir = DirectionRepeat::default();
            assert!(dir.pulse(true, start, accelerate));
            for ms in [380, 530, 680, 830] {
                assert!(!dir.pulse(true, at(ms - 1), accelerate));
                assert!(dir.pulse(true, at(ms), accelerate));
            }
            assert_eq!(dir.pulse(true, at(905), accelerate), accelerate);
            assert!(dir.pulse(true, at(980), accelerate));
            assert!(!dir.pulse(false, at(990), accelerate));
            assert!(dir.pulse(true, at(1000), accelerate));
            assert!(!dir.pulse(true, at(1379), accelerate));
            assert!(dir.pulse(true, at(1380), accelerate));
            assert!(!dir.pulse(true, at(1455), accelerate));
        }
    }

    #[test]
    fn rolagem_mais_rapida_quanto_mais_inclinado() {
        assert_eq!(scroll_interval(SCROLL_THRESHOLD), SCROLL_SLOW);
        assert_eq!(scroll_interval(1.0), SCROLL_FAST);
        let meio = scroll_interval(0.6);
        assert!(meio < SCROLL_SLOW && meio > SCROLL_FAST, "{meio:?}");
        // fora da faixa não passa dos limites
        assert_eq!(scroll_interval(2.0), SCROLL_FAST);
    }

    #[test]
    fn stick_at_rest_is_zero_and_full_tilt_stays_full() {
        // o repouso do DualSense medido no app: (2048, -3328) / 32767
        assert_eq!(radial_deadzone((0.0625, -0.1016)), (0.0, 0.0));
        let (x, y) = radial_deadzone((1.0, 0.0));
        assert!((x - 1.0).abs() < 1e-6 && y == 0.0);
        // logo depois da borda da zona morta: pequeno, sem salto
        let (x, _) = radial_deadzone((0.16, 0.0));
        assert!(x > 0.0 && x < 0.02, "{x}");
    }

    #[test]
    fn trigger_with_offset_rest_is_not_pressed() {
        // DualSense medido: L2 solto em 168/255 com jitter de ±1
        let mut t = TriggerCal::new(168.0 / 255.0);
        assert_eq!(t.update(169.0 / 255.0), None);
        assert_eq!(t.update(167.0 / 255.0), None);
        // apertado até o fundo → conta; solto de volta → solta
        assert_eq!(t.update(1.0), Some(true));
        assert_eq!(t.update(168.0 / 255.0), Some(false));
    }

    #[test]
    fn trigger_level_is_calibrated_pressure() {
        let mut t = TriggerCal::new(0.0);
        t.update(0.02);
        assert_eq!(t.level, 0.0); // zona morta
        t.update(0.5);
        assert!((t.level - 0.5).abs() < 1e-6);
        let mut off = TriggerCal::new(0.6); // zero deslocado
        off.update(0.8);
        assert!((off.level - 0.5).abs() < 1e-3, "{}", off.level);
    }

    #[test]
    fn trigger_with_zero_rest_keeps_the_usual_threshold() {
        let mut t = TriggerCal::new(0.0);
        assert_eq!(t.update(0.2), None);
        assert_eq!(t.update(0.3), Some(true));
        assert_eq!(t.update(0.2), None); // histerese: só solta abaixo de 15%
        assert_eq!(t.update(0.1), Some(false));
        // 1º valor no fundo (segurado na conexão, ou o DualSense com L2/R2
        // presos em 255): não conta até soltar uma vez
        let mut d = TriggerCal::new(1.0);
        assert_eq!(d.update(1.0), None);
        assert_eq!(d.update(0.0), None); // o zero desce pra 0
        assert_eq!(d.update(1.0), Some(true));
        assert_eq!(d.update(0.0), Some(false));
    }

    #[test]
    fn button_mapping_libretro_convention() {
        assert_eq!(button_to_retropad(Button::South), Some(RetroPadButton::B));
        assert_eq!(button_to_retropad(Button::East), Some(RetroPadButton::A));
        assert_eq!(button_to_retropad(Button::West), Some(RetroPadButton::Y));
        assert_eq!(button_to_retropad(Button::North), Some(RetroPadButton::X));
        assert_eq!(
            button_to_retropad(Button::DPadLeft),
            Some(RetroPadButton::Left)
        );
        assert_eq!(button_to_retropad(Button::Mode), None);
        assert_eq!(button_to_retropad(Button::C), None);
    }

    #[test]
    fn guid_hex_is_lowercase_32_chars() {
        let mut uuid = [0u8; 16];
        uuid[0] = 0x03;
        uuid[15] = 0xab;
        let s = guid_hex(uuid);
        assert_eq!(s.len(), 32);
        assert!(s.starts_with("03"));
        assert!(s.ends_with("ab"));
        assert_eq!(s, s.to_lowercase());
    }

    #[test]
    fn stick_maps_to_dpad_past_threshold() {
        assert_eq!(stick_dpad(0.0, 0.0), Vec::<u32>::new());
        assert_eq!(stick_dpad(0.2, -0.2), Vec::<u32>::new()); // dentro do limiar
        assert_eq!(stick_dpad(0.0, 1.0), vec![15]); // cima
        assert_eq!(stick_dpad(0.0, -1.0), vec![16]); // baixo
        assert_eq!(stick_dpad(-1.0, 0.0), vec![17]); // esquerda
        assert_eq!(stick_dpad(0.9, 0.9), vec![15, 18]); // diagonal cima-direita
                                                        // e o índice bate com o mapa fixo → RetroPad
        assert_eq!(retropad_from_index(15), Some(RetroPadButton::Up));
        assert_eq!(retropad_from_index(18), Some(RetroPadButton::Right));
    }

    #[test]
    fn button_index_is_distinct_for_known_buttons() {
        let known = [
            Button::South,
            Button::East,
            Button::North,
            Button::West,
            Button::Select,
            Button::Start,
            Button::DPadUp,
        ];
        let mut seen: Vec<u32> = known.iter().map(|b| button_index(*b)).collect();
        seen.sort_unstable();
        seen.dedup();
        assert_eq!(seen.len(), known.len());
    }
}

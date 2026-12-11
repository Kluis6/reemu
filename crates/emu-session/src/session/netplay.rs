//! O netplay da sessão, do lado do pai: os métodos da partida na `EmuSession`,
//! o sink de eventos e o que a thread da sessão faz com o preparo, os eventos
//! do filho e o fim da partida. Saiu de `session.rs`.

use super::{
    apply_pause, wait_for_reply, ChildProc, Command, EmuSession, InboundEvent, SessionError,
    SessionState, Shared, NETPLAY_PREPARE_TIMEOUT,
};
use core_ipc::{NetplayEvent, ToChild, ToParent};
use domain::audio::AudioSink;
use domain::core_loader::{CoreId, SystemAvInfo};
use netplay::{EndReason, Role};
use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

impl EmuSession {
    /// Registra quem recebe os eventos da partida de netplay. O sink é chamado
    /// na thread da sessão que lê o filho, fora das travas dela, como o
    /// `RaHostSink`: não pode esperar por uma chamada desta sessão. Trocar o
    /// sink com a partida rodando vale a partir do próximo evento; sem sink,
    /// os eventos só vão ao log.
    pub fn set_netplay_sink(&self, sink: NetplaySink) {
        *self
            .shared
            .netplay_sink
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = Some(sink);
    }

    /// Prepara a partida no jogo aberto e devolve `(impressão digital,
    /// candidatos)` do filho, para o outro jogador. Espera o `NetplayLocal`
    /// por até 30 s (`NETPLAY_PREPARE_TIMEOUT`, e então
    /// `NetplayPrepareTimeout`). Sem jogo aberto falha na hora (`NoGame`); com
    /// uma partida já conectada, com um `Error` do filho no preparo (que
    /// também vai ao sink) ou com o filho fechando no meio, devolve `Netplay`.
    pub fn netplay_prepare(
        &self,
        args: NetplayPrepareArgs,
    ) -> Result<(String, Vec<String>), SessionError> {
        self.call(|reply| Command::NetplayPrepare(args, reply))?
    }

    /// Entrega ao filho a impressão digital e os candidatos do outro jogador.
    /// O resultado chega pelo sink: `Connected` ou `Error`. Só o `Error`
    /// "nenhum candidato do outro jogador serve" deixa o preparo de pé para
    /// outro `netplay_peer`. Qualquer outro `Error` (nenhum caminho depois dos
    /// 60 s de sonda, o handshake QUIC que não termina em 10 s, a partida que
    /// não sobe no filho) já gastou o socket e o certificado do preparo: a nova
    /// tentativa pede um `netplay_prepare` novo nos dois lados, que publica
    /// impressão digital e candidatos novos.
    pub fn netplay_peer(
        &self,
        fingerprint: String,
        candidates: Vec<String>,
    ) -> Result<(), SessionError> {
        self.netplay_send(ToChild::NetplayPeer {
            fingerprint,
            candidates,
        })
    }

    /// Começa a partida depois do `Connected`; ela entra quando os dois lados
    /// começaram (`Running` no sink). `input_delay` vazio deixa o motor
    /// escolher pelo RTT; `local_port` é 0 no host e 1 no convidado.
    pub fn netplay_start(
        &self,
        input_delay: Option<u8>,
        local_port: u8,
    ) -> Result<(), SessionError> {
        self.netplay_send(ToChild::NetplayStart {
            input_delay,
            local_port,
        })
    }

    /// Convidado que recebeu `NeedsLoad` com a ROM oferecida pelo host: abre o
    /// core no mesmo processo filho que já segura o link conectado, sem ler nem
    /// gravar `.srm` na pasta de saves do usuário.
    pub fn load_for_netplay_guest(
        &self,
        core_id: &str,
        rom_path: &str,
        initial_option_values: HashMap<String, String>,
    ) -> Result<SystemAvInfo, SessionError> {
        self.call(|reply| {
            Command::Load(
                CoreId(core_id.to_string()),
                rom_path.to_string(),
                initial_option_values,
                true,
                reply,
            )
        })?
        .map_err(SessionError::from)
    }

    /// Depois de [`Self::load_for_netplay_guest`], liga o core carregado ao
    /// link já aberto pelo filho para concluir o handshake e emitir `Connected`.
    pub fn netplay_attach_loaded(&self) -> Result<(), SessionError> {
        self.netplay_send(ToChild::NetplayAttachLoaded)
    }

    /// Muda o atraso de input da partida (0 a 4 frames).
    pub fn netplay_set_input_delay(&self, frames: u8) -> Result<(), SessionError> {
        self.netplay_send(ToChild::NetplaySetInputDelay(frames))
    }

    /// Inverte as portas 0 e 1 entre os dois jogadores durante a partida.
    pub fn netplay_swap_sides(&self) -> Result<(), SessionError> {
        self.netplay_send(ToChild::NetplaySwapSides)
    }

    /// Pausa (`true`) ou retoma a partida, nos dois lados. Com a partida
    /// conectada, passa por `SetPaused` + `PausedAck` para sincronizar o estado
    /// local com o filho sem corrida contra `PeerPaused`. Antes do `Connected`,
    /// envia `NetplayPause` para o filho registrar o aviso sem bloquear.
    pub fn netplay_pause(&self, on: bool) -> Result<(), SessionError> {
        if self.netplay_active() {
            self.call(|reply| Command::SetPaused(on, reply))?
                .map_err(|_| SessionError::Netplay("netplay: pausa recusada".into()))
        } else {
            self.netplay_send(ToChild::NetplayPause(on))
        }
    }

    /// Sai da partida (`EndReason::LocalLeft`) e volta assim que o pedido sai
    /// para o filho, sem esperar o fim. Com a partida conectada, o `Ended`
    /// chega depois pelo sink; com só o preparo feito (antes do `Connected`),
    /// nenhum evento vem, e quem chama não deve esperar um. Sem jogo aberto,
    /// não há o que encerrar: `Ok(())`.
    pub fn netplay_stop(&self) -> Result<(), SessionError> {
        match self.netplay_send(ToChild::NetplayStop {
            reason: EndReason::LocalLeft,
        }) {
            Err(SessionError::NoGame) => Ok(()),
            sent => sent,
        }
    }

    /// Há partida de netplay conectada agora: do `Connected` ao `Ended` (ou a
    /// um `Error`, ou ao fim do filho).
    pub fn netplay_active(&self) -> bool {
        self.shared.netplay_active.load(Ordering::Acquire)
    }

    /// Repassa ao filho um comando de netplay que ele não responde. `NoGame`
    /// sem filho.
    fn netplay_send(&self, msg: ToChild) -> Result<(), SessionError> {
        self.call(|reply| Command::NetplaySend(Box::new(msg), reply))?
    }
}

/// Quem recebe os eventos da partida de netplay
/// (`EmuSession::set_netplay_sink`). Chamado na thread da sessão que lê o
/// filho, fora das travas dela.
pub type NetplaySink = Arc<dyn Fn(NetplayEvent) + Send + Sync>;

/// O pedido de `EmuSession::netplay_prepare`, repassado ao filho no
/// `NetplayPrepare`.
#[derive(Debug, Clone)]
pub struct NetplayPrepareArgs {
    /// Identificador da sessão de netplay.
    pub session_id: String,
    /// Host (porta 0) ou convidado (porta 1).
    pub role: netplay::Role,
    /// `system_id` do catálogo: o manifesto e a tabela de BIOS.
    pub system: String,
    /// Botões verificados da ficha do core (`NetplayVerified::buttons`, R1).
    pub buttons: u16,
    /// Opções de core forçadas durante a partida para garantir determinismo
    /// (`NetplayVerified::forced_options`), restauradas ao encerrar.
    pub forced_options: Vec<(String, String)>,
    /// Servidores STUN, `host:porta`, na ordem de tentativa.
    pub stun_servers: Vec<String>,
    /// Credenciais do relay TURN, se houver.
    pub relay: Option<core_ipc::RelayCredentials>,
    /// O host oferece a ROM a quem não tem o jogo.
    pub rom_offer: bool,
    /// Só pelo relay, sem tentar o caminho direto.
    pub relay_only: bool,
}

/// A partida de netplay do lado do pai, além do `netplay_active`.
#[derive(Default)]
pub(super) struct NetplayState {
    /// Sequência monotônica que amarra cada `NetplayPrepare` ao seu `NetplayLocal`.
    pub(super) prepare_seq: u64,
    /// Papel do último `netplay_prepare` que o filho aceitou (respondeu com o
    /// `NetplayLocal`). Gravado só aí, depois da espera: um `Ended` de partida
    /// anterior ainda na fila, tratado durante a espera, não o apaga. Só vale
    /// com o `netplay_active` ligado: um `Connected` sempre vem de um preparo,
    /// e o último é o dele. Esquecido no `Ended` e quando o filho acaba; um
    /// `Error` não o apaga. Depois de "nenhum candidato do outro jogador
    /// serve" (que vem depois do `NetplayLocal`) o filho guarda o preparo para
    /// outro `NetplayPeer`; depois de qualquer outro `Error` o preparo acabou,
    /// e o próximo `Connected` só vem de um `netplay_prepare` novo, que grava
    /// o papel de novo.
    pub(super) role: Option<Role>,
    /// Última lista de `set_cheats` dada ao filho atual. O filho zera os
    /// cheats no início da partida e não os devolve: o pai reenvia no `Ended`.
    pub(super) cheats: Option<Vec<domain::cheats::CheatCode>>,
    /// Últimos `(enabled, budget_bytes, stride)` de `configure_rewind` dados
    /// ao filho atual; o filho desliga o rewind na partida, e o pai reenvia
    /// no `Ended`.
    pub(super) rewind: Option<(bool, usize, u32)>,
}

/// Evento de netplay do filho: atualiza a partida do lado do pai e repassa
/// ao sink, já com o `netplay_active` novo. `Connected` e `Running` ligam,
/// `Ended` e `Error` desligam; no `Ended`, o papel é esquecido e os cheats e o
/// rewind voltam ao filho. O `PeerPaused` é também a pausa ou a retomada do
/// pai ([`apply_pause`]), antes do sink: a pausa da partida é uma só para os
/// dois jogadores, e o filho já parou ou voltou a rodar o jogo. Sem jogo
/// aberto (`Idle`: o `Unload` põe o estado aí antes de pedir a SRAM, e o
/// [`end_netplay_with_child`] vem depois do `Load` ou do `Unload`), um
/// `PeerPaused` atrasado não mexe no estado.
pub(super) fn on_netplay_event(
    shared: &Shared,
    audio: &mut Option<Box<dyn AudioSink>>,
    event: NetplayEvent,
) {
    match &event {
        NetplayEvent::PeerPaused(on) => {
            log::info!("netplay: {event:?}");
            if shared.state() != SessionState::Idle {
                apply_pause(shared, audio, *on);
            }
        }
        NetplayEvent::Connected | NetplayEvent::Running { .. } => {
            shared.netplay_active.store(true, Ordering::Release);
            log::info!("netplay: {event:?}");
        }
        NetplayEvent::Error(why) => {
            shared.netplay_active.store(false, Ordering::Release);
            log::warn!("netplay: erro do filho: {why}");
        }
        NetplayEvent::Ended { .. } => {
            shared.netplay_active.store(false, Ordering::Release);
            log::info!("netplay: {event:?}");
            restore_after_match(shared);
        }
        // O `rom_bytes` pode ser a ROM inteira: fora do log.
        NetplayEvent::NeedsLoad { .. } => log::info!("netplay: o filho pede o jogo do manifesto"),
        NetplayEvent::Stats(_) | NetplayEvent::TransferProgress { .. } => {
            log::debug!("netplay: {event:?}")
        }
        _ => log::info!("netplay: {event:?}"),
    }
    let sink = shared
        .netplay_sink
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    if let Some(sink) = sink {
        sink(event);
    }
}

/// Fim da partida: o filho deixou o rewind desligado e os cheats zerados, e o
/// pai devolve os últimos que deu a ele (só os que deu). O papel é esquecido.
fn restore_after_match(shared: &Shared) {
    let (cheats, rewind) = {
        let mut np = shared.netplay.lock().unwrap_or_else(|p| p.into_inner());
        np.role = None;
        (np.cheats.clone(), np.rewind)
    };
    let ch = shared
        .child_channel
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let Some(ch) = ch else { return };
    if let Some(cheats) = cheats {
        let _ = ch.send(&ToChild::SetCheats(cheats), &[]);
    }
    if let Some((enabled, budget_bytes, stride)) = rewind {
        let _ = ch.send(
            &ToChild::ConfigureRewind {
                enabled,
                budget_bytes,
                stride,
            },
            &[],
        );
    }
}

/// `netplay_prepare` na thread da sessão: manda o `NetplayPrepare` e espera o
/// `NetplayLocal`, tratando no meio o que mais o filho mandar. Um `Error` ou
/// um `NeedsLoad` do filho encerra a espera com `Err` e vai também ao sink.
pub(super) fn prepare_netplay(
    args: NetplayPrepareArgs,
    child: Option<(&ChildProc, &Receiver<InboundEvent>)>,
    shared: &Shared,
    sink: &mut Option<Box<dyn AudioSink>>,
    ring: &mut Option<core_ipc::FrameRing>,
) -> Result<(String, Vec<String>), SessionError> {
    let Some((p, erx)) = child else {
        if shared.vk_local_active.load(Ordering::Acquire) {
            // Há jogo, mas o core roda no processo do app (rota Vulkan local).
            return Err(SessionError::Netplay(
                "netplay: o core deste jogo roda dentro do app e não joga online".into(),
            ));
        }
        return Err(SessionError::NoGame);
    };
    if shared.netplay_active.load(Ordering::Acquire) {
        // O filho só avisaria, e a espera iria até o prazo.
        return Err(SessionError::Netplay(
            "netplay: já há uma partida conectada".into(),
        ));
    }
    let NetplayPrepareArgs {
        session_id,
        role,
        system,
        buttons,
        forced_options,
        stun_servers,
        relay,
        rom_offer,
        relay_only,
    } = args;
    let request_id = {
        let mut np = shared.netplay.lock().unwrap_or_else(|p| p.into_inner());
        np.prepare_seq = np.prepare_seq.wrapping_add(1).max(1);
        np.prepare_seq
    };
    let msg = ToChild::NetplayPrepare {
        request_id,
        session_id,
        role,
        system,
        buttons,
        forced_options,
        stun_servers,
        relay,
        rom_offer,
        relay_only,
    };
    p.channel.send(&msg, &[]).map_err(|e| {
        SessionError::Netplay(format!(
            "netplay: o preparo não chegou ao processo do jogo: {e}"
        ))
    })?;
    let asked = Instant::now();
    let outcome = wait_for_reply(
        erx,
        NETPLAY_PREPARE_TIMEOUT,
        shared,
        sink,
        ring,
        |ev| match ev.msg {
            ToParent::NetplayLocal {
                request_id: id,
                fingerprint,
                candidates,
            } if id == request_id => Ok(Ok((fingerprint, candidates))),
            ToParent::NetplayLocal { request_id: id, .. } => {
                log::debug!(
                    "netplay: NetplayLocal atrasado descartado (recebido {id}, esperado {request_id})"
                );
                Err(ev)
            }
            ToParent::NetplayEvent(
                event @ (NetplayEvent::Error(_) | NetplayEvent::NeedsLoad { .. }),
            ) => Ok(Err(event)),
            _ => Err(ev),
        },
    );
    match outcome {
        Some(Ok(local)) => {
            shared
                .netplay
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .role = Some(role);
            Ok(local)
        }
        Some(Err(event)) => {
            let err = match &event {
                NetplayEvent::Error(why) => SessionError::Netplay(why.clone()),
                _ => SessionError::Netplay(
                    "netplay: o processo do jogo está sem o jogo aberto".into(),
                ),
            };
            on_netplay_event(shared, sink, event);
            Err(err)
        }
        // `wait_for_reply` só desiste antes do prazo quando o canal fecha.
        None if asked.elapsed() < NETPLAY_PREPARE_TIMEOUT => Err(SessionError::Netplay(
            "netplay: o processo do jogo fechou durante o preparo".into(),
        )),
        None => Err(SessionError::NetplayPrepareTimeout),
    }
}

/// O filho acabou (troca de jogo, `unload`): a partida era dele. O que ele
/// mandou de netplay antes de sair (o `Ended` da partida que o `Shutdown`
/// fechou) ainda vai ao sink; se a partida seguia sem `Ended` (o filho morto à
/// força), o pai manda um `Ended { LocalLeft }`. Os cheats e o rewind
/// guardados saem antes, para não voltarem a um filho que acabou: o jogo
/// seguinte recebe os dele do app. O estado já é `Idle`: um `PeerPaused` que
/// sobrou na fila não o muda.
pub(super) fn end_netplay_with_child(
    shared: &Shared,
    audio: &mut Option<Box<dyn AudioSink>>,
    events: Option<Receiver<InboundEvent>>,
) {
    {
        let mut np = shared.netplay.lock().unwrap_or_else(|p| p.into_inner());
        np.cheats = None;
        np.rewind = None;
    }
    if let Some(erx) = events {
        for ev in erx.try_iter() {
            if let ToParent::NetplayEvent(event) = ev.msg {
                on_netplay_event(shared, audio, event);
            }
        }
    }
    if shared.netplay_active.load(Ordering::Acquire) {
        on_netplay_event(
            shared,
            audio,
            NetplayEvent::Ended {
                reason: EndReason::LocalLeft,
            },
        );
    }
    *shared.netplay.lock().unwrap_or_else(|p| p.into_inner()) = NetplayState::default();
}

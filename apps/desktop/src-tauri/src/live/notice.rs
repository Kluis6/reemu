//! O aviso do sistema para quem não está olhando a janela: o texto de cada aviso, guardado no
//! idioma da interface, e o pedido da notificação ao plugin.
//!
//! Os textos chegam da interface (como os rótulos da bandeja) com o marcador `{minutes}` intacto;
//! aqui ele vira o número de minutos de `BACKGROUND_LIMIT`, que é o único lugar com o prazo.

use std::sync::{Mutex, PoisonError};

use log::{info, warn};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_notification::NotificationExt;

use super::machine::{Notice, BACKGROUND_LIMIT};

const MARKER: &str = "{minutes}";

/// Os quatro textos dos dois avisos.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NoticeTexts {
    pub still_live_title: String,
    pub still_live_body: String,
    pub ended_title: String,
    pub ended_body: String,
}

impl Default for NoticeTexts {
    /// Os textos em português, para enquanto a interface não mandou os seus.
    fn default() -> Self {
        Self {
            still_live_title: "Você continua ao vivo".into(),
            still_live_body: "O jogo está pausado. Se o ReEmu ficar na bandeja, a transmissão encerra em {minutes} minutos.".into(),
            ended_title: "Transmissão encerrada".into(),
            ended_body: "O ReEmu ficou {minutes} minutos em segundo plano com o jogo pausado.".into(),
        }
    }
}

impl NoticeTexts {
    /// Os textos recebidos, com o padrão no lugar de cada um que veio vazio.
    fn received(received: NoticeTexts) -> Self {
        let defaults = Self::default();
        let pick = |text: String, default: String| {
            if text.trim().is_empty() {
                default
            } else {
                text
            }
        };
        Self {
            still_live_title: pick(received.still_live_title, defaults.still_live_title),
            still_live_body: pick(received.still_live_body, defaults.still_live_body),
            ended_title: pick(received.ended_title, defaults.ended_title),
            ended_body: pick(received.ended_body, defaults.ended_body),
        }
    }
}

/// Os textos guardados, no estado do app.
#[derive(Default)]
pub(crate) struct NoticeState {
    texts: Mutex<NoticeTexts>,
}

impl NoticeState {
    fn set(&self, texts: NoticeTexts) {
        *self.texts.lock().unwrap_or_else(PoisonError::into_inner) = NoticeTexts::received(texts);
    }

    fn texts(&self) -> NoticeTexts {
        self.texts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// Troca todas as ocorrências de `{minutes}` pelo número, e nada mais.
pub(crate) fn fill(template: &str, minutes: u64) -> String {
    template.replace(MARKER, &minutes.to_string())
}

/// Título e corpo do aviso, com o prazo já escrito.
fn texts_for(texts: &NoticeTexts, notice: Notice) -> (String, String) {
    let minutes = BACKGROUND_LIMIT.as_secs() / 60;
    let (title, body) = match notice {
        Notice::StillLive => (&texts.still_live_title, &texts.still_live_body),
        Notice::EndedInBackground => (&texts.ended_title, &texts.ended_body),
    };
    (fill(title, minutes), fill(body, minutes))
}

/// Pede a notificação do sistema. Uma falha vira uma linha no log e nada mais: o aviso nunca
/// muda a transmissão nem o prazo. `Ok` não prova que a notificação apareceu (no Windows e no
/// macOS o plugin entrega o pedido a uma tarefa e descarta o resultado), por isso o pedido
/// também deixa uma linha de log com o nome do aviso, sem texto nem endereço.
pub(crate) fn show(app: &AppHandle, notice: Notice) {
    let texts = app
        .try_state::<NoticeState>()
        .map(|state| state.texts())
        .unwrap_or_default();
    let (title, body) = texts_for(&texts, notice);
    info!(target: "live", "notificação do sistema pedida: {notice:?}");
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        warn!(target: "live", "a notificação do sistema não pôde ser mostrada: {e}");
    }
}

/// A interface entrega os textos dos avisos no idioma atual, com `{minutes}` intacto. Um texto
/// vazio mantém o padrão daquele campo.
#[tauri::command]
pub(crate) fn live_set_notice_labels(
    state: State<'_, NoticeState>,
    still_live_title: String,
    still_live_body: String,
    ended_title: String,
    ended_body: String,
) {
    state.set(NoticeTexts {
        still_live_title,
        still_live_body,
        ended_title,
        ended_body,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom() -> NoticeTexts {
        NoticeTexts {
            still_live_title: "Still live".into(),
            still_live_body: "Ends in {minutes} minutes".into(),
            ended_title: "Ended".into(),
            ended_body: "{minutes} minutes in the tray".into(),
        }
    }

    #[test]
    fn fill_replaces_every_marker() {
        assert_eq!(fill("{minutes} e {minutes}", 10), "10 e 10");
    }

    #[test]
    fn fill_leaves_a_text_without_marker_alone() {
        assert_eq!(fill("sem marcador {outro}", 10), "sem marcador {outro}");
    }

    #[test]
    fn each_notice_gets_its_own_stored_texts_with_the_limit_in_minutes() {
        let minutes = BACKGROUND_LIMIT.as_secs() / 60;
        assert_eq!(
            texts_for(&custom(), Notice::StillLive),
            ("Still live".into(), format!("Ends in {minutes} minutes"))
        );
        assert_eq!(
            texts_for(&custom(), Notice::EndedInBackground),
            ("Ended".into(), format!("{minutes} minutes in the tray"))
        );
    }

    #[test]
    fn the_defaults_are_the_portuguese_texts_with_the_limit_filled() {
        let defaults = NoticeTexts::default();
        assert_eq!(
            texts_for(&defaults, Notice::StillLive),
            (
                "Você continua ao vivo".into(),
                "O jogo está pausado. Se o ReEmu ficar na bandeja, a transmissão encerra em 10 minutos."
                    .into()
            )
        );
        assert_eq!(
            texts_for(&defaults, Notice::EndedInBackground),
            (
                "Transmissão encerrada".into(),
                "O ReEmu ficou 10 minutos em segundo plano com o jogo pausado.".into()
            )
        );
    }

    #[test]
    fn the_state_starts_with_the_defaults() {
        assert_eq!(NoticeState::default().texts(), NoticeTexts::default());
    }

    #[test]
    fn storing_texts_replaces_them_and_empty_ones_keep_the_defaults() {
        let state = NoticeState::default();
        state.set(custom());
        assert_eq!(state.texts(), custom());

        state.set(NoticeTexts {
            still_live_title: String::new(),
            still_live_body: "   ".into(),
            ended_title: "Ended".into(),
            ended_body: String::new(),
        });
        let defaults = NoticeTexts::default();
        assert_eq!(
            state.texts(),
            NoticeTexts {
                still_live_title: defaults.still_live_title,
                still_live_body: defaults.still_live_body,
                ended_title: "Ended".into(),
                ended_body: defaults.ended_body,
            }
        );
    }
}

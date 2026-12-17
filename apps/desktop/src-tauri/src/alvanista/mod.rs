//! "Entrar com Alvanista": OAuth 2.0 com PKCE contra o provedor do Alvanista
//! (rede social de jogos), com o navegador do sistema e um callback em
//! `127.0.0.1` (RFC 8252). `profile:read` espelha o perfil; `saves` entra
//! quando a pessoa liga o cloud save.
//!
//! Núcleo trazido do PR #1, de Edward Facundo (Tellurian), sem a reserva dos
//! tokens no SQLite e sem a adoção de bancos de pré-lançamento.
//!
//! - `config`: URLs do serviço e URL de autorização;
//! - `pkce`: verifier, challenge S256 e state;
//! - `loopback`: o servidor de uma conexão que recebe o `code`;
//! - `client`: troca do code, renovação, revogação e `GET /me`;
//! - `store`: tokens no chaveiro, `device_id` e o espelho.
//!
//! Toda rede passa por aqui (Rust), nunca pelo webview. Os comandos Tauri
//! ficam no fim deste arquivo.

pub mod articles;
pub mod client;
pub mod config;
pub mod home;
pub mod loopback;
pub mod pkce;
pub mod store;
#[cfg(test)]
pub(crate) mod test_api;

use crate::sync::SyncService;
use client::{Client, ClientError};
use loopback::{Lang, LoopbackError};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;
use store::{ClearError, Loaded, Mirror, Store, Tokens};
use tauri::{AppHandle, Manager};

/// Quanto o navegador tem para o usuário aprovar.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5 * 60);

/// O que a tela de Perfil recebe. Nunca leva token: só o espelho do perfil
/// e os avisos.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct AlvanistaStatus {
    pub connected: bool,
    pub username: Option<String>,
    pub avatar_url: Option<String>,
    /// Capa do perfil, para o banner do drawer de perfil.
    pub hero_url: Option<String>,
    pub bio: Option<String>,
    pub profile_url: Option<String>,
    /// Mostrando o último perfil guardado porque o Alvanista não respondeu.
    pub offline: bool,
    /// A conexão acabou (revogada no site, por exemplo); os tokens já saíram.
    pub ended: bool,
    /// O cartão do perfil que o `/me` mandou (ou o último guardado).
    pub card: Option<serde_json::Value>,
    /// Quando o perfil foi lido do Alvanista (segundos Unix).
    pub fetched_at: Option<i64>,
    /// Quando esta conexão começou (segundos Unix); `None` em sessões antigas.
    pub connected_at: Option<i64>,
    /// O rótulo deste aparelho no Alvanista, quando conectado.
    pub device_label: Option<String>,
    /// O plano da conta libera o sync de saves? `None` quando o `/me` ainda
    /// não disse (espelho de antes do campo, ou sem espelho).
    pub save_sync: Option<bool>,
    /// Escopos desta sessão; vazio sem sessão.
    pub scopes: Vec<String>,
}

impl AlvanistaStatus {
    fn from_mirror(m: Mirror, offline: bool, connected_at: Option<i64>) -> Self {
        Self {
            save_sync: m.save_sync,
            scopes: Vec::new(),
            connected: true,
            username: Some(m.username),
            avatar_url: m.avatar_url,
            hero_url: m.hero_url,
            bio: m.bio,
            profile_url: Some(m.profile_url),
            offline,
            ended: false,
            card: m.card,
            fetched_at: Some(m.fetched_at),
            connected_at,
            device_label: Some(config::device_label().to_owned()),
        }
    }

    /// Conectado sem espelho (o `/me` ainda não respondeu).
    fn without_mirror(offline: bool, connected_at: Option<i64>) -> Self {
        Self {
            connected: true,
            offline,
            connected_at,
            device_label: Some(config::device_label().to_owned()),
            ..Default::default()
        }
    }
}

/// O estado do Tauri: um cliente (e um armazenamento) para todos os
/// comandos, mais o contador que decide qual tentativa de conexão ainda
/// vale. Começar ou cancelar uma tentativa sobe o contador; a tentativa
/// antiga vê a mudança e para antes de trocar o code ou de gravar tokens.
pub struct Alvanista {
    client: Client,
    generation: Arc<AtomicU64>,
    /// O aparelho do cloud save desta máquina: sai junto com a conta.
    sync: OnceLock<Arc<SyncService>>,
    /// Evita duas buscas simultâneas de `/api/partner/v1/home`.
    home_lock: tokio::sync::Mutex<()>,
    /// Coordenador de presenca: avisa `"offline"` antes de revogar a sessao.
    presence: OnceLock<crate::presence::ActivityCoordinator>,
    /// O que a transmissão ao vivo do plano era na última leitura do `/me`, e
    /// quando foi lida (relógio monotônico). Só em memória: sai com a conta.
    live_reading: std::sync::Mutex<Option<LiveReading>>,
}

/// Uma leitura do `/me`: a chave `live` (ausente vira `None`) e o instante.
#[derive(Clone, Copy)]
struct LiveReading {
    live: Option<client::LiveEntitlement>,
    read_at: std::time::Instant,
}

impl Alvanista {
    pub fn new(client: Client) -> Self {
        Self {
            client,
            generation: Arc::new(AtomicU64::new(0)),
            sync: OnceLock::new(),
            home_lock: tokio::sync::Mutex::new(()),
            presence: OnceLock::new(),
            live_reading: std::sync::Mutex::new(None),
        }
    }

    fn set_live_reading(&self, reading: Option<LiveReading>) {
        *self
            .live_reading
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = reading;
    }

    fn live_reading(&self) -> Option<LiveReading> {
        *self
            .live_reading
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// O plano libera a transmissão? Devolve a última leitura se for mais nova
    /// que `max_age`; senão relê o `/me` pelo mesmo caminho de `status`. Se a
    /// releitura falhar, vale a leitura anterior. `None` sem sessão, sem a
    /// chave `live` no `/me`, ou sem nenhuma leitura que tenha dado certo.
    pub(crate) async fn live_entitlement(
        &self,
        max_age: Duration,
    ) -> Option<client::LiveEntitlement> {
        if let Some(r) = self.live_reading() {
            if r.read_at.elapsed() < max_age {
                return r.live;
            }
        }
        match self.stored_session().await {
            Ok(Some(session)) => {
                let _ = self.status_from(session.tokens, None).await;
            }
            Ok(None) => self.set_live_reading(None),
            Err(e) => log::warn!("alvanista: não leu a sessão: {e}"),
        }
        self.live_reading().and_then(|r| r.live)
    }

    /// A sessão guardada tem este escopo? Sem sessão, `false`.
    pub(crate) async fn has_scope(&self, scope: &str) -> bool {
        if !self.has_session().await {
            return false;
        }
        match self.store().scopes().await {
            Ok(scopes) => scopes.iter().any(|s| s == scope),
            Err(e) => {
                log::warn!("alvanista: escopos ilegíveis: {e}");
                false
            }
        }
    }

    /// Liga o cloud save: desconectar revoga o aparelho, e uma conexão que
    /// acabou no site o esquece. Só a primeira chamada vale.
    pub fn attach_sync(&self, sync: Arc<SyncService>) {
        let _ = self.sync.set(sync);
    }

    /// Liga o coordenador de presenca para emitir `"offline"` ao desconectar.
    pub fn attach_presence(&self, presence: crate::presence::ActivityCoordinator) {
        let _ = self.presence.set(presence);
    }

    /// O aparelho do cloud save sai com a conta. `revoke`: avisa o servidor
    /// com o token do aparelho (não com o par do parceiro). Nunca falha
    /// quem chama: o que sobrar vai para o log.
    async fn forget_save_device(&self, revoke: bool) {
        let Some(sync) = self.sync.get() else {
            return;
        };
        if let Err(e) = sync.forget_device(revoke).await {
            log::warn!("alvanista: aparelho do cloud save não esquecido: {e}");
        }
    }

    #[cfg(test)]
    pub(crate) fn store(&self) -> &Store {
        self.client.store()
    }

    #[cfg(not(test))]
    fn store(&self) -> &Store {
        self.client.store()
    }

    pub(crate) fn client(&self) -> Client {
        self.client.clone()
    }

    pub(crate) fn repo(&self) -> db::AlvanistaRepo {
        db::AlvanistaRepo::new(self.store().db().clone())
    }

    /// O par de tokens da sessão, para o sync pedir o aparelho em nome da
    /// conta. `None` sem sessão (e sem tocar o chaveiro nem a rede).
    pub(crate) async fn session_tokens(&self) -> Result<Option<Tokens>, String> {
        Ok(self.stored_session().await?.map(|l| l.tokens))
    }

    /// Renova o par (gravando o novo), para o sync repetir o pedido que
    /// voltou 401. Se a conta acabou no site, o aparelho do cloud save sai
    /// junto (revogado, se ainda der).
    ///
    /// Tudo numa tarefa própria: o sync pode desistir de esperar (o prazo de
    /// antes de abrir um jogo), e nem a troca do par nem o esquecer do
    /// aparelho podem ficar pela metade.
    pub(crate) async fn renew(&self, current: &Tokens) -> Result<Tokens, ClientError> {
        let client = self.client.clone();
        let sync = self.sync.get().cloned();
        let current = current.clone();
        tokio::spawn(async move {
            let renewed = client.refresh(&current).await;
            if let (Err(ClientError::AuthEnded), Some(sync)) = (&renewed, sync) {
                if let Err(e) = sync.forget_device(true).await {
                    log::warn!("alvanista: aparelho do cloud save não esquecido: {e}");
                }
            }
            renewed
        })
        .await
        .unwrap_or_else(|e| {
            Err(ClientError::Transient(format!(
                "renovação interrompida: {e}"
            )))
        })
    }

    /// Há sessão marcada? Só o SQLite: o sync decide por aqui e lê o par do
    /// chaveiro uma vez, quando vai usá-lo.
    pub(crate) async fn has_session(&self) -> bool {
        match self.store().has_session().await {
            Ok(on) => on,
            Err(e) => {
                log::warn!("alvanista: não leu o marcador de sessão: {e}");
                false
            }
        }
    }

    /// O plano libera o sync de saves? Pelo espelho, sem chaveiro nem rede.
    pub(crate) async fn mirrored_save_sync(&self) -> Option<bool> {
        match self.store().mirror_get().await {
            Ok(mirror) => mirror.and_then(|m| m.save_sync),
            Err(e) => {
                log::warn!("alvanista: espelho ilegível: {e}");
                None
            }
        }
    }

    /// A conta conectada (o AlvaID que o `/me` mandou), pelo espelho: sem
    /// chaveiro nem rede. `None` sem espelho.
    pub(crate) async fn account_id(&self) -> Option<String> {
        match self.store().mirror_get().await {
            Ok(mirror) => mirror.map(|m| m.id).filter(|id| !id.is_empty()),
            Err(e) => {
                log::warn!("alvanista: espelho ilegível: {e}");
                None
            }
        }
    }

    /// O servidor recusou o aparelho pelo plano (402): o espelho passa a dizer
    /// isso, e o estado da página confere no `/me` da próxima vez.
    pub(crate) async fn note_no_save_sync(&self) {
        if let Err(e) = self.store().mirror_set_save_sync(false).await {
            log::warn!("alvanista: plano não anotado no espelho: {e}");
        }
    }

    /// Relê o perfil (e o plano) com o par que quem chama já leu: o espelho se
    /// grava, e uma conexão que acabou no site sai como em `status`.
    pub(crate) async fn refresh_profile(&self, tokens: Tokens) {
        let _ = self.status_from(tokens, None).await;
    }

    /// Pedido JSON autenticado nas rotas de parceiro (`/api/partner/v1/*`).
    /// Sem sessão marcada, devolve `AuthEnded` sem tocar no chaveiro nem na
    /// rede; se a sessão viva acabou no servidor, limpa o espelho e o aparelho
    /// do cloud save como em `status`.
    pub(crate) async fn partner_json(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&serde_json::Value>,
    ) -> Result<(u16, serde_json::Value), ClientError> {
        self.partner_json_with_timeout(method, path, body, None)
            .await
    }

    pub(crate) async fn partner_json_with_timeout(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&serde_json::Value>,
        timeout: Option<Duration>,
    ) -> Result<(u16, serde_json::Value), ClientError> {
        self.partner_json_with_server_date(method, path, body, timeout)
            .await
            .map(|(status, val, _)| (status, val))
    }

    pub(crate) async fn partner_json_with_server_date(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&serde_json::Value>,
        timeout: Option<Duration>,
    ) -> Result<
        (
            u16,
            serde_json::Value,
            Option<chrono::DateTime<chrono::Utc>>,
        ),
        ClientError,
    > {
        if !self.has_session().await {
            return Err(ClientError::AuthEnded);
        }
        let res = self
            .client
            .authed_json_with_server_date(method, path, body, timeout)
            .await;
        if matches!(res, Err(ClientError::AuthEnded)) {
            let _ = self.store().mirror_clear().await;
            self.set_live_reading(None);
            self.forget_save_device(true).await;
        }
        res
    }

    /// Envio `multipart/form-data` autenticado nas rotas de parceiro (`/api/partner/v1/*`).
    pub(crate) async fn partner_multipart<F>(
        &self,
        method: reqwest::Method,
        path: &str,
        make_form: F,
    ) -> Result<(u16, serde_json::Value), ClientError>
    where
        F: Fn() -> Result<reqwest::multipart::Form, String>,
    {
        if !self.has_session().await {
            return Err(ClientError::AuthEnded);
        }
        let res = self.client.authed_multipart(method, path, make_form).await;
        if matches!(res, Err(ClientError::AuthEnded)) {
            let _ = self.store().mirror_clear().await;
            self.set_live_reading(None);
            self.forget_save_device(true).await;
        }
        res
    }

    pub(crate) async fn put_presigned_bytes(
        &self,
        upload_url: &str,
        headers: &std::collections::HashMap<String, String>,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        self.client
            .put_presigned_bytes(upload_url, headers, bytes)
            .await
    }

    pub(crate) async fn partner_sse(&self, path: &str) -> Result<reqwest::Response, ClientError> {
        if !self.has_session().await {
            return Err(ClientError::AuthEnded);
        }
        let res = self.client.open_authed_sse(path).await;
        if matches!(res, Err(ClientError::AuthEnded)) {
            let _ = self.store().mirror_clear().await;
            self.set_live_reading(None);
            self.forget_save_device(true).await;
        }
        res
    }

    /// Cancela a tentativa em andamento (se houver).
    pub fn cancel(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    fn is_current(&self, mine: u64) -> bool {
        self.generation.load(Ordering::SeqCst) == mine
    }

    /// Conecta: `open` recebe a URL de consentimento e a abre no navegador.
    /// Os erros são códigos curtos: `cancelled`, `denied`, `timeout`,
    /// `offline`, `keyring`, `failed`.
    pub async fn connect<F>(&self, lang: Lang, open: F) -> Result<AlvanistaStatus, String>
    where
        F: FnOnce(&str) -> Result<(), String>,
    {
        self.connect_with(config::SCOPE_PROFILE, lang, open).await
    }

    /// Conecta pedindo também `saves`. Com uma sessão viva é a mesma conta
    /// pedindo mais um escopo: o par novo toma o lugar do guardado e nenhum
    /// par é revogado. No Alvanista a concessão é uma por conta e app, todo
    /// token vale com os escopos dela, e revogar um par encerra todos os da
    /// mesma concessão e do mesmo `device_id`, o novo junto. Sem sessão é a
    /// primeira conexão, com os dois escopos num consentimento só (a página
    /// Sincronização). Os erros são os de `connect`.
    pub async fn reconnect_with_saves<F>(
        &self,
        lang: Lang,
        open: F,
    ) -> Result<AlvanistaStatus, String>
    where
        F: FnOnce(&str) -> Result<(), String>,
    {
        self.connect_adding_scopes(&[config::SCOPE_SAVES], lang, open)
            .await
    }

    /// Pede escopos adicionais preservando os escopos que a sessão viva já tem
    /// (por exemplo: quem já autorizou `saves` e pede `collection` continua com
    /// os dois no novo consentimento).
    pub async fn connect_adding_scopes<F>(
        &self,
        extra: &[&str],
        lang: Lang,
        open: F,
    ) -> Result<AlvanistaStatus, String>
    where
        F: FnOnce(&str) -> Result<(), String>,
    {
        let mut list: Vec<String> = vec![config::SCOPE_PROFILE.to_owned()];
        if matches!(self.store().has_session().await, Ok(true)) {
            if let Ok(existing) = self.store().scopes().await {
                for s in existing {
                    if !s.is_empty() && !list.iter().any(|x| x == &s) {
                        list.push(s);
                    }
                }
            }
        }
        for &s in extra {
            let s = s.trim();
            if !s.is_empty() && !list.iter().any(|x| x == s) {
                list.push(s.to_owned());
            }
        }
        let scope = list.join(" ");
        self.connect_with(&scope, lang, open).await
    }

    /// `scope`: lista separada por espaço, como vai na URL de consentimento.
    async fn connect_with<F>(
        &self,
        scope: &str,
        lang: Lang,
        open: F,
    ) -> Result<AlvanistaStatus, String>
    where
        F: FnOnce(&str) -> Result<(), String>,
    {
        // Uma tentativa por vez: esta cancela a anterior.
        let mine = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let pkce = pkce::new();
        let lb = loopback::listen(lang).map_err(|e| {
            log::warn!("alvanista: não abriu o callback local: {e}");
            "failed".to_owned()
        })?;
        let port = lb.port;
        let url = config::authorize_url(&config::base_urls().0, port, &pkce, scope);
        let state = pkce.state.clone();
        let generation = self.generation.clone();
        // A espera já está de pé quando o navegador abre, para o callback
        // não chegar a uma porta sem ninguém atendendo.
        let waiter = tokio::task::spawn_blocking(move || {
            lb.wait_unless(&state, CONNECT_TIMEOUT, || {
                generation.load(Ordering::SeqCst) != mine
            })
        });
        if let Err(e) = open(&url) {
            log::warn!("alvanista: não abriu o navegador: {e}");
            self.cancel_if_current(mine);
            let _ = waiter.await;
            return Err("failed".into());
        }
        let code = match waiter.await {
            Ok(Ok(code)) => code,
            Ok(Err(LoopbackError::Denied)) => return Err("denied".into()),
            Ok(Err(LoopbackError::Timeout)) => return Err("timeout".into()),
            Ok(Err(LoopbackError::Cancelled)) => return Err("cancelled".into()),
            Ok(Err(LoopbackError::Provider(error))) => {
                log::warn!("alvanista: o provedor recusou: {error}");
                return Err("failed".into());
            }
            Ok(Err(LoopbackError::Io(e))) => {
                log::warn!("alvanista: callback local falhou: {e}");
                return Err("failed".into());
            }
            Err(_) => return Err("failed".into()),
        };
        let scopes: Vec<&str> = scope.split_whitespace().collect();
        self.complete(
            mine,
            &code,
            &pkce.verifier,
            &config::redirect_uri(port),
            &scopes,
        )
        .await?;
        Ok(self.status().await)
    }

    /// Só a tentativa vigente derruba o contador: uma que já foi trocada
    /// por outra não cancela a nova.
    fn cancel_if_current(&self, mine: u64) {
        let _ =
            self.generation
                .compare_exchange(mine, mine + 1, Ordering::SeqCst, Ordering::SeqCst);
    }

    /// Troca o code e começa a sessão, a menos que a tentativa tenha sido
    /// cancelada: uma cancelada nunca chama `exchange` nem grava tokens,
    /// mesmo que o callback dela tenha chegado.
    ///
    /// Com uma sessão viva (pedir `saves` depois de conectar), o par novo
    /// toma o lugar do guardado, e os tokens novos que não ficam (cancelou
    /// durante a troca, o chaveiro recusou) só são largados: são da mesma
    /// família da sessão viva no servidor, e revogá-los a encerraria.
    async fn complete(
        &self,
        mine: u64,
        code: &str,
        verifier: &str,
        redirect_uri: &str,
        scopes: &[&str],
    ) -> Result<(), String> {
        if !self.is_current(mine) {
            return Err("cancelled".into());
        }
        let device_id = self.store().device_id().await.map_err(|e| {
            log::warn!("alvanista: sem device_id: {e}");
            "failed".to_owned()
        })?;
        let (tokens, granted) = self
            .client
            .exchange_scoped(code, verifier, redirect_uri, &device_id)
            .await
            .map_err(|e| match e {
                ClientError::Transient(_) => "offline".to_owned(),
                _ => "failed".to_owned(),
            })?;
        // Lido depois da troca, perto de decidir. Sem leitura vale como viva:
        // na dúvida, nada se revoga.
        let live = self.store().has_session().await.unwrap_or(true);
        // Cancelou durante a troca: os tokens recém-emitidos não ficam.
        if !self.is_current(mine) {
            if !live {
                self.client.revoke(&tokens).await;
            }
            return Err("cancelled".into());
        }
        // O que o servidor disse ter concedido vale; sem isso, o que se pediu.
        let granted: Option<Vec<&str>> = granted
            .as_deref()
            .map(|g| g.split_whitespace().collect::<Vec<_>>())
            .filter(|g| !g.is_empty());
        let scopes = granted.as_deref().unwrap_or(scopes);
        let stored = if live {
            self.store().replace_session(&tokens, scopes).await
        } else {
            self.store().start_session(&tokens, scopes).await
        };
        // Sem chaveiro não há onde guardar. Sem sessão viva, os tokens emitidos
        // não ficam vivos; com ela, a sessão anterior segue como estava.
        if let Err(e) = stored {
            log::warn!("alvanista: não guardou a sessão: {e}");
            if !live {
                self.client.revoke(&tokens).await;
            }
            return Err("keyring".into());
        }
        Ok(())
    }

    /// A sessão guardada, só quando há o marcador: sem ele não se toca no
    /// chaveiro (nem, depois, na rede). Marcador sem par (o app caiu no meio
    /// de conectar, ou o chaveiro foi limpo por fora) sai aqui.
    async fn stored_session(&self) -> Result<Option<Loaded>, String> {
        if !self.store().has_session().await? {
            return Ok(None);
        }
        let loaded = self.store().load().await?;
        if loaded.is_none() {
            if let Err(e) = self.store().unmark_session().await {
                log::warn!("alvanista: marcador de sessão não apagado: {e}");
            }
        }
        Ok(loaded)
    }

    /// A data da conexão; se não der para ler, a tela só fica sem ela.
    async fn connected_at(&self) -> Option<i64> {
        match self.store().connected_at().await {
            Ok(at) => at,
            Err(e) => {
                log::warn!("alvanista: data da conexão ilegível: {e}");
                None
            }
        }
    }

    /// O estado só com o que está no aparelho (sem rede): há sessão? qual o
    /// espelho? Serve para a tela aparecer na hora; `status` confirma depois.
    /// Lê o chaveiro uma vez só, e só com sessão marcada.
    pub async fn cached_status(&self) -> AlvanistaStatus {
        let status = self.cached_status_inner().await;
        self.with_scopes(status).await
    }

    /// Junta os escopos da sessão ao estado; sem conexão, ficam vazios.
    async fn with_scopes(&self, mut status: AlvanistaStatus) -> AlvanistaStatus {
        if status.connected {
            match self.store().scopes().await {
                Ok(scopes) => status.scopes = scopes,
                Err(e) => log::warn!("alvanista: escopos ilegíveis: {e}"),
            }
        }
        status
    }

    async fn cached_status_inner(&self) -> AlvanistaStatus {
        let mirror = self.store().mirror_get().await.ok().flatten();
        let connected_at = self.connected_at().await;
        match self.stored_session().await {
            Ok(Some(_)) => match mirror {
                Some(m) => AlvanistaStatus::from_mirror(m, false, connected_at),
                None => AlvanistaStatus::without_mirror(false, connected_at),
            },
            Ok(None) => AlvanistaStatus::default(),
            Err(e) => {
                log::warn!("alvanista: não leu a sessão: {e}");
                // Sem leitura não se sabe onde a sessão está: só o espelho.
                match mirror {
                    Some(m) => AlvanistaStatus::from_mirror(m, true, connected_at),
                    None => AlvanistaStatus::default(),
                }
            }
        }
    }

    /// O estado da conexão, renovando o espelho quando há rede. Sem sessão
    /// marcada, volta sem tocar no chaveiro nem na rede. Com ela, lê o
    /// chaveiro uma vez.
    pub async fn status(&self) -> AlvanistaStatus {
        let status = self.status_inner().await;
        self.with_scopes(status).await
    }

    async fn status_inner(&self) -> AlvanistaStatus {
        let mirror = match self.store().mirror_get().await {
            Ok(m) => m,
            Err(e) => {
                log::warn!("alvanista: espelho ilegível: {e}");
                None
            }
        };
        let session = match self.stored_session().await {
            Ok(Some(session)) => session,
            Ok(None) => {
                if mirror.is_some() {
                    let _ = self.store().mirror_clear().await;
                    self.set_live_reading(None);
                }
                return AlvanistaStatus::default();
            }
            Err(e) => {
                // Falha de leitura não é "desconectado": o espelho, se
                // houver, segue na tela como offline.
                log::warn!("alvanista: não leu a sessão: {e}");
                return match mirror {
                    Some(m) => AlvanistaStatus::from_mirror(m, true, self.connected_at().await),
                    None => AlvanistaStatus::default(),
                };
            }
        };
        self.status_from(session.tokens, mirror).await
    }

    /// O `/me` com o par já lido. `mirror`: o que mostrar se não houver rede.
    async fn status_from(&self, mut tokens: Tokens, mirror: Option<Mirror>) -> AlvanistaStatus {
        let connected_at = self.connected_at().await;
        match self.client.me(&mut tokens).await {
            Ok(me) => {
                self.set_live_reading(Some(LiveReading {
                    live: me.entitlements.and_then(|e| e.live),
                    read_at: std::time::Instant::now(),
                }));
                AlvanistaStatus {
                    connected: true,
                    username: Some(me.username),
                    avatar_url: me.avatar_url,
                    hero_url: me.hero_url,
                    bio: me.bio,
                    profile_url: Some(me.profile_url),
                    offline: false,
                    ended: false,
                    card: me.card,
                    fetched_at: Some(store::now_secs()),
                    connected_at,
                    device_label: Some(config::device_label().to_owned()),
                    save_sync: me.entitlements.map(|e| e.save_sync),
                    scopes: Vec::new(),
                }
            }
            Err(ClientError::AuthEnded) => {
                let _ = self.store().mirror_clear().await;
                self.set_live_reading(None);
                // `client.me` já devolveu: o trinco de renovação não está preso
                // aqui. O par do parceiro acabou, mas o DELETE do aparelho usa o
                // token dele (401 e 404 valem como já revogado).
                self.forget_save_device(true).await;
                AlvanistaStatus {
                    ended: true,
                    ..Default::default()
                }
            }
            Err(e) => {
                log::info!("alvanista: sem resposta, usando o espelho: {e}");
                match mirror {
                    Some(m) => AlvanistaStatus::from_mirror(m, true, connected_at),
                    None => AlvanistaStatus::without_mirror(true, connected_at),
                }
            }
        }
    }

    /// Desconecta: revoga no servidor (se não der, segue) e apaga a sessão
    /// e o espelho. O perfil local nunca é tocado.
    ///
    /// Se o chaveiro recusar o apagar, vale como desconectado quando nada vivo
    /// pode ter ficado nele:
    /// - o servidor confirmou a revogação;
    /// - não havia sessão legível: só sobrou o espelho. É o que tira do
    ///   "conectado, sem rede" quem ficou preso nesse estado.
    ///
    /// Fora disso, o par do chaveiro é o vivo e a revogação não chegou:
    /// desconectar falha, para não deixar tokens vivos sem ninguém saber.
    ///
    /// Sem sessão marcada não há o que revogar nem apagar: só sai o espelho.
    pub async fn disconnect(&self) -> Result<(), String> {
        self.cancel();
        if let Some(presence) = self.presence.get() {
            presence.on_disconnect(self).await;
        }
        // O aparelho do cloud save vai primeiro, com o token dele: o par do
        // parceiro, que revoga abaixo, não é o que o autoriza.
        self.forget_save_device(true).await;
        if matches!(self.store().has_session().await, Ok(false)) {
            if let Err(e) = self.store().mirror_clear().await {
                log::warn!("alvanista: espelho não apagado: {e}");
            }
            self.set_live_reading(None);
            return Ok(());
        }
        let (revoked, nothing_alive_in_keyring) = match self.store().load().await {
            Ok(Some(session)) => (self.client.revoke(&session.tokens).await, false),
            Ok(None) => (true, true),
            Err(e) => {
                log::warn!("alvanista: não leu a sessão para desconectar: {e}");
                (false, true)
            }
        };
        let done = match self.store().clear_tokens().await {
            Ok(()) => true,
            Err(ClearError::Keyring(e)) if revoked || nothing_alive_in_keyring => {
                log::warn!("alvanista: chaveiro: {e}");
                true
            }
            Err(e) => {
                log::warn!("alvanista: não apagou a sessão: {e}");
                false
            }
        };
        if !done {
            return Err("failed".into());
        }
        // Quando o chaveiro recusou o apagar, `clear_tokens` deixou o
        // marcador; aqui a sessão já vale como encerrada.
        if let Err(e) = self.store().unmark_session().await {
            log::warn!("alvanista: marcador de sessão não apagado: {e}");
        }
        if let Err(e) = self.store().mirror_clear().await {
            log::warn!("alvanista: espelho não apagado: {e}");
        }
        self.set_live_reading(None);
        let _ = db::RomResolutionRepo::new(self.store().db().clone())
            .clear_pending()
            .await;
        Ok(())
    }

    /// O `status` da abertura do app, só com sessão marcada. Sem ela devolve
    /// `None` sem ler o chaveiro nem chamar a rede.
    pub async fn refresh_if_connected(&self) -> Option<AlvanistaStatus> {
        match self.store().has_session().await {
            Ok(true) => Some(self.status().await),
            Ok(false) => None,
            Err(e) => {
                log::warn!("alvanista: não leu o marcador de sessão: {e}");
                None
            }
        }
    }

    /// URL do perfil no Alvanista, só se for do próprio site.
    pub async fn profile_url(&self) -> Option<String> {
        let url = self.store().mirror_get().await.ok().flatten()?.profile_url;
        is_site_url(&url).then_some(url)
    }

    pub(crate) async fn profile_checkins(
        &self,
        page: u32,
    ) -> Result<(String, serde_json::Value), String> {
        if !self.has_session().await {
            return Err("no_account".into());
        }
        let mirror = self.store().mirror_get().await?.ok_or("no_account")?;
        if mirror.id.trim().is_empty() {
            return Err("no_account".into());
        }
        let data = self
            .client
            .public_checkins(&mirror.id, page)
            .await
            .map_err(|_| "offline")?;
        Ok((mirror.id, data))
    }

    async fn require_friends_read(&self) -> Result<(), String> {
        if !self.has_session().await {
            return Err("no_account".into());
        }
        let scopes = self
            .store()
            .scopes()
            .await
            .map_err(|_| "failed".to_owned())?;
        if !scopes.iter().any(|s| s == config::SCOPE_FRIENDS_READ) {
            return Err("needs_consent".into());
        }
        Ok(())
    }

    pub(crate) async fn contact_checkins(
        &self,
        author_id: &str,
        page: u32,
    ) -> Result<serde_json::Value, String> {
        self.require_friends_read().await?;
        let clean = author_id.trim();
        if clean.is_empty() {
            return Err("invalid_request".into());
        }
        self.client
            .public_checkins(clean, page)
            .await
            .map_err(|_| "offline".to_owned())
    }

    pub(crate) async fn contact_profile(
        &self,
        username: &str,
    ) -> Result<Option<serde_json::Value>, String> {
        self.require_friends_read().await?;
        let clean = username.trim();
        if clean.is_empty()
            || clean.len() > 80
            || clean.contains('/')
            || clean.chars().any(char::is_control)
        {
            return Err("invalid_request".into());
        }
        self.client
            .public_profile(clean)
            .await
            .map_err(|_| "offline".to_owned())
    }
}

/// `true` só para uma página do site do Alvanista (mesmo esquema, host e
/// porta; em release, sempre `https://www.alvanista.com` ou `https://alvanista.com`).
pub(crate) fn is_site_url_against(url: &str, site_base: &str) -> bool {
    let (Ok(parsed), Ok(site)) = (url::Url::parse(url), url::Url::parse(site_base)) else {
        return false;
    };
    let same_host = parsed.host_str() == site.host_str()
        || (site.host_str() == Some("www.alvanista.com")
            && parsed.host_str() == Some("alvanista.com"));
    parsed.scheme() == site.scheme()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && same_host
        && parsed.port() == site.port()
}

pub(crate) fn is_site_url(url: &str) -> bool {
    is_site_url_against(url, &config::base_urls().0)
}

/// Abre `url` no navegador do sistema, e só se for do site do Alvanista: a
/// página de consentimento e o perfil. Nada que venha do webview chega aqui
/// sem passar por essa conferência.
pub(crate) fn open_in_browser(url: &str) -> Result<(), String> {
    if !is_site_url(url) {
        return Err("URL fora do site do Alvanista".into());
    }
    open::that_detached(url).map_err(|e| e.to_string())
}

/// Evento com o `AlvanistaStatus` da renovação feita ao abrir o app.
pub const STATUS_EVENT: &str = "alvanista-status";

/// FR-11: o espelho do perfil se renova quando o app abre. Roda em segundo
/// plano e volta na hora: o `/me` pode levar até ~15 s e a abertura não
/// espera por ele. Se esta chamada e a da tela de Perfil precisarem renovar
/// o par juntas, o `REFRESH_LOCK` põe uma atrás da outra. Sem banco não há
/// estado gerenciado e nada roda.
/// O resultado vai para a interface em `STATUS_EVENT` (a conexão pode ter
/// acabado no site, ou o nome mudado). Sem sessão marcada não lê o chaveiro,
/// não toca na rede e não manda o evento.
pub fn refresh_on_start(app: &AppHandle) {
    if app.try_state::<Alvanista>().is_none() {
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        refresh_profile_now(&app).await;
        home::refresh_home_on_start(&app).await;
        crate::presence::spawn_on_start(app.clone());
        crate::realtime::spawn_on_start(app.clone());
        crate::catalog::spawn_on_start(app.clone());
        crate::radar::spawn_on_start(app.clone());
        // O cloud save começa depois: a primeira passada usa o par que a
        // renovação deixou.
        crate::sync::engine::run_on_start(app).await;
    });
}

async fn refresh_profile_now(app: &AppHandle) {
    let Some(alva) = app.try_state::<Alvanista>() else {
        return;
    };
    let Some(status) = alva.refresh_if_connected().await else {
        return;
    };
    if let Err(e) = tauri::Emitter::emit(app, STATUS_EVENT, &status) {
        log::warn!("alvanista: não avisou a interface da renovação: {e}");
    }
}

fn state_of(app: &AppHandle) -> Result<tauri::State<'_, Alvanista>, String> {
    app.try_state::<Alvanista>()
        .ok_or_else(|| "failed".to_owned())
}

fn allowed_extra_scope(s: &str) -> Option<&'static str> {
    match s.trim() {
        config::SCOPE_PROFILE => Some(config::SCOPE_PROFILE),
        config::SCOPE_SAVES => Some(config::SCOPE_SAVES),
        config::SCOPE_COLLECTION => Some(config::SCOPE_COLLECTION),
        config::SCOPE_FRIENDS_READ => Some(config::SCOPE_FRIENDS_READ),
        config::SCOPE_ACHIEVEMENTS_READ => Some(config::SCOPE_ACHIEVEMENTS_READ),
        config::SCOPE_GAMELOG => Some(config::SCOPE_GAMELOG),
        config::SCOPE_ROSTER => Some(config::SCOPE_ROSTER),
        config::SCOPE_NOTIFICATIONS => Some(config::SCOPE_NOTIFICATIONS),
        config::SCOPE_CHAT => Some(config::SCOPE_CHAT),
        config::SCOPE_NETPLAY => Some(config::SCOPE_NETPLAY),
        config::SCOPE_LIVE => Some(config::SCOPE_LIVE),
        config::SCOPE_VOICE => Some(config::SCOPE_VOICE),
        _ => None,
    }
}

/// `saves`: pede também o escopo do cloud save no mesmo consentimento (a
/// página Sincronização, onde a pessoa já disse que quer sincronizar).
/// `scopes`: escopos incrementais adicionais (ex.: `["collection"]`), unidos
/// aos escopos já concedidos na sessão atual.
#[tauri::command]
pub async fn alvanista_connect(
    app: AppHandle,
    lang: Option<String>,
    saves: Option<bool>,
    scopes: Option<Vec<String>>,
) -> Result<AlvanistaStatus, String> {
    let alva = state_of(&app)?;
    let lang = Lang::from_tag(lang.as_deref().unwrap_or("pt-BR"));
    let mut extra: Vec<&'static str> = Vec::new();
    if saves == Some(true) {
        extra.push(config::SCOPE_SAVES);
    }
    if let Some(raw_scopes) = scopes {
        for raw in raw_scopes {
            let Some(clean) = allowed_extra_scope(&raw) else {
                return Err("failed".to_owned());
            };
            if clean != config::SCOPE_PROFILE && !extra.contains(&clean) {
                extra.push(clean);
            }
        }
    }
    let res = if !extra.is_empty() {
        alva.connect_adding_scopes(&extra, lang, open_in_browser)
            .await
    } else {
        alva.connect(lang, open_in_browser).await
    };
    if res.is_ok() {
        crate::presence::notify_connected(&app);
        crate::realtime::notify_auth_changed(&app);
        crate::live::notify_account_changed(&app);
        crate::catalog::trigger_in_background(&app, crate::catalog::PassScope::All);
        crate::radar::notify_connected(&app);
    }
    res
}

#[tauri::command]
pub async fn alvanista_status(app: AppHandle) -> Result<AlvanistaStatus, String> {
    Ok(state_of(&app)?.status().await)
}

/// Só o que está no aparelho, sem rede: para a tela abrir na hora.
#[tauri::command]
pub async fn alvanista_cached_status(app: AppHandle) -> Result<AlvanistaStatus, String> {
    Ok(state_of(&app)?.cached_status().await)
}

#[tauri::command]
pub async fn alvanista_disconnect(app: AppHandle) -> Result<(), String> {
    // A voz sai antes: o servidor ainda ouve o token que o desconectar revoga.
    if let Some(vs) = app.try_state::<std::sync::Arc<crate::voice::VoiceState>>() {
        vs.on_account_ended().await;
    }
    let res = state_of(&app)?.disconnect().await;
    crate::realtime::notify_auth_changed(&app);
    crate::live::notify_account_changed(&app);
    res
}

#[tauri::command]
pub fn alvanista_cancel(app: AppHandle) -> Result<(), String> {
    state_of(&app)?.cancel();
    Ok(())
}

/// Abre o perfil no navegador do sistema (a URL vem do espelho guardado,
/// nunca da tela).
#[tauri::command]
pub async fn alvanista_open_profile(app: AppHandle) -> Result<(), String> {
    let url = state_of(&app)?
        .profile_url()
        .await
        .ok_or_else(|| "failed".to_owned())?;
    open_in_browser(&url).map_err(|e| {
        log::warn!("alvanista: não abriu o perfil: {e}");
        "failed".to_owned()
    })
}

/// A página do site para cada nome que a tela conhece. Qualquer outro nome é
/// recusado: a tela escolhe a página, nunca a URL.
fn site_page_url(page: &str) -> Option<String> {
    fn site_page_url_inner(page: &str) -> Option<&'static str> {
        match page {
            "edit" => Some("/settings/profile"),
            "privacy" => Some("/settings/privacy"),
            "apps" => Some("/settings/apps"),
            "sync" => Some("/sync"),
            "plans" => Some("/plans"),
            "collection" => Some("/collection"),
            "notifications" => Some("/notifications"),
            "chat" => Some("/chat"),
            "checkins" => Some("/checkins"),
            "rankings" => Some("/rankings"),
            _ => None,
        }
    }
    let path = site_page_url_inner(page)?;
    Some(format!("{}{path}", config::base_urls().0))
}

/// Abre uma página do site (perfil, apps, sync, planos) no navegador do sistema.
#[tauri::command]
pub async fn alvanista_open_site(page: String) -> Result<(), String> {
    let url = site_page_url(&page).ok_or_else(|| "failed".to_owned())?;
    open_in_browser(&url).map_err(|e| {
        log::warn!("alvanista: não abriu a página do site: {e}");
        "failed".to_owned()
    })
}

#[tauri::command]
pub async fn alvanista_open_game(game_id: String) -> Result<(), String> {
    let id = uuid::Uuid::parse_str(&game_id).map_err(|_| "invalid_request")?;
    let url = format!("{}/games/{id}", config::base_urls().0);
    open_in_browser(&url).map_err(|_| "failed".into())
}

fn valid_user_slug(raw: &str) -> Option<&str> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 64 {
        return None;
    }
    if s.bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        Some(s)
    } else {
        None
    }
}

/// Abre o perfil público de um Gamer conectado no navegador do sistema,
/// montando a URL exclusivamente sobre a origem do Alvanista.
#[tauri::command]
pub async fn alvanista_open_user(username: String) -> Result<(), String> {
    let slug = valid_user_slug(&username).ok_or_else(|| "failed".to_owned())?;
    let url = format!("{}/users/{slug}", config::base_urls().0);
    open_in_browser(&url).map_err(|e| {
        log::warn!("alvanista: não abriu o perfil do gamer: {e}");
        "failed".to_owned()
    })
}

#[cfg(test)]
mod tests {
    use super::store::test_support::*;
    use super::test_api::{browser, get, query, FamilyApi};
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn netplay_is_an_allowed_extra_scope() {
        assert_eq!(allowed_extra_scope("netplay"), Some("netplay"));
    }

    /// "API" que só conta as conexões que recebe (qualquer uma é um
    /// `exchange` que não devia ter acontecido).
    fn counting_api() -> (String, Arc<AtomicUsize>) {
        counting_api_with(400)
    }

    fn counting_api_with(status: u16) -> (String, Arc<AtomicUsize>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(AtomicUsize::new(0));
        let hits2 = hits.clone();
        std::thread::spawn(move || {
            let until = std::time::Instant::now() + Duration::from_secs(20);
            while std::time::Instant::now() < until {
                if let Ok((mut s, _)) = listener.accept() {
                    hits2.fetch_add(1, Ordering::SeqCst);
                    let _ = s.set_nonblocking(false);
                    let mut buf = [0u8; 2048];
                    let _ = s.read(&mut buf);
                    let _ = write!(
                        s,
                        "HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                } else {
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        });
        (base, hits)
    }

    async fn alva_against(api: String) -> Alvanista {
        let (store, _) = store_with(MemSecrets::default()).await;
        Alvanista::new(Client::with_api(api, store))
    }

    #[tokio::test]
    async fn a_cancelled_generation_never_exchanges() {
        let _serial = SERIAL.lock().await;
        let (api, hits) = counting_api();
        let alva = alva_against(api).await;
        let mine = alva.generation.fetch_add(1, Ordering::SeqCst) + 1;
        alva.cancel();
        let r = alva
            .complete(mine, "code", "verifier", "http://x", &["profile:read"])
            .await;
        assert_eq!(r, Err("cancelled".to_owned()));
        assert_eq!(hits.load(Ordering::SeqCst), 0, "exchange was called");
        assert_eq!(alva.store().load_tokens().await.unwrap(), None);
    }

    #[tokio::test]
    async fn cancel_releases_the_wait_and_a_late_callback_does_nothing() {
        let _serial = SERIAL.lock().await;
        let (api, hits) = counting_api();
        let alva = alva_against(api).await;
        let (tx, rx) = std::sync::mpsc::channel::<String>();
        let attempt = alva.connect(Lang::PtBr, move |url| {
            tx.send(url.to_owned()).unwrap();
            Ok(())
        });
        let driver = async {
            let url = tokio::task::spawn_blocking(move || rx.recv().unwrap())
                .await
                .unwrap();
            alva.cancel();
            // O callback chega depois de cancelar, com o state certo.
            let port: u16 = url::Url::parse(&query(&url, "redirect_uri"))
                .unwrap()
                .port()
                .unwrap();
            let state = query(&url, "state");
            tokio::time::sleep(Duration::from_millis(100)).await;
            // A porta já foi liberada ou o servidor ignora: nenhum dos dois
            // pode resultar em troca de code.
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(mut s) = std::net::TcpStream::connect(("127.0.0.1", port)) {
                    let _ = write!(
                        s,
                        "GET /callback?code=c&state={state} HTTP/1.1\r\nHost: x\r\n\r\n"
                    );
                }
            })
            .await;
        };
        let (result, ()) = tokio::join!(attempt, driver);
        assert_eq!(result, Err("cancelled".to_owned()));
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(hits.load(Ordering::SeqCst), 0);
        assert_eq!(alva.store().load_tokens().await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_new_connect_cancels_the_previous_one() {
        let _serial = SERIAL.lock().await;
        let (api, hits) = counting_api();
        let alva = alva_against(api).await;
        let (tx1, rx1) = std::sync::mpsc::channel::<String>();
        let first = alva.connect(Lang::PtBr, move |url| {
            tx1.send(url.to_owned()).unwrap();
            Ok(())
        });
        let second_start = async {
            tokio::task::spawn_blocking(move || rx1.recv().unwrap())
                .await
                .unwrap();
            // Segunda tentativa: cancela a primeira; o navegador "nega".
            alva.connect(Lang::PtBr, |url| {
                let port = url::Url::parse(&query(url, "redirect_uri"))
                    .unwrap()
                    .port()
                    .unwrap();
                let state = query(url, "state");
                std::thread::spawn(move || {
                    get(
                        port,
                        &format!("/callback?error=access_denied&state={state}"),
                    )
                });
                Ok(())
            })
            .await
        };
        let (a, b) = tokio::join!(first, second_start);
        assert_eq!(a, Err("cancelled".to_owned()));
        assert_eq!(b, Err("denied".to_owned()));
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    /// Alvanista de mentira que emite tokens e conta as revogações.
    fn issuing_api() -> (String, Arc<AtomicUsize>) {
        let revokes = Arc::new(AtomicUsize::new(0));
        let counter = revokes.clone();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let until = std::time::Instant::now() + Duration::from_secs(20);
            while std::time::Instant::now() < until {
                let Ok((mut s, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = s.set_nonblocking(false);
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                if req.contains("/oauth/revoke") {
                    counter.fetch_add(1, Ordering::SeqCst);
                }
                let body = r#"{"access_token":"alp_k","refresh_token":"alr_k"}"#;
                let _ = write!(
                    s,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        (api, revokes)
    }

    #[tokio::test]
    async fn without_a_keyring_connecting_fails_and_the_new_tokens_are_revoked() {
        let _serial = SERIAL.lock().await;
        let (api, revokes) = issuing_api();
        let (store, _) = store_with(MemSecrets {
            broken: true,
            ..Default::default()
        })
        .await;
        let alva = Alvanista::new(Client::with_api(api, store));
        let mine = alva.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let r = alva
            .complete(mine, "code", "verifier", "http://x", &["profile:read"])
            .await;
        assert_eq!(r, Err("keyring".to_owned()));
        assert_eq!(revokes.load(Ordering::SeqCst), 1);
        assert_eq!(alva.cached_status().await, AlvanistaStatus::default());
    }

    #[tokio::test]
    async fn status_without_tokens_is_disconnected() {
        let _serial = SERIAL.lock().await;
        let (api, _) = counting_api();
        let alva = alva_against(api).await;
        assert_eq!(alva.status().await, AlvanistaStatus::default());
    }

    #[tokio::test]
    async fn status_offline_serves_the_mirror_and_never_carries_tokens() {
        let _serial = SERIAL.lock().await;
        // Porta fechada: erro de transporte (transitório).
        let alva = alva_against("http://127.0.0.1:9".into()).await;
        alva.store()
            .start_session(&tokens("s1"), &["profile:read"])
            .await
            .unwrap();
        alva.store()
            .mirror_put(&client::Me {
                id: "alva_1".into(),
                username: "toy".into(),
                avatar_url: None,
                hero_url: None,
                bio: None,
                profile_url: "https://www.alvanista.com/users/toy".into(),
                card: None,
                entitlements: None,
            })
            .await
            .unwrap();
        let st = alva.status().await;
        assert!(st.connected && st.offline && !st.ended);
        assert_eq!(st.username.as_deref(), Some("toy"));
        let json = serde_json::to_string(&st).unwrap();
        assert!(!json.contains("alp_") && !json.contains("alr_"));
        // Os tokens seguem guardados.
        assert!(alva.store().load_tokens().await.unwrap().is_some());
    }

    #[tokio::test]
    async fn disconnect_clears_session_and_mirror_even_when_offline() {
        let _serial = SERIAL.lock().await;
        let alva = alva_against("http://127.0.0.1:9".into()).await;
        alva.store()
            .start_session(&tokens("s2"), &["profile:read"])
            .await
            .unwrap();
        assert_eq!(alva.disconnect().await, Ok(()));
        assert_eq!(alva.store().load_tokens().await.unwrap(), None);
        assert_eq!(alva.status().await, AlvanistaStatus::default());
    }

    #[tokio::test]
    async fn disconnect_succeeds_when_only_the_keyring_delete_fails_and_the_server_revoked() {
        let _serial = SERIAL.lock().await;
        let (api, hits) = counting_api_with(200);
        let (store, secrets) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(api, store));
        alva.store()
            .start_session(&tokens("s3"), &["profile:read"])
            .await
            .unwrap();
        secrets.readonly.store(true, Ordering::SeqCst);
        assert_eq!(alva.disconnect().await, Ok(()));
        assert_eq!(hits.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn disconnect_fails_when_the_keyring_delete_fails_and_the_revoke_did_not_arrive() {
        let _serial = SERIAL.lock().await;
        let (store, secrets) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api("http://127.0.0.1:9".into(), store));
        alva.store()
            .start_session(&tokens("s4"), &["profile:read"])
            .await
            .unwrap();
        alva.store()
            .mirror_put(&client::Me {
                id: "a".into(),
                username: "toy".into(),
                avatar_url: None,
                hero_url: None,
                bio: None,
                profile_url: "https://www.alvanista.com/users/toy".into(),
                card: None,
                entitlements: None,
            })
            .await
            .unwrap();
        secrets.readonly.store(true, Ordering::SeqCst);
        assert_eq!(alva.disconnect().await, Err("failed".to_owned()));
        // Ainda há sessão viva: o espelho fica e o estado segue conectado.
        assert!(alva.store().mirror_get().await.unwrap().is_some());
        assert!(alva.cached_status().await.connected);
    }

    fn me_named(username: &str) -> client::Me {
        client::Me {
            id: "alva_1".into(),
            username: username.into(),
            avatar_url: None,
            hero_url: None,
            bio: None,
            profile_url: format!("https://www.alvanista.com/users/{username}"),
            card: None,
            entitlements: None,
        }
    }

    #[tokio::test]
    async fn disconnect_recovers_a_machine_left_with_only_the_mirror() {
        let _serial = SERIAL.lock().await;
        // Chaveiro inacessível e só o espelho, mostrado como "conectado, sem rede".
        let (store, _, db) = store_and_db(MemSecrets {
            broken: true,
            ..Default::default()
        })
        .await;
        mark_session(&db).await;
        let alva = Alvanista::new(Client::with_api("http://127.0.0.1:9".into(), store));
        alva.store().mirror_put(&me_named("toy")).await.unwrap();
        let stuck = alva.cached_status().await;
        assert!(stuck.connected && stuck.offline);

        assert_eq!(alva.disconnect().await, Ok(()));
        assert_eq!(alva.cached_status().await, AlvanistaStatus::default());
        assert_eq!(alva.status().await, AlvanistaStatus::default());
    }

    #[tokio::test]
    async fn status_reads_the_keyring_once() {
        let _serial = SERIAL.lock().await;
        // A API recusa o /me (400): o status cai no espelho, sem renovar.
        let (api, _) = counting_api();
        let (store, secrets) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(api, store));
        alva.store()
            .start_session(&tokens("s8"), &["profile:read"])
            .await
            .unwrap();
        alva.store().mirror_put(&me_named("toy")).await.unwrap();

        secrets.gets.store(0, Ordering::SeqCst);
        assert!(alva.cached_status().await.connected);
        assert_eq!(secrets.gets.load(Ordering::SeqCst), 1, "cached_status");

        secrets.gets.store(0, Ordering::SeqCst);
        assert!(alva.status().await.connected);
        assert_eq!(secrets.gets.load(Ordering::SeqCst), 1, "status");

        secrets.gets.store(0, Ordering::SeqCst);
        assert_eq!(alva.disconnect().await, Ok(()));
        assert_eq!(secrets.gets.load(Ordering::SeqCst), 1, "disconnect");
    }

    #[tokio::test]
    async fn status_keeps_working_when_the_keyring_refuses_the_renewed_pair() {
        let _serial = SERIAL.lock().await;
        // /me aceita só o par renovado, e o chaveiro passou a recusar gravações.
        let renewed = Arc::new(AtomicUsize::new(0));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        let renewed2 = renewed.clone();
        std::thread::spawn(move || {
            let until = std::time::Instant::now() + Duration::from_secs(20);
            while std::time::Instant::now() < until {
                let Ok((mut s, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(5));
                    continue;
                };
                let _ = s.set_nonblocking(false);
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).into_owned();
                let (status, body) = if req.contains("/oauth/token") {
                    renewed2.fetch_add(1, Ordering::SeqCst);
                    (
                        200,
                        r#"{"access_token":"alp_s9b","refresh_token":"alr_s9b"}"#.to_owned(),
                    )
                } else if req.contains("Bearer alp_s9b") {
                    (
                        200,
                        r#"{"id":"alva_1","username":"toy","profile_url":"https://www.alvanista.com/users/toy"}"#
                            .to_owned(),
                    )
                } else {
                    (401, r#"{"error":"invalid_token"}"#.to_owned())
                };
                let _ = write!(
                    s,
                    "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\n\
                     Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        let (store, secrets) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(api, store));
        alva.store()
            .start_session(&tokens("s9"), &["profile:read"])
            .await
            .unwrap();
        secrets.readonly.store(true, Ordering::SeqCst);

        let st = alva.status().await;
        assert_eq!(renewed.load(Ordering::SeqCst), 1);
        assert!(st.connected && !st.offline, "{st:?}");
    }

    #[tokio::test]
    async fn cached_status_never_touches_the_network() {
        let _serial = SERIAL.lock().await;
        let (api, hits) = counting_api();
        let alva = alva_against(api).await;
        assert_eq!(alva.cached_status().await, AlvanistaStatus::default());
        alva.store()
            .start_session(&tokens("s5"), &["profile:read"])
            .await
            .unwrap();
        alva.store()
            .mirror_put(&client::Me {
                id: "a".into(),
                username: "toy".into(),
                avatar_url: None,
                hero_url: None,
                bio: None,
                profile_url: "https://www.alvanista.com/users/toy".into(),
                card: None,
                entitlements: None,
            })
            .await
            .unwrap();
        let st = alva.cached_status().await;
        assert!(st.connected && !st.offline && !st.ended);
        assert_eq!(st.username.as_deref(), Some("toy"));
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    fn me_full(username: &str) -> client::Me {
        client::Me {
            hero_url: Some(format!("https://cdn.alvanista.com/h/{username}.png")),
            bio: Some(format!("bio de {username}")),
            avatar_url: Some(format!("https://cdn.alvanista.com/a/{username}.png")),
            ..me_named(username)
        }
    }

    #[tokio::test]
    async fn without_a_session_the_keyring_and_the_network_are_never_called() {
        let _serial = SERIAL.lock().await;
        let (api, hits) = counting_api_with(200);
        let (store, secrets) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(api, store));
        // Um espelho perdido (de uma desconexão que não o apagou) não muda nada.
        alva.store().mirror_put(&me_named("toy")).await.unwrap();

        assert_eq!(alva.cached_status().await, AlvanistaStatus::default());
        assert_eq!(alva.status().await, AlvanistaStatus::default());
        assert_eq!(alva.refresh_if_connected().await, None);
        assert_eq!(alva.disconnect().await, Ok(()));
        assert_eq!(alva.cached_status().await, AlvanistaStatus::default());

        assert_eq!(secrets.calls.load(Ordering::SeqCst), 0, "SecretStore");
        assert_eq!(hits.load(Ordering::SeqCst), 0, "HTTP");
    }

    #[tokio::test]
    async fn a_marker_without_a_pair_is_dropped_on_the_first_read() {
        let _serial = SERIAL.lock().await;
        let (api, hits) = counting_api();
        let (store, secrets) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(api, store));
        alva.store()
            .start_session(&tokens("m4"), &["profile:read"])
            .await
            .unwrap();
        // O chaveiro foi limpo por fora do ReEmu.
        secrets.secrets.lock().unwrap().clear();

        assert_eq!(alva.cached_status().await, AlvanistaStatus::default());
        assert!(!alva.store().has_session().await.unwrap());
        // Dali em diante, nem o chaveiro.
        secrets.calls.store(0, Ordering::SeqCst);
        assert_eq!(alva.refresh_if_connected().await, None);
        assert_eq!(alva.cached_status().await, AlvanistaStatus::default());
        assert_eq!(secrets.calls.load(Ordering::SeqCst), 0);
        assert_eq!(hits.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn offline_the_app_opens_with_the_right_profile() {
        let _serial = SERIAL.lock().await;
        // Porta fechada: sem rede.
        let alva = alva_against("http://127.0.0.1:9".into()).await;

        // Sem sessão: nada do Alvanista (a tela fica com o perfil local).
        assert_eq!(alva.refresh_if_connected().await, None);
        assert_eq!(alva.cached_status().await, AlvanistaStatus::default());

        // Conectado: o último perfil guardado, inteiro, como offline.
        alva.store()
            .start_session(&tokens("m5"), &["profile:read"])
            .await
            .unwrap();
        alva.store().mirror_put(&me_full("toy")).await.unwrap();
        let cached = alva.cached_status().await;
        assert!(cached.connected && !cached.offline, "{cached:?}");
        let boot = alva.refresh_if_connected().await.unwrap();
        assert!(boot.connected && boot.offline && !boot.ended, "{boot:?}");
        for st in [&cached, &boot] {
            assert_eq!(st.username.as_deref(), Some("toy"));
            assert_eq!(
                st.avatar_url.as_deref(),
                Some("https://cdn.alvanista.com/a/toy.png")
            );
            assert_eq!(st.bio.as_deref(), Some("bio de toy"));
            assert_eq!(
                st.hero_url.as_deref(),
                Some("https://cdn.alvanista.com/h/toy.png")
            );
        }
        // Sem rede a sessão continua.
        assert!(alva.store().has_session().await.unwrap());
    }

    #[tokio::test]
    async fn disconnect_gives_back_the_local_profile_exactly_as_it_was() {
        use domain::profile::{Profile, ProfileRepository};
        let _serial = SERIAL.lock().await;
        let (api, _) = counting_api_with(200);
        let (store, _, db) = store_and_db(MemSecrets::default()).await;
        let profiles = db::ProfileRepo::new(db);
        profiles
            .update(&Profile {
                name: "Local".into(),
                bio: Some("bio local".into()),
                avatar: "preset:3".into(),
                onboarded: true,
            })
            .await
            .unwrap();
        let before = profiles.get().await.unwrap();

        let alva = Alvanista::new(Client::with_api(api, store));
        alva.store()
            .start_session(&tokens("m6"), &["profile:read"])
            .await
            .unwrap();
        alva.store().mirror_put(&me_full("toy")).await.unwrap();
        assert_eq!(profiles.get().await.unwrap(), before, "conectado");

        assert_eq!(alva.disconnect().await, Ok(()));
        assert_eq!(profiles.get().await.unwrap(), before, "desconectado");
        assert_eq!(alva.cached_status().await, AlvanistaStatus::default());
        assert!(!alva.store().has_session().await.unwrap());
        assert_eq!(alva.store().mirror_get().await.unwrap(), None);
    }

    #[tokio::test]
    async fn disconnect_with_a_keyring_that_refuses_the_delete_still_drops_the_marker() {
        let _serial = SERIAL.lock().await;
        // O servidor confirma a revogação; o chaveiro não deixa apagar.
        let (api, _) = counting_api_with(200);
        let (store, secrets) = store_with(MemSecrets::default()).await;
        let alva = Alvanista::new(Client::with_api(api, store));
        alva.store()
            .start_session(&tokens("m7"), &["profile:read"])
            .await
            .unwrap();
        secrets.readonly.store(true, Ordering::SeqCst);
        assert_eq!(alva.disconnect().await, Ok(()));
        assert!(!alva.store().has_session().await.unwrap());
        // E a próxima abertura não lê o chaveiro.
        secrets.calls.store(0, Ordering::SeqCst);
        assert_eq!(alva.cached_status().await, AlvanistaStatus::default());
        assert_eq!(secrets.calls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn open_site_refuses_unknown_pages() {
        for page in ["edit", "apps", "sync", "plans"] {
            assert!(is_site_url(&site_page_url(page).unwrap()), "{page}");
        }
        for bad in ["", "EDIT", "../admin", "https://evil.example/"] {
            assert_eq!(site_page_url(bad), None, "{bad}");
        }
    }

    #[tokio::test]
    async fn the_cached_status_carries_the_card_and_the_connection_data() {
        let _serial = SERIAL.lock().await;
        let alva = alva_against("http://127.0.0.1:9".into()).await;
        alva.store()
            .start_session(&tokens("c1"), &["profile:read"])
            .await
            .unwrap();
        alva.store()
            .mirror_put(&client::Me {
                card: Some(serde_json::json!({ "member_since": 2010 })),
                ..me_named("toy")
            })
            .await
            .unwrap();
        for st in [alva.cached_status().await, alva.status().await] {
            assert_eq!(st.card.unwrap()["member_since"], 2010);
            assert!(st.fetched_at.unwrap() > 1_700_000_000);
            assert!(st.connected_at.unwrap() > 1_700_000_000);
            assert_eq!(st.device_label.as_deref(), Some(config::device_label()));
        }
    }

    #[test]
    fn the_browser_only_opens_the_alvanista_site() {
        let pkce = pkce::new();
        assert!(is_site_url(&config::authorize_url(
            "https://www.alvanista.com",
            4242,
            &pkce,
            config::SCOPE_PROFILE
        )));
        assert!(is_site_url("https://www.alvanista.com/users/toy"));
        for bad in [
            "http://www.alvanista.com/users/toy",
            "https://evil.example/users/toy",
            "https://www.alvanista.com.evil.example/",
            "https://www.alvanista.com@evil.example/",
            "https://www.alvanista.com:8443/",
            "file:///C:/Windows/System32/calc.exe",
            "não é url",
        ] {
            assert!(!is_site_url(bad), "{bad}");
            assert!(open_in_browser(bad).is_err(), "{bad}");
        }
    }

    #[tokio::test]
    async fn profile_url_only_opens_the_alvanista_site() {
        let _serial = SERIAL.lock().await;
        let alva = alva_against("http://127.0.0.1:9".into()).await;
        let put = |url: &str| client::Me {
            id: "a".into(),
            username: "u".into(),
            avatar_url: None,
            hero_url: None,
            bio: None,
            profile_url: url.into(),
            card: None,
            entitlements: None,
        };
        alva.store()
            .mirror_put(&put("https://evil.example/users/u"))
            .await
            .unwrap();
        assert_eq!(alva.profile_url().await, None);
        alva.store()
            .mirror_put(&put("https://www.alvanista.com/users/u"))
            .await
            .unwrap();
        assert_eq!(
            alva.profile_url().await.as_deref(),
            Some("https://www.alvanista.com/users/u")
        );
    }

    #[tokio::test]
    async fn the_cached_status_carries_scopes_and_the_save_sync_flag() {
        let _serial = SERIAL.lock().await;
        let alva = alva_against("http://127.0.0.1:1".into()).await;
        assert!(alva.cached_status().await.scopes.is_empty());
        alva.store()
            .start_session(&tokens("sc"), &["profile:read", "saves"])
            .await
            .unwrap();
        let mut me = me_named("toy");
        me.entitlements = Some(client::Entitlements {
            save_sync: true,
            live: None,
        });
        alva.store().mirror_put(&me).await.unwrap();
        let st = alva.cached_status().await;
        assert_eq!(st.scopes, vec!["profile:read", "saves"]);
        assert_eq!(st.save_sync, Some(true));
    }

    async fn family() -> FamilyApi {
        FamilyApi::start(Arc::new(std::sync::Mutex::new(Vec::new()))).await
    }

    /// Alvanista contra o servidor de família, com a sessão `old` (só
    /// `profile:read`) guardada e conhecida do servidor, no mesmo `device_id`.
    /// O chaveiro anota `save` no registro de eventos do servidor.
    async fn alva_with_session(api: &FamilyApi) -> (Alvanista, Arc<MemSecrets>) {
        let (store, secrets) = store_with(MemSecrets {
            events: Some(api.events.clone()),
            ..Default::default()
        })
        .await;
        let alva = Alvanista::new(Client::with_api(api.uri(), store));
        let device = alva.store().device_id().await.unwrap();
        api.seed(&tokens("old"), &device, &["profile:read"]);
        alva.store()
            .start_session(&tokens("old"), &["profile:read"])
            .await
            .unwrap();
        api.events.lock().unwrap().clear();
        (alva, secrets)
    }

    #[tokio::test]
    async fn reconnect_with_saves_keeps_the_session_alive_and_revokes_nothing() {
        let _serial = SERIAL.lock().await;
        let api = family().await;
        let (alva, _) = alva_with_session(&api).await;
        let st = alva
            .reconnect_with_saves(Lang::PtBr, browser(true))
            .await
            .unwrap();
        // Revogar qualquer par aqui encerraria o novo junto (a mesma família).
        assert_eq!(api.events(), vec!["token", "save"]);
        assert!(st.connected && !st.ended && !st.offline, "{st:?}");
        let new = alva.store().load_tokens().await.unwrap().unwrap();
        assert_ne!(new, tokens("old"));
        assert!(api.is_live(&new.access_token) && api.is_live(&new.refresh_token));
        // O par antigo só saiu do chaveiro: vence sozinho no servidor.
        assert!(api.is_live("alr_old"));
        assert_eq!(
            alva.store().scopes().await.unwrap(),
            vec!["profile:read", "saves"]
        );
        let again = alva.status().await;
        assert!(again.connected && !again.ended, "{again:?}");
    }

    /// O servidor de mentira encerra a família inteira, como o Alvanista: é
    /// o que deixa os testes de reconectar honestos.
    #[tokio::test]
    async fn revoking_the_old_pair_after_a_reconnect_would_end_the_new_one() {
        let _serial = SERIAL.lock().await;
        let api = family().await;
        let (alva, _) = alva_with_session(&api).await;
        alva.reconnect_with_saves(Lang::PtBr, browser(true))
            .await
            .unwrap();
        let new = alva.store().load_tokens().await.unwrap().unwrap();
        // O que a versão anterior fazia depois de guardar o par novo.
        assert!(alva.client.revoke(&tokens("old")).await);
        assert!(!api.is_live(&new.access_token) && !api.is_live(&new.refresh_token));
        // O /me dá 401 e a renovação, invalid_grant: a sessão acabou.
        let mut current = new.clone();
        assert_eq!(
            alva.client.me(&mut current).await,
            Err(ClientError::AuthEnded)
        );
        assert_eq!(
            alva.client.refresh(&tokens("old")).await,
            Err(ClientError::AuthEnded)
        );
        assert!(!alva.store().has_session().await.unwrap());
    }

    #[tokio::test]
    async fn a_keyring_that_refuses_the_new_pair_keeps_the_live_session_and_revokes_nothing() {
        let _serial = SERIAL.lock().await;
        let api = family().await;
        let (alva, secrets) = alva_with_session(&api).await;
        secrets.fail_next_set.store(true, Ordering::SeqCst);
        let r = alva.reconnect_with_saves(Lang::PtBr, browser(true)).await;
        assert_eq!(r, Err("keyring".to_owned()));
        assert_eq!(api.events(), vec!["token"]);
        assert_eq!(
            alva.store().load_tokens().await.unwrap(),
            Some(tokens("old"))
        );
        assert_eq!(alva.store().scopes().await.unwrap(), vec!["profile:read"]);
        let st = alva.status().await;
        assert!(st.connected && !st.ended && !st.offline, "{st:?}");
    }

    /// Cancela enquanto o servidor responde à troca do code.
    async fn cancel_during_the_exchange(alva: &Alvanista, api: &FamilyApi) -> Result<(), String> {
        api.delay_exchange(Duration::from_millis(400));
        let mine = alva.generation.fetch_add(1, Ordering::SeqCst) + 1;
        let cancel = async {
            while !api.events().contains(&"token".to_owned()) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            alva.cancel();
        };
        let both = async {
            tokio::join!(
                alva.complete(
                    mine,
                    "profile:read saves",
                    "verifier",
                    "http://x",
                    &["profile:read", "saves"],
                ),
                cancel
            )
        };
        tokio::time::timeout(Duration::from_secs(10), both)
            .await
            .expect("a troca não chegou ao servidor")
            .0
    }

    #[tokio::test]
    async fn a_reconnect_cancelled_during_the_exchange_revokes_nothing() {
        let _serial = SERIAL.lock().await;
        let api = family().await;
        let (alva, _) = alva_with_session(&api).await;
        let r = cancel_during_the_exchange(&alva, &api).await;
        assert_eq!(r, Err("cancelled".to_owned()));
        assert_eq!(api.events(), vec!["token"]);
        assert_eq!(
            alva.store().load_tokens().await.unwrap(),
            Some(tokens("old"))
        );
        assert!(alva.status().await.connected);
    }

    #[tokio::test]
    async fn a_first_connection_cancelled_during_the_exchange_revokes_the_new_pair() {
        let _serial = SERIAL.lock().await;
        let api = family().await;
        let alva = alva_against(api.uri()).await;
        let r = cancel_during_the_exchange(&alva, &api).await;
        assert_eq!(r, Err("cancelled".to_owned()));
        // Sem sessão viva, nada a proteger: os tokens que não ficam morrem.
        assert_eq!(api.events(), vec!["token", "revoke:alr_f1"]);
        assert!(!api.is_live("alr_f1"));
        assert_eq!(alva.store().load_tokens().await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_denied_reconnect_leaves_the_old_session_and_revokes_nothing() {
        let _serial = SERIAL.lock().await;
        let api = family().await;
        let (alva, _) = alva_with_session(&api).await;
        let r = alva.reconnect_with_saves(Lang::PtBr, browser(false)).await;
        assert_eq!(r, Err("denied".to_owned()));
        assert!(api.events().is_empty(), "{:?}", api.events());
        assert_eq!(
            alva.store().load_tokens().await.unwrap(),
            Some(tokens("old"))
        );
        assert_eq!(alva.store().scopes().await.unwrap(), vec!["profile:read"]);
    }

    #[tokio::test]
    async fn the_scopes_the_server_granted_win_over_the_requested_ones() {
        let _serial = SERIAL.lock().await;
        let api = family().await;
        // O app não pode pedir `saves`: a troca informa só `profile:read`.
        api.allow(&["profile:read"]);
        let alva = alva_against(api.uri()).await;
        let r = alva.reconnect_with_saves(Lang::PtBr, browser(true)).await;
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(alva.store().scopes().await.unwrap(), vec!["profile:read"]);
    }

    #[tokio::test]
    async fn without_a_reported_scope_the_requested_ones_are_kept() {
        let _serial = SERIAL.lock().await;
        let api = family().await;
        api.report_scope(false);
        let (alva, _) = alva_with_session(&api).await;
        let r = alva.reconnect_with_saves(Lang::PtBr, browser(true)).await;
        assert!(r.is_ok(), "{r:?}");
        assert_eq!(
            alva.store().scopes().await.unwrap(),
            vec!["profile:read", "saves"]
        );
    }

    /// A página Sincronização sem conta: um consentimento só, com os dois
    /// escopos, e a sessão começa como numa conexão comum.
    #[tokio::test]
    async fn connecting_from_scratch_with_saves_asks_both_scopes_in_one_consent() {
        let _serial = SERIAL.lock().await;
        let api = family().await;
        let alva = alva_against(api.uri()).await;
        let asked = Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let seen = asked.clone();
        let st = alva
            .reconnect_with_saves(Lang::PtBr, move |url: &str| {
                seen.lock().unwrap().push(query(url, "scope"));
                browser(true)(url)
            })
            .await
            .unwrap();
        assert_eq!(*asked.lock().unwrap(), vec!["profile:read saves"]);
        assert_eq!(api.events(), vec!["token"]);
        assert!(st.connected && !st.ended, "{st:?}");
        assert_eq!(
            alva.store().scopes().await.unwrap(),
            vec!["profile:read", "saves"]
        );
    }

    /// Alvanista com sessão e com o cloud save ligado, os dois contra o
    /// mesmo servidor de mentira; o aparelho `dev1` já está guardado.
    async fn alva_with_save_device(
        server: &wiremock::MockServer,
    ) -> (Alvanista, Arc<SyncService>, Arc<MemSecrets>) {
        use crate::sync::device::{Device, DeviceStore};
        let secrets = Arc::new(MemSecrets::default());
        let db = db::connect_in_memory().await.unwrap();
        let store = Store::new(db.clone(), secrets.clone());
        store
            .start_session(&tokens("1"), &["profile:read", "saves"])
            .await
            .unwrap();
        let alva = Alvanista::new(Client::with_api(
            server.uri(),
            Store::new(db.clone(), secrets.clone()),
        ));
        let sync = Arc::new(SyncService::new(
            crate::sync::api::SavesApi::new(server.uri()),
            DeviceStore::new(db, secrets.clone()),
        ));
        sync.devices()
            .save(
                &Device {
                    id: "dev1".into(),
                    label: "Sala".into(),
                },
                "asv_secret",
            )
            .await
            .unwrap();
        sync.devices().set_enabled(true).await.unwrap();
        alva.attach_sync(sync.clone());
        (alva, sync, secrets)
    }

    #[tokio::test]
    async fn disconnect_revokes_the_device_before_the_partner_pair() {
        use wiremock::matchers::{header, method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/api/v1/saves/device"))
            .and(header("authorization", "Bearer asv_secret"))
            .respond_with(ResponseTemplate::new(204))
            .expect(1)
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/partner/oauth/revoke"))
            .respond_with(ResponseTemplate::new(200))
            .expect(1)
            .mount(&server)
            .await;
        let (alva, sync, secrets) = alva_with_save_device(&server).await;
        assert_eq!(alva.disconnect().await, Ok(()));
        let order: Vec<String> = server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .map(|r| format!("{} {}", r.method, r.url.path()))
            .collect();
        assert_eq!(
            order,
            vec![
                "DELETE /api/v1/saves/device".to_owned(),
                "POST /api/partner/oauth/revoke".to_owned()
            ]
        );
        assert_eq!(sync.devices().device().await.unwrap(), None);
        assert!(!secrets
            .secrets
            .lock()
            .unwrap()
            .contains_key("alvanista-saves"));
    }

    #[tokio::test]
    async fn disconnect_still_disconnects_when_the_device_revoke_is_unauthorized() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/api/v1/saves/device"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/partner/oauth/revoke"))
            .respond_with(ResponseTemplate::new(200))
            .expect(1)
            .mount(&server)
            .await;
        let (alva, sync, _) = alva_with_save_device(&server).await;
        assert_eq!(alva.disconnect().await, Ok(()));
        assert_eq!(sync.devices().device().await.unwrap(), None);
    }

    /// O `/me` dá 401 e a renovação é recusada: a conexão acabou. O aparelho
    /// se esquece com um DELETE (o token dele não depende do par que acabou;
    /// um 401 de volta vale), e isso não pode travar mesmo com o trinco de
    /// quem cria o aparelho preso por outra chamada.
    #[tokio::test]
    async fn an_ended_session_forgets_the_device_without_deadlocking() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/partner/v1/me"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/partner/oauth/token"))
            .respond_with(
                ResponseTemplate::new(400)
                    .set_body_json(serde_json::json!({"error": "invalid_grant"})),
            )
            .mount(&server)
            .await;
        Mock::given(method("DELETE"))
            .and(path("/api/v1/saves/device"))
            .respond_with(ResponseTemplate::new(401))
            .expect(1)
            .mount(&server)
            .await;
        let (alva, sync, secrets) = alva_with_save_device(&server).await;
        let _minting = sync.hold_mint_for_test().await;
        let status = tokio::time::timeout(Duration::from_secs(10), alva.refresh_if_connected())
            .await
            .expect("travou: o esquecer do aparelho tomou o trinco do mint")
            .expect("havia sessão marcada");
        assert!(status.ended);
        assert_eq!(sync.devices().device().await.unwrap(), None);
        assert!(!secrets
            .secrets
            .lock()
            .unwrap()
            .contains_key("alvanista-saves"));
        let deletes = server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.method.as_str() == "DELETE")
            .count();
        assert_eq!(deletes, 1, "o aparelho é revogado com o token dele");
    }

    #[tokio::test]
    async fn connect_adding_scopes_preserves_existing_session_scopes() {
        let _serial = SERIAL.lock().await;
        let api = family().await;
        api.allow(&["profile:read", "saves", "collection"]);
        let (alva, _) = alva_with_session(&api).await;
        let device = alva.store().device_id().await.unwrap();
        api.seed(&tokens("s_saves"), &device, &["profile:read", "saves"]);
        alva.store()
            .replace_session(&tokens("s_saves"), &["profile:read", "saves"])
            .await
            .unwrap();

        let seen_url = Arc::new(std::sync::Mutex::new(String::new()));
        let seen_url2 = seen_url.clone();
        let inner_open = browser(true);
        let st = alva
            .connect_adding_scopes(&[config::SCOPE_COLLECTION], Lang::PtBr, move |url| {
                *seen_url2.lock().unwrap() = url.to_owned();
                inner_open(url)
            })
            .await
            .unwrap();
        let auth_url = seen_url.lock().unwrap().clone();
        assert!(
            auth_url.contains("scope=profile%3Aread%20saves%20collection"),
            "unexpected authorize_url: {auth_url}"
        );
        assert!(st.connected && !st.ended);
        assert_eq!(
            alva.store().scopes().await.unwrap(),
            vec!["profile:read", "saves", "collection"]
        );
    }

    const ME_WITH_LIVE: &str = r#"{"id":"alva_1","username":"toy","avatar_url":null,"hero_url":null,"bio":null,"profile_url":"https://www.alvanista.com/users/toy","card":null,"entitlements":{"save_sync":true,"live":{"enabled":true,"unlimited":false,"promo":false,"max_seconds":180}}}"#;

    async fn alva_connected_to(server: &wiremock::MockServer) -> Alvanista {
        let alva = alva_against(server.uri()).await;
        alva.store()
            .start_session(&tokens("live"), &["profile:read", "live"])
            .await
            .unwrap();
        alva
    }

    async fn me_hits(server: &wiremock::MockServer) -> usize {
        server
            .received_requests()
            .await
            .unwrap()
            .iter()
            .filter(|r| r.url.path() == "/api/partner/v1/me")
            .count()
    }

    fn live_on() -> client::LiveEntitlement {
        client::LiveEntitlement {
            enabled: true,
            unlimited: Some(false),
            promo: Some(false),
            max_seconds: Some(180),
        }
    }

    #[test]
    fn voice_is_an_allowed_extra_scope() {
        assert_eq!(allowed_extra_scope("voice"), Some(config::SCOPE_VOICE));
    }

    #[test]
    fn live_is_an_allowed_extra_scope() {
        assert_eq!(allowed_extra_scope("live"), Some(config::SCOPE_LIVE));
    }

    #[tokio::test]
    async fn live_refusals_with_a_503_keep_their_body() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/partner/v1/live/start"))
            .respond_with(
                ResponseTemplate::new(503)
                    .set_body_raw(r#"{"error":{"code":"live_paused"}}"#, "application/json"),
            )
            .mount(&server)
            .await;
        let alva = alva_connected_to(&server).await;
        let (status, body) = alva
            .partner_json(reqwest::Method::POST, "/api/partner/v1/live/start", None)
            .await
            .unwrap();
        assert_eq!(status, 503);
        assert_eq!(client::partner_error_code(&body), Some("live_paused"));
    }

    #[tokio::test]
    async fn the_other_live_codes_also_keep_their_body() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        for (http, raw, code) in [
            (
                503,
                r#"{"error":{"code":"live_unavailable"}}"#,
                "live_unavailable",
            ),
            (
                503,
                r#"{"error":{"code":"billing_unavailable"}}"#,
                "billing_unavailable",
            ),
            (503, r#"{"error":{"code":"capacity"}}"#, "capacity"),
            (
                500,
                r#"{"error":{"code":"billing_not_configured","quota_key":"live_stream_max_minutes"}}"#,
                "billing_not_configured",
            ),
        ] {
            let server = MockServer::start().await;
            Mock::given(method("POST"))
                .and(path("/api/partner/v1/live/start"))
                .respond_with(ResponseTemplate::new(http).set_body_raw(raw, "application/json"))
                .mount(&server)
                .await;
            let alva = alva_connected_to(&server).await;
            let (status, body) = alva
                .partner_json(reqwest::Method::POST, "/api/partner/v1/live/start", None)
                .await
                .unwrap();
            assert_eq!(status, http);
            assert_eq!(client::partner_error_code(&body), Some(code));
        }
    }

    #[tokio::test]
    async fn any_other_503_is_still_transient() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("POST"))
            .and(path("/api/partner/v1/live/start"))
            .respond_with(
                ResponseTemplate::new(503)
                    .set_body_raw(r#"{"error":"temporarily_unavailable"}"#, "application/json"),
            )
            .mount(&server)
            .await;
        let alva = alva_connected_to(&server).await;
        let res = alva
            .partner_json(reqwest::Method::POST, "/api/partner/v1/live/start", None)
            .await;
        assert!(matches!(res, Err(ClientError::Transient(_))), "{res:?}");
    }

    #[tokio::test]
    async fn the_live_entitlement_is_reread_only_when_stale() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/partner/v1/me"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(ME_WITH_LIVE, "application/json"))
            .mount(&server)
            .await;
        let alva = alva_connected_to(&server).await;
        let five_min = Duration::from_secs(300);
        assert_eq!(alva.live_entitlement(five_min).await, Some(live_on()));
        assert_eq!(alva.live_entitlement(five_min).await, Some(live_on()));
        assert_eq!(me_hits(&server).await, 1);
        assert_eq!(alva.live_entitlement(Duration::ZERO).await, Some(live_on()));
        assert_eq!(me_hits(&server).await, 2);
    }

    #[tokio::test]
    async fn the_status_read_also_feeds_the_live_entitlement() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/partner/v1/me"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(ME_WITH_LIVE, "application/json"))
            .mount(&server)
            .await;
        let alva = alva_connected_to(&server).await;
        let _ = alva.status().await;
        assert_eq!(
            alva.live_entitlement(Duration::from_secs(300)).await,
            Some(live_on())
        );
        assert_eq!(me_hits(&server).await, 1);
    }

    #[tokio::test]
    async fn a_failed_reread_keeps_the_last_reading() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/partner/v1/me"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(ME_WITH_LIVE, "application/json"))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/partner/v1/me"))
            .respond_with(ResponseTemplate::new(500))
            .mount(&server)
            .await;
        let alva = alva_connected_to(&server).await;
        assert_eq!(alva.live_entitlement(Duration::ZERO).await, Some(live_on()));
        assert_eq!(alva.live_entitlement(Duration::ZERO).await, Some(live_on()));
        assert_eq!(me_hits(&server).await, 2);
    }

    #[tokio::test]
    async fn without_a_session_there_is_no_live_entitlement_and_no_scope() {
        let _serial = SERIAL.lock().await;
        let alva = alva_against("http://127.0.0.1:1".into()).await;
        assert_eq!(alva.live_entitlement(Duration::ZERO).await, None);
        assert!(!alva.has_scope("live").await);
    }

    #[tokio::test]
    async fn has_scope_reads_the_stored_scopes() {
        let _serial = SERIAL.lock().await;
        let alva = alva_against("http://127.0.0.1:1".into()).await;
        alva.store()
            .start_session(&tokens("sc"), &["profile:read", "live"])
            .await
            .unwrap();
        assert!(alva.has_scope("live").await);
        assert!(!alva.has_scope("saves").await);
    }

    #[tokio::test]
    async fn disconnecting_clears_the_live_entitlement() {
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/partner/v1/me"))
            .respond_with(ResponseTemplate::new(200).set_body_raw(ME_WITH_LIVE, "application/json"))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/partner/oauth/revoke"))
            .respond_with(ResponseTemplate::new(200))
            .mount(&server)
            .await;
        let alva = alva_connected_to(&server).await;
        assert_eq!(alva.live_entitlement(Duration::ZERO).await, Some(live_on()));
        alva.disconnect().await.unwrap();
        assert_eq!(alva.live_entitlement(Duration::from_secs(300)).await, None);
    }

    // --- Voz: o codigo do servidor chega inteiro ate o app -------------------

    struct NullLink;

    impl crate::voice::VoiceLink for NullLink {
        fn join(
            &self,
            _url: String,
            _token: String,
        ) -> crate::voice::api::BoxFuture<'_, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }
        fn set_mic(&self, _on: bool) {}
        fn cue(&self, _cue: voice_chat::Cue) {}
        fn stop_ring(&self) {}
        fn leave(&self) -> crate::voice::api::BoxFuture<'_, ()> {
            Box::pin(async {})
        }
    }

    #[tokio::test]
    async fn voice_refusals_keep_their_code_end_to_end() {
        use crate::voice::api::{AlvanistaVoice, VoiceApi};
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        for (verb, route, http, code) in [
            ("POST", "/api/partner/v1/voice/calls", 404, "voice_disabled"),
            ("POST", "/api/partner/v1/voice/calls", 503, "voice_paused"),
            (
                "POST",
                "/api/partner/v1/voice/report",
                429,
                "report_limit_reached",
            ),
            (
                "POST",
                "/api/partner/v1/voice/report",
                503,
                "reports_unavailable",
            ),
        ] {
            let server = MockServer::start().await;
            Mock::given(method(verb))
                .and(path(route))
                .respond_with(
                    ResponseTemplate::new(http)
                        .set_body_raw(format!(r#"{{"error":"{code}"}}"#), "application/json"),
                )
                .mount(&server)
                .await;
            let alva = alva_connected_to(&server).await;
            let api = AlvanistaVoice::new(alva.client());
            let got = if route.ends_with("/report") {
                api.report("c1", "harassment", "x").await.unwrap_err()
            } else {
                api.start("alva_b").await.unwrap_err()
            };
            assert_eq!(got, code, "{http} {route}");
        }
    }

    #[tokio::test]
    async fn voice_disabled_from_the_server_reaches_the_disabled_phase() {
        use crate::voice::api::AlvanistaVoice;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};
        let _serial = SERIAL.lock().await;
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/partner/v1/voice/calls/active"))
            .respond_with(
                ResponseTemplate::new(404)
                    .set_body_raw(r#"{"error":"voice_disabled"}"#, "application/json"),
            )
            .mount(&server)
            .await;
        let alva = alva_connected_to(&server).await;
        let state = crate::voice::VoiceState::new(
            std::sync::Arc::new(AlvanistaVoice::new(alva.client())),
            std::sync::Arc::new(NullLink),
            std::sync::Arc::new(std::sync::Mutex::new(voice_chat::Devices::default())),
            None,
            std::sync::Arc::new(|_| {}),
        );
        assert_eq!(state.probe().await.phase, "disabled");
        assert_eq!(state.start("alva_b").await.unwrap_err(), "voice_disabled");
    }
}

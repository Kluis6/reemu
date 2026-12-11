//! Partidas marcadas (Co-op Party com venue `reemu`) do Alvanista: o estado no
//! processo pai, os quadros `party_*` do fluxo SSE como eventos do Tauri, a ROM
//! de cada partida e os comandos da interface.

pub mod alvanista;
pub mod dto;

use std::sync::{Arc, Mutex};

use domain::library::{Rom, RomRepository as _};
use serde_json::Value;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::commands::AppState;
use crate::realtime::PartnerSseFrame;

use self::alvanista::{AlvanistaParties, BoxFuture, PartiesApi, PartyCreateBody};
use self::dto::{
    game_from_json, members_from_json, peer_from_json, PartyDto, PartyInviteEventDto, PartyListDto,
    PartyRequestEventDto, PartyUpdatedEventDto,
};

pub const PARTY_INVITE_EVENT: &str = "party-invite";
pub const PARTY_REQUEST_EVENT: &str = "party-request";
pub const PARTY_UPDATED_EVENT: &str = "party-updated";

const ROM_KEY_PREFIX: &str = "party_rom:";
const BOARD_DEFAULT_LIMIT: u32 = 20;

fn rom_key(party_id: &str) -> String {
    format!("{ROM_KEY_PREFIX}{party_id}")
}

/// Partida armada para o próximo lançamento da ROM `rom_id`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArmedParty {
    pub party_id: String,
    pub rom_id: String,
    pub invite_alva_id: Option<String>,
}

/// O arme: guarda no máximo uma partida e não sobrevive ao lançamento de
/// outro jogo.
#[derive(Default)]
pub(crate) struct ArmedSlot(Mutex<Option<ArmedParty>>);

impl ArmedSlot {
    pub(crate) fn arm(&self, party: ArmedParty) {
        *self.0.lock().unwrap_or_else(|p| p.into_inner()) = Some(party);
    }

    /// Devolve e limpa o arme só se for da mesma ROM; com outra ROM (ou
    /// nenhuma) limpa e devolve `None`.
    pub(crate) fn take_for(&self, rom_id: Option<&str>) -> Option<ArmedParty> {
        let taken = self.0.lock().unwrap_or_else(|p| p.into_inner()).take()?;
        (Some(taken.rom_id.as_str()) == rom_id).then_some(taken)
    }
}

pub struct PartiesState {
    api: Arc<dyn PartiesApi>,
    armed: ArmedSlot,
}

impl PartiesState {
    pub fn with_api(api: Arc<dyn PartiesApi>) -> Self {
        Self {
            api,
            armed: ArmedSlot::default(),
        }
    }

    /// Recebe um quadro `party_*` do fluxo SSE. Nunca grava o corpo em log.
    pub(crate) async fn on_frame(&self, app: &AppHandle, frame: &PartnerSseFrame) {
        log::debug!("parties: quadro {}", frame.event_type);
        let pool = app.state::<AppState>().db.clone();
        match frame.event_type.as_str() {
            "party_invite" => {
                let rom = invite_rom_id(pool.as_ref(), &frame.data).await;
                match invite_event_from(&frame.data, rom) {
                    Some(ev) => {
                        let _ = app.emit(PARTY_INVITE_EVENT, ev);
                    }
                    None => log::debug!("parties: party_invite sem os campos esperados"),
                }
            }
            "party_request" => match request_event_from(&frame.data) {
                Some(ev) => {
                    let _ = app.emit(PARTY_REQUEST_EVENT, ev);
                }
                None => log::debug!("parties: party_request sem os campos esperados"),
            },
            "party_updated" => match updated_event_from(&frame.data) {
                Some(ev) => {
                    if status_forgets_rom(&ev.status) {
                        if let Some(pool) = pool.as_ref() {
                            forget_rom(pool, &ev.party_id).await;
                        }
                    }
                    let _ = app.emit(PARTY_UPDATED_EVENT, ev);
                }
                None => log::debug!("parties: party_updated sem party_id"),
            },
            _ => {}
        }
    }
}

/// Registra o [`PartiesState`]. Sem conta Alvanista toda chamada responde
/// `no_account`.
pub fn init(app: &AppHandle) {
    let api: Arc<dyn PartiesApi> = match app.try_state::<crate::alvanista::Alvanista>() {
        Some(alva) => Arc::new(AlvanistaParties::new(alva.client())),
        None => Arc::new(NoAccountParties),
    };
    app.manage(PartiesState::with_api(api));
}

/// Devolve e limpa a partida armada, só se for para esta ROM.
pub(crate) fn take_armed_for<R: Runtime>(
    app: &AppHandle<R>,
    rom_id: Option<&str>,
) -> Option<ArmedParty> {
    app.try_state::<PartiesState>()?.armed.take_for(rom_id)
}

struct NoAccountParties;

fn no_account<'a, T: Send + 'a>() -> BoxFuture<'a, Result<T, String>> {
    Box::pin(async { Err("no_account".to_owned()) })
}

impl PartiesApi for NoAccountParties {
    fn list(&self) -> BoxFuture<'_, Result<PartyListDto, String>> {
        no_account()
    }
    fn board(&self, _limit: u32) -> BoxFuture<'_, Result<Vec<PartyDto>, String>> {
        no_account()
    }
    fn create<'a>(&'a self, _body: &'a PartyCreateBody) -> BoxFuture<'a, Result<PartyDto, String>> {
        no_account()
    }
    fn get<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<PartyDto, String>> {
        no_account()
    }
    fn reschedule<'a>(
        &'a self,
        _id: &'a str,
        _starts_at: Option<&'a str>,
        _note: Option<&'a str>,
    ) -> BoxFuture<'a, Result<PartyDto, String>> {
        no_account()
    }
    fn cancel<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        no_account()
    }
    fn accept_invite<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        no_account()
    }
    fn decline_invite<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        no_account()
    }
    fn join<'a>(
        &'a self,
        _id: &'a str,
        _note: Option<&'a str>,
    ) -> BoxFuture<'a, Result<String, String>> {
        no_account()
    }
    fn leave<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), String>> {
        no_account()
    }
    fn accept_request<'a>(
        &'a self,
        _id: &'a str,
        _alva_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        no_account()
    }
    fn decline_request<'a>(
        &'a self,
        _id: &'a str,
        _alva_id: &'a str,
    ) -> BoxFuture<'a, Result<(), String>> {
        no_account()
    }
}

// ---------------------------------------------------------------------------
// Quadros: funções puras.

fn str_field<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// `party_invite`: `None` sem `party_id`, `host` ou `game`.
pub(crate) fn invite_event_from(
    data: &Value,
    local_rom_id: Option<String>,
) -> Option<PartyInviteEventDto> {
    Some(PartyInviteEventDto {
        party_id: str_field(data, "party_id")?.to_owned(),
        host: peer_from_json(data.get("host")?)?,
        game: game_from_json(data.get("game")?)?,
        starts_at: str_field(data, "starts_at").unwrap_or_default().to_owned(),
        has_content: local_rom_id.is_some(),
        rom_id: local_rom_id,
    })
}

pub(crate) fn request_event_from(data: &Value) -> Option<PartyRequestEventDto> {
    Some(PartyRequestEventDto {
        party_id: str_field(data, "party_id")?.to_owned(),
        requester: peer_from_json(data.get("requester")?)?,
    })
}

pub(crate) fn updated_event_from(data: &Value) -> Option<PartyUpdatedEventDto> {
    Some(PartyUpdatedEventDto {
        party_id: str_field(data, "party_id")?.to_owned(),
        status: str_field(data, "status").unwrap_or_default().to_owned(),
        starts_at: str_field(data, "starts_at").unwrap_or_default().to_owned(),
        members: members_from_json(data.get("members")),
        reason: str_field(data, "reason").unwrap_or_default().to_owned(),
        member: data.get("member").and_then(peer_from_json),
        by_host: data.get("by_host").and_then(Value::as_bool),
    })
}

/// Estados em que a escolha de ROM da partida deixa de valer.
fn status_forgets_rom(status: &str) -> bool {
    matches!(status, "cancelled" | "closed")
}

/// Pedido de criação da partida, como a interface o manda.
pub(crate) struct CreateReq {
    pub rom_id: String,
    pub starts_at: Option<String>,
    pub invitee_alva_id: Option<String>,
    pub note: Option<String>,
    /// Jogo RetroAchievements ativo no momento.
    pub ra_active_game_id: Option<u32>,
    /// ROM carregada na sessão de jogo (a que o `ra_active_game_id` descreve).
    pub loaded_rom_id: Option<String>,
}

/// Corpo de `POST /parties`. O jogo RA só vai quando a ROM escolhida é a que
/// está carregada: o RA ativo descreve a sessão, não a biblioteca.
pub(crate) fn party_create_body(
    rom: &Rom,
    mapping: (Option<String>, Option<String>, Option<String>),
    req: &CreateReq,
) -> PartyCreateBody {
    let (game_id, title, _) = mapping;
    let ra_game_id = (req.loaded_rom_id.as_deref() == Some(rom.id.as_str()))
        .then_some(req.ra_active_game_id)
        .flatten()
        .filter(|id| *id != 0);
    PartyCreateBody {
        game_id,
        ra_game_id,
        game_title: title
            .filter(|t| !t.trim().is_empty())
            .unwrap_or_else(|| crate::commands::rom_title(rom)),
        system: rom.system_id.clone(),
        content_md5: rom.md5.clone(),
        starts_at: req.starts_at.clone(),
        invitee_alva_id: req.invitee_alva_id.clone(),
        note: req.note.clone(),
    }
}

/// `https://<site>/posts/<id>`, só para ids de formato seguro.
fn post_url(post_id: &str) -> Result<String, String> {
    let clean = post_id.trim();
    if clean.is_empty()
        || clean.len() > 120
        || !clean
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("invalid_request".into());
    }
    Ok(format!(
        "{}/posts/{clean}",
        crate::alvanista::config::base_urls()
            .0
            .trim_end_matches('/')
    ))
}

// ---------------------------------------------------------------------------
// ROM da partida.

async fn forget_rom(pool: &db::Db, party_id: &str) {
    let _ = db::AlvanistaRepo::new(pool.clone())
        .state_delete(&rom_key(party_id))
        .await;
}

async fn rom_exists(pool: &db::Db, rom_id: &str) -> Option<Rom> {
    db::RomsRepo::new(pool.clone())
        .get(rom_id)
        .await
        .ok()
        .flatten()
}

/// ROM local de um convite, pelo MD5 que o servidor manda ao convidado.
async fn invite_rom_id(pool: Option<&db::Db>, data: &Value) -> Option<String> {
    let md5 = data.get("game").and_then(|g| str_field(g, "rom_md5"))?;
    let found = db::RomsRepo::new(pool?.clone())
        .find_by_md5(md5)
        .await
        .ok()
        .flatten()?;
    Some(found.id)
}

/// Qual ROM da biblioteca joga esta partida. Ordem: a escolha salva (se a ROM
/// ainda existe), o MD5, e o jogo do catálogo (só para ROM do mesmo sistema).
pub(crate) async fn rom_for(pool: &db::Db, party: &PartyDto) -> Option<String> {
    let state = db::AlvanistaRepo::new(pool.clone());
    let key = rom_key(&party.id);
    if let Ok(Some(saved)) = state.state_get(&key).await {
        if rom_exists(pool, &saved).await.is_some() {
            return Some(saved);
        }
        let _ = state.state_delete(&key).await;
    }

    if let Some(md5) = party.game.rom_md5.as_deref().filter(|m| !m.is_empty()) {
        if let Ok(Some(r)) = db::RomsRepo::new(pool.clone()).find_by_md5(md5).await {
            return Some(r.id);
        }
    }

    let game_uuid = party.game.game_id.as_str();
    let mut candidates: Vec<String> = Vec::new();
    if let Ok(Some(m)) = db::MetadataRepo::new(pool.clone())
        .get_by_game_uuid(game_uuid)
        .await
    {
        candidates.push(m.rom_id);
    }
    if let Ok(Some(res)) = db::RomResolutionRepo::new(pool.clone())
        .by_game_uuid(game_uuid)
        .await
    {
        candidates.push(res.rom_id);
    }
    for id in candidates {
        if let Some(r) = rom_exists(pool, &id).await {
            if r.system_id.eq_ignore_ascii_case(&party.game.system) {
                return Some(id);
            }
        }
    }
    None
}

async fn fill_roms(pool: Option<&db::Db>, parties: &mut [PartyDto]) {
    let Some(pool) = pool else { return };
    for p in parties {
        p.rom_id = rom_for(pool, p).await;
    }
}

async fn list_with_roms(
    api: &dyn PartiesApi,
    pool: Option<&db::Db>,
) -> Result<PartyListDto, String> {
    let mut out = api.list().await?;
    fill_roms(pool, &mut out.hosting).await;
    fill_roms(pool, &mut out.member).await;
    fill_roms(pool, &mut out.invites).await;
    if let Some(pool) = pool {
        for p in &out.closed {
            forget_rom(pool, &p.id).await;
        }
    }
    Ok(out)
}

async fn board_with_roms(
    api: &dyn PartiesApi,
    pool: Option<&db::Db>,
    limit: Option<u32>,
) -> Result<Vec<PartyDto>, String> {
    let mut out = api.board(limit.unwrap_or(BOARD_DEFAULT_LIMIT)).await?;
    fill_roms(pool, &mut out).await;
    Ok(out)
}

async fn create_party(
    api: &dyn PartiesApi,
    pool: &db::Db,
    req: CreateReq,
) -> Result<PartyDto, String> {
    let rom = rom_exists(pool, &req.rom_id)
        .await
        .ok_or_else(|| "rom_missing".to_owned())?;
    let mapping = crate::gamelog::resolve_rom_mapping(pool, &req.rom_id).await;
    let body = party_create_body(&rom, mapping, &req);
    let mut party = api.create(&body).await?;
    let _ = db::AlvanistaRepo::new(pool.clone())
        .state_set(&rom_key(&party.id), &req.rom_id)
        .await;
    party.rom_id = Some(req.rom_id);
    Ok(party)
}

// ---------------------------------------------------------------------------
// Comandos.

fn api_of(app: &AppHandle) -> Result<Arc<dyn PartiesApi>, String> {
    app.try_state::<PartiesState>()
        .map(|s| Arc::clone(&s.api))
        .ok_or_else(|| "no_account".to_owned())
}

fn pool_of(app: &AppHandle) -> Option<db::Db> {
    app.state::<AppState>().db.clone()
}

#[tauri::command]
pub async fn party_list(app: AppHandle) -> Result<PartyListDto, String> {
    list_with_roms(api_of(&app)?.as_ref(), pool_of(&app).as_ref()).await
}

#[tauri::command]
pub async fn party_board(app: AppHandle, limit: Option<u32>) -> Result<Vec<PartyDto>, String> {
    board_with_roms(api_of(&app)?.as_ref(), pool_of(&app).as_ref(), limit).await
}

#[tauri::command]
pub async fn party_create(
    app: AppHandle,
    rom_id: String,
    starts_at: Option<String>,
    invitee_alva_id: Option<String>,
    note: Option<String>,
) -> Result<PartyDto, String> {
    let api = api_of(&app)?;
    let pool = pool_of(&app).ok_or_else(|| "rom_missing".to_owned())?;
    let loaded = crate::gamelog::active_session_rom_id(&app);
    let ra_active_game_id = app.state::<crate::ra::RaState>().active_game_id();
    create_party(
        api.as_ref(),
        &pool,
        CreateReq {
            rom_id,
            starts_at,
            invitee_alva_id,
            note,
            ra_active_game_id,
            loaded_rom_id: loaded,
        },
    )
    .await
}

#[tauri::command]
pub async fn party_get(app: AppHandle, party_id: String) -> Result<PartyDto, String> {
    let mut party = api_of(&app)?.get(&party_id).await?;
    if let Some(pool) = pool_of(&app) {
        party.rom_id = rom_for(&pool, &party).await;
    }
    Ok(party)
}

#[tauri::command]
pub async fn party_reschedule(
    app: AppHandle,
    party_id: String,
    starts_at: Option<String>,
    note: Option<String>,
) -> Result<PartyDto, String> {
    let mut party = api_of(&app)?
        .reschedule(&party_id, starts_at.as_deref(), note.as_deref())
        .await?;
    if let Some(pool) = pool_of(&app) {
        party.rom_id = rom_for(&pool, &party).await;
    }
    Ok(party)
}

async fn forget_after<T>(
    app: &AppHandle,
    party_id: &str,
    done: Result<T, String>,
) -> Result<T, String> {
    let out = done?;
    if let Some(pool) = pool_of(app) {
        forget_rom(&pool, party_id).await;
    }
    Ok(out)
}

#[tauri::command]
pub async fn party_cancel(app: AppHandle, party_id: String) -> Result<(), String> {
    let done = api_of(&app)?.cancel(&party_id).await;
    forget_after(&app, &party_id, done).await
}

#[tauri::command]
pub async fn party_accept_invite(app: AppHandle, party_id: String) -> Result<(), String> {
    api_of(&app)?.accept_invite(&party_id).await
}

#[tauri::command]
pub async fn party_decline_invite(app: AppHandle, party_id: String) -> Result<(), String> {
    let done = api_of(&app)?.decline_invite(&party_id).await;
    forget_after(&app, &party_id, done).await
}

#[tauri::command]
pub async fn party_join(
    app: AppHandle,
    party_id: String,
    note: Option<String>,
) -> Result<String, String> {
    api_of(&app)?.join(&party_id, note.as_deref()).await
}

#[tauri::command]
pub async fn party_leave(app: AppHandle, party_id: String) -> Result<(), String> {
    let done = api_of(&app)?.leave(&party_id).await;
    forget_after(&app, &party_id, done).await
}

#[tauri::command]
pub async fn party_accept_request(
    app: AppHandle,
    party_id: String,
    alva_id: String,
) -> Result<(), String> {
    api_of(&app)?.accept_request(&party_id, &alva_id).await
}

#[tauri::command]
pub async fn party_decline_request(
    app: AppHandle,
    party_id: String,
    alva_id: String,
) -> Result<(), String> {
    api_of(&app)?.decline_request(&party_id, &alva_id).await
}

/// Guarda a ROM escolhida para a partida (só a escolha, nada na biblioteca).
#[tauri::command]
pub async fn party_set_rom(app: AppHandle, party_id: String, rom_id: String) -> Result<(), String> {
    let pool = pool_of(&app).ok_or_else(|| "rom_missing".to_owned())?;
    rom_exists(&pool, &rom_id)
        .await
        .ok_or_else(|| "rom_missing".to_owned())?;
    db::AlvanistaRepo::new(pool)
        .state_set(&rom_key(&party_id), &rom_id)
        .await
        .map_err(|_| "failed".to_owned())
}

/// Arma a partida para o próximo lançamento de `rom_id`.
#[tauri::command]
pub fn party_arm_launch(
    app: AppHandle,
    party_id: String,
    rom_id: String,
    invite_alva_id: Option<String>,
) -> Result<(), String> {
    let state = app
        .try_state::<PartiesState>()
        .ok_or_else(|| "no_account".to_owned())?;
    state.armed.arm(ArmedParty {
        party_id,
        rom_id,
        invite_alva_id,
    });
    Ok(())
}

/// Abre a publicação da partida no site configurado do Alvanista.
#[tauri::command]
pub fn party_open_post(post_id: String) -> Result<(), String> {
    crate::alvanista::open_in_browser(&post_url(&post_id)?)
}

#[cfg(test)]
mod tests {
    use super::alvanista::{BoxFuture, PartiesApi, PartyCreateBody};
    use super::dto::{PartyDto, PartyGameDto, PartyListDto};
    use super::*;
    use domain::library::Rom;
    use domain::metadata::{GameMetadata, MetadataRepository as _, ResolutionState, RomResolution};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    const GAME: &str = "020b5499-ccb5-48d6-b5c7-eb7fff60c502";
    const MD5_A: &str = "0123456789abcdef0123456789abcdef";

    async fn pool() -> db::Db {
        let pool = db::connect_in_memory().await.unwrap();
        db::run_migrations(&pool).await.unwrap();
        pool
    }

    fn rom(id: &str, md5: &str, system: &str) -> Rom {
        Rom {
            id: id.into(),
            file_path: format!("/jogos/{id}.sfc"),
            md5: md5.into(),
            system_id: system.into(),
            added_at: 1_700_000_000,
            user_title: Some("Super Metroid".into()),
            ..Rom::default()
        }
    }

    async fn add_rom(pool: &db::Db, id: &str, md5: &str, system: &str) {
        db::RomsRepo::new(pool.clone())
            .add(&rom(id, md5, system))
            .await
            .unwrap();
    }

    fn party(id: &str, status: &str, md5: Option<&str>) -> PartyDto {
        PartyDto {
            id: id.into(),
            post_id: "post1".into(),
            status: status.into(),
            starts_at: "2026-12-20T20:00:00Z".into(),
            started_at: None,
            closed_at: None,
            note: None,
            host_alva_id: "alva_h".into(),
            max_players: 2,
            confirmed_count: 1,
            pending_requests: 0,
            venue: "reemu".into(),
            viewer_role: None,
            viewer_status: None,
            can_play: false,
            rate_until: None,
            game: PartyGameDto {
                game_id: GAME.into(),
                title: "Super Metroid".into(),
                cover_url: None,
                system: "snes".into(),
                platform_id: 19,
                rom_md5: md5.map(str::to_owned),
                ra_game_id: None,
            },
            members: vec![],
            rom_id: None,
        }
    }

    #[derive(Default)]
    struct FakePartiesApi {
        list: Mutex<Option<PartyListDto>>,
        created: Mutex<Vec<PartyCreateBody>>,
    }

    impl PartiesApi for FakePartiesApi {
        fn list(&self) -> BoxFuture<'_, Result<PartyListDto, String>> {
            let l = self.list.lock().unwrap().clone();
            Box::pin(async move { l.ok_or_else(|| "failed".to_owned()) })
        }
        fn board(&self, _limit: u32) -> BoxFuture<'_, Result<Vec<PartyDto>, String>> {
            Box::pin(async { Ok(vec![party("b1", "open", None)]) })
        }
        fn create<'a>(
            &'a self,
            body: &'a PartyCreateBody,
        ) -> BoxFuture<'a, Result<PartyDto, String>> {
            self.created.lock().unwrap().push(body.clone());
            Box::pin(async { Ok(party("p-new", "open", None)) })
        }
        fn get<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<PartyDto, String>> {
            Box::pin(async { Err("unused".to_owned()) })
        }
        fn reschedule<'a>(
            &'a self,
            _id: &'a str,
            _starts_at: Option<&'a str>,
            _note: Option<&'a str>,
        ) -> BoxFuture<'a, Result<PartyDto, String>> {
            Box::pin(async { Err("unused".to_owned()) })
        }
        fn cancel<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }
        fn accept_invite<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }
        fn decline_invite<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }
        fn join<'a>(
            &'a self,
            _id: &'a str,
            _note: Option<&'a str>,
        ) -> BoxFuture<'a, Result<String, String>> {
            Box::pin(async { Ok("requested".to_owned()) })
        }
        fn leave<'a>(&'a self, _id: &'a str) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }
        fn accept_request<'a>(
            &'a self,
            _id: &'a str,
            _alva_id: &'a str,
        ) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }
        fn decline_request<'a>(
            &'a self,
            _id: &'a str,
            _alva_id: &'a str,
        ) -> BoxFuture<'a, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }
    }

    fn armed(p: &str, r: &str) -> ArmedParty {
        ArmedParty {
            party_id: p.into(),
            rom_id: r.into(),
            invite_alva_id: None,
        }
    }

    #[tokio::test]
    async fn invite_frame_becomes_party_invite_event() {
        let pool = pool().await;
        add_rom(&pool, "rom-a", MD5_A, "snes").await;
        let data = json!({
            "party_id": "p1",
            "host": {"alva_id": "alva_h", "username": "ana", "avatar_url": "https://x/a.png"},
            "game": {"game_id": GAME, "title": "Super Metroid", "system": "snes",
                     "platform_id": 19, "rom_md5": MD5_A.to_uppercase()},
            "starts_at": "2026-12-20T20:00:00Z"
        });
        let found = invite_rom_id(Some(&pool), &data).await;
        assert_eq!(found.as_deref(), Some("rom-a"));
        let ev = invite_event_from(&data, found).unwrap();
        assert_eq!(ev.party_id, "p1");
        assert_eq!(ev.host.username, "ana");
        assert!(ev.has_content);
        assert_eq!(ev.rom_id.as_deref(), Some("rom-a"));
        assert_eq!(
            ev.game.rom_md5.as_deref(),
            Some(MD5_A.to_uppercase().as_str())
        );

        let none = invite_event_from(&data, None).unwrap();
        assert!(!none.has_content);
        assert_eq!(none.rom_id, None);
    }

    #[test]
    fn invite_frame_without_host_or_game_is_ignored() {
        assert!(invite_event_from(&json!({"party_id": "p1"}), None).is_none());
        let no_host = json!({"party_id": "p1", "game": {"game_id": GAME}, "starts_at": "x"});
        assert!(invite_event_from(&no_host, None).is_none());
    }

    #[test]
    fn request_frame_becomes_party_request_event() {
        let ev = request_event_from(&json!({
            "party_id": "p1",
            "requester": {"alva_id": "alva_r", "username": "rui"}
        }))
        .unwrap();
        assert_eq!(ev.party_id, "p1");
        assert_eq!(ev.requester.alva_id, "alva_r");
        assert!(request_event_from(&json!({"requester": {"alva_id": "a"}})).is_none());
    }

    #[test]
    fn updated_frame_without_party_id_is_ignored() {
        assert!(updated_event_from(&json!({"status": "live"})).is_none());
        let ev = updated_event_from(&json!({
            "party_id": "p1", "status": "live", "starts_at": "2026-12-20T20:00:00Z",
            "members": [{"alva_id": "alva_h", "role": "host", "status": "confirmed"}],
            "reason": "started"
        }))
        .unwrap();
        assert_eq!(ev.status, "live");
        assert_eq!(ev.members.len(), 1);
        assert_eq!(ev.reason, "started");
        // Mudança da partida: sem membro e sem quem agiu.
        assert_eq!(ev.member, None);
        assert_eq!(ev.by_host, None);
    }

    #[test]
    fn updated_frame_reads_the_member_and_who_acted() {
        let ev = updated_event_from(&json!({
            "party_id": "p1", "status": "open", "starts_at": "2026-12-20T20:00:00Z",
            "members": [{"alva_id": "alva_h", "role": "host", "status": "confirmed"}],
            "reason": "declined", "by_host": true,
            "member": {"alva_id": "alva_r", "username": "rafa", "avatar_url": null}
        }))
        .unwrap();
        let member = ev.member.expect("member");
        assert_eq!(member.alva_id, "alva_r");
        assert_eq!(member.username, "rafa");
        assert_eq!(ev.by_host, Some(true));
        // Sem o nome (quem não pode ver a linha), só o motivo e quem agiu.
        let ev = updated_event_from(&json!({
            "party_id": "p1", "status": "open", "starts_at": "2026-12-20T20:00:00Z",
            "members": [], "reason": "confirmed", "by_host": false
        }))
        .unwrap();
        assert_eq!(ev.member, None);
        assert_eq!(ev.by_host, Some(false));
    }

    #[test]
    fn terminal_statuses_forget_the_saved_rom() {
        assert!(status_forgets_rom("cancelled"));
        assert!(status_forgets_rom("closed"));
        assert!(!status_forgets_rom("open"));
        assert!(!status_forgets_rom("live"));
    }

    #[test]
    fn take_armed_for_matches_only_the_same_rom() {
        let slot = ArmedSlot::default();
        slot.arm(armed("p1", "rom-a"));
        assert_eq!(slot.take_for(Some("rom-b")), None);
        assert_eq!(slot.take_for(Some("rom-a")), None, "o arme sumiu");
        slot.arm(armed("p1", "rom-a"));
        assert_eq!(slot.take_for(Some("rom-a")), Some(armed("p1", "rom-a")));
        assert_eq!(slot.take_for(Some("rom-a")), None);
        slot.arm(armed("p1", "rom-a"));
        assert_eq!(slot.take_for(None), None);
        assert_eq!(slot.take_for(Some("rom-a")), None);
    }

    #[tokio::test]
    async fn rom_for_prefers_the_saved_choice_then_md5_then_resolution() {
        let pool = pool().await;
        add_rom(&pool, "rom-a", MD5_A, "snes").await;
        add_rom(&pool, "rom-b", "", "snes").await;
        add_rom(&pool, "rom-c", "", "snes").await;
        let p = party("p1", "open", Some(MD5_A));

        db::AlvanistaRepo::new(pool.clone())
            .state_set("party_rom:p1", "rom-c")
            .await
            .unwrap();
        assert_eq!(rom_for(&pool, &p).await.as_deref(), Some("rom-c"));

        db::AlvanistaRepo::new(pool.clone())
            .state_delete("party_rom:p1")
            .await
            .unwrap();
        assert_eq!(rom_for(&pool, &p).await.as_deref(), Some("rom-a"));

        let no_md5 = party("p1", "open", None);
        assert_eq!(rom_for(&pool, &no_md5).await, None);
        db::RomResolutionRepo::new(pool.clone())
            .put(&RomResolution {
                rom_id: "rom-b".into(),
                state: ResolutionState::Found,
                game_uuid: Some(GAME.into()),
                matched_by: None,
                reason: None,
                retry_after: None,
                media_pending: false,
                answer_json: Some("{}".into()),
                resolved_at: 1,
            })
            .await
            .unwrap();
        assert_eq!(rom_for(&pool, &no_md5).await.as_deref(), Some("rom-b"));
    }

    #[tokio::test]
    async fn rom_for_uses_the_catalogue_mapping_only_for_the_same_system() {
        let pool = pool().await;
        add_rom(&pool, "rom-n", "", "nes").await;
        add_rom(&pool, "rom-s", "", "snes").await;
        let p = party("p1", "open", None);

        db::MetadataRepo::new(pool.clone())
            .upsert_metadata(&GameMetadata {
                rom_id: "rom-n".into(),
                title: "Super Metroid".into(),
                game_uuid: Some(GAME.into()),
                ..GameMetadata::default()
            })
            .await
            .unwrap();
        assert_eq!(rom_for(&pool, &p).await, None, "sistema diferente");

        db::RomResolutionRepo::new(pool.clone())
            .put(&RomResolution {
                rom_id: "rom-s".into(),
                state: ResolutionState::Found,
                game_uuid: Some(GAME.into()),
                matched_by: None,
                reason: None,
                retry_after: None,
                media_pending: false,
                answer_json: Some("{}".into()),
                resolved_at: 1,
            })
            .await
            .unwrap();
        assert_eq!(rom_for(&pool, &p).await.as_deref(), Some("rom-s"));
    }

    #[tokio::test]
    async fn rom_for_drops_a_saved_rom_that_no_longer_exists() {
        let pool = pool().await;
        add_rom(&pool, "rom-a", MD5_A, "snes").await;
        let repo = db::AlvanistaRepo::new(pool.clone());
        repo.state_set("party_rom:p1", "rom-x").await.unwrap();
        let p = party("p1", "open", Some(MD5_A));
        assert_eq!(rom_for(&pool, &p).await.as_deref(), Some("rom-a"));
        assert_eq!(repo.state_get("party_rom:p1").await.unwrap(), None);
    }

    #[tokio::test]
    async fn party_list_forgets_the_rom_of_closed_parties() {
        let pool = pool().await;
        add_rom(&pool, "rom-a", MD5_A, "snes").await;
        let repo = db::AlvanistaRepo::new(pool.clone());
        repo.state_set("party_rom:p-closed", "rom-a").await.unwrap();
        repo.state_set("party_rom:p-open", "rom-a").await.unwrap();
        let api = FakePartiesApi::default();
        *api.list.lock().unwrap() = Some(PartyListDto {
            hosting: vec![party("p-open", "open", None)],
            member: vec![],
            invites: vec![party("p-inv", "open", Some(MD5_A))],
            requests: vec![],
            closed: vec![party("p-closed", "closed", None)],
        });
        let out = list_with_roms(&api, Some(&pool)).await.unwrap();
        assert_eq!(out.hosting[0].rom_id.as_deref(), Some("rom-a"));
        assert_eq!(out.invites[0].rom_id.as_deref(), Some("rom-a"));
        assert_eq!(out.closed[0].rom_id, None);
        assert_eq!(repo.state_get("party_rom:p-closed").await.unwrap(), None);
        assert!(repo.state_get("party_rom:p-open").await.unwrap().is_some());
    }

    #[tokio::test]
    async fn board_fills_the_rom_and_forgets_nothing() {
        let pool = pool().await;
        let api = FakePartiesApi::default();
        let out = board_with_roms(&api, Some(&pool), None).await.unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].rom_id, None);
    }

    #[test]
    fn party_create_sends_ra_game_id_only_for_the_loaded_rom() {
        let r = rom("rom-a", MD5_A, "snes");
        let mapping = (
            Some(GAME.to_owned()),
            Some("Super Metroid".to_owned()),
            None,
        );
        let mut req = CreateReq {
            rom_id: "rom-a".into(),
            starts_at: None,
            invitee_alva_id: Some("alva_i".into()),
            note: Some("oi".into()),
            ra_active_game_id: Some(1234),
            loaded_rom_id: None,
        };
        let body = party_create_body(&r, mapping.clone(), &req);
        assert_eq!(body.ra_game_id, None);
        assert_eq!(body.game_id.as_deref(), Some(GAME));
        assert_eq!(body.game_title, "Super Metroid");
        assert_eq!(body.system, "snes");
        assert_eq!(body.content_md5, MD5_A);
        assert_eq!(body.invitee_alva_id.as_deref(), Some("alva_i"));

        req.loaded_rom_id = Some("rom-b".into());
        assert_eq!(
            party_create_body(&r, mapping.clone(), &req).ra_game_id,
            None
        );
        req.loaded_rom_id = Some("rom-a".into());
        assert_eq!(
            party_create_body(&r, mapping.clone(), &req).ra_game_id,
            Some(1234)
        );
        req.ra_active_game_id = None;
        assert_eq!(party_create_body(&r, mapping, &req).ra_game_id, None);
    }

    #[test]
    fn party_create_falls_back_to_the_rom_title() {
        let r = rom("rom-a", MD5_A, "snes");
        let req = CreateReq {
            rom_id: "rom-a".into(),
            starts_at: Some("2026-12-20T20:00:00Z".into()),
            invitee_alva_id: None,
            note: None,
            ra_active_game_id: None,
            loaded_rom_id: None,
        };
        let body = party_create_body(&r, (None, Some("  ".into()), None), &req);
        assert_eq!(body.game_title, "Super Metroid");
        assert_eq!(body.game_id, None);
        assert_eq!(body.starts_at.as_deref(), Some("2026-12-20T20:00:00Z"));
    }

    #[tokio::test]
    async fn create_saves_the_chosen_rom_and_fills_it_in() {
        let pool = pool().await;
        add_rom(&pool, "rom-a", MD5_A, "snes").await;
        let api = FakePartiesApi::default();
        let req = CreateReq {
            rom_id: "rom-a".into(),
            starts_at: None,
            invitee_alva_id: None,
            note: None,
            ra_active_game_id: Some(9),
            loaded_rom_id: None,
        };
        let out = create_party(&api, &pool, req).await.unwrap();
        assert_eq!(out.rom_id.as_deref(), Some("rom-a"));
        assert_eq!(api.created.lock().unwrap()[0].ra_game_id, None);
        let saved = db::AlvanistaRepo::new(pool.clone())
            .state_get("party_rom:p-new")
            .await
            .unwrap();
        assert_eq!(saved.as_deref(), Some("rom-a"));

        let missing = CreateReq {
            rom_id: "rom-zz".into(),
            starts_at: None,
            invitee_alva_id: None,
            note: None,
            ra_active_game_id: None,
            loaded_rom_id: None,
        };
        assert_eq!(
            create_party(&api, &pool, missing).await.err().as_deref(),
            Some("rom_missing")
        );
    }

    #[tokio::test]
    async fn no_account_api_answers_no_account() {
        let api = NoAccountParties;
        assert_eq!(api.list().await.err().as_deref(), Some("no_account"));
        assert_eq!(api.cancel("p").await.err().as_deref(), Some("no_account"));
        assert_eq!(
            api.join("p", None).await.err().as_deref(),
            Some("no_account")
        );
        let _ = Arc::new(api) as Arc<dyn PartiesApi>;
    }

    #[test]
    fn post_url_is_built_from_the_configured_base() {
        let u = post_url("abc-123_x").unwrap();
        assert!(u.ends_with("/posts/abc-123_x"));
        assert_eq!(post_url("../x").err().as_deref(), Some("invalid_request"));
        assert_eq!(post_url("").err().as_deref(), Some("invalid_request"));
    }
}

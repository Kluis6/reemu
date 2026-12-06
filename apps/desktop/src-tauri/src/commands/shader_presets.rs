//! Presets de shader do usuário: o shader-base com os valores ajustados, salvo
//! com nome num banco geral e aplicável em qualquer escopo (padrão, plataforma
//! ou jogo), portanto em qualquer core. Plano:
//! docs/ai-context/31-presets-de-shader.md.
//!
//! O preset aplicado é uma referência (`user:<id>` na atribuição): editar o
//! preset muda todos os escopos que o usam. Os valores valem nesta ordem:
//! padrão do shader → valores do preset → ajustes do escopo.

use super::game::shader_scope_args;
use super::*;
use crate::app_error::AppError;
use domain::shader_chain::{
    user_preset_key, ShaderChainResolver, UserShaderPreset, UserShaderPresetStore,
};
use std::collections::BTreeMap;

/// Nome mais longo aceito (o card mostra numa linha).
const MAX_NAME: usize = 60;
const MAX_DESCRIPTION: usize = 300;

/// Um preset do usuário para a tela.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(test, derive(ts_rs::TS), ts(export, rename = "UserShaderPreset"))]
pub struct UserShaderPresetDto {
    /// `user:<id>`: o valor que `set_shader` aceita e que as atribuições
    /// mostram.
    pub id: String,
    pub name: String,
    pub description: String,
    /// O shader-base: embutido, `curated:<id>` ou caminho do `.slangp`.
    pub base_source: String,
    pub base_name: String,
    /// Os valores do preset (os que diferem do padrão do shader-base).
    pub params: BTreeMap<String, String>,
    /// Quantos escopos (padrão, plataformas e jogos) usam o preset.
    pub uses: u32,
    /// `false`: o shader-base não está nesta máquina (pacote não baixado ou
    /// `.slangp` apagado); aplicar cai no `plain`, como um shader que falha.
    pub base_available: bool,
}

/// O shader-base existe nesta máquina?
fn base_available(source: &str) -> bool {
    if crate::gpu::builtin_preset_names()
        .iter()
        .any(|n| n == source)
    {
        return true;
    }
    if let Some(c) = crate::gpu::curated_by_wire(source) {
        return crate::gpu::curated_slangp(c).is_some();
    }
    source.ends_with(".slangp") && std::path::Path::new(source).is_file()
}

fn dto(p: UserShaderPreset, uses: &std::collections::HashMap<String, u32>) -> UserShaderPresetDto {
    UserShaderPresetDto {
        uses: uses.get(&p.id).copied().unwrap_or(0),
        base_available: base_available(&p.base_source),
        id: p.preset_id(),
        name: p.name,
        description: p.description,
        base_source: p.base_source,
        base_name: p.base_name,
        params: p.params,
    }
}

/// `user:<id>` ou `<id>` → `<id>`.
fn key_of(id: &str) -> &str {
    user_preset_key(id).unwrap_or(id)
}

fn checked_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err("dê um nome ao preset".into());
    }
    if name.chars().count() > MAX_NAME {
        return Err(format!("o nome do preset passa de {MAX_NAME} caracteres").into());
    }
    Ok(name.to_string())
}

fn checked_description(description: &str) -> Result<String, AppError> {
    let description = description.trim();
    if description.chars().count() > MAX_DESCRIPTION {
        return Err(format!("a descrição passa de {MAX_DESCRIPTION} caracteres").into());
    }
    Ok(description.to_string())
}

async fn dto_of(sc: &db::ShaderChainRepo, id: &str) -> Result<UserShaderPresetDto, AppError> {
    let uses = sc.user_preset_uses().await.map_err(AppError::from)?;
    let p = sc
        .get_user_preset(id)
        .await
        .map_err(AppError::from)?
        .ok_or("o preset não existe mais")?;
    Ok(dto(p, &uses))
}

#[tauri::command]
pub async fn list_shader_user_presets(
    state: State<'_, AppState>,
) -> Result<Vec<UserShaderPresetDto>, AppError> {
    let sc = db::ShaderChainRepo::new(pool(&state)?);
    let uses = sc.user_preset_uses().await.map_err(AppError::from)?;
    Ok(sc
        .list_user_presets()
        .await
        .map_err(AppError::from)?
        .into_iter()
        .map(|p| dto(p, &uses))
        .collect())
}

/// O shader e os valores que valem agora no escopo (o que a tela mostra),
/// seguindo a cascata: `(shader-base, nome do shader-base, valores, preset do
/// usuário atribuído exatamente neste escopo)`.
async fn effective_at(
    sc: &db::ShaderChainRepo,
    scope: AssignmentScope,
    system: &str,
    rom_id: Option<&str>,
) -> Result<(String, String, BTreeMap<String, String>, Option<String>), AppError> {
    let resolved = sc.resolve(system, rom_id).await.map_err(AppError::from)?;
    let Some(a) = resolved else {
        return Ok(("plain".into(), "plain".into(), BTreeMap::new(), None));
    };
    let exact_user = (a.scope == scope)
        .then(|| user_preset_key(&a.preset_id).map(str::to_string))
        .flatten();
    let params: BTreeMap<String, String> = a.parameter_overrides.into_iter().collect();
    if let Some(key) = user_preset_key(&a.preset_id) {
        if let Some(p) = sc.get_user_preset(key).await.map_err(AppError::from)? {
            return Ok((p.base_source, p.base_name, params, exact_user));
        }
    }
    let row = sc
        .list_presets()
        .await
        .map_err(AppError::from)?
        .into_iter()
        .find(|p| p.id == a.preset_id);
    let (source, name) = row
        .map(|p| (p.source_path, p.name))
        .unwrap_or_else(|| ("plain".into(), "plain".into()));
    Ok((source, name, params, exact_user))
}

/// Tira os valores iguais ao padrão do shader, quando ele é o que está no
/// processador de GPU (só aí os padrões são conhecidos).
fn without_defaults(
    state: &AppState,
    base: &str,
    mut params: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let guard = state.gpu.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(fp) = guard.as_ref().filter(|fp| fp.preset_source() == base) {
        for m in fp.shader_param_meta() {
            let same = params
                .get(&m.name)
                .and_then(|v| v.parse::<f32>().ok())
                .is_some_and(|v| (v - m.default).abs() <= f32::EPSILON * 4.0);
            if same {
                params.remove(&m.name);
            }
        }
    }
    params
}

/// O alvo da cascata do escopo: `(escopo, sistema para resolver, plataforma,
/// jogo)`.
async fn target(
    pool: &db::Db,
    scope: &str,
    system_id: Option<&str>,
    rom_id: Option<&str>,
) -> Result<(AssignmentScope, String, Option<String>, Option<String>), AppError> {
    let (sc_scope, sys, rid) = shader_scope_args(pool, scope, system_id, rom_id).await?;
    let system = match (&sys, &rid) {
        (Some(s), _) => s.clone(),
        (None, Some(r)) => super::game::system_of(pool, Some(r)).await,
        (None, None) => String::new(),
    };
    Ok((sc_scope, system, sys, rid))
}

/// Salva o que vale agora no escopo (shader e valores) como um preset novo e
/// passa o escopo a usá-lo. Os ajustes do escopo entram no preset, então o
/// visual não muda.
#[tauri::command]
pub async fn save_shader_user_preset(
    state: State<'_, AppState>,
    name: String,
    description: String,
    scope: String,
    system_id: Option<String>,
    rom_id: Option<String>,
) -> Result<UserShaderPresetDto, AppError> {
    let name = checked_name(&name)?;
    let description = checked_description(&description)?;
    let pool = pool(&state)?;
    let (sc_scope, system, sys, rid) =
        target(&pool, &scope, system_id.as_deref(), rom_id.as_deref()).await?;
    let sc = db::ShaderChainRepo::new(pool);
    let (base, base_name, params, _) = effective_at(&sc, sc_scope, &system, rid.as_deref()).await?;
    let params = without_defaults(&state, &base, params);
    let preset = UserShaderPreset {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        description,
        base_source: base,
        base_name,
        params,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        created_at: 0,
        updated_at: 0,
    };
    sc.create_user_preset(&preset)
        .await
        .map_err(AppError::from)?;
    sc.set_assignment(
        sc_scope,
        sys.as_deref(),
        rid.as_deref(),
        &preset.preset_id(),
    )
    .await
    .map_err(AppError::from)?;
    dto_of(&sc, &preset.id).await
}

/// "Salvar no preset": os ajustes feitos no escopo entram no preset que ele
/// usa (e passam a valer em todos os escopos com o preset); o escopo fica sem
/// ajustes próprios.
#[tauri::command]
pub async fn update_shader_user_preset(
    state: State<'_, AppState>,
    id: String,
    scope: String,
    system_id: Option<String>,
    rom_id: Option<String>,
) -> Result<UserShaderPresetDto, AppError> {
    let key = key_of(&id).to_string();
    let pool = pool(&state)?;
    let (sc_scope, system, sys, rid) =
        target(&pool, &scope, system_id.as_deref(), rom_id.as_deref()).await?;
    let sc = db::ShaderChainRepo::new(pool);
    let (base, _, params, exact) = effective_at(&sc, sc_scope, &system, rid.as_deref()).await?;
    if exact.as_deref() != Some(key.as_str()) {
        return Err("este lugar não usa o preset escolhido".into());
    }
    let params = without_defaults(&state, &base, params);
    sc.set_user_preset_params(&key, &params)
        .await
        .map_err(AppError::from)?;
    sc.clear_parameter_overrides(sc_scope, sys.as_deref(), rid.as_deref())
        .await
        .map_err(AppError::from)?;
    dto_of(&sc, &key).await
}

#[tauri::command]
pub async fn rename_shader_user_preset(
    state: State<'_, AppState>,
    id: String,
    name: String,
    description: String,
) -> Result<UserShaderPresetDto, AppError> {
    let name = checked_name(&name)?;
    let description = checked_description(&description)?;
    let sc = db::ShaderChainRepo::new(pool(&state)?);
    sc.rename_user_preset(key_of(&id), &name, &description)
        .await
        .map_err(AppError::from)?;
    dto_of(&sc, key_of(&id)).await
}

/// Cópia do preset com outro nome (mesmo shader-base e mesmos valores).
#[tauri::command]
pub async fn duplicate_shader_user_preset(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<UserShaderPresetDto, AppError> {
    let name = checked_name(&name)?;
    let sc = db::ShaderChainRepo::new(pool(&state)?);
    let src = sc
        .get_user_preset(key_of(&id))
        .await
        .map_err(AppError::from)?
        .ok_or("o preset não existe mais")?;
    let copy = UserShaderPreset {
        id: uuid::Uuid::new_v4().to_string(),
        name,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        ..src
    };
    sc.create_user_preset(&copy).await.map_err(AppError::from)?;
    dto_of(&sc, &copy.id).await
}

/// Apaga o preset. Quem o usava fica com o shader-base e os mesmos valores.
/// Devolve quantos escopos foram convertidos.
#[tauri::command]
pub async fn delete_shader_user_preset(
    state: State<'_, AppState>,
    id: String,
) -> Result<u32, AppError> {
    let sc = db::ShaderChainRepo::new(pool(&state)?);
    sc.delete_user_preset(key_of(&id))
        .await
        .map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use domain::shader_chain::ShaderChainStore;

    async fn repo() -> db::ShaderChainRepo {
        let pool = db::connect_in_memory().await.unwrap();
        super::super::seed_builtin_shader_presets(&pool).await;
        db::ShaderChainRepo::new(pool)
    }

    fn preset(id: &str, name: &str, base: &str, params: &[(&str, &str)]) -> UserShaderPreset {
        UserShaderPreset {
            id: id.into(),
            name: name.into(),
            description: String::new(),
            base_source: base.into(),
            base_name: base.into(),
            params: params
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
            app_version: "test".into(),
            created_at: 0,
            updated_at: 0,
        }
    }

    #[tokio::test]
    async fn preset_values_sit_under_the_scope_overrides() {
        let sc = repo().await;
        sc.create_user_preset(&preset(
            "p1",
            "Sala",
            "crt",
            &[("CURV", "0.5"), ("MASK", "2")],
        ))
        .await
        .unwrap();
        sc.set_assignment(AssignmentScope::Rom, None, Some("r1"), "user:p1")
            .await
            .unwrap();
        sc.set_parameter_override(AssignmentScope::Rom, None, Some("r1"), "CURV", "0.1")
            .await
            .unwrap();

        let a = sc.resolve("snes", Some("r1")).await.unwrap().unwrap();
        assert_eq!(a.preset_id, "user:p1");
        assert_eq!(a.parameter_overrides["CURV"], "0.1");
        assert_eq!(a.parameter_overrides["MASK"], "2");
        assert_eq!(a.scope_overrides.len(), 1);
        // a linha em `shader_presets` aponta para o shader-base
        let row = sc
            .list_presets()
            .await
            .unwrap()
            .into_iter()
            .find(|p| p.id == "user:p1")
            .unwrap();
        assert_eq!(row.source_path, "crt");
    }

    #[tokio::test]
    async fn editing_the_preset_reaches_every_scope_that_uses_it() {
        let sc = repo().await;
        sc.create_user_preset(&preset("p1", "Sala", "crt", &[("CURV", "0.5")]))
            .await
            .unwrap();
        sc.set_assignment(AssignmentScope::Rom, None, Some("r1"), "user:p1")
            .await
            .unwrap();
        sc.set_assignment(AssignmentScope::System, Some("gba"), None, "user:p1")
            .await
            .unwrap();
        let mut params = BTreeMap::new();
        params.insert("CURV".to_string(), "0.9".to_string());
        sc.set_user_preset_params("p1", &params).await.unwrap();

        for (sys, rom) in [("snes", Some("r1")), ("gba", None)] {
            let a = sc.resolve(sys, rom).await.unwrap().unwrap();
            assert_eq!(a.parameter_overrides["CURV"], "0.9");
        }
        assert_eq!(sc.user_preset_uses().await.unwrap()["p1"], 2);
    }

    #[tokio::test]
    async fn names_are_unique_regardless_of_case() {
        let sc = repo().await;
        sc.create_user_preset(&preset("p1", "Sala", "crt", &[]))
            .await
            .unwrap();
        assert!(sc
            .create_user_preset(&preset("p2", "SALA", "lcd", &[]))
            .await
            .is_err());
        sc.create_user_preset(&preset("p3", "Quarto", "lcd", &[]))
            .await
            .unwrap();
        assert!(sc.rename_user_preset("p3", "sala", "").await.is_err());
        sc.rename_user_preset("p3", "Quarto escuro", "à noite")
            .await
            .unwrap();
        let p = sc.get_user_preset("p3").await.unwrap().unwrap();
        assert_eq!(
            (p.name.as_str(), p.description.as_str()),
            ("Quarto escuro", "à noite")
        );
    }

    #[tokio::test]
    async fn deleting_keeps_the_look_of_every_scope() {
        let sc = repo().await;
        sc.create_user_preset(&preset(
            "p1",
            "Sala",
            "crt",
            &[("CURV", "0.5"), ("MASK", "2")],
        ))
        .await
        .unwrap();
        sc.set_assignment(AssignmentScope::Rom, None, Some("r1"), "user:p1")
            .await
            .unwrap();
        sc.set_parameter_override(AssignmentScope::Rom, None, Some("r1"), "CURV", "0.1")
            .await
            .unwrap();
        sc.set_assignment(AssignmentScope::Default, None, None, "user:p1")
            .await
            .unwrap();

        assert_eq!(sc.delete_user_preset("p1").await.unwrap(), 2);
        assert!(sc.get_user_preset("p1").await.unwrap().is_none());

        let a = sc.resolve("snes", Some("r1")).await.unwrap().unwrap();
        assert_eq!(a.preset_id, "crt");
        // o ajuste do jogo continua por cima; o valor do preset veio por baixo
        assert_eq!(a.parameter_overrides["CURV"], "0.1");
        assert_eq!(a.parameter_overrides["MASK"], "2");
        let d = sc.resolve("", None).await.unwrap().unwrap();
        assert_eq!(d.preset_id, "crt");
        assert_eq!(d.parameter_overrides["CURV"], "0.5");
        assert!(!sc
            .list_presets()
            .await
            .unwrap()
            .iter()
            .any(|p| p.id == "user:p1"));
    }

    #[tokio::test]
    async fn settings_list_shows_the_user_preset_not_its_base() {
        let sc = repo().await;
        sc.create_user_preset(&preset("p1", "Sala", "crt", &[]))
            .await
            .unwrap();
        sc.set_assignment(AssignmentScope::Default, None, None, "user:p1")
            .await
            .unwrap();
        sc.set_assignment(AssignmentScope::System, Some("gba"), None, "lcd")
            .await
            .unwrap();
        let (def, systems) = sc.global_and_system_sources().await.unwrap();
        assert_eq!(def.as_deref(), Some("user:p1"));
        assert_eq!(systems, vec![("gba".to_string(), "lcd".to_string())]);
    }

    /// Shader-base que não existe nesta máquina (pacote não baixado): o preset
    /// continua listado e resolvido; quem cai no `plain` é o processador de
    /// GPU, como com qualquer shader que falha.
    #[tokio::test]
    async fn a_missing_base_keeps_the_preset() {
        let sc = repo().await;
        let missing = "C:/nao/existe/crt-royale.slangp";
        sc.create_user_preset(&preset("p1", "Antigo", missing, &[("MASK", "2")]))
            .await
            .unwrap();
        sc.set_assignment(AssignmentScope::Default, None, None, "user:p1")
            .await
            .unwrap();

        assert!(!base_available(missing));
        assert!(base_available("crt"));
        let listed = sc.list_user_presets().await.unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].base_source, missing);
        let a = sc.resolve("snes", None).await.unwrap().unwrap();
        assert_eq!(a.preset_id, "user:p1");
        assert_eq!(a.parameter_overrides["MASK"], "2");
    }

    #[test]
    fn names_are_checked() {
        assert!(checked_name("   ").is_err());
        assert!(checked_name(&"x".repeat(MAX_NAME + 1)).is_err());
        assert_eq!(checked_name("  CRT da sala ").unwrap(), "CRT da sala");
        assert_eq!(key_of("user:abc"), "abc");
        assert_eq!(key_of("abc"), "abc");
    }
}

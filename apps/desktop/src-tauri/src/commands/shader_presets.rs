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

fn resolve_export_base_path(base_source: &str) -> Result<std::path::PathBuf, AppError> {
    if crate::gpu::builtin_preset_names()
        .iter()
        .any(|n| n == base_source)
    {
        return Err("presets embutidos WGSL não possuem arquivo .slangp para exportar".into());
    }
    if let Some(c) = crate::gpu::curated_by_wire(base_source) {
        return crate::gpu::curated_slangp(c)
            .ok_or_else(|| AppError::from("o pacote de shaders deste preset não está instalado"));
    }
    if base_source.ends_with(".slangp") {
        let p = std::path::PathBuf::from(base_source);
        if p.is_file() {
            return Ok(p);
        }
        return Err("o shader-base deste preset não foi encontrado nesta máquina".into());
    }
    Err("shader-base incompatível com exportação .slangp".into())
}

fn sanitize_preset_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.').trim();
    if trimmed.is_empty() {
        "preset".to_string()
    } else {
        trimmed.to_string()
    }
}

fn unique_slangp_dest(dir: &std::path::Path, stem: &str) -> std::path::PathBuf {
    let first = dir.join(format!("{stem}.slangp"));
    if !first.exists() {
        return first;
    }
    for n in 2..1000u32 {
        let candidate = dir.join(format!("{stem} ({n}).slangp"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-{}.slangp", uuid::Uuid::new_v4()))
}

fn relative_or_slash_path(from_dir: &std::path::Path, target: &std::path::Path) -> String {
    let from_canon = from_dir
        .canonicalize()
        .unwrap_or_else(|_| from_dir.to_path_buf());
    let target_canon = target
        .canonicalize()
        .unwrap_or_else(|_| target.to_path_buf());
    let from_comps: Vec<_> = from_canon.components().collect();
    let target_comps: Vec<_> = target_canon.components().collect();
    if !from_comps.is_empty() && !target_comps.is_empty() && from_comps[0] == target_comps[0] {
        let common = from_comps
            .iter()
            .zip(target_comps.iter())
            .take_while(|(a, b)| a == b)
            .count();
        if common > 0 {
            let mut parts: Vec<String> = Vec::new();
            for _ in common..from_comps.len() {
                parts.push("..".to_string());
            }
            for comp in &target_comps[common..] {
                parts.push(comp.as_os_str().to_string_lossy().into_owned());
            }
            if !parts.is_empty() {
                return parts.join("/");
            }
        }
    }
    target.to_string_lossy().replace('\\', "/")
}

fn format_simple_slangp(reference: &str, params: &BTreeMap<String, String>) -> String {
    let mut out = format!("#reference \"{reference}\"\n");
    for (k, v) in params {
        out.push_str(&format!("{k} = \"{v}\"\n"));
    }
    out
}

fn strip_slangp_comment(v: &str) -> &str {
    let mut in_quotes = false;
    let bytes = v.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => in_quotes = !in_quotes,
            b'#' if !in_quotes => return &v[..i],
            b'/' if !in_quotes && i + 1 < bytes.len() && bytes[i + 1] == b'/' => return &v[..i],
            _ => {}
        }
        i += 1;
    }
    v
}

fn is_slangp_structural_key(k: &str) -> bool {
    const EXACT: &[&str] = &["shaders", "parameters", "textures", "#reference"];
    const PREFIXES: &[&str] = &[
        "shader",
        "filter_linear",
        "scale_type",
        "scale",
        "alias",
        "wrap_mode",
        "float_framebuffer",
        "srgb_framebuffer",
        "mipmap_input",
        "frame_count_mod",
        "feedback_pass",
    ];
    EXACT.contains(&k) || PREFIXES.iter().any(|p| k.starts_with(p))
}

fn parse_simple_slangp_text(text: &str) -> Result<(String, BTreeMap<String, String>), AppError> {
    let mut first_ref: Option<String> = None;
    let mut params = BTreeMap::new();
    for raw in text.lines() {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#reference") {
            let cleaned = strip_slangp_comment(rest.trim())
                .trim()
                .trim_matches('"')
                .trim();
            if !cleaned.is_empty() && first_ref.is_none() {
                first_ref = Some(cleaned.to_string());
            }
            continue;
        }
        if line.starts_with('#') || line.starts_with("//") {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if key.is_empty() || is_slangp_structural_key(key) {
            continue;
        }
        let val = strip_slangp_comment(v.trim())
            .trim()
            .trim_matches('"')
            .trim();
        if val.parse::<f32>().is_ok() {
            params.insert(key.to_string(), val.to_string());
        }
    }
    let reference = first_ref
        .ok_or_else(|| AppError::from("este arquivo .slangp não contém uma diretiva #reference"))?;
    Ok((reference, params))
}

fn resolve_imported_reference(
    src_file: &std::path::Path,
    raw_ref: &str,
    shaders_dir: Option<&std::path::Path>,
) -> (String, String) {
    let normalized = raw_ref.replace('\\', "/");
    let ref_path = std::path::Path::new(raw_ref);
    let base_dir = src_file
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."));

    let mut candidate = if ref_path.is_absolute() {
        ref_path.to_path_buf()
    } else {
        base_dir.join(ref_path)
    };

    if !candidate.is_file() && !ref_path.is_absolute() {
        let stripped = normalized
            .trim_start_matches("../")
            .trim_start_matches("./");
        if let Some(sdir) = shaders_dir {
            let in_pack = crate::shader_pack::install_dir(sdir).join(stripped);
            let in_bundled = crate::bundled_shaders::dir(sdir).join(stripped);
            if in_pack.is_file() {
                candidate = in_pack;
            } else if in_bundled.is_file() {
                candidate = in_bundled;
            }
        }
    }

    let canon_candidate = candidate.canonicalize().ok();
    for c in crate::gpu::CURATED {
        if let Some(cp) = crate::gpu::curated_slangp(c) {
            if canon_candidate.is_some() && cp.canonicalize().ok() == canon_candidate {
                return (format!("curated:{}", c.id), c.label.to_string());
            }
        }
        if normalized.ends_with(c.relpath) {
            return (format!("curated:{}", c.id), c.label.to_string());
        }
    }

    let resolved = canon_candidate.unwrap_or(candidate);
    let stem = resolved
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("preset")
        .to_string();
    (resolved.to_string_lossy().into_owned(), stem)
}

fn unique_preset_name(desired: &str, existing: &[UserShaderPreset]) -> String {
    let base: String = desired.trim().chars().take(MAX_NAME).collect();
    let base = if base.is_empty() {
        "Preset importado".to_string()
    } else {
        base
    };
    let taken = |candidate: &str| {
        existing
            .iter()
            .any(|p| p.name.to_lowercase() == candidate.to_lowercase())
    };
    if !taken(&base) {
        return base;
    }
    for n in 2..1000u32 {
        let suffix = format!(" ({n})");
        let max_stem = MAX_NAME.saturating_sub(suffix.chars().count());
        let stem: String = base.chars().take(max_stem).collect();
        let candidate = format!("{stem}{suffix}");
        if !taken(&candidate) {
            return candidate;
        }
    }
    format!("Preset {}", &uuid::Uuid::new_v4().to_string()[..8])
}

/// Exporta um preset salvo do usuário como Simple Preset `.slangp` (`#reference`
/// + overrides) dentro da pasta `dest_dir` e devolve o caminho completo gravado.
#[tauri::command]
pub async fn export_shader_user_preset(
    state: State<'_, AppState>,
    id: String,
    dest_dir: String,
) -> Result<String, AppError> {
    let dest = std::path::Path::new(&dest_dir);
    if !dest.is_dir() {
        return Err("escolha uma pasta válida para exportar o preset".into());
    }
    let sc = db::ShaderChainRepo::new(pool(&state)?);
    let preset = sc
        .get_user_preset(key_of(&id))
        .await
        .map_err(AppError::from)?
        .ok_or("o preset não existe mais")?;
    let base_path = resolve_export_base_path(&preset.base_source)?;
    let stem = sanitize_preset_filename(&preset.name);
    let out_path = unique_slangp_dest(dest, &stem);
    let reference = relative_or_slash_path(dest, &base_path);
    let content = format_simple_slangp(&reference, &preset.params);
    std::fs::write(&out_path, content).map_err(AppError::from)?;
    Ok(out_path.to_string_lossy().into_owned())
}

/// Importa um Simple Preset `.slangp` (`#reference` + overrides) como preset
/// do usuário. Quando o shader-base não existe nesta máquina, `base_available`
/// volta `false` no DTO para a interface avisar.
#[tauri::command]
pub async fn import_shader_user_preset(
    state: State<'_, AppState>,
    src_path: String,
    name: Option<String>,
) -> Result<UserShaderPresetDto, AppError> {
    let path = std::path::Path::new(&src_path);
    let bytes = std::fs::read(path).map_err(AppError::from)?;
    let text = String::from_utf8_lossy(&bytes);
    let (raw_ref, params) = parse_simple_slangp_text(&text)?;
    let (base_source, base_name) =
        resolve_imported_reference(path, &raw_ref, Some(&state.shaders_dir));
    let sc = db::ShaderChainRepo::new(pool(&state)?);
    let existing = sc.list_user_presets().await.map_err(AppError::from)?;
    let raw_name = name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| path.file_stem().and_then(|s| s.to_str()))
        .unwrap_or("Preset importado");
    let final_name = unique_preset_name(raw_name, &existing);
    let preset = UserShaderPreset {
        id: uuid::Uuid::new_v4().to_string(),
        name: final_name,
        description: String::new(),
        base_source,
        base_name,
        params,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        created_at: 0,
        updated_at: 0,
    };
    sc.create_user_preset(&preset)
        .await
        .map_err(AppError::from)?;
    dto_of(&sc, &preset.id).await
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

    #[test]
    fn simple_slangp_format_and_parse_roundtrip_and_curated_detection() {
        assert!(resolve_export_base_path("crt").is_err());
        assert!(resolve_export_base_path("plain").is_err());

        let mut params = BTreeMap::new();
        params.insert("CURVATURE".to_string(), "0.35".to_string());
        params.insert("SCANLINE".to_string(), "1.25".to_string());
        let formatted = format_simple_slangp("../crt/shaders/crt-easymode.slangp", &params);
        let (parsed_ref, parsed_params) = parse_simple_slangp_text(&formatted).unwrap();
        assert_eq!(parsed_ref, "../crt/shaders/crt-easymode.slangp");
        assert_eq!(parsed_params, params);

        // Arquivo sem #reference é recusado.
        assert!(parse_simple_slangp_text("shaders = 1\nshader0 = foo.slang\n").is_err());

        // Mapeia sufixo conhecido de volta para `curated:<id>`.
        let (src, label) = resolve_imported_reference(
            std::path::Path::new("presets/meu.slangp"),
            "../edge-smoothing/xbr/other presets/xbr-lv2-standalone.slangp",
            None,
        );
        assert_eq!(src, "curated:xbr");
        assert!(!label.is_empty());

        // Deduplicação sem diferenciar maiúsculas.
        let existing = vec![preset("1", "Meu CRT", "crt", &[])];
        assert_eq!(unique_preset_name("meu crt", &existing), "meu crt (2)");
    }
}

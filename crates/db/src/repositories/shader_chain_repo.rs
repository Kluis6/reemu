use crate::cascade::{be, resolve_cascade};
use crate::convert::{scope_from_db, scope_to_db};
use crate::pool::Db;
use async_trait::async_trait;
use domain::error::RepoError;
use domain::shader_chain::{
    user_preset_key, AssignmentScope, ShaderChainAssignment, ShaderChainResolver, ShaderChainStore,
    ShaderFormat, ShaderPreset, UserShaderPreset, UserShaderPresetStore, USER_PRESET_PREFIX,
};
use sqlx::Row;
use std::collections::{BTreeMap, HashMap};

pub struct ShaderChainRepo {
    db: Db,
}

impl ShaderChainRepo {
    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Shader atribuído ao padrão geral (`default`) e a cada plataforma
    /// (`system_id` -> `source_path`), para a tela de Configurações. Um preset
    /// do usuário aparece pelo id (`user:<id>`), não pelo shader-base.
    pub async fn global_and_system_sources(
        &self,
    ) -> Result<(Option<String>, Vec<(String, String)>), RepoError> {
        let rows = sqlx::query(
            "SELECT a.scope, a.system_id, \
               CASE WHEN p.id LIKE 'user:%' THEN p.id ELSE p.source_path END AS source_path \
             FROM shader_chain_assignments a \
             JOIN shader_presets p ON p.id = a.preset_id \
             WHERE a.scope IN ('default', 'system') \
             ORDER BY a.system_id",
        )
        .fetch_all(&self.db)
        .await
        .map_err(be)?;

        let mut at_default = None;
        let mut systems = Vec::new();
        for r in &rows {
            let scope: String = r.try_get("scope").map_err(be)?;
            let source_path: String = r.try_get("source_path").map_err(be)?;
            if scope == "default" {
                at_default = Some(source_path);
            } else if let Some(sys) = r.try_get::<Option<String>, _>("system_id").map_err(be)? {
                if !sys.is_empty() {
                    systems.push((sys, source_path));
                }
            }
        }
        Ok((at_default, systems))
    }

    async fn overrides_for(
        &self,
        assignment_id: &str,
    ) -> Result<HashMap<String, String>, RepoError> {
        let rows = sqlx::query(
            "SELECT parameter_key, value FROM shader_parameter_overrides WHERE assignment_id = ?1",
        )
        .bind(assignment_id)
        .fetch_all(&self.db)
        .await
        .map_err(be)?;

        let mut map = HashMap::with_capacity(rows.len());
        for r in &rows {
            let key: String = r.try_get("parameter_key").map_err(be)?;
            let value: String = r.try_get("value").map_err(be)?;
            map.insert(key, value);
        }
        Ok(map)
    }

    async fn user_params(&self, id: &str) -> Result<BTreeMap<String, String>, RepoError> {
        let rows = sqlx::query(
            "SELECT parameter_key, value FROM shader_user_preset_params WHERE preset_id = ?1",
        )
        .bind(id)
        .fetch_all(&self.db)
        .await
        .map_err(be)?;
        rows.iter()
            .map(|r| {
                Ok((
                    r.try_get("parameter_key").map_err(be)?,
                    r.try_get("value").map_err(be)?,
                ))
            })
            .collect()
    }
}

struct RawAssignment {
    id: String,
    scope: AssignmentScope,
    system_id: Option<String>,
    rom_id: Option<String>,
    preset_id: String,
}

#[async_trait]
impl ShaderChainResolver for ShaderChainRepo {
    async fn resolve(
        &self,
        system_id: &str,
        rom_id: Option<&str>,
    ) -> Result<Option<ShaderChainAssignment>, RepoError> {
        let raw = resolve_cascade(
            &self.db,
            "SELECT id, scope, system_id, rom_id, preset_id FROM shader_chain_assignments",
            system_id,
            rom_id,
            |row| {
                let scope_str: String = row.try_get("scope").map_err(be)?;
                Ok(RawAssignment {
                    id: row.try_get("id").map_err(be)?,
                    scope: scope_from_db(&scope_str)?,
                    system_id: row.try_get("system_id").map_err(be)?,
                    rom_id: row.try_get("rom_id").map_err(be)?,
                    preset_id: row.try_get("preset_id").map_err(be)?,
                })
            },
        )
        .await?;

        let Some(raw) = raw else {
            return Ok(None);
        };

        let scope_overrides = self.overrides_for(&raw.id).await?;
        // Preset do usuário: os valores dele por baixo dos ajustes do escopo.
        let mut parameter_overrides: HashMap<String, String> = match user_preset_key(&raw.preset_id)
        {
            Some(key) => self.user_params(key).await?.into_iter().collect(),
            None => HashMap::new(),
        };
        parameter_overrides.extend(scope_overrides.clone());
        Ok(Some(ShaderChainAssignment {
            scope: raw.scope,
            system_id: raw.system_id,
            rom_id: raw.rom_id,
            preset_id: raw.preset_id,
            parameter_overrides,
            scope_overrides,
        }))
    }
}

/// `id` determinístico da atribuição, por escopo/alvo.
pub(super) fn assignment_id(
    scope: AssignmentScope,
    system_id: Option<&str>,
    rom_id: Option<&str>,
) -> String {
    match scope {
        AssignmentScope::Default => "default".to_string(),
        AssignmentScope::System => format!("system:{}", system_id.unwrap_or("")),
        AssignmentScope::Rom => format!("rom:{}", rom_id.unwrap_or("")),
    }
}

/// `id` determinístico de um parâmetro ajustado numa atribuição.
pub(super) fn param_id(assignment_id: &str, key: &str) -> String {
    format!("{assignment_id}::{key}")
}

#[async_trait]
impl ShaderChainStore for ShaderChainRepo {
    async fn upsert_preset(&self, preset: &ShaderPreset) -> Result<(), RepoError> {
        // `format` é sempre 'slang' no MVP (CHECK do schema).
        sqlx::query(
            "INSERT INTO shader_presets (id, name, source_path, format, is_builtin, includes_bezel) \
             VALUES (?1, ?2, ?3, 'slang', ?4, ?5) \
             ON CONFLICT(id) DO UPDATE SET \
               name = excluded.name, source_path = excluded.source_path, \
               is_builtin = excluded.is_builtin, includes_bezel = excluded.includes_bezel",
        )
        .bind(&preset.id)
        .bind(&preset.name)
        .bind(&preset.source_path)
        .bind(preset.is_builtin as i64)
        .bind(preset.includes_bezel as i64)
        .execute(&self.db)
        .await
        .map_err(be)?;
        Ok(())
    }

    async fn list_presets(&self) -> Result<Vec<ShaderPreset>, RepoError> {
        let rows = sqlx::query(
            "SELECT id, name, source_path, is_builtin, includes_bezel FROM shader_presets \
             ORDER BY is_builtin DESC, name",
        )
        .fetch_all(&self.db)
        .await
        .map_err(be)?;
        rows.iter()
            .map(|r| {
                Ok(ShaderPreset {
                    id: r.try_get("id").map_err(be)?,
                    name: r.try_get("name").map_err(be)?,
                    source_path: r.try_get("source_path").map_err(be)?,
                    format: ShaderFormat::Slang,
                    is_builtin: r.try_get::<i64, _>("is_builtin").map_err(be)? != 0,
                    includes_bezel: r.try_get::<i64, _>("includes_bezel").map_err(be)? != 0,
                })
            })
            .collect()
    }

    async fn set_assignment(
        &self,
        scope: AssignmentScope,
        system_id: Option<&str>,
        rom_id: Option<&str>,
        preset_id: &str,
    ) -> Result<(), RepoError> {
        let mut tx = self.db.begin().await.map_err(be)?;
        clear_scope(&mut tx, scope, system_id, rom_id).await?;
        sqlx::query(
            "INSERT INTO shader_chain_assignments (id, scope, system_id, rom_id, preset_id) \
             VALUES (?1, ?2, ?3, ?4, ?5)",
        )
        .bind(assignment_id(scope, system_id, rom_id))
        .bind(scope_to_db(scope))
        .bind(system_id)
        .bind(rom_id)
        .bind(preset_id)
        .execute(&mut *tx)
        .await
        .map_err(be)?;
        tx.commit().await.map_err(be)?;
        Ok(())
    }

    async fn clear_assignment(
        &self,
        scope: AssignmentScope,
        system_id: Option<&str>,
        rom_id: Option<&str>,
    ) -> Result<(), RepoError> {
        let mut tx = self.db.begin().await.map_err(be)?;
        clear_scope(&mut tx, scope, system_id, rom_id).await?;
        tx.commit().await.map_err(be)?;
        Ok(())
    }

    async fn set_parameter_override(
        &self,
        scope: AssignmentScope,
        system_id: Option<&str>,
        rom_id: Option<&str>,
        key: &str,
        value: &str,
    ) -> Result<(), RepoError> {
        let aid = assignment_id(scope, system_id, rom_id);
        // a atribuição precisa existir (FK) — a UI cria uma antes de mexer.
        let exists: Option<String> =
            sqlx::query_scalar("SELECT id FROM shader_chain_assignments WHERE id = ?1")
                .bind(&aid)
                .fetch_optional(&self.db)
                .await
                .map_err(be)?;
        if exists.is_none() {
            return Err(RepoError::Backend(format!(
                "sem shader atribuído ao escopo '{aid}' — escolha um preset antes de ajustar parâmetros"
            )));
        }
        sqlx::query(
            "INSERT INTO shader_parameter_overrides (id, assignment_id, parameter_key, value) \
             VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(assignment_id, parameter_key) DO UPDATE SET value = excluded.value",
        )
        .bind(param_id(&aid, key))
        .bind(&aid)
        .bind(key)
        .bind(value)
        .execute(&self.db)
        .await
        .map_err(be)?;
        Ok(())
    }

    async fn clear_parameter_overrides(
        &self,
        scope: AssignmentScope,
        system_id: Option<&str>,
        rom_id: Option<&str>,
    ) -> Result<(), RepoError> {
        let aid = assignment_id(scope, system_id, rom_id);
        sqlx::query("DELETE FROM shader_parameter_overrides WHERE assignment_id = ?1")
            .bind(&aid)
            .execute(&self.db)
            .await
            .map_err(be)?;
        Ok(())
    }
}

async fn clear_scope(
    tx: &mut sqlx::SqliteConnection,
    scope: AssignmentScope,
    system_id: Option<&str>,
    rom_id: Option<&str>,
) -> Result<(), RepoError> {
    let q = match scope {
        AssignmentScope::Default => {
            sqlx::query("DELETE FROM shader_chain_assignments WHERE scope = 'default'")
        }
        AssignmentScope::System => sqlx::query(
            "DELETE FROM shader_chain_assignments WHERE scope = 'system' AND system_id = ?1",
        )
        .bind(system_id),
        AssignmentScope::Rom => {
            sqlx::query("DELETE FROM shader_chain_assignments WHERE scope = 'rom' AND rom_id = ?1")
                .bind(rom_id)
        }
    };
    q.execute(&mut *tx).await.map_err(be)?;
    Ok(())
}

fn user_preset_of(r: &sqlx::sqlite::SqliteRow) -> Result<UserShaderPreset, RepoError> {
    Ok(UserShaderPreset {
        id: r.try_get("id").map_err(be)?,
        name: r.try_get("name").map_err(be)?,
        description: r.try_get("description").map_err(be)?,
        base_source: r.try_get("base_source").map_err(be)?,
        base_name: r.try_get("base_name").map_err(be)?,
        params: BTreeMap::new(),
        app_version: r.try_get("app_version").map_err(be)?,
        created_at: r.try_get("created_at").map_err(be)?,
        updated_at: r.try_get("updated_at").map_err(be)?,
    })
}

/// Nome já usado por outro preset (o índice único não diferencia maiúsculas).
fn name_taken(e: sqlx::Error, name: &str) -> RepoError {
    match &e {
        sqlx::Error::Database(d) if d.is_unique_violation() => {
            RepoError::Backend(format!("já existe um preset chamado \"{name}\""))
        }
        _ => be(e),
    }
}

#[async_trait]
impl UserShaderPresetStore for ShaderChainRepo {
    async fn list_user_presets(&self) -> Result<Vec<UserShaderPreset>, RepoError> {
        let rows = sqlx::query(
            "SELECT id, name, description, base_source, base_name, app_version, created_at, updated_at FROM shader_user_presets ORDER BY name COLLATE NOCASE")
        .fetch_all(&self.db)
        .await
        .map_err(be)?;
        let mut out = Vec::with_capacity(rows.len());
        for r in &rows {
            let mut p = user_preset_of(r)?;
            p.params = self.user_params(&p.id).await?;
            out.push(p);
        }
        Ok(out)
    }

    async fn get_user_preset(&self, id: &str) -> Result<Option<UserShaderPreset>, RepoError> {
        let row = sqlx::query(
            "SELECT id, name, description, base_source, base_name, app_version, created_at, updated_at FROM shader_user_presets WHERE id = ?1")
        .bind(id)
        .fetch_optional(&self.db)
        .await
        .map_err(be)?;
        let Some(r) = row else { return Ok(None) };
        let mut p = user_preset_of(&r)?;
        p.params = self.user_params(&p.id).await?;
        Ok(Some(p))
    }

    async fn create_user_preset(&self, preset: &UserShaderPreset) -> Result<(), RepoError> {
        let mut tx = self.db.begin().await.map_err(be)?;
        sqlx::query(
            "INSERT INTO shader_user_presets \
               (id, name, description, base_source, base_name, app_version, created_at, updated_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, CAST(strftime('%s', 'now') AS INTEGER), CAST(strftime('%s', 'now') AS INTEGER))")
        .bind(&preset.id)
        .bind(preset.name.trim())
        .bind(&preset.description)
        .bind(&preset.base_source)
        .bind(&preset.base_name)
        .bind(&preset.app_version)
        .execute(&mut *tx)
        .await
        .map_err(|e| name_taken(e, &preset.name))?;
        insert_params(&mut tx, &preset.id, &preset.params).await?;
        // A linha em `shader_presets` que as atribuições usam: o shader-base,
        // com a moldura dele (Mega Bezel) se ele já desenha uma.
        let base_bezel: Option<i64> =
            sqlx::query_scalar("SELECT includes_bezel FROM shader_presets WHERE id = ?1")
                .bind(&preset.base_source)
                .fetch_optional(&mut *tx)
                .await
                .map_err(be)?;
        sqlx::query(
            "INSERT INTO shader_presets (id, name, source_path, format, is_builtin, includes_bezel) \
             VALUES (?1, ?2, ?3, 'slang', 0, ?4) \
             ON CONFLICT(id) DO UPDATE SET name = excluded.name, source_path = excluded.source_path, \
               includes_bezel = excluded.includes_bezel",
        )
        .bind(preset.preset_id())
        .bind(preset.name.trim())
        .bind(&preset.base_source)
        .bind(base_bezel.unwrap_or(0))
        .execute(&mut *tx)
        .await
        .map_err(be)?;
        tx.commit().await.map_err(be)?;
        Ok(())
    }

    async fn set_user_preset_params(
        &self,
        id: &str,
        params: &BTreeMap<String, String>,
    ) -> Result<(), RepoError> {
        let mut tx = self.db.begin().await.map_err(be)?;
        let n = sqlx::query(
            "UPDATE shader_user_presets SET updated_at = CAST(strftime('%s', 'now') AS INTEGER) WHERE id = ?1")
        .bind(id)
        .execute(&mut *tx)
        .await
        .map_err(be)?
        .rows_affected();
        if n == 0 {
            return Err(RepoError::Backend(format!("preset {id:?} não existe")));
        }
        sqlx::query("DELETE FROM shader_user_preset_params WHERE preset_id = ?1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(be)?;
        insert_params(&mut tx, id, params).await?;
        tx.commit().await.map_err(be)?;
        Ok(())
    }

    async fn rename_user_preset(
        &self,
        id: &str,
        name: &str,
        description: &str,
    ) -> Result<(), RepoError> {
        let name = name.trim();
        let mut tx = self.db.begin().await.map_err(be)?;
        let n = sqlx::query(
            "UPDATE shader_user_presets SET name = ?2, description = ?3, updated_at = CAST(strftime('%s', 'now') AS INTEGER) \
             WHERE id = ?1")
        .bind(id)
        .bind(name)
        .bind(description)
        .execute(&mut *tx)
        .await
        .map_err(|e| name_taken(e, name))?
        .rows_affected();
        if n == 0 {
            return Err(RepoError::Backend(format!("preset {id:?} não existe")));
        }
        sqlx::query("UPDATE shader_presets SET name = ?2 WHERE id = ?1")
            .bind(format!("{USER_PRESET_PREFIX}{id}"))
            .bind(name)
            .execute(&mut *tx)
            .await
            .map_err(be)?;
        tx.commit().await.map_err(be)?;
        Ok(())
    }

    async fn user_preset_uses(&self) -> Result<HashMap<String, u32>, RepoError> {
        let rows = sqlx::query(
            "SELECT preset_id, COUNT(*) AS n FROM shader_chain_assignments \
             WHERE preset_id LIKE 'user:%' GROUP BY preset_id",
        )
        .fetch_all(&self.db)
        .await
        .map_err(be)?;
        let mut out = HashMap::new();
        for r in &rows {
            let pid: String = r.try_get("preset_id").map_err(be)?;
            let n: i64 = r.try_get("n").map_err(be)?;
            if let Some(key) = user_preset_key(&pid) {
                out.insert(key.to_string(), n as u32);
            }
        }
        Ok(out)
    }

    async fn delete_user_preset(&self, id: &str) -> Result<u32, RepoError> {
        let Some(preset) = self.get_user_preset(id).await? else {
            return Ok(0);
        };
        let pid = preset.preset_id();
        let mut tx = self.db.begin().await.map_err(be)?;
        // O shader-base precisa de uma linha em `shader_presets` para receber
        // as atribuições (o id dele é a própria origem, como `set_shader` grava).
        sqlx::query(
            "INSERT INTO shader_presets (id, name, source_path, format, is_builtin, includes_bezel) \
             SELECT ?1, ?2, ?1, 'slang', 0, includes_bezel FROM shader_presets WHERE id = ?3 \
             ON CONFLICT(id) DO NOTHING",
        )
        .bind(&preset.base_source)
        .bind(&preset.base_name)
        .bind(&pid)
        .execute(&mut *tx)
        .await
        .map_err(be)?;
        let used: Vec<String> =
            sqlx::query_scalar("SELECT id FROM shader_chain_assignments WHERE preset_id = ?1")
                .bind(&pid)
                .fetch_all(&mut *tx)
                .await
                .map_err(be)?;
        for aid in &used {
            // os valores do preset por baixo dos ajustes que o escopo já tinha
            for (key, value) in &preset.params {
                sqlx::query(
                    "INSERT INTO shader_parameter_overrides (id, assignment_id, parameter_key, value) \
                     VALUES (?1, ?2, ?3, ?4) ON CONFLICT(assignment_id, parameter_key) DO NOTHING",
                )
                .bind(param_id(aid, key))
                .bind(aid)
                .bind(key)
                .bind(value)
                .execute(&mut *tx)
                .await
                .map_err(be)?;
            }
            sqlx::query("UPDATE shader_chain_assignments SET preset_id = ?2 WHERE id = ?1")
                .bind(aid)
                .bind(&preset.base_source)
                .execute(&mut *tx)
                .await
                .map_err(be)?;
        }
        sqlx::query("DELETE FROM shader_presets WHERE id = ?1")
            .bind(&pid)
            .execute(&mut *tx)
            .await
            .map_err(be)?;
        sqlx::query("DELETE FROM shader_user_presets WHERE id = ?1")
            .bind(id)
            .execute(&mut *tx)
            .await
            .map_err(be)?;
        tx.commit().await.map_err(be)?;
        Ok(used.len() as u32)
    }
}

async fn insert_params(
    tx: &mut sqlx::SqliteConnection,
    id: &str,
    params: &BTreeMap<String, String>,
) -> Result<(), RepoError> {
    for (key, value) in params {
        sqlx::query(
            "INSERT INTO shader_user_preset_params (preset_id, parameter_key, value) \
             VALUES (?1, ?2, ?3)",
        )
        .bind(id)
        .bind(key)
        .bind(value)
        .execute(&mut *tx)
        .await
        .map_err(be)?;
    }
    Ok(())
}

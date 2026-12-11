use crate::cascade::be;
use crate::pool::Db;
use async_trait::async_trait;
use domain::error::RepoError;
use domain::library::{Rom, RomRepository};
use sqlx::sqlite::SqliteRow;
use sqlx::{AssertSqlSafe, Row};

pub struct RomsRepo {
    db: Db,
}

impl RomsRepo {
    /// ROM da biblioteca pelo md5 do conteúdo, sem diferenciar caixa (o convite
    /// da partida online traz o md5 do anfitrião).
    pub async fn find_by_md5(&self, md5: &str) -> Result<Option<Rom>, RepoError> {
        let row = sqlx::query(AssertSqlSafe(format!(
            "{SELECT_COLS} WHERE lower(md5) = lower(?1) LIMIT 1"
        )))
        .bind(md5)
        .fetch_optional(&self.db)
        .await
        .map_err(be)?;
        row.as_ref().map(row_to_rom).transpose()
    }

    pub fn new(db: Db) -> Self {
        Self { db }
    }

    /// Tempo de jogo (s) de todas as ROMs numa query só (`id → segundos`), para
    /// quem soma ou ordena (o perfil).
    pub async fn play_times(&self) -> Result<std::collections::HashMap<String, u64>, RepoError> {
        let rows: Vec<(String, i64)> = sqlx::query_as("SELECT id, play_time_secs FROM roms")
            .fetch_all(&self.db)
            .await
            .map_err(be)?;
        Ok(rows
            .into_iter()
            .map(|(id, secs)| (id, secs.max(0) as u64))
            .collect())
    }

    /// Remove TODAS as ROMs da biblioteca (só os registros — arquivos em disco
    /// ficam). Save states / metadata caem em cascata. Devolve quantas saíram.
    pub async fn remove_all(&self) -> Result<u64, RepoError> {
        let r = sqlx::query("DELETE FROM roms")
            .execute(&self.db)
            .await
            .map_err(be)?;
        Ok(r.rows_affected())
    }

    /// Remove todas as ROMs de um sistema (snes, nes, mastersystem…).
    /// Devolve quantas saíram.
    pub async fn remove_by_system(&self, system_id: &str) -> Result<u64, RepoError> {
        let r = sqlx::query("DELETE FROM roms WHERE system_id = ?1")
            .bind(system_id)
            .execute(&self.db)
            .await
            .map_err(be)?;
        Ok(r.rows_affected())
    }

    /// Remove todas as ROMs cujo `file_path` está sob `dir` (uma "biblioteca"
    /// inteira = uma pasta escaneada). Devolve quantas saíram.
    pub async fn remove_under_dir(&self, dir: &str) -> Result<u64, RepoError> {
        // Escapa curingas de LIKE e aceita os dois separadores: no Windows os
        // caminhos vêm com `\` (antes só `/` casava e nada era removido).
        let base = dir.trim_end_matches(['/', '\\']);
        let escaped = base
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        let r = sqlx::query(
            "DELETE FROM roms WHERE file_path LIKE ?1 ESCAPE '\\' \
             OR file_path LIKE ?2 ESCAPE '\\'",
        )
        .bind(format!("{escaped}/%"))
        .bind(format!("{escaped}\\\\%"))
        .execute(&self.db)
        .await
        .map_err(be)?;
        Ok(r.rows_affected())
    }
}

const SELECT_COLS: &str = "SELECT id, file_path, crc32, md5, system_id, added_at, \
     last_played_at, is_favorite, user_title, sha1, serial, ident_name, \
     ident_size, identified_at FROM roms";

fn row_to_rom(row: &SqliteRow) -> Result<Rom, RepoError> {
    Ok(Rom {
        id: row.try_get("id").map_err(be)?,
        file_path: row.try_get("file_path").map_err(be)?,
        crc32: row.try_get("crc32").map_err(be)?,
        md5: row.try_get("md5").map_err(be)?,
        system_id: row.try_get("system_id").map_err(be)?,
        added_at: row.try_get("added_at").map_err(be)?,
        last_played_at: row.try_get("last_played_at").map_err(be)?,
        is_favorite: row.try_get::<i64, _>("is_favorite").map_err(be)? != 0,
        user_title: row
            .try_get::<Option<String>, _>("user_title")
            .map_err(be)?
            .filter(|s| !s.is_empty()),
        sha1: row.try_get("sha1").map_err(be)?,
        serial: row.try_get("serial").map_err(be)?,
        ident_name: row.try_get("ident_name").map_err(be)?,
        ident_size: row.try_get("ident_size").map_err(be)?,
        identified_at: row.try_get("identified_at").map_err(be)?,
    })
}

#[async_trait]
impl RomRepository for RomsRepo {
    async fn add(&self, rom: &Rom) -> Result<(), RepoError> {
        sqlx::query(
            "INSERT INTO roms (id, file_path, crc32, md5, system_id, added_at, \
             sha1, serial, ident_name, ident_size, identified_at) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .bind(&rom.id)
        .bind(&rom.file_path)
        .bind(&rom.crc32)
        .bind(&rom.md5)
        .bind(&rom.system_id)
        .bind(rom.added_at)
        .bind(&rom.sha1)
        .bind(&rom.serial)
        .bind(&rom.ident_name)
        .bind(rom.ident_size)
        .bind(rom.identified_at)
        .execute(&self.db)
        .await
        .map_err(be)?;
        Ok(())
    }

    async fn get(&self, id: &str) -> Result<Option<Rom>, RepoError> {
        let row = sqlx::query(AssertSqlSafe(format!("{SELECT_COLS} WHERE id = ?1")))
            .bind(id)
            .fetch_optional(&self.db)
            .await
            .map_err(be)?;
        row.map(|r| row_to_rom(&r)).transpose()
    }

    async fn find_by_path(&self, file_path: &str) -> Result<Option<Rom>, RepoError> {
        let row = sqlx::query(AssertSqlSafe(format!("{SELECT_COLS} WHERE file_path = ?1")))
            .bind(file_path)
            .fetch_optional(&self.db)
            .await
            .map_err(be)?;
        row.map(|r| row_to_rom(&r)).transpose()
    }

    async fn find_by_crc32(&self, crc32: &str) -> Result<Vec<Rom>, RepoError> {
        let rows = sqlx::query(AssertSqlSafe(format!(
            "{SELECT_COLS} WHERE crc32 = ?1 ORDER BY file_path"
        )))
        .bind(crc32)
        .fetch_all(&self.db)
        .await
        .map_err(be)?;
        rows.iter().map(row_to_rom).collect()
    }

    async fn list_by_system(&self, system_id: &str) -> Result<Vec<Rom>, RepoError> {
        let rows = sqlx::query(AssertSqlSafe(format!(
            "{SELECT_COLS} WHERE system_id = ?1 ORDER BY file_path"
        )))
        .bind(system_id)
        .fetch_all(&self.db)
        .await
        .map_err(be)?;
        rows.iter().map(row_to_rom).collect()
    }

    async fn list(&self) -> Result<Vec<Rom>, RepoError> {
        let rows = sqlx::query(AssertSqlSafe(format!(
            "{SELECT_COLS} ORDER BY system_id, file_path"
        )))
        .fetch_all(&self.db)
        .await
        .map_err(be)?;
        rows.iter().map(row_to_rom).collect()
    }

    async fn remove(&self, id: &str) -> Result<(), RepoError> {
        sqlx::query("DELETE FROM roms WHERE id = ?1")
            .bind(id)
            .execute(&self.db)
            .await
            .map_err(be)?;
        Ok(())
    }

    async fn mark_played(&self, id: &str, at_unix: i64) -> Result<(), RepoError> {
        sqlx::query("UPDATE roms SET last_played_at = ?2 WHERE id = ?1")
            .bind(id)
            .bind(at_unix)
            .execute(&self.db)
            .await
            .map_err(be)?;
        Ok(())
    }

    async fn add_play_time(&self, id: &str, secs: u64) -> Result<(), RepoError> {
        sqlx::query("UPDATE roms SET play_time_secs = play_time_secs + ?2 WHERE id = ?1")
            .bind(id)
            .bind(secs as i64)
            .execute(&self.db)
            .await
            .map_err(be)?;
        Ok(())
    }

    async fn play_time(&self, id: &str) -> Result<u64, RepoError> {
        let secs: Option<i64> = sqlx::query_scalar("SELECT play_time_secs FROM roms WHERE id = ?1")
            .bind(id)
            .fetch_optional(&self.db)
            .await
            .map_err(be)?;
        Ok(secs.unwrap_or(0).max(0) as u64)
    }

    async fn set_system(&self, id: &str, system_id: &str) -> Result<(), RepoError> {
        sqlx::query("UPDATE roms SET system_id = ?2, identified_at = NULL WHERE id = ?1")
            .bind(id)
            .bind(system_id)
            .execute(&self.db)
            .await
            .map_err(be)?;
        Ok(())
    }

    async fn set_favorite(&self, id: &str, favorite: bool) -> Result<(), RepoError> {
        sqlx::query("UPDATE roms SET is_favorite = ?2 WHERE id = ?1")
            .bind(id)
            .bind(i64::from(favorite))
            .execute(&self.db)
            .await
            .map_err(be)?;
        Ok(())
    }

    async fn set_metadata(
        &self,
        id: &str,
        title: Option<&str>,
        system_id: Option<&str>,
    ) -> Result<(), RepoError> {
        self.set_metadata_and_details(id, title, system_id, None)
            .await
    }
}

impl RomsRepo {
    /// ROMs antigas ou provisórias cuja identidade ainda não foi calculada
    /// (`identified_at IS NULL`), para o passo preguiçoso em segundo plano.
    pub async fn unidentified(&self) -> Result<Vec<Rom>, RepoError> {
        let rows = sqlx::query(AssertSqlSafe(format!(
            "{SELECT_COLS} WHERE identified_at IS NULL ORDER BY system_id, file_path"
        )))
        .fetch_all(&self.db)
        .await
        .map_err(be)?;
        rows.iter().map(row_to_rom).collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn save_identity(
        &self,
        id: &str,
        crc32: &str,
        md5: &str,
        sha1: Option<&str>,
        serial: Option<&str>,
        ident_name: &str,
        ident_size: Option<i64>,
        identified_at: Option<i64>,
    ) -> Result<(), RepoError> {
        sqlx::query(
            "UPDATE roms SET crc32 = ?2, md5 = ?3, sha1 = ?4, serial = ?5, \
             ident_name = ?6, ident_size = ?7, identified_at = ?8 WHERE id = ?1",
        )
        .bind(id)
        .bind(crc32)
        .bind(md5)
        .bind(sha1)
        .bind(serial)
        .bind(ident_name)
        .bind(ident_size)
        .bind(identified_at)
        .execute(&self.db)
        .await
        .map_err(be)?;
        Ok(())
    }

    pub async fn set_metadata_and_details(
        &self,
        id: &str,
        title: Option<&str>,
        system_id: Option<&str>,
        edits: Option<&domain::metadata::GameMetadataEdits>,
    ) -> Result<(), RepoError> {
        let mut tx = self.db.begin().await.map_err(be)?;
        Self::update_metadata(&mut tx, id, title, system_id, edits).await?;
        tx.commit().await.map_err(be)?;
        Ok(())
    }
    pub(crate) async fn update_metadata(
        tx: &mut sqlx::SqliteConnection,
        id: &str,
        title: Option<&str>,
        system_id: Option<&str>,
        edits: Option<&domain::metadata::GameMetadataEdits>,
    ) -> Result<(), RepoError> {
        if let Some(t) = title {
            // string vazia = NULL (volta pro nome do arquivo)
            let val: Option<&str> = (!t.trim().is_empty()).then(|| t.trim());
            sqlx::query("UPDATE roms SET user_title = ?2 WHERE id = ?1")
                .bind(id)
                .bind(val)
                .execute(&mut *tx)
                .await
                .map_err(be)?;
        }
        if let Some(s) = system_id.map(str::trim).filter(|s| !s.is_empty()) {
            sqlx::query("UPDATE roms SET system_id = ?2 WHERE id = ?1")
                .bind(id)
                .bind(s)
                .execute(&mut *tx)
                .await
                .map_err(be)?;
        }
        if let Some(edits) = edits {
            let json =
                serde_json::to_string(edits).map_err(|e| RepoError::Corrupt(e.to_string()))?;
            sqlx::query(
                "INSERT INTO game_metadata_edits (rom_id, fields_json) VALUES (?1, ?2) \
                 ON CONFLICT(rom_id) DO UPDATE SET \
                 fields_json = json_patch(game_metadata_edits.fields_json, excluded.fields_json)",
            )
            .bind(id)
            .bind(json)
            .execute(&mut *tx)
            .await
            .map_err(be)?;
        }
        Ok(())
    }
}

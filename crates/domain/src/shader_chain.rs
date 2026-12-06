//! Cadeia de passes de shader (filtros de imagem, CRT, Mega Bezel).
//! Formato suportado no MVP: slang. ReShade FX fica em backlog
//! (compilador standalone existe e é BSD-3-clause, mas baixo valor
//! diferencial pro caso de uso — a maioria dos efeitos dependentes de
//! depth buffer não se aplica a cores 2D).

use crate::error::RepoError;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum ShaderFormat {
    Slang,
    // ReShadeFx, // backlog
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderPreset {
    pub id: String,
    pub name: String,
    pub source_path: String,
    pub format: ShaderFormat,
    pub is_builtin: bool,
    /// Se true, o preset já desenha sua própria moldura (ex: Mega Bezel
    /// completo) — o DecorationResolver deve ser pulado quando este preset
    /// está ativo (exclusão mútua por padrão, decisão já tomada).
    pub includes_bezel: bool,
}

/// Prefixo do id, em `shader_presets`, de um preset salvo pelo usuário
/// (`user:<id>`).
pub const USER_PRESET_PREFIX: &str = "user:";

/// `user:<id>` → `<id>`; `None` para os outros presets.
pub fn user_preset_key(preset_id: &str) -> Option<&str> {
    preset_id.strip_prefix(USER_PRESET_PREFIX)
}

/// Um preset salvo pelo usuário: um shader-base com os valores ajustados,
/// aplicável em qualquer escopo (docs/ai-context/31-presets-de-shader.md).
/// `id` é o da tabela `shader_user_presets`, sem o prefixo `user:`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserShaderPreset {
    pub id: String,
    pub name: String,
    pub description: String,
    /// O shader-base como a tela de shaders o escolhe: embutido,
    /// `curated:<id>` ou o caminho do `.slangp`.
    pub base_source: String,
    /// O nome mostrado do shader-base.
    pub base_name: String,
    /// Os valores que diferem do padrão do shader-base.
    pub params: BTreeMap<String, String>,
    pub app_version: String,
    /// Segundos desde 1970 (UTC).
    pub created_at: i64,
    pub updated_at: i64,
}

impl UserShaderPreset {
    /// O id em `shader_presets` e nas atribuições: `user:<id>`.
    pub fn preset_id(&self) -> String {
        format!("{USER_PRESET_PREFIX}{}", self.id)
    }
}

/// Banco dos presets do usuário.
#[async_trait]
pub trait UserShaderPresetStore: Send + Sync {
    async fn list_user_presets(&self) -> Result<Vec<UserShaderPreset>, RepoError>;
    async fn get_user_preset(&self, id: &str) -> Result<Option<UserShaderPreset>, RepoError>;
    /// Grava o preset novo (o `id` vem de quem chama). Nome repetido, sem
    /// diferenciar maiúsculas, é erro.
    async fn create_user_preset(&self, preset: &UserShaderPreset) -> Result<(), RepoError>;
    /// Troca os valores do preset (todos) e a data de alteração.
    async fn set_user_preset_params(
        &self,
        id: &str,
        params: &BTreeMap<String, String>,
    ) -> Result<(), RepoError>;
    async fn rename_user_preset(
        &self,
        id: &str,
        name: &str,
        description: &str,
    ) -> Result<(), RepoError>;
    /// Quantos escopos usam cada preset (`id` sem prefixo → contagem).
    async fn user_preset_uses(&self) -> Result<HashMap<String, u32>, RepoError>;
    /// Apaga o preset. Cada escopo que o usava fica com o shader-base e os
    /// valores do preset por baixo dos ajustes que já tinha, para manter o
    /// visual. Devolve quantos escopos foram convertidos.
    async fn delete_user_preset(&self, id: &str) -> Result<u32, RepoError>;
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub enum AssignmentScope {
    Default,
    System,
    Rom,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShaderChainAssignment {
    pub scope: AssignmentScope,
    pub system_id: Option<String>,
    pub rom_id: Option<String>,
    pub preset_id: String,
    /// Os valores que valem no escopo. Com um preset do usuário (`user:<id>`),
    /// os dele por baixo e os ajustes do escopo por cima.
    pub parameter_overrides: HashMap<String, String>,
    /// Só os ajustes gravados no próprio escopo (`shader_parameter_overrides`).
    pub scope_overrides: HashMap<String, String>,
}

#[async_trait]
pub trait ShaderChainResolver: Send + Sync {
    /// Resolve em cascata: rom -> sistema -> default.
    /// `Ok(None)` = nenhuma atribuição em nenhum escopo (não é erro).
    async fn resolve(
        &self,
        system_id: &str,
        rom_id: Option<&str>,
    ) -> Result<Option<ShaderChainAssignment>, RepoError>;
}

/// Escrita da tabela de presets/atribuições (a UI de Vídeo usa).
#[async_trait]
pub trait ShaderChainStore: Send + Sync {
    /// Registra/atualiza um preset (por `id`).
    async fn upsert_preset(&self, preset: &ShaderPreset) -> Result<(), RepoError>;
    async fn list_presets(&self) -> Result<Vec<ShaderPreset>, RepoError>;
    /// Atribui `preset_id` a um escopo, trocando o que já existir nele.
    async fn set_assignment(
        &self,
        scope: AssignmentScope,
        system_id: Option<&str>,
        rom_id: Option<&str>,
        preset_id: &str,
    ) -> Result<(), RepoError>;
    /// Remove a atribuição de um escopo (volta pra cascata).
    async fn clear_assignment(
        &self,
        scope: AssignmentScope,
        system_id: Option<&str>,
        rom_id: Option<&str>,
    ) -> Result<(), RepoError>;

    /// Define (ou atualiza) o valor de um parâmetro de shader no escopo dado.
    /// O escopo precisa já ter uma atribuição (a UI cria uma antes de mexer nos
    /// parâmetros). `value` é serializado como string (o schema guarda TEXT).
    async fn set_parameter_override(
        &self,
        scope: AssignmentScope,
        system_id: Option<&str>,
        rom_id: Option<&str>,
        key: &str,
        value: &str,
    ) -> Result<(), RepoError>;

    /// Zera todos os overrides de parâmetro do escopo (volta pros defaults do
    /// preset).
    async fn clear_parameter_overrides(
        &self,
        scope: AssignmentScope,
        system_id: Option<&str>,
        rom_id: Option<&str>,
    ) -> Result<(), RepoError>;
}

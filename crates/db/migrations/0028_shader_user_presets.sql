-- Presets de shader do usuário (docs/ai-context/31-presets-de-shader.md):
-- um shader-base com os valores ajustados, salvo com nome e aplicável em
-- qualquer escopo (padrão, plataforma ou jogo). Cada preset também tem uma
-- linha em `shader_presets` com id `user:<id>` e `source_path` = shader-base,
-- então as atribuições continuam apontando para `shader_presets(id)`.
--
-- Valores na resolução: padrão do shader → valores do preset → ajustes do
-- escopo (`shader_parameter_overrides`).
CREATE TABLE shader_user_presets (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    -- O shader-base como a tela de shaders o escolhe: embutido, `curated:<id>`
    -- ou o caminho do `.slangp`.
    base_source TEXT NOT NULL,
    -- O nome mostrado do shader-base, para quando ele não está nesta máquina.
    base_name   TEXT NOT NULL,
    app_version TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);

CREATE UNIQUE INDEX ux_shader_user_presets_name
    ON shader_user_presets (name COLLATE NOCASE);

CREATE TABLE shader_user_preset_params (
    preset_id     TEXT NOT NULL REFERENCES shader_user_presets(id) ON DELETE CASCADE,
    parameter_key TEXT NOT NULL,
    value         TEXT NOT NULL,
    PRIMARY KEY (preset_id, parameter_key)
);

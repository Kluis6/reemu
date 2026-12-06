# 31 — Presets de shader do usuário

**Status:** fases 1 a 4 implementadas em 2026-12-06 (decisão 1 aprovada:
referência). Falta o teste do dono no app; a fase 5 e o menu de pausa ficam
para depois.

O usuário testa um shader, ajusta os parâmetros e salva o resultado como um
preset com nome. O preset fica num banco geral do app e pode ser aplicado em
qualquer escopo que já existe: o padrão de todos os jogos, uma plataforma ou
um jogo. Como a cadeia de shaders roda depois do core, no processador de GPU
do app, o mesmo preset vale para qualquer core.

## Como funciona hoje

- **Shader escolhido por escopo.** `shader_chain_assignments` guarda um shader
  por escopo (`default`, `system` ou `rom`), e a resolução é em cascata:
  jogo → plataforma → padrão. Os valores ajustados ficam em
  `shader_parameter_overrides`, presos à atribuição do escopo.
  [Esquema](../../crates/db/migrations/0001_init.sql) ·
  [Domínio](../../crates/domain/src/shader_chain.rs) ·
  [Repositório](../../crates/db/src/repositories/shader_chain_repo.rs)
- **"Preset" já é o nome do shader-base.** A tabela `shader_presets` lista
  os shaders que podem ser escolhidos: os embutidos (`plain`, `crt`, `lcd`),
  os curados (`curated:<id>`) e os `.slangp` do pacote. Ela não guarda
  valores de parâmetro.
- **Ajuste dos parâmetros.** `get_shader_params`, `set_shader_param` e
  `reset_shader_params` leem e gravam os valores do escopo. Os embutidos não
  têm parâmetros, então o componente `ShaderParams` não aparece para eles.
  [Comandos](../../apps/desktop/src-tauri/src/commands/shaders.rs) ·
  [Aplicação no jogo](../../apps/desktop/src-tauri/src/commands/game.rs) ·
  [ShaderParams](../../packages/app-desktop/src/components/ShaderParams.tsx) ·
  [Configurações › Vídeo](../../packages/app-desktop/src/screens/settings/SettingsVideo.tsx)
- **Sincronização.** O grupo `shaders-decorations` leva cada atribuição com o
  shader, o nome e os `params` para a conta do Alvanista.
  [settings_groups.rs](../../apps/desktop/src-tauri/src/sync/settings_groups.rs)
- **`.slangp`.** O leitor já segue `#reference` e lê valores de parâmetro
  soltos (`NOME = valor`).
  [slangp.rs](../../crates/shader-slang/src/slangp.rs)

O que falta: os ajustes de um escopo não podem ser reaproveitados em outro.
Para levar o mesmo visual a outro jogo, hoje é preciso refazer cada ajuste.

## Referência oficial

O RetroArch salva presets por escopo (global, core, pasta de conteúdo e
jogo), e o mais específico vence. O "Simple Preset" é um arquivo com
`#reference "<preset>"` mais os valores alterados, aplicados por cima do
preset referenciado. As referências podem se encadear, e a última precisa
apontar para um preset completo. Fonte: Libretro Docs, *Shaders*,
<https://docs.libretro.com/guides/shaders/> (lido em 2026-12-06).

A página não mostra a sintaxe das linhas de valor. A forma `NOME = valor`
vem dos `.slangp` do pacote `slang-shaders` e do leitor do ReEmu, e está
**não verificada** na documentação oficial. Conferir na seção de formato de
<https://docs.libretro.com/development/shader/slang-shaders/> antes da fase 5.

## Decisões

1. **O preset do usuário é uma referência, não uma cópia** (recomendado). O
   escopo aponta para o preset. Se o preset for editado, todos os jogos que o
   usam mudam juntos. A alternativa, copiar shader e valores para o escopo no
   momento de aplicar, é mais simples, mas transforma o preset num atalho
   descartável. **Aprovada pelo dono do projeto em 2026-12-06.**
2. **Ordem dos valores:** padrões do shader → valores do preset → ajustes
   do escopo. Assim, um jogo pode usar o preset "CRT da sala" e ainda mudar
   só a curvatura, sem alterar o preset.
3. **O que o preset guarda:** nome (único, sem diferenciar maiúsculas),
   descrição opcional, o shader-base (id, nome mostrado e origem: embutido,
   curado ou pacote), os valores alterados, a data de criação e de alteração
   e a versão do app que o salvou.
4. **Shader-base ausente** (o pacote não foi baixado, ou o `.slangp` não
   existe nesta máquina): o preset continua listado, com aviso, e o jogo cai
   no `plain`, como já acontece com um shader que falha.
5. **Excluir um preset em uso** pede confirmação mostrando quantos escopos o
   usam. Cada um desses escopos passa a usar o shader-base, com os valores do
   preset por baixo dos ajustes que o próprio escopo já tinha, para que nenhum
   jogo perca o visual.
6. **Shaders sem parâmetros:** o backend aceita salvá-los como preset (um
   atalho com nome), mas a interface só mostra "Salvar como preset…" no painel
   de parâmetros, então pela tela só se salva um shader que tenha parâmetros.

## Fase 1 — Banco e domínio

- [x] Migração `0028_shader_user_presets.sql`:
  - `shader_user_presets` (`id` UUID, `name` com índice único `COLLATE
    NOCASE`, `description`, `base_source`, `base_name`, `created_at`,
    `updated_at`, `app_version`);
  - `shader_user_preset_params` (`preset_id` com `ON DELETE CASCADE`,
    `parameter_key`, `value` em TEXT, como em `shader_parameter_overrides`,
    e `UNIQUE(preset_id, parameter_key)`).
- [x] Cada preset do usuário também ganha uma linha em `shader_presets`, com
  id `user:<uuid>` e `is_builtin = 0`. Assim as atribuições continuam
  apontando para `shader_presets(id)`, sem mudar o esquema delas nem a
  cascata.
- [x] `domain::shader_chain`: tipo `UserShaderPreset` e um trait
  `UserShaderPresetStore` (listar, criar, atualizar, renomear, duplicar,
  excluir convertendo os usos em cópia e contar usos).
- [x] Resolução: quando a atribuição aponta para `user:<uuid>`, expandir para
  o shader-base mais os valores do preset, com os ajustes do escopo por cima.
  Fica num lugar só, usado por `apply_scope_shader_ex`, `get_rom_shader` e
  `get_shader_params`.
- [x] Testes do repositório: unicidade do nome, cascata de valores, exclusão
  com conversão em cópia e preset com shader-base ausente.

## Fase 2 — Comandos Tauri

Edita `apps/desktop/src-tauri`: o `tauri dev` recompila e derruba o jogo
aberto, então avisar o dono antes de começar.

- [x] `list_shader_user_presets` → nome, descrição, shader-base, número de
  valores, usos e se o shader-base existe nesta máquina.
- [x] `save_shader_user_preset { name, description, scope, systemId, romId }`:
  cria a partir do que está ativo no escopo (shader + valores efetivos).
- [x] `update_shader_user_preset { id, scope, ... }`: "salvar no preset"
  incorpora os ajustes do escopo ao preset e limpa esses ajustes do escopo.
- [x] `rename_shader_user_preset`, `duplicate_shader_user_preset` e
  `delete_shader_user_preset` (devolve quantos escopos foram convertidos).
- [x] Aplicar um preset reaproveita o `set_shader` com o nome `user:<uuid>`;
  `gpu::shader_issue` olha o shader-base.
- [x] Tipos exportados por `ts-rs`, como os DTOs que já existem.

## Fase 3 — Interface

Seguir o Fluent 2 (Dialog, Field, Input, Textarea, Menu) e
`docs/design/console-hub-ux.md`. Todo texto passa por `t()`, com as chaves
novas em `pt-BR.ts` primeiro e depois em `en.ts` e `es.ts`.

- [x] **Configurações › Aparência › Decorações › Shaders:** terceira aba,
  **Meus presets** (`components/UserShaderPresets.tsx`, ligada em
  `ShaderPicker`). Cada preset é um `ShaderCard` com nome, descrição,
  shader-base, "N ajustes" e "em uso em N lugares"; o botão "⋯" abre um Menu
  do Fluent com Renomear, Duplicar e Excluir (por último, separado).
  O seletor abre nessa aba quando o escopo usa um preset.
- [x] Abaixo dos parâmetros: **Salvar como preset…** abre um diálogo com
  nome (obrigatório, único sem diferenciar maiúsculas, validado no Field),
  descrição opcional e uma linha com o shader-base e quantos ajustes vão no
  preset (lidos do backend ao abrir, porque os sliders gravam sozinhos).
  Quando o escopo usa um preset, aparece também **Salvar no preset "X"**.
  Ficou de fora: a lista dos valores no diálogo e o "Descartar ajustes" (o
  "Restaurar padrões" dos parâmetros já existe).
- [x] Prévia: escolher um preset aplica no escopo e a prévia 2D/3D refaz,
  como os outros cards (sem um modo de "provar antes de confirmar").
- [x] **Página do jogo:** a mesma aba no seletor e os mesmos botões abaixo
  dos parâmetros do jogo.
- [x] Diálogos: Cancelar em todos; Esc e (B) fecham, inclusive o alerta de
  exclusão; ao fechar, o foco volta ao "⋯" do preset. Conferido com
  `scripts/ui-render.py` nos temas `reemu` e `claro`.
- [ ] Menu de pausa: só escolher um preset salvo (sem editar), numa etapa
  posterior, se o dono quiser.

## Fase 4 — Sincronização e backup

- [x] `ShadersDoc` ganha `user_presets` (id, nome, descrição, shader-base,
  valores). Mudou em relação ao plano: a atribuição leva o **shader-base** em
  `preset`, os valores do preset com os ajustes do escopo por cima em
  `params` e a referência em `user_preset`. Na volta, se o preset existe aqui,
  o escopo aponta de novo para `user:<id>` e guarda só o que difere dele.
- [x] Compatibilidade: uma versão anterior ignora `user_presets` e
  `user_preset` e aplica o shader-base com todos os valores, ou seja, o mesmo
  visual (melhor que o `missing` previsto no plano). O teste
  `user_shader_presets_travel_as_references` cobre também um documento sem os
  campos novos.
- [x] Conflito de nome entre máquinas: o mesmo id vence; ids diferentes com
  o mesmo nome recebem um sufixo (" (2)").

## Fase 5 — Exportar e importar `.slangp` (opcional)

- [ ] Exportar um preset de shader do pacote ou curado como Simple Preset
  (`#reference` para o `.slangp` base mais os valores), para usar no
  RetroArch ou compartilhar. Os embutidos WGSL não têm `.slangp` e ficam de
  fora.
- [ ] Importar um Simple Preset: o `#reference` vira o shader-base, e os
  valores, o preset. Se a referência não estiver no pacote instalado, avisar.

## Conferência de cada fase

`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
`cargo test -p db -p domain` e os testes dos comandos; `npx tsc -b`, `vitest`
(incluindo `locales.test.ts`) e o teste visual das telas mexidas. No app:
salvar um preset num jogo, aplicar em outro jogo de outro core, editar o
preset e ver os dois mudarem, excluir e ver os dois manterem o visual.

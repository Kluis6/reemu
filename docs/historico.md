# Histórico do ReEmu

Tudo o que o `TASKS.md` acumulou até 2026-09-24: a tabela de etapas com o
status detalhado, as notas de cada decisão, o backlog com os itens riscados
(feitos) e as notas de progresso por sessão. Foi movido **sem edição** pra
cá quando o `TASKS.md` virou só a lista do que está em aberto. O `TASKS.md`
aponta pra cá quando um item precisa do contexto completo.

Registros novos entram na seção **Notas de progresso**, mais recente
primeiro.

---

## Fundação (feito neste scaffold)

- [x] `done` — Estrutura de workspace (Cargo + pnpm)
- [x] `done` — Traits do `domain` para todas as portas definidas no design
- [x] `done` — Migration SQL inicial com todos os schemas decididos
- [x] `done` — `.gitignore` e `TASKS.md`

## Setup local (ver STEP_BY_STEP.md)

- [x] `done` — `git init` + primeiro commit (remote: github.com/Kluis6/reemu)
- [x] `done` — Toolchain instalada (Rust 1.97, pnpm 11, cargo-tauri 2.11)
- [x] `done` — `cargo check --workspace` passa sem erro (inclui o crate Tauri)
- [x] `done` — `apps/desktop`: `cargo tauri init` executado (pacote `reemu-desktop`,
      id `com.reemu.desktop`, linka `domain` + `db`, no workspace)
- [x] `done` — `packages/app-desktop`: Vite + React 19 + Fluent + Zustand +
      TanStack Query instalados; `vite.config.ts` afinado p/ Tauri (porta 1420)
- [x] `done` — `cargo tauri dev` abre a janela sem erro (2026-08-27)
- [ ] `todo` — `apps/mobile` / `packages/app-mobile` / `packages/ui` /
      `packages/shared` — parte da **Etapa 11 (Android)**, adiada pelo usuário;
      nenhum dos 4 existe ainda (nem a pasta). Os pacotes compartilhados só
      nascem quando o mobile for o 2º consumidor (ver nota de 2026-09-19 no
      backlog › Infra).

## Etapas de implementação (docs/ai-context/01 a 12)

| # | Etapa | Status | Depende de |
|---|---|---|---|
| 01 | Domain + DB — repositórios sqlx | `done` | Setup local |
| 02 | Core Loader Desktop — caminho GL | `done` (software + HW render GL: contexto EGL offscreen + FBO + readback; validado c/ Super Mario 64 2026-09-02. Interop dma_buf zero-cópia `REEMU_GL_INTEROP=1` **validado em hw c/ N64** 2026-09-04, imagem + flip Y ok) | 01 |
| 03 | Tauri Desktop Shell — surface nativa | `done` (**surface nativa `wl_subsurface` `place_above` é o PADRÃO** desde `c29508f`; `REEMU_NATIVE_VIDEO=0` volta pro `<canvas>`. SNES/N64 + bezel + menu de pausa com print borrado; SET_ROTATION 2026-08-31 — ver doc 03) | 02 |
| 04 | Shader Chain + Decoração | `done` (shader + decoração + params na UI — 2026-08-30) | 03 |
| 05 | Input, Hotkeys, UI de Binding | `done` (validado c/ DualSense 2026-08-29; foco de menu 2026-08-30; `RETRO_DEVICE_ANALOG` — analógico do N64 — 2026-09-04) | 03 |
| 06 | Áudio — Dynamic Rate Control | `done` (DRC + sink + "aplicar ao vivo"; `SET_SYSTEM_AV_INFO` runtime + estimador de taxa real 2026-09-04 — N64 sem picote; instrumentação `REEMU_AUDIO_DEBUG=1`) | 03 |
| 07 | Frontend React — Fluent/Zustand/Toast | `done` (modo Xbox completo: Início/Biblioteca/RomDetail/PlayScreen, Griffel, busca, nav por controle) | 03 |
| 08 | Save States e Save RAM | `done` (thumbnail por slot + painel na UI + "jogar daqui" — 2026-08-30) | 02 |
| 09 | Scraping de Metadata | `done` (ScreenScraper por CRC + revisão manual; multi-provider/IGDB no backlog) | 01 |
| 10 | Catálogo e Download de Cores | `done` (68 cores do buildbot: software + GL usáveis; badge "OpenGL"; Vulkan-only fora até 12) | 01 |
| 11 | Port Android | `todo` (desbloqueado — 01–10 `done`; usuário adiou 2026-08-30) | 03–10 completas no desktop |
| 12 | Vulkan HW Render Fase 2 | `done` pra Beetle PSX HW (`mednafen_psx_hw`, validado em hw do usuário 2026-09-11/12 — device criado pelo frontend, wgpu adota, `VkBlit` do scanout A1R5G5B5, save state e stdout do core resolvidos). **Pendente**: flycast/mupen como 2º/3º alvo + Fase C (tirar CPU-wait do blit/submit, validar sob carga) — ver doc 12 | ver doc 12 |

**Desktop (01–10) fechado.**

**Caminho crítico #1 — GL HW render** (passo 4 da etapa 02): fechado. Readback
validado c/ Super Mario 64 (2026-09-02); **interop dma_buf zero-cópia
(`REEMU_GL_INTEROP=1`) validado em hardware NVIDIA c/ N64 (2026-09-04)** —
imagem correta, flip Y ok, bezel ok.

**Caminho crítico #2 — surface nativa de vídeo**: **FECHADO — é o padrão**
(`c29508f`, 2026-09-05). `wl_subsurface` `place_above` da webview **opaca** — o
jogo (wgpu, zero-cópia) cobre a webview jogando; ao abrir o menu o Rust captura
1 frame, esconde a subsurface e a webview reaparece com o print borrado (menu
de pausa estilo RetroArch). Máquina de estado `VideoMenu` no `reemu-video-pump`.
`REEMU_NATIVE_VIDEO=0` / `REEMU_GL_INTEROP=0` voltam pro `<canvas>` / readback.
Subsurface posicionada pelo `Resized` (offset de CSD via inner/outer position;
0,0 em fullscreen). `mod x11` e `x11-dl` removidos. Validado com SNES/N64,
bezel, troca de ROM e menu de pausa.

Bugs de jogo do N64 resolvidos 2026-09-04 (`63e99bc`..`850c6cc`): tela branca
(NUL no PlayScreen.tsx), tela preta ao trocar ROM (pump esconde a subsurface
no idle), analógico (`RETRO_DEVICE_ANALOG`), áudio picotado (`SET_SYSTEM_AV_INFO`
+ estimador de taxa). **Crash de reload do N64 resolvido** (`3eb1a9f`): core
libretro isolado num processo filho descartável (`reemu-core-host` +
`crates/core-ipc`) — ver `n64-reload-crash` na memória.

**Polimento de UI (2026-09-05, `1fb2bb9`/`2b2d784`)**: casca responsiva pra
telas grandes (grid `100vh`/`minmax(0,1fr)`, tiles fluidos), sistema de temas
de cor (Verde Xbox/Roxo/Âmbar via `createDarkTheme` + tokens custom `--reemu*`,
`useThemeStore`). Tela Configurações › Aparência e modo claro já existem
(salvos no `localStorage`). FALTA: tema de alto contraste e persistir o tema
no lado Rust.

**Compilador slang (opção A) — FEITO** (2026-09-05, `98e8668` fase 1 +
`33765a3` fase 2):

- **Fase 1**: frontend GLSL trocado de `naga::front::glsl` (engasgava com
  `#define`-macro, construtor `mat4`, ternário em const) pra **glslang
  vendorizado → SPIR-V → `naga::front::spv` → WGSL**. CI += `g++`.
- **Fase 2**: executor multi-entrada em `gpu.rs` — `TextureSemantic`
  (`Source`/`Original`/`OriginalHistoryN`/`PassOutputN`/`PassFeedbackN`/alias/LUT), BGL
  por passe, ring de history, feedback (cópia pro próximo frame),
  `PassOutput`/aliases, LUTs do `.slangp` (`decode_png`), `float/srgb_
  framebuffer`, `frame_count_mod`, `wrap_mode`, `scale_type=viewport`.
  Interop (HW render): history = frame atual (degradação aceita).
- **Pendente**: `mipmap_input` / `mipmap` de LUT (parsing existe; falta gerar
  a cadeia de mips — wgpu não faz automático). TODOs em `PassSpec`/`LutSpec`.
- Ver memória `reemu-slang-shader-pipeline`.

**Validação de campo — FEITA** (2026-09-05, `53771e8`). `libretro/slang-shaders`
clonado em `~/.local/share/com.reemu.desktop/shaders/slang-shaders`.
Harness `gpu.rs::tests::field_validate_real_presets` (`#[ignore]`, fora do CI):
`cargo test -p reemu-desktop --lib field_validate_real_presets -- --ignored --nocapture`
(`REEMU_SHADER_DIR`, `REEMU_SHADER_LIMIT`, `REEMU_SHADER_FULL_ERR=1`,
`REEMU_SHADER_DUMP=<pasta>` pro GLSL reescrito do estágio que falhou).

**Resultado final (2026-09-19): 2547/2554 = 99,7%.** Lista dos que compilam:
`docs/shaders/working-presets.txt`. Trajetória: 28,3% (fase 2) → 40,6%
(blocker #1) → 60,8% → 92,7% (2026-09-06) → **99,7%**. Sobra 1 falha real
(`test/format.slangp`, textura de inteiros — feature de pipeline, não de
compilador) + 6 `.slangp` de `koko-aio/**/refs/` que nem são preset (sem a
chave `shaders`).

| 100% | scanline-classic · hdr · interpolation · pal · blurs · dithering · deinterlacing · scanlines · motionblur · stereoscopic-3d · denoisers · sharpen · subframe-bfi · downsample · gpu · cel · deblur · film |
|---|---|
| 90–98% | Mega_Bezel 97 · koko-aio 97 · border 95 · misc 92 · pixel-art… 91 · edge-smoothing 90 · uborder 90 |
| 70–88% | ntsc 88 · vhs 86 · handheld 78 · nes_raw_palette 80 · presets 71 · crt 71 |
| baixo | anti-aliasing 67 |

**Todos os blockers grandes fechados:**

1. ~~`sampler2D` como parâmetro de função~~ **FEITO** (`13f404f`) — reescrita
   cobre assinatura/corpo/call-site + `blank_comments`.
2. ~~varying de struct/array (`NotIOShareableType`)~~ **FEITO** (`b14740f`) —
   `flatten_io_aggregates` achata em `location`s escalares (+ `mat_shape`
   pra `mat3`/`mat4` varying).
3. ~~scanline-classic (602)~~ **FEITO** (`dbf5b84`) — `isinf`/`isnan` viram
   helpers escalares (`patch_missing_builtins`; o backend WGSL do naga não
   tem `UnsupportedRelationalFunction`).
4. ~~koko-aio (179)~~ **FEITO** (`0fbfaba` + `dbf5b84`) — guard de `#include`
   por estágio + reescrita de sampler não toca no NOME de `#define`.
5. Macro que repassa sampler (`#define COMPAT_TEXTURE(c,d) HSM_...(c,d)`) —
   `split_sampler_macros`, foi o que levou Mega_Bezel de 23% a 97%.
6. Orientação — shaders slang saíam de cabeça pra baixo
   (`adjust_coordinate_space: false`, `b14740f`).

**Long-tail ~7% que ainda falha** (documentado em `docs/shaders/README.md`):
família crt-royale (`#define tex <sampler>` no vertex, sampler só no
fragment), gameboy/authentic_gbc/xbr multipass (`validação naga`), smaa
(constructor num caso não coberto), helpers macro/forward-ref não resolvidos.
`mipmap` NÃO é causa de falha de nenhum preset — segue de baixa prioridade
(degrada silenciosamente).

**Downloader de shaders — FEITO** (`3d29717`): `shader_pack.rs` baixa
`libretro/slang-shaders` (~130 MB, streaming) pra `<dados>/shaders/`; botão
"Baixar pacote de shaders" na `ShaderLibrary` com toast de progresso.

**TRILHA DO COMPILADOR SLANG: FECHADA.**

**Decisão pendente**: (B) etapa 12 Vulkan HW, (C) etapa 11 Android,
(D) auditoria de perf do caminho do core. Ver backlog abaixo.

## Como atualizar

Ao concluir uma etapa:
1. Marque a linha correspondente como `done` nesta tabela
2. Se algo ficou pra trás/foi simplificado, anote em uma linha de nota
   logo abaixo da tabela (ex: "Etapa 04: Mega Bezel funcional, mas sem
   suporte a preset com sub-diretórios aninhados — ver issue X")
3. Se uma etapa não pode prosseguir por dependência externa (ex: aguarda
   decisão sua), marque `blocked` com o motivo

## Backlog (fora da ordem principal — não iniciar antes de fechar 06/08/09)

Renderização / filtros (independente da etapa 12):
- ~~**Integer scaling**~~ **feito (2026-09-17), com 2 correções no mesmo
  dia** — `domain::video` + `db::VideoConfigRepo` (linha única, mesmo
  padrão de `audio_config`) + comandos `get_video_config`/
  `update_video_config` + toggle em Config › Vídeo (`SettingsVideo.tsx`).
  Cálculo em `gpu.rs`: sem moldura, fator `floor(min(dw/nw, dh/nh))` (sem
  corte, pode sobrar letterbox); com moldura/bezel, fator
  `round(altura_da_moldura / altura_nativa)` e deixa a GPU cortar o excesso
  quando passar (sem `.clamp` no NDC).
  - **Correção 1** (testado com Batman Beyond/PS1): a largura usava
    `native_width × fator` (pixel quadrado); cores com PAR ≠ 1 (PS1, N64,
    Mega Drive…) ficavam mais largos que o vidro da moldura, cortando texto/
    HUD nas bordas esquerda/direita. Fix: largura = `altura × aspect_ratio`
    (já corrigido de PAR), genérico pra qualquer core — não precisa de
    tabela por plataforma.
  - **Correção 2**: o fator sempre arredondava pra CIMA (`ceil`) pra nunca
    sobrar barra preta; quando a conta caía perto do meio do caminho entre
    dois fatores (ex: 4.5), isso saltava um fator inteiro MAIOR que o
    necessário, cortando linhas inteiras de HUD perto da borda ("Developed
    by" sumia no boot do Batman Beyond). Trocado pra `round` (fator mais
    próximo, menor erro em pixels entre barra preta e corte).
  - **Ainda não é o resultado ideal** (confirmado com o usuário, ficou como
    está por ora): em molduras onde a proporção cai bem no meio do caminho
    entre dois fatores, a barra preta que sobra pode ficar maior do que o
    usuário gostaria (visto no mesmo teste — bordas pretas grossas em vez de
    quase preencher a moldura). Não redimensiona a janela do app nem a
    moldura (photo bezel), só o retângulo do jogo dentro dela — feature de
    resize de janela foi tentada e revertida
  a pedido do usuário (queria o jogo se ajustando à janela, não o inverso).
- ~~**Seleção de preset por pasta**~~ **feito (2026-09-02)** — comando
  `list_slangp_dir` (varre recursivo, agrupa por subpasta, teto 6000) +
  `<ShaderLibrary>` em Config › Vídeo e RomDetail: aponta pra `shaders_slang`
  (raiz no `localStorage`, o shader ativo continua persistido no DB via
  `set_shader`), filtro de texto, grupos colapsáveis. O "Carregar .slangp
  avulso…" continua pra arquivos fora da pasta. Não tocou `gpu.rs`.
- ~~**Compilador slang via glslang→SPIR-V**~~ **feito (2026-09-05, `98e8668`)**
  — substitui o `naga` glsl-in. Ver o bloco "Compilador slang (opção A)" acima.
- ~~**Feedback / OriginalHistory / LUT no `gpu.rs`**~~ **feito (2026-09-05,
  `33765a3`)** — ring de history + cópia de feedback + LUTs do `.slangp`.
  Falta só `mipmap_input`/`mipmap` de LUT (gerar a cadeia de mips).
- ~~**Validar contra presets reais**~~ **FEITO (2026-09-06)** — 2368/2554 =
  92,7%. `docs/shaders/working-presets.txt`. Ver o bloco "Validação de campo"
  acima.
- ~~**Downloader de pacote de shaders (opção B)**~~ **FEITO (`3d29717`)** —
  `shader_pack.rs`; botão na `ShaderLibrary`.
- ~~**Mipmaps**~~ **feito (2026-09-18)** — `mipmap_input` (passe) e `mipmap`
  (LUT) do `.slangp` agora geram a cadeia de verdade (antes só eram
  parseados, o executor amostrava sempre o nível 0 — passes de bloom/glow/
  halation do Mega Bezel/crt-royale ficavam "chapados"). Passe: em
  `ensure_target` (`gpu.rs`), o alvo do passe N aloca `mip_level_count` só
  quando o passe N+1 tem `mipmap_input` (mesma convenção do RetroArch —
  conferida no `shader_vulkan.c` deles, não de memória); `generate_mips`
  preenche os níveis 1..N via blit linear nível-a-nível a cada frame (wgpu
  não tem "generate mipmaps" embutido, ao contrário do `vkCmdBlitImage`),
  reusando o pipeline de blit da composição. LUT: cadeia gerada uma vez, na
  CPU (box downsample 2×2), no load do preset — não por frame. Validado com
  teste real de GPU (`gpu::tests::mipmap_input_generates_full_mip_chain_
  for_next_pass`): xadrez 8×8 no passe 0 + `textureLod` no nível mais alto
  no passe 1 — confirmado que FALHA sem o fix (xadrez cru vazando, LOD
  grudado no nível 0) e passa com ele (saída uniforme ~127, a média
  correta). `crates/shader-slang` não mudou (já parseava os dois campos).
- ~~**Long-tail de shaders (~7%)**~~ **feito (2026-09-19)** — 92,7% → 99,7%
  (+179 presets), zero regressão (diff contra o `working-presets.txt`
  anterior). 9 correções em `crates/shader-slang`, cada uma com teste
  unitário: macro de tipo/repasse escondendo o sampler (smaa), parâmetro
  sampler dentro de `#if` no meio da assinatura (smaa), macro multilinha
  usando o parâmetro sampler da função (crt-royale), apelido de sampler em
  cadeia e condicional (metacrt/crt-royale), guard de `#include` por estágio
  quando o `#pragma stage` está num arquivo incluído (crt-yah), `modf` via
  `trunc` (`MissingSpecialType` do naga), `return` final em função não-void
  (`ExpressionAlreadyInScope`), `flat` em varying inteiro (ntsc-blastem),
  variável local sombreando sampler global (crt-geom-deluxe). Famílias que
  estavam em 67–78% foram a 100%: anti-aliasing, crt, handheld,
  edge-smoothing, presets, ntsc, misc, border, pixel-art-scaling, vhs,
  reshade, nes_raw_palette. Ver `docs/shaders/README.md`.
- **FSR 1.0 / RCAS / CAS como preset de upscaling** — destravado pelo
  compilador; espacial (1 frame), diferente de DLSS/FSR2/XeSS temporais que
  **não servem** pra emulação (sem motion vectors/depth/jitter — o core só
  entrega o framebuffer pronto). Avaliado 2026-09-05.
- **HDR / tonemapping** — depois da validação de campo.

Cores com GPU:
- ~~**N64: app fecha ao carregar a 2ª ROM na mesma sessão**~~ **resolvido
  (2026-09-04)** — o core libretro passou a rodar num **processo filho
  descartável** (`reemu-core-host`, novo bin `crates/core-host-desktop`);
  `emu-session` mata e sobe um processo novo a cada `load` (nunca reusa,
  mesmo pro mesmo core), então a re-entrância do parallel_n64 deixa de
  importar (memória sempre parte limpa). IPC em `crates/core-ipc` (socket
  Unix `SOCK_SEQPACKET` + `SCM_RIGHTS` pro dma_buf/memfd do anel de frame —
  `gpu.rs` não mudou nada, o `GpuTextureHandle` de interop continua igual).
  API pública de `EmuSession` ficou a mesma; `emu-session/tests/session.rs`
  tem um teste novo (`each_load_spawns_a_fresh_process`) provando que o PID
  muda a cada troca. Ver memória `n64-reload-crash` (histórico da
  investigação) e o cabeçalho de `emu-session/src/session.rs`.
- ~~**GL HW render (etapa 02 passo 4)**~~ **feito (2026-09-02)** — `gl_context.rs`
  + `dmabuf.rs`: contexto EGL offscreen + FBO + os 4 callbacks. Frame por
  readback (default) ou interop dma_buf (`REEMU_GL_INTEROP=1`). Mario 64 roda.
  Falta: validar o interop em hw, trocar `glFinish` por semáforo cross-API,
  tirar o gate; `.7z` no scan; GLES-only sem core pra testar.
- **Etapa 12 (Vulkan HW)** — `blocked`, ver doc 12. Só depois do GL estável +
  lista de cores-alvo definida. NÃO temporal upscaling (DLSS/FSR2/XeSS não
  servem — sem motion vectors na emulação).

Metadata (etapa 09 fechada no MVP):
- Multi-provider (IGDB / TheGamesDB) + cascata; rate-limit por provider;
  match por MD5 além de CRC; badge de "N pendências" no rail.

Scan de ROMs / identificação de sistema (`library-scan`, 2026-09-04):
- ~~Sistemas de disco (PS1/PS2/Saturn/Dreamcast/PSP/Sega CD/PC-FX/3DO) todos
  caindo no balde genérico `"disc"`~~ **resolvido** — `system_from_folder_name`
  (movido de `decoration.rs` pra `systems.rs`, agora a tabela canônica única)
  desambigua pela pasta ancestral (`<roms>/psx/*.iso` → `system_id "psx"`)
  quando a extensão é ambígua (`AMBIGUOUS_DISC_EXTS`); sem pasta reconhecida,
  continua caindo em `"disc"` (fallback preservado).
- ~~Arcade (MAME/FBNeo) invisível no scan e travava no load~~ **resolvido** —
  `.zip` numa pasta reconhecida como arcade (`arcade`/`mame`/`fbneo`/`fba`/
  `neogeo`/`cps1-3`) vira `system_id "arcade"`, hash do **arquivo inteiro**
  (não tem "a ROM" dentro, só chip dumps avulsos); `core-loader-desktop::
  loader::open_core` não trava mais quando `extract_rom` não acha nada pra
  extrair — cai pro caminho do `.zip` original (o que `need_fullpath=true`
  do fbneo/mame espera).
- ~~Cores do catálogo pra sistemas que o scan não reconhecia~~ **feito
  (2026-09-19)** — o app baixava core pra Nintendo DS, SG-1000,
  SuperGrafx, Atari 5200/8-bit/Jaguar, Pokémon Mini, Supervision, MSX,
  Vectrex, Odyssey², C64, Amiga, ZX Spectrum e Amstrad CPC, mas as ROMs
  desses sistemas ficavam invisíveis. Os 15 entraram em `systems.rs`
  (extensão exclusiva + nomes de pasta + pasta de capa), com extensões
  tiradas do `.info` oficial de cada core (`libretro-core-info`) e pastas
  de capa conferidas nos repos do `libretro-thumbnails`. Extensões
  genéricas desses cores (`.bin`/`.rom`/`.dsk`/`.tap`/`.cas`) só contam
  dentro da pasta do sistema (`folder_only_exts` + ramo novo em
  `scan.rs`) — fora dela continuam ignoradas. `.sgx` saiu de `pcengine`
  pra `supergrafx`. `ROM_EXTS` do `core-loader-desktop::archive` estava
  dessincronizado (faltavam `a78`/`vb`/`col`/`int`: esses sistemas
  zipados eram catalogados mas não extraídos no load) — sincronizado.
  **Não feito**: id do ScreenScraper dos 15 (a lista oficial exige
  credencial de dev, que o app não tem — ficam só com capa do libretro,
  como PS1/Saturn); BIOS desses sistemas (Amiga Kickstart, Atari 5200,
  MSX, firmware do DS) em `domain::bios`; DOS e ScummVM (jogos são
  pastas/`.zip` sem extensão própria — precisam de outro tratamento).
- Novos sistemas cobertos (extensão ou pasta): `vb`, `atari7800`, `coleco`,
  `intellivision`, `ps2`, `pcenginecd`, `pcfx`. Boxart (`thumbnails.libretro.
  com`) coberto pros de disco+os cartuchos novos (conferido contra o org
  `libretro-thumbnails` no GitHub); `arcade` fica sem (MAME/FBNeo são sets
  separados lá, sem 1 pasta única).
- ~~Suporte a `.7z` no scan~~ **feito (2026-09-17)** — `sevenz-rust2`
  (fork mantido do `sevenz-rust`, puro Rust — sem libarchive/7z nativo,
  compila limpo no CI Windows+Linux). `library-scan::archive` generalizado
  (`is_supported_archive`/`peek_archive`/`read_archive_entry`, dispatch por
  extensão) e `core-loader-desktop::archive` idem (`is_archive`/
  `extract_rom`), mesmo tratamento de set de arcade sem entrada de cartucho
  reconhecível (`NotFound` → cai pro caminho do arquivo original). Testado
  de ponta a ponta com fixtures `.7z` reais (`ArchiveWriter`, feature
  `compress` só em dev-dependencies) — não só compila: scan cataloga
  hash/sistema certo, `extract_rom` extrai bytes certos, fallback de arcade
  funciona. `default-features = false` no build de produção (sem aes256/
  bzip2/ppmd — não usados por sets de ROM comuns).
- ~~UI pra corrigir sistema errado na mão~~ **já existia, nota corrigida
  (2026-09-17)** — a anotação anterior estava desatualizada. `set_metadata`
  (`domain::library::RomRepository`) já suporta trocar `system_id`; comando
  Tauri `set_rom_metadata` já registrado; `RomDetail.tsx` já tem o botão
  "Editar nome e plataforma" (ícone de lápis na hero) abrindo um diálogo
  com `<Select>` de todas as plataformas (`knownPlatforms()` em
  `lib/platform.ts`), hint explícito ("Corrige ROMs que o scan não
  identificou, ficam em 'Disco'"). Nada a fazer aqui.

BIOS / arquivos de sistema (2026-09-04 — feature nova, não existia nada antes):
- `domain::bios` — tabela pura (`system_id` → arquivo(s) esperado(s),
  subpasta, MD5, obrigatório?), conferida contra `docs.libretro.com/library/
  <core>/` (Beetle PSX, Kronos, Flycast, FBNeo), não de memória. Cobre
  `psx`/`saturn`/`dreamcast`/`arcade`/`segacd`/`pcenginecd`/`pcfx`.
- `apps/desktop/src-tauri/src/bios.rs` — `check_all` (presença + MD5 contra
  `<dados>/system`), `import_bios_file` (copia + renomeia pro nome
  canônico), `remove_bios_file`. **Nunca baixa nada** — BIOS é copyright da
  fabricante.
- Comandos `list_bios_status`/`import_bios_file`/`remove_bios_file`; aba
  nova **Configurações › BIOS** (`SettingsBios.tsx`, mesmo estilo de
  `SettingsCores`); `RomDetail` avisa (toast, não bloqueia) se o sistema da
  ROM tem um arquivo `required: true` faltando antes de navegar pro jogo.
- ~~Cobertura só dos 4 sistemas mais comuns~~ **Sega CD, PC Engine CD e
  PC-FX adicionados (2026-09-19)**, conferidos em `docs.libretro.com`
  (Genesis Plus GX, PicoDrive, Beetle PCE Fast, Beetle PC-FX) e nas strings
  dos `.so` instalados. `BiosFile::md5` virou lista de MD5s aceitos: o
  `bios_CD_U.bin` tem dois documentados (GPGX e PicoDrive citam revisões
  diferentes), e um MD5 só marcaria uma BIOS boa como errada. Obrigatórios:
  `syscard3.pce` (PCE CD) e `pcfx.rom`. As 3 BIOS de Sega CD ficaram
  opcionais (cada uma só vale pros jogos da sua região, e ninguém tem as
  3) — por isso o `RomDetail` não avisa de Sega CD; avisar certo exigiria
  saber a região da ROM.
- PSP **não** entra em `domain::bios`: o PPSSPP não usa BIOS, e sim a pasta
  `assets` do projeto PPSSPP (GPL) em `<system>/PPSSPP/` (fontes, telas de
  memory card, configurações por jogo). Como é GPL, dá pra baixar como os
  shaders (`shader_pack.rs`) — **todo**, se os jogos de PSP mostrarem
  problema sem ela.

Áudio (etapa 06):
- ~~Validação de sessão longa~~ — N64 ~1min sem underrun (2026-09-04). Restam 2
  hitches isolados/sessão (~30-55ms) que o buffer de 250ms quase absorve.
- Resampler linear → `rubato` se a qualidade não bastar.
- `SET_SYSTEM_AV_INFO` runtime propaga só timing; a geometry nova (aspect) ainda
  não — ver "Correção de vídeo" abaixo.

Correção de vídeo (cores software):
- ~~`RETRO_ENVIRONMENT_SET_ROTATION`~~ — **feito 2026-08-31**: `ffi_state.rs`
  captura o valor, `FrameMetadata.rotation_degrees`, `domain::rotate_rgba`
  aplica na CPU no `poll_frame` (ambos os caminhos), o `<canvas>` acompanha a
  AR (declarada quando a orientação bate, dos pixels quando veio rotacionado).
  Falta: validar com um jogo vertical real (FBNeo). Direção assumida =
  anti-horário (libretro.h); flipar se sair espelhado.
- **`SET_GEOMETRY` / `SET_SYSTEM_AV_INFO` em runtime** — `aspect_ratio` vem do
  `av_info` do load; se o core muda a proporção no meio do jogo não pega
  (resolução em si já pega, é per-frame). Baixa prioridade pros cores atuais.

Infra:
- ~~`packages/ui`, `packages/shared` — ainda sem `package.json`~~
  **adiado pra Etapa 11 (2026-09-19, decisão do usuário)** — não existia
  nem a pasta. Criar agora seria reorganizar código sem um 2º consumidor.
  Removidos do `package.json` raiz os scripts `dev:mobile`/`build:ui`, que
  apontavam pra pacotes inexistentes (`pnpm --filter` sem match não roda
  nada). Pro Android, esta máquina tem só um SDK parcial (platform 37,
  build-tools 36): faltam NDK, JDK 17, `cmdline-tools` e os targets Rust
  `*-linux-android*`.
- `apps/mobile` / `packages/app-mobile` (etapa 11 Android) — só depois do
  desktop ponta a ponta (decisão do usuário 2026-08-30: deixar pra depois).
- Windows/macOS — **bug de build Windows corrigido (2026-09-16, `019cb06`)**:
  os 8 crates internos (`domain`/`db`/`emu-session`/`video-surface`/
  `audio-desktop`/`library-scan`/`input-desktop`/`shader-slang`) estavam
  presos dentro de `[target.'cfg(target_os = "linux")'.dependencies]` em
  `apps/desktop/src-tauri/Cargo.toml` — no Windows nenhum linkava (221 erros
  "unresolved crate"). Movidos pra `[dependencies]`; só `wayland-client`
  continua linux-only.
- ~~`core-loader-desktop/build.rs` quebrava `cargo tauri dev` inteiro no
  Windows~~ **feito (2026-09-18)** — 1º teste real numa máquina Windows do
  usuário: `LINK : fatal error LNK1561: pontos de entrada devem ser
  definidos` ao compilar `fixtures/testcore.c` (o core-fake em C usado nos
  testes deste crate, mas o `build.rs` roda pra QUALQUER build, não só
  teste). Causa: o `build.rs` usava flags estilo GCC (`-shared`, `-o`)
  incondicionalmente por `target_os`; no toolchain padrão do rustup pra
  Windows (`*-pc-windows-msvc`) o compilador é `cl.exe`/`link.exe`, que não
  reconhece essas flags — cai no padrão de EXE comum sem `/DLL`, e como
  `testcore.c` não tem `main()`, o linker recusa por falta de entry point.
  Fix: detecta o compilador de verdade via `cc::Tool::is_like_msvc()` (não
  só o SO-alvo — cobre também `*-pc-windows-gnu`/MinGW, que continua
  precisando das flags GCC) e usa `/LD` + `/Fe:<saída>` no MSVC. Validado no
  Linux (não regrediu, mesmo branch de antes) — o usuário confirmou no
  Windows: o LNK1561 sumiu e o build avançou até o próximo erro (abaixo).
- ~~`core-ipc`/`core-loader-desktop` não compilavam no Windows~~ **feito
  (2026-09-19)** — 2º teste real no Windows: 16 erros `E0432`/`E0433`, todos
  por uso de `std::os::fd`/`rustix::{net,fs,mm,io,stdio}` sem nenhum
  `#[cfg(unix)]`. Não era só o build: o `core-ipc` (socketpair `SEQPACKET` +
  `SCM_RIGHTS` + `memfd`) é o canal de TODO carregamento de jogo, então foi
  portado de verdade, mantendo o processo filho isolado por jogo (evita o
  bug de reload do N64):
  - `core-ipc/src/transport_win.rs`: dois pipes nomeados unidirecionais em
    modo byte + framing (`u32` LE + bincode). Dois e não um duplex porque,
    num handle síncrono, o `ReadFile` bloqueado da thread leitora trava o
    `WriteFile` de outra thread no MESMO handle (deadlock). Os handles vão
    pro filho por herança (`SetHandleInformation` + `bInheritHandles=TRUE`,
    que o `std::process::Command` já usa por padrão — conferido na fonte do
    `std`), serializados no `--fd` como `<rd>:<wr>:<nome>` (`ChannelArg`).
  - `core-ipc/src/shm_ring_win.rs`: anel de frame em memória compartilhada
    NOMEADA (`CreateFileMappingW`, nome derivado do nome do canal) no lugar
    do memfd via `SCM_RIGHTS`, que não existe em pipe nomeado.
  - interop dma_buf/GBM (`dmabuf.rs`, parte de `gl_context.rs`, braço
    `HardwareTexture` do core-host) só em `#[cfg(unix)]`; no Windows o GL
    sempre cai no readback. `silence_core_stdout`/`with_core_stdout_silenced`
    ganharam versão Windows (`SetStdHandle` + `NUL`). `rustix` virou
    dependência só de Unix nos 4 crates.
  Validado: `cargo check --target x86_64-pc-windows-gnu` limpo nos 4 crates
  (com um stub falso de `x86_64-w64-mingw32-gcc` só pro `build.rs` do
  testcore passar — sem link de verdade); Linux clippy `-D warnings` limpo e
  testes passando (o transporte Unix não mudou). **Não validado**: nada disso
  rodou num Windows de verdade ainda (os testes de `transport_win.rs` só
  compilam aqui) — próximo passo é o usuário rodar `cargo tauri dev` +
  `cargo test -p core-ipc` no Windows. **Atualização (2026-09-19)**: o
  usuário rodou `cargo test -p core-ipc` no Windows — os 5 testes do
  transporte passaram (incluindo o de deadlock recv/send).
- ~~`cargo tauri dev` exigia um build RELEASE do core-host~~ **feito
  (2026-09-19)** — 3º erro no Windows: `resource path
  ..\..\..\target\release\reemu-core-host.exe doesn't exist`. O `build.rs`
  do Tauri valida `bundle.resources` até no dev, e os
  `tauri.<os>.conf.json` são mesclados automaticamente. Latente no Linux
  também (só funcionava porque já havia um release antigo em `target/`).
  Fix: renomeados pra `tauri.bundle.{linux,windows}.json` (não
  auto-mesclados), passados via `--config` só no `cargo tauri build` do
  `release.yml`. Novo `scripts/dev.ps1` (equivalente do `dev.sh`: builda o
  core-host debug antes do `cargo tauri dev`).
- `emu-session/tests/session.rs::pause_freezes_emulation_then_resume` é
  intermitente sob carga (visto 2×, rodando a suíte de vários crates em
  paralelo; passa isolado): um `FrameReady` que já estava no canal chega
  depois do round-trip do `SetPaused(true)` e avança o `frame_seq`. Corrida
  pré-existente do teste/protocolo, não da porta Windows.
- Windows — **ainda falta**: ninguém terminou de compilar/rodar de fato
  numa máquina Windows real ponta a ponta (o teste acima já pegou 1 bug
  real) — os paths do buildbot de cores, o `video.rs` (`#[cfg(not(linux))]`,
  ver risco conhecido da superfície nativa) e o bundle continuam não
  verificados na prática.
- ~~`cargo tauri dev` direto não recompilava o `reemu-core-host`~~ **feito
  (2026-09-24)** — o core-host (`crates/core-host-desktop`) NÃO é dependência
  de `apps/desktop/src-tauri/Cargo.toml`, e só o `scripts/dev.sh` o
  compilava; rodando `cargo tauri dev` direto o binário ficava
  desatualizado/ausente (incidentes 2026-09-11 e 2026-09-16). Agora o
  `beforeDevCommand` do `tauri.conf.json` faz `cargo build -p
  core-host-desktop && pnpm --filter app-desktop dev`, então qualquer forma
  de subir o app recompila (validado: `touch` no core-host → `cargo tauri
  dev` recompilou antes do Vite). O `release.yml` continua buildando o
  core-host release explicitamente (o `beforeBuildCommand` não mudou).
- **`cargo fmt --check` falhava em 20 arquivos** (2026-09-24) — código
  commitado sem formatar quebrava o 1º passo do job `rust` do CI. Corrigido
  com `cargo fmt --all`. `STEP_BY_STEP.md` reescrito (era do scaffold): deps
  de sistema iguais às do CI (incl. `libudev-dev`/`libasound2-dev`), fluxo
  dev atual, checagem pré-commit e build de release.
- Frontend — responsividade revisada de ponta a ponta (2026-09-16, commits
  `36d469a`..`208a3bd`): elementos de tamanho fixo do Fluent trocados por
  `clamp()` (topbar, avatar, cards, setas do carrossel), padding lateral das
  páginas passou a derivar da largura real da rail via CSS var (alinhamento
  consistente em qualquer resolução, não só acima de 1600px), cards da
  grade/prateleira agora esticam dinamicamente até a borda (`auto-fit` +
  largura calculada em JS). Hero do RomDetail redesenhado no modelo "página
  de produto de loja" (ícone+título+ações no topo, banner de fundo colado no
  topo/sangrando a largura toda, tabs sobrepondo a base do hero).
- **`core_host_path()` — 2 bugs de empacotamento corrigidos (2026-09-17)**,
  achados ao montar o pipeline de release abaixo (não empacotados ainda, sem
  release publicada até agora — só rodava via `scripts/dev.sh`/`cargo tauri
  dev`, que sempre caem no branch "irmão do executável"):
  1. Windows nunca procurava `reemu-core-host.exe` (faltava a extensão).
  2. Linux `.deb`/AppImage: o `resource_dir` do Tauri (onde `bundle.resources`
     copia o binário) NÃO é `/usr/lib/<nome-do-executável>` como a doc do
     `PathResolver` sugere genericamente — é `/usr/lib/<productName>`
     (`ReEmu`, de `tauri.conf.json`). Confirmado empacotando um `.deb`/
     `.AppImage` reais localmente e inspecionando o conteúdo (`dpkg-deb -c`,
     `--appimage-extract`) antes de escrever o fix — a suposição inicial
     (nome do binário) teria saído quebrada em produção.
- **CI/CD de release (2026-09-17)** — pipeline nos moldes do Flycast: tag
  `v*` → `.github/workflows/release.yml` builda Linux (`.deb`+`.AppImage`) e
  Windows (`.msi`+`.exe` NSIS) em matrix, builda `reemu-core-host` ANTES do
  `cargo tauri build` (não é dependência do crate principal, ver nota acima)
  e sobe os artefatos como Release **draft** no GitHub (`softprops/
  action-gh-release@v2` — revisar e publicar manual). `tauri.linux.conf.json`
  / `tauri.windows.conf.json` (hoje `tauri.bundle.<os>.json`, ver entrada de 2026-09-19; eram auto-mergeados pelo Tauri por nome de
  arquivo) declaram `bundle.resources` apontando pro `reemu-core-host[.exe]`
  de `target/release/`. Só dispara em tag (não em todo push/merge — decisão
  do usuário). Validado com uma build de release real local (não só CI):
  `cargo build --release -p core-host-desktop` + `cargo tauri build`
  produziram `.deb`/`.rpm`/`.AppImage` com o `reemu-core-host` no lugar
  certo (`dpkg-deb -c` confirmou o path, ver bug 2 acima). **Falta**: badge +
  seção "Downloads" no README apontando pra Releases; nunca rodou de fato no
  GitHub Actions (sem runner Windows pra testar aqui).
- Desempenho do caminho do core (auditado 2026-09-02 — os itens fáceis já
  feitos: `rotate_rgba` sem cópia no no-op, flush da `.srm` off-thread, spin
  com menos leitura de relógio). Ainda no radar, por ordem de impacto:
  * ~~**Cópias de frame por frame**~~ **2 das ~4-5 cópias eliminadas
    (2026-09-18)**: (1) `gpu.rs::process()` — o readback (`unpad_rows`)
    alocava um `Vec` novo por frame só pra `pack_frame` copiar de novo em
    cima; agora `process()` escreve num buffer persistente do
    `FrameProcessor` (`readback_scratch`, reusado — só redimensiona se o
    tamanho mudar) e devolve `&[u8]` emprestado em vez de `Vec<u8>` dono, um
    `alloc+copy` a menos por frame no caminho GPU (o dominante — roda
    sempre que há GPU disponível, que é quase sempre). (2) JS
    (`PlayScreen.tsx`) — trocado `buf.slice(8, 8+need)` (copia o
    `ArrayBuffer` inteiro) por `new Uint8ClampedArray(buf, 8, need)` (view
    sobre o mesmo buffer, sem cópia; `Uint8ClampedArray` não tem restrição
    de alinhamento, o offset de 8 é seguro). **Ainda no radar**: FFI aloca o
    buffer nativo do core, `to_rgba8` aloca o RGBA, `pack_frame` ainda aloca
    (prepend do header de 8 bytes) — esses continuam um `alloc+copy` cada.
  * `latest_frame: Mutex<Option<Frame>>` → `triple_buffer`/`ArcSwap` (lock-free).
  * `push_samples` aloca `Vec<[f32;2]>` por frame — resample direto do `&[i16]`.
  * `drain_audio` = `mem::take` → `Vec` novo por frame (pequeno); reservar.
  * Spin de pacing ainda queima ~0,5ms de CPU/frame (aceitável em multi-core;
    ruim em laptop/bateria) — considerar `spin_sleep` ou janela menor.
  * Rebase do `next_deadline` só a >4 frames atrás → core lento roda flat-out
    (0 sleep, 100% CPU) por até 66ms antes de desistir; `* 2` seria menos pico.
  * Sem prioridade de thread no `emu-core-loop` — sob carga o scheduler pode
    não dar time-slice suficiente (RetroArch às vezes usa nice/SCHED_FIFO).
- Canvas WebGL (`texImage2D`) em vez de `putImageData` (CPU).
- ~~Dois controles idênticos colidem na porta (mesmo GUID SDL)~~ **feito
  (2026-09-18)** — `GamepadPoller` (`input-desktop::gamepad`) indexava todo
  o estado por conexão (`ports`/`down`/`stick`/`rstick`/`hat`) pelo `uuid`
  (GUID do SDL_GameControllerDB), que é por MODELO — duas unidades
  idênticas (mesmo GUID) colidiam na mesma entrada do mapa: só uma porta
  era atribuída pras duas, e os botões de uma se misturavam no estado da
  outra. Trocado pra `gilrs::GamepadId` (identidade da CONEXÃO física,
  distinta mesmo entre unidades idênticas — confirmado `Copy+Eq+Hash` na
  doc do gilrs 0.11). GUID continua sendo usado só onde é inerentemente por
  modelo: atribuição fixa de porta salva pelo usuário e remapeamento de
  botão (`device_port_assignment`/`controller_mappings`) — duas unidades
  idênticas ainda competem pelo mesmo *override salvo*, mas isso é limite
  do GUID do SDL não ter número de série (RetroArch tem a mesma limitação).
  **Sem teste automatizado**: `GamepadId` não tem construtor público (só
  nasce de hardware real conectado via `Gilrs`), não dá pra forjar duas
  conexões num teste unitário — validado por leitura do código + os 18
  testes existentes do crate continuam passando (sem regressão); validação
  com hardware real (dois controles idênticos) fica pra quem tiver o par.
  (~~eixo analógico → RetroPad~~ feito 2026-09-04: `RETRO_DEVICE_ANALOG`.)
- `GET_INPUT_BITMASKS` não anunciado — cores caem no query por id (ok, mas
  perde a otimização).
- ~~`docs/ai-context/01,02,05,06,07,08,09.md` com "Estado atual"
  desatualizado~~ **feito (2026-09-19)** — seções de 01 e 05–09 reescritas
  conferindo contra o código (02 já estava em dia). Os "Falta" que
  sobraram estão no fim de cada seção.
- `SaveStateMetadata.play_time_at_save` sempre `None` (sem tracking de tempo
  de jogo).

## Notas de progresso

- **2026-12-24: ícone de Emuladores**: o console de pé (`XboxConsole`, Series X) parecia uma caixa
  alta na grade de Jogos e emuladores; passou para o console deitado (`XboxOneConsole`, Fluent
  System Icons). Continua a metáfora literal de console sem repetir o controle de Controles e do
  grupo. O contador de plataformas de Minha rede segue com o `XboxConsole`.

- **2026-12-24: Configurações embaixo na barra lateral**, entre o sino e a energia, como o item
  de Configurações do NavigationView do Windows (o último do painel; Microsoft Learn,
  "Navigation view"). Ordem: perfil · Início · Biblioteca │ Minha rede · Radar · Mensagens ·
  Notificações · Configurações │ Energia (`AppShell.tsx`, `renderRailItem`).

- **2026-12-24: Configurações em 6 grupos** (§9 do levantamento), no modelo do Xbox com nomes do
  Windows 11: Conta (Perfil, Sincronização, Conquistas), Personalização (a antiga Aparência),
  Acessibilidade, Dispositivos e conexões (Controles, Atalhos, Áudio, TV e Transmissão, Jogo
  online), Jogos e emuladores (Biblioteca, Informações dos jogos, Jogos do PC, Emuladores,
  Decorações) e Sistema. `SETTINGS_GROUPS` em `layouts/settingsSections.tsx`; grades em
  `/settings/conta`, `/dispositivos` e `/jogos`; o caminho do topo mostra o grupo (some nos
  caminhos com mais de 4 níveis). As rotas das categorias não mudaram, exceto Decorações, que
  subiu de Emuladores para o grupo (`/settings/decoracoes`, com redirecionamento dos endereços
  antigos e dos avisos de pacotes). Nomes: "Gerenciar biblioteca" → Biblioteca, "Metadados" →
  Informações dos jogos, "Aparência" → Personalização. Fontes: "Exploring Windows Settings"
  (Microsoft Support) e os caminhos das páginas de suporte do Xbox.

- **2026-12-24: ícones e grupos comparados com o Windows 11 e o Xbox** (§9 do levantamento).
  Emuladores com o console (`XboxConsole`), Núcleos com a peça de quebra-cabeça (complementos) e
  BIOS com o chip; antes Emuladores e Núcleos repetiam o chip. Acessibilidade com os grupos do
  Windows 11: Visão (tamanho, alto contraste, reduzir movimento) e Interação (voltar ao início).
  Fontes: Fluent 2 Iconography, "Exploring Windows Settings" e "Understand and explore Windows
  Settings" (Microsoft Support). Os ícones do console Xbox não têm documentação pública.

- **2026-12-24: categoria Acessibilidade nas Configurações** (`/settings/acessibilidade`,
  `SettingsAccessibility.tsx`). Visão: tamanho da interface (XAG 101) e alto contraste (XAG
  102; liga o tema `alto-contraste` e, ao desligar, devolve o tema de antes,
  `lib/highContrast.ts`). Movimento: reduzir movimento (XAG 117). Navegação: voltar ao início
  nas listas (XAG 112, `reemu.navLoop`). Tamanho e movimento saíram de Sistema › Opções.
  Fontes: Xbox Accessibility Guidelines 101, 102, 112 e 117 (Microsoft Learn). Falta:
  oferecer no onboarding, repetição do direcional (backend) e texto até 200%.

- **2026-12-24: `pnpm audit` no CI.** Job `npm (pnpm audit)` com `--audit-level high`, contra o
  `pnpm-lock.yaml` do workspace (app e site), sem instalar nada. Fonte: `pnpm audit --help`
  do pnpm 12.26 e <https://pnpm.io/cli/audit>. Na data, nenhum aviso.

- **2026-12-24: título do card de jogo em uma linha** (pedido do dono do projeto). Com e sem
  capa (`titleText` em `styles/xbox.ts`, antes 2 linhas; `noArtTitle` em `GameCard.tsx`,
  antes 3), com reticências; o nome inteiro segue no `aria-label` do card.

- **2026-12-24: 6 cards por fileira na base de 1280×720** (decisão do dono do projeto).
  `CARD_W` passou a sair da conta com `BASE_W` (168 epx; a prateleira estica os 6 até
  ~170). Antes a conta usava 1366, e na base atual só cabiam 5 cards de ~208. Medido no
  Vite de teste: 6 cards de 169,7 epx em 1280×720 e 4 de 194,5 em janela de 1000×700
  (reorganiza, não encolhe); em 4K 16:9 o zoom é 3 e continuam 6.

- **2026-12-24: levantamento do projeto e itens rápidos** ([`docs/design/levantamento-2026-12.md`](design/levantamento-2026-12.md)).
  - Memória de foco por fileira (`data-nav-group` nas prateleiras): ao voltar
    para uma fileira, o foco cai no item de onde saiu, se ele ainda estiver na
    tela; o item é guardado ao sair, venha o foco do controle, do mouse ou do
    teclado. Fonte: WinUI, foco por teclado e navegação XY ("last known value";
    a navegação XY considera o elemento focado antes).
  - Volta ao início nas listas lineares (menus, `listbox`, `data-nav-loop`), só
    no eixo da lista; grades não dão a volta. Fonte: Xbox Accessibility
    Guideline 112. Desliga com `reemu.navLoop = off`; o interruptor entra com a
    categoria Acessibilidade.
  - Só o idioma ativo no pacote: pt-BR embutido, en e es por `import()` num
    backend do i18next (`callbackApi`, `partialBundledLanguages`); o 1º render
    espera o `i18nReady`. Fontes: i18next, opções de configuração e criação de
    plugins. Pacote inicial de 1.921 kB para 1.640 kB (gzip 571 → 476 kB).
  - `sandbox="allow-scripts allow-same-origin allow-presentation"` nos players
    do YouTube e da Twitch (`lib/embed.ts`). Fontes: HTML Living Standard e MDN
    (atributo `sandbox`); o aviso sobre `allow-scripts` + `allow-same-origin`
    vale para conteúdo da mesma origem, e os players são de outra. A
    documentação do YouTube e da Twitch não fala de `sandbox`: os dois players
    carregaram iguais no Chromium (não verificado no WebView2 dentro do app).
  - Limite de tamanho do JavaScript carregado ao abrir (`scripts/bundle-budget.mjs`,
    passo "bundle budget" do CI): 1.750 kB e 520 kB gzip. O
    `build.chunkSizeWarningLimit` do Vite só avisa e mede cada arquivo sem
    compressão.
  - `cargo audit` sem `--ignore`: o lock já tem `libsqlite3-sys` 0.40
    (corrige o RUSTSEC-2026-0459) e não tem mais o `rsa` (RUSTSEC-2023-0071).
  - Documentos e comentários com a base de 1280×720. Achado: `CARD_W` ainda
    sai da conta com 1366 (5 cards por fileira na base atual); fica no `TASKS.md`.
  - Dependências só verificadas, sem atualizar (§8 do levantamento).

- **2026-12-20: Conquistas no card geral, Em destaque com o último artigo, buscas iguais, plataformas em grade no modal de shaders, Decorações em Emuladores e botão de mensagem em Minha rede**.
  - Conquistas segue o card geral de BIOS e Núcleos (`paneFixed`,
    `useSettingsCatalogStyles`, `listFocusRoom`), com `data-local-search`
    nas duas buscas.
  - Em destaque (início): o card de artigos mostra a capa e o título do
    último artigo publicado (mesma consulta e cache da página Artigos) e
    leva para `/artigos`. Os cards não perdem o raio no foco: o `index.css`
    abre o `overflow` e usa o `::before` dos botões em foco, então a imagem
    herda o raio e o degradê virou um `span` filho. O ícone de Artigos saiu
    da barra lateral (`nav.articles` removida nos três idiomas).
  - Buscas dentro das telas com o foco de BIOS/Núcleos (só o sublinhado do
    Fluent, `reemu-no-ring reemu-list-search`): Minha rede, Artigos, Radar,
    Rankings, Jogos de PC, Plano de fundo da comunidade, "Qual ROM",
    conquistas do jogo e escolha de jogo. A busca do topo não muda.
  - Modal "Onde aplicar o shader": "Plataformas" abre o card em grade do
    filtro de plataforma da Biblioteca, sem a contagem
    (`MultiSelectBlock grid`, estilos `usePlatformGridStyles` exportados do
    `PlatformPicker`). O card fica abaixo do campo com `pinned` e 24 px de
    respiro (`overflowBoundaryPadding`), conforme os tipos do
    `@fluentui/react-positioning` instalado. Saiu o botão "Usar o padrão"
    (o cartão "Padrão" da lista faz o mesmo). O modal abre com o foco no
    próprio painel, sem anel no 1º campo: o Fluent Dialog foca o 1º focável
    (`useFocusFirstElement`, @fluentui/react-dialog 9.18) e o painel
    `tabIndex=-1` recebe o foco um quadro depois, como o padrão de diálogo
    modal do WAI-ARIA APG prevê; a classe `reemu-quiet-focus` entra nas
    exceções do brilho do `index.css` (o `position: relative` tirava o
    diálogo do `fixed`).
  - Decorações (shaders e molduras) saiu de Aparência para Emuladores:
    `/settings/emuladores/decoracoes`, com os endereços antigos
    redirecionando (avisos guardados no sino continuam abrindo). Descrições
    das categorias e do card atualizadas; a proporção fica em Sistema ›
    Opções, então o card diz só "Shaders e molduras".
  - Minha rede: o botão de mensagem tem a altura do cartão ao lado e a
    largura igual (`aspect-ratio: 1`), fundo `Surface2`, e 8 px entre os dois
    para o anel de foco (6 px para fora) não passar por baixo do vizinho.
- **2026-12-20: Configurações › Shaders — modal "Aplicar", várias plataformas, prévia opaca e presets de domínio público embutidos**.
  - "Aplicar" na barra da prévia, depois de "Shader ligado", abre um modal
    centralizado com "Aplicar em" e "Plataformas" (escolha múltipla: o
    shader escolhido vale para todas as marcadas; com mais de uma, os
    ajustes ficam fora porque são por plataforma). A imagem ocupa a largura
    da coluna. Modal segundo o Dialog do Fluent 2 (título e ações curtas);
    lista de escolha múltipla com `persistOnItemClick` do `Menu`
    (@fluentui/react-menu 9.25).
  - Prévia preta: presets cujo último passe não escreve o alfa
    (`crt-geom-mini`, `anamorphic`, 79 do pacote, medidos) saíam como PNG
    transparente. `render_still` agora entrega a imagem opaca, como o passe
    final para a tela já fazia. O `spec/SHADER_SPEC.md` do slang-shaders não
    fala do alfa do backbuffer: **não verificado em documento**.
  - Sete presets de domínio público copiados do slang-shaders e embutidos
    (sem o pacote): `sharp-bilinear`, `sharp-shimmerless`, `crt-lottes` e a
    cor de tela de GBA, GBC, DS e PSP. Plano para melhorar `plain`, `crt`,
    `lcd` e CAS aprendendo com o pacote em
    [`docs/ai-context/29-shaders-nativos.md`](ai-context/29-shaders-nativos.md#6-aprender-com-o-pacote-slang-shaders-2026-12-20).
  - Varredura da prévia (`field_preview_black_presets`, 2.037 presets sem o
    Mega Bezel): 239 presets não geram imagem por três causas do leitor
    (comentário lido como sampler, nome de sampler por `#define` e textura
    `.jpg`); a correção fica para o próximo passo. O
    `MBZ__0__SMOOTH-ADV-GLASS__GDV-NTSC` derrubou a GPU.
- **2026-12-20: Minha rede e Artigos do Alvanista no card geral de BIOS e Núcleos**.
  O card fixo saiu do `SettingsLayout` para o `pagePanel` (`paneFixed`): 24 px
  nos quatro lados, cabeçalho parado e só a lista rolando
  (`useSettingsCatalogStyles`), 12 px entre filtros e lista e a rolagem
  terminando 24 px antes da borda. Como os cartões recebem foco inteiros, a
  lista ganha 6 px com margem negativa (`listFocusRoom`) para o anel não ser
  cortado; com o player de podcast, `listWithPlayer`. Em Artigos: 20 px entre
  os cards (`CARD_GAP`, o da biblioteca de jogos), capa com o raio do card
  (no foco o `index.css` abre o `overflow` do botão e os cantos ficavam
  retos) e o total de publicações embaixo do card, sem ícone.
- **2026-12-20: Leitor de presets de shader — comentários, `#define`, JPEG e memória**.
  Das três causas de prévia sem imagem: comentário lido como sampler e nome
  de sampler por `#define` corrigidos em `crates/shader-slang`; LUT `.jpg`
  lido com `zune-jpeg` 0.5.17 (docs.rs). A varredura achou outro problema:
  preset recusado deixava os LUTs na fila do wgpu até a próxima submissão
  (documentação de `Queue::write_texture`, wgpu 31) e ~170 recusas seguidas
  esgotavam a memória; agora o `set_preset` chama `queue.submit([])` ao
  recusar. Dos 239 presets sem imagem, 236 carregam; 136 da
  `scanline-classic` ainda saem pretos (backlog). Detalhes em
  [`docs/ai-context/29-shaders-nativos.md`](ai-context/29-shaders-nativos.md#63-varredura-do-pacote-como-ferramenta).
- **2026-12-20: Listas de Configurações (Núcleos, BIOS, Molduras e Biblioteca)**.
  Texto informativo abaixo da lista em Núcleos, BIOS e Molduras; folga no
  fim da rolagem de 80 px para 8 px (a barra de dicas já fica fora do
  cartão); 12 px entre filtros, lista e texto nas quatro telas; contador de
  Molduras à direita, como em Núcleos.
- **2026-12-20: Planejamento dos apps para TV (Android TV / Google TV e loja da LG)**.
  Só documentação: [`docs/ai-context/37-apps-de-tv-android-e-webos.md`](ai-context/37-apps-de-tv-android-e-webos.md)
  e a seção "Apps para TV" no `TASKS.md`. Opções para o Android TV (Moonlight, cliente de TV
  próprio compartilhado com o webOS, app nativo) com o tradeoff; recomendação em fases, com o
  app nativo só depois de spikes e de um portão de desempenho em aparelho real. O doc 11 ganhou
  uma revisão: o Android 10 proíbe `execve()` no diretório do app, não o `dlopen()` de um `.so`
  baixado ([behavior changes 10](https://developer.android.com/about/versions/10/behavior-changes-10));
  o target mínimo instalável é 24 no Android 15; a Play exige target 34 para TV
  ([Play Console Help](https://support.google.com/googleplay/android-developer/answer/11926878))
  e proíbe baixar `.so` de fora dela
  ([Device and Network Abuse](https://support.google.com/googleplay/android-developer/answer/16559646)).
  Loja da LG levantada nas páginas oficiais (aprovação, self-checklist, `appinfo.json`, ACG,
  Voltar); pendências do `apps/webos` para a loja: splash, ícone 400×400, `requiredACG` das
  chamadas `tvpower` (obrigatório a partir do webOS 27), regra do Voltar, token em texto no
  `localStorage` e tamanhos mínimos. Pontos sem documentação oficial ficaram marcados como
  **não verificado** na seção 9 do doc 37.

- **2026-12-19: Configurações › Shaders — prévia em 4:3, "Aplicar em" abaixo da imagem e shader ativo num badge**.
  - **Prévia (`ShaderPreview.tsx`)**: a imagem (960×720) deixa de usar `object-fit: cover`, que cortava
    as laterais numa coluna mais estreita que 4:3. Agora ocupa a largura da coluna e, se a altura não
    der, a prévia inteira (barra, imagem e área de baixo) estreita junto pela altura do `columnsBox`
    (`cqh`), com as bordas alinhadas. A barra das cenas fica na altura das abas da lista (42 px), com
    os textos das duas colunas na mesma linha.
  - **Badge do shader ativo**: `Badge` `filled`/`success` (verde) no canto da imagem com o nome do
    shader que vale no escopo escolhido; com o shader desligado na prévia, "Original" em
    `informative`. Fontes: Fluent 2 › Badge › Usage (badge "placed on top" do que descreve, texto
    curto, sem largura máxima própria, por isso o corte com reticências é nosso)
    <https://fluent2.microsoft.design/components/web/react/core/badge/usage>; valores de `color`,
    `appearance` e `size` conferidos nos tipos do `@fluentui/react-badge` 9.5.9 instalado.
  - **`SettingsVideo.tsx`**: a dica "Shader padrão pra todos os jogos…" fica escondida
    (`SHOW_SHADER_HINT`). "Aplicar em" foi para baixo da prévia, em duas metades fixas: "Aplicar em"
    na 1ª, já no tamanho final; "Plataforma" na 2ª, sempre visível e desabilitada (texto e chevron em
    `colorNeutralForegroundDisabled`) enquanto o escopo é "Todos os jogos"; "Usar o padrão" virou
    botão só com ícone, com o nome na dica. Fundo dos seletores em `Surface3` (o preenchimento de 8%
    sumia sobre o card): contraste com o card de 1,37 a 1,56:1 nos temas medidos, contra cerca de
    1,2:1 antes (`docs/design/console-hub-ux.md`).
  - **Ajustes depois**: o badge foi para o canto de baixo à esquerda, com fundo verde bem escuro e texto
    verde (rampa `green` do `@fluentui/tokens`: fundo `shade50` `#031403`, texto `tint30` `#54b054`,
    borda `primary`; contraste ≈ 7:1), fixo em qualquer tema por ficar sobre a imagem. O ícone de
    configurações do shader (`--reemuShaderOptionsIcon`) passa a usar a cor primária do tema
    (`colorBrandForeground1`) em vez do verde fixo; contraste com o fundo do botão de 6,9 a 21:1 nos
    temas medidos.

- **2026-12-17: Leitura de artigos do Alvanista dentro do ReEmu e tela de artigos no padrão do hub**.
  - **Tela `/artigos` (`Articles.tsx`)**: contador "Publicações N" no canto superior direito do card
    (`hub.stat`, como na Minha rede); busca à esquerda com os filtros Todos, Destaques e ReEmu e os
    botões Atualizar e Ver no site na mesma linha; filtros com `aria-pressed` em vez de abas, como
    nas outras telas. Lista em duas colunas (uma abaixo de 1100 px), card igual ao de antes com a
    capa 30% mais baixa (`16 / 6.3`), a pedido do dono do projeto. O Fluent 2 não define a posição
    da busca entre os controles e pede layout consistente
    (<https://fluent2.microsoft.design/components/web/react/core/searchbox/usage>).
  - **Leitura no app (`/artigos/:articleId`, `ArticleReader.tsx`)**: o card abre a leitura em vez do
    navegador. Sem card geral, no conceito da página inicial e da página do artigo no Alvanista
    (pedido do dono do projeto): destaque com a capa, o véu e o título como o `HeroCarousel` (288 px);
    abaixo, o texto num card e, ao lado (embaixo em janela estreita), os cards "Sobre o artigo" (tipo,
    autor, data e tags) e "No Alvanista" (curtidas e comentários ficam lá). Sem botão Voltar na
    página: o `<` da barra do topo já volta para a anterior (`navigateBack`). "Ver no Alvanista"
    reaproveita `alvanista_open_article`. Aviso de spoiler pelo `is_spoiler`. Tipografia pela escala
    do Fluent 2 (<https://fluent2.microsoft.design/typography>): título do destaque no Title do
    Windows (28 px), corpo em 18 px (Body large), `h2` em Title 3 e `h3` em Subtitle 1.
  - **Backend (`alvanista/articles.rs`, `client.rs`)**: `alvanista_article_detail` busca
    `GET /api/v1/articles/{post_id}` com as regras da lista (sem rede com jogo aberto, cópia local
    de 4 horas, descarte de rascunho, +18 e não público), guarda o texto dos últimos 20 artigos lidos
    (`articles.details.v1`, até 256 KB cada) e registra o endereço validado para o Ver no Alvanista.
    `alvanista_open_article_link` só abre links `https` que estão no HTML guardado daquele artigo,
    como o `alvanista_radar_open_external`. A rota de detalhe não tem documentação pública: o formato
    foi conferido na resposta real em 2026-12-17, **não verificado** além disso.
  - **HTML de terceiros sem biblioteca nova (`lib/articleContent.ts`)**: lido com o `DOMParser`, que
    marca os `<script>` como não executáveis, e convertido numa árvore com lista permitida de tags; só
    passam `href` e `src` `https`, `alt` e o id de vídeo do YouTube (remontado em
    `youtube-nocookie.com`). Nada vai para `innerHTML`. O MDN avisa que o documento do `DOMParser`
    ainda pode baixar o que está em `<img>` e `<iframe>`
    (<https://developer.mozilla.org/en-US/docs/Web/API/DOMParser/parseFromString>); a CSP do app
    limita isso a imagens `https` e quadros do YouTube e da Twitch.
- **2026-12-18: Responder a uma mensagem no chat (citação), segundo cliente da mesma conversa do site**.
  O Alvanista (site e API de parceiros) já entrega `reply_to` nas mensagens e aceita `reply_to_id` no
  envio; o ReEmu passa a mostrar e a mandar a citação em Mensagens.
  - **Rust (`realtime.rs`)**: `PartnerQuoteDto` (`id`, `senderId`, `body`, `hasImage`, `deleted`) e
    `PartnerMessageDto.reply_to`. A citação é lida solta (`Value`): uma citação malformada some, mas a
    mensagem que a carrega chega. Citação apagada sai sem texto e sem imagem. `send_payload` monta o
    corpo e só põe `reply_to_id` quando há resposta; `reply_to_id` menor que 1 é `invalid_request`;
    `alvanista_chat_send(app, recipient_id, body, reply_to_id: Option<i64>)`. `reply_not_found` (400)
    já passava por `map_non_success` como código próprio; ganhou teste.
  - **Lista de mensagens (`realtimeChat.ts`)**: apagar anda só para a frente também nas citações.
    `ThreadCache.deletedIds` guarda o id apagado com a conversa aberta, mesmo sem a original carregada, e
    `upsertMessages`, `resolvePending` e `mergeThreadPage` o aplicam a tudo que entra (página, eco do
    stream, resposta do envio). `markDeleted` zera o texto das citações da apagada (e a citação que a
    própria apagada levava); `deleteInCache` é o par com o cache. `reply_not_found` virou a chave
    `realtime.errors.replyNotFound`.
  - **Tela**: botão Responder ao lado da bolha, no estilo e no foco do Apagar (alcança o controle);
    faixa "Respondendo a..." ligada ao campo por `aria-describedby`; citação dentro da bolha, que é
    botão e leva à original (carrega até 10 páginas anteriores; sem achar, aviso `originalNotFound`);
    menu da mensagem num `Dialog` como o do `GameCard`, com Responder, Copiar texto e, nas minhas,
    Apagar. O menu abre com o botão Menu do controle e com a tecla Menu do teclado; o botão direito do
    mouse é bloqueado no app todo pelo `main.tsx` (commit 4850a4a7), então com o mouse responder é o
    botão Responder ao lado da bolha. Ao fechar a confirmação de apagar o foco volta ao botão da
    bolha (ou à conversa, se a mensagem sumiu); a linha com menu leva `data-nav-menu` para a dica
    "MENU: Opções" do controle; Esc no campo com a faixa aberta cancela só a resposta. O salto zera
    `stickRef` antes de carregar e, depois de rolar, lê a posição real para saber se está "embaixo"
    (uma mensagem nova não puxa a pessoa de volta; um alvo no fim continua acompanhando).
    `chatQuote.ts`: `quoteOfMessage` (mesmas regras do servidor, 160 pontos de código) e
    `quotePreview`.
  - **Decisões**: citação com `senderId` vazio não mostra autor; o envio que termina depois de trocar
    de conversa já ficava na conversa certa (a tela é remontada por conversa e os resultados gravam no
    cache da chave de origem), e ganhou teste; o "Tentar de novo" de um `reply_not_found` sai sem
    citação.
  - **Documentação oficial**: Tauri 2, "Calling Rust from the Frontend"
    (<https://v2.tauri.app/develop/calling-rust/>): argumentos chegam como JSON com chaves camelCase
    (`replyToId` para `reply_to_id`); o que acontece com `Option` omitido **não está** na página
    (não verificado), então o ReEmu manda `replyToId: null` explicitamente. Fluent UI React v9 `Dialog`
    (storybook, que não carrega sem JavaScript): **não verificado**; o menu segue o padrão já usado no
    `GameCard`. serde (`#[serde(default)]`, `Option`, `rename_all`) conferido pelos testes, sem página
    consultada. Contrato do Alvanista: o da Task 3 do plano (`reply_to`, `reply_to_id`, `reply_not_found`).
  - **Revisão final (rodada de correções)**:
    - A citação na minha bolha não tem fundo nem opacidade próprios: a razão de contraste é a do corpo
      da bolha, que passa em todos os temas, e só a borda de 3 px marca a citação. Na bolha da outra
      pessoa e na faixa o visual continua (6,7 ou mais). As classes se combinam com `mergeClasses`.
    - O envio vale o que é verdade na hora de enviar: depois do upload da imagem a faixa é lida de
      novo, e cancelada ou com a original apagada a mensagem sai sem `replyToId` e sem citação. Tudo
      que entra na lista passa pela mesma regra de apagados: `deletedIds` é parâmetro obrigatório de
      `upsertMessages`, `resolvePending` e `appendPending` (a pendente).
    - Foco: o salto leva o foco a um botão da bolha alcançada (Responder, Apagar, a citação) ou, sem
      nenhum, à conversa, sem `tabindex` temporário; cancelar a resposta pelo X leva o foco ao campo;
      o menu age sobre a mensagem viva (apagada com o menu aberto, nada de Copiar nem Responder); a
      faixa some se a amizade acaba; Copiar avisa o resultado; uma busca que desiste devolve a
      pessoa ao ponto onde estava e mostra o motivo da falha no aviso.
    - O botão da citação se nomeia por `aria-labelledby` (ação, autor e trecho) e o
      `aria-describedby` do campo aponta só para o texto da faixa.
    - Última rodada: um menu cuja mensagem some ou perde todas as ações por baixo fecha, limpa o estado
      e devolve o foco (à conversa, se o ponto de retorno saiu); cada salto vale uma vez só, então uma
      troca de idioma não refoca nem rola de novo; o X durante o envio de imagem leva o foco à conversa.
  - **Conferido e pendente**: a tela foi conferida em Chromium sem cabeça, com o backend do Tauri
    simulado (temas escuro e claro, teclado e pulsos de controle). Falta conferir o app real no
    WebView2 e no WebKitGTK e com um controle físico.

- **2026-12-17: Correções da revisão das PRs #144 e #145 (artigos e galeria da comunidade)**.
  As duas PRs entraram na `main` (a #144 pelo merge do GitHub e a #145 num squash local por cima dela,
  com o conflito do `docs/historico.md` resolvido mantendo as duas entradas). Os pontos da revisão:
  - **Item que continua no índice não é apagado (`community_pack.rs`)**: `reconcile_removed_items`
    passa a comparar com os ids brutos do `index.json`, antes do filtro de licença, tipo e tamanho.
    Antes, um item já baixado que esta versão passasse a recusar (ex.: licença trocada) era tratado
    como removido do índice e a pasta era apagada. Teste novo:
    `an_item_still_in_the_index_but_rejected_by_this_version_is_kept`.
  - **Downloads só do repositório da comunidade**: em `github.com` e `raw.githubusercontent.com` o
    caminho precisa começar por `/Kluis6/reemu-community/`; `objects.githubusercontent.com` (destino
    dos redirecionamentos de release) segue liberado pelo host. Antes, qualquer repositório nesses
    hosts passava. Testes negativos para outro dono e outro repositório.
  - **Busca no fallback de artigos (`alvanista/client.rs`)**: com busca, o fallback para
    `/api/v1/articles` percorre até 5 páginas de 40 (`LEGACY_SEARCH_PAGES`) em vez de filtrar só a
    primeira, e devolve tudo numa página sem `has_more`. Teste novo:
    `fallback_search_looks_past_the_first_page`. A rota e o formato da paginação do Alvanista não
    têm documentação pública: **não verificado** além do comportamento observado e dos testes.
  - **`Articles.tsx` no padrão das telas do hub**: `useConsoleHubStyles` (`topRow`, `topActions`,
    `solidBtn` nos botões Atualizar e Abrir no Alvanista, `grid` e `interactiveCard` no cartão), sem
    anel de foco e hover próprios; o cartão só sobrepõe coluna, padding 0 e `Surface2`
    (`docs/design/console-hub-ux.md`). Fonte: `mergeClasses` do Griffel, a classe da direita vence,
    <https://griffel.js.org/react/api/merge-classes>.
  - **`TASKS.md`**: as linhas da #145 voltam ao travessão (`done` —) do resto do arquivo.

- **2026-12-16: Conteúdo da comunidade para papéis de parede e fundos animados (`community_pack.rs`, `CommunityWallpapersDialog.tsx`, doc 35)**.
  Implementa as Fases 2, 3 e 4 de `docs/ai-context/35-conteudo-da-comunidade.md` no ReEmu Desktop sem adicionar nenhuma dependência nova ao `Cargo.lock`, mantendo todos os 6 fundos animados embutidos (`"1".."6"`) no instalador e a CSP de `tauri.conf.json` intacta:
  - **Backend e segurança (`apps/desktop/src-tauri/src/community_pack.rs` e `appearance.rs`)**:
    consulta o catálogo de `Kluis6/reemu-community` (`raw.githubusercontent.com/.../main/index.json` com fallback para `releases/latest/download/index.json`, checagem leve de `HEAD` via `ls-refs` em `crates/net/src/repo_version.rs`, cache local de 6 h pausado durante execução de jogo e override `REEMU_COMMUNITY_INDEX_URL` restrito a `debug_assertions`/`test`), tratando HTTP 404 como catálogo ainda em preparação (`repo_ready: false`) sem apagar itens locais. Impõe validação estrita de `id` (`^[a-z0-9][a-z0-9_-]{0,63}$`), allowlist de licenças SPDX (`CC0-1.0` e `CC-BY-4.0`), download exclusivamente por HTTPS nos domínios do GitHub (`github.com`, `raw.githubusercontent.com`, `objects.githubusercontent.com`), tetos de tamanho no manifesto e no streaming (`15 MiB` para imagem, `40 MiB` para vídeo WebM e `2 MiB` para miniatura/pôster), detecção de formato real por magic bytes (PNG, WebP, AVIF, JPEG para miniatura e cabeçalho EBML `0x1A45DFA3` com `DocType` `webm`) e verificação exata de bytes + `SHA-256` antes da troca atômica em `<dados>/appearance/community/<id>/`. Quando um refresh HTTP 200 remove um item do `index.json`, itens não ativos são excluídos na hora e o item ativo é preservado com `removed_from_index: true` até o usuário trocar para outro fundo ou chamar `clear_wallpaper`. Links externos de autor passam por validação HTTPS no Rust (`community_wallpaper_open_author`) antes de abrir no navegador do sistema.
  - **Frontend, Modo Console e avisos (`CommunityWallpapersDialog.tsx`, `SettingsAppearance.tsx`, `AnimatedBackground.tsx`, `usePackUpdates.ts`, `useSettingsBadges.ts`)**:
    entrada "Galeria da comunidade" com badge de atualizações em Configurações › Aparência › Plano de fundo, abrindo `CommunityWallpapersDialog` com superfícies opacas (`useConsoleHubStyles`, `var(--reemuSurface1..3)`), cartões `<button type="button">` (`interactiveCard`), botão explícito `Voltar`, `<SearchBox data-local-search="">` para `(Y) Buscar`, filtros por tipo (`Todos`, `Imagens`, `Fundos animados`) e ações `Baixar`, `Atualizar`, `Aplicar` / `Em uso`, `Remover`, `Página do autor` e `Atualizar catálogo`. `AnimatedBackground` renderiza imagens e vídeos WebM servidos via IPC binário (`Blob` -> `URL.createObjectURL` com `URL.revokeObjectURL` na limpeza), respeitando `CAN_ANIMATE_WALLPAPER`, `useReducedMotion` e pausa quando a janela está ociosa (`idle`). Textos completos em `pt-BR`, `en` e `es`.
  - **Fontes oficiais consultadas**:
    - Assinatura PNG (`\x89PNG\r\n\x1a\n`): W3C Portable Network Graphics (PNG) Specification (Third Edition) / IETF RFC 2083, seção 5.2, <https://www.w3.org/TR/png-3/#5PNG-file-signature>.
    - Contêiner RIFF/WebP (`RIFF....WEBP`): Google WebP Container Specification, <https://developers.google.com/speed/webp/docs/riff_container>.
    - Caixa ISO BMFF `ftyp` com marcas `avif` e `avis`: Alliance for Open Media, AV1 Image File Format (AVIF) Specification v1.1.0, <https://aomediacodec.github.io/av1-avif/>.
    - Cabeçalho EBML (`0x1A45DFA3`), codificação VINT de 1 a 8 octetos e elemento `DocType` (`0x4282` = `webm`): IETF RFC 8794 (Extensible Binary Meta Language), <https://www.rfc-editor.org/rfc/rfc8794>, e WebM Container Guidelines, <https://www.webmproject.org/docs/container/>.
    - Marcador JPEG SOI (`\xFF\xD8\xFF`): ITU-T Recommendation T.81 / ISO/IEC 10918-1.
    - Identificadores canônicos de licença `CC0-1.0` e `CC-BY-4.0`: SPDX License List, <https://spdx.org/licenses/CC0-1.0.html> e <https://spdx.org/licenses/CC-BY-4.0.html>.
    - Respostas binárias IPC `tauri::ipc::Response`: documentação oficial do Tauri v2, <https://v2.tauri.app/develop/calling-rust/>.

- **2026-12-16: Tela "Artigos do Alvanista" (`/artigos`) e passo opcional "Contas" no Onboarding**.
  Entrega as duas pendências restantes de integração editorial e de configuração inicial da conta
  sem adicionar nenhuma dependência externa ao `Cargo.lock`:
  - **Catálogo público de artigos e análises (`apps/desktop/src-tauri/src/alvanista/articles.rs`, `client.rs`, `Articles.tsx`)**:
    consulta pelo backend Rust a rota pública `GET /api/partner/v1/articles` (sem token e sem tocar o
    chaveiro), com fallback transparente para `GET /api/v1/articles` quando o servidor responde `404`
    (descartando `is_draft`, `is_nsfw` e `visibility != "public"`, removendo tags HTML de `summary` e
    `content` para gerar resumo em texto puro de até 220 caracteres e montando `/articles/<8 hex>`).
    Guarda cache por `(escopo, idioma, página)` por 4 horas no SQLite (`alvanista_state`), pausa
    chamadas de rede durante partidas e só abre links no navegador do sistema por `id`
    (`alvanista_open_article`) após revalidar `is_site_url_against`. Na interface, `/artigos` entra na
    barra lateral e no botão "Ver tudo" de `HomeHighlights`, com filtros `Todos`, `Destaques` e
    `ReEmu`, busca local (`data-local-search` compatível com `(Y) Buscar`) e paginação (`pt-BR`, `en` e `es`).
  - **Passo "Contas" no Onboarding (`packages/app-desktop/src/screens/Onboarding.tsx`)**:
    novo passo entre "Perfil" e "Tudo pronto", no mesmo modal `DialogSurface` e sempre pulável
    (`Pular por agora` / `Continuar`, com `B` para voltar), permitindo conectar a conta do
    **Alvanista** (OAuth 2.0 PKCE), autenticar no **RetroAchievements** e ajustar a chave rápida de
    mapeamento local de **lojas de jogos do PC** (mantendo `sharePresence`, `autoLinkCatalog`,
    `autoCheckin` e `autoUploadScreenshots` desligados por padrão).

- **2026-12-14: Integração de jogos externos de PC (`crates/external-games`), Cloud Save de PC (`crates/pc-saves`), pareamento WebDAV do RetroArch, Xbox App / Microsoft Store e mapeamento de pastas locais**.
  Consolida as funções do Alvanista Companion no ReEmu Desktop sem adicionar nenhuma
  dependência externa nova ao `Cargo.lock` (reutilizando apenas os crates e versões já
  presentes no workspace: `sysinfo 0.40`, `windows-sys 0.61`, `winreg 0.56`, `dirs 6`,
  `regex 1`, `walkdir 2`, `reqwest 0.12`, `sha2 0.10`, `flate2 1` e `wiremock 0.6` nos
  testes):
  - **Descoberta multi-loja, pastas locais e lançamento direto (`crates/external-games`, `external_games.rs`, `PcGameDetail.tsx`)**:
    Steam (`libraryfolders.vdf`, `appmanifest_*.acf`, `HKCU\Software\Valve\Steam\RunningAppID`
    e `steam://rungameid/<AppID>`), Xbox App / Microsoft Store (`Content\MicrosoftGame.Config`,
    `<Unidade>:\.GamingRoot`, `<Unidade>:\XboxGames`, `GamingServices\PackageRepository\Root` e
    `gamelaunchhelper.exe`), Epic Games (`Manifests\*.item`), GOG (`GOG.com\Games`,
    `goggame-<id>.info` e `Uninstall` Inno Setup), Heroic (`installed.json` / `GamesConfig`),
    EA/Origin, Ubisoft Connect, Battle.net, Riot Games e pastas locais (`Games`, `PC Games`,
    `GOG Games`, `XboxGames` + `extraGameDirs` e `GameConfigStore` validado por assinatura de
    engine), exibidos na **Biblioteca** e no **Início**, com tela dedicada `/pc-game/:gameKey`.
  - **Sonda de processo, tempo real de sessão, screenshots e privacidade por padrão (`probe.rs`, `gamelog.rs`, `screenshots.rs`)**:
    `SysinfoProcessProbe` (`Process::run_time()` para retrodatar processos já em execução,
    `StabilityTracker` preservando `first_seen`/`last_seen_at`, heartbeats de `120 s` com
    `playtime_min` e `platform_store`, barreira `sync_lock` no encerramento e refresh automático
    de conquistas). Por privacidade, `share_presence`, `auto_link_catalog`, `auto_checkin` e
    `auto_upload_screenshots` vêm **desligados por padrão** em `ExternalGamesPrefs::default`, e o
    envio do inventário de jogos instalados da máquina (`PUT /api/v1/saves/device/games`) tem
    interruptor próprio separado (`sync.games_inventory_enabled`, **desligado por padrão**) em
    **Configurações › Sincronização**, registrando `log::warn!` caso o endpoint responda `404`.
  - **Cloud Save de PC (`crates/pc-saves`, `pc_saves.rs`) e WebDAV do RetroArch (`retroarch.rs`)**:
    motor baseado no manifesto Ludusavi com restauração atômica presa à raiz do placeholder,
    expansão de globs por segmento via `regex` (escapando operadores de classe aninhada) e polling
    leve de `(tamanho, mtime)` a `debounce / 4` (`15 s` para o debounce de `60 s` do app),
    preservando a foto anterior entre ciclos para não perder gravações feitas durante um upload. No
    RetroArch, o pareamento em 1 clique emite um token `asv_...` próprio e
    exclusivo (`client_kind: "retroarch"` em `POST /api/partner/v1/save-devices`) sem jamais
    gravar o token do chaveiro do ReEmu em `retroarch.cfg`, preservando intacto o backup
    original `retroarch.cfg.alvanista.bak` e criando backups datados nas reconfigurações seguintes.
  - **Fontes oficiais consultadas e itens marcados como não verificados oficialmente**:
    - Esquema XML `MicrosoftGame.config` (`<Identity>`, `<StoreId>`, `<ExecutableList>`, `<ShellVisuals>`) e `gamelaunchhelper.exe`: Microsoft Learn (GDK), <https://learn.microsoft.com/en-us/gaming/gdk/docs/gdk-dev/pc-dev/tutorials/pc-tutorial-mgc> e <https://learn.microsoft.com/en-us/gaming/gdk/_content/gc/reference/system/xgame/microsoftgameconfig/microsoftgameconfig-nav>.
    - Registro Win32 `RegGetValueW` e chaves `Uninstall` (`DisplayName`, `InstallLocation`, `WOW6432Node`): Microsoft Learn, <https://learn.microsoft.com/en-us/windows/win32/api/winreg/nf-winreg-reggetvaluew> e <https://learn.microsoft.com/en-us/windows/win32/msi/uninstall-registry-key>; `Inno Setup: App Path`: documentação oficial do Inno Setup, <https://jrsoftware.org/ishelp/>.
    - Sintaxe textual Valve KeyValues (`.vdf` / `.acf`) e protocolo `steam://`: Valve Developer Community, <https://developer.valvesoftware.com/wiki/KeyValues> e <https://developer.valvesoftware.com/wiki/Steam_browser_protocol>.
    - Manifesto e placeholders do Ludusavi (`schema.yaml` / `schema.strict.yaml`): especificação upstream <https://github.com/mtkennerly/ludusavi-manifest>.
    - Heroic Games Launcher (`installed.json`, `GamesConfig`): repositório oficial <https://github.com/Heroic-Games-Launcher/HeroicGamesLauncher>.
    - Chaves `cloud_sync_*` e `network_cmd_*` do `retroarch.cfg`: `config.def.h` oficial do RetroArch, <https://github.com/libretro/RetroArch/blob/master/config.def.h>.
    - Sonda de processos `sysinfo` 0.40 (`ProcessRefreshKind`, `Process::run_time`): <https://docs.rs/sysinfo/0.40>.
    - Artefatos locais sem especificação pública formal dos fabricantes (**não verificados oficialmente**, lidos de modo defensivo e somente-leitura): cabeçalho binário `<Unidade>:\.GamingRoot` (`RGBX\x01\x00\x00\x00` + destino UTF-16LE) e `HKLM\SOFTWARE\Microsoft\GamingServices\PackageRepository\Root` (Gaming Services), `Epic\EpicGamesLauncher\Data\Manifests\*.item`, `goggame-<id>.info` e `GOG.com\Games`, `%ProgramData%\Riot Games\Metadata\*\*.yaml`, chaves de Registro de EA/Origin e Ubisoft Connect e `HKCU\System\GameConfigStore\Children`.

- **2026-12-12: Remoção da transferência temporária de ROM (`rom_offer`) entre jogadores no Netplay**.
  Por segurança jurídica do Alvanista e do ReEmu, remove toda a capacidade de envio e recebimento
  de ROM entre jogadores (`rom_offer`, `Control::RequestRom`, `Control::Rom`, `EphemeralRomDir`,
  `EPHEMERAL_NETPLAY_ROM_ID`, `netplayRomOfferDefault` e controles de UI correspondentes no lobby,
  configurações e diálogo de convite), incrementando `PROTOCOL_VERSION` para `2` em
  `crates/netplay`. Cada jogador usa sempre a própria cópia local na biblioteca (`hasContent`
  validado tanto no ReEmu quanto no endpoint `POST /api/partner/v1/netplay/sessions/:id/accept` do
  Alvanista), mantendo intactos sinalização, relay TURN, rollback P2P, 41 cores verificados,
  partidas marcadas, check-in compartilhado, troca P1/P2, conquistas softcore e instalação
  automática do core ausente ao aceitar um convite.

- **2026-12-12: Instalação automática do core ausente ao aceitar convite de Netplay**.
  `NetplayInviteDialog.tsx` permite aceitar convites de partida mesmo quando o core exigido
  pelo host ainda não está instalado localmente (desde que conste no catálogo `core_catalog`),
  exibindo aviso informativo e baixando o core com barra de progresso (`downloadCore`) antes de
  abrir a ROM local com o core do convite (mantendo o convite aberto para nova tentativa caso o
  download falhe e cancelando com `netplayDecline` se o usuário desistir durante a instalação).
  O fallback no backend (`netplay_accept` instalando o core) saiu na revisão da PR #130; ver a
  entrada "Netplay: correções da revisão da PR #130".

- **2026-12-11: Predefinicoes reais para Dolphin e ParaLLEl PS2, dica de reinicio, ajustes de transmissao (`live/end` + `Date`) e correcao de jogos PAL 50 Hz no Dolphin**.
  `packages/app-desktop/src/lib/corePresets.ts` e `GamePresets.tsx` acrescentam
  predefinicoes completas para `dolphin_libretro` e `pcsx2_libretro` (chaves e valores
  conferidos nos schemas reais das DLLs instaladas), incluem `efb_scale` em
  `RESOLUTION_KEY` e mostram dica localizada (`game.preset.restartHint`) quando o preset
  altera opcoes que so passam a valer ao reabrir o jogo. Na transmissao ao vivo,
  `live/session.rs` amplia o orcamento do `live/end` para 6 s (2 s na saida do app) e
  remove o prazo interno duplicado no `reqwest` para registrar qualquer estouro como
  estouro de orcamento em vez de `Refusal::Network`, enquanto
  `Client::authed_json_with_server_date` extrai o cabecalho HTTP `Date` em
  `StartAnswer.server_now` para medir a validade da credencial WHIP sem depender do
  relogio local. No `core-loader-desktop` e `core-host-desktop`,
  `refresh_fps_from_av_info` passa a rodar ao fim de cada quadro quando `fps_from_av_info`
  esta ativo e propaga `ToParent::AvInfoChanged`, corrigindo jogos PAL 50 Hz de GameCube
  que ficavam presos em 59,94 Hz apos o boot. Atualiza `TASKS.md` e `docs/ai-context/`
  concluindo tambem os itens entregues de Cheats e Rewind.

- **2026-12-11: Cloud Saves do Dolphin (GameCube e Wii) e fechamento das Partes 1 a 4 com o Alvanista**.
  `sync/platform.rs` mapeia `gamecube` para `gcn` (`SavePlatform::GameCube` do GameKave,
  teto de 16 MB e leitura nativa de banners/icones em `gcn_card.rs` e `gcn.rs`).
  `sync/local.rs` e `sync/engine.rs` passam a sincronizar cartoes de memoria brutos
  (`.raw`, `.gcp`) e arquivos `.gci` do Dolphin em `dolphin-emu/User/GC` (raiz, `USA`,
  `EUR`, `JAP` e subpastas `Card A`/`Card B`), preservando exatamente o campo `core` da
  porta WebDAV do Alvanista (`savedav/path.go`), alem das pastas de titulo da NAND do
  Wii (`dolphin-emu/User/Wii/title/00010000/<title_hex>`) empacotadas em `.zip`
  deterministico e casadas ao serial de 4 bytes do disco (`524d4345` <-> `RMCE01`).
  Fecha os itens das Partes 1 a 4 de Saves na nuvem em `TASKS.md`.

- **2026-12-11: Jogar junto pela live no ReEmu (Planos 4 e 5: host, convidado, `reemu://` e instancia unica por pasta de dados)**.
  `apps/desktop/src-tauri/src/deep_link.rs` reivindica `instance.lock` por `data_dir`
  (`REEMU_DATA_DIR`, preservando duas instancias lado a lado no mesmo PC para testes),
  encaminha argumentos `reemu://live/<uuid>/seat?mode=coop|takeover` validados por porta
  local autenticada em `127.0.0.1` e registra `HKCU\Software\Classes\reemu` no Windows.
  No host (`apps/desktop/src-tauri/src/live_seats/`), a entrada em `Live` anuncia
  `supported` e `ports` do jogo aberto, escuta eventos `live_seat_*` pelo stream SSE do
  parceiro (`realtime.rs` com `SCOPE_LIVE`), dispara o aviso sonoro `liveSeatRequest`,
  grava copia atomica pre-assento de SRAM + save state (ate 3 por ROM em
  `save-backups/live-seats/<rom_id>/`) antes de `POST .../ready`, abre `SeatHost` sobre
  relay TURN, alimenta `emu_session::live_seat_pad()`/`live_seat_analog()` (com porta 0
  local silenciada em `takeover` e retomada imediata em `restore_control`), contabiliza
  `played_seconds` descontando pausas e oferece restauracao consciente do modo Hardcore
  em `LiveSeatsHostSection.tsx`. No convidado, `LiveSeatDeepLinkDialog.tsx` exige
  confirmacao explicita antes de iniciar o pedido e `LiveSeatGuestScreen.tsx`
  (`/live-seat/:liveId`) exibe o video WHEP da live (SDP negociado via Rust sem abrir a
  CSP do WebView2) enquanto transmite o controle/teclado local por `SeatGuest`.

- **2026-12-11: Partidas marcadas em 17 sistemas, filtro de sistemas de disco e endurecimento assincrono do Netplay**.
  `PARTY_SYSTEMS` (`screens/parties/partySystems.ts`) passa de 10 para 17 sistemas,
  espelhando `NetplaySystems` do Alvanista com a entrada de `pcengine`, `supergrafx`,
  `arcade`, `lynx`, `wonderswan`, `ngp` e `supervision`. `core_catalog::netplay::is_netplay_system_supported`
  barra sistemas de disco optico nao certificados (`segacd`, `pcenginecd`, `neogeocd`,
  `disc`) mesmo quando abertos por cores multi-sistema certificados, e `RomDetail.tsx`
  passa `romId` a `netplayCoreVerified`. A oferta temporaria de ROM amplia
  `ephemeral_rom_ext` para todas as extensoes de cartucho certificadas e recusa em
  `offered_rom_size_ok` romsets de arcade e planilhas multi-arquivo (`.cue`, `.m3u`,
  `.ccd`, `.gdi`). No processo filho (`crates/core-host-desktop`), `NetplayPrepare`
  calcula `manifest_for` fora do laco de quadros com resposta amarrada a `request_id`,
  `NetplayPeer` roda `connect_cancellable` (`CancelTrigger`) sem bloquear pedidos do
  pai (`SetPaused`, `SaveState`, `GetSaveRam`, `NetplayStop`), falhas pos-conexao em
  `NetplayHost::new_with_manifest` e `fetch_offered_rom` enviam `Control::Bye(Error)`
  imediato ao par e `EmuSession::netplay_pause` sincroniza via `SetPaused` +
  `PausedAck` durante a partida.

- **2026-12-11: Partidas marcadas em dez sistemas e toasts com quem mudou**.
  "Marcar partida" passa a valer também para Mega Drive, Master System, Game Gear,
  SG-1000 e Atari 2600 (`screens/parties/partySystems.ts`, espelho de
  `NetplaySystems` do servidor), os sistemas dos cores certificados em 2026-12-10;
  o Sega CD fica de fora (D326). O `party-updated` ganha `member` e `byHost`, que o
  Alvanista manda juntos a quem veria a linha da pessoa: o host ouve quem aceitou,
  recusou ou saiu pelo nome do quadro, ninguém ouve do próprio ato e quem pediu para
  entrar ouve que o host recusou o pedido (`parties.toast.requestDeclined`). Sem os
  dois campos o toast segue o caminho antigo, pela lista guardada. O servidor sai
  no PR #1312 do Alvanista, que vai para produção antes deste; detalhes em
  `docs/ai-context/34-partidas-marcadas.md`.

- **2026-12-11: Expansao do Netplay para 41 cores certificados e opcoes deterministicas automaticas**.
  Varredura sistematica em ondas do harness `verify_core` (10.000 frames em duas
  portas, gemeos com rollback e defasagem de relogio, 50 pontos de fidelidade,
  orcamento de rollback de 4 frames e revalidacao cruzada em segunda ROM) amplia
  `core_catalog::netplay::NETPLAY_VERIFIED` de 14 para 41 cores de software:
  entram `fbneo_libretro` e `mame2003_plus_libretro` (Arcade/Neo Geo/CPS),
  `pcsx_rearmed_libretro` e `mednafen_psx_libretro` (PlayStation),
  `mednafen_pce_fast_libretro`, `mednafen_pce_libretro`,
  `mednafen_supergrafx_libretro` e `geargrafx_libretro` (PC Engine e SuperGrafx),
  `mesen2_libretro`, `mesen-s_libretro`, `bsnes_mercury_performance_libretro` e
  `bsnes2014_performance_libretro` (NES e SNES), `tgbdual_libretro` e
  `DoubleCherryGB_libretro` (cabo Link 2P de Game Boy/Color),
  `mednafen_gba_libretro` e `meteor_libretro` (GBA, `0x0dfd`),
  `mednafen_wswan_libretro`, `mednafen_ngp_libretro`, `mednafen_lynx_libretro` e
  `gearlynx_libretro` (portateis), `tia_libretro` (Atari 2600),
  `potator_libretro`, `sameduck_libretro`, `ardens_libretro`,
  `gametank_libretro`, `tamalibretro_libretro` e `uzem_libretro`. `NetplayVerified`
  ganha `forced_options` (repassadas em `ToChild::NetplayPrepare`, aplicadas no
  host antes do handshake com 1 frame headless para processar
  `GET_VARIABLE_UPDATE` e restauradas nos dois lados ao encerrar), garantindo
  `sameboy_rtc=accurate` no SameBoy e `dcgb_rtc_use_system_clock=Off` no
  DoubleCherryGB sem exigir ajuste manual, alem de habilitar
  `tgbdual_gblink_enable=enabled` por padrao no TGB Dual.

- **2026-12-11: Partidas marcadas entre dois ReEmus**.
  Uma party do Alvanista com lugar de jogo `reemu` agora se marca, se aceita e se
  joga pelo ReEmu: aba Partidas em Minha rede, "Marcar partida" na página da ROM,
  convite e lembretes de 10 min e na hora, lobby já endereçado ao outro membro e
  "Encerrar partida" na pausa, com o slide "Próxima partida" no Início. O pai ganha
  `parties/` (cliente das 12 rotas de `/api/partner/v1/parties`, quadros
  `party_invite`, `party_request` e `party_updated` como eventos `party-invite`,
  `party-request` e `party-updated`) e o `party_id` passa a viajar na sessão de
  netplay, no convite e no `sync` da sessão de jogo do host. O servidor está em
  produção desde o Alvanista 2.243.0; o ReEmu espera uma versão publicada. Detalhes
  e decisões D324 a D343 em `docs/ai-context/34-partidas-marcadas.md`.

- **2026-12-10: Secao Em destaque da Home conectada a dados reais e controle**.
  `HomeHighlights.tsx` deixa de ser estatico e passa a renderizar quatro
  cartoes `<button>` navegaveis por controle (`focusNav`), alimentados por
  `alvanista_home_highlights` (artigos, reviews, eventos cooperativos `event` e
  lives publicas `live` do endpoint `/api/partner/v1/home`, com cache SQLite de
  4 horas e abertura validada por `alvanista_open_home_item` /
  `alvanista_open_home_section`) e por `useCreatorRadarFeed` (videos e lives de
  criadores abrindo direto em `/radar?scope=...&focus=...`).

- **2026-12-10: Emulação em jogo, shaders, Run-Ahead e polimento Dolphin**.
  Troca de disco no menu de pausa (`SET_DISK_CONTROL_INTERFACE` e
  `SET_DISK_CONTROL_EXT_INTERFACE` v1 com ejeção, troca de índice, fechamento
  de bandeja e limpeza do buffer de rewind), seletor rápido de presets salvos
  de shader no menu de pausa e exportação/importação de Simple Presets
  `.slangp` (`#reference`) na seção de presets salvos. Run-Ahead de instância
  única (`0..=2` quadros, contexto `RETRO_SAVESTATE_CONTEXT_RUNAHEAD_SAME_INSTANCE`,
  áudio preservado do quadro real e desativado automaticamente em cores 3D com
  renderização por hardware ou quando o modo Hardcore do RetroAchievements está
  ativo). Busca instantânea para listas grandes de cheats `.cht` e polimento da
  família Dolphin (Wii/GameCube/Triforce): detecção e extração de serial em
  `.wbfs` e `.ciso` (sem colisão com `.cso` de PSP), capas `Nintendo - Wii`,
  exibição de `dolphin-emu/Sys/` na tela de BIOS para os três sistemas e troca
  de subtipo de controle por porta (`SET_CONTROLLER_INFO` /
  `retro_set_controller_port_device`) ao vivo no menu de pausa.

- **2026-12-10 - Fase 7 do netplay: oferta e transferência temporária de ROM (D199, D207)**.
  - **Protocolo e filho (`crates/netplay`, `crates/core-ipc`, `crates/core-host-desktop`, `crates/emu-session`):**
    `MAX_ROM_OFFER_BYTES` (64 MiB), mensagens `Control::RequestRom` e `Control::Rom` no canal confiável com trava anti-amplificação (`rom_served`, uma única entrega por partida e recusa com `Incompatible::Content` + `Bye` se `!rom_offer` ou acima do teto). Quando o convidado entra sem jogo aberto com `rom_offer = true`, `EmuSession::netplay_prepare` sobe o filho pré-jogo, que conecta o link QUIC/TURN, envia `RequestRom`, mantém `Ping`/`Pong` vivos durante o download com `TransferProgress { what: TransferWhat::Rom }`, confere CRC32, MD5, SHA-1 e `rom_size` via `FileRomHasher` (respeitando o salto de 16 bytes do cabeçalho iNES) e estaciona o link em `ParkedGuest` emitindo `NeedsLoad { rom_bytes: Some(...) }`. Em seguida `load_for_netplay_guest` abre o core no mesmo processo filho com `current_srm = None` (zero leitura ou escrita de `.srm`) antes de `netplay_attach_loaded` retomar o handshake, permitindo que `InitAchievements` rode em softcore antes de a trava de partida entrar em vigor.
  - **Processo pai e interface (`apps/desktop/src-tauri`, `packages/app-desktop`):**
    `netplayRomOfferDefault` (padrão `false`) em `SystemPrefs` e `SettingsNetplay`, chave direta no `NetplayLobby` com aviso de responsabilidade e validação prévia de 64 MiB em arquivos soltos ou `.zip`/`.7z` (`rom_too_large`), botão `"Aceitar e receber para esta partida"` com barra de progresso em MB no `NetplayInviteDialog`, gravação em pasta exclusiva da sessão (`EphemeralRomDir`, apagada automaticamente em `Drop`, `unload_game`, fim da partida na rota `/play/__netplay_ephemeral__` e `ExitRequested`), sem registro em `RomsRepo` nem Cloud Save e preservando RetroAchievements em softcore e o check-in compartilhado no Alvanista (`on_ephemeral_netplay_game_launched`).

- **2026-12-10 - Fase 1b do netplay: relógio de cartucho (RTC) no harness e detecção de cabeçalho**.
  `verify_rtc_core` em `crates/core-loader-desktop/tests/netplay_harness.rs`
  monta duas ROMs sintéticas sem marcas de terceiros que copiam o relógio do
  cartucho e o joypad para a RAM do sistema a cada volta (`MBC3+TIMER+RAM+BATTERY`
  `0x10` em SM83 para a WRAM `$C001..=$C005`; S-3511A via GPIO `$080000C4..$080000C8`
  com código `AXVE` em ARM32, comando `0x65` MSB-first e leitura de 7 bytes BCD
  LSB-first para a EWRAM `$02000001..=$02000007`), exige no controle positivo
  que o registrador de segundos mude de fato na RAM após o boot e roda a
  fidelidade de 50 pontos e os gêmeos com rollback com 2,5 s de atraso entre A
  e B (`REEMU_NETPLAY_OPTIONS` e `REEMU_NETPLAY_TWIN_DELAY_MS`). No
  `sameboy_libretro` (`1.0.5 90e2899`), `sameboy_rtc=accurate` conta o RTC por
  ciclos emulados e passa na fidelidade e nos gêmeos (10.000 frames, semente
  20, 84 rollbacks, 166 hashes, 7 `resim_hashes`, `handoff=1`); no padrão
  `sync to system clock`, `time(NULL)` entra ao vivo e reprova até a fidelidade
  de 8 frames quando o segundo civil vira entre a corrida ao vivo e a
  re-simulação (ponto 13, frame 1.208). No `vbam_libretro` (`2.1.3 115defb`), a
  única opção (`vbam_forceRTCenable`) só liga o chip fora da tabela interna e
  não desacopla o S-3511A de `localtime(time(NULL))`: a fidelidade de 50 pontos
  passa quando os 8 frames não cruzam a virada de segundo, e os gêmeos
  defasados de 2,5 s divergem logo no frame 60 porque cada processo lê a
  própria hora civil mesmo partindo do savestate do frame 1 (`handoff=1`); em
  jogos reais que consultam o RTC de tempos em tempos, a ressincronização de
  estado cobre a deriva. `crates/library-scan/src/rtc.rs` (`cartridge_has_rtc`
  e `header_has_rtc`, lendo só os primeiros 336 bytes de arquivos soltos ou de
  `.zip`/`.7z`) e `core_catalog::netplay::{is_single_port_system, core_is_single_port}`
  entregam os predicados para o lobby avisar só quando o cartucho tem RTC ou
  uma porta local.

- **2026-12-05 — Outros computadores no Windows x64**. Mini vMac (Mac
  68k), Theodore (Thomson MO/TO), VirtualXT (PC/XT), x16emu (Commander X16),
  Galaksija e M2000 (P2000T) adicionados ao catálogo, com a `MacII.ROM`, a
  `x16/rom.bin` e as ROMs opcionais do Galaksija na tela de BIOS. O Mini vMac
  anuncia ZIP e não abre o disco de dentro, e o VirtualXT pede
  `block_extract` sem abrir ZIP: nos dois o loader extrai o disco. A
  descoberta de cores tira o ponto de extensões como o `.gal` do Galaksija.
  A fumaça gera mídia própria para cada um (blocos de boot do Mac, setor de
  boot x86, PRG em BASIC, estado `.gal`, fita `.cas` com BASIC do P2000T);
  Galaksija e M2000 são medidos pela fração de pixels claros, porque o pixel
  central cai entre dois caracteres. O Theodore só abriu o menu do TO8: o
  cartucho de MO5 sintético não executou. O `oberon` ficou bloqueado: o core
  recusa o conteúdo sem `RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK` e o ReEmu
  ainda não repassa teclado nem mouse aos cores. Fontes: libretro-core-info
  eac3a2784d42, `libretro.h` (`retro_game_info_ext`, `block_extract`) de
  libretro-common, índices do Buildbot de 2026-12-05 e o código upstream de
  cada core (galaxy-libretro 1857582, p2000t/M2000 `develop`, Zlika/theodore
  4d469ce, pdewacht/oberon-risc-emu).
  [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-12-06 — Portáteis e dispositivos da etapa 3 no Windows x64**.
  Retro8 (PICO-8), Numero (TI-83), Mu (Palm OS), Pokket (PocketStation),
  TamaLIBretro (Tamagotchi P1), DingooEmu (Dingoo A320 / Gemei A330),
  piece-emu (P/ECE), SPMP8000Emu, Native32Emu, SquirrelJME (Java ME) e
  MojoZork (Z-Machine) adicionados ao catálogo. A biblioteca já reconhecia
  as pastas. A tela de BIOS ganhou as ROMs da TI-83 (uma das três), do Palm
  OS (a do m515 obrigatória), a `pocketstation.bin` e a biblioteca de
  classes do SquirrelJME. `wqxemu` e `mcsoftserve` só abrem sem conteúdo
  (README do WQXEmu: firmware por **Start Core**) e foram para a etapa 4;
  `pokketstation` é o nome antigo do Pokket (README do projeto).
  - **`\0` no conteúdo em memória:** o Retro8 lê o `.p8` como string C e,
    sem terminador, desenhava nada. O `filestream_read_file` do
    libretro-common, que o RetroArch usa para o conteúdo em memória, aloca
    `size + 1` e põe `\0` no fim; o loader do ReEmu passou a fazer o mesmo,
    fora do `size` informado. snes9x, fceumm, mgba, genesis_plus_gx,
    vaporspec e sameduck continuam com imagem, áudio e save state.
  - **Recusas no loader:** o Numero abre sem ROM da TI-83 e mostra um
    aviso, mas o `retro_serialize` e o `retro_deinit` dele derrubam o
    processo nesse estado (backtrace no gdb: a mesma função interna, chamada
    pelos dois). O loader recusa o conteúdo antes de carregar a DLL se não
    houver `ti83se.rom`, `ti83plus.rom` nem `ti83.rom` (ordem do
    `retro_reset` em `libretronew.cpp`). O TamaLIBretro copia o arquivo
    num buffer de 6144 palavras sem conferir o tamanho (`retro_load_game`
    em `main.c`); o loader recusa mais de 12 KiB.
  - **MojoZork:** com uma história sem objetos, o core caía com
    `STATUS_BAD_STACK`. Um build local com rastreio mostrou o `die("Object
    id #0 referenced")`: o `retro_unserialize` chama a barra de status fora
    do `setjmp` do `step_zmachine` e o `longjmp` volta para um `jmp_buf`
    velho. Histórias válidas não passam por isso; a sintética ganhou a
    tabela de objetos e a global 0.
  - **Fumaça:** `.p8` com `cls(8)` contra `cls(0)`; programa do E0C6S46
    que grava 0xF nas duas memórias de display (opcodes da tabela `ops` do
    `cpu.c` do TamaLIB) contra o mesmo com 0; história Z-machine v3 com 12
    linhas contra a vazia (conferida antes no MojoZork de linha de comando);
    PDB vazio no Mu com a ROM do usuário, até o launcher do Palm OS.
    Numero, Mu e Pokket recusam sem firmware; DingooEmu, piece-emu,
    SPMP8000Emu, Native32Emu e SquirrelJME recusam conteúdo inválido sem
    derrubar o processo. O SquirrelJME 0.3.1 procura a biblioteca com a
    versão dele no nome ou sem versão; o Core Info lista os nomes da 0.3.0.
  - **Fontes:** libretro-core-info eac3a2784d42; `file_stream.c`
    (`filestream_read_file`) do libretro-common; código upstream de cada
    core (libretro/retro8; nbarkhina/numero c0b07a3
    `libnumero/libretro/libretronew.cpp`; libretro/Mu
    `libretroBuildSystem/libretro.c` e `src/fileLauncher/launcher.c`;
    mentalfoundry/Pokket `docs/libretro_readme.md`; celerizer/tamalibretro
    `main.c` e celerizer/tamalib `cpu.c`/`cpu.h`; AloysHF/DingooEmu,
    SPMP8000Emu, Native32Emu e WQXEmu, README; autch/piece-emu
    `src/libretro/README.md`; SquirrelJME `nanocoat/src/boot.c` e
    `nanocoat/frontend/libretro/boot.c`; icculus/mojozork `mojozork.c` e
    `mojozork-libretro.c`).
  [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-12-06 — Consoles da etapa 3 no Windows x64**. FreeChaF (Channel
  F), EmuSCV (Super Cassette Vision), PD777 (Cassette Vision), HyperScanEmu
  (HyperScan), PlaydiaEmu (Playdia) e FlashEm (V.Flash) adicionados ao
  catálogo. A tela de BIOS ganhou as ROMs do Channel F (opcionais), a
  `upd7801g.s01`, o firmware do HyperScan e as boot ROMs do V.Flash (basta
  uma). A biblioteca ganhou a pasta `vflash`.
  - **ZIP:** FreeChaF, PD777 e FlashEm não abrem ZIP. O loader extrai o
    cartucho, o `.bin777` com o `.ptn777` de mesmo nome ao lado (o PD777
    acha o padrão trocando "bin777" por "ptn777" no caminho) e o CUE com as
    trilhas. O FlashEm pede `block_extract`, como o VirtualXT, e o ReEmu o
    ignora para ele. EmuSCV, HyperScanEmu e PlaydiaEmu abrem o ZIP sozinhos.
  - **Fumaça:** cartucho F8 que pinta a tela pelas portas de vídeo
    (FreeChaF, com BIOS HLE e real); `.cart` com cabeçalho e CRC-32 do
    formato do EmuSCV, que enche a tela de blocos (opcodes do uPD7801
    conferidos no disassembler do core; o CRC bate com o que o core grava);
    BIN777 de NOPs que tira o jogo embutido do PD777 e PTN777 zerado que
    apaga os caracteres; disco MODE2 só com áudio XA para o PlaydiaEmu,
    medido como audível contra um disco em silêncio. HyperScanEmu e FlashEm
    só foram conferidos recusando o conteúdo sem firmware.
  - **Áudio do PD777:** o core só entrega áudio por
    `RETRO_ENVIRONMENT_SET_AUDIO_CALLBACK` (o `CatAudio::present` chama o
    `audio_cb` com 1/60 s de amostras). Com o aviso aprovado pelo usuário,
    o ReEmu passou a aceitar o registro (`data` NULL só pergunta; os dois
    campos NULL desregistram, libretro.h), liga o `set_state(true)` antes
    da primeira chamada e chama o callback uma vez depois de cada
    `retro_run`, na thread do core; o RetroArch o chama em laço na thread de
    áudio e o desliga no netplay. Antes, nenhum core do catálogo o
    registrava (busca de código na organização libretro). A fumaça toca um
    tom com um código BIN777 de três instruções (`$20 => A1`,
    `A1 => FLS`, `JP`), nos endereços do PC polinomial do uPD777
    (`Registers.h`), e confere o silêncio com NOPs; snes9x, fceumm, mgba,
    genesis_plus_gx, applewin, b2, sameduck e PlaydiaEmu continuam com áudio.
  - **Pendente:** Playdia e HyperScan com CUE e BIN na mesma pasta aparecem
    duas vezes na biblioteca.
  - **Fontes:** libretro-core-info eac3a2784d42, `libretro.h` de
    libretro-common (`SET_AUDIO_CALLBACK`, `retro_audio_callback`),
    `runloop.c` do RetroArch, código upstream de cada core (libretro/FreeChaF
    76c7a84 `src/libretro.c`; EmuSCV `src/vm/scv/memory.cpp`, `memory.h`,
    `vdp.cpp` e `src/vm/upd7801.cpp`; W88DodPECuThLOl/PD777 `libretro.cpp` e
    `romSetup.cpp`; AloysHF/HyperScanEmu e AloysHF/PlaydiaEmu, `docs/` e
    `crates/`; WizzardSK/flashem-libretro c1926fa, README e
    `flashem_libretro.info`).
  [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-12-06 — Espaço entre os botões do menu de pausa**. Relato do
  usuário: o anel de foco e o de hover de dois botões vizinhos se
  sobrepunham no drawer.
  - **Causa:** o anel (foco e hover, `index.css`) fica a 3 px do botão e
    tem 3 px de traço, avançando 6 px para fora; a lista tinha 4 px entre
    os itens.
  - **Correção:** 16 px (`spacingVerticalL` / `spacingHorizontalL`, escala
    de espaçamento do Fluent 2) na lista do drawer, nos botões quadrados do
    rodapé e na pilha de botões do Meu Log no menu de pausa. Sobram 4 px
    livres entre dois anéis.
  - **Conferido:** Vite de teste (1366x768, temas `claro` e `reemu`,
    QuickSave focado e QuickLoad com o mouse: 207 → 223 px) e no app pelo
    usuário. `tsc -b` ok.
- **2026-12-06 — Dolphin em OpenGL com tela preta no interop GL→Vulkan**.
  Relato do usuário: "dolphin da tela preta em opengl" (Skies of Arcadia).
  - **Causa (nossa):** antes de cada `retro_run`, o filho ligava o FBO dele
    em `GL_FRAMEBUFFER` para trocar o slot do anel. Essa chamada "binds
    framebuffer to both the read and draw framebuffer targets" (refpage gl4
    `glBindFramebuffer`). O Dolphin guarda em cache o FBO que deixou ligado
    (o 4) e não religa: o desenho seguinte caía no FBO do frontend (o 1).
    As telas 2D (logos da SEGA e da Overworks, texto de abertura) saíam
    pretas; a cena 3D, que religa o FBO, aparecia.
  - **Como foi isolado** (teste do anel, Skies em OpenGL, quadros com cor):
    - interop: 128 de 900; D3D12: 821 de 900; readback pela CPU
      (`REEMU_GL_INTEROP=0`): logos certos desde o quadro 50;
    - descartados: a troca da textura do FBO (copiar da textura própria
      deu preto igual) e os semáforos (sem eles, preto igual);
    - devolvendo as ligações de FBO do core: 297 de 300.
  - **Correção:** `CoreFbBindings` e `attach_color` em `gl_context.rs`
    guardam `GL_READ_FRAMEBUFFER_BINDING` e `GL_DRAW_FRAMEBUFFER_BINDING`
    (refpage gl4 `glGet`) e devolvem as duas depois de trocar o slot, de
    importar o anel e de soltá-lo. O `libretro.h` não diz se o frontend
    precisa preservar o estado GL do core entre chamadas (só que o FBO de
    `get_current_framebuffer` "could change every frame"): decisão nossa,
    não verificada na documentação.
  - **Resultado (teste do anel, com a validação do Vulkan):** Skies em
    OpenGL 826 de 900 com cor (quadros iguais aos do D3D12); Sunshine em
    OpenGL 584 de 600 (antes 130); SwanStation e Flycast em OpenGL 581 e
    554 de 600, sem mensagens da validação.
  - **Linux:** o `bind_write_slot` do `dma_buf` tem o mesmo padrão e não
    foi mexido (sem como testar aqui). Pendente no TASKS.
  - **No app (2026-12-06, 01:27, Skies em OpenGL):** anel 640x576 sem
    cópia, ritmo casado, fechamento limpo. O usuário viu uma tela branca
    antes do jogo, que antes não aparecia. É o próprio jogo: nos testes do
    anel, os primeiros ~140 quadros do Skies têm mais de 90 % dos pixels
    brancos em OpenGL, em D3D12 e na leitura pela CPU, e depois entra o
    "Presented by SEGA" sobre o branco. Antes da correção essa tela saía
    preta pelo defeito. O PCSX2 em D3D12 (The Bouncer) começa preto, sem
    quadro branco. O usuário confirmou os logos depois do branco.
- **2026-12-05 — wgpu 31 e Direct3D 12 v2** (pedido do dono do projeto:
  "faça as atualizações do vulkan e directx v2"; aguarda o teste no app).
  - **wgpu 30.0.2 → 31.0.1** (e `naga` 31.0.1 no `core-loader-desktop` e no
    `shader-slang`, que fixava `=30.0.2`). O `ash` fica na 0.38, que já é a
    última estável e a que o wgpu 31 usa. O `glow` 0.17 que o wgpu 30
    puxava saiu (fica só o 0.18). Mudanças pelo changelog do wgpu
    (v31.0.0):
    - `TextureFormat::is_srgb` virou `has_srgb_suffix` (só o nome, #9758);
    - `TextureDescriptor` e o do hal ganharam
      `texture_binding_view_dimension`: `None` deduz a dimensão como antes
      (#8014);
    - `create_texture_from_hal` ganhou `cleared`: passamos `true`, que
      repete o wgpu 30 (lá o `wgpu-core` passava fixo "não precisa
      limpar"; no 31 é `!cleared`, #10076). As imagens importadas são
      escritas por fora a cada quadro;
    - `vulkan::Instance::from_raw` ganhou `swapchain_kind` e `agility_sdk`:
      `VulkanSwapchainKind::Native` e `None`, o comportamento de antes
      (#8388);
    - a feature `VULKAN_EXTERNAL_MEMORY_DMA_BUF` saiu: o hal liga
      `VK_EXT_external_memory_dma_buf` sempre que a placa tem
      (`wgpu-hal` `vulkan/adapter.rs`), e o app confere a extensão pelo
      adaptador (`dmabuf_supported`, #10635).
    - Ganho que vem junto: no Windows o wgpu deixou de esperar a fence do
      acquire em Mailbox e Immediate (#10714), e corrigiu uma corrida do
      `Surface::configure` com a fila que podia derrubar o Vulkan (#10675).
  - **D3D12 v2** para o ParaLLEl PS2: detalhes na Fase 5 de
    `docs/ai-context/24-direct3d-por-core.md`.
  - **Matriz no worktree** (RTX 3060, sessão + processo filho + anel, 600
    quadros, validação do Vulkan com sincronização): Vulkan (PCSX2
    paraLLEl-GS e Vulkan, SwanStation, ParaLLEl N64, Beetle PSX HW,
    Mupen64Plus, Flycast, Dolphin), D3D12 (PCSX2 v2, Dolphin), D3D11
    (PCSX2, SwanStation, Flycast, Dolphin) e OpenGL (SwanStation, Flycast,
    Dolphin): 17 de 17, todos os quadros pelo anel, imagens conferidas. As
    únicas mensagens da validação já saíam com o wgpu 30 e são dos cores:
    `VUID-vkDestroyDevice-device-05137` no PCSX2 em Vulkan ao fechar e
    `VUID-vkCreateDevice-ppEnabledExtensionNames-01387` no Dolphin
    (`VK_EXT_full_screen_exclusive`). O tempo do app por quadro ficou entre
    0,62 e 1,42 ms; nos cinco cores Vulkan da matriz de 2026-12-03, entre 11 % e 21 % abaixo dela
    (não é medida controlada).
  - Fontes: [CHANGELOG do wgpu](https://github.com/gfx-rs/wgpu/blob/trunk/CHANGELOG.md),
    código do `wgpu-core` e do `wgpu-hal` 31.0.1, `libretro_d3d12.h`
    (libretro-common `master`), `GSDevice12.c` (`libretro/parallel-ps2`),
    Microsoft Learn (`ID3D12CommandQueue::Wait`,
    `ID3D12Fence::SetEventOnCompletion`).
- **2026-12-05 — Taxa do monitor pelo Windows (ritmo casado em jogo de 30
  quadros)** (aguarda o teste no app). Queixa do usuário: em Super Mario
  Sunshine (Dolphin, Vulkan) o movimento oscilava.
  - **Causa:** o `VblankEstimator` só conta os acquires
    (`get_current_texture`) que esperam pelo menos 2 ms. Num jogo de 30
    quadros por segundo a fila da tela nunca enche, e o acquire volta em
    cerca de 0,11 ms em Mailbox e Fifo, no Vulkan e no D3D12 (medido numa
    janela Win32 real, RTX 3060). O período nunca sai, o filho não casa e
    roda o core a 59,94 Hz num monitor de 59,79 Hz: sobra um quadro a cada
    ~7 s. Os D3D das 12:47 e 12:49 casaram só porque jogos de 60 quadros
    tinham alimentado o estimador antes.
  - **Correção:** `gpu/display_rate.rs` pede a taxa ao Windows, sem
    depender do jogo. A janela vai a `MonitorFromWindow` e
    `GetMonitorInfoW` (`szDevice`). `QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS)`
    lista os caminhos, e `DisplayConfigGetDeviceInfo(GET_SOURCE_NAME)` acha
    o caminho do monitor (`viewGdiDeviceName`). A taxa é o `vSyncFreq` do
    modo do alvo, ou o `refreshRate` do alvo (Microsoft Learn, páginas de
    `QueryDisplayConfig`, `DISPLAYCONFIG_PATH_INFO`,
    `DISPLAYCONFIG_VIDEO_SIGNAL_INFO` e `DISPLAYCONFIG_SOURCE_DEVICE_NAME`).
    A documentação não diz que `viewGdiDeviceName` e `szDevice` são o
    mesmo nome: **não verificado** nela, conferido na prática
    (`\\.\DISPLAY1` nos dois). A taxa é relida a cada 2 s, porque a janela
    pode trocar de monitor. Se o Windows não responder, vale a medida
    antiga. Recusado: `DwmGetCompositionTimingInfo`, cuja documentação não
    diz de qual monitor fala quando há mais de um (e pede `hwnd` nulo a
    partir do Windows 8.1).
  - **Teste** (janela real, anel, Sunshine em Vulkan): o Windows dá 59,790
    Hz (16,725 ms), o mesmo dos 16,726 ms que o estimador media; o filho
    loga "ritmo: casado com o monitor (16.725 ms; core pede 16.683 ms)"
    logo depois dos 59,94. Com `REEMU_PERF=1` o laço do filho fica em 16,73
    ms por volta. No app, alguns segundos ainda mostram quadros chegando com
    25 ou 41 ms em vez de 33 (p95 ~41 ms). A suspeita, não confirmada, é a
    variação do `retro_run` (média de 1 a 3 ms, pico de 4 a 29 ms).
- **2026-12-05 — Sombra nos cards gerais**. Pedido do usuário: a sombra
  que estava em teste no card "Adicionados recentemente" vai para os outros
  cards gerais, mas não para os cards de jogo nem para os cards de opção das
  Configurações.
  - **Uma constante só:** `CARD_SHADOW` (`styles/elevation.ts`) =
    `tokens.shadow8`, que o Fluent 2 indica para "raised cards"
    (<https://fluent2.microsoft.design/elevation>).
  - **Onde entra:**
    - todas as fileiras em card da Início (`featured`);
    - o card geral das telas com painel (`pagePanel.card`): telas internas
      das Configurações, Conquistas, Radar, Mensagens, Minha Rede e Rankings;
    - os destaques da Início sem jogos;
    - o convite da Alvanista no perfil.
  - **Onde não entra:** cards de jogo, os cards de opção das Configurações
    (hub e listas) e tudo que já está dentro de um card com sombra. O Fluent
    não fala de sombra sobre sombra; ficou sem para não embaçar o degrau
    (decisão nossa, não verificada na documentação).
  - **Conferido no Vite de teste (1366x768, temas `reemu` e `claro`):** a
    sombra calculada é a do `shadow8`, inteira e sem corte na borda de baixo
    do painel. `tsc -b` ok; vitest 680/680.
- **2026-12-05 — Dolphin em Vulkan/OpenGL corria no dobro da velocidade**.
  Relato do usuário: o Sunshine em Vulkan ficou acelerado.
  - **Causa, no código do core:** `retro_run` do `libretro/dolphin`
    (`Source/Core/DolphinLibretro/Main.cpp`, `master`).
    - No primeiro quadro o Dolphin manda `SET_SYSTEM_AV_INFO` com o fps
      do boot, 119,88 Hz em NTSC.
    - Ao assentar em 59,94 Hz ele manda só `SET_GEOMETRY`. O
      `SET_SYSTEM_AV_INFO` só volta quando a taxa cruza 50/60 Hz.
    - Resultado: o app seguia chamando o core a 119,88 Hz. No D3D11 e no
      D3D12 o core usa `SET_GEOMETRY` também no primeiro quadro, e o app
      ficava nos 59,94 do load.
  - **Correção (só no Dolphin):** depois de cada `SET_GEOMETRY`, o app relê
    o fps em `retro_get_system_av_info`. O `libretro.h` permite chamá-la a
    qualquer hora depois do `retro_load_game`, e no Dolphin ela devolve a
    taxa atual. Só o fps é relido; a taxa de áudio fica a última pedida.
  - **Teste da sessão** (anel, Sunshine em Vulkan): o log mostra `119.880 →
    59.940` logo depois do "Target refresh rate changed"; 1.200 de 1.200
    quadros pelo anel, 1.175 com cor.
  - **Efeito no D3D:** durante o boot o app segue os 119,88 do core até ele
    assentar, cerca de 2 s.
  - **No app (13:42, Sunshine em Vulkan):** a mesma troca `119.880 →
    59.940` aparece logo depois do "Target refresh rate changed". Nessa
    sessão não apareceu "ritmo: casado com o monitor". O filho casa quando
    recebe o período do monitor (teste da sessão com
    `REEMU_TEST_DISPLAY_US=16724`: casou logo depois dos 59,94). A
    suspeita, não confirmada, é o lado do app: era o primeiro jogo depois
    de o app reiniciar, e em Mailbox o `VblankEstimator` só soma quando o
    acquire espera pelo menos 2 ms. Sem o casamento, o filho segue o
    relógio do core (59,94), na velocidade certa. Às 13:52, no mesmo app,
    também não casou, então não é o primeiro jogo: no caminho do core
    Vulkan o app não publica o período (o D3D, no mesmo app, casou às
    12:47 e 12:49). A causa e a correção estão na nota "Taxa do monitor
    pelo Windows", acima.
- **2026-12-04 — Direct3D 12, Fase 4: Dolphin e ParaLLEl PS2 pela opção**
  (aguarda o teste no app; plano em `docs/ai-context/24-direct3d-por-core.md`).
  - **Dolphin:** "Direct3D 12" no seletor do app (`reemu_renderer=d3d12`).
    O filho responde `RETRO_HW_CONTEXT_D3D12` ao `GET_PREFERRED_HW_RENDER`
    (`libretro.h`).
  - **PCSX2:** `pcsx2_renderer=D3D12` entra em `D3D12_BY_OPTION`. O core
    fica na interface v1, que ele aceita (`d12_dev_present_rect`,
    `GSDevice12.c` do `libretro/parallel-ps2`).
  - **Flycast** segue sem D3D12 (Fase 0).
  - **Testes da sessão** (RTX 3060), pelo anel sem cópia e sem `REEMU_HW`:
    - Dolphin com Sunshine: 900 de 900 quadros, imagem certa e nenhuma
      mensagem da camada de depuração do D3D12;
    - PCSX2 com The Bouncer: 1.800 de 1.800, imagem certa e 4 avisos do
      próprio core ("This is OK");
    - com a validação e a sincronização do Vulkan: nenhum VUID nem
      SYNC-HAZARD.
  - **No app (2026-12-05):** Tenchu: Shadow Assassins (Wii) em D3D12 com
    a imagem certa, anel sem cópia, ritmo casado com o monitor e fechamento
    limpo. O PCSX2 em D3D12 também saiu com a imagem certa e fechamento
    limpo.
  - **Defeito do core visto no D3D11:** o Dolphin libretro nunca liga o
    logic op no D3D11 (um `else` dentro do `#ifdef __LIBRETRO__` em
    `D3DMain.cpp` engole a detecção), daí os avisos de blend state no
    Skies of Arcadia. Detalhes no doc 24.
  - **Falta:**
    - o resto do teste no app (pausa, save state, trocar de jogo, escala
      interna, GameCube em D3D12);
    - o Dolphin em AMD ou Intel, pelo RGB10A2 que ele declara numa textura
      RGBA8.
- **2026-12-04 — VSync na janela do jogo (issue #112)**. Relato: a imagem
  rasgava em tela cheia. A causa provável está na escolha do modo de
  apresentação, que era Mailbox → Immediate → FIFO. Pela documentação do
  wgpu 30 (`PresentMode`), o Mailbox só existe em "DX12 on Windows 10,
  NVidia on Vulkan and Wayland on Vulkan". Então, numa placa AMD ou Intel no
  Vulkan, o jogo saía em Immediate ("Tearing can be observed"). A placa de
  quem relatou não foi confirmada.
  - **Automático sem rasgo:** Mailbox, senão FIFO. FIFO não rasga e é o
    único modo que toda implementação Vulkan tem que oferecer (spec Vulkan,
    `VkPresentModeKHR`).
  - **Opção nova** "Sincronia vertical (VSync)" em Configurações › Sistema ›
    Opções:
    - Automática;
    - Ligada (FIFO);
    - Desligada (Immediate se houver, senão o modo com menor espera).
  - **Persistência:** migration `0027_video_vsync.sql`, `VideoConfig::vsync`
    (`VsyncMode`) e o comando `video_vsync_status`.
  - **Troca ao vivo:** `FrameProcessor::set_vsync` reconfigura a surface.
    `Surface::configure` pode ser chamado de novo e não pode haver
    `SurfaceTexture` viva (docs.rs wgpu 30), o que vale sob o mutex
    `AppState::gpu`, como no `set_hdr`.
  - **Fora da cópia entre máquinas**, como os nits do HDR: o que a tela
    aceita depende da placa e do driver.
  - `REEMU_PRESENT_MODE` continua mandando acima da opção.
  - **Testes:**
    - `vsync_preference_picks_present_mode` (pura);
    - no `hdr_surface_diagnostics` (ignorado, janela Win32 real, RTX 3060),
      a troca ao vivo deu FIFO, Immediate e Mailbox;
    - a cópia entre máquinas mantém o valor local.
  - **Interface:** `SelectBlock`, como os outros seletores da página, em
    pt-BR, en e es. Ordem "safest to riskiest" do Fluent 2
    (fluent2.microsoft.design, uso do RadioGroup).
  - **Não medido:** o atraso a mais da opção Ligada num jogo, e o rasgo numa
    placa AMD ou Intel.
- **2026-12-04 — Direct3D 12 no filho: Dolphin, fases 3a e 3b** (plano
  em `docs/ai-context/24-direct3d-por-core.md`, com os resultados e as
  fontes). `d3d12_context.rs` responde à interface D3D12 v1 do libretro
  (`libretro_d3d12.h`).
  - **3a, leitura pela CPU:** a cópia corre na fila do próprio core, contando
    com a promoção implícita COMMON → COPY_SOURCE (Microsoft Learn, *Using
    Resource Barriers*).
  - **3b, cópia zero até o Vulkan do app:** um anel de texturas
    compartilhadas e, por slot, dois fences compartilhados, `ready` e
    `free`. O app importa a memória como `D3D12_RESOURCE` e os fences como
    semáforos de linha do tempo (`VK_EXTERNAL_SEMAPHORE_HANDLE_TYPE_D3D12_FENCE_BIT`).
  - **Resultados** (RTX 3060, testes da sessão; validação do Vulkan com a de
    sincronização):
    - Sunshine e Muramasa com imagem certa e todos os quadros pelo anel em
      1×, 2× e 6×;
    - sem VUID nem SYNC-HAZARD.
  - **Defeito do próprio Dolphin:** a textura de saída é RGBA8, mas o
    `GetFormat()` herdado diz RGB10A2. A camada de depuração do D3D12 acusa a
    diferença; na NVIDIA a imagem sai certa, em AMD e Intel não foi
    verificado.
  - **Ainda não dá para escolher pelo app:** só com `REEMU_HW=d3d12`. O
    seletor é a Fase 4.
- **2026-12-04 — Dolphin em Vulkan no filho: superfície oculta e trava da
  fila** (aguarda o teste no app).
  - **Superfície oculta:** o Dolphin só cria a cadeia de troca dele se o
    `create_device` receber uma superfície (`DolphinLibretro/Video.cpp`).
    Agora ele recebe uma sobre uma janela oculta (`vk_surface.rs`,
    `VK_KHR_win32_surface`).
  - **Trava da fila:** `lock_queue`/`unlock_queue` travam a fila de verdade
    (`libretro_vulkan.h`).
  - **Seletor:** a opção Vulkan volta a aparecer para o Dolphin.

- **2026-12-10 — Transmissão ao vivo pelo Alvanista: decisões do cartão (PR
  5)**. Sexto PR da função (1, 2, 2b, 3, 4 e 5): como o cartão se comporta
  depois de um fim, com o check-in privado e com a janela na bandeja. Continua
  fora do alcance de qualquer usuário enquanto o Alvanista não ligar a
  transmissão.
  - O que entrou:
    - Um toque depois de um fim voluntário. O fim voluntário é o da própria
      pessoa (o motivo `host`) e o do prazo da bandeja; depois dele o cartão
      mostra o texto do fim e "Transmitir", e um toque consulta o plano e
      começa a transmissão se a resposta liberar. O toque vale 10 s
      (`START_INTENT_LIMIT`): se a resposta do plano demora mais, o cartão fica
      pronto e nada começa. Uma recusa mostra o bloqueio dela e nada começa
      depois. Um fim por falha segue com "Tentar de novo" e dois toques.
    - O seletor de visibilidade do check-in, no painel do Meu Log, em privado, é
      a última parada local do portão (`visibilityPrivate`), sem pedido ao
      servidor. O cartão mostra o texto e, só com o seletor em privado, o botão
      "Ir à visibilidade", que leva o foco ao seletor. Gravar a preferência
      escreve o arquivo primeiro e só então a memória, e relê o portão. Uma troca
      de verdade da visibilidade manda a sincronização da sessão na hora, em
      segundo plano; a sincronização leva sempre o valor do seletor. No ar,
      trocar para privado não encerra a transmissão no ReEmu: um servidor que
      aplica a visibilidade torna o cartão privado e a encerra com `host`.
    - A janela na bandeja com a transmissão no ar (só pelo botão de minimizar,
      com "Minimizar para a bandeja" ligada, que vem desligada): o jogo fica
      pausado, a transmissão segue com o último quadro e silêncio, e o sistema
      mostra uma notificação (`tauri-plugin-notification`, textos em português,
      inglês e espanhol pelo comando `live_set_notice_labels`). Passados 10 min
      (`BACKGROUND_LIMIT`, contados de quando a janela some, desarmados ao
      voltar, um prazo novo a cada ida) a transmissão é encerrada com `live/end`,
      a causa `backgroundTimeout`, o texto do fim no cartão e uma segunda
      notificação, pedida depois do `live/end` e da parada da mídia. Uma
      transmissão que começa com a janela na bandeja arma o prazo e avisa no
      começo. Com uma decisão pendente o relógio do prazo fica parado.
    - O documento 33 e o `TASKS.md` descrevem o portão, os prazos, a seção da
      bandeja, os limites e o que não foi verificado.
  - Ordem de lançamento: o seletor só alcança um cartão que já existe num
    Alvanista que aplica a visibilidade enviada na sincronização. Essa mudança
    estava num pull request do repositório do Alvanista e não estava em
    produção; uma versão do ReEmu com o seletor só deve sair depois dela.
  - Como foi validado: a ponta a ponta local, no aplicativo de verdade, no commit
    anterior às correções feitas depois da revisão do PR: build de depuração com
    a interface embutida, instância de teste com pasta de dados e serviço de
    chaveiro próprios, um Alvanista de teste local (que aplica a visibilidade da
    sincronização e encerra uma transmissão cujo cartão vira privado) e o
    servidor de teste local. Nada falou com o Alvanista de produção.
    - A primeira partida: no ar 2,3 s depois do toque.
    - Um toque depois de "Encerrar": o cartão mostrou "Você encerrou a
      transmissão" e "Transmitir", e um toque pôs a transmissão no ar de novo em
      2,6 s, uma transmissão nova no mesmo cartão.
    - O seletor em privado no ar: a sincronização saiu no mesmo segundo da troca
      e foi aplicada (`friends` para `private`); o Alvanista de teste local
      encerrou a transmissão com `host` 0,8 s depois da sincronização, e o
      aplicativo mostrou o fim cerca de 1 s depois da troca, com "Você encerrou
      a transmissão" e "Transmitir".
    - Um toque com o seletor em privado: o bloqueio e nenhum pedido ao servidor;
      "Ir à visibilidade" pôs o foco no seletor; trocá-lo para `friends` mandou
      a sincronização na hora (`private` para `friends`, aplicada) e o cartão
      voltou a pronto.
    - A bandeja, voltando antes do prazo: a notificação foi pedida no mesmo
      segundo em que a janela sumiu, e o registro de notificações do Windows a
      deu como entregue nesse segundo, com a identidade do PowerShell, como um
      build de depuração faz. 69 s na bandeja, no ar o tempo todo a 56 kbps
      (quadros repetidos e silêncio, jogo pausado), com o caminho de mídia pronto
      no servidor de teste local; um clique no ícone da bandeja trouxe a janela
      de volta, ainda no ar. Uma segunda ida à bandeja deu uma segunda
      notificação.
    - A bandeja até o prazo não foi concluída nessa rodada: duas tentativas
      foram interrompidas de fora do teste, aos 4 min 39 s e aos 6 min 49 s na
      bandeja, com a transmissão no ar o tempo todo nas duas.
    - Uma quarta rodada, no mesmo dia, no mesmo arranjo e já no código com as
      correções feitas depois da revisão (o que veio depois dele na branch é um
      comentário de código e documentação):
      - A bandeja até o prazo: no ar 2,7 s depois do toque; minimizar escondeu a
        janela e a notificação "você continua no ar" foi pedida no mesmo
        segundo; 5 min 2 s depois a janela voltou da bandeja e foi minimizada de
        novo, fora do roteiro do teste, e a segunda ida teve a própria
        notificação (entregue nesse segundo, pelo registro do Windows) e o
        próprio prazo: cada ida à bandeja tem a sua notificação e o seu prazo. O
        prazo venceu 600 s depois da última ida (na resolução de um segundo do
        log): o `live/end` saiu e foi respondido com 204, o publicador terminou,
        o processo do FFmpeg sumiu e o caminho de mídia sumiu do servidor de
        teste local. A notificação de "encerrada" foi entregue 51 ms depois da
        resposta do `live/end`. Com a janela ainda escondida, o cartão já dizia
        "A transmissão foi encerrada porque o ReEmu ficou em segundo plano" com
        "Transmitir". No ar o tempo todo na bandeja, cerca de 15 min ao todo, a
        56 kbps (quadros repetidos e silêncio, jogo pausado).
      - Restaurar depois do prazo: o clique no ícone da bandeja trouxe a janela
        de volta com o mesmo cartão; um toque em "Transmitir" pôs uma
        transmissão nova no ar em 2,3 s, e "Encerrar" deu "Você encerrou a
        transmissão" e "Transmitir".
      - Os 10 s do toque único: com a resposta do plano atrasada 12 s no
        Alvanista de teste local, o toque não iniciou nada; 12 s depois o cartão
        estava pronto de novo e nenhum `live/start` foi enviado.
      - O seletor contra um servidor que não aplica a visibilidade enviada: com
        o seletor em `friends` e o cartão da sessão privado (o Alvanista de teste
        local ajustado para ignorar a visibilidade da sincronização), o toque
        leu o plano, mandou a sincronização (ignorada) e o `live/start` foi
        recusado com 409 `visibility_private`; o cartão mostrou "Seu check-in
        está privado, e transmissão privada não existe" sem botão, e nada
        começou. Não há caminho adiante para essa sessão: é o caso da ordem de
        lançamento. Na mesma sessão, com a visibilidade aplicada de novo, o
        seletor em privado bloqueou o cartão com "Ir à visibilidade", o seletor
        em `friends` mandou a sincronização (`private` para `friends`, aplicada)
        e o cartão voltou a pronto, e um toque pôs a transmissão no ar em 2,3 s.
      - O botão só com o seletor em privado foi visto nas duas situações:
        presente quando o próprio seletor está em privado, ausente quando o
        bloqueio vem da recusa do servidor com o seletor em outro valor.
  - Conferido, no commit com as correções feitas depois da revisão: `cargo test
    -p reemu-desktop -- live:: system::` com 254 passando e 10 ignorados; `cargo
    test -p reemu-desktop gamelog::` com 16 passando; `cargo clippy -p
    reemu-desktop --all-targets -- -D warnings` limpo; `cargo fmt --check`
    limpo; `pnpm --filter app-desktop test` com 779 passando em 79 arquivos;
    `tsc --noEmit` limpo; o lint só com os avisos que já existiam.
  - Limites conhecidos:
    - O prazo e os avisos só cobrem a bandeja: com "Minimizar para a bandeja"
      desligada, uma janela minimizada para a barra de tarefas com a transmissão
      no ar não ganha aviso nem prazo.
    - O aviso "você continua ao vivo" pode sair com a transmissão ainda
      começando e promete 10 min seja qual for o tempo que o plano ainda tem.
      Se a transmissão acaba por outro motivo na bandeja, nenhum segundo aviso
      diz isso.
    - Tocar na notificação não faz nada, e `show` sem erro não prova que ela
      apareceu (no Windows e no macOS o plugin descarta o resultado). Num build
      de `target\debug`, a do Windows sai com a identidade do PowerShell.
    - Se o ícone da bandeja não puder ser criado, o jogo já foi pausado: a
      janela fica minimizada e a transmissão fica no ar com um quadro parado,
      sem aviso nem prazo.
    - Trocar o seletor para privado no ar não avisa antes, e o cartão diz que a
      pessoa encerrou a transmissão. Contra um servidor que não aplica a
      visibilidade, o seletor não alcança um cartão que já existe (a quarta
      rodada viu o início ser recusado com `visibility_private` e o cartão
      mostrar o bloqueio sem botão).
    - Quando o seletor sai de privado, o cartão guarda o texto do bloqueio de
      privado (já sem o botão) até a resposta do plano chegar: com a resposta
      atrasada 12 s, o texto ficou esses 12 s; com o servidor respondendo na
      hora, o cartão mudou no mesmo segundo.
    - Os 10 s do toque único não aparecem no cartão.
  - Não verificado:
    - A notificação na tela (foi confirmada pelo registro do Windows, não a
      olho), num build instalado com o nome do próprio aplicativo, o que um
      clique nela faz, a assistência de foco e a tela cheia.
    - Duas das correções feitas depois da revisão só têm testes automáticos: o
      seletor como a última parada local e a preferência guardada na memória só
      depois de gravada.
    - A bandeja e a notificação no Linux (a primeira compilação da dependência
      nova é a CI do PR) e no macOS.
    - O foco movido ao seletor com um leitor de tela ou um controle.
    - Qualquer coisa contra o Alvanista de produção.
- **2026-12-10 — Transmissão ao vivo pelo Alvanista: o cartão e a
  documentação (PR 4)**. Último dos cinco PRs (1, 2, 2b, 3 e 4): o que a pessoa
  vê e usa. A função continua fora do alcance de qualquer usuário enquanto o
  Alvanista não ligar a transmissão: o cartão só aparece dentro de um jogo e
  quando o perfil da conta diz que o plano inclui transmissão.
  - O que faz e o que não faz:
    - O cartão "Transmitir ao vivo" (`LiveBroadcastCard`), no painel do Meu
      Log, montado só com jogo aberto. Antes de começar ele mostra o que o
      plano permite (o tempo por transmissão, o que resta hoje ou "sem
      limite"); depois, o estado enquanto começa, o relógio (o que falta quando
      o servidor marca um fim, o tempo no ar quando não marca), quantas pessoas
      assistem e o motivo de cada fim. Cada bloqueio tem o seu texto, e os que
      têm saída têm botão: autorizar a conta de novo, ver os planos, tentar de
      novo, ir até a preferência de check-in automático.
    - A interface se inscreve no evento de estado antes de pedir o estado, e o
      painel relê os fatos ao abrir.
    - Sons e avisos (`useLiveNotices`, montado no layout raiz): um tom e um
      aviso ao entrar no ar, 30 s antes do corte e ao terminar, conforme as
      preferências de sons e de avisos. O aviso dos 30 s é marcado pela hora em
      que o servidor corta (`ends_at`), não por um relógio local. Reconectar
      não conta como começo nem como fim.
    - Os textos em português, inglês e espanhol.
    - `REEMU_KEYRING_SERVICE`, só em build de depuração, troca o nome do
      serviço do chaveiro do sistema. A pasta de dados própria de uma instância
      de teste não isola o chaveiro, e sem isto conectar uma conta de teste
      sobrescreve a conta de quem desenvolve. Vazia, ou igual ao nome real em
      qualquer caixa, a variável conta como não definida; um build de
      lançamento não a lê.
    - A documentação: `docs/ai-context/33-transmissao-ao-vivo-alvanista.md`,
      a linha dele no índice, e as frases deste histórico que a revisão do PR
      anterior apontou.
    - Corrigido depois da revisão do PR inteiro, antes de integrar:
      - gravar a preferência de check-in automático relê os fatos da
        transmissão (`gamelog_set_prefs` chama
        `live::notify_gamelog_prefs_changed`), e o cartão sai do bloqueio ou
        volta a ele na hora;
      - a cada troca de fase, o foco que estava no cartão fica nele;
      - a linha de fase é uma região `role="status"` só, sempre presente,
        para que a troca seja anunciada;
      - um botão do cartão fica sem efeito por 600 ms depois do toque, para
        que um segundo toque imediato não faça o contrário do primeiro;
      - o relógio passa a `h:mm:ss` de uma hora em diante;
      - o título do cartão em inglês virou "Live broadcast";
      - o nome do serviço real do chaveiro em outra caixa conta como não
        definido;
      - os testes da oferta da página não dependem mais do ambiente (a vista é
        conferida contra uma base fixa do site), e um teste cobre a data de
        volta da cota do mês.
    - Não faz: escolha de qualidade, microfone ou gravação; os parâmetros
      recomendados pelo servidor não são lidos; jogos desenhados pela placa de
      vídeo não transmitem, e o cartão diz isso.
  - Como foi validado: a ponta a ponta local, no aplicativo de verdade, antes
    das correções da revisão: build de depuração com a interface embutida,
    instância de teste com pasta de dados e serviço de chaveiro próprios,
    máquina Windows, um jogo de NES (e um de PS1 na medida de custo), um
    Alvanista de teste local (que imita as rotas de parceiro, com as respostas
    copiadas do contrato) e o servidor de teste local. A máquina estava em uso
    por outros trabalhos durante as medidas. Com ela rodaram pela primeira vez
    as portas reais da sessão, os comandos chamados pela interface, o evento, o
    dono do trabalho de fundo, o aviso da conta e a saída com uma transmissão
    da sessão no ar. Nada falou com o Alvanista de produção.
    - Começar, ficar no ar e encerrar pelo botão: no ar 4 s depois do toque;
      um leitor de navegador recebeu 1280x720 a 30 quadros por segundo, 0
      perdidos; o cartão contou o espectador.
    - Corte por tempo: o tom de aviso tocou 30 s antes do fim, ao segundo; o
      cartão mostrou o motivo; nenhum `live/end` saiu depois do corte.
    - Sair do jogo com a transmissão no ar: o `live/end` chegou ao servidor
      antes do fim da sessão de jogo.
    - Sair do aplicativo com a transmissão no ar: o processo saiu em 0,5 s,
      com o `live/end` enviado e nenhum codificador sobrando.
    - Fechar a janela com a transmissão no ar: sem "manter em segundo plano",
      o aplicativo saiu e o `live/end` foi 33 ms depois do fechamento; com
      ela, o jogo descarregou, o `live/end` foi em 23 ms e o aplicativo ficou
      na bandeja.
    - Minimizado na bandeja com a transmissão no ar: o jogo pausou, como já
      pausava, e a transmissão seguiu no ar com o último quadro; a bandeja
      mostrou "Transmissão ao vivo"; sair por ela encerrou com `live/end`, e o
      processo saiu em 0,5 s.
    - O servidor de teste local congelado por 14 s: absorvido, sem mudança de
      estado e sem pedido novo. Congelado por 28 s: "Reconectando" aos 24 s,
      um segundo pedido de abertura, a troca de publicador e de volta ao ar
      com o mesmo processo do codificador.
    - A renovação da credencial no plano sem limite, com uma credencial de
      320 s: o segundo pedido saiu 300 s depois do primeiro (o piso de 5 min;
      só pela antecedência ele sairia aos 20 s), a troca de publicador não
      tirou a transmissão do ar, e o publicador antigo terminou com 0 pacotes
      descartados. Uma
      renovação que o servidor não estende: um pedido só, um aviso no log,
      nenhuma troca, e a transmissão seguiu no ar.
    - O servidor encerra e o ReEmu fica sabendo pela consulta de estado: a
      transmissão terminou com o motivo do servidor, sem tentar reconectar e
      sem `live/end`.
    - A reconexão depois de o servidor encerrar: com a resposta dentro da
      janela, ela trouxe outra transmissão, o `live/end` saiu 2 ms depois e a
      fechou, e o fim foi conexão perdida; com a resposta depois da janela, a
      transmissão terminou sem `live/end`, e a que ficou pendente no servidor
      foi assumida e posta no ar pela tentativa seguinte, dentro de um minuto.
    - Quatro recusas do servidor (cartão privado, limite do dia, servidor
      cheio, transmissões pausadas): o texto certo de cada uma, um pedido
      cada.
    - O check-in automático desligado: o cartão explicou e levou o foco à
      preferência, e nenhum pedido saiu para o servidor. Conectar a conta com
      o painel aberto fez o cartão aparecer sozinho.
    - O custo no jogo, com `REEMU_PERF=1` (uma linha por segundo, quatro
      janelas de cerca de um minuto alternando no ar e fora), pela mediana da
      média de render por segundo: no NES, a 60 quadros por segundo, 2,15 ms e
      2,17 ms no ar contra 2,04 ms e 2,05 ms fora; no PS1, a 30 quadros por
      segundo, 2,48 ms e 2,46 ms no ar contra 2,28 ms e 2,42 ms fora; 0
      quadros perdidos nos dois.
    - Nos 12 arquivos de log do aplicativo de todas as sessões da ponta a
      ponta (2191 linhas): nenhuma credencial de publicação, token da conta,
      `Bearer`, endereço ou porta de publicação, detalhe de ICE ou de SDP, nem
      identificador de caminho. A única linha que fala de WHIP é o aviso de
      que o recurso não foi apagado, sem endereço.
    - O Alvanista de teste local faz três coisas que o servidor de verdade não
      faz do mesmo jeito: derruba o publicador pela interface de controle do
      servidor de teste local; atrasa só a resposta de uma rota, processando o
      pedido na chegada, para reproduzir a reconexão que responde tarde; e
      conta os espectadores pelos leitores do servidor de teste local.
    - Depois das correções da revisão, uma segunda rodada curta no aplicativo,
      no commit delas e com o mesmo arranjo. Gravar a preferência de check-in
      automático com o painel aberto levou o cartão ao bloqueio sem pedido ao
      servidor, e de volta a "Transmitir" com uma consulta ao plano, sem
      reabrir o painel. O foco passou do botão tocado para o que entra no
      lugar dele nas três trocas, sem cair fora do cartão, e um segundo toque
      200 ms depois do primeiro não fez nada. A linha de fase é uma região só,
      vazia e sem altura no ar. Fechar e reabrir o painel depois de encerrar
      manteve o motivo do fim. Ao sair do aplicativo com a transmissão no ar,
      o DELETE do recurso saiu e foi respondido antes de o processo terminar,
      em 0,4 s; a resposta foi 404, que o cliente aceita, porque o Alvanista
      de teste local derruba o caminho ao receber o `live/end`. O log dessa
      rodada também não tem nenhum dos segredos conferidos acima.
    - Testes automáticos, depois das correções: `cargo test -p reemu-desktop
      live::` com 219 passando, 0 falhando e 10 ignorados; os do chaveiro e os
      do Meu Log tocados pela correção passando; no Vitest, os 66 testes do
      arquivo do cartão passando.
  - Limites conhecidos:
    - Um corte abaixo de cerca de 24 s não é percebido pelo ReEmu: o
      publicador o absorve. Acima disso a reconexão começa, e a janela dela é
      de 30 s.
    - Cada troca de publicador, na renovação ou na reconexão, custa a quem
      assiste uma reconexão do leitor. Na bancada, um leitor que não reconecta
      sozinho parou de receber na troca.
    - Quando a resposta de uma reconexão chega depois da janela de 30 s e o
      servidor já tinha encerrado a transmissão, esse pedido abriu outra: o
      ReEmu termina sem `live/end` (a rota não nomeia a transmissão), o cartão
      diz só "A transmissão terminou", e a pendente fica no servidor até o
      corte dele ou até o próximo "Transmitir", que a assume. Nenhuma regra
      nova entrou no cliente para isso.
    - Minimizar para a bandeja com a transmissão no ar pausa o jogo e mantém a
      transmissão: quem assiste vê o último quadro parado até a pessoa voltar
      ou encerrar.
    - Os limites da sessão continuam os da entrada do PR 3; o documento 33
      junta todos.
  - Não verificado:
    - Qualquer coisa contra o Alvanista de produção: as rotas, o que o
      servidor de mídia de produção faz numa troca de publicador e com um
      publicador cuja credencial venceu, como e quando ele corta uma
      transmissão pendente, a mesma conta em duas máquinas, a página de
      assistir depois de uma troca.
    - Uma queda de rede de verdade: a bancada congelou o servidor de teste
      local, e o Alvanista de teste local continuou respondendo.
    - O relógio local adiantado, e instalar uma atualização com a transmissão
      no ar.
    - O caminho de vídeo por canvas na medida de custo.
    - A troca do serviço do chaveiro num build de lançamento: a leitura da
      variável está atrás de `debug_assertions`, e os testes rodam em
      depuração.
    - Das correções feitas depois da revisão, o relógio com horas e o nome do
      serviço real do chaveiro em outra caixa só têm testes automáticos. A
      linha de fase não foi ouvida num leitor de tela, e o foco não foi
      exercitado com um controle de verdade.
    - O fechamento do aplicativo com um DELETE que demora a responder.
    - Linux e macOS fora da CI; a máquina de uma placa de vídeo só, agora que o
      cartão mostra a marca de jogo desenhado pela placa como bloqueio.
- **2026-12-07 — Transmissão ao vivo pelo Alvanista: sessão e permissão
  (PR 3)**. Quarto dos cinco PRs (1, 2, 2b, 3 e 4): a sessão com o Alvanista
  em volta da mídia dos PRs anteriores. Nada disto é alcançável por um
  usuário: não há cartão nem tela, e a interface é do PR 4.
  - O que faz e o que não faz:
    - A conexão com o Alvanista pede a permissão `live`, e o perfil traz
      `entitlements.live`. As recusas das rotas de transmissão que têm código
      próprio chegam a quem chama com o corpo, para o código dizer o motivo.
    - O cliente das rotas de transmissão (`live/api.rs`): consulta o que o
      plano permite, abre (o mesmo pedido serve à reconexão e à renovação da
      credencial), consulta a transmissão em andamento e encerra. Cada recusa
      do servidor vira um motivo com nome; um par de status e código fora da
      tabela vira "indisponível".
    - A máquina de estados (`live/machine.rs`) é pura: não chama rede, não lê
      relógio e não registra nada; o tempo entra em cada chamada. Ela decide
      as fases, os bloqueios locais (sem jogo carregado ou sem transmissão no
      perfil, uma permissão que falta, check-in automático desligado, jogo
      desenhado pela placa de vídeo, sem FFmpeg, jogo fora do catálogo), que
      nunca consultam o servidor, os bloqueios que vêm do servidor e as causas
      de fim. O que alguém mexendo ali precisa saber:
      - A reconexão e a renovação trocam o publicador nas mesmas portas, com o
        codificador rodando.
      - Depois de uma desconexão a reconexão tem 30 s, com uma tentativa nova
        a cada 3 s; vencida a janela, o `current` decide, e uma transmissão
        ainda aberta no servidor é encerrada com `live/end`.
      - Um fechamento do publicador até 10 s depois de uma troca que falhou é
        consequência da troca e termina como conexão perdida; fora disso é a
        sessão de mídia que fechou, e a transmissão termina só aqui.
      - A resposta de abertura que chega depois de o usuário desistir é
        descartada, sem `live/end`.
      - A renovação da credencial, só no plano sem limite, sai 5 min antes do
        fim da validade e nunca antes de 5 min depois de a credencial em uso
        entrar em uso. Ela só troca por uma credencial que acabe depois da em
        uso, comparando as duas horas como o servidor as mandou; uma que não
        rende mais é uma renovação que falhou, e a seguinte sai 30 s depois,
        só se a credencial em uso ainda valer nesse instante pelo relógio
        local; vencida, não há nova tentativa.
        Uma troca que dá certo apaga a falha da troca anterior.
      - Um fim fica até alguém agir: uma releitura dos fatos só o troca por
        uma parada local e não consulta o plano; só o "tentar de novo"
        consulta. Uma resposta antiga da consulta ao plano é descartada quando
        quem deixou a fase foi uma tentativa de transmitir, e só reabre o
        portão quando ele foi consultado depois dela.
      - Uma resposta de reconexão ou de renovação com outra transmissão (o
        servidor já tinha encerrado a desta, e o pedido abriu uma nova) não
        vira troca: o `live/end` fecha a nova e a transmissão termina, como
        conexão perdida na reconexão e como fim do servidor na renovação. Uma
        resposta do `current` com outra transmissão conta como nenhuma.
    - O condutor (`live/session.rs`): uma tarefa só é dona da máquina, do
      codificador e da tentativa em curso. Cada tentativa tem uma geração e um
      cancelamento, e a resposta de uma tentativa antiga nunca chega à nova.
      Uma chamada de mídia por vez, e o laço continua atendendo comandos
      enquanto ela roda. Uma partida cancelada é esperada até voltar, nunca
      largada (um aviso no log aos 3 s). Os fatos (jogo em curso, preferência
      do check-in, placa de vídeo, FFmpeg) são lidos fora do laço e ordenados
      por um contador, para que uma leitura antiga não reabra a transmissão
      depois de o jogo fechar. Cada chamada ao servidor tem teto de 60 s.
    - Encerrar: o botão chama `live/end` com orçamento de 2 s e para a mídia
      sem esperar o servidor de mídia apagar a sessão. Descarregar o jogo e
      instalar uma atualização encerram a transmissão antes da sessão de
      jogo. A saída do aplicativo dá a `live/end` um orçamento de 1 s, espera
      o DELETE e tem teto de 2 s para o conjunto.
    - Os comandos (`live_state`, `live_start`, `live_end`, `live_open_page`),
      o evento `live-state-changed` e os tipos gerados para a interface. O
      estado só oferece a página (`can_open_page`) quando o endereço é do
      site, o mesmo critério do comando que a abre. Sem banco local o serviço
      não existe: o estado é "indisponível", começar e encerrar não fazem
      nada e abrir a página falha.
    - O trabalho de fundo fica seguro enquanto a transmissão está no ar,
      pedido e solto por uma thread própria: pedir ou soltar redesenha a
      bandeja na thread principal, que na saída está esperando o condutor.
    - Conectar e desconectar a conta avisam a transmissão, que relê os fatos.
    - Os resíduos do endurecimento fechados nesta parte: o DELETE quando um
      201 vem com resposta recusada; a partida cancelada não espera mais o
      DELETE; a proteção para recurso antigo e novo com a mesma URL; os
      testes do protocolo de desistência da troca, da falha ao iniciar o
      publicador novo e do cancelamento por fase; e a regra da janela de
      medida do som (uma janela que não vale, sozinha entre janelas contadas,
      é pulada e mantém a sequência; a segunda seguida zera).
    - Não faz: cartão, textos, sons e avisos (PR 4); nada alcançável por um
      usuário; os parâmetros recomendados pelo servidor não são lidos (o
      codificador usa os do ReEmu).
  - Como foi validado: testes com respostas simuladas em memória e portas
    falsas; nada falou com um servidor do Alvanista, nem de teste nem de
    produção. No aplicativo de verdade só o que o gatilho de desenvolvimento
    alcança, contra o servidor de teste local, em build de depuração, numa
    instância isolada sem conta. O instrumento de medida fica fora do
    repositório.
    - Jogo de NES, 60 s no ar, troca de publicador aos 25 s, máquina sem
      outra carga: nas cinco linhas de estatística, quadros repetidos 0,
      descartados 0, descartes de som 0, silêncio 2880 quadros (só o da
      partida), pacotes locais descartados 0, faltando 0, envios recusados 0,
      carimbados pela chegada 0. Os dois publicadores terminaram com 0
      descartados, 0 faltando, 0 recusados e 0 carimbados pela chegada; o
      mesmo processo do codificador antes e depois da troca. Descarregar o
      jogo levou 0,3 s, sem codificador sobrando e com o caminho fora do
      servidor de teste local um segundo depois; o aplicativo saiu em 0,4 s.
    - A mesma sessão com outra compilação pesada rodando na máquina mostrou
      quadros repetidos (até 28), descartados (até 47), descartes de som (3705
      quadros) e silêncio (8161) nos primeiros 36 s, depois parados. O core
      rodou a 60,1 quadros por segundo o tempo todo; o que engasgou foi o laço
      de apresentação da janela (até 30 quadros perdidos num segundo, 170 ms
      para obter a textura), já antes de a transmissão começar. Com os
      binários da parte anterior, sob a mesma carga já mais leve, o começo
      também engasgou (6 repetidos, 13 descartados). É carga da máquina sobre
      a janela do jogo, não a transmissão (ver os limites).
    - Jogo europeu de GameCube (o mesmo da entrada do endurecimento), 130 s:
      os descartes de som chegam a 51 705 na primeira linha de 10 s e ficam
      nesse valor nas nove seguintes (mais 105 uma vez, quando outra
      compilação começou na máquina); silêncio parado em 2880; carimbados
      pela chegada 0 nas treze linhas. Com a regra anterior o número era
      52 048 e parado: a regra nova da janela não mudou o acerto.
    - Fechar o aplicativo com a transmissão do gatilho no ar, depois de 30 s:
      o processo saiu 1,0 s depois do pedido, nenhum codificador ficou, e o
      caminho saiu do servidor de teste local em 1,2 s. Isto exercita a função
      de saída e o seu teto com o serviço parado; a saída da sessão (com
      `live/end` e o DELETE esperado) não rodou.
    - Sair do aplicativo sem jogo, três vezes, intercalando com os binários da
      parte anterior: de 0,21 a 0,35 s nas duas.
    - Nos registros das sessões: nenhuma credencial ICE, fingerprint,
      candidato, bearer, caminho WHIP, porta ou identificador de caminho.
    - Testes automáticos: `cargo test -p reemu-desktop live` com 240
      passando, 0 falhando e 10 ignorados no último commit de código desta
      parte.
  - Limites conhecidos:
    - A transmissão leva o que a janela do jogo apresenta: carga na máquina
      que engasga a janela aparece como quadros repetidos e descartados e
      como descartes de som (as medidas acima).
    - A validade da credencial é medida contra o relógio de parede local. Com
      o relógio adiantado em quase a validade inteira, a transmissão sem
      limite troca de publicador a cada 5 min (o piso), e cada troca congela
      quem assiste; com o relógio atrasado em mais de 5 min, a renovação sai
      depois do vencimento real. A correção de raiz (medir contra a data da
      resposta, ou o servidor mandar a duração) não foi feita.
    - Uma queda que dura mais que a espera do servidor pelo sinal encerra a
      transmissão: quando o servidor já a encerrou, o pedido de reconexão
      abre outra. Se a resposta chega dentro da janela de 30 s, o ReEmu fecha
      essa e termina; se chega depois, o ReEmu já desistiu e a descarta sem
      ler, a transmissão que o pedido abriu fica pendente no servidor, sem
      vídeo, até ele cortá-la por nunca ter começado (cerca de 60 s: janela
      de 60 s, conferida a cada 5 s, lida do código do servidor e não
      exercitada contra produção), e o cartão
      mostra o fim pelo servidor (o genérico, quando o `current` já mostra a
      nova) em vez de "conexão perdida". Recomeçar pede um toque.
    - Uma nova tentativa menos de 60 s depois de uma partida abandonada pode
      receber a mesma transmissão pendente, com o que sobrou da janela, e
      terminar como nunca iniciada.
    - Um `live/end` que o ReEmu parou de esperar pode chegar depois de uma
      abertura mais nova da mesma conta e encerrá-la: a rota não nomeia a
      transmissão.
    - Depois de desconectar a conta, uma leitura do plano que estava em curso
      pode voltar por até 5 min.
    - A resposta da partida muda a vista (endereço da página, limites) sem
      evento; a interface a recebe no evento seguinte.
    - Dois pontos do laço do condutor não têm teto, por decisão: a volta de
      uma partida cancelada (com aviso no log aos 3 s) e a parada local da
      mídia.
    - Um pânico dentro do laço do condutor encerra o serviço em silêncio.
    - O evento de estado só não espera a thread principal enquanto a
      característica `tracing` do Tauri estiver desligada; ligada, a saída
      pela bandeja com a transmissão no ar volta a travar até o teto.
    - Os parâmetros recomendados pelo servidor não são lidos.
    - A proteção para recurso antigo e novo com a mesma URL tem um espelho
      sem tratamento: quando a URL nova é igual à em uso, uma troca
      abandonada, uma partida que falha e um 201 recusado durante a troca
      apagam a URL compartilhada.
    - O som não segue uma fonte fora da taxa cujas paradas deixam duas
      janelas de medida seguidas sem valor (um engasgo com período menor que
      duas janelas).
  - Não verificado:
    - As portas reais da sessão (o codificador de verdade atrás do condutor,
      a sessão de jogo de verdade, o cliente do Alvanista pelo estado do
      aplicativo), os comandos chamados pela interface, o evento, o dono do
      trabalho de fundo dentro do aplicativo, o aviso da conta e o teto da
      saída com uma transmissão da sessão no ar: só rodam na ponta a ponta
      com um Alvanista de mentira, no PR 4.
    - Qualquer coisa contra o Alvanista de produção: as rotas, o que o
      servidor faz numa troca de publicador e quando a credencial vence, a
      mesma conta em duas máquinas.
    - Um `live/end` que o cliente parou de esperar chegando ao servidor
      depois de uma abertura mais nova da mesma conta.
    - Sair pela bandeja com a transmissão no ar.
    - Os três comportamentos corrigidos no fim desta parte (o piso da
      renovação, a releitura que mantém o fim, a resposta com outra
      transmissão) só têm teste de máquina; nenhum rodou contra um servidor.
    - Se o codificador filho sobrevive ao processo quando o teto da saída
      vence antes da parada local.
    - Se reiniciar depois de instalar uma atualização passa pelo caminho de
      saída do aplicativo.
    - Como o servidor de produção corta um publicador (fechando a sessão de
      mídia ou em silêncio) e se o derruba quando a credencial vence; quanto
      o ReEmu demora para perceber uma queda de rede de verdade.
    - Linux e macOS fora do CI; a máquina de uma placa de vídeo só.
- **2026-12-07 — Transmissão ao vivo pelo Alvanista: endurecimento antes da
  sessão (PR 2b)**. Entre o PR 2 e o PR 3: o que o PR 2 deixou para a camada
  de sessão e que não depende dela, e a troca do publicador sem reiniciar o
  codificador. Nada disto é alcançável por um usuário: só pelo gatilho de
  desenvolvimento, em build de depuração (`cfg!(debug_assertions)`), com
  `REEMU_LIVE_DEV_WHIP_URL` (o recurso WHIP para onde transmitir) e
  `REEMU_LIVE_DEV_SWAP_AFTER_SECS` (quantos segundos depois do primeiro
  `Connected` a transmissão troca o publicador, uma vez, para o mesmo
  endereço). Em build de lançamento as duas são ignoradas.
  - O que faz e o que não faz:
    - O publicador carimba cada pacote pelo tempo de mídia: a origem (o tempo
      zero do alimentador, o instante em que o FFmpeg abriu as duas entradas)
      mais os ticks do relógio RTP da trilha divididos pela taxa dela, nunca
      depois de agora. Os pacotes que ficam com a hora de chegada (sem origem,
      ou com o teto de agora aplicado) são contados
      (`PublishStats::arrival_stamped`), e a linha de estatísticas mostra o
      número ("carimbados pela chegada").
    - Uma saída do codificador por trilha: o FFmpeg manda a imagem e o som por
      duas saídas RTP, no lugar de uma saída `tee` com um multiplexador só para
      as duas. A imagem deixou de esperar o som e sai um quadro por vez.
    - O som segue a taxa que o jogo entrega quando ela foge da declarada. Ele
      conta o que o jogo entregou em janelas de 100 blocos (2 s); depois de
      três janelas seguidas, do mesmo lado, a mais de 1,5% da taxa nominal, a
      nominal passa a ser a média delas. Uma janela em que a contagem entregue
      ficou parada três blocos seguidos (pausa, estado carregado, escritor
      atrasado) não vale: sozinha entre janelas que valem, é pulada e mantém a
      sequência; a segunda seguida zera a sequência (regra do PR 3; ver a
      entrada da sessão). Uma média a mais de 25% da taxa declarada (avanço
      rápido, câmera lenta) é ignorada e zera a sequência. A
      nominal começa na declarada e volta a ela quando a declarada muda. O
      ajuste fino pelo nível do anel, de até 1%, continua por cima.
    - A partida pode ser cancelada (`Cancel`) em qualquer passo e volta
      `Cancelled`; o gatilho de desenvolvimento não cancela partidas. A
      resolução do nome do servidor tem prazo de 5 s. O prazo da primeira
      conexão é informado por quem chama e cumprido pela `Pipeline`: vencido
      sem `Connected`, a transmissão termina sozinha com `NeverConnected`. O
      gatilho de desenvolvimento passa 15 s; a espera de 10 s depois de um
      `Disconnected` continua dele.
    - O recurso WHIP é apagado quando a sessão que o guarda é solta, em
      qualquer saída depois de o servidor dar o recurso, inclusive quando a
      `Pipeline` é solta sem `stop` (os casos em que ele fica no servidor estão
      nos limites abaixo; um deles foi fechado depois). `stop_detached` faz a
      parada local sem esperar o DELETE, que segue sozinho; o gatilho de
      desenvolvimento a usa ao descarregar o jogo e ao sair do app.
    - O publicador pode ser trocado com o codificador rodando
      (`Pipeline::swap_publisher`): o FFmpeg, o alimentador e as portas locais
      ficam, a mídia passa para a sessão nova e o recurso antigo é apagado. A
      passagem de um publicador ao outro tem teto de 15 s. O fechamento do
      publicador antigo durante a troca espera o resultado dela: do POST da
      oferta nova até a troca acabar, um `Failed(Closed)` do publicador em uso
      fica guardado; a troca aceita o descarta, e uma troca que acaba sem ser
      aceita faz dele o fim, `Publish(Closed)`. Sem essa regra, num servidor
      que fecha a sessão anterior quando a oferta nova chega (o servidor de
      teste local faz isso), o fechamento podia chegar à thread dona antes do
      comando da troca e encerrar a transmissão; a troca ganhava essa corrida
      por margem, e nada no código a garantia.
    - O cliente WHIP fica atrás de um tipo (`WhipClient`), o único jeito de
      fazer o POST e o DELETE: prazo de 10 s por pedido, sem seguir
      redirecionamento e sem cliente reserva se a construção falhar.
    - A conferência dos codecs do FFmpeg tem prazo de 5 s: o FFmpeg que não
      responde é morto e a conferência falha. O resultado certo fica guardado
      por caminho e data de modificação do executável; um erro não fica.
    - Não faz: sessão com o Alvanista, reconexão, renovação, interface,
      comando ou evento para a interface.
  - Como foi validado: nesta máquina de desenvolvimento (Windows), contra o
    servidor de teste local, com quem assiste num Chrome sem cabeça. O
    instrumento de medida fica fora do repositório. Nada falou com o servidor
    de produção.
    - Ritmo da imagem na porta local, 60 s, uma saída por trilha:

      | Medida | Resultado |
      |---|---|
      | Intervalos entre quadros | 1739; 99,2% dentro de 23 a 43 ms (o alvo era 90% ou mais) |
      | Intervalo: mediana, p5, p95 | 33,3 ms, 31,8 ms, 35,1 ms |
      | Intervalo: mínimo, máximo | 13,8 ms, 48,7 ms |
      | Grupos | um quadro por grupo, 30,0 grupos por segundo, nenhum intervalo de 60 ms ou mais |
      | Som | ainda em grupos: mediana de 4 blocos por grupo (80 ms), no máximo 5 (100 ms); espaço entre grupos com mediana 80,2 ms, p95 100,3 ms, máximo 114,1 ms |

      Antes (uma saída para as duas trilhas) a imagem chegava nos mesmos grupos
      do som.
    - Distância entre imagem e som (positivo quer dizer o bipe depois do
      clarão): cinco transmissões de 145 s, quem assiste entra cerca de 2 s
      depois do início, 10 s descartados, 110 pares cada.

      | Transmissão | Mediana | p95 menos p5, medida inteira | p95 menos p5, a partir de 30 s |
      |---|---|---|---|
      | 1 | +30 ms | 86 ms | 46 ms |
      | 2 | -4 ms | 72 ms | 43 ms |
      | 3 | +17 ms | 32 ms | 32 ms |
      | 4 | +19 ms | 68 ms | 30 ms |
      | 5 | +20 ms | 71 ms | 33 ms |

      - As cinco: 1280x720, 30,0 quadros por segundo, 0 pacotes perdidos, 0
        congelamentos, 0 ocultações de som; no publicador, faltando 0, envios
        recusados 0, carimbados pela chegada 0 (o carimbo pelo tempo de mídia
        está em uso).
      - O alvo do espalhamento (p95 menos p5) era 40 ms ou menos e não foi
        atingido em quatro das cinco. A diferença vem do acerto do próprio
        sincronizador de quem assiste logo depois de entrar, que dura de 17 a
        30 s; a partir de 30 s o espalhamento é o da última coluna.
      - Maior mediana menos a menor: 34 ms. O alvo era 30 ou menos e não foi
        atingido por 4 ms. Cada transmissão tem uma fase fixa de 0 a 33 ms
        entre o clarão e o quadro de 30 por segundo que o carrega, então 34 ms
        entre sessões está no limite do que o instrumento distingue.
      - Nenhuma mediana passou de 100 ms e nenhuma sessão andou em degraus. O
        atraso fixo da imagem continua em um quadro: as cinco medianas não
        estão deslocadas mais de 20 ms para o mesmo lado.
    - Quem entra tarde (uma transmissão, entrada 60 s depois do início, medido
      desde o primeiro segundo, 79 pares): primeiros pares +113, +126, +119,
      +105, +81, +90, +91, +88, +62, +57 ms, em +33 ms a partir do segundo 17.
      Quatro pares acima de 100 ms, todos nos primeiros 4 s depois da entrada.
      O acerto pertence a quem assiste no momento em que entra, não ao início
      da transmissão. Nessa sessão o espalhamento a partir de 30 s ainda foi de
      68 ms.
    - Sessão de 30 minutos (1810 pares):

      | Medida | Resultado |
      |---|---|
      | Mediana dos minutos 2 a 6 | +20 ms |
      | Mediana dos últimos 5 minutos | +12 ms |
      | Diferença | 8 ms (o alvo era 20 ou menos) |
      | A partir de 30 s | mediana +17 ms, p5 -15 ms, p95 +22 ms, mínimo -35 ms, máximo +28 ms |
      | Medianas por janela de 60 s | entre 8 e 20 ms; maior passo entre janelas vizinhas, 9 ms |
      | Publicador | faltando 0, envios recusados 0, carimbados pela chegada 0 |
      | Quem assiste | 0 perdidos, 0 congelamentos |

      Um dente de serra lento de cerca de 10 ms, abaixo de um quadro de imagem.
    - Som que segue a taxa de entrada medida:

      | Jogo | Resultado |
      |---|---|
      | NES europeu (50 quadros por segundo), 70 s | todos os contadores em zero (só os 2880 quadros de silêncio do início) |
      | NES, seis pausas seguidas | o silêncio inserido cresce de 2880 para 380 985 quadros só enquanto o jogo está pausado; descartes 0 |
      | GameCube com o core Dolphin (jogo europeu) | 52 048 quadros de som descartados nos primeiros 10 s, depois o contador fica parado por 80 s; quadros de imagem repetidos 21 e depois 40; carimbados pela chegada 0 |

      Antes desta parte, o mesmo core descartava cerca de 9040 quadros de som
      por segundo, de forma contínua. A adoção da taxa medida acontece em cerca
      de 6 s.
    - Prazos da partida: resolução do nome, 5 s; conferência dos codecs, 5 s,
      com o resultado guardado por caminho e data de modificação do
      executável; primeira conexão, o limite que quem chama informa, e, vencido
      ele, a transmissão termina sozinha com `NeverConnected`. A thread dona
      acorda a cada 50 ms.
    - Troca do publicador sem reiniciar o codificador: app de verdade, jogo de
      NES, gatilho de desenvolvimento com as duas variáveis. Medida duas vezes,
      no servidor de teste local: a tabela é da primeira, com o código de antes
      da regra do fechamento guardado; a segunda, com a regra no lugar, vem
      logo abaixo dela. Essa regra só tem teste puro (nenhum servidor falso
      fecha a sessão antiga), e nas duas medidas a troca foi aceita antes de o
      fechamento do publicador antigo chegar: a regra não foi exercitada.

      | Medida | Resultado |
      |---|---|
      | Processo do FFmpeg | o mesmo antes e depois da troca (o mesmo identificador de processo) |
      | Tempo | troca pedida num segundo, reconectado no segundo seguinte |
      | Caminho no servidor de teste local | pronto em todas as amostras (uma por segundo) |
      | Publicador | faltando 0, envios recusados 0, carimbados pela chegada 0 |
      | Pacotes locais descartados | 96 no início e 81 no segundo da troca |
      | Quem já assistia | os pacotes param, "disconnected" 7 s depois, "failed" 17 s depois |
      | Quem entra 20 s depois da troca | 30 quadros por segundo, 0 perdidos |

      O número de descartados no início varia por execução (0, 37 e 96
      vistos); a ordem dos passos da partida não mudou. O servidor de teste
      local não leva quem assiste para o publicador novo: é preciso sessão
      nova. Os contadores do publicador recomeçam do zero depois de uma troca.
      O teto da passagem de um publicador ao outro é de 15 s.

      A segunda medida, com a regra do fechamento guardado no lugar (70 s no
      ar antes da troca): o mesmo processo do FFmpeg do início ao fim; troca
      pedida e reconectada no mesmo segundo; o caminho saiu da lista do
      servidor em uma amostra e estava pronto na seguinte, 1 s depois; pacotes
      locais descartados 0 antes da troca e 43 no segundo dela; faltando 0,
      envios recusados 0 e carimbados pela chegada 0 nas 14 linhas de
      estatística; para quem já assistia, "disconnected" 7 s depois e "failed"
      17 s depois; para quem entrou cerca de 20 s depois, 30 quadros por
      segundo e 0 perdidos. Nos 70 s antes da troca: descartados 0, repetidos
      0, descartes de som 0 e só 80 ms de silêncio no início. Ao descarregar o
      jogo, o publicador terminou com 0 faltando, o processo do FFmpeg sumiu e
      o caminho sumiu do servidor de teste local.
    - App de verdade, jogo de NES americano, 74 s no ar:
      - Linha de estatística a cada 10 s: descartados 0, faltando 0, envios
        recusados 0, carimbados pela chegada 0, repetidos 0, descartes de som
        0, só 80 ms de silêncio no início, de 0,9 a 2,5 Mbps.
      - Quem assiste (50 s): 1280x720, 30,0 quadros por segundo, 0 perdidos, 0
        congelamentos, 0 ocultações.
      - Ao descarregar o jogo: a transmissão encerra com o motivo certo, o
        publicador termina com 0 faltando, o processo do FFmpeg some e o
        caminho some do servidor de teste local. Nenhum endereço, caminho ou
        linha de SDP nos arquivos de registro.
    - De novo no fim desta parte, com a regra do fechamento guardado no lugar:
      uma transmissão de 145 s com o padrão (110 pares) deu mediana de +20 ms,
      p5 +7 e p95 +69, com os primeiros pares de +54 a +80 (o acerto de quem
      entra); a partir de 30 s, mediana +16, p5 +7 e p95 +34. 1280x720, 29,99
      quadros por segundo, 0 perdidos, 0 congelamentos; faltando 0, envios
      recusados 0, carimbados pela chegada 0.
    - Testes automáticos: no commit da última tarefa desta parte,
      `cargo test --workspace` com 1367 passando, 0 falhando e 49 ignorados
      (60 binários de teste). A regra do fechamento guardado veio depois, com
      cinco testes puros (sem thread, soquete nem espera): com ela, 1372
      passando, 0 falhando e 49 ignorados. Os ignorados rodados à mão, todos
      passando: 4 da `live-feed` e 6 do módulo `live` do app (FFmpeg de
      verdade e servidores falsos no loopback) e o das leitoras por 60 s da
      `live-publish`.
  - Achado à parte, relatado e não corrigido: um jogo europeu de GameCube roda
    20% rápido com o core Dolphin, imagem e som, também nos alto-falantes. O
    core declara 50 quadros por segundo, pede em tempo de execução 59,94, e o
    próprio registro dele diz em seguida que a taxa alvo voltou a 50 ("Target
    refresh rate changed: 59.9401 Hz -> 50.0000 Hz"); o lado do app fica em
    59,94. A transmissão segue o som que o jogo entrega; a causa não foi
    procurada nesta parte.
  - Limites conhecidos:
    - Um jogo europeu de GameCube roda 20% rápido com o core Dolphin (acima);
      relatado, não corrigido.
    - O estimador do caminho dos alto-falantes continua limitado a 12%.
    - Quem entra numa transmissão leva de 17 a 30 s para acertar imagem e som,
      com pares isolados até cerca de +126 ms nesse período.
    - Faixa morta de taxa entre 1% e 1,5%: uma diferença de taxa nessa faixa
      não é corrigida por inteiro (o ajuste fino corrige até 1%; a adoção da
      taxa medida começa acima de 1,5%).
    - Uma janela de medida que não vale zera a sequência em vez de ser
      pulada: uma fonte fora da taxa com um engasgo de 60 a 80 ms a cada 6 s
      ou menos não é seguida, e se comporta como antes desta parte. (fechado
      em 2026-12-07 pelo PR 3; ver a entrada da sessão)
    - A taxa medida só é esquecida quando a taxa declarada muda: um core que
      muda o ritmo em tempo de execução sem mudar a taxa de amostragem fica
      pelo menos 6 s com descartes ou falta de som até três janelas medirem de
      novo.
    - Um cancelamento durante o POST não consegue remover um recurso que o
      servidor já criou.
    - Um 201 cuja resposta é recusada (corpo inválido) deixa o recurso no
      servidor: nenhum DELETE sai. (fechado em 2026-12-07 pelo PR 3; ver a
      entrada da sessão)
    - Uma partida cancelada depois do 201 espera o DELETE (até 10 s) antes de
      devolver o cancelamento. (fechado em 2026-12-07 pelo PR 3; ver a entrada
      da sessão)
    - O prazo da resolução de nome abandona a espera, mas não a chamada
      bloqueante do resolvedor.
    - A primeira partida pode levar cerca de 16 s no pior caso (5 s da
      conferência dos codecs, 1 s de folga e 10 s da subida do codificador); a
      conferência fica guardada depois do primeiro sucesso.
    - Os contadores do publicador recomeçam do zero depois de uma troca.
    - Num servidor que fecha a sessão anterior quando chega a oferta nova (o
      servidor de teste local faz isso), uma troca que falha ou é largada
      depois do POST aceito termina a transmissão com `Publish(Closed)`: o
      publicador antigo já foi fechado pelo servidor.
    - Não há proteção para o caso de o recurso antigo e o novo terem a mesma
      URL: num servidor que desse uma URL por caminho, o DELETE da sessão
      antiga apagaria a nova. O servidor de teste local dá URLs distintas.
      (fechado em 2026-12-07 pelo PR 3; ver a entrada da sessão)
    - Os pacotes locais descartados no início variam por execução.
    - No servidor de teste local, quem já assistia congela numa troca de
      publicador e precisa de sessão nova.
    - O gatilho de desenvolvimento segura a própria trava durante a troca:
      fechar o aplicativo no meio de uma troca pode congelar por até cerca de
      32 s. Só em build de depuração, com `REEMU_LIVE_DEV_SWAP_AFTER_SECS`
      ligada.
  - Não verificado:
    - Fechar o aplicativo com uma transmissão no ar (nas medidas o jogo foi
      descarregado antes). Pelo gatilho de desenvolvimento, foi feito no PR 3
      (ver a entrada da sessão); pela sessão, com `live/end` e o DELETE
      esperado, não.
    - O que o servidor de produção faz numa troca de publicador: se fecha a
      sessão anterior quando chega a oferta nova, se mantém quem assiste, se
      dá URLs de recurso distintas por sessão.
    - O atraso de partida do codificador Opus como deslocamento fixo entre as
      trilhas.
    - A recusa de jogo desenhado pela placa de vídeo numa máquina de uma placa
      de vídeo só.
    - Linux fora do CI.
    - O ritmo real com que o som do jogo entra no anel.
    - As duas medidas de distância entre imagem e som contra um servidor de
      produção.
    - O fechamento guardado durante uma troca contra um servidor: só tem teste
      puro, e a troca medida no servidor de teste local rodou antes dele.
- **2026-12-05 — Transmissão ao vivo pelo Alvanista: captura e alimentador
  (`live-feed`)**. Segundo de quatro PRs. A crate nova leva a imagem e o som
  do jogo até um processo FFmpeg, que devolve RTP às portas da crate
  `live-publish` do PR 1; o módulo `live` do app liga tudo ao WHIP. Nada que
  um usuário alcance ainda.
  - O que faz e o que não faz:
    - Saída fixa: imagem RGBA 1280x720 a 30 quadros por segundo; som
      `s16le`, 48000 Hz, estéreo, blocos de 960 quadros (20 ms). O jogo é
      centralizado com barras pretas, sem esticar, com a rotação aplicada.
    - O quadro é copiado antes dos shaders, em dois pontos: o caminho de
      apresentação nativo e o `poll_frame` (caminho do canvas). Os dois usam a
      mesma torneira, única no processo. Parada, a torneira custa duas leituras
      atômicas; com transmissão, uma cópia de bytes e um `try_send`, e a thread
      que apresenta o jogo nunca espera. Conversão, rotação e encaixe rodam nas
      threads do alimentador.
    - Vídeo: o jogo costuma dar cerca de dois quadros por intervalo de 1/30 s;
      a saída é a mistura do par, e sem quadro novo o último se repete. Uma fila
      de um intervalo (`VIDEO_DELAY_SLOTS` = 1) atrasa a imagem para casar com
      o som.
    - Som: um segundo gancho em tempo real em `audio-desktop` copia as
      amostras do jogo (antes do volume e dos sons da interface; microfone não
      entra) para um anel. A conversão para 48 kHz corrige o ritmo pelo nível
      do anel (alvo de 60 ms, correção limitada a 1%, com parte proporcional e
      integral).
    - Um processo FFmpeg com duas entradas (imagem pelo `stdin`, som por uma
      porta TCP local) e RTP de saída: H.264 `libx264` baseline, `veryfast`,
      `zerolatency`, sem quadros B, um quadro-chave por segundo, 2500 kbps;
      Opus a 96 kbps. Nasce sem janela, com o `stderr` no log do ReEmu, e
      qualquer saída do alimentador (parada, erro, `Drop`) mata o processo. A
      linha de comando só tem portas locais.
    - Os dois escritores contam posição e nunca pulam: o quadro `k` é devido
      em `zero + k/30 s` e o bloco de som `j` em `zero + j × 20 ms`. Um
      supervisor confere a cada 100 ms o processo, o atraso de cada escritor e
      os erros de escrita.
    - Jogo desenhado pela placa de vídeo é recusado: um quadro da GPU marca a
      sessão, e a marca só se desfaz quando o jogo é descarregado ou depois de
      90 quadros de CPU seguidos. Com a marca, a transmissão não começa e
      nenhum quadro de CPU é copiado.
    - Cliente WHIP do app (POST da oferta, DELETE do recurso): não segue
      redirecionamentos, ignora (e não apaga) um recurso apontado para outra
      origem, e recusa resposta que não seja SDP ou que passe de 64 KB. Nenhum
      erro, log, `Display` ou `Debug` carrega a URL, a credencial ou o SDP.
    - A `Pipeline` junta alimentador, publicador e WHIP. A ordem da partida foi
      medida: o FFmpeg sobe e abre as entradas antes do POST, porque o servidor
      de teste encerra uma sessão sem mídia 1,9 s depois de conectar.
    - Gatilho de desenvolvimento: com `REEMU_LIVE_DEV_WHIP_URL` num build de
      depuração (`cfg!(debug_assertions)`), um vigia começa a transmitir o jogo
      que estiver rodando, 2 s depois de ele sair de `Idle`. Em build de
      lançamento a variável é ignorada. As duas esperas da conexão são dele: 15 s
      até o primeiro `Connected` e 10 s depois de um `Disconnected`. (fechado em
      2026-12-07; ver a entrada dessa data) Uma tentativa por jogo.
    - Uma linha de estatísticas a cada 10 s no log, sem endereço.
    - O publicador conta os datagramas que o sistema recusa enviar com a
      sessão conectada (`PublishStats::send_failures`), e a linha de
      estatísticas mostra o número.
    - Não faz: sessão com o Alvanista, reconexão, interface, comando ou evento
      para a interface. Nada que um usuário alcance.
  - O defeito que a execução ponta a ponta achou no publicador, e a correção:
    - No Windows, uma leitura UDP bloqueante com prazo perde o datagrama que
      chega no instante em que o prazo vence (a leitura pendente é cancelada
      quando ia completar).
    - Medida isolada, loopback, 24 pares de soquetes, remetente pausando de 100
      a 118 ms, máquina sob carga de CPU: com prazo de 100 ms, 47 de 32746, 28 de
      17848 e 50 de 17836 datagramas perdidos; o controle ao lado, sob a mesma
      carga, com prazo de 3 s que nunca vence durante o tráfego, perdeu 0 de
      17834; com prazo de 100 ms numa máquina quieta, 0 de 19764.
    - No app: o codificador entrega os pacotes de cada trilha com pausas de
      quase exatamente 100 ms, o mesmo valor do prazo dos leitores, então o
      pacote que termina uma pausa chegava dentro dessa janela. Jogo calmo, 210
      s, ninguém assistindo: 4 pacotes faltando na entrada (1 de som, 3 de
      imagem), cada um logo depois de exatamente um prazo vencido, e o servidor
      de teste contou os mesmos 4 perdidos de 21182. Quem assistia viu 2 ou 3
      congelamentos de 0,5 a 0,8 s em 45 s.
    - A correção: os três leitores UDP do publicador esperam sem prazo e são
      acordados para parar por um datagrama ao próprio soquete; a parada tem
      teto: as duas leitoras do recebimento dividem um limite só de 2 s, e a
      leitora da rede do publicador tem o seu, de 2 s, com um aviso por leitora
      que não saiu. Se o endereço da máquina some, o datagrama de despertar não
      chega e parar tudo custa até dois limites em seguida, 4 s. O publicador
      agora conta os pacotes que faltam na entrada (`PublishStats::missing`) e
      a linha de estatísticas mostra o número ao lado dos descartes locais.
    - Depois da correção, mesmo jogo: 240 s, 23025 pacotes no servidor, 0
      perdidos, 0 faltando; mais 110 s com a máquina carregada por 20 laços
      ocupados: 35065 pacotes, 0 perdidos, 0 faltando. Quem assistia, 50 s: 1500
      quadros, 0 perdidos, 0 congelamentos.
    - Testes de regressão: os soquetes não têm prazo de leitura; e um teste
      ignorado de 60 s, com 24 leitores sob carga, que perdeu de 4 a 10 de cerca
      de 10400 pacotes em cada uma de três rodadas contra o código antigo e
      nenhum em três rodadas depois.
  - Como foi validado:
    - Testes automáticos: 84 em `cargo test -p live-feed` (81 rodam, entre eles
      o do exemplo `pattern`; 3 ignorados que precisam do FFmpeg de verdade:
      `real_ffmpeg_lists_both_codecs`, `real_ffmpeg_is_killed_and_reaped` e
      `real_ffmpeg_takes_the_feed`); 93 em `cargo test -p live-publish` (92
      rodam, 1 ignorado, o de 60 s acima); 45 em
      `cargo test -p reemu-desktop live` (44 rodam, 1 ignorado que também usa o
      FFmpeg de verdade, `a_refused_offer_frees_the_tap_and_the_hook`).
    - Imagem de teste pelo FFmpeg de verdade, pelo publicador e pelo servidor
      de teste local, lida por um Chrome real por WHEP. As linhas de imagem,
      de perda e de quadros-chave são de uma rodada numa máquina quieta (70 s,
      45 s medidos); a de som e a de partida, das rodadas descritas em cada uma:

      | Medida | Resultado |
      |---|---|
      | Imagem em quem assiste | 1280x720, 30 quadros por segundo, 1500 quadros |
      | Pacotes perdidos, congelamentos | 0, 0 |
      | Quadros-chave | 50 (um por segundo) |
      | Som depois da imagem (apito menos clarão) | mediana de -26 a +34 ms conforme a sessão, em seis sessões de 45 pares; -7 ms numa sessão de 270 pares (tabela abaixo) |
      | Partida (três rodadas, máquina quieta) | alimentador no ar em 0,06 a 0,07 s, oferta aceita em 0,08 a 0,12 s, conectado em 0,13 a 0,29 s |

    - Distância entre imagem e som em quem assiste: a imagem de teste, o FFmpeg
      de verdade, o publicador, o servidor de teste e um Chrome real por WHEP;
      45 pares de clarão e apito por sessão; positivo quer dizer o apito depois
      do clarão. Toda sessão mostrou 1280x720 a 30 quadros por segundo, 0
      pacotes perdidos e 0 congelamentos.

      | Sessão | Código | Mediana | Menor | Maior | Como andou dentro da sessão |
      |---|---|---|---|---|---|
      | 1 | antes da correção dos leitores do publicador | +9 ms | -21 ms | +19 ms | ficou perto de +9 e de +19 |
      | 2 | depois | +3 ms | -57 ms | +74 ms | deslizou de +74 a -57 (quem assistia entrou 3 s depois do início) |
      | 3 | depois | +34 ms | -36 ms | +45 ms | ficou em +34, depois +4 no fim |
      | 4 | depois; a mesma transmissão da 5 e da 6 | -26 ms | -57 ms | +53 ms | +34, depois -17, depois ficou em -27 |
      | 5 | depois; a mesma transmissão | +12 ms | -18 ms | +33 ms | +33 no começo, depois ficou em +12 |
      | 6 | depois; a mesma transmissão | +4 ms | -46 ms | +65 ms | +55, +15, +5, depois -5 |

      - Sessão 7, longa, depois da correção (270 pares, 270 s, quem assistia
        entrou 10 s depois do início; 1280x720, 30 quadros por segundo, 8338
        quadros, 0 pacotes perdidos, 0 congelamentos): +12 ms nos primeiros 20
        s, +40 ms nos 12 s seguintes, depois desceu por +31, +24 e +10; de 45 s
        em diante ficou entre -5 e -8 ms por três minutos, e entre -14 e -18 ms
        nos últimos 40 s. Mediana -7 ms, pares isolados de -47 a +44 ms.
      - O que essas medidas mostram, e não mais: as medianas das seis sessões
        de 45 s vão de -26 a +34 ms. Três sessões de quem assiste numa mesma
        transmissão ficaram em três valores diferentes, então a diferença entre
        sessões se forma no momento em que quem assiste entra ou depois, não no
        início da transmissão. Dentro de uma sessão a distância anda em degraus
        (cerca de um quadro de imagem, 33 ms, no começo; cerca de 10 ms
        depois), sempre no sentido do som chegar mais cedo. Na sessão longa ela
        ficou a menos de 8 ms de zero de 45 s até cerca de 230 s, e ainda
        escorregava (-14 a -18 ms) quando a sessão acabou, aos 270 s. A causa
        não está provada.

    - O atraso de um quadro de imagem (`VIDEO_DELAY_SLOTS` = 1) foi mantido: a
      distância assentada das sessões medidas fica perto de zero e muda cerca
      de um quadro de imagem de uma sessão para outra, então um intervalo a
      mais ou a menos não a deixaria mais perto.
    - Falhas provocadas com a imagem de teste:

      | O que foi feito | O que aconteceu |
      |---|---|
      | FFmpeg encerrado pelo número do processo aos 7 s | `EncoderExited`, programa fora em 0,41 s, recurso apagado no servidor, nenhum filho sobrando |
      | FFmpeg congelado (processo suspenso) aos 7 s | `EncoderStalled` 2,2 s depois, fora em 2,4 s, processo congelado encerrado, recurso apagado |
      | Servidor de teste parado aos 8 s | o publicador falha com `Closed` na hora, nenhum filho sobrando |
      | Caminho que o servidor recusa | o POST da oferta falha com HTTP 400, o alimentador para, nenhum filho sobrando |

    - App de verdade (build de depuração, gatilho de desenvolvimento, pasta de
      dados isolada, 16 processadores lógicos, máquina quieta, 60 s por medida):

      | Jogo | Transmissão | App | Processo do core | FFmpeg | Total (de um núcleo) | Apresentação do quadro, média / pior | Quadros perdidos |
      |---|---|---|---|---|---|---|---|
      | NES, NTSC | desligada | 10,1% | 4,1% | nenhum | 14,2% | 2,11 ms / 4,35 ms | 0 |
      | NES, NTSC | ligada | 29,2% | 4,2% | 30,0% | 63,4% | 2,32 ms / 6,48 ms | 0 |
      | PS1, core por software | desligada | 7,8% | 4,0% | nenhum | 11,8% | 2,42 ms / 3,84 ms | 0 |
      | PS1, core por software | ligada | 19,6% | 3,9% | 30,5% | 54,0% | 2,53 ms / 3,83 ms | 0 |

    - Outras conferências no app de verdade:
      - A transmissão começa cerca de 3 s depois de o jogo carregar; o jogo
        mantém 60 quadros por segundo com ela ligada.
      - NES a 50 quadros por segundo (PAL): 30 de saída, no máximo 5 repetidos
        em 5700, som com 0 descartados.
      - Som do PS1 em 44100 Hz convertido para 48000: 0 descartados.
      - Taxa de bits com conteúdo real: de 0,2 Mbps numa tela calma até o teto de
        2,5 Mbps.
      - O que quem assiste vê: o jogo do NES com 940 px de largura por 720
        (1,306, a proporção que o core declara) e barras de 170 px; o do PS1 com
        960 px de largura e barras de 160 px.
      - Descarregar o jogo encerra a transmissão (FFmpeg fora, caminho some do
        servidor); carregar de novo transmite de novo.
      - Oferta aceita sem conexão (servidor de teste sem porta de mídia
        alcançável): a transmissão termina 15 s depois de começar, com o motivo
        no log, sem FFmpeg sobrando; o jogo segue e há uma tentativa só para
        aquele jogo.
      - FFmpeg encerrado pelo número do processo que o app iniciou:
        `EncoderExited` no log, o jogo segue a 60 quadros por segundo, sem
        segunda tentativa para aquele jogo.
      - Servidor de teste parado no meio: o publicador falha com `Closed` no
        mesmo segundo, o FFmpeg termina, o jogo segue.
      - Processo do app encerrado pelo seu número: o FFmpeg filho e o processo do
        core somem em até 1 s.
      - Sair do app transmitindo: o processo some 0,49 s depois do comando de
        sair, a transmissão termina em ordem (a linha de fim do publicador está
        no log), nenhum filho sobra, o caminho é apagado no servidor.
      - Desenho pelo canvas (`REEMU_NATIVE_VIDEO=0`): os quadros chegam à
        transmissão quando a página os pede com `poll_frame`. Conferido com um
        laço na página chamando o comando no ritmo da própria tela de jogo (1458
        quadros em 24 s): a transmissão passou de um quadro repetido para imagem
        ao vivo.
      - O log: a linha de estatísticas a cada 10 s, nenhum endereço em linha
        alguma.
    - Durante cada medida desta nota marcada como de máquina quieta, menos as
      três partidas da tabela da imagem de teste, e durante a sessão 2 da
      tabela de imagem e som, dois processos esquecidos em segundo plano
      mantinham ocupado um processador lógico cada (2 de 16). As sessões 3 a 7
      dessa tabela e as três partidas rodaram sem eles.
  - Limites conhecidos (medidos):
    - Som de um core que entrega taxa diferente da declarada. A entrada de som
      ao vivo corrige no máximo 1%. Um core de GameCube daqui declara 50 quadros
      por segundo e 48000 Hz e entrega 60 quadros e cerca de 57500 quadros de som
      por segundo: cerca de 9050 quadros de som por segundo são descartados
      (19%), de forma contínua; a imagem fica certa. (fechado em 2026-12-07; ver
      a entrada dessa data) O caminho do alto-falante
      do app (`audio-desktop`) estima a taxa real de entrada, mas limita a
      estimativa a 12% acima ou abaixo da declarada, e este caso é de 19,8%, a
      razão 60/50: o core declara 50 quadros por segundo e roda a 60. Seguir o
      caminho do alto-falante como ele é ainda descartaria cerca de 7% do som.
      Antes de qualquer usuário alcançar o recurso: descobrir por que um core
      que declara 50 roda a 60 (também no caminho do alto-falante), e então
      fazer a entrada ao vivo seguir o que os alto-falantes tocam, com teste a
      mais e a menos 20%.
    - A imagem sai do codificador em grupos de dois ou três quadros. (fechado
      em 2026-12-07; ver a entrada dessa data) Medido
      com uma ferramenta fora do repositório, os mesmos argumentos do FFmpeg,
      loopback, 12 s no teto de 2500 kbps:

      | Arranjo | Grupos de imagem por segundo | Quadros por grupo | Espaço entre grupos, mediana (p95) | Bytes por grupo, mediana / maior |
      |---|---|---|---|---|
      | Uma saída `tee` (este PR) | 11,8 | 3 | 80,2 ms (100,3 ms) | 29 a 32 KB / 52,6 KB |
      | Uma saída por trilha | 30,1 | 1 | 33,3 ms (33,8 ms) | 10,3 KB / 32,6 KB |

      O som, nos dois: grupos de quatro ou cinco pacotes de 20 ms a cada 80 a
      100 ms. A causa: a entrada de som crua é lida em blocos de cerca de 85
      ms, e um multiplexador só para as duas trilhas segura cada quadro de
      imagem até chegar som do mesmo instante. Então o que o publicador repassa
      de uma vez são dois ou três quadros, não um; no equipamento de teste é
      isso que passa de 64 KB (um quadro-chave mais dois quadros de uma cena
      movimentada). Neste equipamento de teste o encaminhamento UDP do
      contêiner do servidor de teste descarta datagramas quando a rajada passa
      de cerca de 64 KB (uma sonda independente: rajadas de 120 pacotes de 1200
      bytes perderam cerca de 20%; rajadas de 54 e um fluxo suave não perderam
      nenhum). Com conteúdo de muito movimento o servidor de teste conta
      pacotes perdidos enquanto a contagem do publicador de pacotes faltando
      fica em 0: 34 de 17766 numa rodada de 40 s de NES (três congelamentos de
      quem assistia, 0,94 s), 290 de 26949 numa abertura de PS1 em filme, 60 s,
      no teto da taxa de bits. É o equipamento. Antes do dia público:
      experimentar primeiro uma saída por trilha (ela move a imagem em relação
      ao som, então a distância entre imagem e som e o comportamento com uma
      entrada parada são medidos de novo depois dela), e medir se os pedidos de
      repetição do servidor reparam perda de verdade.
    - Um jogo girado com pixels não quadrados pode parecer alguns por cento mais
      largo ou mais estreito na transmissão do que na superfície do próprio
      jogador.
    - Os quadros só são oferecidos com o jogo em jogo (não sob o menu de pausa do
      caminho nativo); nesse tempo a transmissão repete o último quadro.
    - Os caminhos de quadro do próprio app em OpenGL e Vulkan entregam um
      quadro de CPU entre quadros de textura quando o anel de quadros
      compartilhado está cheio; no Direct3D 11 o quadro é descartado quando não
      há vaga, e os quadros de CPU vêm por outro caminho. Por isso a marca vale
      para a sessão e só 90 quadros de CPU seguidos a desfazem. Uma sequência
      de quadros de reserva mais longa que isso deixaria uma transmissão
      começar, e ela terminaria no quadro de textura seguinte. A recusa nunca
      encontrou um quadro de textura de verdade (ver "Não verificado").
    - O nível do som leva de 5 a 15 s para assentar depois do início quando o
      core roda 0,8% lento.
    - A conferência dos dois codificadores no FFmpeg não tem prazo. (fechado em
      2026-12-07; ver a entrada dessa data)
    - O servidor de teste pede um quadro-chave a cada 2 s e nada reage a isso; o
      codificador já faz um por segundo.
    - Descarregar o jogo ou sair pode esperar até cerca de 10 s pelo DELETE do
      WHIP quando o servidor não responde (só com o gatilho de desenvolvimento).
      O gatilho de desenvolvimento segura a própria trava durante essa espera.
      (fechado em 2026-12-07; ver a entrada dessa data)
      E um jogo descarregado enquanto uma partida ainda está em curso deixa
      essa partida ligada até ela voltar, então os primeiros quadros do jogo
      seguinte vão para uma transmissão começada para o anterior (só com o
      gatilho de desenvolvimento; a camada de sessão precisa poder cancelar uma
      partida em curso).
    - Se o endereço de rede da máquina some durante a transmissão, parar o
      publicador pode levar o caminho de 2 s e deixar uma thread e uma porta UDP
      até o app fechar.
    - A linha de estatísticas amostra os números de um segundo do alimentador a
      cada 10 s, então os quadros entregues por linha se alternam (por exemplo
      271 e 328); os totais estão certos.
    - A distância entre imagem e som em quem assiste muda de uma sessão para
      outra e anda dentro de uma sessão (as medidas em "Como foi validado"). A
      causa não está provada; a primeira suspeita é que o publicador marca cada
      pacote com a hora em que ele chega, enquanto o codificador entrega em
      grupos. Medir de novo, em várias sessões, depois que o codificador tiver
      uma saída por trilha. (fechado em 2026-12-07; ver a entrada dessa data)
    - O som entra e sai do silêncio em degraus secos: um estalo é possível no
      início e a cada vez que o anel de som esvazia.
    - "pacotes locais descartados" nunca é 0: o codificador roda antes da
      conexão, de propósito, então toda transmissão começa com algumas dezenas
      de pacotes descartados (de 24 a 33 vistos). O que importa é se o número
      cresce depois da conexão.
    - `Pipeline::start` resolve o nome do servidor sem prazo, e quem chama e
      desiste entre o POST aceito e o início da thread dona perde o DELETE
      (nada faz isso hoje). (fechado em 2026-12-07; ver a entrada dessa data)
  - Não verificado:
    - Jogo desenhado pela placa de vídeo sendo recusado: a recusa nunca
      encontrou um quadro de textura de verdade. Nesta máquina todo core roda no
      processo filho e seus quadros chegam como buffers de CPU (as duas APIs
      gráficas ficam em placas de vídeo diferentes), então até um core 3D é
      transmitido, e a recusa só tem teste de unidade. Precisa ser conferida
      numa máquina com uma placa de vídeo só antes que qualquer interface leia
      a marca.
    - Um jogo de console de 16 bits: nenhum core desses está instalado nesta
      máquina; foram usados NES e PS1.
    - A própria tela de jogo guiando o caminho do canvas (foi usado o mesmo
      comando, no mesmo ritmo).
    - Um número de quem assiste para conteúdo de muito movimento sem a perda do
      equipamento de teste.
    - O que uma leitura bloqueada faz quando o endereço da máquina some.
    - A distância entre imagem e som depois de qualquer mudança nas saídas do
      codificador, e em sessões de quem assiste mais longas que as medidas: uma
      de 30 minutos ou mais (na de 270 s a distância ainda escorregava no fim).
      (fechado em 2026-12-07; ver a entrada dessa data)
    - Qualquer coisa contra um servidor de produção, um roteador doméstico,
      Linux ou macOS fora do CI.
- **2026-12-05 — Transmissão ao vivo pelo Alvanista: crate `live-publish`
  (publicador WebRTC)**. Primeiro de quatro PRs. A crate recebe pacotes RTP
  já prontos (vídeo H.264 e áudio Opus) em portas UDP locais e os envia ao
  servidor de mídia por WebRTC. Ela gera a oferta SDP e aceita a resposta.
  - O que faz e o que não faz:
    - API pública: `RtpIntake` (as portas locais), `PublisherConfig`,
      `PendingPublisher` (gera a oferta), `Publisher` (sessão em andamento,
      canal de eventos, `stop`), `PublisherEvent` (`Connected`,
      `Disconnected`, `Failed`, `Stats`), `PublishStats` e `PublishError`.
      Nenhum tipo do `str0m` aparece na API.
    - As portas vivem mais que uma sessão: reconexão ou renovação reusa as
      mesmas portas e o codificador não percebe.
    - Não faz HTTP (o POST e o DELETE do WHIP, RFC 9725, que publica mídia
      por um POST HTTP trocando oferta e resposta WebRTC, são de quem chama),
      não captura, não codifica, não usa FFmpeg, Tauri nem interface. Nunca
      vê a URL do recurso WHIP nem a credencial de envio. Nada no app a chama
      ainda: este PR é só a crate.
    - Estrutura: um núcleo sem E/S (`Session`, que recebe a hora e os
      datagramas como parâmetros) e uma casca fina de E/S (soquetes UDP, duas
      threads da biblioteca padrão, fila limitada de 2048 mensagens, canal de
      eventos).
  - Por que `str0m` 0.26: é sans-IO, então o núcleo se testa sem soquete nem
    espera; não põe runtime assíncrono no app; o modo RTP repassa pacotes já
    codificados.
  - Criptografia por plataforma: no Windows o `str0m` usa `wincrypto` (o CNG
    do sistema); nos demais alvos, `rust-crypto`. É a única configuração em
    que nenhuma biblioteca de criptografia em C entra no build do Windows,
    onde estão os jobs de CI arriscados e os testadores. No Linux o
    `aws-lc-sys` compila com o `gcc` que o runner já tem. Custo: dois
    provedores de criptografia; os testes rodam nos dois (Linux no job `rust`,
    Windows no `windows-tests`).
  - Peso da dependência: o `Cargo.lock` foi de 823 para 875 pacotes (+52). No
    alvo Windows, `cargo tree -i aws-lc-sys` não acha nada. A única
    dev-dependency (`tracing` com a feature `log`, usada só pelo teste que
    confere que nenhum registro de log carrega SDP) não soma pacote: o
    `tracing` já estava no lock pelo `str0m`.
  - CI no primeiro push do branch (só o esqueleto da crate): os cinco jobs
    passaram no PR do fork. No Linux o `aws-lc-sys` 0.47.0 compilou e o teste
    da crate passou; no Windows o `str0m-wincrypto` 0.9.0 compilou e o
    `aws-lc-sys` nunca foi compilado.
  - Como foi validado:
    - Núcleo: testes com relógio simulado, em passos de 5 ms, contra uma
      segunda instância real do `str0m` criada dentro do teste (negociação,
      reescrita do tipo de payload, números de sequência na virada de 16
      bits, eventos, estatísticas e fechamento em todo estado).
    - A resposta real do MediaMTX 1.21.4 (servidor de mídia de código
      aberto, usado aqui como servidor local de teste) está guardada como
      arquivo de teste (`src/testdata/mediamtx-1.21.4-answer.sdp`). É o
      único arquivo do repositório com SDP, de uma sessão local que já não
      existe.
    - Casca: testes por soquete local (loopback) e threads reais: publicar,
      mídia já fluindo durante a conexão, candidato remoto morto, segundo
      publicador no mesmo par de portas, parar antes de conectar,
      estatísticas, e um teste que captura todo registro de log e confere que
      nenhum carrega segredo do SDP. Total: 71 testes em `cargo test -p
      live-publish`.
    - Ponta a ponta, com um arnês fora do repositório (a crate não tem
      cliente HTTP, nem para teste): imagem de teste do FFmpeg em 1280x720 a
      30 quadros (libx264 baseline, 2500 kbps) e um tom (Opus) enviados como
      RTP às portas da crate; a crate publicou por WHIP num MediaMTX 1.21.4
      local; um Chrome real leu por WHEP (o mesmo desenho do WHIP, para quem
      assiste).
      - `Connected` 395 ms depois de enviada a oferta, dos quais 196 ms foram
        do POST WHIP. A resposta do servidor oferecia
        H.264 nos tipos de payload 127 (`42001f`) e 108 (`42e01f`); a crate
        escolheu o 108 (Constrained Baseline, modo de empacotamento 1) e o
        áudio 111.
      - Servidor: caminho pronto, faixas H264 e Opus. Chrome: 1280x720, 30
        quadros por segundo, 480 quadros em 16 s, 0 pacotes de vídeo
        perdidos, 0 de áudio, 0 congelamentos, energia do áudio crescente.
      - Estatísticas a cada 5 s, cerca de 2650 kbps, nada descartado.
        `stop()` voltou em 1 ms.
      - Servidor encerrando a sessão (pela API dele): a crate informou
        `Failed(Closed)` em até 100 ms.
      - Segundo publicador fazendo o POST WHIP no mesmo caminho com o
        primeiro no ar, os dois no mesmo par de portas locais: o servidor
        aceitou o segundo (201) e encerrou o primeiro, que informou
        `Failed(Closed)`; o segundo conectou e o caminho continuou pronto.
      - Quem assistia durante essa troca não sobreviveu: o Chrome congelou
        no instante da troca, marcou `disconnected` cerca de 7 s depois e
        não voltou sozinho nos 16 s seguintes. Uma sessão nova de leitura,
        aberta depois da troca, tocou normalmente (30 quadros por segundo).
      - Um datagrama de 2040 bytes enviado à porta local de vídeo foi
        descartado e contado (`dropped: 1`); a transmissão seguiu e quem
        assistia não percebeu. Antes da correção da revisão final a thread
        do laço morria em pânico dentro da biblioteca e a transmissão parava
        sem nenhum evento.
      - Três datagramas de outra origem (SSRC) enviados à porta local de
        áudio foram descartados e contados (`dropped: 3`), com 0 perdas para
        quem assistia. Antes da correção eram repassados ao servidor.
      - Servidor de teste configurado para anunciar um nome de host no lugar
        do IP: ele mesmo resolve o nome e a resposta só traz candidatos com
        IP (IPv4 e IPv6); a crate conectou e a mídia chegou.
      - A rodada de 45 s, o encerramento pelo servidor e a troca de
        publicador foram repetidos depois das correções da revisão final,
        com os mesmos resultados. Nas cinco execuções desse dia o `Connected`
        saiu de 7 a 203 ms depois de enviada a oferta, com o POST do WHIP
        levando de 3 a 7 ms.
  - O que as próximas camadas precisam saber (medido contra o servidor de
    teste, salvo onde o item diz outra coisa):
    - Rede que fica muda só vira `Disconnected` após cerca de 21 s (tempos
      padrão do STUN da biblioteca: 250 ms inicial, 3 s no máximo, 9
      retransmissões). A conexão volta sozinha só se o servidor continuar
      sondando; senão quem chama abre uma sessão nova nas mesmas portas.
    - Antes de a conexão completar não sai `Connected`, `Disconnected` nem
      `Failed`; só `Stats`, com nada enviado. Quem chama precisa de prazo
      próprio entre o `start` e o `Connected`.
    - O MediaMTX pede quadro-chave ao publicador a cada cerca de 2 s (23
      pedidos em 45 s), sem ninguém especial assistindo: o alimentador não
      deve responder a cada pedido com um quadro-chave forçado.
    - Depois do `stop()` o servidor já derrubou a sessão (recebeu o nosso
      fechamento), então o DELETE do WHIP responde 404.
    - Trocar de sessão no mesmo caminho derruba a sessão anterior e quem
      assiste: o servidor de teste encerra o publicador antigo assim que
      chega o POST do novo (o `Failed(Closed)` do antigo durante uma troca é
      esperado) e os leitores só voltam abrindo uma sessão nova de leitura.
    - Antes de aceita a resposta, nada da rede chega à biblioteca. Depois, um
      datagrama só chega se ela o reconhece como desta sessão: STUN com as
      credenciais da sessão; qualquer outro tráfego, só de um endereço que o
      ICE já validou. O resto é ignorado, sem contar e sem log. Estabelecido
      pelos testes da crate e pela leitura da biblioteca; contra o servidor
      de teste só o caminho normal rodou.
    - Pacotes que chegam às portas locais antes da conexão são descartados e
      contados (`dropped`).
    - Um remetente só por porta em cada sessão: cada trilha trava na origem
      (SSRC) do primeiro pacote enviado, e os de outra origem são descartados
      e contados. Depois de reiniciar o codificador, abra uma sessão nova.
    - Pacotes locais de mais de 1500 bytes são descartados e contados; nunca
      chegam à biblioteca.
    - Canal de eventos fechado quer dizer que a publicação acabou: trate como
      um `Failed`.
    - O app nunca deve ligar o TRACE dos alvos de log `str0m` e `is`: esses
      registros levam as credenciais do ICE. Lido no código da biblioteca,
      não medido.
    - Um pânico da biblioteca na thread do laço sai como `Failed(Engine)`.
      Coberto por teste da crate; nunca provocado contra um servidor.
  - Não verificado:
    - Cliente atrás de roteador doméstico contra o servidor de mídia de
      produção: tudo acima rodou numa máquina só, por loopback.
    - Linux fora do CI: os testes de soquete e thread rodaram dez vezes
      seguidas só no Windows; no Linux rodam uma vez por execução do CI.
    - Se o servidor de mídia de produção se comporta do mesmo modo na troca
      de publicador (aceitar o segundo no mesmo caminho e cortar quem
      assiste).
    - Se o `str0m` tenta primeiro um candidato remoto morto de prioridade
      maior no Linux (no Windows tenta, e o leitor sobrevive ao erro de
      leitura resultante).
    - O provedor de criptografia usado fora do Windows (`rust-crypto`) nunca
      falou com um servidor de mídia real: a execução ponta a ponta foi só no
      Windows.
    - Uma resposta com nome de host literal numa linha de candidato: o
      servidor de teste nunca produz uma.
    - Sincronia de áudio e vídeo para quem assiste: as duas faixas saem com
      identificadores de fluxo separados; medir com jogo de verdade no PR 2.
  - Documentação oficial usada: RTP, RFC 3550 seção 5.1 (cabeçalho) e 5.3.1
    (extensão); separação de RTP e RTCP pelo tipo de payload, RFC 5761 seção
    4; H.264 em RTP, RFC 6184 seção 8.1 (`profile-level-id`,
    `packetization-mode`); Opus em RTP, RFC 7587; WHIP, RFC 9725; `str0m`,
    <https://docs.rs/str0m/0.26.0/str0m/>; erro 10040 (WSAEMSGSIZE) do
    Windows numa leitura UDP maior que o buffer,
    <https://learn.microsoft.com/windows/win32/winsock/windows-sockets-error-codes-2>;
    `UdpSocket::connect` não envia pacote,
    <https://doc.rust-lang.org/std/net/struct.UdpSocket.html#method.connect>;
    FFmpeg, protocolo `rtp` (a porta de RTCP é a de RTP mais 1 quando
    `rtcpport` não é dado),
    <https://ffmpeg.org/ffmpeg-protocols.html#rtp>.
- **2026-12-04 — Direct3D 11 v2 e ParaLLEl PS2 em D3D11**. O
  `pcsx2_renderer=D3D11` ficava sem imagem ("GS: no device could be
  created"). Havia dois motivos:
  - O core negocia a interface v2 do `libretro_d3d11.h` (libretro-common
    `master`) e entrega o quadro por `set_texture`. Agora o app responde à
    negociação com a versão 1 da interface de negociação e, quando o core
    pede a v2, promove a interface do contexto já criado. No filho, o core e
    o app usam o contexto imediato na mesma thread, então:
    - `lock_context` só informa se o app usou o contexto (a cópia do quadro
      e o `Map`);
    - há um índice de sincronia só, e `wait_sync_index` não espera. O
      cabeçalho diz que no D3D11 não há fence, porque o que o frontend
      emite vem antes do próximo comando do core.
  - Defeito do core: num device de nível 11_1, `gs_d3d_compile_shader`
    (`pcsx2/GS/Renderers/DX11/D3D.c` do parallel-ps2) compila com
    `vs_5_1`/`ps_5_1`, shader model que só existe no D3D12. A camada de
    depuração acusa "Shader must be vs_4_0, vs_4_1, or vs_5_0". O device do
    PCSX2 é criado em 11_0 (`cap_feature_level_11_0`) e compila com
    `vs_5_0`. Os outros cores seguem em 11_1.
  - Resultados:
    - sem o app: 2102 quadros pela CPU e 1800 de 1800 pelo anel sem cópia,
      com a imagem conferida;
    - SwanStation (v1), Flycast e Dolphin seguem funcionando em D3D11;
    - no app: anel importado com cópia zero e fechamento limpo.
  - Também testados no app hoje e fechados no TASKS: SwanStation em Vulkan
    e em D3D11, PCSX2 em Vulkan e em paraLLEl-GS (negociação v2), e
    parallel_n64 em Vulkan.
- **2026-12-04 — Fechamento OpenGL: `context_destroy` antes do
  `retro_unload_game`**. Esta é a causa do "não saiu em 3s — matando". Na
  rota OpenGL o filho chamava o `context_destroy` do core depois do
  `retro_unload_game`. Nesse ponto o SwanStation, que no `context_destroy`
  troca para o renderizador por software, quebrava com falha de acesso à
  memória. Fora do app foram 6 falhas em 6 fechamentos. No app o processo
  ficava vivo após a falha e o pai o matava. O vigia do fechamento não
  escrevia nada, porque o processo já tinha quebrado. Hipótese não
  verificada: o Relatório de Erros do Windows segura o processo enquanto
  coleta os dados da falha.
  - Correção: o OpenGL segue a ordem do Vulkan e do D3D11, que é a do
    RetroArch. Primeiro `context_destroy` com o contexto corrente, depois
    `retro_unload_game`, depois a liberação do contexto e por fim
    `retro_deinit`. Fonte: `core_unload_game` em `runloop.c`, que chama
    `video_driver_free_hw_context()` antes de `retro_unload_game()`, e
    `video_driver_free_hw_context` em `gfx/video_driver.c`, que chama
    `hw_render.context_destroy()`. As duas são do RetroArch `master`.
  - Teste novo: `reemu-core-host --run` com `REEMU_RUN_TEARDOWN=1`
    desmonta o core como o app faz e informa o tempo.
  - Resultados em OpenGL com a ordem nova:
    - SwanStation: 9 fechamentos limpos em 9.
    - Beetle PSX HW, parallel_n64 (glide64), Flycast e PCSX2: 3 em 3
      cada um.
    - mupen64plus_next (GLideN64): 37 em 38. A única falha foi na primeira
      execução, com o cache de shaders ainda sendo criado, e não se
      repetiu. Na ordem antiga o mesmo teste deu 13 em 13.
    - No app, o SwanStation em OpenGL fechou limpo.
- **2026-12-04 — Histerese no ritmo casado com o monitor**. O NAOMI
  (59,794 fps, 16,724 ms) num monitor de ~60,03 Hz fica a 0,40% de
  diferença, exatamente o `RATE_MATCH_TOLERANCE`. Com 1 µs de variação na
  medida, o log alternava "casado com o monitor" e "relógio do core" a cada
  poucos segundos. Agora o ritmo casa a até 0,40% e só descasa acima de
  0,45% (`RATE_UNMATCH_TOLERANCE`), os dois abaixo dos ±0,5% do Dynamic Rate
  Control do áudio. Teste: `rate_does_not_flap_at_the_edge`. Não envolve API
  de GPU.
- **2026-12-04 — Diagnóstico do fechamento do filho ("não saiu em 3s —
  matando")**. O filho marca em que etapa está (`core_loader_desktop::stage`:
  mensagem, `retro_run`, `glFinish`, envio, ritmo, `retro_unload_game`,
  `context_destroy`, `retro_deinit`, liberação do contexto GL e do anel).
  Quando o `Shutdown` chega, uma thread do `reemu-core-host` escreve no log a
  etapa atual se o filho ainda estiver vivo em 1,5 s e em 2,5 s. Não é uma
  correção: o travamento só apareceu no app.
  - ParaLLEl N64 em OpenGL, fora do app: 1 travamento em 28 fechamentos.
    Os 28 cobriram jogo rodando e pausado (`REEMU_TEST_PAUSE_END`) e o ritmo
    casado com um monitor de 16,724 ms (`REEMU_TEST_DISPLAY_US`). Nos
    fechamentos limpos, a desmontagem leva de 14 a 26 ms.
  - No app: travou 2 em 2 na tela de 1366x768 e fechou limpo 3 em 3 na tela
    4K com HDR.
  - O laço não chega ao "encerrando", então trava antes de sair do laço ou
    na desmontagem. A próxima ocorrência no app diz a etapa.

- **2026-12-03 — Negociação Vulkan v2 do libretro no processo filho**.
  - **Anúncio:** com o core Vulkan no filho (C3), a
    `GET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_SUPPORT` do tipo Vulkan
    responde `true` com versão 2 (`vk_negotiation_v2` no estado do loader).
    Fora disso, e para o D3D11 e o D3D12, a resposta segue `false`. A regra
    do `libretro.h` pede `true` com versão 0 para tipo não suportado; ela
    não foi aplicada, para não mudar a negociação do Direct3D (decisão não
    verificada nos cores).
  - **Negociação:** em `VkContext::from_core_negotiation`, um core com
    `interface_version >= 2` e `create_device2` usa a v2 ("create_device2
    takes precedence over create_device"). O caminho completo:
    - com `create_instance`, o core cria a instância pelo wrapper
      `vk_v2::create_instance`, que soma as camadas e extensões do app
      (validação, surface) e sobe o `apiVersion` para no mínimo 1.1;
    - o device sai do wrapper `vk_v2::create_device`, que soma as extensões
      do anel sem tocar no `pNext` ("must not disable features", sem
      robustez);
    - o mesmo `vkGetInstanceProcAddr` vai aos dois;
    - se o core recusar a GPU do app, há uma segunda tentativa com `gpu`
      nula, sem o anel ("a frontend should fall back");
    - numa falha, o `destroy_device` roda antes da instância ser destruída;
    - a v1 segue igual, com o `vk_hook` e a conferência pelo
      `vkGetDeviceProcAddr`.
  - **Matriz com validação e sincronização** (600 quadros cada, anel
    compartilhado):

    | Core | Negociação | Resultado |
    |---|---|---|
    | ParaLLEl PS2 `paraLLEl-GS` (antes sem imagem) | v2 | ok |
    | ParaLLEl PS2 Vulkan | v2 | ok |
    | SwanStation | v2 | ok |
    | Beetle PSX HW | v2 | ok |
    | ParaLLEl N64 (DLL de 2026-10) | v1 | ok |
    | Mupen64Plus-Next com ParaLLEl-RDP | v1 | ok |
    | Flycast | v1 | ok |

    Todos com 0 ou 1 quadro pela CPU. Única mensagem de validação: o
    `VkShaderModule` que o ParaLLEl PS2 Vulkan deixa vivo ao fechar
    (`VUID-vkDestroyDevice-device-05137`).

  Fontes: `libretro_vulkan.h` e `libretro.h` do `libretro/libretro-common`
  (`master`, 2026-12-03); `GSRendererPGS.cpp` do `libretro/parallel-ps2`.

- **2026-12-03 — Vulkan no ParaLLEl PS2 e no ParaLLEl N64**.
  - **`pcsx2_libretro`** com `pcsx2_renderer=Vulkan` entra em
    `VK_CAPABLE_CORES` e roda Vulkan no filho. O device é criado pelo
    próprio core, por fora do `vk_hook`: a DLL de 2026-10 carrega o
    `vkCreateDevice` pelo `vulkan-1.dll` dela, mas liga as extensões pedidas
    em `required_device_extensions`. Como o hook não via a criação do
    device, o anel ficava desligado. Agora, quando o hook não vê, o ReEmu
    confere as extensões no device pronto pelo `vkGetDeviceProcAddr` de
    `vkGetMemoryWin32HandleKHR` e `vkImportSemaphoreWin32HandleKHR`. A
    especificação garante ponteiro para comando de extensão habilitada e
    NULL em qualquer outro caso (tabela "vkGetDeviceProcAddr behavior").
    Teste com The Bouncer, com validação e sincronização: 900 quadros pelo
    anel, 0 pela CPU. Única mensagem: `VUID-vkDestroyDevice-device-05137`,
    um `VkShaderModule` que fica vivo ao fechar. Ele não é o do
    `VkReadback`, que é destruído no `Drop`; provavelmente é do core (não
    verificado).
  - **`paraLLEl-GS`** ficou de fora: só negocia pela v2 (`pgs_create_device`
    devolve false, "We only expect v2 interface", `GSRendererPGS.cpp`) e o
    ReEmu só tem a v1 de `libretro_vulkan.h`.
  - **`parallel_n64`** com `parallel-n64-gfxplugin=parallel`: GoldenEye com
    validação e sincronização, 900 quadros pelo anel, 1 pela CPU, nenhuma
    mensagem.

  Fontes: `libretro/main.c` (`libretro_select_hw_render`) e
  `GSDeviceVK.c` do `libretro/parallel-ps2`; `libretro/libretro.c` do
  `libretro/parallel-n64`; página de referência do `vkGetDeviceProcAddr`
  (registry.khronos.org).

- **2026-12-03 — SwanStation em Vulkan**. Com
  `swanstation_GPU_Renderer=Vulkan` o SwanStation entra em `VK_CAPABLE_CORES`
  e roda Vulkan no processo filho (C3), com o anel compartilhado e sem
  cópia pela CPU; `Auto` segue em OpenGL e `D3D11` no Direct3D. O catálogo
  passa a mostrar os selos OpenGL, Vulkan e DirectX. Akuji:
  - escala 1 (anel 1024×512), com `VK_LAYER_KHRONOS_validation` e a
    validação de sincronização: 1.200 quadros pelo anel, 0 pela CPU,
    nenhuma mensagem;
  - escala 8 (anel 8192×4096), sem as camadas: 600 quadros pelo anel em
    34,6 s. Com a validação de sincronização ligada, o teste estourou os
    90 s (≈12 quadros/s) sem nenhuma mensagem de erro. Os quadros pela CPU
    (31 de 631) vêm do anel sem slot livre enquanto o teste lê cada quadro
    de volta para conferir a cor, coisa que o app não faz.

  Fonte: `LibretroVulkanHostDisplay` do `libretro/swanstation` (interface de
  negociação v1/v2 e `set_image` do `libretro_vulkan.h`).

- **2026-12-03 — SwanStation em Direct3D 11**. Segundo core da Fase 2:
  com `swanstation_GPU_Renderer=D3D11` o SwanStation recebe o device D3D11
  do filho e o quadro vai ao app sem cópia pela CPU; `Auto` segue em
  OpenGL. Akuji em escala 1 e 8 (até 5120×3824), 1.200 quadros pelo anel,
  sem mensagens da camada de depuração do D3D11 nem da validação do
  Vulkan. O teste de cópia zero aceita outro core por
  `REEMU_TEST_D3D_CORE`. Fonte: `src/core/gpu_hw_d3d11.cpp` do
  `libretro/swanstation`.
  [Plano](ai-context/24-direct3d-por-core.md#fase-2--d3d11-nos-cores-um-por-vez)

- **2026-12-03 — Proteção do save do PSP**. Dois cuidados contra o save
  "corrompido" do Tekken:
  - **Bloqueio:** antes de subir o PPSSPP, a sessão abre o `/PPSSPP_ID` com
    `OpenFileMappingW` (`ppsspp_guard` no `core-loader-desktop`). Se ele
    existir e não for do próprio app, outro PPSSPP está aberto: o jogo não
    abre, com o erro `EmulatorAlreadyOpen` (código `emulatorAlreadyOpen`,
    mensagem em pt-BR, en e es). A checagem espera até 2 s por um PPSSPP
    que está fechando; o filho do jogo anterior já saiu antes dela. Fora do
    Windows não há checagem: o core do libretro só usa o contador no
    Windows (`Core/Instance.cpp`, ramo `__LIBRETRO__`).
  - **Cópia:** antes de cada jogo no PPSSPP, `<dados>/saves/PSP/SAVEDATA`
    vai para `<dados>/save-backups/psp/<carimbo>/SAVEDATA/` se mudou desde a
    última cópia (`manifest.txt` com caminho, tamanho e data de cada
    arquivo). A cópia é gravada em `.tmp` e renomeada no fim; ficam as 10
    mais novas. Uma falha só vai para o log, sem impedir o jogo.
  - Fontes: `Core/Instance.cpp` (`InitInstanceCounter`, `ID_SHM_NAME`),
    `Core/Config.cpp` (`Config::Load` chama o contador; o destrutor o
    solta), `Core/HLE/proAdhoc.cpp` (`getLocalMac`) e, no Microsoft Learn,
    `OpenFileMappingW` (devolve `NULL` sem o objeto) e "Kernel object
    namespaces" (nome sem prefixo fica no espaço da sessão).
  - Testes: `ppsspp_guard` (mapeamento criado e solto),
    `ppsspp_does_not_open_beside_another_ppsspp` (sessão inteira),
    `psp_save_backup` (cópia só com mudança, limite de 10, `.tmp` apagado)
    e a regra de erro no frontend. Falta o teste no app com um PPSSPP de
    verdade aberto.

- **2026-12-03 — Camada de depuração do D3D11 na cópia zero**. Com as
  "Ferramentas Gráficas" do Windows instaladas, o teste de cópia zero rodou
  com `REEMU_D3D_DEBUG=1` no filho e a validação do Vulkan (com
  sincronização) no app: Tekken em 1x (900 quadros) e 8x (1.200 quadros,
  anel 3840×2160), sem nenhuma mensagem da camada do D3D11 e sem `VUID` nem
  `SYNC-HAZARD`. Um controle positivo (cópia entre texturas de tamanhos
  diferentes) confirmou que a fila captura erros. As mensagens do DXGI
  (`IDXGIInfoQueue`) ficam de fora. Fonte: Microsoft Learn, "Software
  layers" do Direct3D 11.
  [Plano](ai-context/24-direct3d-por-core.md#fase-1--base-d3d11-no-filho)

- **2026-12-03 — Direct3D 11 sem cópia pela CPU**. O quadro do core D3D11
  vai para um anel de 3 texturas compartilhadas (handle NT + keyed mutex)
  que o app importa no Vulkan e copia na GPU para a textura da chain, sem
  passar pela CPU; qualquer falha segue pela leitura em par de stagings.
  No Tekken em 8x (RTX 3060), o `retro_run` caiu de 26,9 ms (leitura pela
  CPU) para cerca de 1 ms por quadro. Os dois pontos que a especificação
  não cobre (layout do conteúdo do D3D11 e o fim do prazo do keyed mutex)
  estão marcados como não verificados no plano. Fontes: Microsoft Learn
  (`D3D11_RESOURCE_MISC_FLAG`, `CreateSharedHandle`, `AcquireSync`,
  `ReleaseSync`) e as páginas de referência Vulkan de
  `VkWin32KeyedMutexAcquireReleaseInfoKHR` e
  `VkMemoryWin32HandlePropertiesKHR`.
  [Plano](ai-context/24-direct3d-por-core.md#fase-2--d3d11-nos-cores-um-por-vez)

- **2026-12-03 — Cartão de memória do PSP "corrompido" no Tekken**. Não era
  o arquivo nem a VFS: o save só abre com o mesmo OpenPSID com que foi
  gravado, e o PPSSPP monta os 6 primeiros bytes dele com o MAC do console.
  A instância 1 usa o MAC das opções `ppsspp_change_mac_address01..12` (o
  ReEmu guarda o que o core gerou na primeira vez); a partir da 2ª
  instância aberta na mesma sessão do Windows, o PPSSPP troca o MAC por
  `00:02:02:02:02:02` (o número da instância repetido), contado pelo
  objeto nomeado `/PPSSPP_ID` (`Core/Instance.cpp`, `getLocalMac` em
  `Core/HLE/proAdhoc.cpp`). Às 20:21:45 UTC o app abriu o Tekken enquanto
  um teste do PPSSPP pelo `reemu-core-host --run` ainda rodava; o jogo viu
  o save de "outro console" e o perfil novo nasceu preso ao PSID da
  instância 2. Confirmado com cópias: o save atual abre com o MAC
  `00:02:02:02:02:02` e não com o MAC guardado; um save criado e relido
  com o mesmo MAC abre, com e sem a VFS, em D3D11 e em OpenGL. Qualquer
  PPSSPP aberto junto (outro app, RetroArch, PPSSPP standalone) causa o
  mesmo.

- **2026-12-03 — Direct3D, Fase 2: PPSSPP pelo app**. O app manda ao filho o
  `deviceLUID` do Vulkan (só com `deviceLUIDValid`, pela especificação de
  `VkPhysicalDeviceIDProperties`) e o filho cria o device D3D11 nesse
  adaptador. A opção `ppsspp_backend=d3d11` liga a rota. O device passou a
  nascer no `SET_HW_RENDER`: uma falha vira recusa ao core, e não mais o
  PPSSPP caindo sem `context_reset`, achado num teste com um LUID
  inexistente. A coluna `render_backend` não muda, porque recriar
  `installed_cores` arriscaria as remoções em cascata
  ([SQLite](https://www.sqlite.org/foreignkeys.html)).
  [Plano](ai-context/24-direct3d-por-core.md#fase-2--d3d11-nos-cores-um-por-vez)

- **2026-12-03 — Direct3D, Fase 1: base D3D11 no processo filho**. O
  `core-loader-desktop` ganhou o crate `windows` 0.62.2 (a versão que já
  estava no `Cargo.lock`, autorizada pelo dono do projeto), os tipos de
  `libretro_d3d11.h` e `libretro_d3d12.h` com testes de layout e um device
  D3D11 que entrega a interface v1 ao core. O quadro sai do slot 0 do pixel
  shader dentro do `video_refresh` para uma staging e é lido pela CPU depois
  do `retro_run`. O PPSSPP rodou Tekken em D3D11 na RTX 3060, com `Map` de
  0,24 a 0,30 ms por quadro. Só liga com `REEMU_HW=d3d11`; o app ainda não
  oferece a opção. Fontes: `libretro_d3d11.h` (libretro-common `ae22debd`),
  `LibretroD3D11Context.cpp` do PPSSPP e, no Microsoft Learn,
  `D3D11CreateDevice`, `IDXGIFactory4::EnumAdapterByLuid`,
  `PSGetShaderResources`, `CopySubresourceRegion`, `D3D11_USAGE`,
  `D3D11_MAP_FLAG`, `Map` e `D3D11_MAPPED_SUBRESOURCE`. Não verificado:
  se a `d3dcompiler_47.dll` vem com todo Windows 10 e 11.
  [Plano](ai-context/24-direct3d-por-core.md#fase-1--base-d3d11-no-filho)

- **2026-12-03 — Direct3D, Fase 0: sondagem das DLLs**. O `reemu-core-host
  --run` ganhou `REEMU_HW_TRACE` e `REEMU_HW=d3d11|d3d12` para registrar o
  que cada core pede ao frontend. O `SET_HW_RENDER` passou a recusar
  contextos Direct3D, como manda o `libretro.h`; antes aceitava e o load
  falhava depois. Achados: o `pcsx2_libretro` do Buildbot já é o ParaLLEl
  PS2 v2.0.0, a DLL do SwanStation não tem D3D12, o Flycast não volta ao
  OpenGL quando o D3D11 é recusado e cai se a preferência for D3D12.
  Fontes: `libretro.h`, `libretro_d3d11.h` e `libretro_d3d12.h` do
  libretro-common `ae22debd`.
  [Resultado completo](ai-context/24-direct3d-por-core.md#resultado-da-fase-0-2026-12-03)

- **2026-12-03 — Computadores japoneses no Windows x64**. Neko Project II
  kai e Neko Project II (PC-98), QUASI88 (PC-88), X Millennium (Sharp X1) e
  Geartowns (FM Towns) adicionados ao catálogo, com as BIOS de cada um na
  tela de BIOS. Os binários do PC-98, do PC-88 e do X1 não abrem o ZIP
  inteiro: o loader extrai o disco de ZIP e 7z, e a biblioteca deixou de
  tratar o ZIP como o jogo nas pastas PC-98 e X1. A fumaça gera um D88 com
  setor de boot (x86 no PC-98, registro da IPL e Z80 no X1). O pacote
  FM Towns Marty das molduras passa a valer para o FM Towns.
  [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-12-03 — Família VICE no Windows x64**. VICE xvic, xplus4, xpet,
  xcbm2 e xcbm5x0 adicionados ao catálogo, com as plataformas VIC-20, Plus/4,
  PET, CBM-II e CBM-5x0 que a biblioteca já reconhecia pela pasta. A fumaça
  gera um programa BASIC tokenizado que cobre a tela pelo autostart e o
  compara com um programa de controle, em PRG e ZIP. O primeiro gerador
  falhou com `?SYNTAX ERROR`: no BASIC tokenizado o `=` é o token `$B2`.
  [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-12-01 — CoolbarEmu no Windows x64**. Core adicionado ao catálogo.
  A biblioteca reconhece CBE pela pasta Coolbar e o loader abre a mídia
  avulsa ou extraída de ZIP e 7z. [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-12-01 — Elektronika BK no Windows x64**. Core adicionado ao
  catálogo. A biblioteca reconhece BIN, IMG, DSK e BKD pela pasta.
  A extração preserva o nome de entrada para os modos BASIC e FOCAL.
  [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-12-01 — BBKEmu no Windows x64**. Core de BBK Electronic Dictionary
  adicionado ao catálogo. A biblioteca reconhece GAM em pastas BBK, e o
  loader extrai o GAM de ZIP ou 7z. A tela de BIOS separa os arquivos do
  A4980 e do A4988, com caminhos que respeitam as maiúsculas e minúsculas
  exigidas pelo core. [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-11-29 — b2 no Windows x64**. BBC Micro entrou no catálogo com
  disquetes SSD e DSD avulsos ou compactados. Instalação, varredura e
  abertura pela biblioteca passaram sem BIOS externa. A extração preserva
  o nome do disquete, e o teste confirmou a inicialização por CHAIN.
  [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-11-29 — AppleWin no Windows x64**. Apple II entrou no catálogo
  com disquetes, listas M3U e mídia em ZIP ou 7z. Um disquete próprio
  verificou vídeo e áudio sem BIOS externa. A rodada pela interface passou
  instalação, varredura, RetroPad A e restauração do save state após reabrir.
  [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-11-29 — Rust-DOS no Windows x64**. Core adicionado como alternativa
  para a biblioteca DOS. O teste de fumaça cobre COM, ZIP e DOSZ com vídeo,
  áudio e aceite da restauração do save state. A interface passou instalação,
  varredura, abertura e aceite do save state após reabrir. A rodada Linux está
  no backlog.
  [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-11-28 — Geolith no Windows x64**. Cartuchos `.neo` entram na
  prateleira Neo Geo MVS / AES, e Geolith é uma alternativa ao NeoCD para
  discos. Três cartuchos e o CD homebrew 240p Test Suite em CUE e CHD
  rodaram 1.800 quadros com áudio, vídeo e restauração de save states.

- **2026-11-28 — FB Alpha 2012 Neo Geo no Windows x64**. Core adicionado
  como alternativa de Arcade para ZIPs do conjunto 0.2.97.29. Cinco jogos
  rodaram com vídeo e áudio. Dois passaram a comparação do save state
  após a restauração. O core busca `neogeo.zip` junto ao jogo quando a BIOS
  vem separada. [Evidência e pendências](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-11-28 — FB Alpha 2012 CPS-3 no Windows x64**. Integração como
  alternativa para Arcade. Seis ZIPs locais passaram o teste nativo de
  1.800 quadros com vídeo, áudio e restauração de save state. A rotina
  de fumaça das variantes CPS-2 e CPS-3 usa os ZIPs fornecidos localmente.
  [Evidência e fontes oficiais](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-11-28 — FB Alpha 2012 CPS-2 no Windows x64**. O core entra no
  catálogo como alternativa para Arcade. Cinco ZIPs locais passaram
  no teste nativo de 1.800 quadros e na restauração de save state.
  A variante tem a mesma prioridade do CPS-1 em relação aos cores
  Arcade de uso geral. [Evidência e fontes oficiais](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-11-27 — FB Alpha 2012 CPS-1 no Windows x64**. O core entra no
  catálogo como alternativa para Arcade. O loader já preserva o ZIP e seu
  nome original conforme solicitado pelo core. Cinco conjuntos locais
  passaram o teste nativo de 1.800 quadros e a restauração de save state.
  A variante fica atrás dos outros candidatos Arcade com a mesma pontuação
  na escolha automática. [Evidência e fontes oficiais](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-11-27 — AmiArcadia no Windows x64**. A biblioteca separa Emerson Arcadia 2001,
  Interton VC 4000 e Elektor TV Games Computer. `.bin` depende da pasta para identificar o console.
  `.tvc` identifica Elektor e tem prioridade sobre `.bin` no arquivo compactado do AmiArcadia.
  Para programas Interton desconhecidos pelo CRC, o ReEmu aplica o modo Interton da biblioteca
  quando não há seleção explícita. A DLL 4.60 passou instalação pelo catálogo, abertura avulsa
  e compactada, vídeo, áudio, RetroPad e restauração de estado com programas de teste próprios.
  [Evidência e fontes oficiais](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-11-26 - mídia em disco por jogo e escolha manual no catálogo (parte 3 de 3)**.
  O protocolo `media://` guarda `hero`, `logo`, tela de título e até 8 capturas
  em `<dados>/media/<game_uuid>/`, compartilhando os arquivos entre dumps do
  mesmo jogo e servindo offline após o primeiro acesso (apenas URLs `https://`
  sem credenciais; vídeos seguem em streaming). Na gaveta de informações da
  página do jogo, "Escolher o jogo" pesquisa `GET /api/partner/v1/games/search`
  e envia o vínculo em `POST /api/partner/v1/games/claims`, aplicando os dados
  na hora com `state = 'manual'`.

- **2026-11-26 - catálogo do Alvanista na biblioteca (parte 2 de 3)**. Com a
  conta do Alvanista conectada e a chave ligada em Configurações > Metadados,
  a biblioteca resolve as ROMs em lotes de até 200 por
  `POST /api/partner/v1/games/resolve`, guarda o estado em `rom_resolution`
  (migração `0025`) e preenche `game_metadata` com `game_uuid`. Linhas antigas
  (`identified_at` nulo) ganham identidade em segundo plano uma por vez fora de
  jogo. Os provedores locais pulam arquivos `found`, `manual` e `pending` e
  continuam na cascata atual para `unknown` ou quando desconectado.

- **2026-11-25 — preparação da versão 0.1.19**. As integrações Libretro
  ampliaram o catálogo para 147 dos 261 cores com pacote desktop. Entraram
  plataformas como LaserDisc, Sinclair ZX81, Arduboy, Uzebox, VaporSpec,
  GameTank, Mega Duck e Handheld Electronic. A versão também inclui ajustes
  na identificação de ROMs e BIOS e a adaptação dos repositórios a SQLx 0.9.1.
  [Inventário e validações](ai-context/inventario-libretro.md#cores-já-no-catálogo)

- **2026-09-25 — `GET_INPUT_BITMASKS` anunciado**: pelo `libretro.h`, o
  frontend que responde `true` a `GET_INPUT_BITMASKS` (51 | EXPERIMENTAL)
  aceita `RETRO_DEVICE_ID_JOYPAD_MASK` (256) no `input_state` e devolve
  todos os botões num `int16_t`, bit N = botão de id N. O estado do RetroPad
  já era guardado assim (B=0 … R3=15), então a resposta é a máscara da
  porta. Core falso agora pergunta e lê a máscara como um core real; teste
  com A, Start e R3 (bit 15, `int16_t` negativo).

- **2026-09-25 — FSR, NIS e RCAS nos presets recomendados**: o pacote
  `slang-shaders` já trazia FSR 1 (`edge-smoothing/fsr`), NIS
  (`edge-smoothing/nis`) e RCAS (`sharpen/rca_sharpen`); CAS não vem nele.
  Conferido na doc da AMD (gpuopen.com/fidelityfx-superresolution): FSR 1 é
  espacial (sem histórico — serve pra emulação), EASU amplia pra resolução
  da tela e o RCAS dá nitidez depois, em espaço gama; o `fsr.slangp` segue
  isso. Os presets compilam (validação de campo) e rodam na GPU num teste
  novo (`field_render_upscalers`, tabuleiro 64×48 → 192×144, saída com
  contraste). Entraram na lista curada: "Ampliar com nitidez (AMD FSR)",
  "(NVIDIA NIS)" e "Só nitidez (RCAS)". Sem superfície nativa (modo canvas)
  o passe `viewport` amplia pra 3× o nativo.

- **2026-09-25 — proporção de tela muda em runtime (`SET_GEOMETRY`)**: o
  loader só logava o `SET_GEOMETRY` e, do `SET_SYSTEM_AV_INFO`, usava só o
  timing — a proporção de cada quadro ficava a do carregamento. Pelo
  `libretro.h` oficial, `SET_GEOMETRY` é o caminho indicado pra mudar a
  proporção sem reiniciar o vídeo (e ignora `max_width`/`max_height`). Agora
  os dois guardam `geometry_update` e o `DesktopCore` aplica depois de cada
  `retro_run`; a proporção segue nos metadados do quadro (superfície nativa)
  e no cabeçalho do `poll_frame` (modo canvas, agora 32 bytes). Core falso
  com ROM "GEOM" pede `SET_GEOMETRY` no 3º quadro; teste confere a mudança.

- **2026-09-25 — sem alocação por quadro no caminho software**: o
  `emu-session` lia cada quadro do anel de memória compartilhada num `Vec`
  novo (`reconstruct_frame`), liberado logo depois de apresentado. Agora a
  sessão tem um pool de até 2 buffers: `FrameRing::read_slot_into` copia pra
  um buffer reaproveitado, quem apresenta devolve o quadro com
  `EmuSession::recycle_frame` (`poll_frame` no modo canvas e o laço da
  superfície nativa), e um quadro substituído antes de ser apresentado
  também devolve o seu. Teste de integração com o core-fake confere que o
  buffer devolvido volta a ser usado.

- **2026-09-25 — OpenGL por hardware no Windows (WGL)**: o contexto GL dos
  cores vinha só do EGL, que o Windows não tem, então Beetle PSX HW, flycast
  e mupen64plus/parallel em GL não subiam lá. `gl_context.rs` agora separa a
  plataforma (`PlatCtx`): EGL no Linux (inalterado) e WGL no Windows, sem
  dependência nova (`windows-sys`) — janela oculta 1×1 com pixel format
  RGBA8/depth24/stencil8, contexto temporário pra obter
  `wglCreateContextAttribsARB` e o contexto final na versão e perfil do
  core (core, compat ou ES via `WGL_EXT_create_context_es2_profile`);
  `wglGetProcAddress` com fallback pro `opengl32.dll` (GL 1.1). O frame sai
  pelo readback (`glReadPixels`), como já era o caminho sem interop.
  Constantes e regras conferidas nas especificações da Khronos
  (`WGL_ARB_create_context`, `WGL_EXT_create_context_es2_profile`).
  Validado: clippy nas duas plataformas, testes de GPU real do EGL no
  Linux (readback e ring dma_buf). Falta rodar no Windows.

- **2026-09-25 — revisão de UI (heurísticas de Nielsen + guia Xbox/TV da
  Microsoft + Fluent 2)**. Telas capturadas em 1920×1080 com backend
  simulado; o que foi achado e corrigido:
  * H9 (recuperar de erros): erro de execução mostrava a página técnica do
    React Router em inglês. `RouteError` como `errorElement` — mensagem em
    português, "Tentar de novo"/"Voltar ao início", rail de pé, erro no log.
  * H6 (reconhecer > lembrar): jogo sem capa mostrava só as iniciais ("CA",
    "CA"…). Agora nome + plataforma no card.
  * H1/H10 (status e ajuda): "Jogar" desabilitado sem motivo visível (o aviso
    ficava escondido no pé da página). Aviso ao lado com botão "Abrir Cores".
  * TV (Microsoft: sem tooltip no controle, rótulos sempre visíveis): ações
    do detalhe do jogo com texto; confirmação de remoção no próprio botão
    ("Confirmar remoção"), em vermelho e separado.
  * H8/H4: texto do Fluent é `inline` mesmo com `as="p"` — título e
    descrição colavam ("Tema de corMuda…"); `block` onde faltava. Grade da
    plataforma com `auto-fill` (3 jogos viravam cards de ~560 px). "Limpar
    filtro" só com filtro ativo (antes: quadrado cinza vazio). Aba
    "Metadata" → "Metadados". Estado vazio de Controles explica o que fazer.
  * H7 (flexibilidade) / TV: "Tamanho da interface" em Aparência (100, 125,
    150%) com o zoom nativo do webview (`setZoom`, permissão
    `core:webview:allow-set-webview-zoom`) — a Microsoft pede ≥15 epx de
    texto a ~3 m e o Xbox renderiza a 200% em 1080p.

- **2026-09-25 — primeiro teste longo no Windows (RTX 3060)**: canvas WebGL
  confirmado (`canvas de vídeo: webgl`); download de ~40 cores, BIOS,
  PPSSPP, shaders e bezels ok; Mega Drive e GBA rodando com moldura.
  Problemas e correções:
  * `flycast` foi pela rota Vulkan in-process e derrubou o app
    (`STATUS_ACCESS_VIOLATION`). A escolha automática dessa rota agora só
    vale no Linux (validado); fora dele, só com `REEMU_HW=vulkan`.
  * Cores com render OpenGL por hardware não sobem no Windows: o contexto
    vem do EGL, que lá não existe. Mensagem de erro agora diz isso e sugere
    um core de software; WGL virou tarefa.
  * Uma ISO de PS3 ia para o PS1 (a checagem por "PLAYSTATION" pegava). O
    farejador reconhece as marcas do PS3 antes e deixa sem sistema.
  * Desempenho baixo com moldura, mesmo em core leve: no modo canvas a GPU
    compunha jogo + moldura no tamanho da moldura (1920×1080) e cada quadro
    voltava pra CPU e passava pelo IPC do WebView2 (~8 MB × 60/s). Agora
    `split_decoration`: o quadro sai só com o jogo (Mega Drive: ~290 KB),
    o cabeçalho do `poll_frame` (28 bytes) leva a geração da moldura e o
    retângulo do jogo, e a moldura vai uma vez por `decoration_image`; o
    `PlayScreen` empilha as duas camadas. A superfície nativa continua
    compondo na GPU. Teste de GPU novo + captura headless conferindo a
    posição (261,20 1401×1041 numa moldura 1920×1080).
  * Dois controles iguais (PS5) reconhecidos sem conflito — validado.
  * Prateleira "dançando" ao focar: `shelfFillWidth` arredondava a largura
    do card pra cima (`ceil`) e a fila passava da prateleira alguns px —
    virava rolável e o `scrollIntoView({ inline: 'center' })` do foco a
    deslocava. Agora largura fracionária truncada (nunca passa) e
    prateleira `fill` com `overflow-x: clip`. Medido em escala 125%: o 1º
    card fica parado em todos os 21 focos.
  * Texto serrilhado: `RouteTransition` e `riseIn`/`fadeIn` usavam
    `fill-mode: both`, deixando a tela presa numa camada composta (WebView2
    troca ClearType por antialias em cinza). Agora `backwards`.
  * Ícones borrados no rail: tamanho em `clamp(...vw)` fracionário + zoom
    por `scale`. Tamanho arredondado em múltiplos de 4 px (`round()`,
    pixel inteiro em 125/150/175%) e zoom pelo tamanho do ícone.
  * Separador do rail agora entre o sino e o desligar; legenda do destaque
    da tela inicial empilhada (saía "ContinuarJogo 2Super Nintendo").

- **2026-09-24 — página de downloads no GitHub Pages**
  (`https://kluis6.github.io/reemu/`): `site/` estático (HTML/CSS/JS puro),
  publicado pelo `pages.yml` quando `site/` muda. Lê as Releases da API do
  GitHub no navegador (cache de 10 min na sessão; 60 consultas/h por IP),
  então publicar uma Release já aparece sem novo deploy. Botão principal pelo
  sistema do visitante (AppImage/.deb no Linux, setup.exe/.msi no Windows),
  notas da versão mais recente abertas, antigas recolhidas, `.sig` e
  `latest.json` ocultos. Texto da API só via `textContent`. Visual da logo
  oficial (preto, neon verde → azul, linhas de CRT). Validado no Chrome
  headless (desktop, 390 px, sem versões, API bloqueada) com API simulada.

- **2026-09-24 — atualização automática, sino de notificações**:
  `tauri-plugin-updater` com comandos próprios (`updates.rs`:
  `update_check`/`update_install`, progresso pelo evento `update-progress`).
  Sem chave pública configurada, a verificação fica desligada, então o app
  não quebra antes de a chave existir. `requireSignedVersion` ligado (o CLI
  2.11 grava a versão na assinatura, o que bloqueia downgrade via manifesto
  adulterado).
  * Frontend: `useUpdateCheck` (8 s depois de abrir e a cada 6 h, só com o
    shell montado, nunca por cima do jogo) → notificação no sino
    (`NotificationBell`, acima do Encerrar, contador de não lidas) + toast
    com "Ver" → `UpdateDialog` (notas da Release, "Atualizar agora" com
    barra de download, "Fechar"). Depois do reinício, aviso "atualizado
    para X" com as novidades. O toast ganhou `action`; com botão, usa o
    layout multilinha (em uma linha o botão saía cortado).
  * CI (`release.yml`): assina se houver o secret
    `TAURI_SIGNING_PRIVATE_KEY` (`tauri.updater.json` →
    `createUpdaterArtifacts`), sobe os `.sig`, preenche o draft com
    `scripts/release-notes.sh` e, ao publicar a Release, o job
    `updater-manifest` gera o `latest.json` (`scripts/updater-manifest.mjs`)
    com as notas finais. Chaves `{os}-{arch}-{instalador}` + `{os}-{arch}`,
    conferidas contra o `get_urls` do plugin 2.12.
  * Validado: tsc, lint, vitest (+2 do parser das notas), clippy, check
    cruzado do Windows, scripts rodados localmente (notas desde a rc2;
    manifesto com `.sig` falsos) e capturas no Chrome headless com o
    backend simulado (toast, sino, lista, modal, progresso). Falta testar
    com Releases reais (depende da chave).

- **2026-09-24 — canvas de vídeo com WebGL**: o caminho `<canvas>` (padrão
  no Windows) desenhava com `putImageData`, que converte e copia o frame na
  CPU a cada quadro. Agora `lib/frameRenderer.ts` sobe o frame como textura
  WebGL (`texImage2D` na troca de tamanho, `texSubImage2D` no resto) e a GPU
  desenha um quad *nearest*; sem WebGL (ex.: WebKitGTK sem compositing) cai
  no `putImageData` de antes. O `PlayScreen` só redesenha quando chega frame
  novo e registra no log do Rust qual renderizador pegou
  (`canvas de vídeo: webgl|2d`). Trata perda/restauração de contexto.
  Validado no Chrome headless (SwiftShader) com frame assimétrico: WebGL e
  2D dão a mesma imagem, sem inverter nem espelhar. Falta ver no WebView2.
- **2026-09-24 (fim de noite) — desempenho: cópias e pacing**:
  * Conversor RGBA reusa buffer (`to_rgba8_into`/`to_rgba8_slice`): no
    caminho principal (core de software + GPU) era um `Vec` novo por
    quadro. Medido em release: 256×224 64→46 µs, 640×480 269→225 µs por
    quadro (7–28%; pouco em absoluto frente aos 16,67 ms).
  * Bug que já existia: com buffer de core mais curto que o declarado,
    `src.get(y*pitch..)` devolvia fatia vazia no limite exato e o índice
    entrava em pânico. Agora exige a linha inteira e zera o resto.
  * Canvas sem GPU converte direto no `Vec` da resposta IPC (sem RGBA
    intermediário nem a cópia do `pack_frame`) quando não há rotação.
  * `reemu-core-host`: o buffer do frame volta pro core depois de copiado
    pro anel (`DesktopCore::recycle_frame_buffer`) — sem alocação por
    quadro no callback de vídeo.
  * Pacer: recuperação de atraso limitada a 2 quadros (era 4, ~66 ms
    rodando sem dormir — "acelerava" e dava pico de CPU). Teste falha com
    o limite antigo.
  * Prioridade do processo do core: `ABOVE_NORMAL` no Windows; `nice -5`
    no Unix quando há privilégio (senão segue normal, log em debug).

- **2026-09-24 (madrugada) — metadata, DOS/ScummVM, PPSSPP, plano Rust**:
  * **ScreenScraper em todos os sistemas do scan** (eram 15): ids tirados da
    tabela do ES-DE (GPL, `ScreenScraper.cpp`) — os 15 que já existiam
    batem com os de lá. Consulta também por **MD5** (`md5=`), e `rommd5`
    igual conta como hash exato. Teste lê o `systems.rs` e exige id nos
    dois provedores pra todo sistema.
  * **TheGamesDB de reserva** quando o ScreenScraper não acha: busca por
    nome (tags `(USA)`/`[!]` removidas) + plataforma (ids do
    `GamesDBJSONScraper.cpp` do ES-DE), capa por `/Games/Images`. Sempre
    pra revisão. Chave no chaveiro (conta `thegamesdb`; `credentials.rs`
    generalizado pra N segredos, mesma migração/fallback). Não testado com
    chave real. IGDB **não** feito (sem fonte pública dos ids de plataforma).
  * Migration 0011 reenfileira os "não encontrado" (`external_id` vazio) —
    sugestões rejeitadas pelo usuário não voltam (conferido com SQL).
  * Selo de pendências de metadata no ícone de Configurações do rail.
  * **DOS e ScummVM no scan**: `.scummvm`/`.dosz` exclusivos; `.zip/.exe/
    .com/.bat/.conf` só SOLTOS na pasta `dos/` (`folder_only_flat` — os
    `.exe` de dentro da pasta de um jogo não viram entradas). +3 variantes
    do DOSBox no catálogo (127). Teste de scan com a árvore realista.
  * **Loader respeita `block_extract` / extensão aceita pelo core**: não
    extrai o `.zip` se o core quer o arquivo inteiro (regra do RetroArch).
    Conferido no DOSBox Pure real (`block_extract = true`). Antes um `.bin`
    dentro do zip de um jogo de DOS seria extraído e passado no lugar.
  * **Assets do PPSSPP**: `system_files.rs` baixa `assets/system/PPSSPP.zip`
    do buildbot (GPL, 193 arquivos), extrai em pasta temporária e troca
    atomicamente; teste com o pacote real. Linha própria na tela de BIOS.
  * Tela de BIOS usava um mapa de nomes próprio sem os sistemas novos
    (Amiga/Atari/MSX/DS apareciam como id cru) — agora `platformLabel`.
  * Aba Cores em grade de 2 colunas (3 a partir de 1600 px), com a área de
    Configurações liberada até 1400 px só nessa aba; toast com mais padding.
    Conferido por captura (Chrome headless com backend simulado).
  * `docs/ai-context/14-emuladores-nativos-rust.md`: levantamento de
    licenças (API do GitHub + texto) e plano de recriação em Rust a partir
    de fontes permissivas (ares ISC como base), bloqueado até a
    compatibilidade total com libretro.

- **2026-09-24 (noite) — desempenho, tempo de jogo, tema, BIOS, teste
  intermitente** (medições com `REEMU_PERF=1`, core falso de teste):
  * `reemu-video-pump` dormia 15 ms fixos + render, fora de fase com os
    16,67 ms do core: perdia **11 de 91 frames (12%)** com 3 ms de render.
    Agora acorda por `EmuSession::wait_for_frame` (`Condvar` no próprio
    `latest_frame`; espera fora do portão da VkQueue) — 0 perdidos. Teste
    `presenter_waking_on_frame_does_not_drop_frames` falha com o sleep
    antigo. O `Mutex` do `latest_frame` ficou: o frame é MOVIDO, o lock
    dura nanossegundos — trocar por `ArcSwap` não compraria nada.
  * Pacing: `core_loader_desktop::Pacer` (um só pro core-host e pro
    Vulkan in-process) com margem de spin adaptativa ao atraso real do
    `sleep` (150 µs–2 ms): spin **33 → 6,3 ms/s** de CPU, mesma precisão
    (16,67 ms, p99 igual, 0 atrasados).
  * Áudio: buffer de conversão reusado no `push_samples`; `drain_audio`
    do core devolve um `Vec` já com a capacidade do anterior (antes ~9
    realocações por frame).
  * Canvas: `FrameProcessor::process_packed` faz o readback direto no
    `Vec` da resposta IPC (cabeçalho + RGBA) — sem a 2ª cópia do frame
    inteiro (8 MB/frame em 1080p). Teste de GPU compara com `process`
    (largura 50 → exercita o padding).
  * Tempo de jogo: `roms.play_time_secs` (migration 0010) + `play_clock.rs`
    (amostra 1×/s, só conta `Running`, grava a cada 10 s e quando para /
    troca de ROM). `play_time_at_save` dos save states preenchido; página
    do jogo e menu de pausa mostram.
  * Tema: preset "Alto contraste" (base `teamsHighContrastTheme`; teste
    confere AAA 7:1 nos pares de texto) e escolha salva em
    `<dados>/appearance/theme.json` — o `localStorage` é por origem e
    perdia o tema entre dev/produção/Windows. Migra o valor antigo.
  * BIOS: Amiga, Atari 5200, Atari 8-bit, MSX e DS em `domain::bios`,
    conferidos nos docs E nos `.info` (20 MD5, comparados por script).
    Nenhum obrigatório: cada sistema tem um core no catálogo que roda sem.
  * Teste intermitente `pause_freezes_emulation_then_resume`: corrida real
    — `SetPaused` era "dispara e esquece" e um `FrameReady` do frame em
    andamento chegava depois do retorno. Agora o filho confirma
    (`ToParent::PausedAck`) e o pai espera. Sob 16 núcleos ocupados: antigo
    **6/40 falhas**, novo **0/40**.

- **2026-09-24 (noite) — Windows: dev não subia**:
  * `beforeDevCommand` compilava o core-host ANTES do Vite (mudança da manhã)
    e o `cargo tauri dev` só espera o Vite 180 s (tauri-cli 2.11.5,
    `dev.rs`, 90 × 2 s) → num clone novo no Windows estourava com `Could
    not connect to http://127.0.0.1:1420`. Agora `scripts/dev-before.mjs`
    (via `pnpm -w run tauri:before-dev`) sobe o Vite na hora e compila o
    core-host em paralelo; o `cargo run` do app espera a trava do `target/`,
    então a ordem continua garantida. Validado no Linux (ordem + nada sobra
    rodando ao encerrar).
  * Surface nativa fora do Linux ligava o wgpu no HWND da janela, atrás da
    janela filha do WebView2 (jogo invisível; `set_hidden`/`show` são no-op
    fora do Wayland). Padrão agora é `<canvas>` fora do Linux
    (`REEMU_NATIVE_VIDEO=1` força).
  * `scripts/check-windows.sh`: `cargo check` cruzado pra Windows com
    compilador C falso nos build scripts; job novo no CI.
  * STEP_BY_STEP › Windows: pré-requisitos exatos (MSVC, toolchain `-msvc`)
    e tabela de erros comuns.

- **2026-09-24 (noite) — catálogo de cores 69 → 124**: `scripts/gen_core_catalog.py`
  gera as entradas a partir do `libretro-core-info` oficial, cruzando com a
  listagem do buildbot e com o `library-scan`. Entra o core que: é da
  categoria `Emulator`; existe no buildbot de Linux E Windows; tem um
  sistema (campo `database` do `.info`) que o scan reconhece pela tabela de
  pastas (`system_from_folder_name`) ou é arcade; e roda em software ou
  OpenGL desktop. Fora: Vulkan/Direct3D/GLES-only e `hw_render = true` sem
  API declarada (só o Beetle PSX HW foi validado em Vulkan, doc 12);
  `play_libretro` (PS2 em GL sem declarar) e `mesen2_libretro` (nome
  gigante, sistemas já cobertos) por exclusão manual. Os 110 zips (55 × 2
  SOs) conferidos por HTTP `Range` (têm o `<id>.so`/`.dll` que o
  `download()` procura); amostra de 12 cores baixada e carregada via
  `retro_api_version`/`retro_get_system_info` sem erro. Aba Catálogo ganhou
  filtro por nome/sistema.

- **2026-09-24 (tarde) — shaders do upstream, capas no Windows, release**:
  * Upstream `libretro/slang-shaders@afb1416` tinha derrubado a validação de
    campo pra 92,9%. Duas correções no `shader-slang`, cada uma com teste
    unitário que falha sem ela:
    - koko-aio 1.9.101 (176 presets): `#define FPS_ESTIMATE_PASS
      avglum_passFeedback` + `uniform sampler2D FPS_ESTIMATE_PASS` atrás de
      `#if FPS_ESTIMATE_PASS != avglum_passFeedback`. O
      `split_sampler_aliases` pulava nomes já declarados como global; agora
      o `#define` prevalece (pro preprocessador a decl declara o ALVO), o
      `#if` fica com identificadores não definidos (`0 != 0`), como no
      RetroArch.
    - vectorscale novo (4 presets): `findLSB`/`findMSB` de `uint` devolvem
      `int`, o naga tipa como `uint` → `InvalidStoreTypes`. Helpers
      `reemu_findLSB`/`reemu_findMSB` em `patch_missing_builtins`.
    - Resultado: 2651/2658 = 99,7%, zero regressão contra a lista anterior
      (todos os 2547 continuam), `working-presets.txt` atualizado (+104).
  * Capas no Windows: `boxart` era `cover://localhost/<id>`, mas o WebView2
    só intercepta `http://cover.localhost/` pra subrecurso (conferido no
    `custom_protocol_workaround` do wry 0.55.1). `covers::cover_url` escolhe
    por plataforma. Não testado em Windows real.
  * **IPC com `wmem_max` padrão**: com o CI verde no rustfmt (vermelho desde
    pelo menos 2026-09-18, então os testes não rodavam lá), apareceu
    `roundtrips_a_2mb_message_inline` falhando. No padrão do Linux
    (`net.core.wmem_max` = 212992) o `SO_SNDBUF` fica em ~416KB e qualquer
    mensagem inline maior dava `EMSGSIZE` — save state de SNES (~800KB)
    inclusive. Esta máquina tem `wmem_max` = 4MB, por isso nunca apareceu
    aqui. `send` agora cai pro memfd no `EMSGSIZE`; teste novo força o
    buffer pequeno. Suíte inteira rodada com o buffer simulado do CI: ok.

- **2026-09-24 — revisão geral + melhorias fora do backlog**:
  * `cargo fmt --check` falhava em 20 arquivos (CI vermelho no 1º passo) →
    `cargo fmt --all`; hook `.githooks/pre-commit` (rustfmt + oxlint, ativar
    com `git config core.hooksPath .githooks`).
  * `beforeDevCommand` agora compila o `reemu-core-host` — `cargo tauri dev`
    direto funciona (antes só via `scripts/dev.sh`).
  * `STEP_BY_STEP.md` reescrito (era do scaffold): deps de sistema iguais às
    do CI (`libudev-dev`/`libasound2-dev` incluídos), fluxo dev atual.
  * **CSP** definida em `tauri.conf.json` (era `null`); violações vão pro log
    via `js_log` (`main.tsx`). Validada num build de produção (`tauri://`):
    `cover://`, `https:`, `blob:` e `data:` passam, origem não listada é
    bloqueada; `dangerousDisableAssetCspModification: ["style-src"]` porque
    o Griffel injeta `<style>` em runtime (nonce desligaria o
    `'unsafe-inline'`).
  * **Senha do ScreenScraper no chaveiro do SO** (`credentials.rs`, crate
    `keyring` 3) em vez de texto puro no SQLite; senha antiga migra na
    primeira leitura; sem chaveiro, cai no banco como antes (com `warn!`).
  * **Vitest no frontend** (17 testes: `shelf`, `platform`, `initials`,
    `useThemeStore`) + passo `test` no CI. Um dos testes confere que todo
    `system_id` de `library-scan/src/systems.rs` tem rótulo em
    `lib/platform.ts`.
  * `commands.rs` (2719 linhas) → `commands/` (10 módulos por área);
    `gpu.rs` (5062) → `gpu/` (`mod`, `chain`, `input`, `specs`, `pipelines`,
    `textures`, `vk_blit`, `tests`). Só mudou onde o código mora, a lógica
    é a mesma: a comparação linha a linha contra o original mostrou só
    cabeçalhos, visibilidade `pub(super)` e reflow do rustfmt.
    Validação de campo depois da divisão: 2470/2658 = 92,9% contra o
    upstream atual, mas a queda vem do upstream (koko-aio 1.9.101 e reescrita
    do vectorscale). O mesmo código passa 173/179 no koko-aio de antes do
    sync e 2/2 no vectorscale antigo, os números do baseline. Ver TASKS.md.

- **2026-08-30 — Etapa 04 fatias 3c/4/5 + modo Xbox + fixes**:
  * **Shader por jogo/sistema no DB** (fatia 3c): `ShaderChainStore`
    (upsert/list/set/clear assignment) em `ShaderChainRepo`; builtins semeados
    no startup; `set_shader(name, scope, rom_id)`; `load_game` resolve em
    cascata rom→sistema→default. `RomDetail` tem `<Select>` de shader do jogo.
  * **Decoração / bezels** (fatias 4+5) — **VALIDADO pelo usuário 2026-08-30**:
    `scan_decoration_pack` (Bezel Project/RetroBat, deep-scan `WalkDir`),
    `DecorationStore` em `DecorationRepo`, `import_pack` casa stem→rom_id
    (contra TODAS as linhas de ROM que batem — a lib pode ter duplicata),
    composição no `gpu.rs` (jogo no viewport do `.cfg` ou centralizado 4:3 +
    bezel alpha-blend), exclusão mútua com shader que já traz moldura.
    Comandos `import_decoration_pack` / `clear_decorations` em Config › Vídeo.
    - **Bug 1**: biblioteca duplicada (2 drives, mesmo rótulo "Novo volume") →
      bezel casava a linha errada. Fix: `match_roms` grava pra todas.
    - **Bug 2 (o que travava)**: bezels do Bezel Project são **PNG paletado +
      tRNS**; `decode_png` só tratava RGB/RGBA → erro silencioso. Fix:
      `Transformations::EXPAND | STRIP_16` + normalização → RGBA8. +1 teste.
  * **Remover ROMs**: comando `remove_rom` (1) + `remove_rom_system` (snes/nes/
    …) + `remove_rom_source` (pasta de origem) + `clear_library`. UI: chip
    "Gerenciar biblioteca" na tela Meus jogos + "Remover sistema" no cabeçalho
    de cada seção.
  * **Modo Xbox (etapa 07)**: `/` virou **Início** (`Home`: hero + faixas
    "Continuar jogando" / "Adicionados recentemente"); a biblioteca completa é
    `/library` ("Meus jogos", grade vertical por sistema). Busca global (Y / `/`
    / campo centralizado), menu de contexto no cartão (☰ / clique-direito),
    dicas de botão cientes de contexto, `last_played_at` / `added_at` no
    `RomDto`. **`styles/xbox.css` migrado 100% pra Griffel** (`styles/xbox.ts`,
    `makeStyles` + `tokens`); doc novo `docs/design/fluent2.md`
    (<https://fluent2.microsoft.design/>).
  * **Foco do controle nos menus**: o anel só respondia a `:focus-visible`, que
    o WebKitGTK não marca no `.focus()` vindo de evento Tauri → foco movia
    invisível. Trocado por `:focus`; `focusNav` pula o campo de busca.
  * **Fatia 6 — parâmetros de shader na UI (2026-08-30)**: `FrameProcessor`
    guarda `param_meta` (dos `#pragma parameter`); `set_shader_param(name,val)`
    clampa e entra no uniform buffer sem rebuild. `ShaderChainStore` ganhou
    `set_parameter_override`/`clear_parameter_overrides` (tabela
    `shader_parameter_overrides` já existia; upsert por `assignment_id::key`).
    Comandos `get_shader_params` / `set_shader_param(scope?)` /
    `reset_shader_params(scope?)`. `apply_resolved_shader_ex` aplica os
    overrides do assignment ao carregar o jogo. Front: `<ShaderParams>`
    (sliders Fluent + "Restaurar padrões", debounce 200ms) em `SettingsVideo`
    (scope default) e `RomDetail` (scope rom; ganhou "Carregar .slangp…" por
    jogo). +1 teste (`shader_parameter_overrides_roundtrip`). **Etapa 04 →
    `done`.**
  - VERIFICADO: `cargo test --workspace --all-features` (todos ok) + `clippy -D
    warnings` limpos; `tsc -b` / `oxlint` / `vite build` limpos.
- **2026-08-27 — Setup local**: bootstrap completo. `packages/app-desktop`
  (Vite+React19+Fluent+Zustand+TanStack Query) e `apps/desktop/src-tauri`
  (`reemu-desktop`, linka `domain`+`db`). `cargo tauri dev` abre a janela.
- **2026-08-27 — Etapa 01 (`done`)**:
  - Migration `0001` corrigida: `UNIQUE(scope,system_id,rom_id)` (não previne
    duplicata no SQLite) → CHECK de forma + índices únicos parciais por escopo;
    índices em todas as FKs; `ON DELETE CASCADE`. `foreign_keys` ligado por
    conexão no `pool.rs`.
  * `domain`: novo `error::RepoError`; traits de DB viraram `async` (`#[async_trait]`,
    decisão do usuário); novos ports/models `library::{Rom,RomRepository}`,
    `audio::AudioConfigRepository`, `core_loader::{InstalledCore,InstalledCoreRepository}`,
    `core_options::CoreOptionsStore::replace_schema`.
  * `crates/db`: `pool.rs`, `cascade.rs` (resolução rom→system→default genérica,
    1 função pros 2 casos), `convert.rs` (mapa enum↔CHECK do banco). Repos:
    `ShaderChainRepo`, `DecorationRepo`, `CoreOptionsRepo`, `AudioConfigRepo`,
    `InstalledCoresRepo`, `RomsRepo`, `SaveStateRepo`. **18 testes** de
    integração (SQLite in-memory) — cascata (3 escopos + none), FK/CHECK,
    upsert, cascade delete.
  * `save_state`: `SaveStateMetadata`/`SaveRamMetadata` ganharam `id`; port
    dividido — `SaveStateManager` (alto nível, core-loader, etapa 08) vs
    `SaveStateRepository` (só metadata, implementado agora).
  * **Fica pra depois (não bloqueia)**: métodos de *escrita* de assignment
    (criar/editar preset por rom/sistema) entram junto da UI (etapa 04/07);
    wiring dos repos no shell Tauri (managed state) é etapa 03.
- **2026-08-27 — Infra**: `rust-toolchain.toml` (1.97), `rustfmt.toml`,
  `.editorconfig`, `LICENSE` (MIT), `.github/workflows/ci.yml` (fmt/clippy
  `-D warnings`/test + oxlint/build do frontend). `cargo fmt --all` aplicado no
  workspace. Nada commitado ainda (a pedido).
- **2026-08-27 — Etapa 02 (`done` no caminho software)**: crate
  `crates/core-loader-desktop`. HW render GL (passo 4) fica como próximo item
  fora do MVP-software (Vulkan já era backlog/etapa 12); o `Renderer` tem o
  encaixe `FrameOrigin::HardwareTexture` pronto.
  - FFI libretro em `src/sys.rs` (valores/layout conferidos contra `libretro.h`
    do RetroArch — structs `retro_system_av_info`/`retro_hw_render_callback`,
    enums, `RETRO_ENVIRONMENT_*`).
  * `RawCore` (libloading + símbolos `retro_*`), `ffi_state` (estado global +
    callbacks `extern "C"` — libretro é **um core por processo**, sem userdata
    nos callbacks), `DesktopCore` (= `FrameSource`, cada `next_frame` roda um
    `retro_run`), `DesktopCoreLoader` (`CoreLoader` + `load_core` concreto).
  * **Caminho software-only completo**: dlopen → `retro_run` → `video_refresh`
    (buffer cru, repack sem padding) → `Frame::SoftwareRawBuffer`. `SET_HW_RENDER`
    é detectado, os requisitos persistidos (`InstalledCoreRepository`) e no cache,
    e o load recusado com `CoreLoadError::HwRenderUnsupported`.
  - Ponto de extensão de save state pronto (`request_save_state` /
    `poll_save_state` / `serialize_state`) — implementação real é etapa 08.
  - Teste: **core-fake em C** (`fixtures/testcore.c`, compilado pelo build.rs
    p/ .so) — 8 testes de integração (load/run/frames, save state, save RAM,
    core options, rejeição de HW core, um-por-processo, not-found).
  * **2026-08-28** — descoberta de cores + core options + save RAM:
    - `discover.rs` — `discover_cores(dir)` varre `*_libretro.<suf>`, espia
      `retro_get_system_info`/`retro_api_version` (sem `retro_init`).
    - `coreopts.rs` — parse de `SET_VARIABLES` (v0) / `SET_CORE_OPTIONS` (v1) /
      `SET_CORE_OPTIONS_V2` + variantes `_INTL`; `GET_VARIABLE`/`GET_VARIABLE_UPDATE`
      agora funcionam (`GET_CORE_OPTIONS_VERSION` → 2). API livre de thread:
      `core_options()` / `core_option_values()` / `set_core_option()` /
      `set_pending_core_option_values()` (valores do DB aplicados no load).
    - `DesktopCore::{save_ram, restore_save_ram}` — `retro_get_memory_data`/
      `_size(RETRO_MEMORY_SAVE_RAM)`.
  * **Próximo (fora do MVP-software)**: passo 4 — contexto GL real +
    callbacks (`get_current_framebuffer`, `get_proc_address`, `context_reset`),
    validado com um core GL real. Input (`input_state`) é stub aqui (etapa 05);
    áudio agora sai de verdade via `drain_audio` → `emu-session` → `CpalAudioSink`
    (etapa 06). `domain`: `frame_source` ganhou `SoftwarePixelFormat`;
    `core_loader` ganhou `SystemAvInfo` e o trait `LoadedCore` (substituiu o
    marker `LoadedCoreHandle`).
- **2026-08-27 — Etapa 06 (`in-progress`)**: `crates/audio-desktop`.
  * `rate_control.rs` — DRC como **função pura** (fração de buffer → fator de
    ajuste do resample, limitado a ±delta). 6 testes.
  * `sink.rs` — `CpalAudioSink` impl `domain::audio::AudioSink`: cpal 0.18,
    ring buffer, **resample linear de razão variável** (estado entre chamadas),
    fallback pro dispositivo padrão se o `output_device_id` salvo não existir
    (device por `DeviceId` persistente, não índice). 2 testes de resampler.
  * `domain::audio::AudioSink` perdeu `Send + Sync` (a `cpal::Stream` é `!Send`);
    `emu-session` recebe uma **factory `Send`** e constrói o sink na thread do
    core. `FocusController`/pause → `sink.pause()`/`resume()`.
  - App: lê o `AudioConfig` persistido no startup e passa pra factory.
    **Verificado**: o stream cpal abre neste sistema (sem erro).
  * **2026-08-30 — pacing + build otimizado** (travadas no GBA): o `core_loop`
    (session.rs) passou a pacear por **acumulador** (`next_deadline`) + **spin**
    no último ~1.2ms em vez de `thread::sleep` puro (que passa do ponto no
    Linux e causa microstutter, pior em cores com fps ≠ 60 como GBA 59.73).
    `poll_frame` era chamado ~250×/s → o fetch loop da `PlayScreen` agora
    espera ~11ms após pegar um frame. `Cargo.toml` raiz ganhou
    `[profile.dev] opt-level=2` + deps em `-O3` (sem isso o pipeline não
    sustenta 60fps em `cargo tauri dev`) + `[profile.release]` lto/1-cgu.
  * **2026-08-30 — aplicar ao vivo (etapa 06 `done`)**: `Command::ReloadAudio(
    AudioSinkFactory, reply)` + `EmuSession::reload_audio()` — recria o
    `AudioSink` na thread do core (dropa o stream cpal antigo antes). O comando
    `update_audio_config` persiste E chama `reload_audio` com a config nova
    (spawn_blocking). Muda device/sample rate sem recarregar o jogo. Toast
    "Áudio salvo e aplicado".
  - Falta (backlog): validar sessão longa sem glitch (core real + ouvir —
    usuário); resampler linear → `rubato` se a qualidade não bastar.
- **2026-08-27 — Etapa 05 (`in-progress`)**: input.
  * `core-loader-desktop`: `RetroPadState` global (atômico, por porta) fiado
    no callback `retro_input_state_t` (RetroPad digital). 2 testes.
  * `crates/input-desktop`: `sdl_db` — parser do SDL_GameControllerDB
    (swap Nintendo↔Xbox, `bN`/`hN.M`/`aN`), testado com string real de Xbox;
    `ComboHotkeyResolver` impl `HotkeyResolver` (combinação hold+press, combo
    vence tecla única); `KeyboardMap` + `web_code_to_retropad` (`KeyboardEvent.
    code` → RetroPad). ~11 testes.
  - App: comando `input_key` (Escape/F1 = hotkey de menu; senão teclado →
    RetroPad só em `GameFocused`); hook `useKeyboardInput` encaminha
    keydown/keyup. `FocusController` limpa o pad ao entrar no menu.
  * **2026-08-28** — `gilrs`: `input-desktop::GamepadPoller` (poll de gamepad
    físico numa thread de `emu-session`, `enable_gamepad`), `Button` normalizado
    → RetroPad (convenção libretro), 1ª controle = porta 0; botão `Mode` →
    toggle de menu (via `take_menu_request` no loop de eventos). +4 testes.
  * **2026-08-28** — UI de captura de binding: `input_desktop::capture` (flag
    global; enquanto ligada, teclado/gamepad vão pro frontend por
    `emit("raw-input-captured")` em vez de irem pro jogo). Comandos
    `start_binding_capture` / `cancel_binding_capture` / `save_binding`
    (`target` = `system_hotkey` | `controller_mapping`, ambos com combinação
    hold+press) / `list_system_hotkeys` / `clear_system_hotkey` /
    `list_controller_mappings`. `db::SystemHotkeysRepo` +
    `db::ControllerMappingsRepo` (trigger/layout serializados em JSON). +3
    testes. Frontend: `useBindingCaptureStore` (Zustand transitório, janela de
    ~300ms), `<BindingCapture>` (diálogo único), seção "Atalhos de sistema" em
    Settings.
  * **2026-08-28** — `HotkeyResolver` ligado ao DB em runtime:
    `input_desktop::held` (conjunto segurado global, teclado + gamepad),
    `AppState.hotkeys: Mutex<ComboHotkeyResolver>` semeado do `system_hotkeys`
    no startup (default `ToggleMenuOverlay` = `F1`; `Esc` fica hardcoded como
    rede de segurança). `commands::poll_hotkeys` roda a cada frame no loop de
    eventos ANTES do roteamento pro jogo (prioridade), dispara 1×/aperto:
    `ToggleMenuOverlay` alterna o foco, `QuickSave`/`QuickLoad` emitem
    `hotkey-action` (frontend só avisa por toast — falta contexto de ROM).
    `save_binding`/`clear_system_hotkey` recompõem o resolver. `FocusController`
    limpa o `held` na transição. +2 testes.
  * **2026-08-28** — mapeamento de controle do DB em runtime:
    `input_desktop::mappings` (override global lido pela thread de gamepad;
    `set`/`resolve`, combinação suportada). `GamepadPoller` agora recompõe o
    RetroPad por porta a cada evento a partir dos índices físicos segurados
    (`down` por gamepad + diff contra `applied`), usando o override do `guid`
    se houver, senão o mapa fixo do `gilrs`. `PollOutcome.gamepads`
    (`(guid, nome)` conectados) → `EmuSession::connected_gamepads()`. Comandos
    `list_gamepads` / `clear_controller_mapping`; `save_binding` e o startup
    republicam o override. Frontend `<ControllerMappings>` (seção "Controles"
    em Settings): junta gamepad conectado + mapa salvo, grade de 16 botões
    RetroPad com rebind/`+`, "Limpar mapa". +1 teste.
  * **2026-08-28** — fechamento da etapa 05:
    - stick esquerdo → d-pad (`GamepadPoller` trata `AxisChanged`, limiar 0.5,
      alimenta a mesma recomposição de RetroPad). +1 teste.
    - `QuickSave`/`QuickLoad` reais: `AppState.current_rom` (setado por
      `load_game(rom_id)`), `QUICK_SLOT = 0`, `poll_hotkeys` dispara uma task
      async que grava/restaura via `save_state.rs` e devolve toast por
      `hotkey-action {action, ok, message}`.
    - `device_port_assignment`: `domain::input::DevicePortRepository` +
      `db::DevicePortsRepo` (cria linha vazia em `controller_mappings` pro FK) +
      `input_desktop::mappings::{set_ports,port_for}` (poller consulta antes da
      ordem de conexão). Comandos `set_device_port`/`clear_device_port`/
      `list_device_ports`; `<Select>` de porta por controle na UI. +1 teste.
    - rótulos amigáveis do botão físico na UI (`describeRawInput`: "A (baixo)",
      "D-pad ↑", "Guia"…).
    - `<IdleScreen>` — tela cheia opaca quando `session_state == Idle` (a
      webview transparente só faz sentido com jogo rodando).
  * **2026-08-29 — validado em hardware (DualSense/PS5)**: jogo reconhece o
    controle (RetroPad OK), áudio OK. **Bug**: os menus não respondiam ao
    gamepad — o `useGamepadNav` dependia da Gamepad API do navegador, que o
    WebKitGTK 2.52 nesse setup não expõe (nunca dispara `gamepadconnected`).
    - Correção: navegação de menu passou a ser resolvida pelo **gilrs no
      backend**. `input_desktop::gamepad`: novo `NavPulse` (Up/Down/Left/Right/
      Confirm/Back) com edge-detection + auto-repeat (delay 380ms, repeat
      150ms); `PollOutcome.nav`. `emu-session`: `Shared.nav` +
      `EmuSession::take_nav_pulses()`. Shell: emite `menu-nav` no loop de
      eventos, **só quando `session.state() != Running`** (Idle no launcher,
      Paused no menu de pausa — durante o jogo o d-pad vai só pro RetroPad).
    - Frontend: `lib/focusNav.ts` (`moveFocus` extraído do hook), `onMenuNav`
      em `tauri.ts`, `useGamepadNav` escuta `menu-nav` em vez de pollar a
      Gamepad API, `PlayScreen` trata `menu-nav` no menu de pausa (confirm =
      clica, back = continua, setas = move foco; foca o 1º item ao abrir).
    - **2ª rodada**: a 1ª versão não funcionou — o event loop do Tauri fica em
      `Wait` quando a webview está ociosa, então o `MainEventsCleared` (onde a
      ponte de input rodava) não tiquetaqueia no launcher. Movido pra uma
      **thread dedicada `spawn_input_bridge`** (~60Hz, independente do loop);
      d-pad-como-eixo (DualSense) agora tratado (`Axis::DPadX/DPadY` → `hat`).
    - Cartões da Library "piscando": `QueryClient` com `refetchOnWindowFocus:
      false` + `staleTime: 5min` (o WebKitGTK dispara foco espúrio).
    - **3ª rodada**: menu de pausa ainda não navegava — `moveFocus` filtrava
      por `offsetParent` que o WebKitGTK zera dentro de `position: fixed`.
      Trocado por `getBoundingClientRect()`. Gate `state != Running` removido
      da emissão do `menu-nav`. **Validado com DualSense**: launcher, seleção
      1-a-1 e menu de pausa todos navegando pelo controle.
  * **2026-08-29 — 2 correções menores**:
    - `load_game` agora registra o core em `installed_cores` (via `get`+
      `register`) antes do `replace_schema` — a FK de `core_options_schema`
      falhava porque a descoberta por disco não persistia nada (WARN
      "salvando schema de core options: FOREIGN KEY constraint failed").
    - Splashscreen: `PlayScreen` no estado `loading` agora mostra capa (ou
      iniciais) + título + sistema + spinner, no lugar do spinner solto.
      `RomDetail` passa `boxart`/`system` no state da navegação; `initials`
      extraído pra `lib/initials.ts` (compartilhado com `GameCard`).
  * **2026-08-29 — Etapa 04 fatia 1 (caminho GPU)**: usuário escolheu o
    pipeline slang completo do doc. Como a surface nativa está desligada nesse
    ambiente, o wgpu roda **headless** (sem surface → sem conflito com o GTK).
    `src-tauri/src/gpu/` — `FrameProcessor` (contexto wgpu + `video_surface::
    Renderer` + alvo offscreen + readback). `poll_frame` passa o frame por ele
    (blit 1:1, passthrough) e cai no CPU (`to_rgba8`) em qualquer falha.
    `AppState.gpu: Mutex<Option<FrameProcessor>>`, init no setup do `lib.rs`.
    Dep `wgpu = "30"` no shell. Verificado: adapter Vulkan (RTX 3060) sobe
    headless sem crash. `REEMU_NO_GPU=1` desliga (volta pro caminho CPU).
    - **1ª tentativa distorceu** (usar `video_surface::Renderer` aqui aplicava
      `letterbox_scale` — pra SNES, squish vertical + tarjas). Reescrito como
      **blit 1:1 próprio** em `gpu.rs` (fullscreen-triangle + `textureSample`,
      sampler nearest, sem uniforms/escala) — é a primitiva de cada passe da
      cadeia multi-passe. A proporção continua sendo do `<canvas>`/CSS.
    - **Fatias 2+3 (2026-08-29) — motor multi-passe + parser `.slangp`**:
      - `crates/shader-slang` (NOVO, membro do workspace) — parser isolado do
        `.slangp` (`parse_slangp`/`parse_slangp_file`, segue `#reference`,
        scale_type x/y, wrap, alias, parâmetros, texturas do usuário). 6 testes.
      - `gpu.rs` reescrito como **cadeia multi-passe**: N passes fullscreen-
        triangle, cada um amostrando a saída do anterior, com escala/filtro por
        passe e uniforms semânticos (`source_size`/`output_size`/`orig_size`/
        `frame`). Presets embutidos em WGSL: `plain` (1p), `crt` (2p:
        sangramento H → scanline+máscara+vinheta 2x), `lcd` (1p, grade 2x).
        `REEMU_SHADER=` escolhe; `set_preset()` troca em runtime.
      - Comandos `get_shader_info` / `set_shader`; aba **Configurações › Vídeo**
        (`SettingsVideo.tsx`) com os 3 presets.
      - Verificado: `plain` e `crt` (2 passes) compilam WGSL e sobem sem erro.
      - **Fatia 2b (2026-08-29) — compilador `.slang`** em `crates/shader-slang`:
        `preprocess.rs` (`#include` c/ guard, split de estágios, `#pragma
        name`/`parameter`) + `compile.rs` (rewrite push_constant→UBO e
        `sampler2D`→texture+sampler + call-sites → `naga` glsl-in/wgsl-out;
        `Feedback`/`OriginalHistory` → `Unsupported`). **11 testes**. Falta o
        wiring no `gpu.rs` (reflection do bloco uniforme) — fatia 3b.
      - **Tela cheia**: `tauri.conf.json` `fullscreen: true`; comandos
        `is_fullscreen`/`set_fullscreen`; `useFullscreen`/`useFullscreenSync`
        (F11 global), botão na topbar + no menu de pausa.
      - Tuning CRT/LCD depois dos prints do usuário (CRT 3x, máscara mais leve).
      - **Fatia 3b (2026-08-29) — `.slangp` roda na cadeia**: `gpu.rs` reescrito
        com quad em vertex buffer (Position vec4 + TexCoord, triangle-strip);
        builtins e slang no mesmo motor. `UniformMode::{Fixed, Slang(layout)}` —
        no modo slang o buffer é montado por reflection (`compile.rs::reflect`
        via IR do naga: offsets/tipos dos campos) preenchendo `MVP` (ortho
        [0,1]→[-1,1]), `SourceSize`/`OriginalSize`/`OutputSize`/
        `FinalViewportSize`, `FrameCount`/`FrameDirection`, e parâmetros por
        nome (defaults do `#pragma parameter` + override do `.slangp`).
        `REEMU_SHADER=/caminho/x.slangp` ou botão "Carregar .slangp…" em
        Configurações › Vídeo (`pickSlangp`). **Verificado**: preset slang CRT
        de teste (`~/.local/share/com.reemu.desktop/shaders/test-crt.slangp`)
        compila, valida e sobe sem erro; builtins seguem OK.
      - **UBO + Push (2026-08-29)**: shaders slang do RetroArch têm 2 blocos
        uniformes. `reflect_all` → `Vec<(binding, layout)>`; `rewrite` força
        `Push`→binding 0, `UBO`→binding 3 (`declares_block` casa a palavra
        inteira; BGL do `gpu.rs` ganhou binding 3, `Pass.ubuf: [Buffer; 2]`).
        **Validado**: `scanline.slangp` real do RetroBat compila e sobe sem
        fallback (1 passe, 2 parâmetros).
      - Nota: `/` estava 100% cheio → limpei `target/debug/incremental` (19G).
      - **Fatia 3c (2026-08-30) — preset por jogo/sistema no DB**: domain
        `ShaderChainStore` (upsert_preset / list_presets / set_assignment /
        clear_assignment) impl em `ShaderChainRepo` (troca a atribuição do
        escopo via DELETE+INSERT numa tx). +1 teste (cascata + replace).
        Builtins semeados no startup (`seed_builtin_shader_presets`).
        `set_shader(name, scope, rom_id)` — `scope`: session / `default` /
        `rom` (name vazio = limpar). `get_rom_shader(rom_id)` → preset
        resolvido + `from_rom`. `load_game` chama `apply_resolved_shader`
        (cascata rom→sistema→default, senão `plain`). `FrameProcessor.
        preset_source` pro dedup. Front: `SettingsVideo` persiste como
        `default`; `RomDetail` tem `<Select>` "Shader deste jogo".
      - **Fatia 4+5 (2026-08-30) — decoração / bezels**:
        `library_scan::scan_decoration_pack` + `viewport_for_image` (convenção
        Bezel Project/RetroBat + `.cfg` `custom_viewport_*`, 2 testes); domain
        `DecorationStore` impl em `DecorationRepo`; shell `decoration.rs`
        (`import_pack` mapeia stem→`rom_id`, `decode_png` RGB/RGBA8); comandos
        `import_decoration_pack`/`clear_decorations`; `load_game` →
        `apply_resolved_decoration` (cascata); **exclusão mútua** (pula se o
        shader ativo tem `includes_bezel`); `gpu.rs` passe de composição (jogo
        no viewport do `.cfg` ou centralizado + bezel PNG alpha-blend);
        `LoadedGame.aspect_ratio` vira a da moldura. Front: import/remover em
        Config › Vídeo.
    **Próxima fatia**: (6) parâmetros de shader ajustáveis na UI (os
    `#pragma parameter` já são lidos + buffer montado por nome).
  * **Falta / follow-up**: caso de dois controles idênticos (mesmo GUID SDL →
    colidem na porta — precisa usar o `GamepadId` do `gilrs`); saída de eixo
    analógico pro RetroPad (hoje só stick→d-pad).
- **2026-08-27 — Etapa 08 (`in-progress`)**: save states.
  * `EmuSession.loaded_core()` — rastreia o id do core carregado (states não
    são portáveis entre cores).
  * `apps/desktop/src-tauri/src/save_state.rs` — orquestração (testável):
    `save` grava o `.state` em disco (caminho determinístico por slot, troca o
    anterior no mesmo slot) + `record_state`; `load_bytes` valida `core_id`
    (`CoreMismatch`/`NoCore`/`NotFound`); `list`/`delete` (arquivo + registro).
    **4 testes** de integração (SQLite in-memory + dir temp).
  - Comandos Tauri `save_state`/`list_save_states`/`load_save_state`/
    `delete_save_state`; wrappers no `lib/tauri.ts`.
  * **2026-08-28** — save RAM (battery): `emu-session` carrega
    `<saves>/<stem>.srm` no core logo após o load e regrava a cada 10s + no
    unload/troca/shutdown (`DesktopCore::{save_ram,restore_save_ram}`). 2 testes.
    QuickSave/QuickLoad no menu de pausa da `PlayScreen`.
  * **2026-08-30** — shutdown limpo: `RunEvent::ExitRequested` (`lib.rs`) faz
    `session.unload()` ao fechar (X da janela / Alt+F4 / `quit_app`), garantindo
    o flush final da `.srm` — antes só o flush periódico de 10s cobria.
    `flush_save_ram` virou escrita atômica (`.srm.tmp` + rename).
  * **2026-08-30 — thumbnail + painel (etapa 08 `done`)**: `poll_frame` guarda
    uma cópia throttled (1×/500ms) do último frame em `AppState.last_frame`
    (`CachedFrame`); no `save_state`/QuickSave o `thumbnail_png` (nearest →
    320px → PNG via crate `png`) é gravado ao lado do `.state` como `.png`.
    `SaveStateMetadata.thumbnail_path` (schema já tinha a coluna); `delete`
    remove os dois. `SaveStateDto.has_thumbnail` + comando
    `read_save_thumbnail` (PNG por IPC → blob URL). Front:
    `components/SaveStateThumb.tsx`, `RomDetail` lista com miniatura + "Jogar
    daqui" (`/play?loadState=<id>` → `PlayScreen` carrega o state após o boot),
    e o menu de pausa ganhou a lista completa de estados (miniatura + carregar).
    +0 teste novo (os 4 de `save_state.rs` seguem, com `None` no arg novo).
- **2026-08-27 — Etapa 09 (`in-progress`)**: `crates/library-scan`.
  * `hash.rs` — `FileRomHasher` impl `domain::metadata::RomHashService`:
    CRC32 (`crc32fast`) + MD5 (`md-5`) do arquivo, com **skip do header iNES**
    (`.nes`, 16 bytes). 3 testes (valores conhecidos de "hello world", skip do
    header, arquivo comum).
  * `systems.rs` — extensão → `system_id` (nes/snes/gba/megadrive/...).
  * `scan.rs` — `scan_into(repo, dir, now)`: varre recursivo, dedup por
    `file_path`, pula extensões desconhecidas, popula `RomRepository`.
    `ScanReport { found, added, skipped_known, skipped_unrecognized, errors }`.
    2 testes de integração (SQLite in-memory).
  * `domain::library::RomRepository` ganhou `list()`.
  - App: comandos `list_roms` / `scan_library(path)`; tela Library agora
    escaneia um diretório e lista de verdade (via TanStack Query).
  * **2026-08-28** — capas via **thumbnails da libretro** (MVP, sem API key):
    `library_scan::libretro_boxart_url(system_id, título)` monta
    `https://thumbnails.libretro.com/<Sistema>/Named_Boxarts/<Nome>.png`
    (mapa de ~15 sistemas + sanitização de nome no padrão RetroArch). `RomDto`
    ganhou `boxart: Option<String>`; `<GameCard>` e `RomDetail` mostram como
    `<img>` com fallback pras iniciais no `onerror`. Casa melhor com ROMs
    No-Intro. +1 teste. URL verificada 200 no CDN.
  * **2026-08-30 — etapa 07 fechada**: `RomDetail` reescrito no estilo "página
    de jogo do Xbox" (hero com arte/capa da metadata + scrim, título grande,
    badges de sistema/ano/gênero, descrição, botão Jogar/Continuar grande,
    seções em painéis: shader do jogo, opções do core, save states, remover).
    Menu de pausa da `PlayScreen` migrado pro estilo Xbox (`usePauseStyles`,
    painel escuro + anel de foco próprio já que `/play/*` fica fora do
    `.xb-app`). `styles/xbox.ts` += `useDetailStyles` / `usePauseStyles`.
  * **2026-08-30 — MetadataProvider real (ScreenScraper)**: migration
    `0003_metadata.sql` (`scrape_matches.candidate_json`, índices únicos por
    rom, `metadata_config` singleton). domain: `GameMetadata`, `ScrapeQuery`,
    `PendingMatch`, `MetadataConfig`; trait `MetadataProvider::search` +
    `MetadataRepository` (get/upsert metadata, record_match, rom_ids_without_match,
    list_pending, resolve_pending). `db::MetadataRepo`. Shell `scraping.rs`:
    `query_screenscraper` (`jeuInfos.php` por CRC + systemeid, `ssid`/`sspassword`
    opcionais; parse título/synopsis/dates/genres/medias), `scrape_pending`
    (task em background, delay 1.2s, cancelável, `ScrapeProgress` atômico).
    **Hash exato → `auto_matched` + metadata aplicada; qualquer coisa por nome →
    `pending_review`** (Abordagem B respeitada). Comandos
    `get/set_metadata_config`, `start_metadata_scan`, `metadata_scan_progress`,
    `cancel_metadata_scan`, `get_rom_metadata`, `list_pending_matches`,
    `resolve_pending_match`. Front: aba **Configurações › Metadata**
    (`SettingsMetadata.tsx` — credenciais, botão escanear + progresso, lista de
    revisão aceitar/rejeitar); `RomDetail` mostra título/descrição/ano/gênero/
    capa da metadata quando existe. +1 teste db (21 agora).
  * **Falta**: multi-provider (IGDB/TheGamesDB) + cascata; rate-limit por
    provider; match por MD5 além de CRC; UI: badge de "N pendências" no rail.
- **2026-08-27 — Etapa 07 (`in-progress`)**: casca da UI.
  * `packages/app-desktop/src/`: `lib/tauri.ts` (wrappers de comando/evento,
    toleram fora do Tauri), `hooks/useFocusBridge`, `components/{ToastLayer,
    MenuOverlay,CoreOptionsPanel}`, `screens/{Library (mock),Settings (real)}`,
    `App.tsx` compõe HUD + overlay + toasts.
  * `CoreOptionsPanel` gera os controles do schema (`CoreOptionDefinition[]`).
  - Backend: `AppState.db` (SqlitePool, migrations rodam no startup em
    `<app_data_dir>/reemu.db` — **verificado**, 17 tabelas). Comandos
    `get_audio_config` / `update_audio_config` / `list_installed_cores`.
  * `pnpm build` + `oxlint` limpos; `cargo tauri dev` sobe com SQLite + video.
  * **2026-08-28** — reestruturação em **rotas (modelo launcher, opção A)**:
    `react-router-dom` v7 + `createHashRouter` (webview, sem servidor).
    - `layouts/`: `RootLayout` (Outlet + `BindingCapture` + `ToastLayer`),
      `AppShell` (rail Biblioteca/Configurações/Cores, **fundo opaco**),
      `SettingsLayout` (abas → sub-rotas).
    - Rotas: `/` Library · `/rom/:romId` RomDetail (core picker + save states +
      "Jogar") · `/settings/{audio,hotkeys,controllers,cores}` · `/play/:romId`
      PlayScreen (**transparente**, HUD, Esc → menu de pausa com QuickSave/Load/
      Sair; `loadGame` on mount / `unloadGame` on unmount).
    - `Settings.tsx` quebrado em `screens/settings/*`; `MenuOverlay`,
      `IdleScreen`, `App.tsx` removidos. `lib/toast.ts` (`sysToast`).
    - Backend: comando `unload_game` (limpa `current_rom` + `session.unload()`);
      `load_game` ganhou `rom_id`. `index.css`: `body` transparente, cada rota
      pinta seu fundo.
  * **2026-08-28** — pré-requisitos de backend do frontend:
    - Diretório de dados **único** (`data_dir()` no `lib.rs` → SQLite + cores +
      saves + system no mesmo lugar; `dirs_or_temp` removido; `AppState` ganhou
      `cores_dir`).
    - `list_installed_cores` agora **varre `<dados>/cores/`** (`discover_cores`)
      e cruza com `installed_cores` (render backend). DTO ganhou `name` +
      `extensions`. `SettingsCores` + o core-picker do `RomDetail` usam isso
      (ordena por extensão que casa com a ROM).
    - Core options: comandos `get_core_options` / `set_core_option` (fonte da
      verdade = core carregado, senão DB); `load_game` semeia os valores salvos
      antes do load e persiste o schema depois. `<CoreOptions>` (Select por
      opção) no `RomDetail`. `CoreOptionsPanel` antigo removido.
  * **2026-08-28** — visual "modo Xbox" + catálogo de cores + navegação por
    controle:
    - `styles/xbox.css` — linguagem visual (rail de ícones, topbar com relógio,
      cartões arredondados, anel de foco forte). `AppShell` reescrito;
      `<GameCard>` / `<ButtonHints>` / `useClock`. `Library` agrupada por
      sistema em grade estilo Xbox.
    - **Catálogo de cores (etapa 10)**: `core_catalog.rs` — cores do buildbot
      oficial (`<stem>.so.zip` → extrai o dylib pra `<dados>/cores/`). Comandos
      `list_core_catalog` / `download_core` / `remove_core` (deps `reqwest`
      rustls + `zip`). Aba **Cores** em Settings ("Instalados" + "Catálogo").
      **2026-08-30 — ampliado pra 68 cores** cobrindo ~todos os sistemas (NES→
      PS2, home computers, arcade, fantasy consoles). `CatalogEntry.hw`:
      `Software` (roda hoje) ou `OpenGl` (baixa, mas `load_game` recusa até o
      contexto GL da etapa 02 — badge "precisa de GPU" na UI, ordenados por
      último). Cores exclusivamente Vulkan ficam de fora até a etapa 12.
      **Etapa 10 → `done`.**
    - **Navegação por controle**: `useGamepadNav` — setas do teclado sempre +
      Gamepad API do navegador (lazy, só após `gamepadconnected` — o WebKitGTK
      reclama se pollarmos sem gamepad). Foco geométrico (bom pra grade), `A`
      clica, `B` volta. Montado no `AppShell`.
  * **Bug resolvido — a webview nunca renderizou nessa máquina** (duas causas):
    (1) Vite 8/Rolldown travava o dev server → **Vite 7.3 + plugin-react 5**;
    (2) a **child window X11 pro vídeo** + `GDK_BACKEND=x11` fazem o WebKitGTK
    2.52 (NVIDIA/XWayland) montar o DOM mas não pintar → **padrão agora é sem
    child window X11**, GTK usa Wayland nativo (`REEMU_X11_VIDEO=1` volta o
    esquema antigo). O vídeo do jogo passou a ser **`<canvas>` na webview**
    (comando `poll_frame` → RGBA8; `to_rgba8` moveu pro `domain`). Confirmado
    visualmente pelo usuário: launcher renderiza.
  - Falta: **confirmação visual do vídeo** (precisa de core + tela; já tem 3
    cores instalados: fceumm/snes9x/gambatte); scraping/metadata (09); shader
    (04); thumbnails de save state; polir RomDetail/PlayScreen no estilo Xbox;
    caçar o ruído do WebKit no dev.
- **2026-08-27 — Etapa 03 (`in-progress`)**: spine testável do shell.
  - Novo crate `crates/emu-session`: `EmuSession` roda o core numa **thread
    dedicada** (`emu-core-loop`) com API de comandos (`load`/`unload`/
    `set_paused`/`save_state`/`restore_state`, todos round-trip) e saída por
    buffers compartilhados (`take_latest_frame`, `drain_audio`, `frame_seq`).
  * `FocusController` implementa `domain::focus::FocusManager` — `toggle()` e
    `set()` pausam/resumem a `EmuSession` na transição `GameFocused ⇄
    MenuFocused` (o core congela, para de produzir áudio). 5 testes (frames
    avançam, pause congela, resume, save/restore, foco pausa).
  * `apps/desktop/src-tauri`: `commands.rs` — `AppState` (`EmuSession` +
    `Mutex<FocusController>` como managed state), comandos `toggle_focus`
    (emite evento `focus-changed`), `load_game` (spawn_blocking),
    `current_focus`, `session_state`. `cargo tauri dev` continua abrindo.
  - Novo crate `crates/video-surface`: `Renderer` wgpu — sobe o
    `SoftwareRawBuffer` numa textura (conversão RGB565/0RGB1555/XRGB8888 → RGBA8
    em `convert.rs`) e desenha um quad com letterbox (shader.wgsl). 4 testes:
    3 de conversão + 1 **render headless real** (upload → render p/ textura
    offscreen → readback → confere a cor). `examples/play.rs` — player
    standalone winit+wgpu (`cargo run -p video-surface --example play`), roda o
    core-fake e mostra a cor mudando; Espaço pausa. Rodou OK localmente.
  - Integração na janela do Tauri: `video-surface::WindowTarget` (surface a
    partir de raw handles) + `apps/desktop/src-tauri/src/video.rs` +
    render na thread principal a cada `RunEvent::MainEventsCleared` + resize.
    Janela agora é `transparent: true`. Feature `dev-autoload` (env
    `REEMU_DEV_CORE`/`REEMU_DEV_ROM`) pra testar sem UI de biblioteca.
  * **Descoberta Linux**: `wgpu::Surface` Vulkan na `wl_surface` da janela
    GTK (com ou sem webview) = `Gdk-Message: Error 71 (protocolo)`, crash — o
    GTK é dono da submissão de buffer daquela surface.
  * **Solução Linux — child window X11** (`video-surface::window_target` +
    `apps/desktop/src-tauri/src/video.rs` mod `x11`): sob X11/XWayland,
    `XCreateSimpleWindow` filha do XID do GTK + `XLowerWindow` (atrás da
    webview) + wgpu Surface nela. `main.rs` força `GDK_BACKEND=x11` +
    `WEBKIT_DISABLE_DMABUF_RENDERER=1`. **Verificado**: child window criada
    (`0x1400001`), wgpu Vulkan anexado, `cargo tauri dev --features
    dev-autoload` roda ~60s sem crash e sem erro de WebKit. `video-surface`
    usa present mode Mailbox/Immediate (não bloqueia a thread do event loop).
  - Windows/macOS: surface direto no handle da janela principal (webview
    transparente compõe) — código pronto, **não verificado**.
  * **2026-08-30 — readback com pipeline** (`gpu.rs`): o readback GPU→CPU fazia
    `device.poll(wait_indefinitely)` — bloqueava a thread do Tauri e serializava
    CPU/GPU (sem pipeline). Agora `ReadbackRing` com 2 staging buffers: o frame
    N copia pro slot N%2 + `map_async`, e lê o slot do frame anterior (já
    mapeado) sem bloquear (`poll(Poll)`). Fallback bloqueante só se o slot ainda
    não mapeou (raro). Atraso de exatamente 1 frame; sem stall no caminho
    normal. +1 teste (`pipelined_readback_has_one_frame_delay`, headless wgpu).
  * **2026-08-30 — Etapa 03 `done` (desvio aceito)**: a surface nativa não
    funciona no WebKitGTK+NVIDIA desse setup (`Gdk Error 71` na `wl_surface`;
    child X11 não pinta). O vídeo do desktop é um **`<canvas>` na webview**:
    `poll_frame` (RGBA8 por IPC, corpo vazio = sem frame novo) + `PlayScreen`
    com dois loops desacoplados (fetch async → ref; paint rAF sincronizado com
    vblank; 3ms rodando / 120ms pausado; freeze automático no menu). Resize =
    CSS. Critério de pronto atendido (SNES validado; foco pausa/resume áudio +
    frame). Caminho nativo fica no código (`REEMU_X11_VIDEO=1`, `#[cfg(not(
    linux))]` Win/macOS) sem verificação. Ver `docs/ai-context/03`.
    Follow-up não-bloqueante: medir latência canvas vs nativo; passo 4 da
    etapa 02 (contexto GL, `FrameOrigin::HardwareTexture` tem o encaixe).

## 2026-09-25 — Erros explicados e toasts com botão de fechar

- `lib/errors.ts` (`describeError`) traduz o erro cru em título ("o que aconteceu"), dica ("o que fazer") e, quando existe, um botão para a tela que resolve (Cores, BIOS, Metadados, Biblioteca). O texto original fica em "Detalhes técnicos" / "Copiar detalhes" (heurística 9 de Nielsen). Todos os toasts `Falha: ${e}` passaram para `errorToast`, a tela de erro do jogo e o diálogo de atualização usam o mesmo classificador.
- `core-host não respondeu (timeout)` era lido como falta de internet porque a regra de rede casava qualquer "timeout". Agora ele tem regra própria antes da de rede ("O emulador travou ao abrir o jogo"), e a regra de rede só casa timeouts de rede.
- Todo toast tem um X para fechar. Toast só informativo (sem botão nem progresso) some em no máximo 5 s.

## 2026-09-25 — Fundo dos temas com deriva lenta (só Windows)

- Os 4 brilhos do `AnimatedBackground` deslizam alguns vmax e mudam de escala em até 8%, em ciclos de 38 a 54 s que vão e voltam (`alternate`). As cores não mudam.
- A animação usa só `transform`, que o WebView2 anima direto no compositor da GPU, sem layout nem repintura. Fonte: web.dev, "Stick to compositor-only properties and manage layer count": só `transform` e `opacity` têm essa garantia, e cada camada extra custa memória de GPU. Por isso não há `will-change` nem blur.
- **Só no Windows.** No Linux o fundo continua estático, porque o WebKitGTK roda sem compositing com NVIDIA proprietário (`src-tauri/src/main.rs`) e repintaria a tela toda a cada quadro.
- A animação para com "reduzir movimento" do sistema (`prefers-reduced-motion`, MDN). Com a janela sem foco ou minimizada ela fica pausada com `animation-play-state: paused`, que retoma de onde parou (MDN).
- Na tela de jogo o fundo não existe: `/play` fica fora do `AppShell`, então o custo durante o jogo é zero.

## 2026-09-25 — Aparência: um card por tema, Switch "Claro" e tema Super Nintendo

- Os pares escuro/claro (Verde Xbox/Claro, Azul PlayStation, PlayStation Clássico, Alva, Super Nintendo) viraram **um card cada**, com um `Switch` "Claro" (Fluent 2) no rodapé. Os `ThemeId` salvos continuam os mesmos, só agrupados em `THEME_FAMILIES` (`styles/themes.ts`), com teste garantindo que cada tema está em uma família. Os cards são `Card` do Fluent.
- Cada card guarda o próprio modo. No card selecionado o Switch aplica na hora; nos outros ele só troca a prévia daquele card, e clicar no card aplica o tema no modo mostrado. Um card não muda por causa de outro.
- O papel de parede foi para uma coluna à direita dos temas (`Card` com prévia 16:9). Em janela estreita (até 960 px) ele desce para baixo dos temas.
- **Tema Super Nintendo** (`snes` / `snes-claro`): marca no roxo dos botões A/B do SNES americano, indo até o lavanda de X/Y. Os 4 brilhos do fundo são os botões do Super Famicom/PAL na posição do losango: X azul, A vermelho, B amarelo, Y verde. O escuro usa o grafite das peças escuras do console; o claro, o cinza do corpo. Referência das cores dos botões: artigo "Super Nintendo Entertainment System controller" (Nintendo Wiki/Fandom).

## 2026-09-25 — GBA (VBA-M) caía ao abrir; interface de log libretro

- **Sintoma:** "Sem conexão com a internet" ao abrir Ace Combat Advance. O texto era do classificador (corrigido antes). A mensagem real era `core-host não respondeu (timeout)`.
- **Causa:** o `vbam_libretro` morria com SIGSEGV no `retro_init`, reproduzido fora do app com o `open_core` do loader e um backtrace no gdb. Depois que o ReEmu passou a anunciar `GET_INPUT_BITMASKS` (hoje cedo), o VBA-M chama `log_cb(...)` sem checar se é nulo (`src/libretro/libretro.cpp`, `retro_init`). Como o ReEmu não entregava `GET_LOG_INTERFACE` (27), `log_cb` ficava nulo.
- **Correção:** `GET_LOG_INTERFACE` implementado (`struct retro_log_callback`, libretro.h). O callback é variádico (printf), e Rust estável não define função C variádica, então `src/log_shim.c` (compilado pelo `cc` no build.rs) formata a mensagem e chama `reemu_core_log`, que manda para o `log` com target `core` e o nível do `retro_log_level`. O core falso (`fixtures/testcore.c`) agora imita o VBA-M e usa o log sem checar, então qualquer teste que carregue o core falso quebra se a interface sumir.
- Quando o core-host morre durante o Load, a sessão agora diz "o core encerrou inesperadamente ao carregar o jogo (signal …)" em vez de "timeout", e o frontend mostra "O emulador fechou inesperadamente".

## 2026-09-25 — Tema Super Nintendo refeito com as cores do console; aba Aparência larga

- O tema SNES agora usa só as cores do console americano (foto de referência do usuário): marca no roxo-azulado das chaves POWER/RESET, fundo com o lavanda de X/Y, o roxo de A/B, o cinza das partes rebaixadas e o roxo das chaves. O claro é o cinza-lavanda do corpo; o escuro, o grafite do direcional.
- A aba Aparência entrou nas abas largas do `SettingsLayout` (antes limitada a 640 px, o que espremia os cards e cortava o Switch). A coluna do papel de parede quebra pela largura disponível (flex-wrap), não pela largura da janela.

## 2026-09-25 — Teste de fumaça do catálogo (fase 1) e 3 cores que não abriam

- **O teste:** `reemu-core-host --probe <pasta> <core>` abre o core sem jogo: API, `get_system_info`, `set_environment`, `retro_init` e as informações do sistema, sem `retro_deinit`. O VBA-M cai no `deinit` sem jogo, e o processo é descartável de qualquer jeito. O teste `catalog_smoke` (`core_catalog.rs`, `#[ignore]`) baixa cada core pelo mesmo `download` do app e roda o probe em processo separado, com limite de 60 s. A tabela sai no resumo do job, e há uma lista `KNOWN_BROKEN` para falhas explicadas. O workflow `catalog-smoke.yml` roda toda segunda-feira em Linux e Windows, e também dá para disparar à mão só com alguns cores.
- **Primeira rodada (Linux):** 123 de 127. Depois das correções abaixo: **126 de 127**.
- **Ordem de inicialização igual à do RetroArch** (`runloop.c`, `runloop_event_init_core` + `core_init_libretro_cbs`): `get_system_info` → `set_environment` → `retro_init` → demais `retro_set_*`. O libretro.h permite os callbacks antes do `init`, mas na prática os cores seguem o RetroArch. **RustyNES:** a `rust-libretro` só cria a instância no `get_system_info` e entra em pânico no `set_environment` sem ela. **Mesen:** caía num `set_video_refresh` chamado antes do `init`.
- **melonDS, pilha executável:** o binário do buildbot marca `PT_GNU_STACK` com `PF_X`, e a glibc ≥ 2.41 recusa o `dlopen` ("cannot enable executable stack"). Fontes: glibc NEWS 2.41/2.42 e o manual ("Dynamic Linking Tunables", `glibc.rtld.execstack`). O modo `glibc.rtld.execstack=2` é o de compatibilidade para `dlopen` de módulos que exigem pilha executável. O app lê o program header do core (System V gABI, ELF64 LE) e liga o tunable **só no processo filho** desse core (`core_loader_desktop::exec_stack_env`), nunca no app.
- **ep128emu:** continua caindo, numa thread de emulação que o próprio core sobe no `retro_init` sem jogo e sem as ROMs opcionais do Enterprise. O binário não tem símbolos; ficou em `KNOWN_BROKEN`.
- **Fase 2** (carregar ROMs de teste públicas) continua em TASKS.md.

## 2026-09-25 — Interop GL: fence no lugar do `glFinish`, e o interop virou padrão (Linux)

- **Antes:** o core GL no processo filho parava a thread em `glFinish` a cada quadro antes de entregar o `dma_buf`, e o interop inteiro era opt-in (`REEMU_GL_INTEROP=1`) por causa de uma tela preta com o parallel_n64.
- **Produtor (core-host):** fence nativa `EGL_ANDROID_native_fence_sync`. `eglCreateSyncKHR(EGL_SYNC_NATIVE_FENCE_ANDROID 0x3144, FD 0x3145 = -1)`, depois `glFlush` (o fd nasce no flush, pela spec), `eglDupNativeFenceFDANDROID` (a cópia é nossa) e `eglDestroySyncKHR`. Fonte: registro Khronos, `EGL/extensions/ANDROID/EGL_ANDROID_native_fence_sync.txt`. O fd de `sync_file` vai no `FrameReady` (`FrameKind::Hardware { sync }`), depois do fd do plano, pelo `SCM_RIGHTS`. Sem a extensão, volta ao `glFinish`. `REEMU_GL_SYNC=finish|fence|flush` continua para diagnóstico.
- **Consumidor (app):** o device wgpu abre com `VK_KHR_external_semaphore_fd` quando a GPU importa `SYNC_FD` (`vkGetPhysicalDeviceExternalSemaphoreProperties`), via `open_with_callback` do wgpu-hal 30. O fd é importado num semáforo binário com `vkImportSemaphoreFdKHR(TEMPORARY, SYNC_FD)`, porque esse tipo só aceita import temporário, com transferência por cópia, e o fd passa ao Vulkan no sucesso (spec Vulkan, capítulo de sincronização, "Importing Semaphore Payloads"). A espera vai para o próximo submit com `wgpu::hal::vulkan::Queue::add_wait_semaphore` (estágio `FRAGMENT_SHADER`). O semáforo só é reimportado depois que o submit terminou (`on_submitted_work_done`, VUID-vkImportSemaphoreFdKHR-semaphore-01142). Sem a extensão, o app faz `poll()` no fd; o `sync_file` fica `EPOLLIN` quando sinaliza (kernel, `drivers/dma-buf/sync_file.c`).
- **A tela preta de 2026-09-12 era outra coisa:** o filho só manda o plano `dma_buf` no primeiro quadro de cada slot. Se esse quadro era substituído em `latest_frame` antes de o vídeo pegar, o fd fechava junto, o slot nunca era importado e os quadros dele sumiam em silêncio. Reproduzido com mupen64plus_next e GoldenEye: metade dos quadros não saía. Corrigido com `Shared::orphan_planes`, que guarda o plano e o entrega no próximo quadro do mesmo slot, com teste de regressão.
- **Validação no RTX 3060** (teste `gl_core_real_rom`, core e ROM reais pela sessão completa): parallel_n64 e mupen64plus_next (GoldenEye) e flycast (Metropolis Street Racer), com interop e sem interop, dando as mesmas contagens de quadros e quadros com imagem. O teste ponta a ponta `dmabuf_from_gl_producer_imports_correctly_into_wgpu` agora passa a fence de verdade. **Não verificado:** execução com as camadas de validação do Vulkan (não instaladas nesta máquina) e GPUs AMD/Intel.
- O interop agora é o **padrão no Linux**; `REEMU_GL_INTEROP=0` força a cópia pela CPU. Windows sem mudança (sem dma_buf, continua na cópia pela CPU).
- **Também corrigido no caminho:** o teste de fumaça grava a saída do probe num arquivo (o pipe enchia e travava o `pcsx_rearmed` no CI), e o teste de interop ficou só-Linux (quebrava a compilação dos testes no Windows).
- **Correção no mesmo dia, pelo teste do usuário (flycast):** com o interop por padrão, o jogo aparecia cortado no canto de baixo à esquerda. O buffer compartilhado tem o tamanho **máximo** do core (flycast: 853x853), e o quadro ocupa só `w`×`h` a partir da origem do GL (640x480). O passe de inversão copiava o buffer inteiro, e o caminho sem inversão usava a textura inteira. Agora o passe recorta `w/tw × h/th` e inverte o Y só quando o core é bottom-left, num alvo do tamanho do quadro. Coordenadas conforme a spec WebGPU ("Coordinate Systems": NDC com y para cima, uv (0,0) na primeira linha). Os testes com N64 não pegaram porque ali o máximo é igual ao quadro (640x480) e o teste só contava pixels acesos. O teste novo `interop_crops_frame_smaller_than_the_buffer` pinta só um retângulo 40x24 num buffer 64x64 e exige a saída 40x24 inteira na cor, com e sem inversão. Ele falha sem a correção (735 pixels fora do lugar).

## 2026-09-25 — Teclado: gatilhos L2/R2 no mapa padrão

- No flycast, o teclado não tinha os gatilhos do Dreamcast: o controle de DC usa L2/R2 do RetroPad como gatilhos analógicos (`get_analog_trigger` com `JOYPAD_L2/R2` em `shell/libretro/libretro.cpp`), e o mapa fixo do teclado só ia até L1/R1. Em jogo de corrida não dava para acelerar nem frear. Agora **E = L2** e **R = R2**, na mesma fileira de Q/W = L1/R1. O `input_state` já responde `RETRO_DEVICE_INDEX_ANALOG_BUTTON` com 0x7fff quando o botão está pressionado.
- **Continua pendente** (TASKS.md): tela para remapear o teclado e o analógico pelo teclado.

## 2026-09-25 — flycast não lia teclado nem controle: portas de controle ligadas depois do load

- **Sintoma:** no flycast, nem teclado nem controle funcionavam. Medido com um contador temporário: o core chamava `input_poll`, mas **nunca** `input_state`.
- **Causa:** o ReEmu ignorava o `SET_CONTROLLER_INFO` e nunca chamava `retro_set_controller_port_device`. O RetroArch chama, para cada porta declarada, depois de carregar o conteúdo (`CMD_EVENT_CONTROLLER_INIT` → `command_event_init_controllers`, em `command.c`/`retroarch.c`), com `RETRO_DEVICE_JOYPAD` para cada usuário ativo. O flycast mantém `device_type[]` em -1 até receber essa chamada (`shell/libretro/libretro.cpp`).
- **Correção:** o ReEmu guarda quantas portas o core declarou (array de `retro_controller_info` terminado num elemento zerado, conforme o `libretro.h`, com teto de 16) e, depois do `retro_load_game`, chama `retro_set_controller_port_device(porta, RETRO_DEVICE_JOYPAD)` para as portas 0..min(declaradas, 4). Com isso o flycast passou a ler os botões (`JOYPAD_MASK`), os dois analógicos e os gatilhos analógicos em todas as portas.
- Teste `declared_ports_get_a_joypad_after_load`: o core falso declara 2 portas e registra quais o frontend ligou.

## 2026-09-25 — flycast: som que desafinava e secava depois de cada carregamento; gatilhos do DualSense

- **Medido** com o teste `gl_core_real_rom` + `REEMU_TEST_AUDIO=1 REEMU_AUDIO_DEBUG=1`, MSR copiado para o SSD (o HD externo não era a causa: as travas acontecem no mesmo ponto). Nas transições do jogo o `retro_run` do flycast leva ~100 ms várias vezes seguidas, e depois o core manda de uma vez o áudio atrasado, até 2,8× o esperado num segundo. É comportamento conhecido do core: `shell/libretro/audiostream.cpp` diz "flycast can stop rendering for arbitrary lengths of time, leading to multiple 'frames' worth of audio being uploaded in retro_run()".
- **Defeito do ReEmu:** o `RateEstimator` do sink media `amostras / tempo` em janelas de 0,5 s, e a rajada entrava na média. A taxa pulava de 44.100 para 49.392 Hz e levava ~8 s para voltar. Nesse tempo o áudio saía com a velocidade/afinação errada, e o buffer secava de 84% para 7% até faltar som.
- **Correção:** janela fora de ±3% da taxa declarada é tratada como rajada/trava e não entra na média, a menos que o desvio se sustente por 4 janelas seguidas no mesmo sentido (2 s), que é o caso de um core que mente sobre a taxa. O parallel_n64 (1,6%) continua dentro da faixa. Depois da correção: taxa medida 44.100–44.120 Hz, buffer estável em ~80–89% e nenhuma falta de amostra fora das rajadas. Continua havendo descarte e uma falha curta no próprio segundo da rajada, porque o core fica parado. Os testes `a_burst_does_not_skew_the_rate` (falha com o comportamento antigo: 9% de erro) e `a_sustained_offset_is_still_learned` cobrem isso.
- **Gatilhos:** o `gilrs` 0.11 só converte eixo em botão a partir de 75% do curso (solta abaixo de 65%, `GilrsBuilder` padrão). No DualSense, de curso longo, meia pressão não contava. Agora é `set_axis_to_btn(0.25, 0.15)`. **Não verificado com o controle na mão:** falta o usuário confirmar que o acelerador do MSR responde.

## 2026-09-25 — Release v0.1.2

- Versão 0.1.2 (`Cargo.toml` do workspace e `tauri.conf.json`). A tag `v0.1.2` dispara o `release.yml`, que monta os instaladores Linux e Windows num rascunho. Ao publicar o release, o job `updater-manifest` gera o `latest.json` do auto-update, e o site (`site/app.js`) passa a listar a versão pela API do GitHub.

## 2026-09-25 — Zona morta dos analógicos; diagnóstico de entrada; rotação validada

- **Zona morta:** o mapeamento SDL do `gilrs` não traz zona morta para todo controle. No DualSense ela é `0.0` (conferido com `Gamepad::deadzone`), e o stick parado mandava (2048, −3328), ou seja 6% e 10%, para o jogo. Agora há uma zona morta radial de 15% em `push_analog`, reescalada a partir da borda para não dar salto.
- **`REEMU_INPUT_DEBUG=1`:** o app registra cada evento bruto do `gilrs` (botão/eixo, valor, código evdev), e o core-host registra os botões que chegam em cada porta. O mapeamento do DualSense no `gilrs` 0.11 é simétrico (L2 = `ABS_Z`, R2 = `ABS_RZ`, os dois como botão analógico). O teclado R (R2) acelera no MSR, e o R2 do DualSense não; a causa segue em aberto até o log bruto do controle.
- **`SET_ROTATION`:** validado pelo usuário com um shooter vertical de arcade, em pé e sem espelhar.
- **Teste de jogo real:** `REEMU_TEST_OPTS` (opções de core no load) e `REEMU_TEST_SHOW_OPTS`. Medido no MSR: as travas de ~100 ms do flycast continuam iguais com `flycast_threaded_rendering=disabled` (a opção chega ao core), então não vêm da renderização em thread.

## 2026-09-25 — Etapa 12: flycast e mupen64plus_next em Vulkan in-process; hook do `vkCreateDevice`; mupen não derruba mais o app

- **flycast em Vulkan caía (SIGSEGV em `VulkanContext::init`), no Linux também.** O flycast só inicializa o despachante dinâmico do `vulkan.hpp` dentro do próprio `VkCreateDevice` (`core/rend/vulkan/vk_context_lr.cpp`), e o ReEmu não chamava esse `create_device`. O doc 12 dizia para não chamar, porque ele **ignora** o `required_device_extensions`. Resultado: todo ponteiro Vulkan do flycast ficava nulo. É provavelmente o mesmo crash do Windows (`STATUS_ACCESS_VIOLATION`).
- **Hook do `vkCreateDevice`** (`gpu/device_hook.rs`). Na negociação core-owned, o core recebe um `vkGetInstanceProcAddr` nosso, que repassa tudo ao verdadeiro **para sempre** (o despachante e o VMA do flycast carregam funções por ele durante toda a vida do core). A exceção é `"vkCreateDevice"`: o hook soma ao `VkDeviceCreateInfo` as extensões e as features que o wgpu exige e registra a lista final, e a adoção pelo wgpu passa a usar a lista **ligada**, não a pedida. Regras da spec Vulkan ("Devices and Queues"): VUID-VkDeviceCreateInfo-pNext-00373 (as features entram na `VkPhysicalDeviceFeatures2` do `pNext` se ela existir); VUID-…-03328 (KHR e EXT `buffer_device_address` nunca juntas); `vkGetInstanceProcAddr` com instância `NULL` só devolve comandos globais, então o `vkCreateDevice` verdadeiro é resolvido com a instância que o core passa. Os membros de `VkPhysicalDeviceFeatures` são todos `VkBool32`, então o OU é feito membro a membro.
- **Validado no RTX 3060** (teste `vk_core_real_rom`, core e ROM reais, quadros gravados em PNG): flycast (MSR, device com 9 extensões, 60 fps, imagem correta), Beetle PSX HW (40 Winks, 10 extensões, sem regressão) e mupen64plus_next com `mupen64plus-rdp-plugin=parallel` (GoldenEye, negociação v2, 31 extensões, 60 fps). **Não verificado:** camadas de validação do Vulkan (não instaladas aqui) e Windows.
- **Bug grave que já estava na v0.1.2 (Linux):** o `mupen64plus_next` estava na lista de roteamento automático para rodar in-process, mas com o plugin padrão (GLideN64, OpenGL) ele sobe a thread de emulação dentro do `retro_load_game` e desenha em GL antes de o `vulkan_only` rejeitar. **Abrir um jogo de N64 nele derrubava o app inteiro.** Agora a entrada da lista é condicional: o mupen só vai para in-process com `mupen64plus-rdp-plugin=parallel`, e com GLideN64 vai sempre para o processo filho, mesmo forçando. Teste `mupen_only_counts_as_vulkan_with_the_parallel_plugin`, e validado com o jogo: com GLideN64 vai para o filho, sem queda.
- O flycast em Vulkan continua opt-in (`REEMU_HW=vulkan`); sem isso, ele segue em GL no processo filho.

## 2026-09-25 — Camadas de validação do Vulkan; modificador DRM negociado; etapa 12 fase C

- **Validação:** `vulkan-validationlayers` instalado pelo usuário. O `vk_layer_settings.txt` liga a validação de núcleo e de **sincronização**. Para garantir que "zero erros" não era "zero relatos", fiz um controle: sem o `message_id_filter`, o aviso conhecido do naga aparece 12 vezes, então a camada relata.
- **Achado (interop GL, anterior a hoje):** o GBM alocava o dma_buf com `DRM_FORMAT_MOD_INVALID` ("o driver escolhe"), a NVIDIA dava `0x300000000e08014`, e o Vulkan recusa esse modificador para `R8G8B8A8_UNORM` amostrado (`VK_ERROR_FORMAT_NOT_SUPPORTED`, VUIDs 02251/00990/02273). Funcionava, mas era comportamento indefinido. **Correção pela negociação do `VK_EXT_image_drm_format_modifier`** (apêndice da extensão, "Negotiation"): `FrameProcessor::dmabuf_import_modifiers` consulta `vkGetPhysicalDeviceFormatProperties2` + `VkDrmFormatModifierPropertiesListEXT` e confirma cada candidato com `vkGetPhysicalDeviceImageFormatProperties2` + `VkPhysicalDeviceImageDrmFormatModifierInfoEXT` + dma_buf. Neste RTX 3060: `0x0300000000606010..15` e LINEAR. A lista vai para o filho no `ToChild::Load` (`dmabuf_modifiers`), e o GBM aloca só com ela (`gbm_bo_create_with_modifiers`); sem compatível, o interop desliga e o quadro vai pela cópia pela CPU. Resultado: o GBM escolhe `0x300000000606014`, e a validação fica limpa, também no semáforo `sync_file`.
- **Cores Vulkan sob validação:** Beetle limpo. mupen64plus_next (parallel) limpo durante o jogo; só no descarregamento aparecem 2 handles inválidos das threads de compilação do parallel-RDP (encerramento interno do core, junto do "Memory leaked in class allocator" dele). flycast: 2× `VUID-vkUpdateDescriptorSets-None-03047` na janela em que ele renderiza vários quadros num `retro_run`. O flycast submete com as próprias fences (`SubmitCommandBuffers(buffers, fence)` em `vk_context_lr.h`) e não usa o `wait_sync_index`, então o problema é interno a ele.
- **Fase C:** `submit_vulkan_cmds` submete os cmd buffers do core **sem fence e sem esperar**. A ordem na GPU vem da barreira que o core grava (`libretro_vulkan.h`: "vkCmdPipelineBarrier must be used to synchronize the core and frontend"); fora de render pass, o segundo escopo dela cobre "all commands that occur later in submission order" (spec, `vkCmdPipelineBarrier`). A conclusão de cada quadro é marcada em `VkFrameBridge::begin_frame` com uma submissão **vazia** com a fence do slot: o sinal de fence de `vkQueueSubmit` inclui "all commands that occur earlier in submission order" (spec, capítulo de fences), o que cobre os submits do próprio core, o `set_command_buffers` e a leitura do wgpu. O `wait_sync_index` espera essa fence só quando o slot volta, o que corresponde ao "waits on CPU for device activity for the current sync index" do `libretro_vulkan.h`. O `VkBlit` do Beetle passou a ter command buffer e fence por slot, esperados só antes de regravar aquele slot (a primeira barreira dele usa `srcStage` com FRAGMENT_SHADER, encadeando com a do core). Beetle, com validação: passo médio de 6,7–8,7 ms para 3,4 ms, sem `SYNC-HAZARD`.
- **Carga (fase C):** salvar e restaurar estado no meio do jogo com o core Vulkan in-process (`REEMU_TEST_SAVESTATE=1` no `vk_core_real_rom`), com validação de sincronização. Beetle (estado de 16 MB) e flycast (36 MB): nenhum VUID nem `SYNC-HAZARD`, e o jogo segue a 60 fps depois de restaurar. Redimensionar a surface nativa não foi coberto (precisa de janela real).

## 2026-09-25 — Base de idiomas: português, inglês e espanhol

- `i18next` 26 + `react-i18next` 17 em `packages/app-desktop/src/i18n/`. O `pt-BR` é a origem das chaves; `en` e `es` são tipados pelo formato dele (`Messages`), e as chaves do `t()` são tipadas (`i18next.d.ts`). O teste `locales.test.ts` garante as mesmas chaves e as mesmas variáveis `{{x}}` nos três idiomas, além da detecção do idioma do sistema.
- **Idioma:** preferência em Configurações › Aparência (Automático / Português (Brasil) / English / Español, cada idioma no próprio nome), guardada em `reemu.language`. `auto` segue `navigator.languages` pela língua-base (pt-PT → pt-BR, es-MX → es); sem correspondência, pt-BR. O `<html lang>` acompanha o idioma. A troca vale na hora, sem reiniciar.
- **Primeira leva migrada:** o rail (Início, Meus jogos, Configurações), o menu do perfil, o topo (voltar, busca, tela cheia, encerrar), as dicas de botão, o título e as abas de Configurações e a tela Aparência inteira, incluindo os nomes dos temas (`ThemeFamily.nameKey`) e os tamanhos da interface. O resto está listado no TASKS.md. Regra para textos novos no CLAUDE.md.

## 2026-09-26 — Tela preta nos cores de Atari, 2600 na biblioteca, core por sistema, BIOS de NAOMI

- **Tela preta até pausar (a5200, Stella):** o 1º `get_current_texture` voltava `Outdated` (surface criada em 1280x753, janela em 1366x768). O app reconfigurava e descartava o quadro, e cores que mandam quadro repetido com a tela parada nunca mandavam outro. A correção segue a doc do wgpu 30 (`CurrentSurfaceTexture`): em `Outdated`, `configure` e tenta de novo na hora. Se ainda falhar, o quadro fica pendente e o pump reapresenta a saída da chain sem esperar quadro novo.
- **Atari 2600 fora da biblioteca:** `.bin` só vale dentro da pasta de um sistema listado em `folder_only_exts`, e 2600 e 7800 não estavam lá. Extensões pelo `.info` oficial: stella `a26|bin`, prosystem `a78|bin|cdf`.
- **Core automático por sistema:** a tela do jogo ordenava só por extensão e nome, então um `.bin` de Mega Drive, 2600 ou PS1 ia para o a5200. `core_catalog::system_ids` e `rankCores` agora ordenam por sistema, extensão e nome.
- **Stella com "audio buffer overflow":** era uma ROM de Atari 5200 ("Adventure II") aberta no core de 2600. Com o Pitfall II (2600) não acontece.
- **BIOS de NAOMI/Atomiswave** na tela de BIOS (docs.libretro.com, library/flycast): `naomi.zip`, `naomi2.zip`, as de jogo específico (`hod2bios`, `f355bios`, `f355dlx`, `airlbios`) e `awbios.zip`, em `system/dc/`.

## 2026-09-26 — Interface VFS do libretro (v3)

- `RETRO_ENVIRONMENT_GET_VFS_INTERFACE` implementada em `core-loader-desktop/src/vfs.rs` sobre `std::fs`, com as 18 funções até a v3 (arquivo, `truncate`, `stat`, `mkdir` e pastas). Semântica do `libretro.h` de cada função. A tabela de modos do `open` é a da implementação de referência do libretro-common (`vfs/vfs_implementation.c`): `WRITE|UPDATE_EXISTING` equivale a `r+b`, que também lê. O flycast abre o `.cue` nesse modo. Core que pede versão acima de 3 recebe `false`.
- Motivo: o Stella 8 só reconhece a ROM pelo `stat` da VFS (`FSNodeLIBRETRO::setFlags`) e não abria nenhum jogo. Agora Pitfall II roda (300 quadros com imagem e áudio).
- Regressão conferida, já que todo core com `filestream` do libretro-common passa a fazer E/S por aqui:
  - fumaça em todos os 51 cores de cartucho do catálogo (depois de a ROM de SNES do teste subir para 128 KiB, porque o Snes9x 2010 recusa menos);
  - flycast/MSR e Beetle/40 Winks com jogo real, confirmando pelo log `vfs open` que o flycast lê BIOS, VMU, `.cue` e trilhas pela VFS.

## 2026-09-26 — Gatilhos analógicos, teclado configurável, Vulkan por padrão, fumaça fase 2, moldura com integer scaling

- **Gatilhos:** a pressão calibrada de L2/R2 vai ao core pelo `RETRO_DEVICE_INDEX_ANALOG_BUTTON`, na faixa `[0, 0x7fff]` do `libretro.h`. Sem pressão (teclado), vale o digital.
- **Teclado configurável:** a tabela `keyboard_bindings` guarda só o que o usuário muda sobre o padrão de `input_desktop::keymap`. Os alvos são os 16 botões e as direções dos dois analógicos. As setas também movem o analógico esquerdo, com Y+ para baixo como diz o `libretro.h`.
- **flycast em Vulkan por padrão:** com o loader em `vulkan_only`, o `GET_PREFERRED_HW_RENDER` responde Vulkan. O flycast escolhe o renderizador por essa resposta (`shell/libretro/libretro.cpp`). Validado sem `REEMU_HW`: flycast/MSR 638 quadros em 12 s, Beetle 591 em 10 s.
- **Textos do backend:** shaders prontos e notas de BIOS são traduzidos no frontend pelo id. O `hotkey-action` do QuickSave não tinha ouvinte e agora mostra aviso. O instalador NSIS tem PortugueseBR/English/Spanish (`tauri-utils` 2.9.3, `NsisConfig.languages`). O site ganhou `i18n.js`.
- **Fumaça fase 2:** `reemu-core-host --run` e as ROMs de `smoke_roms.rs`. O pcsx_rearmed travava no CI porque o `find_any_bios` (`frontend/libretro.c`) abre todo arquivo da pasta de sistema, e o probe usava o `/tmp` do runner, que tem FIFOs. Probe e run agora usam uma pasta própria. O Stella 8 exige a VFS do libretro (`FSNodeLIBRETRO::setFlags`) e está marcado como conhecido.
- **Integer scaling com moldura:** a composição ganha um zoom `k` perto de 1 (o menor `|ln k|` entre o piso e o teto de janela/nativa), e o jogo preenche a janela da moldura. O modo canvas recebe o zoom no cabeçalho do quadro (36 bytes).

## 2026-09-26 — Gatilhos do DualSense e teclado + controle

- **R2 não acelerava no MSR:** o DualSense do dono (driver `hid-playstation`, Bluetooth) informa `ABS_Z`/`ABS_RZ` em 168/173 de 0–255 com os gatilhos **soltos**, lido pelo `EVIOCGABS` do evdev. Com o limiar de 25% do gilrs (`btn_value` = valor/faixa), L2 e R2 contavam como apertados o tempo todo: no MSR, freio e acelerador juntos. O `GamepadPoller` agora decide L2/R2 pelo `ButtonChanged` com o zero calibrado (`TriggerCal`: o menor valor visto é o zero; o aperto é reescalado a partir dele, com histerese de 25%/15%) e ignora o press/release cru do gilrs para os gatilhos. Controle com zero em 0 continua igual.
- **Conclusão (defeito do controle):** com `scripts/dualsense-triggers.py` (evdev cru), `ABS_Z` e `ABS_RZ` subiam e desciam juntos (142/150 → 255/255 → ~202/204) apertando só o R2, e o zero ia caindo sozinho com o controle parado na mão. O hardwaretester.com também não via os gatilhos. Trocando de controle, tudo normal. A calibração fica (inofensiva com zero em 0), mas nenhum software separa dois gatilhos que o controle manda como o mesmo sinal. Para suspeita parecida, rode o script antes de mexer no app.
- **Teclado × controle:** cada um tem o próprio estado, combinado por OR no snapshot enviado ao core. O stick esquerdo não dobra mais como direcional quando o core lê o analógico (`ToParent::AnalogUsed` no filho; marca direta na rota in-process).

## 2026-09-26 — parallel_n64 derrubava o app na rota in-process

- Com `REEMU_HW=vulkan`, o parallel_n64 ia para a rota in-process e o app inteiro fechava no `LocalCore::load`. Fonte: `libretro/libretro.c` do repositório oficial libretro/parallel-n64. Com o padrão `parallel-n64-gfxplugin=auto`, o `retro_load_game` chama `retro_init_gl()` (o comentário diz que o GL "is assumed it always exists") e segue desenhando em GL mesmo com o `SET_HW_RENDER` recusado. Só o valor `parallel` pede `RETRO_HW_CONTEXT_VULKAN` (`retro_init_vulkan`). É o mesmo caso do mupen64plus_next com GLideN64.
- `GL_IN_LOAD_CORES` em `emu-session/session.rs` lista esses cores com a opção que escolhe o Vulkan. Sem ela, o core nunca vai para a rota local, nem com `REEMU_HW=vulkan`, e roda no processo filho.

## 2026-09-25 — Frontend inteiro em três idiomas

- Migradas para `t()` as telas que faltavam (Início, Biblioteca, plataforma, detalhe do jogo, tela de jogo, todas as abas de Configurações, onboarding) e os componentes (biblioteca de shaders e molduras, opções do core, mapeamento de controles, captura de atalho, gerenciar biblioteca, atualização e notificações, carrossel, diálogos de adicionar ROMs e de encerrar, erro de rota).
- `lib/errors.ts`: as regras têm um `id` e título/dica vêm de `errors.rules.<id>`; `errorToast`/`describeError` recebem a **chave** da ação (`actions.<chave>`) em vez de uma frase pronta, e montam "Não foi possível <ação>" no idioma ativo.
- Datas e números no idioma ativo com `Intl` (`toLocaleString(i18n.language)`): data de lançamento dos metadados (em UTC, para o fuso não mudar o dia), última vez jogado, data da versão no aviso de atualização, MB baixados. Plurais pelo sufixo `_one`/`_other` do i18next.
- Fica para depois (TASKS.md): textos gerados no Rust (shaders curados, notas de BIOS, eventos do backend) e o site/instalador.

## 2026-09-25 — Release v0.1.3

- Corrige o crash da v0.1.2 no Linux: abrir um jogo de N64 no mupen64plus_next com o plugin padrão (GLideN64) derrubava o app. Também entram o interop GL com modificador DRM negociado (validação limpa), a fase C dos cores Vulkan e a base de idiomas (pt-BR, en, es). A versão do `package.json` da raiz, que tinha ficado em 0.1.1, foi alinhada.

## 2026-10-01 — Vídeo nativo no Windows: janela filha acima do WebView2

- No Windows o jogo ia pelo `<canvas>`: o quadro saía da GPU, passava pela IPC e voltava para a GPU no WebGL. Agora é como no Linux. A chain desenha direto no swapchain de uma **janela filha** (`WS_CHILD`) do HWND principal, criada na thread principal pelo `VideoSurface::spawn` (`video.rs`, módulo `win`). A surface não pode ficar no HWND principal porque o WebView2 é uma janela filha dele e cobriria o jogo. A nossa vai para o topo das irmãs (`HWND_TOP`).
- Coreografia igual à da `wl_subsurface`: a máquina `VideoMenu` no `reemu-video-pump` esconde a janela no menu de pausa, no carregamento e sem jogo (`SWP_HIDEWINDOW`). O WebView2 aparece com o print de fundo.
- Decisões, pela documentação da Microsoft (Win32):
  - `WS_DISABLED`: "When a child window is disabled, the system passes the child's mouse input messages to the parent window" (*Window Features › Disabled Windows*). Clicar no jogo não tira o foco do teclado do WebView2, que recebe as teclas do jogo e o Esc.
  - `WS_CLIPSIBLINGS` (*Window Features › Child Windows*): a janela irmã não desenha na nossa área.
  - `SWP_ASYNCWINDOWPOS` (*SetWindowPos*): "the system posts the request to the thread that owns the window. This prevents the calling thread from blocking". O pump mexe na janela de outra thread sem esperar o event loop.
  - O deadlock de *DXGI overview › Multithread considerations* é de swapchain em tela cheia exclusiva. O do app é em janela (a tela cheia é janela sem borda).
  - Mostrar vem **depois** do present: a janela escondida guarda o último quadro, e mostrá-la antes piscaria o jogo anterior.
  - Posição em coordenadas de cliente do pai, sempre `(0, 0)`: `csd_offset` devolve zero no Windows.
- Padrão no Windows (`REEMU_NATIVE_VIDEO=0` volta para o canvas). Verificado aqui: `scripts/check-windows.sh` e os testes do Linux. **Falta validar numa máquina Windows.**

## 2026-10-01 — Frontend nas proporções do Xbox (960×540 epx)

- Referência: Microsoft, *Designing for Xbox and TV* e *Gamepad and remote control interactions*. O Xbox renderiza 1080p a 200%, e a interface é desenhada numa tela lógica de 960×540 epx que escala por igual.
- **Escala:** `lib/uiScale.ts` passa a calcular o zoom nativo do webview a partir do tamanho lógico da janela, com `zoom = min(L/960, A/540)`. 1 px do CSS vale 1 epx: zoom 2 em 1080p, 4 em 4K. O cálculo acompanha redimensionamento e troca de DPI.
  - Antes, cada componente escalava sozinho com `clamp(…vw…)`, e as proporções mudavam de tela para tela (rail com 26 epx em 1080p, abaixo do mínimo de 32).
  - A preferência de tamanho virou um multiplicador: Compacto 80%, Padrão, Grande 115% e Maior 130%.
- **Métricas** (`styles/metrics.ts`):
  - área segura de 48/27 epx (rail, topbar e dicas ficam dentro dela);
  - alvo de pelo menos 32 epx (31 botões, `Select` e `Input` saíram de `size="small"`, além de duas `TabList`);
  - texto de pelo menos 15/12 epx (tokens do tema);
  - 6 cards por fileira em 16:9, pela regra dos 6 cliques;
  - títulos na rampa do Windows (28/20/15).
- **Telas:**
  - Configurações com as categorias numa lista vertical, como no Xbox. Dez abas não cabiam em 960 epx.
  - Primeiro acesso com rolagem quando passa da altura.
  - Destaque da página do jogo dimensionado para o aviso de core não invadir as abas.
  - Destaque da Início com 208 epx, para a primeira fileira aparecer junto, como no dashboard.
- Verificado no Chrome headless com o backend simulado, em 16:9, 21:9 e 4:3. A experiência de tela cheia do Xbox no PC não tem medidas publicadas; os tamanhos vêm das regras oficiais acima e da tela de referência.

## 2026-10-01 — Protótipo no Windows: WebView2 transparente por cima do jogo (`REEMU_WIN_OVERLAY`)

- **Ideia:** no Windows o WebView2 aceita fundo transparente, ao contrário do WebKitGTK com NVIDIA. O jogo pode ficar *atrás* da interface: menu de pausa, avisos e HUD passam a ser camadas HTML sobre o jogo ao vivo, sem print de fundo e sem esconder e mostrar janela.
- **Base:** documentação do WebView2, `ICoreWebView2Controller2::put_DefaultBackgroundColor`: "In the case of a transparent DefaultBackgroundColor WebView will render hosting app content as the background" (só alfa 0 ou 255). No Tauri é `Webview::set_background_color(Color(0,0,0,0))`, e o wry repassa ao `DefaultBackgroundColor`. Só o WebView2 fica transparente; as telas com fundo opaco no CSS continuam opacas, e a `PlayScreen` já era transparente no vídeo nativo.
- **Duas variantes**, porque a documentação não detalha o que aparece por baixo no modo janela:
  - `REEMU_WIN_OVERLAY=1`: a surface vai no próprio HWND principal;
  - `REEMU_WIN_OVERLAY=child`: a janela filha fica no fundo das irmãs (`HWND_BOTTOM`), abaixo do WebView2.
- **Comportamento no modo overlay:**
  - sem jogo ou carregando, a surface é limpa de preto (`clear_surface`) em vez de escondida;
  - ao abrir o menu, não há captura nem esconder; a `PlayScreen` não busca o `pause_background`, e o véu do menu escurece o jogo.
- Sem a flag, nada muda (janela filha por cima, como antes). Verificado aqui: `scripts/check-windows.sh`, clippy e os testes no Linux. **Falta rodar no Windows.**

## 2026-10-02 — Windows: vídeo nativo validado; proporções do app Xbox (1366×768)

- **Vídeo nativo no Windows** (RTX 3060, wgpu em Vulkan):
  - O padrão (janela filha acima do WebView2) funcionou: o jogo aparece, o Esc abre o menu e volta, e clicar no jogo não tira o teclado.
  - O protótipo `REEMU_WIN_OVERLAY` deu tela preta nas duas variantes (`=1` e `=child`), mesmo com som e "1º frame apresentado". A causa provável é que o WebView2 no modo janela não deixa ver o que está por baixo. Isso não está verificado: a página da Microsoft "Windowed vs. Visual hosting" não trata do caso.
  - Às vezes o jogo anterior piscava na troca de jogo. O present é assíncrono (Vulkan, `vkQueuePresentKHR`: não garante a imagem visível quando a chamada retorna), então a janela filha podia reaparecer antes do 1º quadro novo, ainda com o último quadro guardado. Correção: o pump apresenta um quadro preto antes de esconder (`clear_surface`, só no Windows).
- **Proporções:** comparado com capturas do app Xbox do Windows na mesma resolução (1366×768), o ReEmu saía 1,42× maior (rail de 91 px contra 68, controles de 46 contra 31, texto de 21 contra 14). Isso vinha da tela lógica de 960×540 do console.
  - A referência passou a ser **1366×768** (`lib/uiScale.ts`).
  - As métricas foram medidas nas capturas (`styles/metrics.ts`): rail 68 com itens de 50×46 a cada 56; busca de 500; margem de 47; cards de 184 com espaço de 20; título de seção 24; corpo 14.
  - Conferido com um print do app rodando em 1366×768: rail, busca, botões da direita e as seis colunas de cards caem nas mesmas coordenadas da captura do Xbox.

- **Página do jogo** (`useDetailStyles`), medida contra a página de jogo do app Xbox em 1366×768:
  - capa de 128 (antes 96) logo abaixo da topbar;
  - título de 36 semibold (antes 28 extra-bold);
  - "Jogar" com 180×56 e texto de 14 regular, ações de 56×56 com 16 entre elas (antes 40 e 12);
  - destaque de 420 de altura que se dissolve no fundo por uma máscara no hero inteiro, em vez do corte reto em 340.
  - Conferido com print: capa, título e botões caem nas coordenadas do Xbox. A linha da plataforma acima do título e os selos de ano/gênero continuam, porque são do ReEmu.

## 2026-10-02 — Saves do flycast corrompidos ao sair do jogo

- Sintoma relatado: sair do jogo e voltar deixava o save (VMU) corrompido.
- Causa, pelo código do flycast (`core/hw/maple/maple_devs.cpp`, repositório flyinghead/flycast): o arquivo do VMU fica aberto o jogo inteiro (`fopen` no `OnSetup`, `fclose` só no destrutor). Cada bloco salvo é `fseek` + `fwrite`, **sem `fflush`**: o que estava no buffer do stdio só chegava ao disco no `fclose`, no encerramento do core.
- O `ChildProc::kill` mandava `Shutdown` e matava o `reemu-core-host` no mesmo instante. O core nunca recebia `retro_unload_game`/`retro_deinit` (a ordem do `libretro.h`), o `fclose` não acontecia, e o VMU ficava com parte dos blocos gravada e o índice inconsistente.
- Correção (`b98bb56`): o `kill` espera o filho sair sozinho depois do `Shutdown` (até 3 s; passou disso, mata com aviso no log).
- **Validado pelo usuário no Windows (2026-10-02):** com o VMU antigo (corrompido) apagado, o flycast criou um cartão novo; salvar, sair pelo menu e voltar manteve o save inteiro. O core-host encerrou sozinho ("reemu-core-host: encerrando"), sem o aviso de kill. Cópia do cartão antigo em `system/dc/vmu_save_A1.backup-2026-10-02.bin`.
- Observado junto: com `reicast_per_content_vmus` desligado (padrão do flycast), todos os jogos de Dreamcast dividem `system/dc/vmu_save_A1.bin`, que tem 200 blocos. Não existe `dc_nvmem.bin` (flash do Dreamcast), outro arquivo que o flycast só grava no encerramento.

## 2026-10-02 — Release v0.1.4

- Windows: vídeo nativo (janela filha acima do WebView2) validado, sem o quadro do jogo anterior na troca; o core no ritmo do monitor (sem o quadro perdido a cada poucos segundos) e latência 1 no present; o core-host encerra sozinho antes de ser morto, o que acaba com os saves corrompidos do flycast (VMU).
- Interface nas proporções do app Xbox do Windows (tela lógica de 1366×768), página do jogo refeita com tempo de jogo, anel de foco mais afastado, logo do site no ícone e na abertura (fade-in), e a categoria Configurações › Sistema (iniciar com o sistema, abrir em tela cheia, minimizar para a bandeja).
- Diagnóstico: `REEMU_PERF` mede o readback GL e a espera do present.

## 2026-10-02 — Revisão das regras de uso dos cores libretro

- **Situação:** o ReEmu é MIT e não distribui cores, shaders, molduras nem BIOS. O instalador leva só o app e o `reemu-core-host`. Os cores são baixados pelo usuário, sob demanda, do buildbot oficial, e o catálogo mostra a licença de cada um.
- **API libretro:** o `libretro.h` e o `libretro_vulkan.h` são MIT ("Copyright (C) 2010-2024/2020 The RetroArch team"), e a licença pede o aviso "in all copies or substantial portions". O `sys.rs` e o `vk_sys.rs` reproduzem as declarações sem o aviso. Corrigido: `THIRD_PARTY_NOTICES.md` (também empacotado no instalador) e referência no topo dos dois arquivos.
- **Cores não comerciais** (Genesis Plus GX, família Snes9x, FB Alpha/FBNeo, MAME 2000/2003/2003-Plus, PicoDrive e outros): "may not be sold, nor may they be used in a commercial product or activity without copyright holders' approval" (docs.libretro.com/development/licenses). O ReEmu é gratuito e não os distribui. Doação voluntária não vende o software. Se um dia houver versão paga, anúncio ou loja, esses cores precisam sair da oferta ou ter autorização dos autores.
- **GPL:** os cores GPL rodam no processo do core-host (e os Vulkan, no do app). Quem monta essa combinação é o usuário, na própria máquina, e o ReEmu não redistribui nenhum binário de core, então não há obrigação de fonte do lado do ReEmu.
- **Buildbot:** a documentação da libretro não tem regra publicada pra uso por outros frontends (não verificado além disso). Os downloads agora se identificam com `User-Agent: ReEmu/<versão> (+https://github.com/Kluis6/reemu)` (`http.rs`); antes saíam sem User-Agent.

## 2026-10-02 — flycast: "Detect Frame Rate Changes" ligado por padrão

- **Sintoma:** em jogos a 30 fps (Jet Set Radio), o áudio saía em dobro (176 mil amostras/s contra 88 mil).
- **Causa** (`shell/libretro/libretro.cpp` do flycast): com Threaded Rendering, o `retro_run` repete `emu.render()` até achar um quadro novo. Num jogo a 30 fps, cada chamada emula 2 refreshes.
- **Correção:** tabela `FRONTEND_DEFAULTS` em `core-loader-desktop/src/coreopts.rs`, aplicada ao schema quando o core declara as opções. Ela troca o padrão de `reicast_detect_vsync_swap_interval` para `enabled`, só se o core oferecer esse valor. O valor escolhido pelo usuário continua tendo prioridade. Valores e descrição conferidos em `shell/libretro/libretro_core_options.h` (flyinghead/flycast, master): `disabled`/`enabled`, padrão `disabled`, recomendado desligar em jogos de taxa instável.
- **Validado no Windows:** o flycast avisa `fps=29.973`, o core-host passa a 30 chamadas/s e o áudio fica em 88.284 amostras/s (~88.282 esperadas), sem quadros perdidos.

## 2026-10-02 — NAOMI/Atomiswave na biblioteca, "Atualizar biblioteca" e quadro antigo na troca de jogo

- **NAOMI não rodava.** A biblioteca do usuário vinha de uma varredura de antes de 26/09: os 127 `.zip` de NAOMI (formato do MAME) não estavam lá, os `.chd` dos sets apareciam como jogos e as cópias do Redump (`naomi/japan/*.7z`, `.cue`) estavam como `disc` ou `naomi`. O log mostra que o flycast abriu o `.cue` do Capcom vs. SNK 2 como disco de Dreamcast. Pela documentação do core (docs.libretro.com, library/flycast, "How to play NAOMI Games"), NAOMI só roda do `.zip` do MAME, com o `.chd` numa subpasta de mesmo nome nos jogos em GD-ROM.
- **Varredura:** imagem de disco em pasta de NAOMI/Atomiswave, solta ou dentro de `.zip`/`.7z`, não é mais catalogada, e a que já estava sai da biblioteca (`MAME_ONLY_SYSTEMS`/`is_unplayable_disc_dump` em `library-scan/src/scan.rs`). Na pasta real: 127 jogos de NAOMI e 25 de Atomiswave, todos com o sistema certo.
- **"Atualizar biblioteca"** (botão na biblioteca, comando `rescan_library`): o app passa a guardar as pastas adicionadas (tabela `library_folders`, migração 0013) e varre de novo todas elas. Bibliotecas antigas, sem pastas guardadas, têm as pastas deduzidas das ROMs (as mais externas). Pasta que não existe mais (disco externo desligado) é pulada sem mexer no que veio dela. O aviso no fim mostra quantos jogos entraram, saíram e foram corrigidos.
- **Remover pasta da biblioteca não funcionava no Windows:** `remove_under_dir` só casava caminhos com `/`. Agora aceita `/` e `\` (teste `remove_under_dir_handles_both_separators`), e a pasta removida sai da lista de pastas guardadas.
- Dois testes da varredura falhavam no Windows por montar caminhos com `/` (`dos_and_scummvm_games`, `naomi_and_atomiswave_mame_sets`); corrigidos.
- **Quadro do jogo anterior na troca:** a janela de vídeo aparecia logo após o 1º present do jogo novo, e o present é assíncrono (`vkQueuePresentKHR` não garante quando a imagem fica visível). No Windows, agora ela só aparece depois do 2º quadro (`SHOW_AFTER_PRESENTS`). A latência de quadro do wgpu é só uma sugestão ao driver (`desired_maximum_frame_latency`, wgpu-types 30), então isso **não está verificado** por documentação; a garantia exigiria `VK_KHR_present_wait`, que o wgpu não expõe.
- **C1 (Vulkan no Windows):** flycast e Beetle PSX HW rodaram em Vulkan dentro do app sem cair; o log da `VkImage` do core saía a cada quadro e agora sai só quando tamanho ou formato mudam.

## 2026-10-02 — PPSSPP em Vulkan travava o app (slot nunca liberado)

- **Sintoma:** com `REEMU_HW=vulkan`, o PPSSPP carregou em Vulkan dentro do app (device do core adotado, 10 extensões), mas nenhum quadro foi apresentado: o log repetia `vk wait_sync_index slot 0: compositor atrasado (gen 6)` até o app parar.
- **Causa:** um slot do anel de quadros em voo só era liberado quando o `VkImageFrame` daquela geração era largado pelo compositor. Num `retro_run` sem imagem entregue (sem `set_image`, sem `video_refresh` ou quadro repetido, o que o PPSSPP faz enquanto carrega), a geração não virava quadro e ninguém a liberava. RING quadros depois, o `wait_sync_index` do core esperava por ela para sempre, na thread que também roda o compositor.
- **Correção:** o `begin_frame` libera a geração anterior quando ela não foi entregue ao compositor (`taken`). Pelo `libretro_vulkan.h` (libretro-common), o core só precisa manter a imagem até o `wait_sync_index` do índice em que ela foi entregue; imagem não entregue não é lida pelo frontend. A atividade de GPU do slot continua coberta pela fence-marcador do `begin_frame`.
- **Validado no Windows (2026-10-02, RTX 3060, tela 3840×2160):** o PPSSPP roda em Vulkan dentro do app a 60 quadros/s, 0 perdidos (só 13 no 1º segundo, durante o carregamento), ~1,15 ms por quadro no app; nenhum aviso de "compositor atrasado".

## 2026-10-02 — C1: cores Vulkan no Windows com as camadas de validação

- Vulkan SDK instalado; o app subiu com `VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation` (o loader confirma no log). O device criado pelo core é da instância do app, então a validação cobre o core também.
- flycast (Dreamcast e um jogo de Atomiswave, que mudou pra 29,97 fps com o "Detect Frame Rate Changes") e Beetle PSX HW em Vulkan dentro do app, trocando de jogo sem fechar o app: **nenhuma** mensagem `VUID` nem `SYNC-HAZARD`, 0 quadros perdidos. Com cores em OpenGL (mupen64plus_next e parallel_n64 sem `parallel`), o compositor do app também passou sem erro.
- Custo do shader na tela 3840×2160: `crt-guest-advanced` ~4 ms por quadro com o core Vulkan, até ~16 ms no teste com core GL (com a validação ligada, que pesa).
- Falta o mupen64plus_next com `mupen64plus-rdp-plugin=parallel`.

## 2026-10-02 — C1 concluída: mupen64plus_next em Vulkan no Windows e validação limpa

- **Correção do registro anterior:** "nenhum VUID" para flycast e Beetle estava errado. As camadas de validação imprimem na saída do processo, não no arquivo de log que eu tinha olhado. Rodando o teste `vk_core_real_rom` no Windows com `VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation`, os dois davam `VUID-VkShaderModuleCreateInfo-pCode-08737` e `VUID-VkSemaphoreTypeCreateInfo-timelineSemaphore-03252`.
- **mupen64plus_next (ParaLLEl-RDP) derrubava o app (`STATUS_ACCESS_VIOLATION`).** Um tratador de exceção temporário no teste mostrou a falha dentro de `SwitchToFiber` (escrita em `0x1e18`). O mupen usa libco, que no Windows troca de contexto com fibers: o `retro_init` guarda a fiber da thread que o chamou (`co_active`) e `retro_run`, `retro_serialize`/`unserialize`, `retro_unload_game` e `retro_deinit` fazem `co_switch` (`libretro/libretro.c` do mupen64plus-libretro-nx). `SwitchToFiber` só vale numa thread já convertida em fiber (learn.microsoft.com, SwitchToFiber). Na rota in-process o load e o save state rodavam na thread da sessão e o `retro_run` na do compositor. No Linux o libco é assembly e não depende de thread, por isso passava.
  - **Correção:** `on_vk_thread` (`emu-session/src/session.rs`): carregar, salvar/restaurar estado e descarregar viram tarefas que a thread que chama `step_vk_local` executa, com o portão da `VkQueue` já segurado. Sem essa thread (modo canvas) ou se ela não pegar a tarefa em 2 s, roda na própria thread da sessão.
- **Depois disso, o processo caía ao descarregar:** o ParaLLEl-RDP só encerra o device e as threads dele no `context_destroy` (`parallel_deinit`), e o `Drop` do core só chamava `context_destroy` para OpenGL. Sem ele, as threads seguiam depois do `FreeLibrary`. Agora, num core Vulkan, ele é chamado antes do `retro_unload_game`, na ordem do RetroArch (`core_unload_game` em `runloop.c`: `video_driver_free_hw_context` antes do `retro_unload_game`); `libretro.h`: "A callback to be called before the context is destroyed in a controlled way by the frontend". A ordem do OpenGL ficou como estava.
- **`08737` (SPIR-V 1.6 sob Vulkan 1.2):** o wgpu-hal 30 escolhe a versão do SPIR-V pela versão do device físico (`device_api_version = properties.api_version`, 1.4 na RTX 3060), mas a instância da negociação era criada com `apiVersion` 1.2. Pela spec ("Extending Physical Device Core Functionality", cap. Initialization), funcionalidade nova só vale quando as duas versões chegam lá. A instância agora usa 1.3 (a mesma do `Instance::init` do wgpu-hal, "the max Vulkan API version supported by wgpu-hal") ou o que o core pedir, se for maior.
- **`VUID-StandaloneSpirv-None-10684`** (aparecia só depois do anterior, porque o spirv-val parava no erro de versão): o naga punha a struct de saída (`var o: VOut`) e um `array` indexado por `vertex_index` em variáveis de função com decoração de layout. Os shaders de `gpu/mod.rs` e `gpu/pipelines.rs` agora devolvem a struct pelo construtor de valor (WGSL, W3C) e montam o triângulo de tela cheia com `select`.
- **`03252` (timeline sem o recurso ligado):** o wgpu-hal usa semáforo timeline em device 1.2+, e o device criado pelo core não ligava `timelineSemaphore`. O hook do `vkCreateDevice` (`gpu/device_hook.rs`) liga o campo na `VkPhysicalDeviceVulkan12Features` ou na `VkPhysicalDeviceTimelineSemaphoreFeatures` que o core mandou, ou acrescenta a sua (nunca as duas, VUID-VkDeviceCreateInfo-pNext-02830), só se `vkGetPhysicalDeviceFeatures2` disser que o device suporta.
- **Resultado (Windows, RTX 3060, validação ligada, 10 s com save state):** flycast (Jet Set Radio), Beetle PSX HW (40 Winks) e mupen64plus_next com `parallel` (GoldenEye): ~58–60 quadros/s em Vulkan, estado salvo e restaurado, descarregamento limpo, **zero** mensagens de validação. O teste `vk_core_real_rom` passou a rodar também no Windows (dados em `%APPDATA%`), e conduz o core numa thread enquanto as chamadas bloqueantes da sessão rodam em outra, como o app.

## 2026-10-02 — Avaliação do save state por plataforma; FB Alpha 2012 não restaurava em sessão nova

- Teste novo `savestate_real_rom` (`gpu/tests.rs`, `#[ignore]`, core e ROM reais pela sessão completa, rota padrão do app): pausado, salva → restaura → salva de novo e compara os dois estados; despausa e confere os quadros; fecha o jogo, abre de novo e restaura o estado da sessão anterior.
- Resultado no Windows (um jogo da biblioteca por core instalado):

| core | estado | salvar→restaurar→salvar | 2ª sessão |
|---|---|---|---|
| a5200, prosystem, gearsystem, genesis_plus_gx, gpsp, vbam, mednafen_pce_fast, snes9x2002, mednafen_psx_hw, parallel_n64 | 49 KB a 16 MB | 100% igual | ok |
| stella | 1 KB | 99,4% | ok |
| mupen64plus_next | 16 MB | 99,0% | ok |
| ppsspp | 40 MB | 99,9% | ok |
| flycast | 36 MB | 94,3% | ok |
| fbalpha2012 | 259 KB | 100% igual | **falhava** |

  Os que não dão 100% guardam contadores/relógio no estado; em todos, o jogo segue com imagem depois de restaurar.
- **FB Alpha 2012:** o `state_size` dele começa em 0 e só é calculado no `retro_serialize_size`; o `retro_unserialize` recusa se `size != state_size` (`svn-current/trunk/src/burner/libretro/libretro.cpp`, libretro/fbalpha2012). O ReEmu restaurava sem perguntar o tamanho antes, então carregar um estado numa sessão em que ainda não se salvou falhava. O `restore_state` agora chama `retro_serialize_size` antes do `retro_unserialize`, como o RetroArch. Validado: restaura na 2ª sessão.

## 2026-10-02 — PPSSPP: "Game data is corrupted" no save do Tekken (MAC sorteado a cada sessão)

- **Sintoma:** no Tekken: Dark Resurrection, criar o save, sair e voltar dava "Game data is corrupted. Failed to load data from Memory Stick Duo".
- **O que não era:** o PPSSPP grava o save direto no disco (não pela VFS do ReEmu); o `PARAM.SFO` estava certo (`SAVEDATA_PARAMS` = `0x21`, modo 3, o mesmo da gravação); e o log não teve "Incorrect hash on save data" — o PPSSPP decifrou e conferiu o hash (`Core/Dialog/SavedataParam.cpp`), então o arquivo estava íntegro e quem recusava o conteúdo era o jogo.
- **Causa:** o MAC do PSP emulado vem das opções `ppsspp_change_mac_address01..12`; com todas em "0" (padrão), o core sorteia um MAC e pede ao frontend que guarde via `RETRO_ENVIRONMENT_SET_VARIABLE` (`libretro/libretro.cpp` do PPSSPP). O ReEmu não implementava esse pedido, então cada sessão sorteava um MAC novo (medido: `50:50:A7:5C:FB:19` numa sessão, `68:37:21:…` na seguinte). Um save amarrado ao console deixa de ser reconhecido. **Não verificado:** que o Tekken use o MAC especificamente; é a única identidade do console que mudava entre as sessões.
- **Correção:** `RETRO_ENVIRONMENT_SET_VARIABLE` (70) implementado conforme o `libretro.h` ("After changing a core option value with this callback, it will be reflected in the frontend and GET_VARIABLE_UPDATE will return true"; `data` nulo só pergunta se existe). O core-loader valida e aplica o valor e anota a troca; o core-host repassa ao pai (`ToParent::CoreOptionSet`, antes do `Loaded`); a rota in-process recolhe direto; o app grava como opção do core (escopo do core) no fim do `load_game` e no `unload_game`. Da 2ª sessão em diante o core recebe o MAC guardado e não sorteia outro.
- **Validado pelo usuário no Windows (2026-10-02):** com um save novo, sair e voltar ao Tekken carrega normal.
- O save criado antes da correção ficou amarrado a um MAC sorteado que não foi guardado; é preciso criar um save novo.

## 2026-10-02 — C2: Vulkan automático no Windows

- O usuário validou no app o GoldenEye em Vulkan com o ParaLLEl-RDP (salvar/restaurar estado, trocar de jogo), fechando o C1.
- `route_local_device` (`emu-session/src/session.rs`): a escolha automática da rota in-process para os cores de `VK_CAPABLE_CORES` passa a valer também no Windows. Antes só com `REEMU_HW=vulkan`, porque o flycast derrubava o app; as causas (libco em threads diferentes, `context_destroy`, versão da instância, `timelineSemaphore`) foram corrigidas no C1.
- Validado com `vk_core_real_rom` e `REEMU_TEST_NO_FORCE=1`: flycast, Beetle PSX HW e mupen64plus_next com `parallel` vão sozinhos para Vulkan in-process; o mupen64plus_next sem `parallel` (GLideN64) segue no processo filho.
- Continua valendo o risco conhecido: sem o isolamento do processo filho, um core desses que quebre leva a interface junto. O C3 (core Vulkan no processo filho) devolve o isolamento.

## 2026-10-02 — "fatal runtime error: out of TLS indexes" instalando cores

- **Sintoma:** instalando cores pelo catálogo (dice, desmume), o app fechou com `fatal runtime error: out of TLS indexes, aborting`.
- **Causa:** `discover_cores` espiava `retro_get_system_info` carregando **cada** DLL de core no processo do app (`LoadLibrary` + `FreeLibrary`), e o catálogo (`list_core_catalog`) e a lista de cores (`list_installed_cores`) chamavam isso a cada atualização da tela. Carregar uma DLL roda a inicialização dela; várias reservam índices de TLS e não devolvem ao descarregar. O Windows tem um número fixo de índices de TLS por processo; recarregando todas as DLLs a cada instalação, eles acabaram, e o runtime do Rust aborta quando não consegue um.
- **Correção** (`core-loader-desktop/src/discover.rs`): o catálogo usa `installed_core_ids`, que só lê os nomes dos arquivos; `discover_cores` guarda o que espiou por (caminho, tamanho, data de modificação) e carrega cada DLL uma vez por execução, de novo só se o arquivo mudar.
- **Ainda em aberto:** a rota Vulkan in-process carrega e descarrega a DLL do core a cada jogo; se o core vaza TLS, trocar de jogo muitas vezes numa sessão longa consome índices. O C3 (core Vulkan no processo filho) resolve.

## 2026-10-02 — Revisão dos 96 cores instalados no Windows

- **Teste de fumaça** (`reemu-core-host --probe`, um processo por core): os 96 abrem no Windows, nenhum cai nem trava.
- **Jogo real com save state** (`savestate_real_rom`) nos 67 cores com jogo na biblioteca. Passam (carregar, rodar, salvar, restaurar, restaurar com o jogo reaberto): atari800, blastem, bsnes (todas as variantes), clownmdemu, desmume2015, fceumm, gambatte, mame (atual), mednafen (gba, pce, psx, snes, supafaust, supergrafx, vb), melonds, melondsds, mesen, mgba, nestopia, noods, pcsx_rearmed, rustynes, smsplus, snes9x2005_plus, stella2023, swanstation, tgbdual, vba_next, virtualjaguar e os 15 da avaliação anterior.
- **RustyNES não carregava nada:** pede `RETRO_ENVIRONMENT_GET_GAME_INFO_EXT` (66) e desiste com `false` (o `libretro.h` diz que o core deveria seguir com o `retro_game_info` normal, mas o RetroArch implementa e o core conta com isso). Implementado: a `retro_game_info_ext` é montada antes do `retro_load_game` e apagada depois ("may only be called inside retro_load_game()"); com `.zip`, `archive_path`/`archive_file` e `name` = nome do `.zip`, como o RetroArch.
- **Isso quebrou o FCEUmm**, que registra por `RETRO_ENVIRONMENT_SET_CONTENT_INFO_OVERRIDE` (65) que quer o `.nes` na memória (`need_fullpath=false`, mesmo com `true` no `retro_system_info`) e lê o buffer do `GET_GAME_INFO_EXT` (`src/drivers/libretro/libretro.c`). O `libretro.h` garante o `GET_GAME_INFO_EXT` quando o override é aceito: os dois andam juntos. Implementado o override: extensão → `need_fullpath`/`persistent_data` (só a 1ª ocorrência vale); o loader aplica pela extensão do conteúdo, e com `persistent_data` o buffer fica no core até o `retro_deinit`. FCEUmm, RustyNES, Mesen e Nestopia validados com o mesmo jogo.
- Comandos de ambiente não tratados agora aparecem no log uma vez por processo ("environment N não tratado — respondido false").
- **Não são defeito do ReEmu:**
  - MAME 2000/2003/2003-plus/2003-midway/2010/2015/2016, HBMAME e FBNeo: o `1941.zip` da biblioteca é de outro conjunto de ROMs; cada versão do MAME pede o conjunto da sua época.
  - DICE: é para arcades de lógica discreta (Pong), não CPS1.
  - PCSX2: precisa da BIOS do PS2.
  - blueMSX: o jogo escolhido no teste era de Master System.
  - FixNES: não tem save state (o ReEmu já trata).
  - IroGB: declara `.zip`, mas não abre o `.zip` na memória; com o `.gb` solto funciona. O ReEmu segue a regra do RetroArch (core que lista `zip` recebe o arquivo como está).
  - PCSX ReARMed: na abertura do jogo quase todo quadro é repetido (duplicação de quadros ligada por padrão); o core roda a 60/s.
- **Sem sistema na biblioteca:** TIC-80 e Commodore 128 (exceção conhecida no teste do catálogo).
- **Sem jogo na biblioteca para testar:** 27 cores (Amiga, Amstrad CPC, CD-i, DOS, MSX, C64, ColecoVision, Lynx, Saturn, Neo Geo Pocket, PC-FX, WonderSwan, Neo Geo CD, Odyssey², Pokémon Mini, ScummVM).

## 2026-10-03 — PPSSPP com backend Vulkan caía ao carregar (0xc0000005)

- **Sintoma:** Tekken (PSP) não abria: "core-host: o core encerrou inesperadamente ao carregar o jogo (exit code: 0xc0000005)". O log mostrava `core ppsspp_libretro → rota processo filho (device=false, negotiator=false, known_non_vk=false)`.
- **Causa:** o PPSSPP do usuário está com `ppsspp_backend = vulkan`, mas o core não estava em `VK_CAPABLE_CORES`. A validação de 2026-10-02 foi com `REEMU_HW=vulkan` (forçado); sem a variável, o `route_local_device` mandava o core pro processo filho, que ainda não faz Vulkan (C3), e o core quebrava no `retro_load_game`.
- **Correção:** `("ppsspp", Some(("ppsspp_backend", "vulkan")))` em `VK_CAPABLE_CORES` (`crates/emu-session/src/session.rs`): com o backend Vulkan ele vai pra rota in-process, a mesma validada em 2026-10-02 (60 quadros/s, saves ok); em `auto`/`opengl` segue no filho. Teste em `vk_route_tests`.
- **Em aberto:** se a rota in-process não estiver disponível (sem device Vulkan publicado), o PPSSPP com backend Vulkan ainda vai pro filho e cai do mesmo jeito.

## 2026-10-03 — Prévia do shader em Configurações › Vídeo

- **O que é:** na aba Shaders, uma cena de exemplo (pixel art 320×240 gerada pelo próprio app em `commands/shader_preview.rs`: céu em faixas, sol, montanhas, tijolos, o robô do avatar e um baú — arte original, sem material de terceiros) aparece com o preset ativo e os mesmos parâmetros, num comparador "original / com shader" com slider. Atualiza ao trocar de preset ou mexer num parâmetro.
- **Como:** `render_shader_preview` usa um `FrameProcessor` só do preview (`AppState.shader_preview`, criado na 1ª vez), sem surface, então o viewport vem do pedido (960×720) e o processador do jogo não troca de preset nem de viewport. `FrameProcessor::render_still` roda a chain 4 vezes sobre a imagem parada (o readback tem 1 quadro de atraso e presets com histórico leem quadros anteriores) e o resultado vai como PNG.
- **Cena 3D (mesmo dia):** `commands/shader_preview_3d.rs` desenha uma paisagem no jeito de PS1/N64 com um rasterizador de triângulos em software (z-buffer, textura do chão com perspectiva correta, recorte no plano próximo, luz direcional e neblina): chão quadriculado com caminho de pedra, blocos, pilares, torre e pirâmide sob céu com sol, em 320×240. A prévia troca entre "Cena 2D" e "Cena 3D" por abas; o comparador com slider deu lugar a um botão sobre a imagem que liga/desliga o shader já carregado (alterna entre a imagem original e a renderizada, sem renderizar de novo).
- **Cenas mais detalhadas (2026-10-04):** a 2D virou `commands/shader_preview_2d.rs` — céu em degradê com dithering de Bayer, sol com halo, nuvens com volume, montanhas nevadas, pinheiros, lago com reflexo, plataforma de tijolos com moedas, o robô e o baú sombreados e um HUD (corações e SCORE). A 3D ganhou textura de tijolo pelas coordenadas do mundo, árvores, lago com reflexo e ondas, montanhas no horizonte, sombras no chão e saída em 15 bits com dithering 4×4, como o PS1. Tudo continua gerado pelo app, sem arte de terceiros.
- **Validado:** teste `shader_preview_renders_the_sample_scene` na RTX 3060 (o "plain" sai no tamanho nativo, o CRT em 960×720 e muda mais de 10% dos pixels); imagens conferidas a olho (scanlines, máscara e brilho do CRT).

## 2026-10-04 — Onboarding em três modais

- **O que é:** na primeira execução, três modais do mesmo tamanho (quase a tela toda) sobre o fundo animado do tema: (1) boas-vindas — "Bem-vindo" em 16 línguas aparecendo uma a uma com fade e a escolha do idioma, que já troca o texto; (2) nome e avatar (preset ou imagem própria); (3) "Tudo pronto, {nome}!" com o avatar escolhido e o botão Começar.
- **Como:** `screens/Onboarding.tsx` com o `Dialog` do Fluent seguindo a página de uso dele no Fluent 2: título em cada passo, ações no rodapé, um modal fecha antes do próximo abrir (sem aninhar) e `modalType="alert"` (não fecha com Esc nem clique fora — fluxo obrigatório). O perfil só é salvo no último passo: o `set_profile` marca `onboarded` e o `RootLayout` mandaria pra Home se salvasse antes. `ProfileForm` ganhou o modo sem botão/sem salvar (`onChange`, `showBio`), e o erro de nome só aparece depois que o campo é mexido.
- **Backlog:** passo de contas (redes sociais e lojas como a Steam) em `TASKS.md`.

## 2026-10-04 — Release v0.1.5

- PSP: o PPSSPP com backend Vulkan roda in-process (antes ia pro processo filho e caía com 0xc0000005 ao carregar).
- Interface: navbar e espaçamentos medidos contra o app Xbox, raio único de 4 px, abas com o mesmo estilo e comportamento em todo o app, menu de Configurações com ícones e só o conteúdo rolando; Configurações reorganizadas (Sistema com idioma, tamanho, integer scaling e informações do hardware; Aparência, Gerenciar biblioteca, Cores e Vídeo em abas/subpáginas; Vídeo › Shaders e Vídeo › Molduras como no Windows).
- Shaders: prévia do shader ativo na GPU numa cena 2D e numa 3D geradas pelo app, com botão pra ligar/desligar, lista em cards e ajustes do shader no lugar da lista.
- Onboarding novo em três modais (boas-vindas em várias línguas e idioma, nome e avatar, tudo pronto).
- Foco automático: Jogar na página do jogo e o 1º card da biblioteca.


## 2026-10-08 — Configurações em hub bento

- **O que é:** `/settings` deixou de abrir no Perfil com menu lateral: agora mostra só o título e uma grade bento com um card por categoria (ícone, nome e o que tem dentro; Perfil maior, com avatar e nome). A grade ocupa a área útil sem rolar. Clicar abre a categoria com o caminho "Configurações › Categoria" no topo (níveis de cima clicáveis; em Vídeo, "Configurações › Vídeo › Shaders") e o conteúdo dentro de um card que rola por dentro.
- **Como:** `screens/settings/SettingsHome.tsx` (rota índice) e `layouts/settingsSections.tsx` (lista única das categorias); `SettingsLayout` monta o caminho e o card; o `SettingsBreadcrumb` próprio do Vídeo saiu. Card clicável seguindo o Card do Fluent 2 (superfície inteira navega, hover/pressionado no fundo, elevação no hover), `<a>` pra ganhar o anel de foco do app. Transições: a página entra com o `RouteTransition` e os cards em cascata (30 ms entre eles, `backwards`, sem animação com `prefers-reduced-motion`).
- **Colunas pela proporção, não pela largura:** com o zoom da interface a tela lógica continua 16:9 e só encolhe (Maior = 1051×591); por largura caía em 3 colunas × 4 linhas e rolava. Agora 4 colunas (3 linhas) em tela larga, 3 em janela ≤ 3:2; em altura ≤ 640 o card fica em linha (ícone ao lado do texto). Medido sem rolagem em 1366×768, 1188×668, 1051×591, 1920×1080, 1024×768 e 1280×1024.

## 2026-10-08 — Janela de terminal ao abrir jogo no Windows

- **Sintoma:** no app instalado no Windows, cada jogo abria uma janela de terminal junto (no Linux não).
- **Causa:** o core roda no processo filho `reemu-core-host`, que é programa de console. O app instalado não tem console (subsistema "windows" no release), então o Windows criava um console novo — com janela — pro filho. No `tauri dev` não aparecia porque o filho herdava o terminal do dev.
- **Correção:** `emu-session` cria o filho com `CREATE_NO_WINDOW` (0x08000000), conforme "Process Creation Flags" (learn.microsoft.com/windows/win32/procthread/process-creation-flags). stdout/stderr herdados continuam funcionando.

## 2026-10-08 — Tela branca com bordas pretas ao abrir o app

- **Causa:** antes do JS montar a splash (escura), o WebView2 pinta o fundo padrão dele (branco), e a janela atrás, entrando em tela cheia, aparecia preta nas laterais.
- **Correção:** `backgroundColor: "#050506"` na janela do `tauri.conf.json` — "Set the window and webview background color" (docs.rs `tauri_utils::config::WindowConfig::background_color`; formato hex conferido no `FromStr` de `Color` da tauri-utils 2.10.1) — e o mesmo fundo num `<style>` do `index.html`, antes do CSS do bundle. Mesma cor da splash, então a abertura fica escura do 1º quadro até o app.

## 2026-10-08 — "banco de dados indisponível" ao trocar o shader (checksum de migration por quebra de linha)

- **Sintoma:** no `tauri dev`, toda configuração falhava com "banco de dados indisponível". O log: `migration 13 was previously applied but has been modified`.
- **Causa:** o sqlx guarda o SHA-384 do texto de cada migration aplicada (`sqlx-core` 0.8.6, `Migration::new`). No checkout do Windows (`core.autocrlf`) as migrations 0001–0012 estão em CRLF e a 0013 ficou em LF; o banco do usuário tinha as 13 aplicadas com CRLF. O binário do dev embutiu a 0013 em LF → checksum diferente → o sqlx recusa e o app segue sem banco.
- **Correção:** `db::run_migrations` corrige antes de migrar o checksum guardado que bate com o MESMO texto só com a outra quebra de linha (LF↔CRLF); mudança real de conteúdo continua recusada. Fixar uma quebra só no `.gitattributes` não resolveria: bancos do Windows têm checksums CRLF e os do Linux, LF. Testes em `crates/db/tests/migration_checksum.rs`; conferido abrindo uma cópia do banco real.

## 2026-10-08 — BIOS de todas as plataformas do catálogo (PS2 incluso)

- **Pedido:** a tela de BIOS não tinha o PS2; comparar com tudo que a libretro suporta.
- **Comparação:** os sistemas do app (mapa core → sistema do `core_catalog`) contra os `firmwareN_*` dos `.info` do libretro-core-info e o `dat/System.dat` do libretro-database (a lista que o RetroArch usa, com caminho e MD5). A tabela à mão cobria 14 sistemas; faltavam 21 inteiros (PS2, 3DO, Neo Geo CD, Intellivision, Odyssey², Lynx, ColecoVision, GB/GBC/GBA, NES/FDS, SNES — Satellaview, Sufami Turbo, Super Game Boy e chips DSP —, N64DD, Mega Drive/Master System/Game Gear, Pokémon Mini, CD-i, Atari 7800, ZX Spectrum, DOS/MT-32) e arquivos em outros (Amiga, Saturn, Dreamcast, MSX, Atari 8-bit, arcade).
- **Como:** `scripts/gen_bios_table.py` gera `crates/domain/src/bios_generated.rs` (133 entradas), só com o que algum core DO CATÁLOGO declara, sem bancos de dados de jogos, cartuchos de trapaça nem bibliotecas. Obrigatório só quando todos os cores do sistema marcam `opt = false`; o O2EM marca os 4 BIOS, mas a doc dele diz que o core só usa o `o2rom.bin` — os outros ficam opcionais. A tabela à mão (notas conferidas core a core) continua valendo e tem prioridade.
- **PS2:** dezenas de dumps equivalentes em `pcsx2/bios/` viraram uma entrada "qualquer um destes" (`BiosFile::any_of`): presente com qualquer dump; o import reconhece o dump pelo MD5 e grava com o nome oficial (um dump fora da lista mantém o nome — o core aceita qualquer BIOS válido). Remover limpa a pasta.
- **Pendente:** as notas dos arquivos gerados vêm em inglês (descrição do `.info`); as da tabela à mão e a do PS2 são traduzidas.

## 2026-10-08 — Metadados não baixavam: ScreenScraper sem credenciais de desenvolvedor

- **Diagnóstico (log do usuário):** 8712 ROMs na fila e toda consulta com `HTTP 403 — Erreur de login : Vérifier vos identifiants développeur !`. Segundo a doc da API (api.screenscraper.fr/webapi2.php), 403 = credenciais de DESENVOLVEDOR erradas/ausentes; o ReEmu mandava só `softname` e a conta do usuário, sem `devid`/`devpassword` (o dev pede as suas "via le forum"). Nenhum metadado vinha do ScreenScraper, e cada falha custava ~16 s (espera de 5 s + atrasos) — a fila levaria dias pra só falhar.
- **Feito:** `scraping.rs` envia `devid`/`devpassword` quando o build tem `REEMU_SS_DEVID`/`REEMU_SS_DEVPASSWORD` (`option_env!`; o `release.yml` repassa os secrets de mesmo nome). No 1º 403 a leva para de consultar o ScreenScraper: segue só pelo TheGamesDB se houver chave, senão encerra, e o progresso informa o motivo (`error: "ss_dev_login"`). Na UI: toast ao iniciar a busca, barra de progresso grossa com % na página de Metadados e um aviso explicando o 403.
- **Pendente (TASKS):** pedir as credenciais no fórum do ScreenScraper e cadastrar os secrets.

## 2026-10-08 — Ficha técnica do jogo na gaveta de informações

- **O quê:** a gaveta "Informações do jogo" ganhou desenvolvedora, publicadora, jogadores, modos de jogo (etiquetas), nota (/10) e classificação etária — cada linha só aparece quando o provedor traz o dado.
- **De onde vem:** campos do `jeuInfos.php` na doc da API v2 do ScreenScraper (api.screenscraper.fr/webapi2.php): `developpeur`, `editeur`, `joueurs`, `note` (0–20, guardada como 0–100), `classifications` (um item por órgão; PEGI primeiro, depois ESRB) e `modes` (nomes por idioma, como os gêneros). O parse aceita o campo como texto, `{ "text": .. }` ou lista por idioma, porque a doc descreve o formato XML e o JSON segue o padrão `{langue/region, text}` que o app já lia.
- **Como:** `domain::metadata::GameDetails` (com `serde(default)`: correspondências já gravadas continuam abrindo) dentro de `GameMetadata` e `ScrapeCandidate`; migration `0014_game_details.sql` com as colunas novas; `get_rom_metadata` devolve os campos. TheGamesDB fica sem ficha por enquanto: a doc da API dele (swagger) não abriu pra conferir quais `fields` a busca aceita.
- **Observação:** os dados só chegam depois que o ScreenScraper aceitar o app (credenciais de desenvolvedor, ver TASKS).

## 2026-10-08 — Testes do core-fake voltam a rodar no Windows

- **Causa:** o `fixtures/testcore.c` não marcava as funções com `__declspec(dllexport)`; no MSVC a DLL saía sem exports e todo teste que carrega o core-fake falhava em `GetProcAddress` (`load_run` do `core-loader-desktop` e os 9 de `emu-session/tests/session.rs`). O `cl.exe` também escrevia `testcore.obj` na pasta do crate, e ele estava versionado.
- **Correção:** `RETRO_API` no `testcore.c` com a mesma definição do `libretro.h` oficial (libretro-common): `__declspec(dllexport)` no Windows, visibilidade padrão no resto; `/Fo:` manda o `.obj` pro `OUT_DIR`; `*.obj` no `.gitignore`. `cargo test --workspace` e `cargo clippy --workspace --all-targets -D warnings` passam no Windows 11. Os testes de sessão sobem o processo filho de verdade, então também validam o `CREATE_NO_WINDOW` do mesmo dia.

## 2026-10-08 — Itens 6, 8 e 9 da lista de melhorias

- **Contraste nos temas claros (6):** a camada de dentro do card das Configurações escurecia nos temas claros (cinza sobre cinza). `liftTokens` (themes.ts) define `reemuSurface1..3` por modo — escuro/alto contraste misturam a cor do texto, claro mistura branco e fecha o card 4% — seguindo "Use lighter neutrals on surfaces" (Fluent 2 › Color). Medido na tela de BIOS: linha × card entre 1,18 e 1,35 em todos os temas, sempre mais clara que o card.
- **Busca automática (8):** depois de uma varredura que trouxe jogos novos, a busca de metadados começa sozinha (`useAutoMetadataScan`), com o mesmo toast de início.
- **Buscar de novo (9):** botão na gaveta de informações; comando `rescrape_rom` → `scraping::scrape_one`, a mesma cascata e a mesma gravação da leva (`record_result`, extraído do laço).
- **Achado no caminho:** os toasts tinham `z-index` 9999 e ficavam atrás dos portais do Fluent (gaveta, diálogos), que usam 1000000 (`usePortalMountNodeStyles`). Subiu pra 1000001.

## 2026-10-08 — Release v0.1.6

- **Configurações:** hub em cards (bento) no lugar do menu lateral; cada categoria abre num card próprio, com caminho "Configurações › …" no topo; camadas internas com contraste em qualquer tema (claro ou escuro); a página para acima da barra de dicas quando há controle conectado.
- **BIOS:** tabela gerada das fontes oficiais da libretro pra todos os sistemas do catálogo — PS2 e mais 20 sistemas que não tinham nada —, busca e filtro "só da minha biblioteca", uma coluna.
- **Metadados:** ficha técnica do jogo (desenvolvedora, publicadora, jogadores, modos, nota, classificação), aba Galeria (captura, tela de título, arte, logo, vídeo), "Buscar dados de novo" por jogo, busca automática depois de uma varredura, toast e barra de progresso. TheGamesDB com capa na mesma requisição (metade da cota). O ScreenScraper ainda depende das credenciais de desenvolvedor (ver TASKS).
- **Correções:** banco que não abria por causa da quebra de linha de uma migration; janela de terminal ao abrir jogo no Windows; tela branca na abertura; toasts atrás da gaveta e dos diálogos; erro "banco de dados indisponível" ao trocar o shader.
- **Interface:** prévia do shader maior e com o botão de ligar/desligar na barra das cenas; botões de baixar só com o ícone da nuvem; ícones de Cores/BIOS/Vídeo unificados com o site; teclado em Controles sem sobreposição em nenhuma resolução.
- **Qualidade:** testes do emulador voltam a rodar no Windows (o core de teste não exportava as funções da DLL); clippy do workspace inteiro limpo; `.gitattributes` com LF; `scripts/ui-smoke.py` (teste visual das Configurações em 5 tamanhos).

## 2026-10-11 — B1: detecção do interop GL → Vulkan no Windows

- **O quê:** o app (Vulkan) e o processo do core (OpenGL/WGL) passam a saber se dá pra compartilhar a imagem do quadro sem passar pela CPU. Só detecção e log; o quadro continua pelo readback até B2–B5.
- **Fontes (Khronos):** EXT_external_objects.txt (`GL_EXT_memory_object`, `GL_EXT_semaphore`, `DEVICE_UUID_EXT` 0x9597, `DRIVER_UUID_EXT` 0x9598, `NUM_DEVICE_UUIDS_EXT` 0x9596, `glGetUnsignedBytevEXT`/`glGetUnsignedBytei_vEXT`; os IDs "can be used to correlate devices and determine driver compatibility across process and API boundaries"), EXT_external_objects_win32.txt (as variantes `_win32`), e o refpage de `VkPhysicalDeviceIDProperties` ("deviceUUID and/or driverUUID must be used to determine whether a particular external object can be shared").
- **Como:** `domain::gpu_interop` (tipos + regra pura, 3 testes); `FrameProcessor::vk_interop_id` lê `VkPhysicalDeviceIDProperties` e as extensões `VK_KHR_external_memory_win32`/`external_semaphore_win32`; vai no `ToChild::Load` (`vk_interop`, em `Box` por causa do `large_enum_variant`); o `GlContext` do Windows consulta o WGL e registra "interop GL→Vulkan: possível…" ou o motivo.
- **Medido (RTX 3060, Windows 11):** as quatro extensões GL e as duas Vulkan presentes; deviceUUID `041cb70b2082bdc64f008b4a2126e828` e driverUUID `16edf6112967515eb44ea51f39e45424` idênticos nos dois lados. Próximo: B2 (anel de imagens exportáveis no app).

## 2026-10-11 — B2: anel de imagens exportáveis do app pro processo do core (Windows)

- **O quê:** o app aloca as imagens onde o core OpenGL vai desenhar e entrega ao processo do core o acesso a elas. O GL não exporta memória (EXT_external_objects só importa), então quem aloca é o Vulkan. Tudo atrás de `REEMU_GL_INTEROP=1` até o B5: sem a variável, nada muda.
- **Spec Vulkan seguida (docs.vulkan.org):** `VkExternalMemoryImageCreateInfo` na imagem; "handleType must have been included in VkExportMemoryAllocateInfo::handleTypes" (VUID-VkMemoryGetWin32HandleInfoKHR-handleType-00662); handle NT exportado "no more than once" por memória (00663) e do app — "must release ownership of them using the CloseHandle system call"; `EXPORTABLE` conferido em `vkGetPhysicalDeviceImageFormatProperties2` + `VkExternalImageFormatProperties`; alocação sempre dedicada (`VkMemoryDedicatedAllocateInfo`), que cobre o caso `DEDICATED_ONLY`.
- **Caminho:** o filho, com o B1 compatível e o interop pedido, manda `ToParent::InteropRequest { max_w, max_h }`; a sessão chama o provedor do app (`set_interop_provider`), que aloca 3 imagens (`FrameProcessor::install_interop_ring`), duplica cada handle pro processo do filho (`DuplicateHandle`) e responde `ToChild::InteropImages`; o filho guarda os handles (fecha num anel novo ou ao sair). O app guarda as texturas (donas da memória) pro B5.
- **Medido (RTX 3060, Windows 11):** 3 imagens 640×480 de 1.310.720 bytes; de ponta a ponta com o core-fake (`HW`, GL 3.3): pedido 64×48 → 3 handles duplicados → recebidos no filho. Camadas de validação (SDK 1.4.363): nenhum VUID. Próximo: B3 (importar no GL do filho).

## 2026-10-11 — B3: o core OpenGL desenha na memória das imagens Vulkan (Windows)

- **O quê:** o processo do core importa no OpenGL as imagens que o app alocou no B2 e o core passa a desenhar nelas (o FBO dele gira entre as 3 texturas). O quadro ainda chega ao app pelo readback; o B4 (semáforos) e o B5 (quadro pelo índice do slot) tiram a cópia. Tudo atrás de `REEMU_GL_INTEROP=1`.
- **Spec seguida (registry.khronos.org, EXT_external_objects.txt e EXT_external_objects_win32.txt):**
  - Ordem: `CreateMemoryObjectsEXT` → `MemoryObjectParameterivEXT(DEDICATED_MEMORY_OBJECT_EXT 0x9581, TRUE)`, que "must be set to TRUE when the external memory handle ... was created as a dedicated allocation" e tem de vir antes do import (depois, "INVALID_OPERATION ... if <memoryObject> is immutable") → `ImportMemoryWin32HandleEXT(mem, alloc_size, HANDLE_TYPE_OPAQUE_WIN32_EXT 0x9587, handle)` → `TEXTURE_TILING_EXT 0x9580 = OPTIMAL_TILING_EXT 0x9584` (a spec não diz o valor inicial; a imagem Vulkan é `OPTIMAL`; só vale se definido antes da alocação) → `TexStorageMem2DEXT(TEXTURE_2D, 1, RGBA8, w, h, mem, 0)`.
  - Handles: "Importing a Windows handle does not transfer ownership of the handle to the GL implementation"; o NT handle é fechado "when it is no longer needed". **Não verificado:** a spec não diz se dá pra fechar logo depois do import, então os handles ficam abertos até o anel sumir (texturas → memory objects → `CloseHandle`).
  - Lado Vulkan: issue 13, "Require all supported usage flags be specified by the application on the Vulkan side if the image is intended to alias with an OpenGL texture" → os usos saem das `optimalTilingFeatures` do formato; issue 17, com GL ≥ 4.3 do outro lado é preciso o "mutable format bit" → `VK_IMAGE_CREATE_MUTABLE_FORMAT_BIT`. Se o export recusar todos os usos, cai para os mínimos e avisa no log.
- **Medido (RTX 3060, Windows 11):** `win32_interop_ring_imports_into_gl` mostra o anel exportado pelo wgpu, com os handles duplicados para o próprio processo, importado num contexto WGL 3.3; o clear vermelho volta certo das 3 texturas. Camadas de validação: nenhum VUID. Próximo: B4 (semáforos Win32 no lugar do `glFinish`).

## 2026-10-11 — B4: semáforos entre o OpenGL do core e o Vulkan do app (Windows)

- **O quê:** cada imagem do anel ganha dois semáforos compartilhados. Com eles, o OpenGL avisa ao app quando terminou o quadro, sem `glFinish`, e o app devolve a imagem quando terminou de ler. A troca do quadro pelo índice do slot é o B5; até lá o quadro do core segue pelo readback e os semáforos só são exercitados no teste.
- **Base oficial:**
  - Exemplo `open_gl_interop` do Vulkan-Samples (KhronosGroup): dois semáforos exportáveis (`gl_ready` Vulkan → GL, `gl_complete` GL → Vulkan), `glWaitSemaphoreEXT`/`glSignalSemaphoreEXT` com layouts, sem barreira de família de fila (a issue 9 da EXT_external_objects deixa isso em aberto).
  - EXT_external_objects: o `SignalSemaphoreEXT` "flushes the stream as if a Flush were inserted right after it"; o `WaitSemaphoreEXT` recebe o layout atual porque "an external API may have changed texture layouts"; esperar sem sinal pendente é indefinido.
  - Tabela 4.4: `GL_LAYOUT_SHADER_READ_ONLY_EXT` = `VK_IMAGE_LAYOUT_SHADER_READ_ONLY_OPTIMAL`, valor 0x9591 do `glext.h` do registro.
  - EXT_external_objects_win32: `ImportSemaphoreWin32HandleEXT(uint, enum, void*)`; o handle continua da aplicação.
  - Vulkan (refpages): `VkExportSemaphoreCreateInfo` com `OPAQUE_WIN32`, conferido em `vkGetPhysicalDeviceExternalSemaphoreProperties` (`EXPORTABLE`); `vkGetSemaphoreWin32HandleKHR` uma vez por semáforo (VUID-VkSemaphoreGetWin32HandleInfoKHR-handleType-01127); o handle NT é do app e fecha com `CloseHandle`; `vkDestroySemaphore` só depois de "all submitted batches that refer to semaphore" terminarem, por isso os semáforos morrem no callback de drop da textura do wgpu.
- **Protocolo:** a imagem passa de um lado pro outro sempre em `SHADER_READ_ONLY_OPTIMAL`, que é o `TextureUses::RESOURCE` com que o wgpu a embrulha. O GL só espera `free` num slot que já entregou (o 1º uso de cada slot não tem sinal pendente).
- **Medido (RTX 3060, Windows 11):** `win32_interop_semaphores_round_trip` faz o GL desenhar vermelho/verde/azul nos 3 slots e sinalizar; o Vulkan espera, copia a imagem pra um buffer e lê as cores certas; o GL espera o `free` e redesenha amarelo, que o Vulkan lê de novo. Camadas de validação: nenhum VUID. Próximo: B5 (o app esperar `done` e sinalizar `free` no próprio quadro do wgpu e o quadro sair pelo índice do slot).

## 2026-10-11 — B5: o quadro do core OpenGL chega ao app sem cópia (Windows)

- **O quê:** no Windows, o quadro de um core OpenGL (N64, Dreamcast, PSP…) deixa de passar pela CPU (`glReadPixels` + cópia pelo pipe). O core desenha numa das 3 imagens compartilhadas e o processo do core manda só o número dela; o app mostra direto da memória da GPU. Ligado por padrão; `REEMU_GL_INTEROP=0` volta ao readback.
- **Protocolo:**
  1. Filho: `bind_write_slot` escolhe o próximo slot livre. Se o slot foi devolvido, espera o `free` com `glWaitSemaphoreEXT`.
  2. Depois do `retro_run`, o `hand_over_slot` sinaliza o `done` (`glSignalSemaphoreEXT`, que já faz flush) e manda `FrameReady { kind: Hardware }` com o índice.
  3. App: o `bind_interop_input` reivindica o quadro (`claim`) e põe na fila do wgpu-hal a espera do `done` e o sinal do `free`, na mesma submissão que amostra a imagem.
  4. O `flush_interop` garante a submissão (um `submit` vazio, se o quadro não chegou a submeter) e só então a sessão avisa o filho (`ToChild::InteropSlotFree`).
  5. Quadros que ninguém amostrou (substituídos na sessão, menus, falha da chain) voltam pela mesma via (`take_dropped_interop_slots`).
- **Base oficial:**
  - EXT_external_objects: "Calling WaitSemaphoreEXT on a semaphore that has not had a signal flushed or submitted since it was created or last waited on results in undefined behavior". Por isso o aviso só sai depois do submit do `free`, e o filho nunca espera um semáforo sem sinal.
  - Spec Vulkan (`vkQueueSubmit`): a operação de sinal de semáforo tem como 1º escopo os comandos do mesmo lote, então o `free` só dispara depois da leitura.
  - Exemplo `open_gl_interop` do Vulkan-Samples para o par de semáforos.
  - **Não verificado na spec:** o wgpu-hal aplica `add_wait_semaphore`/`add_signal_semaphore` na próxima submissão da fila (comportamento do código do wgpu-hal 30, o mesmo usado pelo `sync_file` do Linux).
- **Sem travar:** sem slot livre (o app atrasou 3 quadros), o filho desenha na textura própria e manda aquele quadro pelo readback síncrono. Qualquer falha antes disso (GPU sem as extensões, UUIDs diferentes, import recusado) também fica no readback.
- **Medido (RTX 3060, Windows 11, camadas de validação ligadas, nenhum VUID):**
  - `win32_interop_frames_flow_through_the_ring` (core-fake `HWD`, que limpa de magenta via GL): 120 quadros pelo anel, cor conferida na saída da chain.
  - `win32_interop_real_gl_core`:
    - mupen64plus_next com GoldenEye: 889 quadros pelo anel e 1 pelo readback em 15 s (~59 fps).
    - Mario Kart 64: tela de título conferida num PNG, com orientação e cores certas.
    - flycast com Soulcalibur: 700 quadros pelo anel, 0 pelo readback.
- **Próximo:** B6 (validação de sincronização, outras GPUs, medir contra a fase A).

## 2026-10-11 — B6: validação de sincronização e medição do interop GL → Vulkan (Windows, NVIDIA)

- **Validação:**
  - Camada `VK_LAYER_KHRONOS_validation` do SDK 1.4.363, com a validação de sincronização ligada. O nome da opção é `validate_sync` no `VkLayer_khronos_validation.json`; a variável `VK_KHRONOS_VALIDATION_VALIDATE_SYNC=true` vem do `Config/vk_layer_settings.sh` do próprio SDK, e também foi ligada pelo `VK_LAYER_ENABLES=VK_VALIDATION_FEATURE_ENABLE_SYNCHRONIZATION_VALIDATION_EXT`.
  - Resultado: nenhum aviso em todos os testes `win32_interop_*`, com mupen64plus_next (Mario Kart 64) e flycast (Soulcalibur).
  - Prova de que a camada estava ativa: uma 2ª cópia sem barreira, plantada de propósito no teste do B4, gerou `SYNC-HAZARD-WRITE-AFTER-WRITE` (alteração desfeita).
  - Limite: a camada só enxerga o lado Vulkan; o lado OpenGL não tem validador equivalente.
- **GPUs:** só a RTX 3060 (driver 32.0.16.1692) nesta máquina; AMD e Intel ficam no B6b.
- **Medição** (`REEMU_PERF`, `win32_interop_real_gl_core`, 15 s cada; `REEMU_GL_INTEROP=0` é o readback da fase A). O processo do core soma `retro_run` (que inclui o readback) e o envio; o app é o tempo do `process` por quadro.

  | Jogo | Readback (core / app) | Anel (core / app) |
  |---|---|---|
  | mupen64plus_next, Mario Kart 64, 640×480 | ~1,3–2,1 ms / 1,36 ms | ~0,7–1,5 ms / 0,84 ms |
  | flycast, Soulcalibur, 640×480 | ~1,7 ms / 1,36 ms | ~1,2 ms / 0,88 ms |
  | flycast, 1920×1440 | 4,45 ms / 5,12 ms | 1,27 ms / 2,14 ms |

  - Em 1920×1440, o `glReadPixels` sozinho custava 2,17 ms e o envio de 10,5 MB pelo pipe, 1,37 ms (525 MB/s a 50 fps).
  - O tempo do app inclui a leitura de saída do próprio teste, igual nos dois casos; a diferença é a subida da imagem pra GPU, que deixou de existir.
  - Além do custo, o anel tira 1 quadro de latência: o readback por PBO (fase A) entregava o quadro anterior.

## 2026-10-11 — Vazamento de TLS da rota Vulkan in-process, medido

- **Como:** teste `vk_core_tls_leak` (Windows, `--ignored`). Ele carrega e descarrega o core Vulkan no processo do app `REEMU_TEST_CYCLES` vezes, como ao trocar de jogo, rodando ~2 s por volta, e mede os índices livres depois de cada volta. A medição aloca com `TlsAlloc`/`FlsAlloc` até `TLS_OUT_OF_INDEXES`/`FLS_OUT_OF_INDEXES` e devolve tudo, porque a página oficial do `TlsAlloc` (learn.microsoft.com) não informa o limite por processo.
- **Resultado** (RTX 3060, 8 voltas por core, ~1005 índices de TLS e 4060 de FLS livres no início):

  | Core | TLS por jogo | FLS |
  |---|---|---|
  | flycast (Soulcalibur) | −1 | 0 |
  | mupen64plus_next com ParaLLEl-RDP (Mario Kart 64) | −1 | 0 |
  | Beetle PSX HW (40 Winks) | 0 (só −1 no 1º load) | 0 |

- **Leitura:** o Beetle passa pela mesma rota do ReEmu e não vaza, então o índice perdido deve ser reservado pela própria DLL do flycast e do mupen e não devolvido ao descarregar. **Não verificado:** a causa exata dentro dessas DLLs. Com essa taxa, o abort "out of TLS indexes" exigiria ~1000 trocas de jogo numa sessão. O C3 (core Vulkan no processo filho) elimina o problema: cada jogo ganha um processo novo.

## 2026-10-11 — C3a: core Vulkan no processo filho (device próprio, quadro por cópia)

- **O quê:** com `REEMU_VK_CHILD=1`, os cores da lista Vulkan (`VK_CAPABLE_CORES`) rodam no `reemu-core-host` em vez de dentro do app. Volta o isolamento de processo (um crash do core não derruba a interface), e a DLL do core não é mais carregada no app (fim do vazamento de TLS medido no `vk_core_tls_leak`). O quadro ainda é copiado pra CPU; o C3b troca a cópia pelo anel compartilhado.
- **Como:**
  - O `Load` leva `vulkan_in_child`, e o loader do filho responde Vulkan no `GET_PREFERRED_HW_RENDER`.
  - O device é do filho. Se o core registra `create_device` na negociação (Beetle, flycast), o filho chama esse `create_device` com a própria instância (`VkContext::from_core_negotiation`). "Device provided to frontend is owned by the frontend" (`libretro_vulkan.h`), então o device e a instância são do filho. O `destroy_device` do core roda antes de descarregar a DLL.
  - O `vk_present::VkReadback` faz o papel do compositor: submete os command buffers do core e, no mesmo lote, um passe de desenho que lê a imagem do core e escreve num RGBA8, que é copiado pra um buffer visível pela CPU.
- **Por que passe de desenho e não blit:** o `libretro_vulkan.h` pede `TRANSFER_SRC` e `SAMPLED` na imagem do `set_image`, mas o flycast entrega sem `TRANSFER_SRC` (a validação acusou VUID-vkCmdBlitImage-srcImage-00219). O fragment shader usa `textureLoad`, que vira `OpImageFetch` ("No sampler is used", spec Vulkan, Textures), só exige `SAMPLED`, converte o formato do core e não muda o layout da imagem. O descritor usa o `image_layout` informado pelo core, porque um layout diferente do real devolve "poison". O shader é WGSL compilado pelo naga 30 (a mesma versão do wgpu) pra SPIR-V 1.0 no load.
- **Também corrigido:**
  - A ponte passa a guardar os semáforos do `set_image` e o filho espera por eles quando não há `set_command_buffers` ("Semaphores provided by a single call to set_image will only be waited for once").
  - Registra no log se um core pedir transferência de ownership (`src_queue_family`).
  - O flycast liga `VK_KHR_swapchain` no device dele, o que exige `VK_KHR_surface` na instância (VUID de `vkCreateDevice`); a instância do filho liga a extensão quando existe.
- **Medido** (RTX 3060, teste `vk_core_in_child`, camadas de validação ligadas no filho, nenhum VUID; nenhum índice de TLS perdido no app em todas as trocas de jogo):

  | Core e jogo | Resultado |
  |---|---|
  | Beetle PSX HW, 40 Winks | 60 fps, abertura da Eurocom conferida |
  | mupen64plus_next com ParaLLEl-RDP, Mario Kart 64 | 60 fps, título conferido (640×240 do ParaLLEl) |
  | flycast, Soulcalibur | abertura conferida |

## 2026-10-11 — C3b: core Vulkan no processo filho sem cópia (anel compartilhado)

- **O quê:** com `REEMU_VK_CHILD=1`, o core Vulkan no processo filho desenha direto numa imagem do anel que o app alocou (o mesmo do GL, B2–B5) e manda só o índice. Sem slot livre, aquele quadro cai na cópia pra CPU do C3a.
- **Mesma GPU:** o filho escolhe o device físico pelo `deviceUUID`/`driverUUID` que o app manda (`VkPhysicalDeviceIDProperties`). É a condição do `VK_QUEUE_FAMILY_EXTERNAL`: "the same underlying ... physical device, and the same driver version".
- **Extensões no device do core:** `VK_KHR_external_memory_win32` e `VK_KHR_external_semaphore_win32` entram no `create` do filho e na lista do `create_device` do core. O flycast ignora essa lista, então um hook mínimo do `vkCreateDevice` (`vk_hook.rs`, a mesma ideia do `device_hook` do app) soma as duas extensões e confirma que foram ligadas. Também passou a valer o piso Vulkan 1.1 na instância: o Beetle pede 1.0.32, e numa instância 1.0 a validação acusava as extensões Win32 sem `VK_KHR_external_memory` e o import.
- **Import (spec Vulkan, capítulo Memory):**
  - A imagem é recriada com os mesmos parâmetros da do app: o app manda `flags`, `usage` e o `memoryTypeIndex`.
  - A alocação é dedicada (VUID-VkMemoryDedicatedAllocateInfo-image-01876) e usa o mesmo `allocationSize`/`memoryTypeIndex` (VUID-VkMemoryAllocateInfo-allocationSize-01743).
  - Os semáforos entram por `vkImportSemaphoreWin32HandleKHR`.
  - Importar não passa a posse do handle NT, então o filho fecha os handles quando o anel cai.
- **Posse entre as filas (spec Vulkan, Queue Family Ownership Transfer):**
  - Recurso compartilhado entre instâncias "must also explicitly manage ownership transfers ... regardless of the VkSharingMode".
  - O filho faz o *release* pra `VK_QUEUE_FAMILY_EXTERNAL` (`COLOR_ATTACHMENT_OPTIMAL` → `SHADER_READ_ONLY_OPTIMAL`) e sinaliza o `done`.
  - O app (`AcquireCmds`) espera o `done` em `ALL_COMMANDS` ("the only valid stage to wait on") e faz o *acquire* com os mesmos layouts, num lote próprio antes do lote do wgpu que amostra.
  - A volta pro filho não transfere, porque o conteúdo é descartado ("the ownership transfer should be skipped"; o render pass começa em `UNDEFINED`).
  - O GL (B5) segue sem *acquire*: a issue 9 da EXT_external_objects deixa isso em aberto.
- **Medido** (RTX 3060, `win32_interop_real_gl_core` com `REEMU_VK_CHILD=1`, 15 s cada, camadas de validação no app e no filho, nenhum VUID):

  | Core e jogo | Pelo anel | Pela cópia |
  |---|---|---|
  | flycast, Soulcalibur | 706 | 1 |
  | mupen64plus_next com ParaLLEl, Mario Kart 64 | 883 | 1 |
  | Beetle PSX HW, 40 Winks | 899 | 1 |

  Imagens do flycast e do mupen conferidas. Os 6 testes do anel GL seguem passando.

## 2026-10-11 — C3c: core Vulkan no processo filho vira o padrão no Windows

- **O quê:** no Windows, os cores da lista Vulkan (flycast, Beetle PSX HW, mupen64plus_next com ParaLLEl-RDP, PPSSPP com `ppsspp_backend=vulkan`) passam a rodar no `reemu-core-host`, com o quadro pelo anel compartilhado (C3b). `REEMU_VK_CHILD=0` volta pra rota in-process. No Linux continua opt-in (`REEMU_VK_CHILD=1`): lá o in-process já é zero-cópia por `dma_buf` e o anel Win32 não existe.
- **Por quê:** um crash do core volta a ficar isolado do app (a razão do processo filho); a DLL do core não é carregada no app (fim do vazamento de TLS do flycast e do mupen, ver `vk_core_tls_leak`); e a thread de vídeo do app deixa de emular o core.
- **Validação** (RTX 3060, camadas com a validação de sincronização nos dois processos, `VK_KHRONOS_VALIDATION_VALIDATE_SYNC=true`): nenhum VUID nem SYNC-HAZARD com flycast, mupen64plus_next e Beetle PSX HW. O PPSSPP (Tekken: Dark Resurrection) roda pelo anel, 865 quadros em 15 s, sem VUID. Antes ele caía no filho com `0xc0000005`. A imagem foi conferida (o PPSSPP escreve alfa 0, como já fazia in-process).
- **Medido contra o in-process** (sem validação, 15 s, mesmo jogo):

  | Core | Filho (padrão) | In-process |
  |---|---|---|
  | flycast | 50 fps; app 1,1 ms/quadro | 50 fps; passo do core 20,6 ms (inclui a espera interna do flycast) |
  | mupen64plus_next | 881 quadros, 60 fps; app 0,86 ms/quadro | 835 quadros; passo do core 5,8 ms |
  | Beetle PSX HW | 899 quadros; app 0,85 ms/quadro | 888 quadros; passo do core 2,9 ms |

  O passo do core in-process roda na thread de vídeo do app. No filho, ele roda no processo do core (`retro_run` de 1,2 a 4,9 ms lá), e o app só amostra. Mesma taxa de quadros; no mupen, mais quadros entregues no filho.

## 2026-10-11 — CAS: nitidez adaptativa da AMD como shader próprio

- **O quê:** o AMD FidelityFX CAS (Contrast Adaptive Sharpening), que o pacote `slang-shaders` da libretro não tem, virou um shader próprio do ReEmu embutido no app (`apps/desktop/src-tauri/shaders/cas`), oferecido como o preset curado "Nitidez adaptativa (AMD CAS)". Os shaders próprios são gravados em `<dados>/shaders/reemu` no startup (`bundled_shaders.rs`), fora da pasta do pacote, e funcionam sem baixar o pacote.
- **Fonte oficial:** `ffx_cas.h` 1.20190610 de GPUOpen-Effects/FidelityFX-CAS (MIT; aviso em `THIRD_PARTY_NOTICES.md` e na tela de licenças). O que foi seguido:
  - Caminho só de nitidez (`noScaling`): a ampliação do CAS é limitada a 4× de área (`CAS_AREA_LIMIT`), abaixo do que a emulação pede.
  - Build padrão do filtro: círculo de 5 amostras (sem `CAS_BETTER_DIAGONALS`) e pesos do verde (sem `CAS_SLOW`); `rcp`/`sqrt` exatos no lugar das aproximações de hardware.
  - "This is designed to be a linear filter. Running CAS on perceptual inputs will yield over-sharpening" → com entrada UNORM, a conversão documentada: quadrado na entrada (gama 2.0) e raiz na saída.
  - `sharpness` 0 a 1, padrão 0 ("0 := default (lower ringing)"), com peso `-1/lerp(8, 5, sharpness)`.
  - Uma guarda que a fonte não tem: vizinhança toda preta (máximo 0) não divide por zero.
- **Teste:** `cas_matches_the_reference_math` roda o preset na GPU com degraus de cinza e um ponto claro e compara cada pixel com uma referência em Rust das mesmas fórmulas (diferença ≤ 2 em 0–255); 101 dos 512 pixels saem realçados.

## 2026-10-11 — Saída HDR na janela do jogo

- **O quê:** com "Saída HDR" ligada (Configurações › Sistema › Vídeo), a janela do jogo sai em HDR quando o monitor e o sistema estão com HDR ligado; senão continua em SDR, sem mudança. Há também o "Realce de brilhos" (ligado por padrão), o "Brilho do branco" e o "Pico do realce", estes dois automáticos por padrão. Os shaders do pacote seguem rodando em SDR; o HDR é feito no passe final.
- **Formato (Microsoft, "Use DirectX with Advanced Color on high/standard dynamic range displays"):**
  - FP16 em scRGB, a "Option 1", que "is the only option that works for all types of Advanced Color displays", em que "scRGB (1.0, 1.0, 1.0) encodes the standard D65 white at 80 nits".
  - No wgpu 30: `TextureFormat::Rgba16Float` + `SurfaceColorSpace::ExtendedSrgbLinear`, conferido em `SurfaceCapabilities::format_capabilities`.
  - Num monitor SDR, a Microsoft diz que o DWM corta o que passa de [0, 1]; o ReEmu só liga o scRGB quando a superfície aceita.
- **Branco SDR:** "multiply the SDR color value by SdrWhiteLevelInNits / 80" (mesma página). O automático vem de `Surface::display_hdr_info` → `DisplayLuminance::sdr_white_nits`, que o wgpu lê do `DISPLAYCONFIG_SDR_WHITE_LEVEL` indicado pela Microsoft. Sem esse valor, usa 200 nits ("typically set to around 200 nits").
- **Realce de brilhos:** "there's no single standard algorithm" (Microsoft); a página mostra um Reinhard simplificado `x / (1 + x)`.
  - O ReEmu usa a inversa do Reinhard estendido que leva o branco SDR ao pico: `x = y / (1 − y·k)`, com `k = 1 − branco/pico`, aplicada sobre o maior canal pra não mudar o matiz.
  - Pico automático: `max_full_frame_nits` ("Prefer it over max_nits for large bright regions", wgpu `DisplayLuminance`), porque tela inteira clara é comum em jogo antigo.
  - O código de HDR do RetroArch não foi usado: é GPLv3, e o ReEmu é MIT.
- **Interface (Fluent 2):** Switch com rótulo substantivo e efeito imediato; Slider padrão sem passos visíveis ("brightness controls", "imprecise values"), com o valor atual à vista e "Usar automático"; o valor grava 300 ms depois do último movimento.
- **Medido nesta máquina** (RTX 3060, monitor HDR com HDR ligado no Windows):
  - O monitor informa pico de 1499 nits, 799 nits em tela cheia e branco SDR de 240 nits.
  - A superfície oferece `Rgba16Float` em `EXTENDED_SRGB_LINEAR` e `Rgb10a2Unorm` em `BT2100_PQ`.
  - `hdr_surface_diagnostics`: liga o scRGB numa janela real, apresenta quadros e volta pro SDR, sem VUID com as camadas de validação.
  - `hdr_blit_maps_sdr_to_scrgb`: preto fica em 0, cinza 128 vai a 61 nits e branco ao pico de 799 nits, iguais à referência na GPU.
- **Também:** o binding 0 do `comp.bgl` passou a ser visível no fragment shader (o passe HDR lê os parâmetros ali), e salvar o integer scaling manda a configuração de vídeo inteira (antes mandava só o campo, o que apagaria o HDR).

## 2026-10-11 — Movimento e elevação pelo Fluent 2; chevrons do tamanho do Xbox

- **Chevron "Mostrar tudo"** (cabeçalho das prateleiras na Início e na Biblioteca): medido num print do app Xbox a 3840×2160 (3,07 px por epx), o traço do chevron tem 6×12 epx, que é o `ChevronRight` de 20. O do ReEmu era o de 16, num botão de 24. Agora é ícone de 20 (`ICON`) num botão de 32 (`TARGET_MIN`), 6 epx depois do título, centrado nas maiúsculas.
- **Setas do destaque da Início:** de 32/16 para 40/24. A seta das prateleiras do Xbox tem 45 epx e um chevron de ~23 epx de altura.
- **Movimento** (<https://fluent2.microsoft.design/motion>):
  - Troca de tela só com fade ("Top level: use a quick fade. Avoid sliding large elements"). Antes, a tela subia 14 px ou vinha da esquerda no "voltar". Duração e curva do `Fade` do Fluent: `durationNormal` e `curveEasyEase`.
  - Durações e curvas soltas (150, 170, 190, 220, 240, 260, 320, 360, 380 e 800 ms, `ease-in`/`ease-out` e cúbicas próprias) passaram para os tokens do Fluent (`durationFaster` … `durationUltraSlow`, `curveDecelerate*`, `curveAccelerateMid`, `curveEasyEase`), com os valores conferidos no `@fluentui/tokens` instalado. A saída do menu de pausa ficou mais curta que a entrada e acelerando.
  - Faltavam guardas de `prefers-reduced-motion` em dois lugares, que agora têm: o zoom das setas do destaque e o deslocamento da página de jogo carregando.
  - A entrada do onboarding (fundo de 1,1 s, palavras de 700 ms) ficou como está, porque é o momento de abertura.
- **Elevação** (<https://fluent2.microsoft.design/elevation>): os cards já seguiam a escala (`shadow4` em cards, `shadow16` na capa sem borda, diálogos e popovers com as sombras padrão do Fluent). Os cards do hub de Configurações já subiam para `shadow8` no hover; agora também descem para `shadow2` quando pressionados. Os cards de jogo continuam sem sombra: no Windows, a orientação é usar borda em vez de sombra principal.

## 2026-10-11 — Temas Simple Vibes e Serene; botões da Início

- **Simple Vibes:** tema só claro, sem a opção de escuro. É todo em brancos e cinzas: casca `#F0F0F1`, superfícies brancas, e a "marca" é uma rampa cinza (matiz 220, 4% de saturação), então botões e seleção ficam em grafite.
- **Serene:** tema só escuro. Cinzas escuros levemente azulados com acento azul-ardósia apagado (matiz 212). O texto de marca usa o tom 100: o 90 dava 4,1:1 nas superfícies, abaixo do AA.
- **Fundo de uma cor só nos dois:** nova opção `solidBg` em `make()`. Os 4 brilhos dos cantos e o véu viram a cor do `Background1`, como no alto contraste, e a casca fica lisa. O papel de parede, se a pessoa escolher um, continua aparecendo na Início.
- **Família de tema só claro:** `ThemeFamily.lightOnly`, e `familyOf` devolve `light` para ela.
- **Testes** (`themes.test.ts`): fundo de uma cor só, contraste AA (texto, marca, item ativo, botão primário) e modo único de cada um.
- **Início:**
  - "Mostrar tudo" das prateleiras passou a `appearance="subtle"`, sem fundo em repouso, como no app Xbox.
  - "Todos os jogos" e "Adicionar ROMs" passaram a `outline`.

## 2026-10-11 — Anel de foco do 1º card das prateleiras

- O anel do card vai 9 epx para fora: 6 de afastamento mais 3 de traço.
- A folga lateral da prateleira (`SHELF_PAD`) era 8, e o `overflow-x: clip` cortava 1 px do traço à esquerda do 1º card. O mesmo valia para a direita do último.
- Medido numa captura com o card focado: 2 px à esquerda contra 3 nos outros lados.
- Com `SHELF_PAD` = 12 o traço fica inteiro. A posição dos cards não muda, porque a margem negativa do `.wrap` acompanha a constante.

## 2026-10-11 — Topbar alinhada ao conteúdo

- O botão de voltar e o relógio agora seguem as margens do conteúdo (`SAFE_X`, 47 epx dos dois lados). Antes a topbar era mais larga, como no app Xbox: 17 à esquerda e 13 à direita.
- Medido com os dados de teste: o voltar começa em x = 115, a borda esquerda do destaque e dos cards. O texto do relógio termina em x = 1319 a 1366 px de largura e em 1873 a 1920 px, a borda direita do destaque. A busca continua centralizada.

## 2026-10-11 — Configurações com a mesma altura com ou sem controle

- Com controle conectado, a página das Configurações encolhia 56 px para a barra de dicas (A/B…) não cobrir o pé dos cards.
- Agora a altura é sempre a mesma, e a barra flutua por cima do canto inferior direito do card, como no app Xbox. Foi o pedido do usuário, entre as duas opções oferecidas.

## 2026-10-11 — Botões da Início no estilo dos filtros do app Xbox

- "Todos os jogos" e "Adicionar ROMs" viraram pílulas como os filtros da biblioteca do app Xbox (`useBrowseStyles.pillBtn`). Medido num print a 3840×2160: 32 epx de altura, texto regular, preenchimento #3E434B sobre a página #1A1B1E e borda de 1 epx #6B7584.
- As cores saem do tema ativo, misturando o fundo da página (`colorNeutralBackground1`) com a cor do texto: 14% no preenchimento e 32% na borda, mais forte no hover e mais fraco ao pressionar. No escuro a pílula fica um cinza mais claro que o fundo; no claro (Simple Vibes), um cinza mais escuro.
- Ajuste no mesmo dia, a pedido do usuário: o preenchimento das pílulas passou a ser o dos outros botões do tema (`colorNeutralBackground2`, como o voltar, a tela cheia e os filtros da biblioteca). A borda continua derivada do tema.

## 2026-10-11 — Serene: branco como destaque e superfícies mais separadas

- **Destaque branco:** como no modo XBOX do app Xbox (print do usuário, 3840×2160), ficam brancos a aba selecionada, o anel de foco, o switch e o rádio marcados e o botão primário. Os tons 70–160 da rampa são brancos ou quase, e os 10–50 cinzas escuros. É o mapeamento do `createDarkTheme`: `colorBrandBackground` = 70, foreground e traço de marca = 100.
  - Ajustes à mão: o texto sobre o branco é escuro (`colorNeutralForegroundOnBrand` #111316, como o chip "Instalado" do Xbox, preto sobre #E9E9E9). O pressionado do botão primário, que seria o tom 40, escuro, vira cinza claro.
  - O item ativo do rail é cinza claro (#62666C) com ícone branco, como no Xbox (#67696C).
- **Superfícies:**
  - Cards, rail e botões estavam quase da cor da página: #1A1F25 sobre #15191E, cerca de 1,06:1. Agora seguem as proporções medidas no Xbox (página #1A1B1E, superfícies #25282C): página #1A1C20 e superfícies #262A2F, cerca de 1,2:1.
  - Fontes da Fluent 2: › Color, "Use lighter neutrals on surfaces to highlight areas of primary focus"; › Elevation, "Windows uses strokes instead of key shadows". As bordas dos controles subiram de 12% para 20% de branco, perto da borda dos filtros do Xbox.
  - O card das Configurações, que tinha a cor da página e só se separava pela sombra, sobe um degrau (#212429). Linhas e campos sobem mais um cada (nova opção `lift` em `make()`).
- **Testes:** `themes.test.ts` confere o destaque branco, o contraste do texto sobre o botão pressionado e a diferença mínima entre página, card, linha e campo.
- **Ajuste no mesmo dia (print do Perfil no Serene):**
  - O card das Configurações ainda ficava perto da página (#212429 sobre #1A1C20, 1,08:1). Agora usa a cor das superfícies (#262A2F, 1,18:1, a distância página → superfície do Xbox), e linhas e campos sobem mais um degrau de 1,18:1 cada.
  - O texto secundário foi para #A9B0B9, que passa AA também sobre os campos.
  - O card das Configurações ganhou um traço de 1 px (`colorNeutralStroke2`) em todos os temas. No escuro, o `shadow4` quase some sobre fundo escuro, e "Windows uses strokes instead of key shadows" (Fluent 2 › Elevation).
  - Obs.: os prints anteriores do usuário ainda mostravam o Serene antigo (#15191E, botão azul): a janela do `tauri dev` precisa ser recarregada (Ctrl+R) para ler o `themes.ts` novo.

## 2026-10-11 — Botão "Mostrar tudo" das prateleiras: espaço e foco

- Medido no print do usuário (app Xbox, "Jogar com mouse e teclado", 3840×2160): caixa de 24×24 epx, a 18 epx do fim do título, e fundo #4E535B sobre a página #1A1B1E no hover/foco.
- O ReEmu estava com 32 px e a 6 px do título. Agora tem 24 px, ícone de 20 e 18 px de distância (conferido: título termina em 303 e o botão começa em 321).
- No foco (teclado ou controle), o fundo acende como no hover. A cor é o fundo da página misturado a 22% com a cor do texto do tema, perto do #4E535B do Xbox no escuro.

## 2026-10-11 — Último card das prateleiras ("ver todos" 2×2) destacado do fundo

- O card 2×2 do fim de cada prateleira tinha fundo `colorNeutralBackground1`, a cor da própria página, e sumia, sobretudo nos temas de fundo liso.
- Agora usa o mesmo fundo dos cards de jogo ao lado (`Background4` → `Background3`), e as células sem capa ficam em `Background2`.
- Conferido em capturas nos temas Serene, Simple Vibes e Neon Circuit. Uma 1ª tentativa, misturando o fundo com a cor do texto, deixava o card cinza-escuro no tema claro, destoando dos cards claros ao lado.

## 2026-10-11 — "Adicionados recentemente" dentro de um card na Início

- Como "Transmita seu próprio jogo" no app Xbox. Medido no print do usuário (3840×2160, 3,07 px por epx):
  - o card passa 32 epx dos cards de jogo para cada lado, e o conteúdo continua alinhado com o resto da página;
  - 33 epx embaixo, o "T" do título a 18 epx do topo e cantos de 16;
  - o fundo é a página com um leve tom de cor (#1B282E sobre #1A1B1E).
- No ReEmu (`useBrowseStyles.featured`, prop `featured` da `Row` da Início), o fundo é o do tema com 8% da cor de destaque.
- Com 12%, o card do Serene (destaque branco) ficava da cor dos cards de jogo de dentro. Conferido em capturas no Serene, no Neon Circuit e no Simple Vibes.
- Os cantos de 16 fogem do raio único de 4 do app, de propósito: é o raio do card do Xbox, pedido pelo usuário.
- **Ajuste no mesmo dia (pedido do usuário):**
  - O card não passa mais das margens da página: vai de 115 a 1319 a 1366 px, as mesmas bordas do destaque.
  - O conteúdo fica com 32 de padding nos 4 lados. A prateleira mede a própria largura e reajusta quantos cards cabem e o tamanho deles.
  - Medido a 1366, 1051 e 1920 px: 32/32/32/32 em todas, com 5, 4 e 8 cards.
- **Fundo pela escala de elevação:** o card de "Adicionados recentemente" deixou o tom da cor de destaque e passou a usar a mesma superfície, traço e sombra do card das Configurações.
  - Superfície: `reemuSurface1`, um degrau acima da página e acompanhando o tema.
  - Sombra: `shadow4`, que a Fluent 2 indica para cards.
  - Traço: 1 px de `colorNeutralStroke2` ("Windows uses strokes instead of key shadows").
  - Os cards de jogo de dentro ficam mais um degrau acima. Conferido em capturas no Serene, no Neon Circuit, no Simple Vibes e no Alva claro.
- Borda tirada a pedido do usuário. Depois ganhou um degradê leve na diagonal: o canto de cima à esquerda puxa 10% para a cor de destaque do tema e some até 60% do card. Conferido no Neon Circuit (esverdeado), no Serene e no Alva claro (azulado).
- Degradê refeito a pedido do usuário: agora vai da cor do sidebar (o rail, `colorNeutralBackground2`) com 14% da cor de destaque, no canto de cima à esquerda, ao tom do rail puro aos 60%. O fundo do card passa a ser o tom do rail. Conferido no Neon Circuit (verde-escuro do rail, esverdeado no canto), no Simple Vibes (branco do rail) e no Serene.

## 2026-10-11 — Cor de destaque dos ícones e indicadores (claro e escuro)

- **Problema:** no escuro, o `createDarkTheme` do Fluent pinta switch, rádio, checkbox, traço de foco e de item selecionado com o tom 100 da rampa, e o texto de marca com o 100 ou o 90 (`@fluentui/tokens`, `alias/darkColor`). Em várias rampas esses tons ficam desbotados, longe da cor do tema.
  - O favorito usava `reemuBrandText` (tom 90 no escuro, 40, quase preto, no claro), e a aba ativa tinha o indicador sempre branco.
- **Correção:** token `reemuBrandAccent` para ícones e indicadores.
  - É o tom primário (80, o mesmo do `reemuBrandSolid` e do botão primário no claro) sempre que ele tem 3:1 com a página e as superfícies (WCAG 2.2, 1.4.11 "Non-text Contrast").
  - Senão, é o tom mais próximo que tenha: mais claro no escuro, mais escuro no claro (`pickAccent`).
  - Os tokens de indicador do Fluent (`colorCompoundBrand*`, `colorBrandStroke1`) apontam para ele.
  - O texto de marca continua com o tom AA (4,5:1).
- **Usam o destaque:** favorito na página do jogo, indicador da aba ativa, ícones do hub de Configurações, notificação não lida, switch, rádio, checkbox, foco e borda de item selecionado.
  - O coração sobre a capa dos cards usa o tom 80 puro, porque fica sempre sobre fundo escuro.
- **Resultado por tema:** 13 dos 15 usam o primário exato.
  - Ajustados: Green Modern claro (#52B72A → #3A7920, o verde não tinha 3:1 sobre o cinza claro) e Purple Mistique escuro (#5B4FCF → #7E74DC).
  - Teste em `themes.test.ts`: 3:1 em todos os temas e indicadores do Fluent iguais ao destaque.

## 2026-10-11 — Card de jogo: sem sombra; brilho na cor do tema no hover/foco (teste)

- Pedido do usuário como teste: tirar a sombra dos cards de jogo e, no hover/foco, mostrar um brilho leve na cor primária do tema, "como no menu do Xbox Series X".
- **Referência oficial:** "Reveal Focus" da Microsoft para Xbox/10-foot (<https://learn.microsoft.com/windows/uwp/ui-input/reveal-focus>): "an animated glow around the element's border", com borda principal de 2 px e o brilho por fora, na cor `SystemAccentColor` por padrão.
  - A busca não achou documentação específica do destaque do dashboard do Series X além do sistema de cores de destaque.
- **No ReEmu:**
  - Em repouso, `boxShadow: none` (o `<Card>` do Fluent punha `shadow4`).
  - No hover e no foco: `0 0 18px 2px` do `reemuBrandAccent` a 55%, junto do anel de foco que já existia (`useCardStyles.card`). Sem a animação de pulso.
  - Também vale para o card 2×2 do fim das prateleiras. Conferido em capturas no Neon Circuit, no Crimson Retro e no Simple Vibes.
- **Para voltar ao estado anterior:** `git revert` deste commit.

## 2026-10-11 — Cards de tema: anel de foco padrão e X do controle para claro/escuro

- **Anel:** os cards de tema em Configurações › Aparência usavam o anel do `<Card>` do Fluent (um `::after` com borda). Agora usam o anel padrão do app: 3 px na cor de destaque, afastado 4 px. Num card selecionável, o foco fica no checkbox escondido do Fluent (`.fui-Card__checkbox`), então o anel vai no card por `:has(> .fui-Card__checkbox:focus)`.
- **X do controle:**
  - Novo `NavPulse::Action`, botão West do gilrs, índice 3 em `gilrs_button_index`, emitido como `menu-nav` = `action`.
  - `useMenuNav` dispara o evento `reemu-action` no elemento focado, e ele borbulha. O card de tema escuta e troca claro/escuro (só nos temas que têm os dois modos).
  - A barra de dicas mostra "X Claro/escuro" nessa tela (pt-BR, en, es).
- **Conferido no navegador headless:** foco no card, anel 3 px a 4 px na cor do tema, e o evento do X liga e desliga o Switch "Claro". `cargo clippy -D warnings`, `cargo fmt --check` e os testes do `input-desktop` (23) passaram.
- **Não testado com controle físico.**

## 2026-10-11 — Tema Dream Sky (menu do Dreamcast)

- **Pesquisa:**
  - O menu do Dreamcast tem "a blue background that looks like the sky", com Play/File/Music/Settings (GameFAQs, top 10 boot menus).
  - O logo é a espiral laranja nos consoles americanos e azul nos PAL, por marca registrada (AVID wiki; GameSpot).
  - Não há códigos de cor oficiais publicados: as cores abaixo são escolhidas a partir dessas descrições, não amostradas de material oficial.
- **Tema "Dream Sky"** (sem a marca no nome, como os outros), escuro e claro:
  - Marca no laranja da espiral (matiz 26, na curva do "Personalizado").
  - Brilhos do fundo: céu azul, azul-claro de nuvem, azul fundo e laranja da espiral.
  - Escuro: céu noturno azul-marinho. Claro: céu claro com superfícies brancas.
- **Testes:** contraste AA de texto e marca nos dois modos. O destaque de ícones (`pickAccent`) passa 3:1 no teste geral.
- O "Personalizado" continua o último da lista de temas.

## 2026-10-11 — Release v0.1.7

- **GPU (Windows):**
  - Os cores OpenGL desenham direto nas imagens Vulkan do app, sem cópia (B1–B6: anel compartilhado, semáforos, validação de sincronização limpa). Medido a 1920×1440: 2,14 ms por quadro no app, antes 5,12.
  - Os cores Vulkan (flycast, Beetle PSX HW, mupen64plus/ParaLLEl, PPSSPP) rodam no processo filho com device próprio e anel compartilhado, como padrão. Isso tira do app o vazamento de TLS desses cores (C3a–C3c).
- **Vídeo:**
  - Saída HDR (scRGB) na janela do jogo, com branco SDR e pico lidos do monitor e realce de brilhos.
  - Shader AMD FidelityFX CAS embutido.
- **Interface:**
  - Movimento e elevação pelo Fluent 2 (troca de tela só com fade, tokens de duração e curva).
  - Tamanhos medidos no app Xbox: chevron "Mostrar tudo", setas do destaque, pílulas "Todos os jogos" / "Adicionar ROMs", topbar alinhada ao conteúdo.
  - "Adicionados recentemente" vem primeiro, num card com degradê na cor do tema.
  - Brilho na cor do tema no hover/foco dos cards de jogo.
  - Anel de foco inteiro no 1º card das prateleiras.
  - Dica do "Remover" que abre sozinha.
- **Temas:**
  - Novos: Simple Vibes (claro), Serene (escuro, destaque branco) e Dream Sky (menu do Dreamcast, escuro e claro).
  - Ícones e indicadores na cor primária do tema com 3:1 garantido (`reemuBrandAccent`), nos modos claro e escuro.
  - Superfícies mais separadas do fundo.
  - Aparência: aba "Temas" em até 4 colunas, anel de foco padrão e X do controle para claro/escuro.
- **Controle:** botão X chega à interface (`menu-nav` "action"). As Configurações têm a mesma altura com ou sem controle.
- **Linux:** release no Ubuntu 22.04 (glibc 2.35).

## 2026-10-12 — Anel de foco dos cards de jogo no estilo do dashboard do Xbox (teste)

- **Medido em prints do usuário** (Configurações do Xbox, 1926×1080, card "Enable 4k UHD resolution"), de fora para dentro:
  - brilho de ~10 px na cor de destaque;
  - borda de 3 px num verde mais claro (#4E9148) que o verde Xbox;
  - faixa escura de ~4 px (#1C3414) colada no card;
  - o card focado clareia (#303030 → #454545).
  - No menu-guia, o botão "Store" segue o mesmo padrão. São as três camadas do Reveal Focus da Microsoft: borda principal, secundária escura e brilho.
- **No ReEmu** (`useCardStyles.card`):
  - `box-shadow` em camadas, que segue o raio do card, no lugar do `outline` global: 3 px do fundo do tema escurecido, borda até 5 px no destaque com 25% de branco e brilho `0 0 8px 4px` do destaque a 45%.
  - Véu branco de 8% sobre a arte do card focado (`[data-art]::after`). Vale no hover e no foco.
  - Cabe na folga da prateleira (`SHELF_PAD` = 12).
- **Substitui** o brilho largo do teste anterior (`4961fe8`). Para voltar a ele: `git revert` deste commit.

## 2026-10-12 — Gaveta de informações do jogo com o degradê do menu-guia do Xbox

- **Referência:** print do menu-guia do Xbox enviado pelo usuário: cinza escuro até ~1/3 da altura (abaixo de "My games & apps"), depois desce para a cor de destaque, verde, com o texto branco por cima.
- **No ReEmu** (`useDetailStyles.infoDrawer`): o fundo da gaveta (`Background1`) até 35% da altura e, no pé, o mesmo fundo com 25% de `reemuBrandAccent`.
- **Por que 25%:** é o máximo em que o texto principal e o secundário seguem AA (4,5:1) em todos os temas. O mais apertado é o Serene, com 4,9:1 no secundário. Com 35–40%, Serene e os temas claros caem abaixo de 4,5. O Xbox usa um verde mais forte embaixo.
- Conferido em capturas no Neon Circuit, no Serene e no Alva claro.
- **Ajuste (pedido do usuário):** a faixa entre o card e o anel ficou transparente.
  - O anel virou `outline` de 2 px, afastado 3 px, num tom mais claro do destaque. Ele acompanha o raio do card no Chromium/WebView2 e no WebKit atual.
  - O brilho passou para um `::before` do tamanho da borda externa do anel, para o `box-shadow` não pintar o vão.
  - Conferido no Neon Circuit e no Simple Vibes.

## 2026-10-12 — Brilho do foco comparado com o Xbox (e o corte que o escondia)

- **Comparação medida,** com o ReEmu capturado na escala do print do Xbox (1080p sobre a tela de 768: ×1,406). Tile do Starfield na tela inicial do Xbox, 1920×1080, de fora para dentro:
  - brilho de ~13 px (G +5 → +35 sobre o fundo);
  - borda de 4 px (#40924A);
  - vão de ~4–5 px levemente esverdeado pelo brilho;
  - o card.
- **Achado:** o brilho dos testes anteriores nunca aparecia. O `<Card>` do Fluent põe `overflow: hidden` na raiz e cortava o `::before`, que fica fora da caixa. Agora o card fica com `overflow: visible`; quem recorta a arte é o `.art`.
- **Calibrado para o perfil do Xbox:**
  - `0 0 12px` do destaque a 45%, sem spread, some em ~13 px como no Xbox;
  - a folga da prateleira (`SHELF_PAD`) e o padding vertical subiram para 16, para o brilho não ser cortado no 1º/último card. A posição dos cards não muda.
- **Diferenças que ficam:**
  - a cor do anel é a do tema (pedido do usuário: o padrão do app);
  - o vão é transparente (pedido do usuário; no Xbox o brilho tinge o vão);
  - o tile do Xbox focado cresce e mostra o nome numa faixa, o do ReEmu não.

## 2026-10-12 — O foco do card de jogo vira o foco padrão do app

- **Pedido do usuário:** o mesmo efeito do card de jogo em todo o app. Constantes em `styles/xbox.ts`:
  - `FOCUS_OFFSET` foi de 4 para 3;
  - novo `FOCUS_GLOW`: `0 0 12px` do `colorBrandStroke1` a 45%.
- **Aplicado em:** regra global `.app a:focus, [tabindex]:focus` (rail, cards do hub, links), abas (`.fui-Tab` global e `useTabStyles`: antes 2 px a 5 px), botões do Fluent em foco de teclado, logo da rail, botões da página de jogo e da pausa e cards de tema da Aparência. O anel é sempre 3 px na cor de destaque, afastado 3 px, com o brilho.
- **Fora do card de jogo,** o brilho sai da borda do elemento e tinge de leve o vão até o anel, como no Xbox. Nos outros elementos não há um pseudo-elemento livre: o Fluent usa `::before`/`::after` em botões, abas e cards. No card de jogo o vão continua transparente, com o brilho no `::before`.
- **Conferido** em capturas (rail e aba focadas). Testes do frontend (99) e `ui-smoke` passaram.

## 2026-10-12 — Anel nos botões focados pelo controle

- **Problema:** o `<Button>` do Fluent só desenha foco quando ele vem do teclado (`data-fui-focus-visible`). O `moveFocus` do controle e das setas chama `.focus()`, que não conta, e os botões focados pelo controle (ex.: "Plataforma" na Biblioteca) ficavam sem anel.
- **Correção:**
  - `moveFocus` marca o `<html>` com `data-nav-focus`, e o primeiro `pointerdown` (mouse/toque) tira a marca.
  - Com a marca, o `.app` (`useShellStyles`) mostra o anel padrão em `button:focus`: 3 px na cor de destaque, a 3 px, com o brilho. O mouse continua sem deixar anel nos botões clicados.
- **Conferido no navegador headless:** setas ativam a marca, o botão focado mostra `solid 3px` a 3 px, e o clique desliga a marca.

## 2026-10-13 — Foco padrão em todo componente focável

- **Pedido do usuário,** depois de aprovar o efeito: o mesmo foco (anel de 3 px na cor de destaque, a 3 px, com brilho curto) em todo componente que recebe foco.
- **Varredura** (navegador headless: foca cada elemento focável de 16 telas no modo de controle e lê o anel). Faltavam:
  - campos de texto e busca, `Select`;
  - switch, rádio, slider;
  - cards selecionáveis de shader;
  - botões da rail ("Encerrar", sino);
  - os portais do Fluent (menus, diálogos, gavetas), que ficam fora do `.app` e não pegavam as regras do Griffel.
- **CSS global** (`index.css`, seção "foco"), que vale também nos portais, porque os tokens são variáveis CSS do `FluentProvider` e dos nós de portal:
  1. **Teclado:** o anel do próprio Fluent (`::after` sob `[data-fui-focus-visible]`/`[data-fui-focus-within]`, `createFocusOutlineStyle` do `@fluentui/react-tabster`) é restilizado para 3 px a 3 px com o brilho. Botões do Fluent no teclado (`.fui-Button[data-fui-focus-visible]`) também.
  2. **Controle/setas** (`html[data-nav-focus]`): anel no elemento focado ou, quando o foco cai num `<input>` escondido, no componente visível (switch, rádio, checkbox, slider, card selecionável).
  3. **Campos:** anel em volta do campo inteiro quando o foco é visível. A barra de baixo do Fluent continua.
- **Ajustes:**
  - switch/rádio/checkbox ganham o raio padrão;
  - o switch encolhe para o conteúdo no foco, porque esticava na linha do `<Field>`;
  - itens de menu/lista (`menuitem`, `option`, `treeitem`) usam o anel por dentro (−3 px), senão o `overflow` do popover cortava.
- **Exceções que continuam com o anel próprio:** cards de jogo (vão transparente) e cards de tema.
- Os campos de texto, que antes ficavam de fora a pedido do usuário, agora entram, pelo pedido novo de "todos os componentes".
- **Resultado:** a varredura não acha nenhum elemento sem o anel. No teclado (Tab) também conferido. 99 testes e `ui-smoke` (12/12) passaram.
- **Diálogos (ajuste do mesmo dia, print do diálogo "Encerrar"):** o anel das opções, que ocupam a largura toda, era cortado nas laterais pelo `overflow-y: auto` do `DialogContent`. O Fluent já reserva 2 px de respiro com margem negativa para o anel dele (`useDialogContentStyles`). O ReEmu usa o mesmo truque com 12 px, em todos os diálogos e sem mover o conteúdo. Conferido em captura.

## 2026-10-13 — Abas alinhadas com o conteúdo, como nas Configurações do Windows

- **Comparado** com o print das Configurações do Windows 11 (Personalização › Tela de fundo): título da seção, rótulos e controles começam todos no mesmo x (393).
- **No ReEmu,** o texto da 1ª aba ficava 15 px para dentro do conteúdo, por causa dos 13 px de padding da aba e dos 2 px do conteúdo do Fluent. Medido: texto em 155 com a grade em 140 (Aparência, Sistema) e texto em 130 com os cards em 115 (Biblioteca, página do jogo).
- **Correção:** `useTabStyles.tabs` com `marginLeft: -15px`. O texto agora coincide com o conteúdo em todas as telas com abas. O fundo do hover e o anel de foco da 1ª aba usam a margem.

## 2026-10-13 — Caminho das Configurações com o `Breadcrumb` do Fluent 2

- O caminho "Configurações › Vídeo › Molduras" era montado à mão (links + `Title2` + chevrons). Agora usa `Breadcrumb` / `BreadcrumbItem` / `BreadcrumbButton` / `BreadcrumbDivider` do Fluent.
- Segue a página de uso do Fluent 2 (fluent2.microsoft.design/components/web/react/core/breadcrumb/usage): `nav` com `aria-label`, lista ordenada, divisores fora do foco e da leitura, `aria-current="page"` no último item.
- **Tamanho:** o maior do Fluent é 16 px. O texto vai em `fontSizeHero700` (28 px, semibold), como o título-caminho das Configurações do Windows 11. Níveis de cima em `Foreground3`, que vai para `Foreground1` no hover; o atual em `Foreground1`.
- **Alinhamento,** comparado com o print do Windows Update, em que o caminho começa na mesma coluna do conteúdo: o botão tem 8 px de padding, então a lista volta 8 px. O texto "Configurações" fica em x = 116, na borda do card (115).
- Foco: varredura sem falhas (anel padrão). `ui-smoke` 12/12.

## 2026-10-13 — Revisão dos componentes: o que não usava o Fluent 2

- **Levantamento:** o app já usava o Fluent em quase tudo: Button, Field/Input, TabList, Card, Dialog, Menu, MessageBar, toasts, Accordion, Skeleton, Avatar, ColorPicker, Breadcrumb e outros. Elementos HTML soltos eram poucos.
- **Trocados pelo componente do Fluent:**
  1. **Carrossel da Início:** `Carousel` (`@fluentui/react-carousel`, no `react-components` 9.74), com `motion="fade"`, `layout="overlay-expanded"` (setas nas laterais, pontos embaixo), `autoplayInterval` de 7 s e o botão de pausar.
     - O Fluent 2 pede: "the user must always have the option of pausing the auto-play feature"; o antigo só pausava com o mouse em cima.
     - Anúncio do slide para leitor de tela (`announcement`, "Destaque N de M").
     - Os slides inativos ficam `inert`.
     - Visual mantido: altura, véu, texto branco, setas de 40 px.
     - O texto subiu para ficar acima da linha de controles. O anel do slide ativo vai por dentro, porque o carrossel corta o que passa da borda.
  2. **"Detalhes técnicos" no erro do jogo:** `Accordion` no lugar de `<details>`/`<summary>`.
  3. **Avatar da rail:** `Button` (transparente) no lugar de `<button>`.
  4. **Notas de versão (janela de atualização):** `List`/`ListItem` no lugar de `<ul>`/`<li>`, com os marcadores mantidos por CSS.
- **Mantidos próprios** (o Fluent não tem equivalente que sirva):
  - a rail estilo Xbox: o `Nav` do Fluent é gaveta com texto, sem modo só de ícones;
  - a prateleira (`Shelf`), sobre `Card`;
  - os cards de navegação das Configurações, que são links e o `Card` não vira link;
  - dicas do controle, relógio, splash, fundo animado, avatares prontos (exibidos dentro do `Avatar`), estados vazios e `<kbd>` nos atalhos.
- **Não conferidos na tela:** o "Detalhes técnicos" (o erro de core não sai com os mocks) e as notas de versão. Ficam pela checagem de tipos e pelo DOM do Fluent (`List` → `ul`, `ListItem` → `li`).
- **Ajuste (pedido do usuário):** o carrossel ficou sem o botão de pausar/retomar e avança sozinho.
  - O avanço liga por `enableAutoplay` do contexto do `Carousel` (`useCarouselContext_unstable`), o mesmo que o botão chama. O Fluent continua pausando com o mouse ou o foco em cima.
  - Fica registrado que o Fluent 2 recomenda o controle de pausa ("the user must always have the option of pausing the auto-play feature").
  - Conferido: slide 0 → 1 em 8 s → 2 em 15 s. O texto voltou para `bottom: 24px`.
- **Ajuste (pedido do usuário: nomes grandes encostavam nos controles):**
  - Os pontos do carrossel foram para o canto de baixo à direita, a 24 px da borda, como o texto à esquerda (o Fluent centraliza). O texto continua embaixo à esquerda, como no Xbox.
  - O título vai a no máximo 2 linhas com "…", porque um nome muito comprido subia até a seta da esquerda. O nome inteiro segue no texto do botão para o leitor de tela.
  - Conferido com um título de 2+ linhas: o texto termina em x = 885 e os pontos começam em 1151.

## 2026-10-13 — Cards que se separam da página em todos os temas

- **Print do usuário (Simple Vibes, Biblioteca):** os cards de jogo sem capa quase não se viam.
- **Medido em todos os temas** (contraste com a página): `Background3`/`Background4`, o degradê dos cards, ficavam a 1,04–1,11:1 nos claros e a 1,10–1,20:1 nos escuros de console. O card sem capa ainda terminava o degradê na própria cor da página.
- **Tokens novos** `reemuCardTop`/`reemuCardBottom`/`reemuCardStroke` (`cardSurface` em `themes.ts`), calculados a partir da página de cada tema:
  - **Escuro:** página clareada pela cor do texto, 14% no topo e 8% na base (~1,4 e ~1,2:1). Fluent 2 › Color, "Use lighter neutrals on surfaces".
  - **Claro:** a superfície branca do tema (`Background2`), indo 35% para a página na base, com traço de 1 px a 12% de preto. Fluent 2 › Elevation, "Windows uses strokes instead of key shadows", como os cards das Configurações do Windows.
  - **Alto contraste:** preto com traço branco.
- **Usados em:** arte do card de jogo (por trás da capa), card sem capa e card 2×2. As células do 2×2 passam a ter a cor da página, o que dá contraste com o card nos dois modos.
- **Teste novo:** escuro com topo ≥ 1,3:1 e base ≥ 1,15:1; claro com topo ≥ 1,08:1 e traço visível, em todos os temas.
- Conferido em captura no Simple Vibes, no Blue Modern e no Green Modern claro.

## 2026-10-13 — Fonte do Windows 11 e o texto serrilhado

- **Serrilhado:** no PC do usuário a opção do Windows "Suavizar bordas das fontes de tela" está desligada (`HKCU\Control Panel\Desktop\FontSmoothing = 0`, `SPI_GETFONTSMOOTHING = 0`).
  - O Chromium, e portanto o WebView2, segue essa opção e desenha o texto sem antialiasing: 0 tons intermediários na borda das letras, medido no app e no Chrome headless.
  - As Configurações do Windows (WinUI) suavizam por conta própria, por isso parecem lisas.
  - Não é o CSS do ReEmu: desligar `-webkit-font-smoothing`/`text-rendering` e trocar a fonte não mudou nada. A correção é ligar a opção no Windows.
- **Fonte:**
  - O Fluent usa "Segoe UI" (a estática do Windows 10). O Windows 11 usa a Segoe UI Variable (learn.microsoft.com/windows/apps/design/signature-experiences/typography: "When using HTML ... you will need to specify the Segoe UI Variable font in CSS").
  - No Chromium os nomes que casam são "Segoe UI Variable Text" e "Segoe UI Variable Display"; "Segoe UI Variable" sozinho cai na fonte de reserva (medido com `CSS.getPlatformFontsForNode`).
  - Agora `fontFamilyBase` começa com a Text, e os títulos (`Subtitle1` e acima, título de prateleira, caminho das Configurações, título do destaque) usam a Display (`--reemuFontDisplay`), como a rampa do Windows ("Display semibold" do Subtitle de 20 px para cima). A pilha do Fluent continua depois, para o Linux.
- **Tela cheia:** o ícone tinha 16 px. Agora tem 20 px, como o voltar e os outros botões de ícone da topbar (`navIconLg`).

## 2026-10-13 — Selawik como fonte no Linux

- **Problema:** no Linux não há Segoe, e a pilha do Fluent caía na `sans-serif` de cada distro (DejaVu, Noto, Cantarell…). O visual e a quebra das linhas mudavam de distro para distro.
- **Correção:** embutida a **Selawik** (Microsoft, <https://github.com/microsoft/Selawik>, release 1.01, SIL OFL 1.1). É a fonte aberta com as métricas da Segoe UI que a própria página de tipografia do Windows indica para apps fora do Windows.
  - Arquivos: os 5 pesos em `.woff2` (300/350/400/600/700, ~73 KB no total), sem modificação, com `OFL.txt` ao lado.
  - `@font-face` em `index.css`.
  - Pilha (`segoeVariable`): Segoe UI Variable Text/Display → Segoe UI → **Selawik** → resto do Fluent.
  - Créditos em `THIRD_PARTY_NOTICES.md` e em Sistema › Informações e licenças (pt-BR/en/es).
- **Conferido no Chrome:** no Windows a Segoe UI Variable continua vencendo e nenhum arquivo da Selawik é baixado. Com só a Selawik, uma frase com acentos do pt-BR, ç/ã/õ/ñ/¿/«» e travessão sai inteira nela (Regular e Semibold), sem fallback. O build do Vite inclui os `.woff2`.
- **Não testado num Linux de verdade.**

## 2026-10-13 — Elevação como no Fluent e no modo XBOX

- **Comparado** com prints do app Xbox (Biblioteca e menu suspenso "Plataforma"):
  - página #1A1B1E;
  - UMA superfície um degrau acima, #25282C (~1,2:1), para cards, rail, botão voltar, busca e o próprio menu suspenso, sem borda nem sombra;
  - o item selecionado clareia mais um degrau (#4E535B).
- **No ReEmu o problema era de semântica de token.** No Fluent o `colorNeutralBackground1` é a superfície mais à frente: branco no claro, grey[16] no escuro, e os números maiores vão para o fundo. Menus, Popover, Dialog, Input, Button secondary e Tooltip pintam o fundo com ele. Os temas do ReEmu tinham o `Background1` como PÁGINA, então o painel de notificações e os menus saíam da cor da página (print: popover #DCDAE1 com a página #DADBE6 e os cards #E5E5EB).
- **Correção** (`surfaceTokens` em `themes.ts`):
  - O `Background1` que o tema define vira o token `reemuPage`.
  - O `Background1` do Fluent passa a ser a superfície: o `Background2` do tema quando já fica ≥ 1,15:1 da página (claro: ≥ 1,08:1 e mais claro); senão, a página clareada pela cor do texto (escuro) ou puxada para o branco (claro).
  - Hover/pressionado/selecionado calculados a partir dela.
  - Os `Background2`–`4` dos temas não mudam.
  - Os usos que eram "página" passam para `var(--reemuPage)`: fundo animado, células do 2×2, selo do favorito, botão "Mostrar tudo", bordas das pílulas, fundo da tela de jogo.
- **Teste novo:** em todos os temas, superfície mais clara e ≥ 1,08:1 da página, com texto AA sobre ela.
- Conferido em captura: popover de notificações e diálogo "Encerrar" no Purple Mistique claro e no Neon Circuit. 131 testes e `ui-smoke` (12/12) passaram.
- Antes disso, a pedido do usuário: cards sem borda (o Xbox destaca só pela cor; o alto contraste mantém) e cards do hub de Configurações sem sombra.
- **Revisão da escada em todos os temas (mesmo dia):** os `Background2`–`4` dos temas não seguiam uma ordem. Nos escuros de console, o `2` (cards, rail, botões) ficava abaixo da superfície; nos claros, o `4` era mais escuro que a página.
  - Agora `surfaceTokens` gera a escada inteira: `Background1` = `Background2` = a superfície (uma só, como o #25282C do Xbox), e `3`/`4` são os degraus de realce.
    - **Escuro:** cada degrau clareia pela cor do texto, como os filtros #3E434B e o selecionado #4E535B do Xbox.
    - **Claro:** a superfície é branca e os realces escurecem, com ≥ 1,1:1 garantido.
    - Hover/pressionado/selecionado derivados de cada degrau.
  - Camadas do card das Configurações (`liftTokens`): o card é a própria superfície; linhas e campos clareiam no escuro e descem para a página no claro.
  - O card geral das Configurações ficou **sem borda e sem sombra**, a pedido do usuário. Separa-se só pela cor.
  - **Teste novo** em todos os temas: ordem página → superfície → realces, contraste mínimo entre os degraus e texto AA em todos.
  - Conferido em captura no Blue Modern, no Neon Circuit, no Simple Vibes e no Alva claro. 147 testes e `ui-smoke` (12/12) passaram.

## 2026-10-13 — Teclado na tela para a busca com o controle

- **Antes:** o Y do controle abria a busca, mas só dava para digitar com teclado físico.
- **Agora** (`components/OnScreenKeyboard.tsx`): o Y abre a busca já com o teclado na tela, no estilo do teclado do Xbox.
  - Grade QWERTY com números, ç e acentos do português (á à ã â é ê í ó õ ú), - : ', e uma linha de ações: Maiúsculas, Espaço, Apagar, Concluir e Fechar.
  - Teclas em `Button` do Fluent, na escada de elevação do tema, sem borda nem sombra.
  - A tecla em foco recebe o foco do DOM, com o anel padrão.
- **Controle:**
  - direcional anda na grade;
  - A digita;
  - B apaga, e com o campo vazio fecha;
  - X dá espaço, Y alterna maiúsculas, ☰ conclui.
  - Enquanto o teclado está aberto, ele recebe os pulsos antes da navegação normal (`useSearchStore.keyboardNav`, chamado no `useMenuNav`).
  - Ao fechar, o foco vai para o 1º resultado (ou para a busca).
  - A biblioteca filtra enquanto se digita, pela mesma busca do teclado físico. A barra de dicas fica escondida e o painel mostra as próprias dicas.
- **Por que próprio:** o Fluent não tem componente de teclado na tela. O teclado virtual do Windows (TabTip) é feito para toque, não abre com o controle e não existe no Linux.
- **Achado no teste:** com Maiúsculas, o array de teclas novo a cada render recriava o handler do controle, que se re-registrava na store e re-renderizava sem parar ("Maximum update depth"). As linhas maiúsculas agora são constantes.
- **Conferido no navegador** simulando os pulsos do controle (evento `menu-nav`): digitar "mario", alternar maiúsculas, apagar, fechar com ☰ e com B no campo vazio, e o foco voltando ao 1º card. Captura no Neon Circuit e no Simple Vibes. Textos em pt-BR/en/es. Não testado com controle físico.
- **Ajuste (print do usuário):**
  - O painel do teclado ganhou a sombra `shadow28`, a que o Fluent 2 › Elevation indica para "bottom sheets", porque ele flutua sobre a página.
  - O anel de foco das teclas era cortado pelas vizinhas: o anel vai 6 px para fora e o vão era de 4 px. O vão subiu para 8 px (`spacingHorizontalS`), e a tecla em foco fica por cima (`z-index`). Conferido em captura ampliada no Alva claro.

## 2026-10-13 — Foco nas abas

- **Problema** (print do usuário): com foco de teclado/controle, a aba ganhava um anel duplo e grosso e perdia o traço de aba selecionada.
  - Causa: a regra global de foco (`index.css`, regra 1) restiliza o `::after` dos elementos com `[data-fui-focus-visible]` como anel.
  - Na `Tab` do Fluent, o `::after` é o traço de selecionada, então virava um segundo anel por cima do anel da aba (`useTabStyles`).
- **Correção:** a regra 1 exclui `.fui-Tab`. A aba fica com o anel padrão (3 px a 3 px, com brilho) e o traço embaixo.
- Conferido com foco de teclado real (seta no `TabList`, que liga o `data-fui-focus-visible`). Os testes anteriores só focavam por `.focus()`, que não liga o atributo, por isso não pegavam o defeito.
- Antes, no mesmo dia: a aba selecionada em foco deixou de ter o fundo cheio na cor do tema; a estrela do estado vazio de Favoritos passou a caber inteira.
- **Foco nas abas como no app Xbox** (prints do usuário, medidos):
  - A aba selecionada e focada fica invertida: fundo branco (#FFFFFF), texto escuro e sem o traço de baixo.
  - A aba focada não selecionada ganha o fundo de realce (#3E434B, um degrau acima da superfície), e o traço continua na selecionada.
  - No ReEmu: selecionada+foco = fundo `colorNeutralForeground1` e texto `reemuPage`, invertido em qualquer tema, sem o traço; foco = `colorNeutralBackground3`. O anel é o padrão do app.
  - Conferido em captura com foco de teclado real nos dois casos.

## 2026-10-14 — Desempenho no Linux, medido com os jogos do Windows

- **Como:** os mesmos jogos da medição do B6 (Windows), 20 s cada com `REEMU_PERF=1`, numa RTX 3060 (driver NVIDIA 595.99.02, kernel 7.0, Wayland). Cores OpenGL pelo `gl_core_real_rom` (processo filho; `REEMU_GL_INTEROP=0` é a cópia pela CPU); cores Vulkan pelo `vk_core_real_rom` (dentro do processo do app). Os dois testes passaram a imprimir o tempo do app por quadro (`process` da chain + leitura do teste), a mesma medida do `drive_interop_session` do Windows.
- **Core** = mediana do `retro_run` + envio ao app nos segundos estáveis (fps no alvo e nenhum quadro acima do orçamento; os outros são o jogo carregando do disco, com `retro_run` de ~100 ms dentro do core).

  | Jogo | Cópia pela CPU (core / app) | Sem cópia, dma_buf (core / app) |
  |---|---|---|
  | mupen64plus_next, Mario Kart 64, 640×480 | 1,04 ms / 1,27 ms | 0,73 ms / 0,70 ms |
  | flycast, Soulcalibur, 640×480 | 1,48 ms / 1,28 ms | 1,24 ms / 0,73 ms |
  | flycast, Soulcalibur, 1920×1440 | 4,07 ms / 5,69 ms | 1,34 ms / 2,53 ms |
  | flycast, Metropolis Street Racer, 640×480 | 4,76 ms / 1,27 ms | 4,58 ms / 0,93 ms |
  | flycast, Metropolis Street Racer, 1920×1440 | 7,82 ms / 5,36 ms | 4,55 ms / 2,48 ms |

  - Todos no ritmo: p99 do intervalo entre quadros igual ao período (16,68 ms; 20,0 ms no Soulcalibur europeu, que passa a 50 Hz depois da abertura e o app acompanha).
  - Em 1920×1440 a cópia custa ~3,3 ms no core (o `glReadPixels` e ~1,35 ms de envio de 10,5 MB) e ~2,9 ms no app — a mesma diferença do Windows (3,2 ms e 3,0 ms).
- **Cores Vulkan (dentro do app):** Beetle PSX HW (40 Winks), mupen64plus_next com ParaLLEl-RDP (Mario Kart 64) e flycast (Soulcalibur), todos com o quadro em imagem Vulkan, a 60 fps (50 no Soulcalibur PAL); o app gasta 0,16–0,20 ms por quadro, porque amostra a imagem do core direto, sem sincronização externa.
- **Não medido:** GPUs AMD e Intel; a apresentação na tela (o pump do app real) e o uso de CPU por jogo.

## 2026-10-16 — Carrossel com o controle; botão "Mostrar tudo"

- **Carrossel** (print do usuário: slide deslocado para o lado e a página rolada para cima, com o destaque cortado embaixo da topbar).
  - O `moveFocus` chamava `.focus()` e `scrollIntoView`, que rolam TODOS os ancestrais, inclusive o `overflow: hidden` do `Carousel` do Fluent.
  - Agora o foco é `focus({ preventScroll: true })`. Dentro do carrossel, quem vai para a tela é o carrossel inteiro (`scrollIntoView` no `.fui-Carousel`); nas prateleiras, o card continua centralizando na horizontal.
  - A área de rolagem ganhou `scroll-padding-top` igual ao topo da página, para a rolagem do foco contar a topbar como coberta. Voltando para o destaque, a página rola até ele aparecer inteiro (medido: de 66 px rolados para 0, topo do carrossel em 116).
- **"Mostrar tudo"** (título das prateleiras): hover e foco passam a ter o mesmo fundo dos outros botões do tema (`colorNeutralBackground2Hover`/`Pressed`), no lugar da mistura própria.

## 2026-10-16 — Aparência e Decorações abrem em cards, como o hub

- **Pedido do usuário:** as opções de Aparência e Decorações em cards com a cara dos cards do menu principal das Configurações, SEM o card geral atrás. O card geral só aparece dentro da opção escolhida.
- `SettingsHubCards` (em `SettingsHome.tsx`): os mesmos cards do hub (ícone, nome e descrição), numa fileira de 180 px. A entrada de uma subcategoria (`HUB_SECTIONS` em `SettingsLayout`) renderiza sem o card geral.
- **Aparência:** as abas Temas e Papel de parede viraram páginas próprias, `/settings/aparencia/temas` e `/settings/aparencia/papel-de-parede`, com o caminho "Configurações › Aparência › Temas".
- **Decorações:** a lista de links (`SettingsLinkList`) foi trocada pelos mesmos cards; o `components/SettingsNav.tsx` ficou sem uso e saiu.
- `ui-smoke` em 2 tamanhos (10/10) e 147 testes passaram.

## 2026-10-16 — Revisão do foco em todos os componentes

- **Varredura** (navegador headless, modo controle) em 20 telas, foco a foco, conferindo o anel padrão: 3 px na cor de destaque, a 3 px, com o brilho de 12 px. Dois desvios:
  1. **Slide do carrossel:** o anel ficava por dentro e sem brilho, porque o carrossel corta o que passa da borda. Agora o anel padrão vai no próprio carrossel (`.fui-Carousel:has(slide em foco)`), que não é cortado, e o botão do slide fica sem anel.
  2. **Busca da BIOS:** estava sem anel, porque a regra que tira o anel da busca da topbar pegava qualquer `SearchBox`. Agora vale só para a busca da topbar (`reemu-topbar-search`).
- Depois disso, a varredura não acha desvio em nenhuma das 20 telas. No teclado (Tab) também conferido.
- **Exceções de propósito:**
  - itens de menu e de lista com o anel por dentro, porque o popover corta;
  - busca da topbar com a linha do Fluent no lugar do anel, a pedido do usuário;
  - cards de jogo com o vão transparente.

## 2026-10-16 — Todo foco igual ao do card de jogo

- **Pedido do usuário:** o foco do menu de Configurações não estava igual ao do card de jogo. Todos os focos iguais a ele.
- **Diferença:** nos outros componentes o brilho era um `box-shadow` no próprio elemento. Ele sai rente à borda e pinta o vão até o anel. No card de jogo, o vão é transparente e o brilho fica por fora do anel (um `::before` com −6 px).
- **Correção** (`index.css`, regra 4):
  - Todo elemento que mostra o anel (teclado, controle, links/`[tabindex]`, abas, switch/rádio/slider, campos, cards selecionáveis e o carrossel) ganha o mesmo `::before` de brilho, e o `box-shadow` rente saiu das regras do Griffel e do CSS.
  - A posição relativa vai em `:where` (especificidade 0), então quem já é `absolute` continua.
  - Enquanto em foco, `overflow: visible`, porque o Button, o Card e a Tab do Fluent cortavam o brilho.
  - O carrossel passou o recorte para o viewport.
  - Os cards do hub de Configurações também clareiam no foco, como o card de jogo, e a grade ganhou 20 px de folga para o brilho.
- **A varredura agora confere também:** brilho por fora, nenhum brilho rente e o elemento sem cortar o `::before`. Passou nas 20 telas. Capturas do card do hub, do botão "Plataforma" e do carrossel. 147 testes e `ui-smoke` 12/12.

## 2026-10-16 — Prévia dos shaders com os avatares do ReEmu

- **Pedido do usuário:** a cena 2D de teste dos shaders deve usar os personagens dos avatares, em pixel art. Depois pediu outra cena com um tema de jogo diferente, que ponha os avatares em contexto.
- **Primeiro, uma cena de plataforma com os avatares;** depois o usuário quis uma cena 2D só, com tema novo. A cena espacial substituiu a de plataforma (que está no histórico do git, commit 54baf8e), e a aba continua "Cena 2D".
- **Cena espacial:** um shoot 'em up de rolagem lateral no estilo Gradius/R-Type.
  - A nave do avatar é o jogador: o sprite foi girado para a direita (`rotate_cw`).
  - Os slimes formam a esquadrilha inimiga, o robô gigante é o chefe atrás de um escudo, e o controle e o joystick são power-ups em cápsulas.
  - Fundo: degradê e nebulosa em dithering, estrelas em 3 camadas, planeta com anel e asteroides.
  - O HUD fica numa faixa embaixo, como nos shmups horizontais.
  - É desenhada em código (`sample_scene_space`, 320×240), sem material de terceiros.
- **Referências do gênero:**
  - CPCWiki "Shoot them Up": HUD numa faixa e parallax em camadas.
  - Fórum do Defold sobre star field parallax: estrelas em várias camadas, com o planeta numa camada própria.
  - Pacotes Space Backgrounds da Ansimuz: camadas separadas para planetas e asteroides.
- **Conferência:** o teste `sample_scene_has_the_expected_size` grava a cena em PPM quando recebe `REEMU_DUMP_SCENE`, e ela foi conferida a olho.

## 2026-10-16 — Cena 2D da prévia a partir da imagem de referência

- **Pedido do usuário:** a cena 2D de teste dos shaders deve partir de uma imagem de referência que ele mandou, uma fase de plataforma ao pôr do sol. Os avatares não precisam aparecer.
- **O que mudou:** a cena espacial com os avatares saiu. A nova `sample_scene` (320×240) redesenha a referência pixel a pixel em código, porque a imagem original não tem grade de pixels exata e o teste de shader precisa de pixels nítidos. Ela tem:
  - céu em degradê com dithering, sol com halo, nuvens e montanhas em duas camadas;
  - a ilha com o castelo, o lago com o reflexo do sol e a margem com pinheiros;
  - a árvore, as plataformas de pedra com grama e tufos, a cachoeira, a água com espuma e a ponte;
  - a placa, os blocos (tijolo e "?"), as moedas, o herói de capa e o inimigo;
  - o HUD em cima: retrato ×03, corações, SCORE, moedas ×12 e STAGE 1-2.
- **Fonte do HUD:** ganhou T, A, G e "-".
- **Novo teste:** confere que todos os sprites são retangulares.
- **Molduras (Configurações › Decorações › Molduras), também a pedido:**
  - Os botões "Importar pasta de bezels…" e "Remover bezels" foram escondidos (`SHOW_BEZEL_PACK_TOOLS`). A importação ficou no backlog (TASKS.md).
  - O tamanho dos packs (100–600 MB por sistema) subiu do rodapé para o texto do topo, junto com as outras informações.

## 2026-10-16 — Cena 2D da prévia é a própria imagem de referência

- **Pedido do usuário:** usar a imagem enviada (fase de plataforma ao pôr do sol, 1536×1024) como a cena 2D de teste dos shaders, no lugar do redesenho em código.
- **Ajuste ao 4:3:** a cena da prévia é 320×240, igual à 3D, e a interface mostra a prévia em 4:3. Para caber sem cortar o HUD nem achatar a imagem:
  - a faixa de terra e água de baixo (64 px) foi repetida duas vezes, levando a imagem a 1536×1152;
  - depois ela foi reduzida 4,8× com filtro box para 320×240.
  - A grade da arte tem uns 320 px de largura, então a redução quase coincide com os pixels dela.
- **Arquivo:** `apps/desktop/src-tauri/assets/shader-preview-2d.png` (RGB, 138 KB). Fica embutido com `include_bytes!` e é decodificado com o crate `png`, que o app já usava.
- **Código:** o desenho procedural da cena 2D saiu de `shader_preview_2d.rs`.

## 2026-10-16 — Prévia de shader quebrava com alguns presets do pacote

- **Sintoma (relato do usuário):** ao escolher alguns presets do pacote, a prévia ficava com o ícone de imagem quebrada, mesmo depois de voltar para "Nenhum".
- **Causa:** erros de validação do WebGPU, ao montar o pipeline ou ao renderizar, iam para o handler de erro não capturado do wgpu, que entra em pânico. No front, a URL de blob anterior era revogada e continuava na tela.
- **Correções:**
  - **`set_preset` e `render_still`:** rodam dentro de `push_error_scope(Validation)` / `pop`, segundo a doc do wgpu 30 (`Device::push_error_scope`, `ErrorScopeGuard::pop`). Um preset recusado vira `Err` e o shader anterior continua; um render recusado vira "sem imagem". O `pollster` passou para as dependências gerais por causa do `block_on` do `pop`.
  - **Sampler `clamp_to_border`:** exige `Features::ADDRESS_MODE_CLAMP_TO_BORDER`, ou `ADDRESS_MODE_CLAMP_TO_ZERO` com `SamplerBorderColor::Zero` (docs do `wgpu-types` 30). Sem nenhuma das duas no device, cai para `ClampToEdge`, que é uma aproximação. A cor de borda do RetroArch não foi conferida.
  - **Último passe:** sai sempre no formato de saída de 8 bits, ignorando `float_framebuffer` e `srgb_framebuffer`, conforme `spec/SHADER_SPEC.md` e `README.md` do libretro/slang-shaders ("all filter chains terminate by rendering to the backbuffer"; "the final pass will not be an sRGB backbuffer"). A exceção é quando ele é lido como feedback. Antes, o readback copiava `Rgba16Float` com `bytes_per_row` de 4 bytes por pixel.
  - **Prévia no front:** sem buffer, volta a `null`, e o aviso de erro aparece dentro do quadro.
- **Teste novo:** `field_render_real_presets` (ignorado; precisa do pacote) monta e renderiza cada `.slangp`. Usa um `FrameProcessor` por preset, porque reaproveitar um só esgotava a memória da GPU no Mega Bezel.
- **Placar e o que ficou em aberto:** no TASKS.md (Vídeo / GPU).

## 2026-10-17 — Pesquisa: projetos de recomp e decomp de jogos

- **Pedido do usuário:** pesquisar os projetos de recompilação e decompilação de jogos, ver quais são de código livre e avaliar portar para Rust e trazer para o ReEmu. Ficou no backlog (TASKS.md › Funcionalidades), para avaliar no futuro.
- **Tipos de projeto:**
  - **Decomp:** C reescrito à mão até compilar idêntico à ROM, depois portado para PC.
  - **Recomp:** uma ferramenta traduz o código de máquina para C/C++, compilado junto com um runtime.
  - Em ambos, os assets vêm da ROM do usuário.
- **Licenças**, lidas na API do GitHub (`gh api repos/...`):
  - **MIT:** N64Recomp, RT64, XenonRecomp, XenosRecomp, libultraship, perfect_dark (fgsfds).
  - **GPL-3.0:** N64ModernRuntime (arquivo COPYING), Zelda64Recomp, UnleashedRecomp, PS2Recomp.
  - **CC0:** n64decomp/sm64, 2ship2harkinian.
  - **Licença própria, derivada do Xenia:** rexglue-sdk.
  - **Sem licença detectada pelo GitHub:** zeldaret/oot, zeldaret/mm, Shipwright, sm64ex, pret/pokeemerald, pret/pokered.
- **Avaliação:** não portar para Rust nem copiar código.
  - O volume é enorme, e cada port serve para um jogo só.
  - Traduzir código GPL obrigaria o ReEmu (MIT) a virar GPL; código sem licença não pode ser copiado.
  - Mesmo o código CC0/MIT reproduz jogos com direitos autorais.
  - Em Rust só existem experimentos: psprecomp (GPL-2.0, gera C++) e um GCRecomp para GameCube que geraria Rust.
- **Caminho proposto:** abrir o port como processo separado, como os cores (detalhes no item do TASKS).
- **Fontes:**
  - github.com/N64Recomp/N64Recomp e a wiki
  - github.com/N64Recomp/N64ModernRuntime
  - github.com/Zelda64Recomp/Zelda64Recomp
  - cdn.jsdelivr.net/gh/hedge-dev/XenonRecomp@main/README.md
  - sourceforge.net/projects/unleashed-recompiled.mirror
  - timeextension.com (2025/03, ferramenta de recompilação de Xbox 360)
  - readonlymemo.com/rexglue-xbox-360-recompilation-interview
  - github.com/n64decomp/sm64
  - nintendolife.com (2021/08, decomp do OoT)
  - github.com/wizardengineer/psprecomp
  - tomevault.io/tome/KaiserGranatapfel/GameCubeRecompiled

## 2026-10-20 — Pesquisa avançada: recomp e decomp (documento 15)

- **Pedido do usuário:** pesquisar a fundo os projetos de recompilação e decompilação de jogos e deixar documentado, para consultar no desenvolvimento futuro de launchers desses jogos no ReEmu e de versões em Rust.
- **Documento:** `docs/ai-context/15-ports-nativos-recomp-decomp.md`, linkado no README de ai-context e no item do backlog do TASKS. Cobre:
  - decomp × recomp × reimplementação;
  - o pipeline da recompilação estática, com detalhes do README do N64Recomp e do cps2recomp;
  - o catálogo de ferramentas e ports, com licenças conferidas na API do GitHub em 2026-10-20;
  - as regras de licença e direito autoral para o ReEmu;
  - o que existe em Rust: rabbitizer (MIT), decomp-toolkit e objdiff (Apache-2.0), spimdisasm, ppc750cl, além de experimentos GPL;
  - dois caminhos: launcher agora, recompilador próprio em Rust no longo prazo;
  - a proposta de arquitetura do launcher (modelo `NativePort`, fluxo, pontos de atenção);
  - perguntas em aberto e fontes.
- **Conclusão mantida:**
  - não traduzir nem copiar código dos ports;
  - o primeiro passo é abrir os executáveis oficiais como processos separados;
  - um recompilador próprio em Rust só depois do doc 14, com runtime escrito do zero.

## 2026-10-20 — Avaliação da GameKave / Alvanista

- **Pedido do usuário:** avaliar a gamekave.net para integração de dados de jogos e da rede social Alvanista.
- **Achados**, lidos na própria API em 2026-10-20 (`api.gamekave.net`, `/api/info`, OpenAPI):
  - plataforma da Tellurian Corp que alimenta a Alvanista;
  - API v0.1.0 com 68 endpoints, OAuth 2.0 + JWT;
  - serviços: `games` (assets e conquistas), `lists` (coleção), `gas` (conquistas por sinais HMAC), `social` e `trophies`;
  - 339 plataformas, com IDs do IGDB.
- **Conclusão:** promissora para integração social opcional (enviar tempo de jogo pelo GAS e sincronizar a coleção). Ainda não serve como fonte de metadados: não há busca por nome nem por hash, e faltam termos de uso e licença dos dados.
- **Próximo passo:** falar com a Tellurian antes de qualquer código. As perguntas e o escopo do protótipo estão no TASKS.md › Funcionalidades.

## 2026-10-20 — Cenas 2D e 3D da prévia de shaders trocadas por imagens novas

- **Pedido do usuário:** usar duas imagens novas como cenas de teste dos shaders:
  - 2D: fase de plataforma ao pôr do sol, com HUD de SCORE, LIVES, moedas e WORLD 1-1;
  - 3D: aventura no jeito de PS1/N64, com cachoeira, templo, ponte de corda e minimapa.
- **Preparo:** as duas originais têm 1448×1086, já em 4:3, então só foram reduzidas para 320×240 com filtro box, sem corte nem extensão.
- **Arquivos:** `apps/desktop/src-tauri/assets/shader-preview-2d.png` e `shader-preview-3d.png`, PNG RGB de 8 bits, embutidos com `include_bytes!` e decodificados com o crate `png`.
- **Código:** o rasterizador de triângulos em software da cena 3D (`shader_preview_3d.rs`, ~500 linhas) saiu. `sample_scene_3d()` mantém a mesma assinatura, então o comando da prévia e o teste da GPU não mudaram.
- **Testes:** os das duas cenas e `shader_preview_renders_the_sample_scene` (CRT na GPU, com as duas cenas) passaram; clippy sem avisos.

## 2026-10-24 — Release v0.1.8

- **Foco:**
  - O efeito do card de jogo (anel de 3 px a 3 px, vão transparente e brilho na cor do tema) virou o foco padrão de todos os componentes.
  - O controle e o mouse mostram o mesmo anel.
  - O carrossel não desloca o slide no foco.
- **Configurações:**
  - Aparência, Decorações (antigo Vídeo) e Sistema abrem em cards; o card geral só aparece dentro da opção escolhida.
  - O caminho no topo usa o Breadcrumb do Fluent 2, e o título e os cards ficam na mesma altura em todas as telas.
  - Cores e BIOS em linhas no estilo da Microsoft Store.
  - Perfil em duas colunas, com o avatar ativo grande.
  - "Plano de fundo" com a opção de aparecer só na tela inicial ou em todas as telas (nunca na página do jogo).
- **Temas:**
  - Elevação única: página → superfície → realces, sem bordas nem sombras nos cards, como no modo XBOX.
  - O tema ativo é marcado por um check depois do nome.
- **Controle:**
  - Teclado na tela para a busca, com o visual do teclado do Windows 11 com controle.
  - Barra de botões com os círculos A/B/X/Y preenchidos.
- **Fonte:** Segoe UI Variable no Windows 11 e Selawik (OFL) embutida para o Linux.
- **Início:** carrossel de destaque com o Carousel do Fluent 2, com avanço automático.
- **Página do jogo:**
  - Capa na altura do destaque da Início e arte de fundo mais alta.
  - Card sem capa igual ao da galeria.
  - Botões do hero com o foco padrão.
- **Shaders:**
  - Novas cenas 2D e 3D na prévia.
  - Itens do pacote iguais aos da lista do ReEmu.
  - Preset recusado pelo WebGPU agora vira aviso em vez de derrubar a prévia, e mais presets do pacote renderizam (`clamp_to_border` e o formato do último passe).
- **Molduras:** importar e remover packs escondidos (backlog).
- **Biblioteca:** menu de plataformas cabe na janela e rola por dentro.

## 2026-10-24 — Tela branca no PSP (God of War): alfa zero do core na superfície

- **Relato do usuário:** God of War: Ghost of Sparta no PPSSPP abre com a tela branca. Já tinha rodado antes (909 s de jogo registrados).
- **Investigação:**
  - O teste `win32_interop_real_gl_core` reproduziu o caso com o PPSSPP e o ISO do usuário.
  - Com um diagnóstico temporário (já removido), os quadros têm conteúdo escuro, de brilho médio 0–12, iguais no interop e na cópia pela CPU (`REEMU_GL_INTEROP=0`).
  - O **alfa é 0 em todos os quadros**.
  - O shader FSR do pacote não é a causa: `field_render_upscalers` gera imagem normal.
- **Causa:**
  - O blit SDR da superfície usava o `COMP_WGSL`, que repassa o alfa da textura.
  - A superfície era configurada com `caps.alpha_modes[0]`, que pode ser `Inherit`. Com a janela de vídeo por cima do WebView2, o compositor respeitava o alfa 0 e o jogo ficava transparente.
- **Fontes:**
  - `libretro.h`, `RETRO_PIXEL_FORMAT_XRGB8888`: "The most significant byte (the X) is ignored".
  - wgpu-types 30, `CompositeAlphaMode::Opaque`: "the alpha channel ... is ignored in the compositing process ... treated as if it has a constant alpha of 1.0".
  - wgpu-types 30, `SurfaceCapabilities::alpha_modes`: "at least one element, Opaque or Inherit".
- **Correção:**
  - A superfície usa `Opaque` quando a GPU oferece, e o modo escolhido vai para o log.
  - O blit SDR ganhou o `BLIT_WGSL`, que grava alfa 1, como o passe HDR já fazia.
  - Os mipmaps da chain continuam com o `COMP_WGSL` (`mip_blit_pipeline`), que preserva o alfa.
  - A moldura é composta antes do blit, então mantém a transparência.
- **Falta:** conferir no app com o jogo. O teste não cobre a superfície nem a composição do Windows.


## 2026-10-24 — Tauri atualizado para a última 2.x estável

- **Pedido do usuário:** atualizar o Tauri para a versão mais atual, sem a 3.0 alpha. Base: <https://tauri.app/release/>.
- **Versões:**
  - Crates: `tauri` 2.12.1 → 2.12.5; `tauri-build` 2.7.1 → 2.7.4; `tauri-runtime-wry` 2.12.1 → 2.12.3; `wry` 0.57.0 → 0.57.1; `tao` 0.37.1 → 0.37.2.
  - Plugins: `tauri-plugin-updater` 2.12.0 → 2.14.0; `tauri-plugin-dialog` 2.7.3 → 2.8.3; `tauri-plugin-log` 2.9.1 → 2.10.1; `tauri-plugin-fs` 2.5.2 → 2.7.1. O `tauri-plugin-autostart` já estava na última (2.7.0).
  - npm: `@tauri-apps/api` 2.11.1 → 2.12.4; `@tauri-apps/plugin-dialog` 2.7.2 → 2.8.3.
  - O CLI local foi para a última 2.x. O CI já instala com `--version "^2"`.
- **Cuidado com o lock:**
  - Um `cargo update --recursive` quebrou o `wgpu-hal`. O resolvedor passou o `gpu-allocator` para `windows` 0.61 enquanto o `wgpu-hal` usa 0.62: "multiple different versions of crate `windows`".
  - A atualização foi refeita só nos crates do Tauri.
  - `gpu-allocator` e `gilrs-core` voltaram para `windows` 0.62.2, como antes, para não mexer no backend do controle.
- **O que ajuda o ReEmu (changelogs oficiais):**
  - tauri 2.12.3: um `Channel` continua entregando mensagens depois que o `onmessage` lança erro. É o canal do progresso de download de molduras e pacotes de shader.
  - tauri 2.12.4: corrige um pânico no handler de IPC com URI de caminho vazio.
  - updater 2.14.0:
    - verifica os bytes do pacote antes de instalar;
    - no Windows, diz por que o instalador não abriu (por exemplo, UAC recusado);
    - no Linux, a atualização do AppImage não falha mais com `/tmp` em outro mount;
    - libera a memória de um download anterior.

## 2026-10-24 — Tela branca em todos os jogos: o WebView2 pintava por cima da janela de vídeo

- **Relato do usuário:** qualquer jogo abre com a tela branca, e só o menu aparece. No modo canvas (`REEMU_NATIVE_VIDEO=0`) o jogo aparece.
- **Investigação:**
  - Uma sonda externa (`EnumChildWindows` e `GetWindow` em ordem Z, mais `IsWindowVisible`) mostrou a `ReEmuVideo` visível e no topo das irmãs. O log também tinha "1º frame apresentado".
  - O `WRY_WEBVIEW` estava com o estilo `0x52000000`: WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN, **sem WS_CLIPSIBLINGS**.
  - Teste A/B com o jogo rodando (Jet Set Radio, com moldura), ligando e desligando o flag no `WRY_WEBVIEW` por fora:
    - com o flag, o jogo aparece;
    - sem o flag, a tela fica branca.
- **Causa:** o código supunha que WS_CLIPSIBLINGS na nossa janela impedia o WebView2 de desenhar por cima. O estilo recorta quem desenha, não quem é coberto.
- **Fontes:** Microsoft Learn:
  - Window Styles, WS_CLIPSIBLINGS: "If WS_CLIPSIBLINGS is not specified and child windows overlap, it is possible, when drawing within the client area of a child window, to draw within the client area of a neighboring child window";
  - SetWindowLongPtrW: "changes you make using SetWindowLongPtr will not take effect until you call the SetWindowPos function".
- **Correção:**
  - Ao criar a janela de vídeo acima do WebView2, `clip_siblings` (`video.rs`) liga WS_CLIPSIBLINGS nas irmãs.
  - Em seguida chama `SetWindowPos` com `SWP_FRAMECHANGED`.
  - Roda na thread principal, a dona das janelas.
- **Não explicado:** por que funcionava em 09 e 11/10. Talvez uma atualização do runtime do WebView2 ou do Windows (build 26300) tenha mudado como ele pinta. Não verificado.

## 2026-10-24 — Controles no Windows pelo SDL3 (o Windows.Gaming.Input deixou de ver o DualSense)

- **Relato do usuário:** o joystick é reconhecido, mas não funciona.
- **Investigação:** com o DualSense pareado por Bluetooth e conectado (`DEVPKEY_Device_IsConnected`):
  - o Windows o lista como "Controlador de jogo compatível com HID" (VID 054C, PID 0CE6);
  - a winmm o enxerga;
  - o Windows.Gaming.Input não lista nenhum controle (`RawGameControllers` vazio), nem com uma janela em primeiro plano.
  - Até 20/10 o gilrs, que usa o WGI no Windows, reconhecia o "PS5 Controller".
  - Com o DS4Windows, só aparecia o Xbox 360 virtual (ViGEm), sem eventos na sonda.
  - O backend `xinput` do gilrs não atende o DualSense.
  - Lido o HID cru pelo hidapi do SDL, o controle estava no relatório estendido do Bluetooth (0x31). O DS4Windows e o DSX ligam esse modo, e ele fica até o controle ser desligado. Provável motivo de a winmm só ver eixos no centro. Não verificado se é também a causa no WGI.
- **Decisão:** no Windows, o `GamepadPoller` lê o SDL3 em vez do gilrs, que continua no Linux e no macOS.
  - A lógica do poller (calibração, zona morta, portas, navegação, captura) não mudou.
  - A fonte dos eventos virou `input_desktop::pad_source`, com vocabulário próprio (`Button`, `Axis`, `PadEvent`).
- **Fontes:** headers do SDL 3.4.18 e wiki SDL3:
  - `SDL_Init`: "This function should only be called on the main thread". Chamado no `setup` do Tauri, antes do `AppState::new`.
  - `SDL_PollEvent`: "should only be called on the main thread". Por isso a fila de eventos não é usada, e os eventos de gamepad e joystick ficam desligados.
  - Por rodada, na thread do poller: `SDL_UpdateGamepads` ("Manually pump gamepad updates if not using the loop"), `SDL_GetGamepads` (o array vai para o `SDL_free`), `SDL_OpenGamepad`, `SDL_GetGamepadButton` e `SDL_GetGamepadAxis`. Todos "safe to call from any thread". Os eventos saem da diferença com a rodada anterior.
  - `SDL_GetGamepadAxis`: sticks de -32768 (cima/esquerda) a 32767; gatilhos de 0 a 32767. O Y é invertido para a convenção do poller (Y+ = cima).
  - `SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS=1`: sem janela do SDL, o padrão "0" descarta o input do app em segundo plano.
  - `SDL_HINT_JOYSTICK_WGI`: "WGI is not used (default)".
- **Build:**
  - `sdl3-sys` 0.7 (Zlib) com `build-from-source` e `link-static`, só `sdl-joystick` e `sdl-hidapi`. Precisa de CMake.
  - Na máquina do dono, o CMake do VS Build Tools vai por `[env] CMAKE` em `~/.cargo/config.toml`, fora do repositório. O `windows-latest` do CI tem CMake.
  - O `scripts/check-windows.sh` (cross-check no Linux) usa `DOCS_RS=1` para o `sdl3-sys` pular o build nativo.
  - SDL e HIDAPI (opção BSD) entraram no `THIRD_PARTY_NOTICES.md`, e o `licenses.json` foi refeito.
- **Gatilho preso:**
  - O DualSense do usuário manda L2 e R2 em 255 soltos no relatório 0x31. Os bytes 6 e 7 estão em `ff ff` no HID cru.
  - A calibração tratava "1º valor 1.0" como zero em 0, e os dois ficariam apertados para sempre.
  - Agora o 1º valor é sempre o repouso, e um gatilho segurado na conexão só conta depois de solto.
- **Testado no hardware:** pela sonda com a `pad_source`, chegaram face, d-pad, analógicos, L1/R1, Options e Share.
- **Pendente:**
  - O botão PS não apareceu na gravação.
  - L2 e R2 não variaram.
  - Validar no app.
- **Efeito colateral:** o GUID do controle mudou com o SDL, porque o GUID do HIDAPI tem CRC do nome e o driver `h`. Remapeamentos salvos para o DualSense precisam ser refeitos.

## 2026-10-24 — Escolha do driver de controle (Configurações › Controles, Windows)

- **Pedido do usuário:** poder escolher o driver do controle além da detecção automática do SDL.
- **Opções:**
  - **Automático:** padrão do SDL. HIDAPI para PlayStation, Switch e Xbox, mais XInput e DirectInput.
  - **Só XInput:** controles Xbox e virtuais (DS4Windows, DSX).
  - **Só DirectInput.**
  - **Windows.Gaming.Input:** o caminho de antes.
  - RawInput fica sempre no padrão "0".
  - Salvo em `app-settings.json` (`controllerDriver`), lido no `setup` antes do `SDL_Init`.
  - Fora do Windows a seção não aparece, porque o `gilrs` não tem escolha.
- **Troca com o app aberto:**
  - Os hints `SDL_HINT_XINPUT_ENABLED`, `SDL_HINT_JOYSTICK_DIRECTINPUT` e `SDL_HINT_JOYSTICK_WGI` "should be set before SDL is initialized" (SDL_hints.h 3.4.18). Por isso a troca faz `SDL_Quit`, aplica os hints e chama o `SDL_Init`.
  - A wiki não diz que dá para iniciar de novo depois do `SDL_Quit`. O fonte diz (SDL.c 3.4.18): ele zera a contagem dos subsistemas e chama `SDL_QuitHints()`, então os hints são postos de novo a cada início.
  - Os drivers leem os hints na própria inicialização: `SDL_xinputjoystick.c:49`, `SDL_dinputjoystick.c:406` e `SDL_windows_gaming_input.c:589`.
  - Antes do `SDL_Quit`, a thread do poller fecha os controles e avisa. A thread principal desliga `READY` e espera o `PARKED` da geração atual, por no máximo 1 s. Se o tempo esgotar, a troca desiste.
  - Se o driver novo não iniciar, a troca volta ao anterior.
  - O comando `set_controller_driver` é síncrono porque "Commands without the async keyword are executed on the main thread" (v2.tauri.app/develop/calling-rust), e o `SDL_Init`/`SDL_Quit` exigem a thread principal.
- **Testado no hardware** (DualSense por Bluetooth), trocando de driver com uma thread lendo o controle:

  | Driver | Resultado | Tempo da troca |
  |---|---|---|
  | XInput | nenhum controle (o DualSense não é XInput) | 5 ms |
  | DirectInput | "PS5 Controller" | 75 ms |
  | WGI | nenhum controle (como no gilrs) | 14 ms |
  | Automático | "DualSense Wireless Controller" de volta | 97 ms |

- **Interface:**
  - `ControllerDriver.tsx` no topo de Configurações › Controles, com `RadioGroup` vertical e a descrição de cada opção abaixo do nome, no mesmo padrão da tela Sistema.
  - Textos em pt-BR, en e es; nova ação de erro `setControllerDriver`.

## 2026-10-24 — Sistema › Opções em cards; foco dos botões-pílula da página inicial

- **Sistema › Opções (pedido do usuário):**
  - Idioma, Tamanho da interface, Inicialização e Vídeo viraram cards internos sem sombra, dentro do card geral, que continua.
  - Os cards usam o mesmo tom dos outros cards das Configurações: `colorNeutralBackground2`, `borderRadiusMedium`, padding L, 16 px entre cards.
  - A aba passou a usar a largura toda (até os 1120 px do `SettingsSystem`). Na coluna de 640 px, os cards ocupavam só a metade esquerda.
- **Botões "Todos os jogos" e "Adicionar ROMs" (pedido do usuário: "comportamento estranho" no foco):**
  - Medido no DOM: o anel (`outline`) acompanha o raio de pílula do botão (10000px), mas o brilho (`::before` da regra 4 do `index.css`) usava o raio dos botões retangulares (`Medium` + 6 = 10px). Dava um retângulo arredondado em volta do anel redondo.
  - O `pillBtn` agora põe `borderRadiusCircular` no `::before`.
  - Pelo controle, a borda cinza do botão continuava dentro do anel; no teclado o Fluent a esconde. Agora o foco do controle também a esconde em todos os botões do Fluent (`.fui-Button`, `.fui-MenuButton`, `.fui-ToggleButton`).

## 2026-10-24 — Diálogos: conteúdo não passa mais por baixo dos botões; barra de rolagem do app

- **Relato do usuário (print do Gerenciar biblioteca):** o conteúdo rolava por baixo dos botões Fechar e Salvar, e a barra de rolagem era a padrão do Windows.
- **Medido no DOM:**
  - A linha do conteúdo no grid do `DialogBody` tinha 484 px, e o `DialogContent` tinha 508 px, começando 12 px antes.
  - Era a regra global `margin: -12px` (index.css), que abre espaço para o anel de foco não ser cortado pela rolagem. Na vertical, ela fazia a caixa invadir o título e o rodapé.
- **Correção:**
  - A margem negativa ficou só na horizontal (`margin: 0 -12px`).
  - O padding de 12 px continua, então o anel do primeiro e do último item cabe nele.
  - O conteúdo agora ocupa exatamente a linha (142–626 px, com o rodapé em 634).
  - A barra de rolagem dos diálogos ganhou o estilo da `.scroll` do app: 6 px, polegar `colorNeutralStroke2` arredondado.

## 2026-10-25 — Teclado na tela em qualquer campo de texto (A do controle)

- **Pedido do usuário:** ao selecionar o campo Nome do onboarding com o joystick, o teclado na tela deve aparecer.
- **Antes:** o `OnScreenKeyboard` só servia à busca (Y). Ele editava o `useSearchStore.query` e era montado no `AppShell`, que não envolve o onboarding.
- **Agora:**
  - O A (confirmar) do controle num campo de texto focado abre o teclado para esse campo (`useMenuNav`). Valem `<input>` de texto, busca, e-mail, URL, telefone e senha, e `<textarea>`, desde que não sejam somente leitura nem desabilitados.
  - O `useSearchStore` ganhou `keyboardTarget` e `openKeyboardFor(campo)`. Sem campo, o teclado edita a busca, como antes.
  - Para escrever no campo controlado pelo React, o teclado usa o setter nativo de `value` e um evento `input` que borbulha; atribuir `el.value` direto o React ignora. Respeita o `maxLength`.
  - Ao fechar, o foco volta ao campo editado.
  - O teclado é montado no `RootLayout`. Com um Dialog do Fluent aberto, ele vai para dentro do `DialogSurface` por portal, porque o Dialog fica num portal por cima do app e prende o foco no próprio conteúdo.
  - O realce de "digitando" da busca só aparece quando o teclado edita a busca.
- **Testado** na página de teste, com uma simulação que guarda o `listen` do Tauri para disparar `menu-nav`:
  - onboarding: o A no Nome abre o teclado dentro do modal; Q, E, X (espaço), Y (maiúscula) e E dão "qe E" e habilitam o Continuar; o B apaga; o ☰ fecha e devolve o foco ao campo;
  - busca: o Y abre, digita e fecha.
  - Nota do teste: o unlisten do `@tauri-apps/api` 2.12 chama `window.__TAURI_EVENT_PLUGIN_INTERNALS__.unregisterListener` antes do `invoke`. Sem isso no mock, o StrictMode deixava dois ouvintes e cada pulso contava duas vezes.

## 2026-10-25 — Onboarding revisado (pedidos do usuário, com o `scripts/first-run.ps1`)

- **Primeira abertura sem tocar nos dados reais:** `scripts/first-run.ps1` abre o app com `REEMU_DATA_DIR` e `WEBVIEW2_USER_DATA_FOLDER` numa pasta temporária. O WebView2 usa a variável no lugar da pasta que o Tauri passa (Microsoft Learn, `CreateCoreWebView2EnvironmentWithOptions`).
- **Boas-vindas:**
  - duas colunas, com 64 px entre elas;
  - à esquerda, "Escolha o idioma" e os idiomas como botões grandes, num `radiogroup`. Os não escolhidos têm fundo `Background3`, porque o `secondary` some sobre o modal;
  - à direita, "Bem-vindo" grande no idioma escolhido, na cor primária, e a nuvem de "bem-vindo";
  - Continuar grande;
  - o modal tem até 1200×760, em 92vw×82vh.
- **Perfil:**
  - mesmo layout de Configurações › Perfil, sem a bio;
  - a coluna dos avatares fica no meio da altura, e a dica ficou mais afastada;
  - campo Nome grande, e Voltar e Continuar grandes;
  - o brilho do foco das opções de avatar ficou redondo;
  - o A do controle no Nome abre o teclado na tela (ver a entrada anterior).
- **Final:**
  - no lugar de "Tudo pronto", um modal com o avatar escolhido entrando (escala + fade), "Bem-vindo, {nome}!" grande e a frase de baixo, uma depois da outra;
  - o botão "Tudo pronto para começar" fica no centro, embaixo (`DialogActions` com `justify-self: center`);
  - o perfil é salvo ao continuar no passo do nome. O cache só marca `onboarded` no botão final, porque antes disso o `RootLayout` já tiraria do onboarding.
- **Controle no onboarding:**
  - as dicas ficam no centro, embaixo, num `Portal` próprio acima do Dialog. O nó do portal do Fluent é `z-index: 1000000`, e dentro do `DialogSurface` o `position: fixed` ficava preso ao modal;
  - A em todos os passos, B onde dá para voltar;
  - o B volta um passo (evento `reemu-onboarding-back`) em vez do `navigate(-1)`.

## 2026-10-25 — Bordas de campos e botões de modal visíveis em todos os temas

- **Pedido do usuário:** no modal "Adicionar ROMs", os botões fora do padrão e as bordas do campo e do botão quase invisíveis; verificar em outros temas e componentes.
- **Medido** no modal, nos 17 temas, contra a superfície do Dialog:
  - fundo do campo e dos botões: 1,11 a 1,36:1;
  - borda dos botões: 1,08 (ReEmu) a 2,87:1;
  - campo preenchido: sem borda;
  - a WCAG 1.4.11 pede 3:1 para o limite de um componente;
  - o `colorNeutralStroke1` dos temas tem só 12 a 20% de opacidade.
- **Correção:**
  - campos (`Input`, `Textarea`, `SearchBox`, `Select`, `Dropdown`, `Combobox`, `SpinButton`) com `border-color: var(--reemuFieldStroke, cor do texto do tema a 50%)` no `index.css`, fora as buscas sem borda a pedido (`.reemu-list-search`, `.reemu-no-ring`);
  - o alto contraste define `reemuFieldStroke` com o traço branco dele;
  - botão secundário de modal (`styles/buttons.ts`, `useModalButtonStyles`): fundo `Background3` e o mesmo contorno, em Adicionar ROMs (Procurar e Cancelar), Gerenciar biblioteca (Fechar) e onboarding (idiomas e Voltar). Antes o `secondary` sumia sobre o modal.
  - o campo de pasta do Adicionar ROMs passou a `filled-darker`, como os outros formulários.
- **Depois:** a borda medida ficou entre 3,39 e 3,82:1 nos temas claros, entre 4,93 e 5,86:1 nos escuros, e em 21:1 no alto contraste.
- **Nota do teste:** o `getComputedStyle` devolve o `color-mix` como `color(srgb r g b / a)`, com os canais de 0 a 1. Lido como RGB de 0 a 255, os temas escuros pareciam 1:1.

## 2026-10-25 — Release v0.1.9

- **Pedido do usuário:** push e nova build.
- **Versão:** 0.1.8 → 0.1.9 em `Cargo.toml` (workspace), `tauri.conf.json` e `package.json`, com o `Cargo.lock` atualizado.
- **Antes da tag:** o CI do `main` passou nos três jobs: Rust (fmt, clippy, test), check cruzado do Windows e frontend.
- **O que entra, desde a v0.1.8:**
  - tela branca dos jogos no Windows (`WS_CLIPSIBLINGS` no WebView2) e alfa zero do PPSSPP;
  - controles pelo SDL3 no Windows, com a escolha de driver;
  - teclado na tela em campos de texto;
  - onboarding refeito;
  - Início e Biblioteca sem jogos;
  - contornos de campos e botões de modal em todos os temas;
  - Sistema e licenças em cards;
  - foco dos botões redondos;
  - modais sem conteúdo por baixo dos botões;
  - Tauri 2.12.5.
- **Primeira release com o SDL3:** o `windows-latest` do CI precisa compilar o SDL com o CMake dele.

## 2026-10-28 — Pesquisa e plano: conquistas do RetroAchievements

- **Pedido do usuário:** iniciar as conquistas (RetroAchievements) com pesquisa e plano de ação.
- **Fontes:**
  - rcheevos (MIT, v12.5.0 de 2026-09-14), com a wiki do `rc_client`, o `src/libretro/rc_libretro.h` e a página de identificação de jogos do RA;
  - o crate `rcheevos-sys` 0.1.0 está parado desde 2024-11.
- **Achados no código do ReEmu:**
  - o `SET_MEMORY_MAPS` (environment 36) ainda não é tratado;
  - o `retro_get_memory_data` já é resolvido;
  - o `archive.rs` extrai `.zip`/`.7z` para um arquivo temporário (serve ao `rc_hash`, menos no fliperama, que é por nome de arquivo);
  - não há rewind, câmera lenta nem cheats, então o hardcore bloqueia só carregar save state, opções de core e pausa;
  - com o vídeo nativo, os avisos precisam ser desenhados no wgpu.
- **Plano:** `docs/ai-context/16-retroachievements.md`, com 8 fases.
  - A fase 0 é do dono do projeto: registrar o User-Agent com a equipe do RA. Sem ele o hardcore vira softcore no servidor.
  - O item foi para o `TASKS.md` › Funcionalidades.

## 2026-10-28 — Teste: WebView2 em "Window to Visual" por cima do jogo (tela branca); tema no backlog

- **Pergunta do usuário:** com o Tauri novo, dá para pôr uma camada transparente sobre a janela nativa e mostrar menus e avisos durante o jogo?
- **Pesquisa:**
  - os changelogs do wry 0.57.1 e do Tauri 2.12.5 não mudam o modo de hospedagem do WebView2 no Windows;
  - a Microsoft ("Windowed vs. Visual hosting") descreve o modo "Window to Visual", ligado só pela variável `COREWEBVIEW2_FORCED_HOSTING_MODE`, mas fala apenas de DPI e entrada, não de transparência sobre outras janelas.
- **Teste do usuário:** `REEMU_WIN_OVERLAY=child` com o "Window to Visual", em 4K (3840×2160).
  - Resultado: **tela branca** sobre o jogo.
  - A árvore de janelas confirmou a troca de modo: `WRY_WEBVIEW` › `Chrome_WidgetWin_0`, sem a janela do navegador por baixo.
  - Em 02/10, no modo janela, tinha dado tela preta.
- **Antes do teste:** o `cargo` falhou com "Acesso negado" ao substituir o `reemu-desktop.exe`, porque um ReEmu de outra sessão estava aberto. Encerrei, a pedido do usuário, o `reemu-desktop` (PID 3804) e o `cargo` (PID 21352).
- **Decisão do usuário:** fica no backlog (`TASKS.md` › Vídeo / GPU), com as cinco opções levantadas. Por ora, menus e avisos seguem como estão.

## 2026-10-28 — Pesquisa e plano: cheats e rewind

- **Pedido do usuário:** pesquisar e planejar cheats e rewind no ReEmu.
- **Fontes:**
  - `libretro.h` (libretro-common, master): `retro_cheat_reset`, `retro_cheat_set(index, enabled, code)`, `RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS` (44) com os `RETRO_SERIALIZATION_QUIRK_*`, e `GET_SAVESTATE_CONTEXT` (72 | experimental), cujo `RUNAHEAD_SAME_INSTANCE` "generally implies the use of runahead or rewinding";
  - libretro-database (`cht/`, licença CC-BY-SA 4.0), com o formato `.cht` conferido num arquivo real.
- **Achados no código do ReEmu:**
  - nenhum suporte a cheats: o `retro_cheat_*` nem é resolvido;
  - o save state já roda no processo do core, pelo IPC;
  - quirks e contexto de save state não são tratados. **Defeito atual:** um core `SINGLE_SESSION` grava save state em disco que não carrega depois;
  - não há avanço rápido nem câmera lenta.
- **Plano:** `docs/ai-context/17-cheats-rewind.md`, com 6 fases.
  - Base de quirks e medição do tamanho dos estados.
  - Cheats por código.
  - Banco `.cht` baixado sob demanda.
  - Rewind com delta comprimido no processo do core.
  - Cheats de memória, com o mapa de memória das conquistas.
  - Bloqueio no hardcore.
  - Nada copiado do RetroArch (GPL).

## 2026-10-28 — Cheats e rewind, fase 0: quirks de serialização e medição dos estados

- **Quirks:** o `core-loader-desktop` agora trata `RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS` (44), o `_2` (87, "Legacy compatibility shim") e `GET_SAVESTATE_CONTEXT` (72 | experimental).
  - Pelo `libretro.h`, "The frontend will set the flags of the quirks it supports and clear the flags of those it doesn't". O ReEmu aceita todos e confirma o tamanho variável com `FRONT_VARIABLE_SIZE`.
  - O contexto responde `NORMAL`; o ponteiro NULL só pergunta se o comando existe.
  - Os bits ficam em `domain::core_loader::serialization_quirk`.
  - Chegam ao app pelo `ToParent::SerializationQuirks`, antes do `Loaded`, ou direto no core Vulkan local, e ficam em `EmuSession::serialization_quirks()`.
- **Defeito corrigido:** o save state por slot e o salvar rápido gravavam em disco o estado de core `SINGLE_SESSION` ("can only be loaded during the same session"), que não carregaria depois. Agora recusam, com mensagem.
  - Com `MUST_INITIALIZE`, a falha diz que o core ainda está iniciando, em vez de "não suporta save state".
- **Medição:** novo teste `crates/core-loader-desktop/tests/measure_state.rs` (ignorado; `REEMU_MEASURE_CORE`/`ROM`/`SYSTEM`/`FRAMES`). A tabela está no doc 17.
  - De 5 KB no nestopia a 83 MB no flycast.
  - Quirks vistos: genesis_plus_gx `PLATFORM_DEPENDENT`, mednafen_psx `CORE_VARIABLE_SIZE`, parallel_n64 `MUST_INITIALIZE`. Nenhum `SINGLE_SESSION`.
  - O PPSSPP não devolve estado fora do app.
  - O pcsx_rearmed muda o modo do FPU do processo, e os tempos em `f64` saíam absurdos. O teste mede em microssegundos inteiros.
- **Testes:** teste de unidade do `environment_cb` (quirks, `_2` e contexto). O loader (34), o `core-ipc` e o `emu-session` passam. Os testes de sessão precisaram do `reemu-core-host` recompilado, porque o IPC ganhou uma mensagem.

## 2026-10-28 — Cheats e rewind, fase 1: cheats por código

- **Core:**
  - o `core-loader-desktop` passou a resolver `retro_cheat_reset` e `retro_cheat_set`;
  - o `DesktopCore::set_cheats` faz o reset ("Reset all the active cheats to their default disabled state") e um `retro_cheat_set(index, true, code)` por cheat ligado, com a posição na lista como `index`;
  - vai pelo `ToChild::SetCheats` ao processo do core, ou na thread do core Vulkan local (`on_vk_thread`).
- **Banco:**
  - migração `0017_cheats.sql` (`cheats`, com `ON DELETE CASCADE` da ROM) e o `CheatsRepo` (listar, acrescentar no fim, atualizar, apagar);
  - tipos em `domain::cheats` (`Cheat`, `CheatCode`).
- **App:**
  - comandos `list_cheats`, `add_cheat` (entra ligado), `update_cheat` e `delete_cheat` (`commands/cheats.rs`);
  - o `load_game` aplica os cheats do jogo;
  - mudanças no jogo aberto valem na hora.
- **Tela:**
  - menu de pausa › Cheats (`CheatsPanel`): lista com interruptor e apagar, formulário de descrição e código, e Voltar;
  - o aviso diz que quem aplica é o core, porque o `libretro.h` não permite saber se um core aceita códigos;
  - textos em pt-BR, en e es;
  - o menu volta aos botões de sempre a cada vez que abre (ajuste de estado no render, como a documentação do React indica).
- **Testes:**
  - `tests/cheats_real.rs` (ignorado): o snes9x com `7E0100AB` escreve `0xAB` na WRAM `0x0100`;
  - repositório (`crates/db/tests/cheats.rs`) e a limpeza do código (`commands/cheats.rs`);
  - a tela, conferida na página de teste.
- **Falta:** editar um cheat na tela.

## 2026-10-29 — Menu de pausa em abas de ícone, com LB/RB e Q/E

- **Pedido do usuário:** menu de pausa com abas só de ícone, como no guia do Xbox (print), trocando de aba com LB/RB no controle e Q/E no teclado.
- **Tela:**
  - painel encostado à esquerda, da altura da tela, com três abas: Jogo (continuar, tela cheia, sair), Save states (QuickSave, QuickLoad e a lista de estados) e Cheats (`CheatsPanel`, que perdeu o Voltar);
  - a aba Cheats só aparece com jogo da biblioteca;
  - o nome da aba ativa fica como título do painel;
  - nas pontas das abas, a tecla do atalho: LB/RB com controle conectado, Q/E sem;
  - o menu volta para a aba Jogo a cada vez que abre.
- **Fluent 2 (Tabs › Usage):** aba só de ícone precisa de `aria-label` e de tooltip. O `Tooltip` com `relationship="label"` dá os dois. Todas as abas usam o mesmo formato, só ícone.
- **Atalho:**
  - o `GamepadPoller` gera `NavPulse::TabPrev`/`TabNext` na borda de subida de LB/RB (os ombros do SDL, índices 6 e 8), e o evento `menu-nav` os envia como `tabPrev`/`tabNext`;
  - o `useMenuNav` transforma esses pulsos, e o Q/E fora de campo de texto, no evento `reemu-tab` (`REEMU_TAB`) na `window`;
  - o menu de pausa escuta esse evento quando está aberto;
  - trocando de aba pelo atalho, o foco vai para o primeiro item da aba nova, como no Xbox.
- **Testes:**
  - `cargo test -p input-desktop`, `tsc -b`, oxlint e o teste de idiomas passam;
  - a tela foi conferida na página de teste, com troca por `tabNext` e por Q, foco e tooltip.

## 2026-10-29 — Menu de pausa: ações no rodapé, card de save e botões visíveis

- **Pedido do usuário (prints):**
  - botões pouco visíveis em alguns temas;
  - card de save alinhado à esquerda, com Carregar e Apagar;
  - Continuar, tela cheia e Sair fora das abas, no pé do painel, só ícone;
  - revisar os botões do modal Encerrar.
- **Ações no rodapé:** a aba Jogo saiu. As abas são Save states e Cheats, e o menu abre em Save states. Continuar (primário), tela cheia e Sair viram botões quadrados de 56 px só com ícone no rodapé, cada um com `Tooltip` `relationship="label"` (Fluent 2, Tabs/ícone sozinho: rótulo acessível e tooltip).
- **Botões visíveis:** os itens do menu de pausa e as três opções e o Cancelar do `PowerMenuDialog` usam `useModalButtonStyles().secondary` (fundo `Background3` e o contorno `STROKE`, ≥3:1 em todos os temas, agora exportado de `styles/buttons.ts`) no lugar do `subtle`/`secondary` do Fluent.
- **Card de save state:** miniatura à esquerda e, ao lado, nome, data e os botões Carregar (`play.loadState`) e Apagar (`deleteSaveState`, que atualiza a lista), tudo alinhado à esquerda.
- **Conferido na página de teste:** temas `claro`, `dream-claro` e `ps-blue`.

## 2026-10-29 — Menu de pausa: aba Conquistas, sem atalho de teclado; miniatura do save no vídeo nativo; arte da página do jogo até 70% da tela

- **Menu de pausa:**
  - o atalho Q/E saiu (pedido do usuário). Só LB/RB trocam de aba, e a dica LB/RB só aparece com controle conectado;
  - nova aba **Conquistas** (ícone de troféu), por enquanto com o aviso de que as conquistas do RetroAchievements chegam numa próxima versão (doc 16).
- **Defeito corrigido: botões sem o estilo visível.** Eu tinha juntado duas classes do Griffel numa string (`${a} ${b}`) no `className` de componentes do Fluent. Medido: o contorno saía `rgb(27,42,37)` sobre o painel `rgb(28,34,32)`. O Griffel só combina classes de forma confiável pelo `mergeClasses`, e o `btn.secondary` era descartado. Agora `mergeClasses` no menu de pausa e no `PowerMenuDialog`; o contorno passa a `Foreground1` a 50% e o fundo a `Background3`.
- **Miniatura do save state:** saía vazia no Windows. O `last_frame` só é preenchido pelo `poll_frame` (modo canvas), e o vídeo nativo não passa por ele. A nova `save_thumbnail` usa, nessa ordem:
  - o `last_frame` (canvas);
  - o `pause_bg` com o menu aberto (o frame na tela quando o menu abriu);
  - uma captura na hora pela `capture_surface_frame` (QuickSave pela hotkey e o protótipo de overlay). Ela lê a saída da cadeia de shader, não o swapchain.
  Vale para o save por slot e para o QuickSave.
- **Página do jogo:**
  - o degradê, a arte e o véu foram para a camada `heroBackdrop`, com 85vh e `zIndex -1`;
  - a máscara deixa a arte inteira até 70vh e a dissolve até 85vh. O hero e as abas ficaram no mesmo lugar (medido: abas em x = 115, mesma altura);
  - o véu de baixo virou a cor de fundo da página em vez de preto, porque com a arte atrás das abas o texto escuro do tema claro não dava para ler.
- **Testes:**
  - `cargo check -p reemu-desktop`, `tsc -b`, oxlint e o teste de idiomas passam;
  - conferido na página de teste em `claro`, `ps-blue` e `reemu`. A miniatura no vídeo nativo não dá para testar lá.

## 2026-10-29 — Botões com o mesmo foco dos cards de jogo

- **Pedido do usuário (print do modal Encerrar):** o foco dos botões igual ao dos cards de jogo.
- **Regra global no `index.css` (1b):** vale para `.fui-Button`, `.fui-MenuButton` e `.fui-ToggleButton` habilitados, no mouse em cima, no foco de teclado (`data-fui-focus-visible`) e no foco pelo controle (`data-nav-focus`). Como o card:
  - anel de 3 px na cor de destaque, a 3 px do botão, com o vão transparente;
  - brilho por fora num `::before` (`inset: -6px`, `0 0 12px` a 45%).
- **Detalhes:**
  - o Fluent põe `overflow: hidden` na raiz do botão (`useButtonStyles.styles.raw.js`) e não dá `position`;
  - o overflow abre só no estado com anel;
  - o `position: relative` vai num `:where(...)`, com especificidade zero, para não vencer botões que o Griffel posiciona.
- **Modal Encerrar:** 8 px entre as opções (`spacingVerticalS`).
- **Conferido** na página de teste, com o mouse em cima, no modal e na pílula da Início (tema Dream).

## 2026-10-29 — Shaders: jogo sem imagem com o som tocando

- **Relato:** com alguns shaders o jogo não aparece, mas o som continua.
- **Causa:** o wgpu 30 trata erro fora de escopo como fatal: `default_error_handler` faz `panic!` (wgpu-30.0.1/src/backend/wgpu_core.rs). O pânico derrubava a thread `reemu-video-pump`, e o core e o áudio continuavam em outras threads. No log desta máquina: 2026-10-16 18:14:50, preset `ossc_slot`, "Handling wgpu errors as fatal by default".
- **Correções:**
  - `install_gpu_error_handler` (`Device::on_uncaptured_error` e `set_device_lost_callback`, docs.rs/wgpu 30.0.1): o erro vai para o log com a mensagem e o `run_chain` volta para o `plain` no quadro seguinte (`recover_from_gpu_error`);
  - hook de pânico em `run()`: todo pânico vai para o log com o nome da thread;
  - mipmaps de passe (`mipmap_input`): um pipeline por formato de alvo (`FMT`, `Rgba16Float`, `Rgba8UnormSrgb`). Antes só existia o de `FMT`, e o WebGPU exige o formato do color attachment igual ao do pipeline: era erro de validação a cada quadro nos presets do Mega Bezel;
  - último passe lido como feedback em `float_framebuffer`: ele fica como está e a saída passa por um passe de cópia em `FMT`, porque o readback e a captura do fundo do menu de pausa copiam 4 bytes por pixel.
- **Varredura** (teste `field_render_all_presets`, ignorado, renderiza cada preset na GPU num viewport 1920×1080; RTX 3060, Vulkan):
  - fora do Mega Bezel: 1.537 renderizam, 1 com erro (`test/feedback-noncausal`) e 461 não compilam (o `set_preset` já recusa);
  - Mega Bezel: só uma amostra (1 a cada 60). A família POTATO trava a GPU (device perdido, TDR). Nesse caso o `Device::poll` do wgpu é fatal mesmo com o handler, então esses presets ainda derrubam a imagem.
- **Aviso na tela:**
  - `gpu/known_issues.txt` (gerado pelo teste com `REEMU_SHADER_ISSUES_OUT`) lista os presets com problema conhecido;
  - o `set_shader` devolve o problema e Configurações › Vídeo e a página do jogo mostram o aviso;
  - o `load_game` também devolve o problema e a `PlayScreen` avisa ao abrir o jogo. No vídeo nativo do Windows, esse aviso pode ficar atrás da janela do jogo (backlog dos avisos por cima do jogo).
- **Pendente:**
  - varrer o Mega Bezel inteiro (660 presets, cerca de 1 h, com TDR a cada preset que trava);
  - recuperar o vídeo depois de um device perdido (recriar o `FrameProcessor` na thread do vídeo);
  - o log só existe em build de desenvolvimento (`cfg!(debug_assertions)` em `lib.rs`), então os relatos de usuário chegam sem log. **Resolvido depois:** o `tauri-plugin-log` entra em todos os builds (commit `0d31663`), 5 arquivos de 5 MB em `app_log_dir`; é o que o diagnóstico exporta.

## 2026-10-29 — Scan de arcade (FinalBurn Neo) sem `.dat`

- **Pergunta do usuário:** o FBNeo precisa de `.dat` para listar os jogos? Não: o set entra pelo nome da pasta (`systems.rs`). Sem `.dat`, os títulos são os nomes curtos, as BIOS entram como jogo e os clones ficam soltos.
- **Feito:**
  - mais nomes de pasta de arcade: `fbn`, `fb neo`, `fbalpha`, `fba2012`, `mame2003`, `mame2003-plus`, `mame2010` e outros;
  - `ARCADE_NON_GAMES` (BIOS e dispositivos do FBNeo e do MAME: `neogeo`, `pgm`, `qsound`, `stvbios`…) não entra como jogo e sai se já estava. Na biblioteca do usuário havia 9;
  - `.zip`/`.7z` sem jogo reconhecido fora de pasta de arcade é contado (`unrecognized_archives`) e a tela avisa como resolver.
- **Teste:** `arcade_bios_skipped_aliases_and_unrecognized_archives`; os 31 testes do `library-scan` passam.
- **Próxima etapa:** `.dat` do FBNeo baixado sob demanda, para nome completo, original/clone e marca de BIOS. A licença ainda está por conferir.

## 2026-10-29 — Shader que impede o jogo de aparecer: removido e avisado no sino

- **Pedido do usuário:** sem aviso de shader durante o jogo. Por padrão, o shader que impede o jogo de aparecer é removido, e o aviso vai para o sino, com um modal de detalhes.
- **Backend (`shader_failure.rs`):**
  - `report()` remove a atribuição (jogo, plataforma ou padrão) que trouxe o shader. Ela vem de `AppState.active_shader`, gravado em `apply_resolved_shader_ex`;
  - emite `shader-failed` (`source`, `name`, `kind`, `scope`, `systemId`, `error`);
  - o `AppHandle` fica guardado no `setup`, porque o caso da GPU nasce dentro do `FrameProcessor`.
- **Quando dispara:**
  - na abertura do jogo, se o preset está na lista dos que travam a GPU (`knownGpuHang`, nem chega a ser aplicado) ou não monta (`build`); o jogo roda no `plain`;
  - no meio do jogo, num erro do wgpu (`gpu`, `recover_from_gpu_error`, que já volta para o `plain`).
- **Escolha de shader:** o `set_shader` não aplica nem salva preset que trava a GPU e devolve `gpuHang`, para a tela avisar que não foi aplicado. O `renderError` ainda é aplicado, com aviso.
- **Tela:**
  - saiu o aviso da `PlayScreen` (e o `shaderIssue` do `load_game`);
  - `useShaderFailures` coloca o aviso no sino (`kind: "shaderFailed"`) e recarrega as telas de shader;
  - `ShaderFailureDialog` mostra o que aconteceu, de onde o shader saiu, o arquivo e a mensagem técnica;
  - textos em pt-BR, en e es. Conferido na página de teste.

## 2026-10-29 — Menu de pausa num OverlayDrawer à esquerda

- **Pedido do usuário:** trocar o painel feito à mão do menu de pausa pelo Drawer do Fluent, à esquerda.
- **Fluent 2 (Drawer › Usage):**
  - cabeçalho com título (obrigatório), corpo no `DrawerBody` (o que rola) e rodapé para as ações principais;
  - navegação fica à esquerda;
  - overlay é modal por padrão.
  - No ReEmu: as abas e o título da aba no `DrawerHeader`, o conteúdo da aba no `DrawerBody` e os três botões de ícone no `DrawerFooter`. `position="start"`, `size="small"`, largura 480 pela variável `--fui-Drawer--size` (como a gaveta de Informações).
- **Fechar:**
  - clique fora (`backdropClick`) retoma o jogo, como o Continuar;
  - o Esc não é tratado pelo drawer (`escapeKeyDown` é ignorado), porque o backend já alterna o menu com ele (`commands/input.rs`) e fechar pelos dois caminhos reabria;
  - o B do controle segue pelo `toggleFocus`.
- **Vídeo nativo:**
  - a saída do drawer `small` dura `durationGentle`, 250 ms (react-drawer 9.13, `shared/drawerMotions.js`);
  - `VideoMenu::Closing` passou de 10 para 20 ticks (cerca de 300 ms), para o jogo não voltar por cima da animação;
  - o print do jogo atrás do menu ficou `fixed`, com `z-index` 99, acima do jogo e abaixo do portal do drawer;
  - a limpeza do print espera 260 ms.
- **Teclado na tela:** além de `.fui-DialogSurface`, entra também em `.fui-OverlayDrawer`, porque o drawer é modal e prende o foco.
- **Conferido** na página de teste (temas ReEmu e Crimson Retro claro): abas por LB/RB com o foco no primeiro item, cheats, save states e rodapé. A espera do vídeo nativo só dá para testar no app.

## 2026-10-29 — Menu de pausa sem piscar em branco; drawers flutuantes

- **Tela piscando em branco ao abrir o menu (vídeo nativo):**
  - a janela do jogo some e a página é transparente. O painel antigo cobria tudo na hora; o escurecido do OverlayDrawer é animado (250 ms, a partir de transparente), e o fundo branco da WebView aparecia;
  - agora uma camada preta (`pauseLayer`, `z-index` 99, abaixo do portal do drawer) aparece no 1º quadro, e o print do jogo entra por cima;
  - no fechamento ela fica 340 ms, até a janela do jogo voltar (`Closing(20)`, cerca de 300 ms).
- **Drawers flutuantes (pedido do usuário):** o menu de pausa e as Informações do jogo ficam a 24 px das bordas, com o raio grande do app (`floatingDrawer`). A raiz do OverlayDrawer já é `position: fixed` com `top`/`bottom: 0` (`useOverlayDrawerStyles.styles.raw.js`), então o afastamento vai em `top`, `bottom` e no lado em que o drawer encosta, não em `margin`. A largura respeita a tela menos as margens.

## 2026-10-29 — Testes do app voltam a abrir no Windows

- **Problema:** o binário de testes do `reemu-desktop` deixou de abrir (`STATUS_ENTRYPOINT_NOT_FOUND`). O `run_chain` chamava direto o `shader_failure::report`, que usa o `AppHandle`, e com isso o runtime do Tauri entrava no binário de teste junto com a importação de `TaskDialogIndirect` (comctl32 v6). Esse binário não tem o manifesto do comctl32 v6 e carregava a v5.82.
- **Correção:** a GPU chama um gancho (`gpu::set_shader_failure_hook`, um ponteiro de função) registrado no `setup`. Nos testes não há gancho e fica só o log. Os 72 testes do app e a suíte do workspace passam. Clippy com `-D warnings` e `cargo fmt` limpos; o frontend (lint, 147 testes e build) também.

## 2026-10-29 — Release v0.1.10

- **Pedido do usuário:** publicar a versão 0.1.10.
- **Versão:** 0.1.9 → 0.1.10 em `Cargo.toml` (workspace), `tauri.conf.json` e `package.json`; o `Cargo.lock` mudou só nas versões dos 12 crates do workspace.
- **Antes da tag:** o CI do `main` (commit `38efefd`) passou nos três jobs.
- **O que entra, desde a v0.1.9:**
  - cheats por código (fase 1) e quirks de serialização (fase 0);
  - menu de pausa num drawer à esquerda, com abas de ícone, LB/RB e o rodapé de ações; sem piscar em branco no vídeo nativo;
  - aba Cheats na página do jogo;
  - shaders: erro da GPU não derruba mais a imagem do jogo; mipmaps e passe final em ponto flutuante corrigidos; shader que impede o jogo de aparecer sai sozinho e vira aviso no sino;
  - miniatura do save state no vídeo nativo;
  - scan de arcade: mais nomes de pasta, BIOS fora da lista de jogos e aviso de zips sem jogo;
  - foco com anel e brilho em todos os botões e abas, tooltips à direita, botões dos modais visíveis em todos os temas;
  - arte da página do jogo até 70% da tela, texto branco com sombra sobre ela e drawers flutuantes.

## 2026-10-29 — Fumaça do catálogo: Stella "travava" no Windows

- **Sintoma:** a fumaça semanal falhava desde 2026-09-28, só no `windows-latest`, com `stella_libretro` e `stella2023_libretro` em "FALHA: travou".
- **Causa (reproduzida nesta máquina):** o `reemu-core-host --run` rodava os 180 quadros e imprimia `REEMU_RUN_OK 180 179 184448`, mas o processo não saía. O `std::process::exit` (`ExitProcess`) roda o `DLL_PROCESS_DETACH` das DLLs, e, com o jogo ainda carregado (o modo pula o `retro_deinit` de propósito), os destrutores globais do Stella não terminam ali. O teste esperava 60 s e marcava "travou". Ficou um processo com uma thread presa no kernel, que nem o `Stop-Process` encerrava.
- **Correção:** o modo `--run` sai por `TerminateProcess(GetCurrentProcess())`, depois de esvaziar o stdout. Pela documentação da Microsoft, ele encerra sem a limpeza global das DLLs ("The state of global data maintained by DLLs may be compromised if TerminateProcess is used rather than ExitProcess"), o que o modo já fazia ao pular o `retro_deinit`.
- **Resultado:** os dois Stella rodam 180 quadros com imagem e áudio, e o teste leva 1,24 s.
- **No app:** o fechamento de jogo já pede `Shutdown` e mata o filho depois do tempo de espera (`emu-session`), então lá o caso só atrasava o fim do processo filho.

## 2026-10-29 — Roteiro de teste visual (`scripts/ui-render.py`)

- **O quê:** um roteiro que abre uma tela do frontend no Vite da porta 1430, com o backend do Tauri trocado por respostas fixas (os mocks, o navegador e o cliente CDP vêm do `ui-smoke.py`), e executa passos em ordem: esperar, mandar evento do Tauri, pulso do controle, focar, passar o mouse, clicar, capturar, ler valores do DOM e auditar o foco (anel e brilho).
- **Por quê:** substitui os scripts soltos usados nas conferências de interface desta sessão. A skill local `teste-visual` (em `.claude/`, fora do git) explica o uso e as armadilhas.

## 2026-10-29 — Perfil num drawer, no lugar do menu do avatar

- **Pedido do usuário (print do guia de perfil do Xbox):** o menu suspenso do avatar do rail virou um drawer à esquerda, flutuante como o menu de pausa (`floatingDrawer`, agora exportado de `styles/xbox.ts`).
- **`ProfileDrawer`:**
  - banner no topo com a prop `bannerUrl`, que no futuro virá da rede social; sem ela, as cores do tema (degradê do destaque para a cor de marca);
  - avatar de 120 px (o `Avatar` do Fluent só aceita a escala 20…128) metade sobre o banner, com nome e bio;
  - ações embaixo: Meu perfil, Conquistas, Rede e Status (desabilitados, como no menu) e Sair.
- **B do controle:** com um drawer ou modal aberto fora do jogo, o B manda Escape para o foco dentro da superfície, e o Fluent fecha o painel como no teclado. Antes ele voltava a página por trás do painel. O onboarding (que também é modal) continua voltando um passo.
- **Conferido** com o `scripts/ui-render.py` nos temas ReEmu e claro: drawer de 24 a 424 × 24 a 744 (1366×768); o B fecha e a rota não muda (`#/library`).

## 2026-10-30 — Proporção da imagem e widescreen 16:9

- **Pesquisa:** `libretro.h` ("A frontend may ignore this setting" em `aspect_ratio`), proporções do RetroArch (`video_defines.h`, só leitura; GPL, nada copiado) e documentação dos cores.
- **Vulkan e OpenGL não dão widescreen real ao frontend:**
  - `VkViewport` e `glViewport` só mapeiam as coordenadas normalizadas para o framebuffer ou a janela (a especificação fala em deslocamento e escala, e não trata de projeção);
  - `VK_EXT_swapchain_maintenance1` define como uma imagem pronta é apresentada numa surface de outro tamanho;
  - `glBlitFramebuffer` só copia com filtro nearest ou linear.
  - Nenhum desses muda o que o core desenha: mudar o viewport só estica. A cena extra sai da projeção do jogo, ou seja, das opções do core. Conclusão por leitura das páginas; elas não tratam do caso de um frontend libretro.
- **Proporção (`aspect_assignments`, migração 0018; `AspectRepo`):** Do core, 4:3, 16:9 ou Tela cheia, em cascata jogo → plataforma → todos. `AspectMode` no `FrameProcessor`, usado na surface nativa e no cabeçalho do canvas. Na aba Emulador (`GameImageOptions`); vale na hora.
- **Widescreen:** interruptor por jogo, só para cores com a opção declarada (`lib/widescreen.ts`); grava a opção do core no jogo. Ficam de fora as opções que só esticam.
- **Integer scaling (vídeo nativo):** altura em múltiplo inteiro e largura pela proporção de exibição (`integer_scale_rect`). Antes usava a largura crua do core e deformava cores de pixel não quadrado.
- **Moldura:** sai quando a imagem é larga (a partir de 16:10) e mais de 15% mais larga que a janela da moldura, para não tirar as feitas para 16:9, como as de PSP. O aviso vai para o sino (`wide-bezel-off`), nunca por cima do jogo.
- **Testes:** `aspect_mode_parse_and_integer_rect`, `crates/db/tests/aspect.rs` e `widescreen.test.ts`. O `split_decoration_sends_game_only` passou a usar um quadro 4:3. Uma execução do binário de testes do app caiu com `STATUS_ACCESS_VIOLATION`, sem repetir em 5 execuções seguintes (causa não identificada).
- **Não testado com jogo real:** o efeito das opções em cada core. As chaves de Beetle, SwanStation, bsnes-hd e PCSX2 vieram de texto nas DLLs; se o core não declarar a chave e o valor, o interruptor não aparece.

## 2026-10-30 — Interruptor de widescreen liga também os patches do Flycast

- **Teste do usuário:** o hack genérico funcionou (`AR 1.778`), mas o Jet Set Radio manteve faixas pretas na área 4:3 e o KOF XI revelou áreas sem cenário.
- **Mudança:** no Flycast, o interruptor liga `reicast_widescreen_cheats` (patches por jogo, `core/cheats.cpp`, com o Jet Set Radio USA, PAL e JP na lista) e `reicast_widescreen_hack`. Só fica ligado quando as duas estão ligadas.
- **Base (leitura do código do Flycast, GPL, nada copiado):** com patch ativo o core usa `ScreenStretching` 134, e o trecho do mouse/pistola em `libretro.cpp` só considera `Widescreen` com ele em 100. Isso sugere que os dois não se somam. Não verificado em jogo.

## 2026-10-30 — Flycast: patch e hack de widescreen se somam

- **Medido no teste do usuário (Jet Set Radio PAL):** com patch e hack ligados, o core declarou `AR 1.787` e depois `2.382` (1,787 × 4/3), e a imagem saiu com faixas pretas. A nota anterior, de que os dois não se somavam, estava errada: era dedução da leitura do código.
- **Correção:** o interruptor controla só `reicast_widescreen_cheats` e, ao ligar, devolve `reicast_widescreen_hack` ao padrão naquele jogo. Com os dois ligados ele aparece desligado, para corrigir com um toque.
- **Limite:** o ReEmu não sabe quais jogos têm patch. Nos que não têm, o interruptor não muda nada; o hack genérico fica na lista de opções do core, e a dica da tela explica isso.

## 2026-10-30 — Presets de dedither testados na GPU

- **Teste novo:** `field_dedither_effect` (ignorado, precisa do pacote). Quadro sintético com xadrez de 1 pixel, Bayer 4×4 e uma borda dura; mede quanto do padrão resta em relação ao `plain`, a largura da borda e a média.
- **Resultado (RTX 3060; xadrez/Bayer restantes):** `checkerboard-dedither` 0%/25% (média sobe de 128 para 136 no xadrez), `sgenpt-mix-multipass` 0%/25% (idem), `ps1-dedither-boxblur` 0%/26%, `mdapt` 0%/31%, `jinc2-dedither` 0%/41%, `gdapt` 0%/45%, `sgenpt-mix` 0%/47%, `cbod_v1` 0%/100%. Borda dura preservada em todos esses.
- **Limite:** padrão sintético; a qualidade em jogo real não foi avaliada.

## 2026-10-30 — Aviso de atualização dos cores

- **O plano inicial não funcionava.** A ideia era comparar o CRC32 da DLL instalada com o código do `.index-extended`, que é o CRC da DLL dentro do zip. Medido com 127 DLLs de 08/10: as 127 diferem, inclusive o snes9x, cujo último commit (19/09) é anterior à DLL. O buildbot recompila quase tudo toda noite e a DLL grava a data da compilação (8 a 10 bytes diferentes em binários do mesmo código). O tamanho também não serve: o vecx mudou de commit sem mudar de tamanho.
- **O sinal usado:** o commit em `library_version` contra o HEAD do repositório, mais a data do índice maior que a da DLL. A data evita aviso eterno quando o HEAD anda e a compilação não (MAME: última compilação em 16/10). O HEAD vem de um `ls-refs` do protocolo Git v2 (documentação oficial do Git: gitprotocol-v2 e gitprotocol-http), ~50 bytes por repositório.
- **Tabela core → repositório (`core_updates.rs`):** 85 cores, cada um conferido: o commit instalado era o HEAD (58) ou o HEAD estava dentro da DLL noturna (27). Ficaram de fora 15 em que o HEAD não está no binário noturno (outro branch ou repositório), os que não declaram commit (ex.: `fixnes`, `amiberry`) e 2 cujo repositório não foi achado. Esses não recebem aviso, e o aviso errado seria pior. Ninguém é atualizado sozinho.
- **Conferido só no Windows:** no Linux, confirmei que o código do índice é o CRC da biblioteca no `stella`; a tabela vale por repositório, mas não medi o aviso em Linux e macOS.
- **Volta:** o buildbot só tem a última compilação. Atualizar guarda a DLL anterior em `cores/previous/` (uma por core) e a tela ganha "Versão anterior", que troca as duas. Mover funciona com a DLL carregada; sobrescrever, no Windows, não.
- **Interface:** selo e botão em Configurações › Cores, "Atualizar N cores" e o aviso no sino, que abre essa tela. Nada aparece durante o jogo: a checagem vive no `AppShell`.

## 2026-10-30 — Plano da experiência de console

- **Plano:** `docs/ai-context/18-experiencia-console-tv.md`, com 9 etapas e a comparação com o Xbox. Nada foi implementado.
- **Medido:** em 1080p, o texto principal do ReEmu tem ~20 px contra os 30 px recomendados pela Microsoft para TV. No PC, o zoom encolhe tudo em janelas pequenas (8,2 px em 800×600), e o layout aguenta sem esse zoom.
- **Decisão corrigida:** a ideia de "uma interface só" virou mesmos layout e componentes, com perfis de densidade TV e PC. Elevação, layout e interações espelham o Xbox em todos os perfis, por pedido do dono do projeto.
- **Pendente:** capturas do console para a etapa 0; os valores de elevação e animação não estão em nenhuma fonte encontrada.

## 2026-10-30 — Plano unificado de robustez e frontend

- **Plano:** `docs/ai-context/19-plano-unificado.md`, com 9 fases, riscos, portão de desempenho e mudanças que exigem aviso. Nada foi implementado.
- **Correção:** o isolamento em processo filho não vale para cores Vulkan, que rodam no processo do app. Isolá-los ficou fora do plano pelo risco e pelo custo.
- **Achado:** a CI só faz `cargo check` cruzado para Windows e não executa os testes de GPU (28 ignorados em `gpu/tests.rs`).
- **Regra do dono do projeto:** mudança estrutural em core, Vulkan ou OpenGL exige aviso antes de começar.

## 2026-10-30 — Etapa 0: leitura dos vídeos do Xbox

- **Fonte:** 4 vídeos em 360p em `videosxbox/`, fora do git; quadros extraídos com o Chrome em modo headless, sem instalar ffmpeg.
- **Medido:** o card em foco na Home do console fica ~1,65× maior, empurra os vizinhos e leva ~120 a 160 ms. A elevação vem de tamanho, contorno e fundo escurecido. Detalhes em `docs/ai-context/18-experiencia-console-tv.md`.
- **Limite:** tempos de abertura do guia e dos menus e sombra fina não puderam ser medidos.

## 2026-10-30 — Revisão do plano de frontend

- **Decisão do dono do projeto:** o frontend atual fica, com o layout do app Xbox para Windows. Os menus seguem as configurações do console, por serem as mais confortáveis com controle.
- **Fora do plano:** card que empurra os vizinhos, Home no estilo do console e guia global.
- **Processo:** cada etapa fica só local; commit e push depois do teste e da aprovação dele.

## 2026-10-30 — Fase 0: medir e proteger

- **Desempenho:** `scripts/perf-capture.ps1`, `scripts/perf-report.py` e `docs/perf/README.md`. A captura usa o terminal porque o `perf core` sai no stderr do processo do core e não entra no `ReEmu.log`.
- **CI:** job `windows-tests`, com `cargo test --workspace` em Windows real. O job anterior só conferia se compilava.
- **Fumaça do catálogo:** passa a conferir a tabela do aviso de atualização; falha se o repositório não responder ou o core parar de declarar o commit.

## 2026-10-30 — Primeira captura de desempenho (não usada como referência)

- **Validou o medidor:** o relatório leu o log real; as medianas ficaram estáveis, com o p99 a menos de 0,1 ms do intervalo médio.
- **Por que não vale como referência:** o link do core-host falhou e os jogos rodaram com o binário antigo; os cenários ficaram trocados (Flycast usou Vulkan, PPSSPP usou OpenGL) e o cenário `software` estava com shader.
- **Correção:** o relatório agora mostra core, render e shader de cada trecho e recusa sessão com core-host desatualizado; a captura roda sem compilação incremental.
- **Correção de uma afirmação do plano:** no Windows, core Vulkan roda no processo filho (C3c); a rota dentro do app é o padrão só no Linux. Confirmado no `session.rs` e no log.

## 2026-10-30 — Referência de desempenho

- **Medida:** `docs/perf/baseline.json`, com o core-host atual, RTX 3060 e tela 4K. Todos os cenários ficaram no ritmo do alvo, com o p99 a no máximo 0,01 ms da média.
- **A observar:** o Flycast com Vulkan teve picos de ~150 ms no `retro_run` (0,22 quadro atrasado por segundo). A causa não foi investigada.

## 2026-10-30 — Fase 1: tipos gerados e erros com código

- **Tipos:** 36 tipos do `tauri.ts` passam a vir do Rust, por `ts-rs` 12 (documentação em docs.rs). O crate só entra em `cargo test`, então o app publicado não muda. A CI falha se `lib/bindings` estiver desatualizado no commit.
- **Por que não `tauri-specta`:** para Tauri 2 ele só tem versão candidata, presa a uma versão exata do `specta`.
- **Comparação campo a campo:** os tipos escritos à mão batiam com o Rust; só quatro tinham uniões que o gerador não conhece, restauradas com `#[ts(type)]`.
- **Comandos:** `lib/commands.test.ts` falha se o frontend chamar comando não registrado. Os parâmetros continuam sem conferência.
- **Erros:** `app_error.rs` devolve código e texto em carregar jogo e nos comandos de cores. Sem código, valem as regras de texto de `lib/errors.ts`. O `load_game` antes passava o erro por `String(e)` na tela do jogo; agora mantém o objeto.

## 2026-10-30 — Download sem internet e ícone de rede

- **Causa principal:** sem internet, o React Query pausava a operação no modo padrão `online`, sem chamar o backend e sem erro (documentação de Network Mode do TanStack Query). Agora o modo é `always`, porque os comandos do Tauri são locais; isso vale para todas as telas.
- **Segunda causa:** o cliente HTTP não tinha limite de tempo, e o padrão do `reqwest` é não ter nenhum (documentação de `ClientBuilder` em docs.rs).
- **Correção do HTTP:** 15 s para conectar e 30 s entre leituras. Não há limite total, para não interromper core grande em rede lenta. Vale para todos os downloads que usam `http::client()`.
- **Ícone:** ao lado do relógio, a partir de `navigator.onLine`, sem consultar nenhum servidor. Ele mostra se o sistema tem rede, não garante que a internet responde.

## 2026-10-30 — Botão de opções do controle

- **Problema:** o menu do card abria no canto da tela, porque o evento sintético não levava coordenadas, e o B voltava a página em vez de fechar o menu.
- **Correção:** o evento leva o centro do item em foco, e o B fecha menu e popover, incluindo o sino, antes de drawer e modal.
- **Ícone de rede:** Wi-Fi do Fluent. O app não sabe o tipo de conexão, então o desenho vale também para cabo.

## 2026-10-30 — Fase 2: controle sem becos sem saída

- **Camadas:** o foco fica dentro do menu, popover, modal ou drawer aberto (`focusNav.ts`), e o B fecha a camada de cima. Sem camada, o B no Início não faz nada; sem histórico, volta ao Início.
- **Barra lateral:** só se entra e sai dela na horizontal; descer no fim do conteúdo saltava para o sino.
- **Seletor e slider:** A entra no ajuste, as setas mudam o valor, A ou B saem. É o "focus engagement" da Microsoft (Gamepad and remote control interactions). `click()` não abre um `<select>` nativo, e as setas prendiam o foco.
- **Botões:** LB/RB trocam abas em toda parte, LT/RT pulam cerca de uma tela e View leva o foco à barra lateral e de volta. Pulsos novos em `input-desktop`, só para menus, sem mudar a entrada do jogo.
- **Slider de HDR:** não declarava o passo e arredondava para 10 nits, então cada toque (+1) voltava ao mesmo valor. Agora tem `step={10}`, e o ajuste por controle cruza qualquer slider em cerca de 50 toques.
- **Foco:** memória por tela ao voltar e foco inicial ao entrar, só com controle ou setas em uso (`useFocusMemory.ts`).
- **Dicas:** dependem do item em foco e da camada aberta (`useNavHints.ts`).
- **Mouse e controle:** com o controle em uso, somem cursor, hover e botão Voltar; mexer o mouse, clicar ou rolar traz de volta.
- **Teclado virtual:** campos numéricos abrem o teclado, e a camada de símbolos ganhou `@ _ \ # $ % = " * ; [ ]`.
- **Não testado:** controle físico (LT, RT e View reais); os testes no navegador simulam os pulsos.

## 2026-10-30 — Capturas de referência do Xbox

- **Fonte:** imagens enviadas pelo dono do projeto, em `docs/design/screenshots/referencia-xbox/`, fora do git, porque algumas têm conversas e dados de terceiros.
- **Registro:** medidas e padrões no doc 18, etapa 0. Servem de base para as configurações, o teclado virtual e o drawer de perfil.

## 2026-10-30 — Fase 3: escala igual à do app Xbox

- **1ª versão, desfeita no teste do dono do projeto:** perfis TV e PC, com texto de 21 epx e controles de 44 epx na TV, a partir dos 30 px da Microsoft ("Designing for Xbox and TV"). Na largura de 2000, a barra lateral foi de 107 no app Xbox para 150, e o texto de ~22 para ~30.
- **Decisão:** as capturas mostram as mesmas proporções em janela e no modo Xbox, e o layout de referência do projeto é o do app. Uma escala só: `zoom = max(1, min(L/1280, A/720))` vezes a preferência. A base era 1366×768 e deixava tudo ~6,5% menor que as capturas; a de 1280×720 fica a até 3%. O conteúdo chegou a ficar centralizado com 1000 de largura lógica, como nas capturas, mas o usuário pediu menos espaço lateral no teste: voltou à margem da página (47 lógicos), em todas as telas, e o alinhamento da topbar pedido em 2026-10-11 se mantém.
- **Janela menor que 1366×768:** o zoom para em 1 e a tela se reorganiza, sem encolher o texto. Busca que encolhe, carrossel mais baixo em tela baixa e a linha de Shaders que quebrava foram mantidos.
- **Margem da TV:** opcional, só em tela cheia, 0 por padrão; os itens recuam e os fundos vão até a borda.
- **Vídeo:** a janela nativa usa o tamanho físico da janela do app e o `<canvas>` mede em pixels do dispositivo, então nenhum depende do zoom pela leitura do código.
- **Desempenho (2026-10-31, `perf-report --compare` contra a referência da fase 0):** dos 28 valores, só o `run_med` do Vulkan foi marcado como pior: 4,33 → 4,95 ms, com ritmo de quadros (`int_med`, `int_p99`), `render_med` e perdidos dentro do limite. A fase 3 não mexeu em código nativo. O mesmo `run_med` caiu de 1,2 para 0,64 ms no cenário de shader, sem mudança relacionada, então a causa provável é variação da cena jogada; não verificada, porque houve uma só captura. Abrir e fechar o menu de pausa e trocar de jogo não foram medidos.

## 2026-10-31 — Fase 4, primeira parte: blocos nas Configurações

- **Coluna de categorias:** testada e removida a pedido do usuário; troca-se de seção pelo hub. O caminho do topo fica só para mouse e teclado: com o controle, o foco entra direto nas opções e B volta.
- **Blocos:** `Switch` para efeito imediato (Fluent 2, Switch › usage). O seletor usa `Menu` com `MenuItemRadio` e `coverTarget` para abrir sobre o bloco; o uso do Menu no Fluent 2 sugere `Dropdown` para coletar dados, mas só `role="menu"` já é camada na navegação por controle.
- **Barra de dicas:** desfoque por trás, mantendo a transparência pedida em 2026-10-11, e folga no fim das listas das Configurações. No hub, ela segue sobre o pé do card Sistema, como pedido na mesma data.
- **Ícones A, B, X e Y:** `react-icons` 5.7 (Tabler, MIT), pedido do usuário. O pacote não tem LB, RB, LT e RT, que seguem como pílulas.
- **Pulo dos cards ao entrar na Biblioteca:** `useShelfCapacity` media em `useEffect`, depois da pintura; o 1º quadro saía com 183 px e o seguinte com 207,6. Com `useLayoutEffect`, a medição quadro a quadro mostra só 207,6.
- **Barras de rolagem:** regra única em `index.css`, com o estilo de Início e Meus jogos, no lugar das cópias por componente (pedido do usuário).
- **Fim da fase 4:** HDR, Metadados e Plano de fundo também passam a usar blocos; o slider fica dentro do bloco, com o foco contornando o bloco inteiro, como nas capturas do console. O ajuste dos sliders numa tela HDR real não foi conferido por mim.

## 2026-10-31 — Fase 5, primeira parte: menu do jogo e página do jogo

- **Menu do jogo:** `Dialog` centralizado, com o nome no topo, ícone e texto em cada item e o primeiro em foco, como nas capturas do console. O `Dialog` não devolvia o foco vindo do controle, então o card o recupera ao fechar.
- **Erro ao abrir um jogo:** a mensagem passa a ficar num painel.
- **Página do jogo (pedidos do usuário):** abas centralizadas no mesmo card do conteúdo, aba Conquistas ainda sem dados, sem sombra de texto e com escurecimento de 25% na arte de fundo.
- **Só este jogo:** Emulador, Shader e proporção da imagem deixam de editar core, plataforma e todos os jogos. Os valores já gravados continuam valendo por herança; o ajuste geral fica para um componente nas Configurações (`TASKS.md`).
- **CI:** um job falhou por falta de disco no servidor; o cache do GitHub Actions foi limpo a pedido do usuário.
- **Configurações do core:** nova tela em Configurações › Cores, com informações e opções para todos os jogos do core; o ajuste do jogo tem prioridade. As opções só aparecem depois da primeira execução, porque é ao carregar um jogo que o ReEmu as grava. O usuário decidiu manter assim, com um aviso na tela, em vez de capturá-las sem jogo pelo `--probe`.
- **Menu de pausa e avisos:** as ações do menu de pausa mostram o nome, porque na TV não há tooltip. Os avisos usam a superfície dos menus e ficam abaixo da barra superior, sem cobrir o relógio.
- **Fontes como no dashboard do Xbox Series:** título em DIN (Bahnschrift, identificada pela aparência) com seção em negrito e página em regular; corpo, botões e nomes de jogo em regular; só a aba ativa em negrito. Padrão em `18-experiencia-console-tv.md`.
- **Cards das subcategorias:** dividem a largura útil em partes iguais.

## 2026-10-31 — Fase 5, parte 3: biblioteca grande, opções de core, presets e sino

- **Lista grande:** a partir de 120 jogos, `VirtualGrid` só mantém no DOM o que está perto da tela. Com 3.000 jogos simulados, abrir a plataforma caiu de 1.882 para 113 ms e mover o foco de ~95 para 2–3 ms. Inclui pulo por letra e aviso de busca ativa.
- **Opções de core:** blocos no padrão de Sistema › Opções. Descrições e categorias declaradas pelos cores não são guardadas; aproveitá-las mexe no carregamento do core e no banco, e exige aviso antes.
- **Presets:** Desempenho, Normal, Qualidade e Personalizado na aba Emulador, ainda sem configuração. Só Personalizado mostra as opções, e a escolha fica no armazenamento local.
- **Sino:** abre um drawer no padrão do perfil.
- **Barra superior:** continua transparente ao rolar, por decisão do usuário.

## 2026-10-31 — Fase 5, parte 4: entrada de dados

- **Navegador de arquivos:** com o controle, a escolha de pasta ou arquivo abre `FilePicker`, com o comando `browse_dir`, que só lista nomes. Com mouse e teclado, segue a janela do sistema.
- **Teclado virtual:** mostra o texto digitado, tem cursor em LB/RB, troca de camada em LT/RT e tecla conforme o idioma. Sugestões de palavras ficaram de fora: exigiriam dicionários por idioma e ajudam pouco em nomes de jogos e pastas.

## 2026-10-31 — Fase 7: acabamento e diagnóstico

- **Sons e movimento:** sons de navegação gerados na hora, só nos menus, e opção de reduzir movimento, ambos em Sistema › Opções.
- **Diagnóstico:** gerado só sob pedido, em arquivo local, sem a pasta do usuário nem valores de campos sensíveis. O log do app passou a ser gravado também na versão instalada.
- **Decisões:** resumo em `docs/decisoes.md`.
- **Fase 6:** extração adiada, porque nenhum dos arquivos precisa mudar agora.

## 2026-10-31 — Fase 8, item 1: divisão de `gpu/mod.rs`

- **Mudança:** só movimentação de código para `surface.rs`, `process.rs`, `interop.rs`, `presets.rs`, `vblank.rs` e `readback.rs`; `mod.rs` caiu de 2.833 para 1.337 linhas. Nenhuma decisão de GPU foi alterada, então não houve consulta nova à documentação.
- **Desempenho:** Soulcalibur (Flycast, Vulkan), ~5 min em cada versão: desenho de 1,46 ms nas duas, core de 3,80 ms sem a divisão e 4,10 ms com ela, atrasos de 0,424/s e 0,282/s. Sem sinal de perda. Uma captura anterior da mesma versão deu 1,76 ms e 0,489/s, o que mostra a variação entre capturas; o limite de 2% do portão fica sensível demais para uma captura só.
- **Item 2, primeira metade:** mapa das travas de `session.rs` em `20-mapa-travas-session.md`, sem alterar código. O restante do item e o item 3 ficam parados até haver motivo.
- **Patch widescreen 16:9:** novo nome da opção, com explicação de uma linha.

## 2026-11-01 — Primeira predefinição real: PPSSPP

- **Decisão:** Desempenho e Qualidade gravam nas opções do jogo, Normal limpa essas chaves, e o botão marcado vem dos valores salvos. Só aplica opção e valor que a versão instalada oferece. Core sem predefinição mostra só Personalizado.
- **Base:** `libretro/libretro_core_options.h` do PPSSPP e docs.libretro.com/library/ppsspp. A resolução e os filtros afetam a GPU, mas passam pelas opções do próprio core, sem mudança no ReEmu. Valores ainda não testados em jogos reais.

## 2026-11-01 — Controle de colaboradores e de releases no GitHub

- **Entrada na `main`:** regra `main protegida` com pull request, revisão do dono (`CODEOWNERS`), os 4 jobs do CI, conversas resolvidas e merge em squash. O administrador pode ignorá-la, para seguir enviando direto.
- **Fork:** todo colaborador externo precisa de liberação para rodar o CI.
- **Build:** tags `v*` só pelo administrador, e os jobs de `release.yml` esperam a aprovação no ambiente `release`, restrito à `main` e às tags `v*`.
- **Segredos:** em conta pessoal, colaborador tem escrita e poderia ler segredos do repositório com um workflow em outra branch. Por isso a chave de assinatura deve ficar só no ambiente `release`.

## 2026-10-31 — Entrar com Alvanista, trazido do PR #1

- **Origem:** núcleo e telas do PR #1, de Edward Facundo (Tellurian), trazidos para o `main` atual em vez do merge, de comum acordo com o autor. A PR pode seguir aberta para os extras.
- **Mudanças em relação à PR:** tokens só no chaveiro, sem reserva no SQLite; sem a adoção de bancos de pré-lançamento; nova falha `keyring`, que revoga os tokens emitidos.
- **Sem sessão:** o app não lê o chaveiro nem acessa a rede.
- **Meu perfil (`/perfil`):** vinda da `main` do fork. Topo com capa, nível, plano e título; "No ReEmu" com tempo jogado, jogos, sistemas e favoritos; jogados recentemente; mais jogados; seus momentos; "No Alvanista" com o cartão do `/me`, ou o convite; e a conexão. O "Meu perfil" do drawer leva para ela, e a edição local segue em Configurações › Perfil.
- **Regras da conta:** o espelho sai ao começar uma sessão; um `/me` sem cartão só mantém o guardado da mesma conta; leituras em voo são descartadas ao conectar e desconectar. `alvanista_open_site` só abre `edit` e `apps`.
- **Adaptações da página:** sem o aviso de armazenamento inseguro, sem bordas nos cards, sem negrito fora dos títulos e sem sombra de texto, conforme o padrão atual.
- **Ajustes de interface:** explicação curta do integer scaling; botões de predefinição do jogo com o fundo dos seletores de core e sem cor na borda; título "Tela" na primeira linha de Configurações › Opções.
- **Depois da aprovação:** drawer de perfil no modelo do guia do Xbox (capa no topo, badges, lista só de texto) e remoção do cartão de conexão do Meu perfil; desconectar fica em Configurações › Perfil.
- **Teste de migração:** `crates/db/tests/migration_alvanista.rs` leva um banco de antes da 19 até a 19 sem perder dados.
- **Licenças:** `scripts/licenses-summary.mjs` passou a rodar no Windows. A autorização do símbolo do Alvanista está pendente por escrito (`THIRD_PARTY_NOTICES.md`).

## 2026-11-03 — Release v0.1.11

- **Pedido do usuário:** publicar a versão 0.1.11.
- **Versão:** 0.1.10 → 0.1.11 em `Cargo.toml` (workspace), `tauri.conf.json` e `package.json`; o `Cargo.lock` mudou só nas versões dos 12 crates do workspace.
- **Antes da tag:** o CI do `main` (commit `0c905bb`) passou nos quatro jobs, e o build manual do `release.yml` na `main` (run 41647706613) saiu com os quatro instaladores assinados pela chave nova.
- **Primeira versão com a chave de assinatura nova** (`B6070D7C1CFAAE82`): quem tem a v0.1.10 ou anterior não recebe esta versão pelo auto-update, porque o app antigo confere com a chave antiga, e precisa instalar à mão uma vez. As notas da Release avisam no topo.
- **O que entra, desde a v0.1.10:** experiência de console (fases 0 a 7 do plano unificado: controle sem becos sem saída, escala do app Xbox, blocos nas Configurações, página e menu do jogo, biblioteca grande, navegador de arquivos e teclado virtual, sons e reduzir movimento, diagnóstico); predefinições por core (PPSSPP com valores próprios, os outros só com resolução); proporção da imagem e widescreen por jogo; aviso de atualização dos cores; Entrar com Alvanista e Meu perfil; drawer de perfil; ícone de rede e downloads sem travar sem internet; foco dos botões sem restos no WebKitGTK; X de fechar só sem controle.

## 2026-11-06 — Release v0.1.12

- **Pedido do usuário:** iniciar a build da nova versão.
- **Versão:** 0.1.11 → 0.1.12 em `Cargo.toml` (workspace), `tauri.conf.json` e `package.json`; o `Cargo.lock` mudou só nas versões dos 12 crates do workspace.
- **Testes antes da tag (Windows, esta máquina):** `cargo test --workspace` com 379 ok; 13 testes de GPU ignorados (WGL, Vulkan, interop win32) ok; do pacote de shaders, 4 de 5 ok — o `field_render_real_presets` cai no Mega Bezel (`MBZ__0__SMOOTH-ADV-GLASS__GDV-NTSC`: TDR, device perdido e pânico no `Device::poll` do wgpu), o problema já registrado em 2026-10-29.
- **O que entra, desde a v0.1.11:** drawer de notificações no estilo do app Xbox; lista e prévia de shaders na altura do card; brilho do foco alinhado ao anel; Gerenciar biblioteca em tela cheia, com a lista no estilo da de Cores; botões de Cores, da biblioteca e das molduras com fundo e sem borda; selos Vulkan (vermelho) e OpenGL (azul) preenchidos; anel do plano do Alvanista no avatar; dependências de segurança (zip 9.3.0, rustls 0.23.46, vitest 5.1.0).

## 2026-11-12 — Análise do projeto: primeiras correções

- **Pedido do usuário:** analisar o projeto inteiro e propor mudanças; aprovou começar pelos itens 1 a 5 da lista.
- **Log em release era alarme falso:** o `tauri-plugin-log` já entra em todos os builds desde o commit `0d31663`; a nota de 2026-10-29 ficou corrigida.
- **`AppErrorBoundary`** (`components/AppErrorBoundary.tsx`) envolve o `FluentProvider` em `App.tsx`: um erro de render fora das rotas (tema, provedores, casca) mostrava página em branco sem log. O fallback é HTML puro (o tema pode ser a causa), registra pelo `js_log` e oferece recarregar. As rotas continuam com o `RouteError`.
- **`ui-smoke`** espera o 1º render (até 15 s; o Vite compila na 1ª rota) e acusa raiz vazia ou tela de erro. Fecha o item de 2026-10-31 do TASKS.
- **SQLite** (`crates/db/src/pool.rs`): `journal_mode=WAL`, `synchronous=NORMAL` e `busy_timeout` de 5 s (SQLite, "Write-Ahead Logging" e "PRAGMA busy_timeout"; sqlx 0.8 `SqliteConnectOptions`). Antes de uma migration pendente, `VACUUM INTO '<banco>.db.bak'` guarda uma cópia íntegra; se a cópia falhar, a migration segue como antes. Testes: `file_path` da URL e abrir/copiar/reabrir um banco em arquivo.
- **Fumaça do catálogo:** `stella_libretro` e `stella2023_libretro` viram "conhecido" só no Windows (`KNOWN_BROKEN_WINDOWS`), para o job semanal voltar a ficar verde e acusar só regressão nova. A causa segue no TASKS.
- **`oxlint` zerado:** `useBlobUrl` (ShaderPreview) derivado com `useMemo` em vez de `setState` no efeito; o `FilePicker` guarda quem tinha o foco no `ask` do store em vez de ler um ref no render; o teclado na tela zera o cursor ao abrir com o padrão de ajuste no render.

## 2026-11-12 — Dependências: Dependabot para cargo e npm, `cargo audit` no CI

- **Dependabot** passa a cobrir `cargo` (raiz), `npm` do app e do site, além das actions; patch e minor agrupados num PR por ecossistema por semana. O `tauri-plugin-updater` 2.14.1 fica ignorado (prende o `windows` 0.61; TASKS).
- **`cargo audit`** (RustSec, `rustsec/audit-check` v2 fixado pelo hash) achou 13 vulnerabilidades no `Cargo.lock`, contra 4 alertas do Dependabot. Sete saíram com `cargo update` dentro do semver: `quinn-proto` 0.11.19, `ringbuf` 0.5.3, `rustls-webpki` 0.103.17, `webpki-roots`/`webpki-root-certs` 1.0.12, `rustix` 1.1.6, `tokio` 1.54.1. As seis restantes ficam ignoradas no job com o motivo (zip 4.6.1 do updater; `libsqlite3-sys` sem versão que o sqlx aceite; `rsa` só no lock). `cargo check --workspace --all-targets` e a suíte passaram com o lock novo.

## 2026-11-12 — Erros com código em todos os comandos

- **Antes:** 71 dos 116 comandos Tauri devolviam `Result<_, String>`; só `load_game` e os de cores usavam o `AppError` da Fase 1. Sem código, a interface só tinha as regras de texto (`lib/errors.ts`) para dizer o que fazer.
- **Agora:** todo comando em `commands/*.rs` devolve `AppError`. O `From<String>` já existente manteve os corpos, e os `map_err(|e| e.to_string())` viraram `map_err(AppError::from)`, com conversões novas para `DbError`, `RepoError` (Corrupt → `corrupt`), `ScanError`, `SaveError` (NotFound, NoCore e o código novo `saveStateIncompatible`, que já tinha regra na interface), `serde_json::Error` (`corrupt`), `reqwest::Error` (`offline`/`rateLimited`/`notFoundRemote` por `from_http`) e `tauri::Error`. Assim disco cheio, sem permissão, arquivo que sumiu e rede fora chegam com o código certo em vez de depender do texto.
- **Interface:** dois pontos liam o erro com `String(e)` e virariam `[object Object]`: a checagem de `ss_dev_login` em `RomDetail` e o erro do `UpdateDialog`; os dois passaram a usar `errorText(e)`. `ErrorCode.ts` regenerado pelo ts-rs; `tsc -b` confere que todo código tem regra.
- **Ficam como `String`** os comandos fora de `commands/` (`alvanista/mod.rs`, `appearance.rs`, `updates.rs`), que a interface já trata pelo texto.

## 2026-11-13 — Telas sob demanda e versões do Tauri

- **Rotas sob demanda** (`router.tsx`, `lazy` do React Router 7): página do jogo, conquistas, perfil, configurações (casca e as 13 telas), onboarding e a tela de jogo baixam o próprio código na primeira visita; a casca, a Início e a Biblioteca (com a de plataforma) ficam no pacote inicial. Enquanto o módulo chega, a tela anterior continua visível. O pacote principal caiu de 1.517 kB para 1.281 kB (−16 %), em 41 arquivos; a maior parte do resto é o Fluent UI, compartilhado por todas as telas. `ui-smoke` em todas as rotas e as rotas com `section` abertas no navegador de teste sem erro.
- **Tauri:** o 2.12.5 já é a última versão estável (a 3.0 está em alpha). Há patch novo em `wry` 0.57.2, `tauri-plugin-log` 2.10.2 e `tauri-plugin-updater` 2.14.1, mas qualquer `cargo update` neles faz o resolvedor reorganizar a crate `windows` (0.62 → 0.61 em `gio`/`gtk`), e o `wgpu-hal` 30 deixa de compilar no Windows (`dx12/suballocation.rs`, tipos do `gpu-allocator`). Conferido aqui, nos três separadamente: o lockfile ficou como estava. É o mesmo bloqueio do item "zip 4.6.1 no auto-update" do TASKS.

## 2026-11-13 - Sincronização com o Alvanista, parte 1: a máquina

- **O que é:** com a conta do Alvanista conectada e um plano com sincronização (Collector ou acima), a máquina vira um aparelho do Cloud Save da conta, como o RetroArch e o Companion. Esta parte cria o aparelho e a tela; saves, states e configurações vêm nas partes 2 a 4.
- **Escopos:** o Entrar com Alvanista pede e guarda os escopos (`profile:read`, mais `saves` quando a pessoa liga a sincronização) e o `/me` diz se o plano tem sync (`entitlements.save_sync`). Sem o escopo `saves`, ligar abre o consentimento de novo antes de mandar qualquer dado da máquina.
- **Reconectar pedindo `saves` não revoga nada:** no Alvanista a concessão é uma por conta e app, todo token vale com os escopos dela, e revogar um par encerra todos os da mesma concessão e do mesmo `device_id` (`Revoke` → `RevokeFamily`), o par novo junto. O par novo só toma o lugar do guardado; o antigo vence sozinho. Se a troca é cancelada no meio ou o chaveiro recusa o par novo, ele é largado e a sessão que já existia segue. Pela página Sincronização, sem conta, o consentimento já pede `profile:read` e `saves` de uma vez.
- **Aparelho** (`sync/`: `api.rs`, `device.rs`, `mod.rs`): o token `asv_` fica só no chaveiro (conta `alvanista-saves`); no SQLite ficam o id, o nome e o que a tela mostra. O hardware vai junto (o mesmo de Sistema › Hardware), com texto de até 120 caracteres e sem caractere de controle, como o servidor exige.
- **Revogação:** desconectar do Alvanista revoga o aparelho antes do par do parceiro. Aparelho revogado, ou que sumiu da lista do site, aparece como removido, com "Ligar de novo"; pausado no site bloqueia renomear e sincronizar (o servidor responde 423).
- **Tela:** Configurações › Sincronização mostra esta máquina, o espaço usado, o que sincroniza (cada linha com "em breve" até a parte que a traz) e as máquinas da conta. Sem plano, "Ver planos" abre o site, e a volta à janela relê o estado, que confere o plano no `/me`. O card do Perfil na grade de Configurações deixa de ocupar duas colunas.
- **Erros:** os comandos de `sync/` seguem o padrão de `alvanista/` (`String` com código; `sync.err.*` na interface).

## 2026-11-13 — `PlayScreen` dividido

- **Antes:** 1.106 linhas num arquivo, com um componente de ~500 linhas (item 11 da análise).
- **Agora:** `PlayScreen.tsx` (129 linhas) só monta as partes, que ficam em `screens/play/`: `useLaunchInfo` (core e arquivo a abrir), `useGameSession` (carregar/descarregar, com o unload adiado do StrictMode, e os avisos de QuickSave/QuickLoad pelo atalho), `useCanvasVideo` (loops de fetch e de pintura, moldura e viewport dos shaders), `usePauseBackground` (camada opaca e print do jogo no vídeo nativo), `PauseMenu` (drawer com as abas, save states e rodapé), `LaunchScreens` (abertura, erro e "sem alvo") e `styles.ts`.
- **Uma correção no caminho:** o `ResizeObserver` que informa ao backend o tamanho do canvas (viewport dos shaders) dependia só de `[nativeVideo, deco]`; na 1ª execução o canvas ainda não existia (tela de abertura), e o efeito só voltava a rodar quando aparecia uma moldura. Sem moldura, o viewport nunca era enviado no modo canvas. Agora ele também depende do jogo estar carregado.
- **Conferido:** `tsc -b`, `oxlint`, 301 testes do frontend; no navegador de teste, jogo carregado com o canvas, menu de pausa com as 3 abas, save states e troca de aba pelo LB/RB, tela de erro e tela "sem alvo".

## 2026-11-13 — Save state: versão do core e teste na fumaça

- **Pedido do usuário:** depois da pergunta "a função save state é compatível com todos os cores?", fazer as duas correções propostas.
- **Versão do core no state:** migração `0020_save_state_core_version.sql` (`core_version TEXT`, NULL nos antigos). Ao salvar (menu, atalho e QuickSave), o ReEmu grava o `library_version` do core instalado (`core_loader_desktop::core_version`, a mesma espiada com cache de `discover_cores`). A lista de states traz `coreVersion` e `versionChanged`; com outra versão instalada agora, a página do jogo e o menu de pausa mostram o selo "Outra versão do core: pode não carregar" antes de carregar. Se o core recusar o state (`retro_unserialize` falso) e as versões forem diferentes, o erro diz as duas, com o código `saveStateIncompatible`. State antigo, sem versão, não acusa nada.
- **Fumaça do catálogo:** o `reemu-core-host --run` termina com `state_round_trip`: salva (A), roda 30 quadros, restaura A e salva de novo (B); o resultado (`ok`, `diferente`, `recusou`, `sem`) vai na coluna "jogo" e no resumo ("N salvaram e restauraram o estado"). Não reprova o job: serve de lista de quais cores têm save state. Amostra local (Windows): Snes9x, mGBA, Genesis Plus GX, FCEUmm e Stella 2014 `ok`; Gambatte restaura, mas o estado não volta byte a byte; PCSX ReARMed sem ROM de teste.
- **Conferido:** 520 testes Rust (inclui `version_changed` e a versão gravada/lida no banco), `clippy -D warnings`, `fmt`, `tsc -b`, 327 testes do frontend.


## 2026-11-13 - Sincronização com o Alvanista, parte 2: os game saves

- **O que é:** com a máquina ligada (parte 1), os game saves sobem e descem pelo Cloud Save da conta. Entram os saves que os cores gravam na pasta de saves (`.srm`, `.sav`, `.rtc`, `.fs`, `.eep`, `.fla`, `.mcr`, `.mcd`, `.bsv`, `.mpk`, `.ldci`, `.sram`), os cartões do PS2 (`pcsx2/memcards`, `core` `system/pcsx2/memcards`) e as VMUs do Dreamcast (`core` `system/dc`). Cartões e VMUs são saves da conta, que todas as máquinas veem.
- **Plataforma:** `sync/platform.rs` leva o sistema do ReEmu à plataforma do Cloud Save (`psx` → `ps1`, `snes`, `n64`...). Fliperama, Neo Geo CD e o que não tem par vão como `other`, a mesma do RetroArch. Uma linha `other` com o mesmo nome, vinda do RetroArch, é a mesma save.
- **Regra de três lados** (`sync/reconcile.rs`, pura): compara o arquivo local, a base (o que foi sincronizado por último, tabela `sync_base` da migração `0021_sync.sql`) e a nuvem. Mudou só aqui, sobe; mudou só lá, desce; mudou dos dois lados, vira conflito (`sync_conflicts`) e ninguém decide sozinho. Uma lápide sem base vale como ausente; uma base marcada como apagada vale como sem base.
- **Quando** (`sync/engine.rs`): ao abrir o ReEmu, a cada 10 minutos sem jogo aberto, ao ligar a sincronização ou os game saves, e em "Sincronizar agora". Antes de abrir um jogo, só os arquivos dele (no disco e numa leitura `filename=` por extensão, na hora), com 5 s de limite; passou disso, o jogo abre com o save desta máquina e um aviso diz. Ao fechar o jogo, o save dele sobe.
- **Nada é apagado:** o arquivo substituído vai antes para `<dados>/sync-backups/<data-hora local>/` (com `fsync`); nenhum save é escrito com um jogo aberto ou carregando; a base só avança depois do 2xx; arquivo de 0 byte não sobe nem desce; leitura da nuvem com erro nunca vale como lista vazia. Só os `*.sync-tmp` do próprio sync são varridos.
- **Save apagado no site:** o arquivo desta máquina vai para a pasta de resguardo e a página do jogo diz isso, com "Abrir pasta". Se esta máquina jogou depois, o conflito pergunta "Manter esta (sobe de novo)" ou "Aceitar a remoção".
- **Erros do servidor:** o 402 do plano (`required_quota: save_sync_enabled`) e o de cota cheia (o proxy do Alvanista devolve o 507 do GameKave como 402 com `required_quota: emu_saves_quota_mb`) são lidos pelo campo; cota cheia para os envios e mostra os números. 413, 422 e 400 num arquivo dão o nome dele na página, e ele só é reenviado quando muda. Um 401 sozinho não é revogação: a lista de aparelhos é relida.
- **Conta:** a base é da conta (AlvaID) que sincronizou. Outra conta zera a base e os conflitos, sem tocar em arquivo; sem saber a conta, a passada acaba `offline`.
- **Tela:** a página do jogo ganha a linha do save (sincronizado, ainda não enviado, conflito, apagado no site) com "histórico (N versões)"; "Jogar" pergunta antes de abrir um jogo em conflito. O histórico restaura qualquer versão, com o save de agora indo antes para a pasta de resguardo. Configurações › Sincronização ganha o interruptor "Game saves" (`sync.saves_enabled`, ligado por padrão) e o bloco Conflitos. Os diálogos usam o `FullscreenDialog`, com foco inicial e esquerda/direita entre as cartas.
- **Log:** nem o log nem a exportação de diagnóstico levam nome de save; os erros guardam um resumo da chave.
- **GameKave:** o limite de save de N64 passou de 64 KB para 512 KB (o `.srm` do mupen64plus-next e do parallel-n64 tem 296.960 bytes: EEPROM, quatro controller paks, SRAM e FlashRAM).

## 2026-11-14 - Sincronização com o Alvanista, parte 3: os save states

- **O que é:** os save states desta máquina sobem para o Cloud Save da conta como linhas do aparelho (`kind=state`), cada um com o `core` e a `core_version` que a main já grava desde `ea71242`. Os das outras máquinas aparecem na página do jogo e no menu de pausa e descem só quando o core e a versão batem, letra por letra.
- **Nome na nuvem:** `<nome da ROM>__slotN.state`, com o core em campo próprio (a identidade do GameKave já separa core e versão). O QuickSave do ReEmu é a vaga 0 e sobe como `slot0`. O nome é o mesmo do `.srm`, sem sanitizar: trocar não ASCII por `_` fazia dois títulos diferentes virarem o mesmo nome. A miniatura sobe como `<mesmo nome>.png`.
- **Subida** (`sync/engine/states.rs`): 3 s depois de salvar (uma rajada vira um envio só), ao fechar o jogo e nas passadas da parte 2. A passada dos states é separada da dos game saves e tem trava própria (`states_lock`): um state grande subindo não segura a checagem de antes de abrir um jogo, e uma falha dos states não apaga o relatório dos saves. Desligar os states, o sync ou pausar para a lista no próximo state.
- **Bytes com a versão certa:** a linha do state é lida antes e depois da leitura do arquivo; se o arquivo mudou durante a leitura ou é mais de 2 s mais novo que a linha, ele espera o próximo save. A versão que sobe é a da linha lida junto com os bytes.
- **Fica só aqui, com o motivo na vaga:** state sem versão registrada (gravado antes de `ea71242`), grande demais para a nuvem (o teto do 413 vale para os seguintes), recusado, apagado no site (não sobe de novo até "Enviar os states antigos também" ou um save novo; perder a base não o reenvia), ou com o nome igual ao de outra ROM. Configurações mostra quantos são.
- **Leitura que não se repete:** tamanho, data e linha do state ficam com a base (migração `0022_sync_base_stat.sql`): abrir o ReEmu não relê nem hasheia um state que não mudou.
- **States das outras máquinas** (`sync/engine/remote_states.rs`): uma listagem `kind=state&platform=` por jogo, filtrada pelo nome exato (o filtro `filename=` do GameKave não aceita curinga), só a linha mais nova por máquina, nome e core, por `current.server_created_at`. Disponível com o mesmo core e a mesma versão (`emu_session::core_version`, a mesma fonte da main); os outros aparecem apagados com o motivo. Pausada no site, nada é listado nem baixado.
- **Baixar:** vira um state desta máquina, na mesma vaga, com a versão daqui. Vaga ocupada pergunta; o state que estava lá vai para `sync-backups/<data-hora>/saves/`. Salvar, QuickSave, baixar e apagar um state da mesma ROM passam por uma trava de escrita por ROM (`save_state::write_lock`), e a vaga e o carregamento são conferidos de novo com a trava na mão.
- **Controle:** o corpo do menu de pausa é um grupo de navegação (`data-nav-group`): o `moveFocus` procura primeiro no grupo e depois na tela inteira, e as outras telas não têm grupo.

## 2026-11-14 - Sincronização com o Alvanista, parte 4: as configurações

- **O que é:** copiar as configurações de outra máquina da conta, por grupo, na mão. Nada muda sem a pessoa pedir.
- **Grupos** (`sync/settings_groups.rs`, SQL em `crates/db/.../settings_repo.rs`): opções dos cores (por core, por jogo e o core preferido de cada sistema), shaders e decorações, atalhos e teclado, áudio, vídeo e aparência (tema, tamanho da interface, margem da TV, sons e movimento, do lado do TS). Cada um vira um documento com `v: 1`. Jogos vão pelo CRC32 e voltam para o `rom_id` desta máquina.
- **O que não viaja:** pastas da biblioteca, controles e atalhos presos a um controle (o gatilho leva o GUID), a saída de áudio, as medidas de HDR desta tela, o idioma, caminho absoluto e o que o core grava como identidade da máquina: o MAC do PPSSPP nunca sai nem é sobrescrito, porque um MAC novo deixa os saves de PSP presos ao console como "corrompidos".
- **Pacotes baixados** (`slang-shaders` e The Bezel Project) vão pela identidade, com o caminho relativo ao pacote, e são resolvidos nas pastas desta máquina; pacote que falta aqui ou arquivo importado à mão lá aparecem no resultado e a vaga daqui fica. Um documento nunca aponta para fora das pastas dos pacotes (`..`, `\` e `:` recusados).
- **Enviar:** uma linha `config` do aparelho por grupo (`filename=reemu/<grupo>.json`), com resultado por grupo; Configurações mostra "Última enviada" e "Alteradas desde o último envio".
- **Copiar:** o diálogo mostra a máquina, a data do envio e o hardware; "Vídeo" vem desmarcado quando a GPU ou o backend diferem. Antes de aplicar, as configurações atuais vão para `sync-backups/<data-hora>/settings/` (com `fsync`); os grupos marcados entram numa transação só, depois de conferidos todos os documentos. Copiar só acrescenta e atualiza (`ApplyMode::Merge`): não apaga nada daqui que o documento não traz, menos o mapa do teclado, que vem inteiro. Depois recarrega atalhos, teclado, vídeo e áudio, e as telas releem tudo. Com um jogo aberto ou carregando, copiar e desfazer recusam.
- **Desfazer:** fica na barra até a próxima cópia, também depois de reabrir o ReEmu (`sync_settings_undo_info`). Volta o backup exatamente (`ApplyMode::Restore`, por `rom_id`, inclusive com duas ROMs de mesmo CRC), depois de guardar o estado de agora num backup novo. A aparência volta do `localStorage` só se for daquela cópia. Backup sumido oferece "Abrir pasta" e "Esquecer" (sai só o registro).

## 2026-11-14 — Plano GPU: A1 feito, B1 sem saída

- **A1** (`core-loader-desktop/src/vk_frame.rs`): as 13 travas `lock().unwrap()` e o `wait_timeout(..).unwrap()` do `Condvar` viraram `unwrap_or_else(PoisonError::into_inner)` (std::sync::PoisonError). Um `Mutex` envenenado por um pânico em outra thread deixava de derrubar também a thread do core ou a do compositor. Não muda a ordem das chamadas Vulkan nem a sincronização. Conferido: 33 testes do crate, `clippy -D warnings` e os testes de GPU desta máquina (`from_adopted_vulkan_runs_the_chain`, `vk_interop_id_reads_this_device`, `win32_interop_*`, 8 ok).
- **B1** (experiência, lock restaurado): `cargo update` do `wgpu` 30.0.1 → 30.0.2 sozinho já faz o resolvedor pôr a `windows` 0.61 e o `wgpu-hal` 30.0.2 falha em `dx12/suballocation.rs` (11 erros); com o `tauri-plugin-updater` 2.14.1 junto, o mesmo. O `gpu-allocator` 0.28.0 segue como último. Fica a B3: esperar uma versão compatível e reconferir por mês.


## 2026-11-14 — Fase 6, passo C1: a crate `net`

- **O que mudou:** `http.rs` (cliente com o User-Agent do ReEmu e os limites de conexão e de leitura) e `repo_version.rs` (commit dos pacotes do GitHub pelo `ls-refs` e pela API) saíram de `apps/desktop/src-tauri/src` para `crates/net`. O app usa `net::http::client()` e `net::repo_version::*`; o comportamento não muda. O User-Agent segue com a versão do workspace (`version.workspace`).
- **Erros:** a crate não conhece o `AppError`. O teste de "servidor parado" ficou dividido: em `net`, o cliente desiste sozinho (`is_timeout`); em `app_error.rs`, esse erro vira `ErrorCode::Offline`. Para isso `net::http::build` ficou público.
- **Conferido:** `cargo clippy --workspace --all-targets -D warnings`, `cargo test -p net` (3) e `cargo test -p reemu-desktop` (510 ok, 24 ignorados).

## 2026-11-14 — Cards das Configurações como os do Xbox

- **O que mudou** (`screens/settings/SettingsHome.tsx`, pedido do usuário com print das Configurações do Xbox): grade de 2 colunas (1 em janela estreita), cards baixos (72 a 104 px) com o ícone de 32 px à esquerda na cor do texto e o nome (`Subtitle2`) e a descrição ao lado, centrados na altura. O card de Perfil mostra o avatar no lugar do ícone. Conteúdo, foco e hover não mudaram; os cards das subcategorias (`SettingsHubCards`) seguem o mesmo desenho.
- **Conferido:** `tsc -b`; `ui-render.py` em `/settings` nos temas `reemu` e `claro`, com card focado, e em `/settings/aparencia`; `audit-focus` sem novidade.

## 2026-11-14 — Fase 6, passo C2: a crate `core-catalog`

- **O que mudou:** `core_catalog.rs`, `core_updates.rs` e `smoke_roms.rs` saíram de `apps/desktop/src-tauri/src` para `crates/core-catalog` (`catalog.rs`, reexportado na raiz; `updates.rs`; `smoke_roms.rs`, só nos testes). O app chama `core_catalog::download`, `core_catalog::updates::check` etc.; o comportamento não muda.
- **Erros:** a crate devolve `CatalogError` (`Http` com o contexto, `Corrupt`, `NotFound`, `NoCore`, `Io`, `Other`) e o app converte em `AppError` com os mesmos códigos e textos de antes (`From` em `app_error.rs`).
- **Sem Tauri:** `tauri::async_runtime::spawn_blocking`/`spawn` viraram `tokio::task::spawn_blocking`/`tokio::spawn` (os comandos já rodam no runtime tokio do Tauri); a lista de cores instalados vem direto do `core_loader_desktop::discover_cores`.
- **Fumaça semanal:** `catalog-smoke.yml` roda `cargo test -p core-catalog --lib catalog_smoke` e deixou de instalar e compilar o frontend, que só o crate do app precisava.
- **Conferido:** `clippy --workspace --all-targets -D warnings`; `cargo test -p core-catalog` (11 ok, 2 ignorados) e `-p reemu-desktop` (499 ok, 22 ignorados; antes 510 e 24, a diferença foi junto); `catalog_smoke` com `REEMU_SMOKE_ONLY=fceumm_libretro` nesta máquina (abriu, rodou 180 quadros, save state ok, em dia).

## 2026-11-14 — Fase 6, passo C3: a crate `scraping`

- **O que mudou:** `scraping.rs` saiu de `apps/desktop/src-tauri/src` para `crates/scraping` (ScreenScraper e TheGamesDB, `ScrapeProgress`, `scrape_one` e `scrape_pending`). Com isso o `src-tauri` ficou sem os seis módulos da Fase 6 (`http`, `repo_version`, `core_catalog`, `core_updates`, `smoke_roms`, `scraping`).
- **O que dependia do app:** a configuração com a senha do chaveiro (`credentials::load_config` com o `OsKeyring`) agora é carregada pelo comando (`metadata_config` em `commands/metadata.rs`) e entra como parâmetro; o cache de capas entra pela trait `scraping::CoverCache`, que o app implementa em `covers::CoverDir`. A única diferença de ordem: no "buscar de novo" a configuração é lida antes de procurar o jogo na biblioteca.
- **Credenciais de desenvolvedor do ScreenScraper:** seguem pelo `option_env!` (agora na crate `scraping`); o `release.yml` já passa as variáveis ao build inteiro.
- **Conferido:** `clippy --workspace --all-targets -D warnings`; `cargo test -p scraping` (8) e `-p reemu-desktop` (491 ok, 22 ignorados; eram 499, os 8 foram junto). Tempo dos testes do app: 32,4 s antes do C1, 32,0 s agora (o ganho da separação fica na compilação incremental, não na execução).

## 2026-11-14 — Itens concluídos tirados do TASKS

Limpeza proposta na análise de 2026-11-12: os itens `done` que ainda estavam na lista de abertos vieram para cá **sem edição**, agrupados pela seção de onde saíram. As seções "Vídeo / GPU" e "GPU dos cores no Windows" ficaram como estavam no TASKS (pedido do dono do projeto: nada de GPU nesta rodada).

**Depende do dono do projeto**

- [x] `done` — **Chave de assinatura do auto-update no ambiente `release`** (2026-11-03).
      Chave nova `B6070D7C1CFAAE82` (a senha da antiga, `C1829D421AB43D0C`, se perdeu
      depois que os segredos do repositório foram apagados). Chave e senha só no ambiente
      `release`; o repositório não tem mais segredos. Conferido no build manual da `main`
      (run 41647706613): `.msi`, `.exe`, `.deb` e `.AppImage` saíram com `.sig`. Com isso
      os colaboradores já podem entrar.

- [x] `done` — **Aviso da troca de chave na v0.1.11** (2026-11-03): as notas da Release
      abrem com o pedido de instalação manual para quem tem a `v0.1.10` ou anterior. O
      `latest.json` publicado traz a 0.1.11 nas 6 plataformas, assinadas pela chave
      `B6070D7C1CFAAE82`, a mesma do app. Guardar a chave antiga (`~/.tauri/reemu.key`): se a
      senha aparecer, ela ainda assina uma versão de transição para quem ficou na `v0.1.10`.

- [x] `done` — **Referência de desempenho medida** (2026-10-30), com jogos reais de
      software, OpenGL e Vulkan: [`docs/perf/README.md`](docs/perf/README.md).

**Plano unificado: robustez e menus para TV e controle**

- [x] `done` — Fase 0: linha de base de desempenho, CI no Windows e fumaça agendada (2026-10-30).

- [x] `done` — Fase 1: tipos gerados entre Rust e TypeScript, erros com código (2026-10-30). Pendências em `19-plano-unificado.md`.
      Em 2026-11-12 todos os comandos passaram a devolver `AppError` (71 devolviam `String`); os erros de disco, rede, banco e save state chegam com código.

- [x] `done` — Fase 2: becos sem saída do controle, mapa de botões e camada de foco (2026-10-30).

- [x] `done` — Fase 3: escala igual à do app Xbox e janelas pequenas, aprovada pelo usuário (2026-10-31). Desempenho comparado com `docs/perf/baseline.json`: só o `run_med` do Vulkan marcado (4,33 → 4,95 ms), a confirmar com nova captura na mesma cena.

- [x] `done` — Fase 4: configurações no modelo do console, aprovada pelo usuário (2026-10-31). Blocos em Sistema, Áudio, Metadados e Plano de fundo; listas, Perfil, Temas, Shaders e Molduras mantêm o layout próprio; sem coluna de categorias, a pedido.

- [x] `done` — Fase 5: demais menus, biblioteca, página do jogo e entrada de dados, aprovada pelo usuário (2026-10-31). Sugestões de palavras no teclado virtual ficaram de fora.
      Inclui redesenhar as mensagens de erro (tela ao abrir um jogo e avisos).

- [x] `done` — Fase 7: sons, reduzir movimento, diagnóstico e registro de decisões, aprovada pelo usuário (2026-10-31). Pendentes: vibração, que precisa de suporte no código de entrada, e revisão dos temas numa TV.

**Validação (precisa de hardware/máquina que não é esta)**

- [x] `done` — **Testes de GPU com SIGSEGV nesta máquina Linux** (2026-11-03, resolvido em
      2026-11-05): `hw_render_core_detects_requirements_and_negotiates` e
      `gpu::tests::canvas_viewport_sizes_viewport_passes` caíam também na `main`, depois da
      atualização do kernel para 7.0.0-42 e antes de reiniciar. Depois do reinício
      (2026-11-05) a suíte inteira passa, com os testes de GPU: 430 testes, 0 falhas.
      Não era o código.

- [x] `done` — **Testes do `emu-session` usavam o `reemu-core-host` instalado** (2026-11-05):
      o `cargo build` de dentro do teste compilava no `target/` padrão quando o teste rodava
      com outro `CARGO_TARGET_DIR`; a sessão não achava o binário e caía em
      `/usr/lib/ReEmu/reemu-core-host`, com o IPC de outra versão. Agora o teste compila com
      `--target-dir` igual ao da pasta de onde roda; os 9 testes passam nos dois casos.
      O `cargo audit` do CI (2026-11-12) ignora os quatro avisos dessa `zip`
      (RUSTSEC-2026-0367/0368/0369/0429) até a troca; tirar da lista de `ignore` em
      `ci.yml` quando o plugin subir.

- [x] `done` — **Vídeo nativo no Windows** (janela filha acima do
      WebView2): validado pelo usuário em 2026-10-02 (RTX 3060, wgpu em
      Vulkan; vbam, gpsp, parallel_n64, fbalpha2012 vertical). O jogo
      aparece, Esc abre o menu e volta, clicar no jogo não tira o teclado,
      redimensionar e tela cheia acompanham. O jogo anterior piscava na
      troca, e isso foi corrigido limpando a surface de preto antes de
      esconder (`lib.rs`, pump). `REEMU_NATIVE_VIDEO=0` ainda volta pro
      `<canvas>`.

- [x] `done` — **Protótipo de overlay no Windows** (`REEMU_WIN_OVERLAY`):
      testado em 2026-10-02, tela preta nas duas variantes (`=1` e
      `=child`). O WebView2 em modo janela não deixa ver o que está por
      baixo; precisaria de visual hosting (DirectComposition), que o
      Tauri/wry não usa. O padrão (janela filha acima do WebView2) ficou.

- [x] `done` — **Windows ponta a ponta**: validado pelo usuário em 2026-10-08. Antes, só os testes do `core-ipc` rodavam
      numa máquina Windows real. Falta `cargo tauri dev` completo, `video.rs`
      no caminho `#[cfg(not(linux))]`, paths do buildbot de cores, instalador.
      Conferir que as capas aparecem (URL `http://cover.localhost/<id>` no
      Windows, `covers::cover_url`, corrigida sem teste em máquina real).

- [x] `done` — **Publicar uma versão com auto-update**: superado pela
      `v0.1.4`, publicada em 2026-10-02 (instaladores assinados e
      `latest.json` com a 0.1.4 nas seis variantes).

- [x] `done` — **Chaveiro no Windows** (validado pelo usuário em 2026-10-08): `cargo test -p reemu-desktop --lib
      os_keyring -- --ignored` (Credential Manager).

- [x] `done` — `SET_ROTATION` com um jogo vertical real: validado pelo
      usuário em 2026-09-25 (shooter vertical de arcade em pé, sem espelhar).

**Atualização automática**

- [x] `done` — Capturas do site em `site/screens/` (2026-10-02): `jogo`,
      `biblioteca`, `pagina-jogo`, `jogo-moldura`, `pausa` e
      `configuracoes` .png, mandadas pelo usuário. As vagas de tela
      inicial e de catálogo de cores saíram da galeria (sem captura).

- [x] `done` — Logo e favicon do site (`site/logo.webp`, `favicon-*.png`,
      `icon-512.png`), 2026-10-01.

**Biblioteca**

- [x] `done` — Validado no Windows (validado pelo usuário em 2026-10-08): "Atualizar biblioteca"
      tira as 25 cópias do Redump e os `.chd` de `naomi/`, e adiciona os 127
      `.zip` de NAOMI e os 25 de Atomiswave (contagem da varredura nova na
      pasta real, num banco à parte); e os jogos de NAOMI abrem no flycast.

- [x] `done` — Validado no Windows (validado pelo usuário em 2026-10-08): trocar de jogo não mostra mais o último
      quadro do anterior (`SHOW_AFTER_PRESENTS` em `lib.rs`, também na rota
      Vulkan).

**Funcionalidades**

- [x] `done` — **`ui-smoke` não acusa app que não abre:** com um erro no início do `main.tsx`, ele terminou sem falhas (2026-10-31). Fazer a varredura falhar quando a tela não montar.
      Feito em 2026-11-12: a varredura espera o 1º render e acusa raiz vazia ou tela de erro (`data-app-error`, `data-route-error`); o `AppErrorBoundary` em `App.tsx` cobre o que fica fora das rotas.

- [x] `done` — Validar o TheGamesDB com uma chave real (2026-10-08, chave do
      usuário, 1 requisição): `/v1/Games/ByGameName` com `fields=overview,
      players,rating,coop` e `include=boxart` devolve o formato do spec.yaml
      oficial (api.thegamesdb.net/spec.yaml) — o parser bate. Cota: 1000
      requisições/mês por chave; com a capa no `include`, ~1 por jogo.

- [x] `done` — **Teclado configurável** (2026-09-26): seção Teclado em
      Configurações › Controles (botões e direções dos dois analógicos); as
      setas também movem o analógico esquerdo por padrão.

- [x] `done` — **Gatilhos analógicos** (2026-09-26): pressão real de L2/R2
      chega ao core (`RETRO_DEVICE_INDEX_ANALOG_BUTTON`).

- [x] `done` — **Idiomas (pt-BR, en, es) no frontend** (2026-09-25): todas
      as telas, componentes, toasts, erros (`lib/errors.ts`) e diálogos
      nativos passam por `t()`; datas e números usam `Intl` no idioma ativo.

- [x] `done` — **Idiomas: textos que vêm do Rust** (2026-09-26): shaders
      prontos, notas de BIOS, aviso do QuickSave por atalho, instalador NSIS
      e o site (seletor PT/EN/ES).

**Infra / qualidade**

- [x] `done` — **Teste de fumaça do catálogo, fase 1** (2026-09-25):
      workflow semanal `catalog-smoke.yml` (Linux e Windows) baixa cada core
      e abre com `reemu-core-host --probe` (`retro_init` + system info, sem
      jogo). Ver docs/historico.md.

- [x] `done` — **Fumaça do catálogo, fase 2** (2026-09-26): ROMs mínimas
      geradas pelo teste (NES, SNES, GB, GBA, Mega Drive, Master System, PC
      Engine, Atari 2600) rodam 180 quadros em cada core compatível; o
      travamento do pcsx_rearmed no CI (FIFO no /tmp) foi resolvido.

- [x] `done` — **VFS do libretro v3** (2026-09-26): `core-loader-desktop/src/vfs.rs`;
      o Stella 8 voltou a abrir jogos (Pitfall II testado).

## 2026-11-14 — Save states em vagas numeradas

- **O que é:** o menu de pausa (aba Save states) ganhou "Salvar num slot novo", que grava na menor vaga livre a partir da 1 (o QuickSave é a vaga 0), e "Substituir" em cada vaga numerada. Substituir pede confirmação na própria linha ("Sim, substituir" / "Cancelar"), com o foco no "Sim" para o controle; reabrir o menu cancela a confirmação. O backend já gravava em qualquer vaga e apaga o state anterior da vaga ocupada; a página do jogo continua só listando, porque salvar precisa do jogo aberto.
- **Visual:** os botões da linha (Carregar, Apagar, Substituir) quebram linha quando não cabem no drawer `small` (`stateActions` com `flexWrap`).
- **Textos:** `play.saveNewSlot`, `savedInSlot`, `overwrite`, `overwriteAsk` e `overwriteYes` em pt-BR, en e es.
- **Conferido:** `tsc -b`, `oxlint`, 432 testes do frontend; `ui-render.py` em `/play/r1` com o menu aberto nos temas `reemu` e `claro`: a confirmação, o foco no "Sim" e o toast "Salvo no Slot 2" com o Slot 1 ocupado. Não conferido no app com um jogo real.

## 2026-11-14 — `sync/engine.rs` dividido

- **Antes:** 7.724 linhas num arquivo (2.373 de código e 5.351 de testes), vindas dos PRs do Alvanista (#36 a #38).
- **Agora:** `engine.rs` (1.315 linhas: tipos, `Engine`, passadas, listagem e os auxiliares de disco e de data) e, ao lado de `states`, `remote_states` e `settings`, que já existiam: `steps.rs` (um arquivo por vez: subir, descer, aceitar o apagado, conflito e base), `backups.rs` (cópias em `sync-backups/` e limpeza de temporários), `requests.rs` (resolver conflito, voltar versão, listar versões e conflitos, estado do save), `app.rs` (instalação no Tauri e os momentos das passadas, reexportados em `engine::`) e `tests.rs`. Mesmo padrão dos submódulos de antes: `use super::*` e um `impl Engine` por arquivo; os métodos que mudaram de arquivo e eram privados viraram `pub(super)`.
- **Sem mudança de comportamento:** comparadas as linhas de antes e de depois, a única diferença é o `rustfmt` juntando linhas nos testes (que perderam um nível de recuo), os cabeçalhos novos e os `pub(super)`.
- **Conferido:** `clippy --workspace --all-targets -D warnings` e `cargo test -p reemu-desktop` (491 ok, 22 ignorados, como antes).

## 2026-11-14 — Aviso de atualização para mais 7 cores

- **Contagem corrigida:** a tabela `UPSTREAM` tinha 85 dos 127 cores do catálogo (a análise de 2026-11-12 contou 80 de 139, sem as entradas que o `rustfmt` quebra em várias linhas).
- **Como foi conferido:** a fumaça do catálogo nos 42 cores fora da tabela leu o `library_version` de cada um; o repositório veio do `libretro-super` (`rules.d/core-rules.sh`); o `compare` da API do GitHub (`<commit>...<branch principal>`) disse se o commit da noturna é o HEAD do branch principal, que é o que o `ls-refs` lê.
- **Entraram 7**, com o commit da noturna igual ao HEAD: `cap32`, `dosbox_core` (branch `libretro`), `gambatte`, `mame2003_plus`, `noods` (`jonian/libretro-noods`, branch `libretro`), `opera` e `tia` (`warmenhoven/tia`). Os 7 estavam entre os 15 recusados em 2026-10-30 por o HEAD não estar no binário; hoje está. A fumaça desses 7 dá "em dia". Tabela: 92 de 127.
- **Ficaram de fora 35:** sem commit na versão (ex.: `amiberry`, `blastem`, `bsnes`, `mesen`, `fixnes`, `melondsds`, `vba_next`, `dosbox_pure`); compilados de outro branch (`kronos`, `yabasanshiro`, `puae2021` na tag 2.6.1, `ymir` no branch `libretro`); sem repositório no `libretro-super` (`skyemu`, `nside_sfc_balanced`, `same_cdi`); noturna atrás do HEAD (`parallel_n64` 7 commits, `pcsx2` 10, `ppsspp` 130), em que o aviso poderia pedir uma versão que o buildbot ainda não compilou; commit fora do branch principal (`sameboy`, `tic80`); e o `ep128emu_core`, que cai na fumaça.

## 2026-11-14 — Erros com código em aparência e atualização do app

- **Convertidos para `AppError`:** os comandos de `appearance.rs` (papel de parede e tema) e de `updates.rs` (verificar e instalar a atualização do app). Disco cheio, sem permissão e arquivo sumido no papel de parede e no tema chegam com código (`From<io::Error>`); tema que não é JSON vira `corrupt`; rede e HTTP do plugin de atualização viram `offline`, `notFoundRemote` ou `rateLimited`. Os textos continuam os mesmos (o da atualização ganhou o prefixo "atualização:").
- **Regra repetida no `updates.rs`:** o `tauri-plugin-updater` traz o `reqwest` 0.13 e o app o 0.12, então o `AppError::from_http` não aceita o erro dele; `updater_error` aplica a mesma regra (status 404/429; conexão, tempo, pedido ou corpo = sem rede).
- **Ficam como estão `alvanista/` e `sync/`:** já devolvem códigos próprios (`sync.err.*`, `SYNC_ERRORS` em `useSync.ts`), com mensagem traduzida para cada um; trocar pelo `AppError` não muda nada para quem usa.
- **Interface:** os pontos que chamam esses comandos já tratam o erro por `errorToast`/`errorText` ou ignoram (`.catch`), e aceitam o objeto `{ code, message }`.
- **Conferido:** `clippy --workspace --all-targets -D warnings`, `cargo test -p reemu-desktop` (491), `tsc -b` e 432 testes do frontend.

## 2026-11-14 — Itens do sino e shader selecionado

- **Sino** (`NotificationBell.tsx`, print do usuário): no item, o título e o tempo ficam na mesma linha e o bloco de texto no meio da altura do ícone (antes preso no topo); padding de 8 px em cima e embaixo e 16 px nas laterais (pedido: vertical menor que o lateral), sem a altura mínima de 64 px. Medido: ícone e texto com o centro na mesma altura, item com 66 px.
- **Lista de shaders** (`ShaderCard.tsx`, print do usuário): o card escolhido perde o contorno claro. Ele vinha do `Card` do Fluent, que desenha a borda do selecionado no `::after` com `colorNeutralStroke1Selected` (`useCardStyles.styles` do `@fluentui/react-card` 9.7.2); agora é transparente também no hover e no clique. O fundo na cor primária continua marcando o escolhido.
- **Conferido:** `tsc -b`; `ui-render.py` nos temas `reemu` e `claro` com o sino aberto e com `/settings/video/shaders` (borda do `::after` do selecionado `rgba(0, 0, 0, 0)`, inclusive em hover).

## 2026-11-14 — Fase 6 concluída: fumaça do catálogo verde

- **Run 43597813777** (`workflow_dispatch`, pedido do dono do projeto), a primeira com a fumaça na crate `core-catalog` e sem compilar o frontend: verde no Linux e no Windows. 126 de 127 cores abriram (o `ep128emu_core` é o conhecido), 51 rodaram a ROM de teste, 35 salvaram e restauraram o estado; no aviso de atualização, nenhuma falha (só o `fbneo` com o HEAD à frente da noturna, o que não é falha).
- Com isso a Fase 6 (etapa C de `22-plano-gpu-e-crates.md`) sai do TASKS.

## 2026-11-14 — Release v0.1.13

- **Pedido do usuário:** fazer a build desta versão.
- **Versão:** 0.1.12 → 0.1.13 em `Cargo.toml` (workspace), `tauri.conf.json` e `package.json`; o `Cargo.lock` mudou só nas versões dos 15 crates do workspace (nenhuma dependência atualizada).
- **Testes antes da tag (Windows, esta máquina):** `cargo test --workspace` com 761 ok e 34 ignorados; `tsc -b`; 432 testes do frontend. Os testes de GPU ignorados não rodaram nesta release (o dono do projeto deixou GPU fora desta rodada; o pacote de shaders já derrubou o device aqui em 2026-11-06). Fumaça do catálogo verde no Linux e no Windows no mesmo dia (run 43597813777).
- **O que entra, desde a v0.1.12:** sincronização com o Alvanista (game saves, save states e configurações entre máquinas da conta, com backups e histórico); save states em vagas numeradas no menu de pausa e versão do core gravada no state, com aviso antes de carregar; cards das Configurações em 2 colunas como no Xbox; seletores no padrão dos blocos, hover igual ao foco e abas no Gerenciar biblioteca; aviso de versão nova nas molduras e no pacote de shaders; aviso de atualização para mais 7 cores; shader escolhido com o fundo na cor primária e sem contorno; itens do sino centrados; erros com código em todos os comandos; SQLite em WAL com cópia antes de migrar; telas carregadas sob demanda; travas do vídeo Vulkan que não derrubam a outra thread; dependências de segurança do RustSec e Dependabot.

## 2026-11-14 — Diálogo de encerrar, prévia de shader e avisos de pacotes

- **`presenceFn is not a function` ao abrir o diálogo de encerrar** (relato do usuário; também no log desde a manhã): o PR #34 do Dependabot (Fluent 9.74 → 9.75.1) deixou o `@fluentui/react-motion` em duas versões no `pnpm-lock.yaml` (9.16.3 e 9.16.5). Cada cópia cria o próprio `Symbol('PRESENCE_MOTION_DEFINITION')`, e o `createPresenceComponentVariant` de uma não acha a função de animação no componente da outra. Correção, autorizada pelo dono do projeto: `pnpm dedupe` — fica só a 9.16.5, sem pacote novo no lock e sem mudar o `package.json`. A v0.1.13 (rascunho) foi montada com o lock antigo e tem o erro.
- **Prévia de shader com imagem quebrada** (relato do usuário): `useBlobUrl` (agora em `hooks/useBlobUrl.ts`) revogava a URL do blob na limpeza do efeito; no `StrictMode` do dev o React desmonta e remonta o efeito com o mesmo `useMemo`, e a prévia que abria com o PNG já no cache (trocar de aba) ficava com uma URL revogada. A revogação agora é adiada e cancelada se a mesma URL voltar a montar. Erro introduzido na limpeza do `oxlint` de 2026-11-12. Teste em `useBlobUrl.test.tsx` (falha no código antigo).
- **Molduras e pacote de shaders no sino** (pedido do usuário): `usePackUpdates`, montado no `AppShell` 25 s depois de abrir, usa as mesmas consultas das telas (`bezel_updates`, `shader_pack_update`, guardadas 6 h no backend) e deixa um aviso para cada um, que abre Molduras ou Shaders e some depois de atualizar. Textos em pt-BR, en e es.
- **Conferido:** `tsc -b`, 434 testes do frontend, build de produção do frontend; `ui-render.py`: o diálogo de encerrar abre sem erro depois do dedupe (antes reproduzia o erro) e o sino mostra os dois avisos com respostas simuladas.

## 2026-11-14 — Release v0.1.14 (no lugar da v0.1.13)

- **v0.1.13 descartada:** o rascunho foi montado antes do `pnpm dedupe` e tinha o erro `presenceFn is not a function` no diálogo de encerrar. Com o sim do dono do projeto, o rascunho e a tag `v0.1.13` foram excluídos sem publicar (nenhum usuário recebeu a 0.1.13).
- **Versão:** 0.1.13 → 0.1.14 em `Cargo.toml` (workspace), `tauri.conf.json` e `package.json`; o `Cargo.lock` mudou só nas versões dos 15 crates do workspace.
- **Testes antes da tag:** `cargo test --workspace` com 761 ok e 34 ignorados; `tsc -b`, 434 testes do frontend e o build de produção do frontend; diálogo de encerrar conferido no navegador de teste. Testes de GPU ignorados não rodaram (GPU fora desta rodada).
- **O que entra:** o mesmo da v0.1.13 (ver a entrada acima) mais o diálogo de encerrar corrigido, a prévia de shader sem imagem quebrada e os avisos de molduras e do pacote de shaders no sino.

## 2026-11-14 — Foco nos grupos do pacote de shaders

- **Problema** (print do usuário): o cabeçalho de cada grupo (`AccordionHeader` do Fluent, também nas licenças e na tela de abertura do jogo) é um `<button>` de cantos retos. Pelo teclado o Fluent desenha o anel no `::after` (regra 1 do `index.css`, arredondado e com brilho); pelo controle caía na regra 2 e saía um anel reto (`border-radius: 0`), sem brilho e sem fundo.
- **Correção** (`index.css`, regra 2b): cantos médios no botão do cabeçalho (o `outline` segue o raio), fundo de item em destaque (`colorNeutralBackground1Hover`) no hover e nos dois focos, e o brilho do anel no foco pelo controle. O seletor do brilho leva a classe repetida para vencer a regra 2, que zera o `box-shadow` com `!important`.
- **Conferido:** `ui-render.py` em `/settings/video/shaders` com o pacote simulado e foco pelo controle, nos temas `reemu` e `claro`: raio 4 px, fundo e brilho no item focado.

## 2026-11-14 — Cards de tema: borda única e cor primária em destaque

- **Borda** (print do usuário: "por que cada card tem uma cor de borda diferente?"): vinha inline do próprio tema mostrado (`t.colorNeutralStroke2`), então os temas escuros tinham borda escura e os claros, clara. Agora é a mesma em todos, do tema ativo (`tokens.colorNeutralStroke2`); o fundo segue o do tema mostrado, que é a prévia.
- **Faixa de cores:** a cor primária (`reemuBrandSolid`) ocupa a linha de cima inteira e os quatro tons de fundo (`reemuBg1`, `Bg4`, `Bg2`, `Bg3`) ficam na linha de baixo; a altura total segue 56 px.
- **Conferido:** `tsc -b`, `oxlint`; `ui-render.py` em `/settings/aparencia/temas` nos temas `claro` e `reemu`: uma só cor de borda em todos os cards (medido).
- **Ajuste no mesmo dia** (pedido do usuário): as duas linhas de cor com a mesma altura (`flexBasis: 0` e `flexGrow: 1` nas duas) e a grade de temas na altura útil do card das Configurações (`SettingsLayout` aplica o `fill` em Aparência › Temas; as linhas dividem a altura, com mínimo de 150 px por card). A faixa de cores cresce com o card (mínimo de 56 px). A área da barra de dicas do controle continua reservada embaixo, para ela não cobrir o Switch do último card. Conferido no `ui-render.py` (temas `claro` e `reemu`).

## 2026-11-14 — 5 papéis de parede embutidos

- **Pedido do usuário:** papéis de parede como os avatares, com temas parecidos, a partir de ideias de bancos de imagens. Referências consultadas (só como tema, nada copiado): Freepik e Vecteezy — placas de circuito, padrões de controles em traço, paisagens 8-bit de floresta, synthwave com sol listrado e grade, espaço com planetas.
- **Arte** (`lib/wallpapers.ts`): SVG original 1920×1080 por avatar, com o degradê e o personagem dele (`presetArt` exportado de `avatars.ts`): Circuito (robô), Controles (padrão de ícones em traço), Floresta 8-bit (slime e slimes menores), Fliperama (synthwave) e Espaço (nave com rastro, planeta com anel). Gerador determinístico, o mesmo desenho a cada build; luz atrás do personagem e escurecido embaixo para o texto da Início.
- **Aplicar:** `set_wallpaper_preset` (`appearance.rs`) grava o SVG como `wallpaper.svg`, no lugar da imagem anterior; aceita só SVG com a marca `data-reemu-wallpaper`, até 512 KB, sem `<script`, atributos `on*` ou `javascript:` (teste `preset_svg_so_os_do_app`; `wallpapers.test.ts` confere os 5 contra as mesmas regras). A escolha de arquivo da pessoa continua só PNG, JPG e WEBP. `wallpaperUrl` passa o tipo `image/svg+xml` ao `Blob` quando o arquivo é SVG; `wallpaperPresetId` diz qual embutido está em uso.
- **Tela** (Aparência › Plano de fundo): grade com as 5 miniaturas (nome e check no escolhido) acima da prévia; a prévia segue com 480 px. Textos em pt-BR, en e es.
- **Conferido:** `tsc -b`, `oxlint`, `clippy -D warnings`, testes de `appearance` e de `wallpapers`; `ui-render.py` com os 5 desenhos e a tela nos temas `reemu` e `claro`. Não conferido no app com o arquivo gravado de verdade (a página de teste não grava).

## 2026-11-14 — Tema personalizado em diálogo; card de tema sem mudar de fundo

- **Diálogo** (pedido do usuário): escolher o card "Personalizado" abre um `Dialog` do Fluent ("Tema personalizado") com uma frase de ajuda, a faixa de cores do tema com a cor atual e a barra de matiz (`ColorPicker`/`ColorSlider`, que já recebe o foco); o tema muda na hora e "Fechar" sai. Clicar de novo no card reabre. Antes a barra ficava num painel embaixo da grade. Textos `appearance.theme.customTitle`/`customHint` em pt-BR, en e es.
- **Foco e hover no card de tema** (pedido do usuário): o fundo não muda mais. Saiu a camada cinza translúcida que clareava ou escurecia o card (ele é a prévia do tema); ficam o anel e o brilho. Medido: mesma cor de fundo com e sem foco.
- **Conferido:** `tsc -b`, `oxlint`; `ui-render.py` com o diálogo aberto nos temas `reemu` e `claro` e o foco pelo controle num card.

## 2026-11-14 — Relógio e ícones brancos na página do jogo

- **Pedido do usuário** (print: tema claro sobre a arte do jogo): na página do jogo (`/rom/...`) o ícone do controle, o da rede e o relógio ficam sempre brancos, em qualquer tema e modo. Antes seguiam o `colorNeutralForeground1` do tema e saíam escuros nos temas claros.
- **Como:** o `AppShell` agrupa os três num `span` com `display: contents` (não mexe no layout da barra); na página do jogo ele leva `topbarOnArt` (`styles/xbox.ts`): branco com `!important` nos filhos, que têm cor própria (`clock`, `gamepadStatus`), e uma sombra leve (`drop-shadow`) para ler sobre arte clara. Fora dela nada muda.
- **Conferido:** `tsc -b`; `ui-render.py` em `/rom/r1` nos temas `claro` e `reemu` (relógio e rede brancos) e na Início do tema claro (como antes). O ícone do controle não aparece na página de teste (sem controle); ele está no mesmo bloco.
- **Ajuste no mesmo dia** (pedido do usuário, com o dashboard do Xbox Series X como modelo): no diálogo, a faixa de cores passa a 120 px (duas linhas de 60), o diálogo a até 560 px de largura e o "Fechar" ao tamanho `large` do Fluent (40 px de altura), com 160 px de largura mínima — o maior dos tamanhos do Fluent; o registro do doc 18 dá controles de ~50 px na largura de 2000 no app do Xbox. Medido: diálogo de 560 px, botão de 160×40.

## 2026-11-14 — Contraste de campos e botões nos temas claros; Remover e botões de diálogo maiores

- **Contraste** (print do usuário, Gerenciar biblioteca num tema claro): as camadas dentro do card (`liftTokens` em `styles/themes.ts`) desciam, no claro, em direção à cor da página; quando ela é parecida com a do card, linha, campo e botão ficavam iguais. Medido (WCAG, luminância relativa) antes: linha/campo 1,03 a 1,06 e card/campo 1,03 a 1,08 nos claros, contra ~1,2 e ~1,5 nos escuros. Agora o claro também mistura a cor do texto, num passo fixo (linhas 7%, campos 16%), com o campo mais longe do card que a linha: 1,14–1,16 card/linha, 1,20–1,22 linha/campo e 1,37–1,41 card/campo em todos os claros (`claro`, `ps-blue-claro`, `ps1-claro`, `alva-claro`, `snes-claro`, `dream-claro`, `simple-vibes`); os escuros não mudaram. Vale para todo campo, seletor e botão que usa `Background2`/`Background3` dentro dos cards das Configurações e afins.
- **Remover** (Gerenciar biblioteca): 48 px de altura, a mesma do seletor de core compacto e do ícone da linha (era 32). Medido: 48/48.
- **Botões de diálogo:** regra no `index.css` para todo botão de texto em `DialogActions` com os valores do `size="large"` do Fluent (40 px, `fontSizeBase400`) e 160 px de largura mínima, como os do dashboard do Xbox Series X (pedido do usuário, seguindo o diálogo do tema personalizado). Medido no "Editar ROM": 160×40.
- **Conferido:** `tsc -b`, testes do frontend; `ui-render.py` com a medição de contraste nos 17 temas, Gerenciar biblioteca em `alva-claro` e o diálogo de edição em `claro`.

## 2026-11-14 — Papéis de parede em vídeo (6, com o do ReEmu)

- **Pedido do usuário:** trocar os papéis de parede por vídeo em loop, pequeno e com qualidade; refazer os 5 nas cores dos avatares SEM os personagens; criar um 6º, do tema principal. Escolha dele para o modo claro/escuro: cores fixas no vídeo e a película (`--reemuVeil`, que já é clara no claro e escura no escuro) por cima. Os SVGs do commit `3576ac5` saíram (nunca foram para uma versão).
- **Gerador** (`scripts/wallpaper-video/`): `scenes.js` desenha cada cena em canvas por fase `t` da volta, com todo movimento em número inteiro de ciclos (o loop emenda sem salto); `render.html` codifica quadro a quadro com o `VideoEncoder` do WebCodecs (W3C WebCodecs) e `webm.js` grava o WebM (EBML header, SeekHead, Info com duração, Tracks, um Cluster por quadro-chave e Cues — especificação Matroska/WebM); `render.py` guia o Chrome headless e salva `<id>.webm` e o pôster `<id>.jpg` em `packages/app-desktop/public/wallpapers/`. Sem ffmpeg.
- **Formato** (medido): VP9 a 1080p, 24 quadros, 12 s, 1,6 Mbps, quadro-chave a cada 4 s — ~2,2 MB por vídeo, 14 MB os seis. Comparado no pior caso (Controles, ícones em movimento): VP9 a 1,2 Mbps e o AV1 do Chrome (encoder de tempo real) a 1,2 e 2,0 Mbps mostram borrão e blocos; VP9 a 2,5 Mbps e a 1,6 Mbps/24 quadros ficam quase iguais.
- **Cenas:** ReEmu (Neon Circuit: brilhos do tema em órbita, grade verde e formas de botão em néon girando), Circuito (pulsos de luz nas trilhas, LEDs), Controles (ícones em traço balançando, brilho que passa em diagonal), Floresta 8-bit (colinas de pixel em paralaxe, árvores, vaga-lumes), Fliperama (synthwave: faixas do sol descendo, grade vindo, estrelas) e Espaço (estrelas, nebulosa, planeta com anel, lua em órbita, estrelas cadentes).
- **App:** `set_wallpaper_preset(id)` grava só o id ("1".."6") em `wallpaper.preset` e tira a imagem; `get_wallpaper_preset` lê (teste `embutido_so_ids_conhecidos_e_substitui_a_imagem`). O `AnimatedBackground` toca o vídeo sem som e em loop (`<video muted loop autoplay playsinline>`) só no Windows e sem "reduzir movimento" (do app ou do sistema, acompanhado sem recarregar); no Linux e com movimento reduzido fica o pôster, pelo mesmo motivo da deriva dos brilhos (WebKitGTK sem compositing). Pausa com a janela escondida ou sem foco. A CSP já permitia (`media-src 'self'`).
- **Tela:** Aparência › Plano de fundo com os 6 em 3×2 (o do ReEmu primeiro); a prévia mostra o pôster do escolhido. Nomes em pt-BR, en e es.
- **Conferido:** `clippy -D warnings`, testes de `appearance`, `tsc -b`, `oxlint`, 434 testes do frontend; o WebM toca no Chrome (12 s, 1920×1080, sem erro, deu a volta no loop); `ui-render.py` com o vídeo tocando na Início (tema `reemu`), a película no tema claro e a tela de Plano de fundo. Não conferido no WebView2 do app nem o consumo de CPU/GPU com o vídeo.
- **Ajuste no mesmo dia** (pedido do usuário): Plano de fundo em duas colunas — à esquerda os 6 papéis de parede (3×2), à direita a descrição, a prévia, "Escolher imagem"/"Remover" e "Onde mostrar"; abaixo de 900 px de largura, uma coluna só.
- **Segundo ajuste** (pedido do usuário): colunas de mesma largura, os 6 papéis de parede em 2 colunas e 3 linhas, e "Escolher imagem…"/"Remover" no estilo do seletor "Onde mostrar" (fundo de bloco sem borda, `useModalButtonStyles().block`, 72 px de altura, dividindo a largura). Medido nos temas `reemu` e `claro`: botões com 72 px e o mesmo fundo do bloco.

## 2026-11-14 — Todos os botões preenchidos e sem borda

- **Pedido do usuário** (print da página do jogo): todos os botões do app com a aparência dos botões e campos de lá — preenchidos na cor do tema, sem borda, em qualquer tema e modo; cada um com o tamanho que já tinha.
- **Como** (`styles/buttonHooks.ts`, ligado no `FluentProvider` de `App.tsx`): o gancho oficial do Fluent para estilizar componentes no app inteiro, `customStyleHooks_unstable` (o `Button` chama `useCustomStyleHook_unstable('useButtonStyles_unstable')` depois dos estilos dele; idem `ToggleButton` e `MenuButton`). Nos botões `secondary` ele não põe classe — só redireciona, no próprio botão, as variáveis que o Fluent usa: `colorNeutralBackground1*` → `Background2*` (o fundo dos blocos e seletores) e `colorNeutralStroke1*` → transparente. Assim as classes próprias de cada tela continuam valendo (o "Remover" das linhas segue no `Background3`). `primary`, `subtle`, `transparent` e `outline` ficam como o Fluent desenha. A API é marcada `_unstable` no Fluent: conferir a cada atualização do `@fluentui/react-components`.
- **Diálogos** (`index.css`): o `DialogSurface` recebe as mesmas camadas do card das Configurações (`Background2/3` → `reemuSurface2/3`), para o botão preenchido destacar do fundo do diálogo com o contraste medido no `liftTokens`. O `btn.secondary` dos diálogos perdeu o contorno.
- **Conferido:** `tsc -b`, `oxlint`, 434 testes do frontend; `ui-render.py` em Sistema e Opções (temas `reemu`, `claro`, `dream-claro`), no diálogo "Editar ROM" e na Início; varredura de 9 telas no tema claro atrás de botão com borda visível: só o avatar escolhido no Perfil (contorno de seleção, de propósito).
- **Terceiro ajuste** (pedido do usuário): Plano de fundo sem rolagem — a página usa a altura útil do card (`fill` do `SettingsLayout`, como em Temas); as 3 linhas de miniaturas dividem a altura (a miniatura corta a imagem ao centro, `object-fit: cover`) e a prévia fica com o que sobra depois dos botões e do "Onde mostrar" (mínimo de 120 px). Abaixo de 900 px de largura volta a uma coluna, com miniaturas 16:9 e rolagem.
- **Ajuste no mesmo dia** (print do usuário, Cores num tema claro: engrenagem e lixeira sem fundo visível): com cor sólida, o botão some quando o fundo atrás é a mesma camada (botão `Background2` numa linha `Background2`). Solução sem borda, no padrão dos controles do WinUI (`ControlFillColorDefault`, translúcido): tokens `reemuControlFill` / `Hover` / `Pressed` (`liftTokens`, styles/themes.ts) = a cor do texto a 8% / 12% / 5% sobre transparente. Ela clareia (escuro) ou escurece (claro) qualquer fundo, então o botão fica sempre um passo acima do que estiver atrás — card, linha, diálogo ou bloco; sobre o card dá a mesma cor da linha de antes. Usam: o gancho dos botões `secondary` (`buttonHooks.ts`), `useModalButtonStyles` (`block`, `secondary`, `secondaryFlat`), os blocos do `SettingBlock` (inclusive o `raised`, que agora sai sozinho) e o `keepBg` dos botões de ícone de Cores. Os botões sobre a página (barra superior, filtros da biblioteca: `navBtn`, `pillBtn`) continuam sólidos — sobre o papel de parede o translúcido sumiria. Conferido em Cores (`claro`, `dream-claro`, `reemu`), página do jogo (`alva-claro`), Gerenciar biblioteca (`snes-claro`) e diálogo (`serene`); 434 testes do frontend.
- **Quarto ajuste** (pedido do usuário): Plano de fundo ocupa todo o espaço útil do card, descendo sobre a faixa da barra de dicas do controle como Vídeo › Shaders (`rootBleed`); na coluna da direita a prévia passou para baixo dos botões e do "Onde mostrar", para a barra de dicas cobrir a imagem e não o seletor. Botões e seletor conferidos com a mesma altura (72 px).
- **Quinto ajuste** (pedido do usuário): a prévia voltou para cima dos botões e do "Onde mostrar", com as mesmas proporções do quarto ajuste (a página continua descendo até a margem de baixo do card). Com um controle conectado, a barra de dicas fica sobre o canto do "Onde mostrar".

## 2026-11-14 — Rolagem pelo stick direito

- **Pedido do usuário:** o stick direito do controle rola a tela.
- **Backend** (`crates/input-desktop/src/gamepad.rs`): pulsos novos `ScrollUp`/`ScrollDown` (`menu-nav` "scrollUp"/"scrollDown") a partir do stick direito, com limiar de 25% do raio; vale o controle mais inclinado. Repete mais rápido quanto mais inclinado: 140 ms no limiar até 30 ms no fim do curso (`scroll_interval`, com teste). No jogo nada muda: o stick direito continua indo para o core como analógico.
- **Frontend** (`hooks/useMenuNav.ts`): cada pulso rola 80 px a área rolável que contém o item focado (ou o conteúdo principal, `[data-nav-content]`), sem mover o foco e sem som, como o stick direito no dashboard do Xbox. Tratado antes do filtro de repetição de 90 ms dos outros pulsos.
- **Conferido:** `clippy --workspace -D warnings`, 25 testes do `input-desktop`, `tsc -b`, `oxlint`; `ui-render.py` em Opções: três pulsos para baixo rolaram de 0 ao fim (200 px), um para cima voltou 80, o foco ficou no mesmo campo. Não conferido com um controle de verdade.

## 2026-11-14 — Release v0.1.15

- **Pedido do usuário:** gerar a versão com as mudanças de aparência da tarde.
- **Versão:** 0.1.14 → 0.1.15 em `Cargo.toml` (workspace), `tauri.conf.json` e `package.json`; o `Cargo.lock` mudou só nas versões dos 15 crates do workspace.
- **Testes antes da tag:** `cargo test --workspace` com 763 ok e 34 ignorados; `tsc -b`, 434 testes do frontend e o build de produção do frontend (com os 6 vídeos em `dist/wallpapers`). Testes de GPU ignorados não rodaram (GPU fora desta rodada).
- **O que entra, desde a v0.1.14:** papéis de parede em vídeo (6, com o do ReEmu) e a tela de Plano de fundo em duas colunas; diálogo do tema personalizado; cards de tema com borda única, cor primária em destaque e sem mudar de fundo no foco; botões preenchidos e sem borda em todo o app, com preenchimento translúcido que aparece sobre qualquer fundo; contraste dos temas claros; botões de diálogo maiores; foco nos grupos do pacote de shaders; relógio e ícones brancos na página do jogo; rolagem pelo stick direito.

## 2026-11-15 — Botões do topo da página do jogo sólidos

- **Problema** (print do usuário, v0.1.15): favoritar, editar, informações e excluir, sobre a arte do jogo, ficaram quase invisíveis — o preenchimento translúcido dos botões (`buttonHooks.ts`) não aparece sobre uma imagem.
- **Correção** (`heroActionBtn` em `styles/xbox.ts`): fundo sólido na cor do tema, `var(--reemuSurface1)` (o `Background1` do tema resolvido no `FluentProvider`; dentro do botão o gancho redefine o `colorNeutralBackground1` para o translúcido). Hover e foco sólidos também: o fundo misturado com 10% da cor do texto (4% ao pressionar). Medido: `rgb(28, 34, 32)` no `reemu` e branco no `claro`.

## 2026-11-15 — Release v0.1.16

- **Pedido do usuário:** nova build com os botões do topo da página do jogo sólidos.
- **Versão:** 0.1.15 → 0.1.16 em `Cargo.toml` (workspace), `tauri.conf.json` e `package.json`; o `Cargo.lock` mudou só nas versões dos 15 crates do workspace.
- **Testes antes da tag:** `cargo test --workspace` com 763 ok e 34 ignorados; 434 testes do frontend. Testes de GPU ignorados não rodaram.
- **O que entra, desde a v0.1.15:** botões favoritar, editar, informações e excluir da página do jogo com fundo sólido do tema.

## 2026-11-19 - Biblioteca pelo catálogo, parte 1: a identidade na varredura

- **O que é:** cada ROM ganha uma identidade de verdade na varredura, para o catálogo do Alvanista (parte 2) achar o jogo. Migração `0024_rom_identity.sql`: `roms.sha1`, `serial`, `ident_name`, `ident_size`, `identified_at`. Biblioteca já escaneada não é relida; a parte 2 identifica as linhas antigas em segundo plano.
- **Hashes** (`identity.rs`, `hash.rs`): CRC32, MD5 e SHA1 numa leitura só, sem o cabeçalho iNES nos três nem no tamanho. Zip/7z: a entrada de dentro, lida aos poucos direto no hash. cue/gdi: a primeira trilha de dados (`MODE1`/`MODE2`; no gdi do Dreamcast a trilha 3), achada só dentro da pasta do `.cue` (`sibling()`); folha com BOM ou em Windows-1252 também vale.
- **Teto de 1,5 GiB:** nenhuma leitura de identidade passa disso (arquivo solto, trilha, entrada de zip/7z; a trilha 3 de um GD-ROM chega a 1,10 GiB). Acima dele, nome, tamanho e serial sem hash. ISO até o teto tem hash; CHD e CSO só pelo serial.
- **Serial do disco** (`serial.rs`, `iso9660.rs`, `sector.rs`, `chd_reader.rs`), em até 2 MiB de dados: PS1/PS2 (`SYSTEM.CNF`), PSP (`PARAM.SFO`), Saturn e Sega CD (cabeçalho), Dreamcast (IP.BIN). ISO, BIN pelo CUE, IMG e CHD (crate `chd`). O índice do CHD é lido inteiro, com limite pelo número de hunks.
- **Arquivo quebrado:** todo tamanho vindo do arquivo tem limite; o pânico do `chd` fica num `catch_unwind` (e um `compile_error!` impede `panic = "abort"`); hunk circular, alocação enorme, CHD com pai e mapa sem marcador de fim são recusados antes.
- **Metadados:** disco sem hash vai ao ScreenScraper por serial e nome (sem `romtaille` no CHD/CSO); 400 num pedido sem hash conta como não achado e o TheGamesDB tenta.
- **Segurança:** erro do reqwest perde a URL antes do log e da tela (levava a senha de desenvolvedor, o login e a senha do ScreenScraper e a chave do TheGamesDB); `FILE` de cue/gdi absoluto, de rede ou com `..` é recusado (no Windows um caminho de rede abria conexão SMB); varredura e scraping sem nome nem caminho de arquivo no log.

## 2026-11-20 — Fliperama procedural e proteção de tela

- O Three.js foi adicionado às ferramentas de geração. A nova cena do
  Fliperama usa um plano com material procedural, iluminação de horizonte e
  grade periódica. O gerador usa o mesmo quadro inicial para pôster e vídeo.
  O vídeo final usa VP9 a 60 fps por 20 s, com
  [quantização fixa](https://www.w3.org/TR/webcodecs-vp9-codec-registration/)
  para reduzir a diferença de cor ao reiniciar o loop.
  A referência do material e do encoder vem da
  [API ShaderMaterial](https://threejs.org/docs/pages/ShaderMaterial.html),
  do [WebGLRenderer](https://threejs.org/docs/pages/WebGLRenderer.html) e do
  [WebCodecs](https://www.w3.org/TR/webcodecs/).
- A proteção de tela é configurada em Aparência. Ativa só na janela em foco
  e no launcher. Teclado, mouse, toque e controle voltam à mesma tela.
  A camada modal ocupa a janela e isola a interação atrás dela com o
  [diálogo modal do HTML](https://html.spec.whatwg.org/multipage/interactive-elements.html#dom-dialog-showmodal).
  O vídeo decorativo mantém a pausa em segundo plano e a imagem estática
  para redução de movimento ou Linux.

## 2026-11-20 — Renovação dos papéis de parede animados

- Circuito, Controles, Floresta 8-bit, Espaço e ReEmu ganharam arte e
  movimento novos, com vídeo VP9 a 900p/30 e loop de 20 s. Os arquivos
  continuam atendendo o papel de parede e a proteção de tela.
- O catálogo com os seis fundos e pôsteres ficou em 12,13 MB. As cinco
  cenas novas registraram 29,96 fps e até 0,45% de quadros descartados
  no teste da proteção de tela com RTX 3060.
  [Medições](ai-context/27-papeis-de-parede-animados.md#comparação-na-proteção-de-tela)

## 2026-11-23 - Configurações por jogo acham o jogo sem CRC

- **Problema:** as configurações por jogo (opções de core, shader, moldura e proporção) iam pelo CRC32 da ROM, então CHD, CSO e ISO grande (sem hash desde o `Kluis6/reemu#55`) ficavam de fora do documento, e uma biblioteca escaneada antes e outra depois do #55 não se achavam.
- **A chave** (`settings_groups.rs`): o CRC32 quando a ROM tem; senão `ID:` e os 16 primeiros hex de um SHA-256 do sistema, do serial, do nome e do tamanho, com um byte zero entre as partes, três separadores e nenhum no fim (serial aparado e em maiúsculas, nome em minúsculas; parte que falta é vazia). Não depende de caminho, e todo `rom` do documento continua com um `crc32` que não é vazio.
- **As dicas:** um campo novo e opcional, `games`, em cada um dos três documentos (opções de core, shaders e molduras, vídeo): `{chave: {system_id, serial?, name?, size?}}`, para toda chave que o documento usa, de CRC32 também. O nome é só o último pedaço do caminho. Uma dica sem `system_id` deixa o documento inválido (`settings_invalid`). A versão continua 1.
- **A ordem na importação:** (1) a ROM daqui com o mesmo CRC32 da chave; (2) senão o mesmo serial no mesmo sistema, sem olhar a caixa; (3) senão o mesmo nome e o mesmo tamanho no mesmo sistema; (4) senão é um jogo que esta máquina não tem e entra em `skippedUnknownGames`. Cada passo só roda se o anterior não achou nada.
- **Nome e tamanho** de uma ROM daqui: o par lido no scan (`ident_name` e `ident_size`, os dois juntos); senão o nome do arquivo e o tamanho dele no disco. Um arquivo que sumiu não casa por tamanho e não derruba nada. O arquivo só é aberto quando precisa: na exportação, para a ROM que uma escolha aponta; na importação, para a ROM que já bateu em sistema e nome.
- **Jogo sem sistema:** a exportação não escreve dica de um jogo com `system_id` vazio (sem CRC32 ele nem entra), para o documento passar na própria conferência.
- **O backup do "Desfazer"** continua pelo id da ROM, e agora cobre toda ROM da biblioteca, com CRC32 ou sem: uma cópia que grava numa ROM sem hash volta com o "Desfazer".
- **Compatibilidade com a v0.1.16:** ela ignora `games` e aceita uma chave `ID:` como um CRC32 que nenhuma ROM dela tem. Lê o documento inteiro, aplica tudo que não é de jogo sem hash e conta esses jogos em `skippedUnknownGames`; nunca `settings_invalid`.
- **Limites:** entre uma biblioteca escaneada antes do #55 e outra depois, CHD, CSO e imagens acima de 1,5 GiB cruzam por nome e tamanho; o resto ainda não cruza: `.cue` e `.gdi` (a linha velha é chaveada pelo texto da folha, a nova pela trilha de dados), imagens de disco dentro de `.zip` ou `.7z`, e qualquer linha velha cujo arquivo tenha outro nome. Isso espera o passo em segundo plano que identifica as linhas antigas. A linha velha não tem serial, então só o nome e o tamanho a alcançam; um serial diferente nunca casa por nome e tamanho, e uma chave de CRC32 só chega por nome e tamanho a uma ROM sem CRC32.
- **Versões:** a v0.1.16 que recebe um documento novo conta os jogos sem CRC32 como jogos que não tem. Os documentos que a v0.1.16 envia não levam dicas, então o encontro entre os dois escaneamentos só começa quando quem envia atualiza e envia de novo. Cada grupo com uma escolha por jogo mostra "mudou desde o envio" uma vez depois da atualização, porque `games` é um campo novo.
- **Conferido:** `cargo test --workspace` (todos verdes), `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `npx tsc -b`, `npx oxlint src` (só avisos que já existiam), `npx vitest run` (443 testes) e `npx vite build`; nos testes de `settings_groups`: chave por serial, por nome e tamanho (linha velha e linha nova, nos dois sentidos), documento lido sem `games`, chave estável, sem caminho e fixa, e o "Desfazer" de uma cópia numa ROM sem CRC32.

## 2026-11-24 — Release v0.1.17

- Papéis de parede renovados com opção estática e proteção de tela configurável.
- Metadados do GameKave com progresso de varredura, comparação de sugestões e imagens personalizadas. Mais dados do Alvanista no perfil.
- Busca de BIOS em pastas locais e reconhecimento de mais sistemas da biblioteca, incluindo Satellaview e Sufami Turbo.
- Ajustes de navegação por controle, contraste e ações nas listas de Configurações.

## 2026-11-24 — Release v0.1.18

- A v0.1.18 leva as mudanças da v0.1.17 para a publicação. O empacotamento da tag anterior foi cancelado após a auditoria de dependências.
- O lockfile usa `cookie` 0.18.3 e `url` 2.5.9 para atender aos avisos [RUSTSEC-2026-0594](https://rustsec.org/advisories/RUSTSEC-2026-0594.html) e [RUSTSEC-2026-0592](https://rustsec.org/advisories/RUSTSEC-2026-0592.html).

## 2026-11-30 — Notificações e chat do Alvanista

- **O que faz:** com a conta do Alvanista conectada e as permissões `notifications` e `chat` autorizadas (botão "Autorizar notificações e chat", no sino, em Mensagens e em Configurações › Perfil), o sino mostra as notificações da conta, um aviso aparece no canto da tela a cada notificação ou mensagem nova, e a tela **Mensagens** (`/mensagens`, item novo na barra lateral) conversa com os Gamers conectados.
- **Rust (`realtime.rs`):** um worker abre o stream SSE do Alvanista (`/api/partner/v1/realtime/stream`), reconecta com espera de 2, 5, 15, 30 e 60 s e, sem sessão ou sem as permissões, dorme até a conexão mudar. Sem dado por 65 s, reconecta. Os eventos viram `alvanista-realtime-event`, e o retrato (contadores, quem está online, preferências) vira `alvanista-realtime-state`. As preferências dos avisos ficam em `alvanista_realtime_prefs.json`, na pasta de dados.
- **O stream não conta como presença:** quem diz se a pessoa está online continua sendo o `POST /presence` (`presence.rs`).
- **Interface:** o hook `useAlvanistaRealtimeEvents` fica no `RootLayout`, porque o `AppShell` sai de cena durante `/play/` e os avisos em jogo nunca chegariam. Em jogo, o aviso de mensagem não tem "Responder", porque navegar encerraria a partida. O de notificação abre o navegador e o jogo segue. O sino separa os avisos do ReEmu dos do Alvanista. Fechar o sino só marca como lidos os do ReEmu.
- **Idioma:** a interface avisa o idioma ao Rust (`alvanista_realtime_set_language`), e o Alvanista escreve os títulos nele. Espanhol ainda volta em inglês.
- **Lado Alvanista:** TellurianCorp/alvanista#1169 (release 2.202.0) traz os escopos, as rotas e o stream. Todo id chega como AlvaID. Quem está online respeita a privacidade de atividade do amigo. Quando o app fica para trás e perde eventos, chega um evento `resync`, e a interface relê tudo. Este PR só pode sair depois do deploy do Alvanista: sem os escopos em produção, o consentimento falha.
- **Conferido:** `cargo test -p reemu-desktop --lib realtime` (5), `cargo clippy -p reemu-desktop --all-targets -- -D warnings`, `cargo fmt --check`, `pnpm --filter app-desktop test` (630), `build` e `lint` (sem aviso novo). A checagem visual foi feita no Vite com um `__TAURI_INTERNALS__` falso: sino, Mensagens com conversa ao vivo (digitando, aviso de outra conversa, envio), Configurações › Perfil e o estado sem permissão.
- **Imagens no chat:** seguem o formato do chat do site e do Companion: a imagem sobe para o CDN do Alvanista e a mensagem leva `![alt](url)` no texto. A conversa mostra a imagem no balão, e selecionar abre maior, com "Abrir no navegador". Prévias e avisos mostram "📷 Imagem" no lugar do markdown. Só são exibidas imagens `https://cdn.alvanista.com/content-images/…`. Com outro endereço o markdown fica como texto, para o app não buscar nada fora do Alvanista.
- **Enviar imagem:** pelo clipe ao lado do campo ou arrastando o arquivo para a janela com a conversa aberta. O Tauri entrega o caminho, não o arquivo, então os dois passam pelo mesmo comando, `alvanista_chat_upload_image`, que lê o arquivo, recusa acima de 10 MB e decide o tipo pelos bytes (JPEG, PNG, GIF, WebP) antes de subir para `POST /api/partner/v1/chat/images`. A imagem fica anexada até o envio, então dá para escrever junto. O `open_in_browser` do Alvanista só abre páginas do site, por isso existe `alvanista_open_chat_image`, que só abre imagens do chat.
- **Lado Alvanista das imagens:** TellurianCorp/alvanista#1172 (release 2.203.0). O upload passa pelo mesmo processamento do compositor do site: a imagem é convertida para WebP, o que tira os metadados (GPS incluído). Envio exige e-mail verificado, como no site. O link é público, como no chat do site: quem tiver a URL abre, e apagar a mensagem não apaga a imagem.

## 2026-12-03 — Netplay: crate do motor de rollback

- **O que é:** a crate `crates/netplay`, o motor de rollback do netplay entre dois ReEmus (fase 2 de 7; RFC: issue #113; spec e decisões no documento de design do netplay, fora do repositório). É puro, sem I/O: entra pacote e frame, sai ação. Nada no repositório chama a crate ainda (isso é o PR 3); fora dela, em código só mudam a linha do membro no workspace e o lockfile; as duas docs também mudam. A fase 1 (harness e frame headless) entrou na main em 2026-12-06 (#114). Números: anel de 16 estados crus, rollback de no máximo 8 frames (além disso a sessão espera), atraso de input de 0 a 4 (automático pelo RTT, até 3; o host decide, a escolha do convidado é um pedido que o host aplica e ecoa, e um valor escolhido não muda mais com o RTT), janela de redundância de até 16 inputs ancorada no ack do outro lado, dois datagramas por tick só enquanto há mais de 16 inputs sem ack, checksum a cada 60 frames (300 para estado grande sem RAM do sistema), deriva com zona morta de 0,5 frame e teto de 2%, 5 s sem pacote é instável e 15 s encerram, o estado da ressinc tem 10 s para chegar (contados do pedido, com o convidado parado), 3 ressincs em 60 s encerram (os dois lados contam), pacotes de até 84 B.
- **Rust (módulos):** `checksum` calcula o xxh32 do estado e escolhe o período; `proto` define o pacote por datagrama e as mensagens de controle; `input` guarda os inputs por porta e frame, com predição e janela de redundância; `ring` guarda os estados salvos do rollback, sem realocar depois do aquecimento; `delay` escolhe o atraso de input pelo RTT; `drift` faz o lado adiantado desacelerar de leve; `handshake` define as mensagens e as regras de compatibilidade; `session` é a máquina de estados que junta tudo e devolve as ações para o filho executar (com `handshake_flow` e `wire`).
- **O que a simulação achou:** os 28 testes de `tests/sim.rs` rodam dois peers sobre um link simulado, com atraso, jitter, perda, reordenação, apagões e mensagens de controle atrasadas, e acharam cinco coisas. (1) Bug real: os inputs do alvo do rollback pendente eram descartados antes de a re-simulação rodar. (2) Mandar "os 16 inputs mais novos" deixa um buraco permanente depois de um apagão em um sentido, então a janela passou a ser ancorada no ack. (3) Um datagrama por tick não carrega inputs velhos e novos com 360 ms de RTT sem bater no limite da própria regra de espera, daí os dois datagramas enquanto o intervalo sem ack passa de 16. (4) A ressinc falhava quando o relógio do convidado andava mais rápido; o piso de descarte do convidado agora é limitado pelo frame do host e fica congelado enquanto o estado da ressinc está a caminho; o convidado espera parado, e o estado tem 10 s, contados do pedido (um teto de 64 frames, perto de 1 s, encerrava a partida num uplink modesto antes de a ressinc ter chance). (5) A espera conta a partir da fronteira contígua dos inputs confirmados, e um peer que para de dar ack por 64 frames encerra a partida.
- **Depois da revisão do branch inteiro:** um único datagrama com `current_frame` absurdo prendia a deriva dos dois lados para sempre; agora um frame além de 64 do nosso, ou o ack de um input que ainda não mandamos, vale como pacote perdido. O host para enquanto não responde ao `ServeResync` e conta os pedidos de ressinc como o convidado conta os estados. O motivo do fim leva o detalhe (`Incompatible(..)` com o que não bateu, `Error(ErrorKind)` com a causa) e o aviso de versão do core vai como dado (`local`, `remote`), para o app traduzir. O convidado recebe as opções do host como `ApplyOptions` antes do estado inicial; a sessão avisa `Stable` quando um pacote volta depois do aviso de instável e expõe o tempo sem pacote e os pacotes descartados; a média de rollback do HUD cobre os últimos 60 frames ao vivo. O handshake recusa fps ou taxa de áudio NaN e dois lados com o mesmo papel.
- **Conferido (sobre a main 0.1.21, 2026-12-07):** `cargo fmt --all --check` (limpo), `cargo clippy --workspace --all-targets -- -D warnings` (limpo) e `cargo test --workspace` (60 suítes, 1247 passaram, 0 falharam, 45 ignorados; 56 unitários e 28 de simulação do `netplay`).

## 2026-12-04 — Netplay: harness de determinismo e frame headless

- **O que faz:** primeira fase do netplay com rollback entre dois ReEmus (RFC: issue #113). Nada muda para quem joga hoje. O loader ganha o modo headless (`GET_AUDIO_VIDEO_ENABLE`: frame sem vídeo nem áudio, só para core de software; GL, Vulkan e Direct3D 11 recusam), o catálogo ganha a lista de cores verificados para jogar online, e um harness prova, por core, três coisas: um gêmeo que faz rollbacks termina igual a um gêmeo que não faz, a RAM volta igual em 50 pontos de salvar, avançar e restaurar, e um rollback de 4 frames cabe em um tempo de frame.
- **Rust (`core-loader-desktop`):** `DesktopCore::set_headless` e `run_headless_frame` (`ffi_state.headless` descarta vídeo e áudio do frame no frontend, então um core que ignora o ambiente 47 também fica mudo; `renders_in_hardware()` é a única porta). O core falso dos testes ganhou a opção `testcore_av` (`obedece` ou `ignora` o ambiente 47) e espelha na WRAM o número do frame e as máscaras das portas 0 e 1; os dois testes headless rodam também no modo que ignora. `tests/netplay_harness.rs`, teste `verify_core`, aperta as duas portas com sequências tiradas da mesma semente:
  - **Gêmeos com rollback:** dois processos filhos, hash xxh32 da RAM a cada 60 frames, B começa 1,5 s depois de A. A joga tudo ao vivo; B faz um rollback a cada 60 a 180 frames, de 1 a 8 frames, tirados da semente: salva no frame k, joga d frames com o último input real de cada porta, restaura, re-simula d − 1 frames em headless com o input real e joga o frame k + d ao vivo. Na CI, o core falso conta na SRAM os frames headless (B tem de re-simular em headless, A nunca) e a semente tem hash dentro de uma janela re-simulada. Os hashes saem só de estados finais, então B só empata com A se o rollback não deixar rastro.
  - **Fidelidade em 50 pontos:** salva, avança 8 frames, restaura, re-simula os mesmos 8 (7 em headless e o 8º ao vivo, como o motor) e compara a RAM; mais um ponto no contexto de savestate normal.
  - **Orçamento:** `restore + 4 × (serialize + headless) + serialize + ao vivo ≤ 1e6 / fps` µs, pela média (o motor salva antes de cada frame re-simulado e antes do frame ao vivo); a linha `BUDGET` mostra também o pior caso.
  - **Configuração:** variáveis `REEMU_NETPLAY_CORE`, `ROM`, `SYSTEM`, `FRAMES`, `SEED`, `DATE` e `BUTTONS`. Valor inválido, ou só uma de `CORE` e `ROM`, derruba o teste; nenhuma das duas mantém o aviso e pula. Dependência nova só de teste (dev-dependency do `core-loader-desktop`): `twox-hash` 2 (MIT, só `xxhash32`).
- **Rust (`core-catalog`):** `netplay::NETPLAY_VERIFIED` (`core_id`, `library_version`, `tested_on`, `machine`, `buttons`, `quirks`, `state_bytes`, `rollback_us`, `budget_us`, `notes`) e `netplay_verified(core_id)`. A lista é dado, não código: cada entrada é a linha `VERIFIED` de uma rodada real, só `notes` é escrito à mão, cores casam por `core_id` e uma `library_version` diferente só avisa. `machine` é informativo.
- **Gêmeo B parte do estado de A:** depois do primeiro frame ao vivo, A serializa o estado (contexto normal) num arquivo temporário e B o carrega antes de seguir, como o convidado carrega o estado do host no handshake. Um core que sorteia RAM ou registradores no boot só passa se o savestate levar tudo o que o sorteio tocou. Foi o que decidiu o sameboy: sem a passagem, os gêmeos divergiam já no primeiro hash (frame 60), mesmo sem rollback e sem botão; com ela, 166 hashes iguais com 80 rollbacks. As linhas `DONE` e `TWINS` dizem `handoff=`; o controle negativo (sementes diferentes) continua divergindo.
- **Cores verificados (2026-12-04, Windows x86_64, 10.000 frames, 80 rollbacks, 166 hashes iguais, B partindo do estado de A, 50 pontos de fidelidade, duas portas, quirks de serialização 0x0 em todos):** fceumm ((SVN) fb919fb, estado de 13.776 B, rollback de 4 frames em 1.013 µs de 16.639), mesen (0.9.9, 19.456 B, 6.136 µs de 16.639), snes9x (1.63 204ea1c, 823.407 B, 1.541 µs de 16.639), sameboy (1.0.5 90e2899, 252.682 B, 6.736 µs de 16.743) e vbam (2.1.3 115defb, 723.452 B, 3.901 µs de 16.743, máscara 0x0dfd). Máscara 0x0fff nos outros quatro. Os tempos são de uma máquina em uso: o orçamento do vbam deu 3,9 ms na rodada completa e 8,6, 16,0 e 23,5 ms em três medições isoladas do teste de orçamento na mesma noite (a de 23,5 ms com pior caso de 115 ms, máquina ocupada); a ficha traz a rodada completa que passou. Jogo com relógio de tempo real (RTC) não foi verificado: a rodada com cartucho de relógio é o próximo passo do harness, agora que um portátil passou.
- **PicoDrive e BlastEm (segunda rodada de Mega Drive):** picodrive passa sem rollback e na fidelidade de 50 pontos, e diverge nos gêmeos com rollback depois de um único restore, até sem botão apertado (frame 660 com a semente 1, 360 com a 2): o mesmo padrão de gambatte e mgba. blastem (1.0.1-pre) passou inteiro com uma ROM (estado de 141.704 B, rollback de 4.032 µs de 16.688) e divergiu com outra no frame 6.180, também com rollback; um core cujo veredito depende da ROM não entra na lista. O Mega Drive continua sem core de netplay; o caminho é patch upstream (Genesis-Plus-GX, PicoDrive ou BlastEm).
- **VBA-M e os botões:** com a máscara cheia, os gêmeos com rollback divergiam (frame 840 com a semente 1); sem rollback passam com qualquer máscara; com rollback passam com 0x0dfd (B, Select, Start, direcional, A, L e R, os botões que o GBA tem) nas sementes 1, 2 e 3 e divergem com 0x0202 (só X e Y). Como o turbo do gambatte: X e Y movem estado fora do savestate no glue. A ficha guarda 0x0dfd e o netplay só entrega esses botões ao core.
- **Gambatte e mgba fora da lista:** passam nos gêmeos sem rollback e na fidelidade de 8 frames, mas divergem nos gêmeos com rollback (gambatte no frame 1.260, com a máscara 0x01fd; mgba no frame 600). Salvar e restaurar o estado, mesmo sem previsão errada nem frame headless, muda a partida centenas de frames depois: um único restore depois do frame 1.030 basta para o gambatte divergir no 1.260, e um depois do frame 199 basta para o mgba divergir no 660. Desligar o rollback faz os dois passarem; tirar o atraso de B, a porta 1, a previsão, os saves extras ou o headless não muda nada. Outras sementes e outra ROM de Game Boy também divergem. No gambatte, só com botão apertado: o glue libretro (`libgambatte/libretro/libretro.cpp`, commit `df3ed0764df4855e5c37ad7ef9b5d67eb8d257d1`) chama `frame_pacing_reset()` no `retro_unserialize`, que zera `libretro_samples_count` e `libretro_frames_count`, os contadores que decidem quando um `retro_run` repete o quadro sem emular (causa provável, lida no fonte). No mgba, mesmo sem botão apertado; causa não identificada: a hipótese do idle loop (opção `mgba_idle_optimization` em "Don't Remove", confirmada como aplicada ao core) não muda o resultado, que diverge no mesmo frame 600 com os mesmos hashes.
- **Gambatte e os botões:** com a máscara cheia, a fidelidade falhava em um ponto que dependia da semente e não da ROM (duas ROMs, mesmo ponto). O mesmo glue tem turbo A/B em X/Y (`turbo_a_counter`, `turbo_b_counter`) e troca de paleta em L/R (`palette_switch_counter`), contadores estáticos fora do `GB::saveState`. Experimento na fidelidade (semente 1): 0x0dfd (B, A, Select, Start, direcional, L e R) passa; 0x03fd (com X) e 0x0fff falham no ponto 7 (frame 2.256). O X está confirmado pelas rodadas (0x03fd falha no ponto 7, 0x01fd passa). A rodada 0x01ff (Y sem X) PASSOU com a ROM e a semente testadas, então o Y sai pelo mesmo mecanismo lido no fonte (`turbo_b_counter`, o mesmo código do `turbo_a_counter`), não por evidência de rodada. L e R passam (0x0dfd) e ficam de fora porque o Game Boy não tem L/R; a máscara do gambatte seria 0x01fd, mas ele saiu da lista pelo rollback. O harness ganhou `REEMU_NETPLAY_BUTTONS`, a tabela guarda a máscara que passou, e o netplay só entrega esses botões ao core.
- **Genesis Plus GX reprovado:** falha cedo e em toda variação (ponto 0 com uma ROM, ponto 10 com outra; duas sementes; os dois contextos de savestate, `RUNAHEAD_SAME_INSTANCE` e normal; e também sem nenhum botão apertado). Com o harness final, os gêmeos com rollback divergem no frame 1.560 e a fidelidade sozinha falha no ponto 4 (frame 1.632). `state_save` e `state_load` (`core/state.c`, commit `483e746af3bab074f9320b1bc04bdec1677d4b63`) não serializam `gamepad[]` (contador do TH, timeout, latência comparada com `m68k.cycles`) nem os latches do Master Tap e do 4-WayPlay (`flipflop[]`, `latch`), e `core/input_hw/gamepad.c` (commit `21e401225cc3957a53275791a43011660eaf49b3`) não tem save/load; `retro_serialize` e `retro_unserialize` (`libretro/libretro.c`, commit `9672f3290c55b620d60d6a5f1db3ea4503cbe29c`) só chamam os dois. Um rollback restauraria o pad com estado velho. Caminhos: PR upstream no Genesis-Plus-GX, ou PicoDrive/BlastEm como core de Mega Drive para netplay.
- **Conferido:** `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace` (57 suítes, 1142 passaram, 0 falharam, 43 ignorados); `cargo test -p core-loader-desktop --features test-fixtures` (8 suítes, 82 passaram, 0 falharam, 14 ignorados); `cargo test -p core-catalog` (21 passaram); `verify_core` rodado à mão em dez cores (fceumm, mesen, snes9x, sameboy e vbam passam; gambatte, mgba, genesis_plus_gx, picodrive e, com a segunda ROM, blastem divergem nos gêmeos com rollback). Sem drift nos bindings TS.

## 2026-12-05 — Netplay: o filho joga a partida

- **O que faz:** terceira fase do netplay (RFC: issue #113). O processo filho que hospeda o core agora roda a partida: dois filhos, no mesmo PC, trocam input por um link e o motor da crate `netplay` faz o rollback. O pai ganha a API em `emu-session` e um modo de desenvolvimento para dois apps no mesmo PC trocarem um código colado à mão. Não há interface nem sinalização ainda: o PR 4 traz o transporte entre máquinas (STUN, TURN, QUIC), ainda com o código colado; o convite pelo Alvanista e a interface vêm em fases depois dele. Para quem joga hoje nada muda: o modo dev só liga com `REEMU_NETPLAY_DEV=1`.
- **Rust (`core-ipc`):** mensagens de netplay entre pai e filho (preparar, informar o outro lado, começar, atraso de input, pausar, parar) e os eventos de volta (`NetplayEvent`).
- **Rust (`netplay-link`):** crate nova com o `LoopbackLink`, um link UDP sem cifra; o filho faz `bind` em `127.0.0.1` e anuncia só esse endereço, então serve para dois ReEmus no mesmo PC. Candidatos nas interfaces reais chegam no PR 4.
- **Rust (`core-host-desktop`, o filho):** `NetplayHost` e o laço da partida: o filho segura o início até o `start` local dos dois lados, roda o motor frame a frame (salva, prevê, volta e re-simula em headless) e entrega ao core só os botões da máscara verificada. Protege a SRAM do convidado: o save do convidado nunca é gravado durante a partida, e a SRAM do host viaja no estado inicial.
- **Rust (`emu-session`):** `netplay_prepare`, `netplay_peer`, `netplay_start`, `netplay_set_input_delay`, `netplay_pause`, `netplay_stop`, `netplay_active` e `set_netplay_sink`. A sessão devolve a impressão digital e os candidatos do preparo e entrega os eventos ao sink do app.
- **Rust (app, `netplay_dev.rs`):** cinco comandos Tauri, sempre registrados e que recusam tudo sem `REEMU_NETPLAY_DEV=1` no início do app. `netplay_dev_host` prepara e devolve um código `reemu-np1:`, `netplay_dev_join` cola o código do outro lado (no convidado também prepara e devolve o código dele), `netplay_dev_start`, `netplay_dev_state` (os últimos 50 eventos) e `netplay_dev_leave`. O código é a codificação bincode de `session_id`, impressão digital e candidatos, em base64 sem padding. A máscara de botões vem da ficha do catálogo quando o core está na lista (o aviso volta na resposta se a pedida diferir); core fora da lista usa a pedida e avisa. Os eventos saem também como o evento Tauri `netplay-status`.
- **Trancas durante a partida:** rewind desligado, cheats zerados, e `SetCheats`, `RestoreState`, `SetCoreOption` e `InitAchievements` recusados. O save state devolve `None`. Não há avanço rápido, câmera lenta nem frame a frame porque o filho não tem essas mensagens. `GET_VARIABLE_UPDATE` não é forçado a falso: a intenção (opções fixas durante a partida) é atendida recusando `SetCoreOption`.
- **Roteiro do modo dev (dois apps no mesmo PC):** os dois sobem com `REEMU_NETPLAY_DEV=1`, abrem o mesmo jogo e o mesmo core, com o hardcore do RetroAchievements desligado. O host chama `netplay_dev_host` e copia o código; o convidado cola com `netplay_dev_join` e copia o código que volta; o host cola esse com `netplay_dev_join`; os dois chamam `netplay_dev_start`; acompanha-se por `netplay-status` ou `netplay_dev_state`; `netplay_dev_leave` encerra. O filho anuncia só `127.0.0.1`, então dois PCs não funcionam até o PR 4. O roteiro completo está no `//!` do módulo e NÃO foi executado: subir um segundo app ao lado do `tauri dev` na mesma máquina não foi tentado, e a execução manual segue pendente.
- **Conferência:** os seis testes de `crates/emu-session/tests/netplay_loopback.rs` sobem dois filhos reais e passam (sem jogo os comandos falham limpo; partida completa por loopback; a SRAM do convidado nunca é gravada; sumiço do outro lado encerra uma vez, também durante o handshake; link morto trava e encerra sem rodar frames), cerca de 78 s no conjunto, com o `PeerLost` aparecendo 15,0 s depois do corte. A suíte de `emu-session` inteira leva cerca de 90 s. Com core real, pelo teste ignorado `real_core_plays_for_minutes_without_desync` (`netplay_loopback.rs`): snes9x por cinco minutos (cerca de 18 mil frames por lado, rollback máximo 2, nenhuma parada, nenhuma ressinc, sem `Desync`) e fceumm por um minuto (frame 3.594 nos dois lados, mesmas contagens). Os cinco comandos do app têm testes unitários só do código de conexão (ida e volta, prefixo errado, base64 inválido, bincode truncado, comprimento absurdo), da decisão da máscara e da fila de eventos; os comandos em si só rodam com o app aberto.
- **Limites:** o RetroAchievements em hardcore não é desligado pela partida neste PR, então o modo dev exige o hardcore desligado. E o RetroAchievements não roda durante a partida, nem em softcore: o laço da partida (`run_netplay_frame`, no `main.rs` do filho) nunca chama o frame nem o idle do runtime do RA (fora da partida, o frame sai do `run_one_frame` e o idle da espera com o jogo pausado); o plano 4 decide entre softcore e desligado. O `Connected` sai antes de chegar qualquer pacote do outro lado (o UDP não tem conexão), então, com um código errado ou velho, o jogo de quem colou fica parado até o `PeerLost`, 15 s depois; um estado de "esperando o outro jogador" fica para a fase da interface. O indicador de rewind do app pode mostrar "ativo" durante a partida, embora o filho recuse voltar. Em loopback o motor mede o RTT em frames inteiros (cerca de 16,6 ms, porque cada lado esvazia o link uma vez por frame): o atraso automático chega a 1 frame com RTT real de cerca de 17 ms, não de cerca de 33 ms. O core falso dos testes não percebe um input errado dentro de um frame re-simulado; quem cobre isso é o harness de determinismo. Um atraso de input escolhido pelo convidado antes do início cai no meio da partida. O `VersionWarning` ainda não tem evento no app.

## 2026-12-05 — Netplay: o transporte entre máquinas

- **O que faz:** quarta fase do netplay (RFC: issue #113). O filho deixa o loopback e joga pela rede de verdade: dois ReEmus em PCs diferentes se acham, escolhem o melhor caminho (IPv6 direto, IPv4 direto ou relay TURN) e trocam input por QUIC cifrado, com a impressão digital do certificado de cada partida pinada no código de conexão. O código ainda é colado à mão (chat); a sinalização pelo Alvanista e a interface vêm nas fases seguintes. Para quem joga hoje nada muda: o modo dev só liga com `REEMU_NETPLAY_DEV=1`.
- **Rust (`netplay-transport`):** crate nova. `stun` e `turn` escritos a partir das RFCs 5389/8489 e 8656 (o cliente TURN reenvia `ChannelBind` a cada 240 s e `Refresh` na metade do tempo de vida); `candidates` levanta os candidatos (um IPv6 e um IPv4 pela rota da máquina, os refletidos pelo STUN e o relay; nunca publica loopback); `cert` gera um certificado por partida; `probe` escolhe o caminho (o host decide e o convidado segue, por um datagrama `CHOICE`); `quic` e `link` montam o QUIC pinado (`quinn`) com mensagens de controle (teto de 64 MiB) e blobs de estado, o do frame 0 e o de ressinc, num stream unidirecional (teto de 256 MiB). `prepare` abre o socket dual-stack `[::]:0` (sem IPv6, `0.0.0.0:0`) e uma task mantém o socket quente, com um Binding ao STUN e ao TURN a cada 15 s entre o preparo e o `connect`.
- **Rust (`core-host-desktop`, o filho):** `netplay_prepare` chama `link::prepare` e `netplay_connect` chama `link::connect`, no lugar do `LoopbackLink`. O convidado espera até 60 s (`PEER_PATIENCE`) pela sonda do host, porque o código viaja pelo chat. `REEMU_NETPLAY_LINK=loopback` segue valendo para os testes; `REEMU_NETPLAY_NO_V6=1` é uma variável de teste que faz o preparo descartar o IPv6 (`PrepareOptions { relay_only, ipv4_only }`).
- **Rust (`core-ipc`, `emu-session`):** `RelayCredentials` (o `Debug` redige usuário e senha), `relay_only` e a lista STUN no pedido de preparo; `emu-session` reexporta `RelayCredentials` e `NetplayEvent`.
- **Rust (app, `netplay_dev.rs`):** o modo dev lê `REEMU_NETPLAY_STUN` (padrão `stun.cloudflare.com:3478` e `stun.l.google.com:19302`), `REEMU_NETPLAY_TURN_URLS`, `REEMU_NETPLAY_TURN_USER`, `REEMU_NETPLAY_TURN_PASS` (o relay só entra com as três) e `REEMU_NETPLAY_RELAY_ONLY=1`. A senha não aparece em log nem em evento.
- **Roteiro do teste de campo (Edward e Luis, Windows, firewall padrão):** está no `//!` de `netplay_dev.rs` e no corpo do PR: host `netplay_dev_host` e código pelo chat; convidado `netplay_dev_join` e código de volta; host `netplay_dev_join` (até 60 s) e `netplay_dev_start` nos dois; `netplay_dev_state` mostra `PathSelected` e `Stats`. Três cenários: os dois com IPv6 (`Direct6`), `REEMU_NETPLAY_NO_V6=1` sem credencial (`Direct4`) e `REEMU_NETPLAY_RELAY_ONLY=1` com a credencial (`Relay`). Anotar `rtt_ms`, `rollback_frames_avg`, `rollback_max`, `stalls` e os GB do relay no painel da Cloudflare. Entre duas casas, dado como concluído em 2026-12-07; os números por cenário não foram registrados.
- **Conferência:** com core real (fceumm), cinco minutos pelo transporte real (QUIC, pelo endereço roteado da máquina, caminho `Direct4` com RTT de sonda de cerca de 140 a 180 µs): frame 17.992 no host e 17.991 no convidado, 0 desync, 0 paradas, 0 ressincs, 0 pacotes perdidos, rollback máximo 1 (média de 0,03 a 0,05), atraso de input 1, `rtt_us` entre 16,6 e 22,3 ms (o Ping/Pong do motor tem granularidade de um frame). Testes de `netplay-transport` cobrem STUN, TURN contra um servidor falso, sonda, QUIC pinado, `prepare` e `connect` pela rede da máquina e `ipv4_only`. Teste de campo: quando houver.
- **Limites:** o cliente TURN ainda não verifica o `MESSAGE-INTEGRITY` das respostas (limite conhecido, a revisar depois do teste de campo). O timeout de ociosidade do QUIC (15 s) não vira erro de link, porque o `PeerLost` do motor já cobre. O levantamento nunca publica loopback, então o teste de dois filhos por QUIC precisa de uma interface com rota. Esta máquina não tinha rota IPv6, então o `Direct6` não foi exercitado de ponta a ponta (o cenário 1 do teste de campo cobre). O RetroAchievements para de rodar a partir do `Connected` e o modo dev exige o hardcore desligado (como no PR 3). O `connect` bloqueia o laço do filho por até cerca de 75 s e `manifest_for` de disco bloqueia o preparo; `NetplayHost::new` com erro depois do `connect` não manda `Bye` (o par termina por `PeerLost` aos 15 s); a pausa local ainda não espera o `PausedAck`. Tudo isso está na Fase 5 do `TASKS.md`.

## 2026-12-06 — Site redesenhado

- **Primeira dobra:** sai o carrossel; o hero é um cartão com moldura e, ao fundo, um mosaico de colunas desencontradas com capturas de jogos do catálogo do Alvanista (`site/screens/hero/`, 640 px; pixel art ampliada com `pixelated`). Título "Seus clássicos. Sua coleção. Uma experiência moderna." e só o download recomendado. O texto de apoio do hero fica oculto até o dono do projeto aprovar.
- **Menu:** aba preta que desce da moldura com os links, o seletor de idioma só com bandeiras (padrão *select-only combobox* do WAI-ARIA APG; bandeiras em SVG porque o Windows não desenha emoji de bandeira) e o "Baixar" como botão primário do Fluent. O menu rola com a página.
- **Proporções:** `--frame`, `--card-r` e as medidas da aba em `site/src/input.css`. O `--frame` é a margem lateral de todas as seções e o espaço entre os cartões.
- **Seções:** cartões de recursos, galeria com setas e barra de progresso, "Muito além de jogar", o convite "Conheça o Alvanista" (link para o site, sem ampliador), faixa "Baixe o ReEmu" e a lista de versões na largura útil. Saem as menções a anúncios e assinatura e a linha dos controles.
- **Animações:** Motion 14.14.0 (`animate`, `stagger`, `inView`, `scroll`, `hover`, `press`; documentação em <https://motion.dev/docs>). Com `prefers-reduced-motion`, nada anima.
- **Conferido:** renderização em 1707×960, 1440×900, 1366×650, 1024×700 e 390×800 (`scripts/ui-render.py`): hero inteiro na primeira dobra, margens e espaços iguais à moldura, sem rolagem lateral, nos três idiomas.

## 2026-12-06 — Presets de shader do usuário

- **O quê:** o usuário salva o shader e os ajustes de um escopo como um preset com nome e descrição, num banco geral, e aplica em qualquer escopo (padrão, plataforma ou jogo) de qualquer core. Plano e decisões em `docs/ai-context/31-presets-de-shader.md`; o dono escolheu o modelo por referência: editar o preset muda todos os lugares que o usam.
- **Banco:** migração `0028_shader_user_presets.sql` (`shader_user_presets`, nome único com `COLLATE NOCASE`, e `shader_user_preset_params`). Cada preset tem também uma linha `user:<id>` em `shader_presets` apontando para o shader-base, então as atribuições e a cascata não mudaram. A resolução junta padrões do shader → valores do preset → ajustes do escopo. Excluir converte cada uso no shader-base com os valores do preset por baixo dos ajustes do escopo.
- **Comandos:** `list_`, `save_`, `update_`, `rename_`, `duplicate_` e `delete_shader_user_preset` (`commands/shader_presets.rs`); `set_shader` aceita `user:<id>` e aplica o shader-base com os valores.
- **Sincronização:** `ShadersDoc` leva `user_presets`, e cada atribuição com preset leva o shader-base, os valores já combinados e a referência em `user_preset`. Uma versão anterior ignora os campos novos e mostra o mesmo visual.
- **Interface:** aba "Meus presets" no seletor de shader (Configurações e página do jogo), botões abaixo dos parâmetros e menu do card com Renomear, Duplicar e Excluir. Fontes: Fluent 2 Dialog, Menu e Field (<https://fluent2.microsoft.design/components/web/react/core/dialog/usage>, <https://fluent2.microsoft.design/components/web/react/core/menu/usage>, <https://fluent2.microsoft.design/components/web/react/core/field/usage>): título curto, botões que respondem ao título, alerta para exclusão, ação destrutiva por último no menu, validação no Field. O formulário usa `noValidate` para a validação ser a do Field, e não o balão do navegador que o `required` do Input dispara. Plural "sem ajustes" pelo sufixo `_zero` do i18next (<https://www.i18next.com/translation-function/plurals>), porque o `Intl.PluralRules` do pt-BR põe o 0 em `one`. Formato do Simple Preset do libretro (`#reference`, <https://docs.libretro.com/guides/shaders/>) estudado para a fase 5; a sintaxe das linhas de parâmetro não está nessa página e fica como não verificada.
- **Conferido:** `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; testes dos comandos de preset (7, incluindo shader-base ausente) e de `settings_groups` (52); `npx tsc -b`; `vitest` (684, incluindo `locales.test.ts`); `scripts/ui-render.py` nos temas `reemu` e `claro`: lista, menu, diálogos de salvar e excluir, nome vazio e nome em uso, Esc e (B) fechando o alerta, foco de volta ao "⋯" e a página do jogo. Testado pelo dono do projeto no app: funcionando.

## 2026-12-06 — pnpm 12.26.0

- Pedido do dono do projeto. A 12.26.0 é a `latest` estável no npm (a 12.27.0 está só em `next`). Notas lidas em <https://github.com/pnpm/pnpm/releases> (12.11.1 a 12.26.0; 12.9 e 12.10 não foram lidas). Instalação e atualização: <https://pnpm.io/installation> (no Windows, a recomendada é pelo npm) e <https://pnpm.io/cli/self-update>.
- Nada nas notas afeta o projeto: o lockfile segue `lockfileVersion: '9.0'` (o v13 é opcional), o lockfile não tem variantes de plataforma (a quebra da 12.23), e o Node 24 é suportado.
- `packageManager` passa a `pnpm@12.26.0` (o CI lê esse campo). O `pnpm-lock.yaml` muda só em `packageManagerDependencies` e nos pacotes `@pnpm/exe.*`. Conferido com `pnpm install --frozen-lockfile` e `pnpm run build` do `app-desktop`.

## 2026-12-09 — Netplay: o pai, a conta Alvanista e a tela

- **O que faz:** quinta e sexta fases do netplay por rollback (RFC: issue #113). Liga o processo pai do ReEmu à sinalização pela conta Alvanista e entrega a experiência completa na interface: botão "Jogar online" na página do jogo, lobby com os Gamers conectados, diálogo global de convite recebido, HUD de latência e rollback, menu de pausa adaptado para partida online, tela Configurações > Jogo online e documentação completa em `docs/ai-context/32-netplay-rollback.md`.
- **Rust (`alvanista/`, `realtime.rs`, `db`, `ra.rs`, `emu-session`):** escopo `SCOPE_NETPLAY` (`"netplay"`), capaz de abrir sozinho o stream SSE; roteamento dos quadros `netplay_*` para `NetplayState::on_frame` e mapeamento dos erros do servidor (`invitee_busy`, `already_invited`, `expired`, `invalid_state`, `netplay_not_found`, `netplay_unavailable`). `RomsRepo::find_by_md5` casa o `content_md5` do convite sem diferenciar caixa no SQLite local para o MD5 nunca chegar ao frontend. `RaState` lembra a última `RaSessionConfig` e o `active_game_id`, e `ra::rearm_achievements` alterna para softcore antes do preparo e restaura hardcore ao fim sem duplicar chamadas ao GAS ou ao Meu Log. `emu_session::core_version` lê apenas a biblioteca do core pedido.
- **Rust (`netplay/flow.rs`, `netplay/dto.rs`, `netplay/alvanista.rs`, `netplay/mod.rs`, `netplay_dev.rs`, `system.rs`, `gamelog.rs`):** máquina de estados pura em `flow.rs` garantindo no máximo um `POST /connected` e um `POST /end` por partida e DTOs `ts-rs` sem credenciais do relay; cliente HTTP `AlvanistaSignaling` sobre `Client::authed_json`; `NetplaySink` único instalado por `netplay::init` com fan-out para `netplay_dev::on_event` (evento renomeado para `netplay-dev-log`); nove comandos Tauri de partida e `get_netplay_settings` / `set_netplay_settings` em `app-settings.json`; `netplay_session_id` incluído em `/api/partner/v1/play-sessions/sync` quando a partida entra em `Running`.
- **Frontend (`packages/app-desktop`):** store único `useNetplayStore` e assinante `useNetplayEvents` montado em `RootLayout`; `RomDetail` com botão secundário "Jogar online" e dica do motivo quando desabilitado; `PlayScreen` abrindo `NetplayLobby` na intenção `host` e chamando `netplayAccept` na intenção `accept`; `NetplayGameCard` com notas de versão verificada (D219), jogo sem id no catálogo (D220), controle único por lado (D224) e relógio interno (D225); `NetplayInviteDialog` global com contagem até expirar e confirmação ao trocar de jogo aberto; `NetplayHud` com tons normal, âmbar e vermelho e progresso de estado inicial; `PauseMenu` travando save states e cheats durante a partida e expondo conexão, atraso de input e "Sair da partida"; `SettingsNetplay` em `/settings/jogo-online`; regras amigáveis em `lib/errors.ts`; textos em `pt-BR`, `en` e `es`.
- **Conferido:** `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace` (incluindo os 25 testes unitários do módulo `netplay`, `realtime`, `ra`, `system` e `db::find_by_md5`); `pnpm --filter app-desktop lint`; `pnpm --filter app-desktop test` (todas as 85 suítes, incluindo `locales.test.ts`, `useNetplayStore`, `NetplayGameCard`, `NetplayLobby`, `NetplayInviteDialog`, `NetplayHud`, `PauseMenu`, `SettingsNetplay` e `errors.test.ts`); `pnpm --filter app-desktop build`.
- **Limites:** `netplay_swap_sides` devolve `unsupported` (`swapSidesSupported: false`) até o filho implementar `NetplaySwapSides` nos dois lados; a oferta de ROM (`rom_offer: false`) permanece para a Fase 7. O teste de campo entre duas máquinas com sinalização real depende da publicação das rotas `feat/netplay-signaling` e variáveis TURN no servidor do Alvanista.

## 2026-12-10 - Netplay: 14 cores certificados e troca de controles P1/P2

- **Cores verificados (`crates/core-catalog/src/netplay.rs`):** rodadas reais do harness oficial (`verify_core`, 10.000 frames em duas portas, gêmeos com rollback, 50 pontos de fidelidade e orçamento de rollback de 4 frames) certificam mais 9 cores: `snes9x2005_plus_libretro`, `snes9x2010_libretro`, `nestopia_libretro`, `quicknes_libretro`, `clownmdemu_libretro` (validado em duas ROMs distintas de Mega Drive), `gearsystem_libretro` (Master System/Game Gear/SG-1000), `stella2014_libretro` (Atari 2600), `vba_next_libretro` e `gpsp_libretro` (GBA, `0x0dfd`). Documentados os cores recusados na rodada (`snes9x2005`, `mednafen_supafaust`, `smsplus` e `fuse`).
- **Troca coordenada P1/P2 (`crates/netplay`, `core-ipc`, `core-host-desktop`, `emu-session`, `src-tauri`, `app-desktop`):** o host agenda `Control::SwapSides { effective_frame, swapped }` (ou atende `Control::SwapSidesReq` do convidado) sem embaralhar os slots históricos da `InputQueue`, emitindo `NetplayEvent::SidesSwapped { local_port }`. `NetplayStatusDto` expõe `localPort` e `swapSidesSupported: true` em `Running`; `NetplayHud` exibe `P1`/`P2`, `PauseMenu` mostra o botão de troca de controle e `useNetplayEvents` exibe o toast em `pt-BR`, `en` e `es`.

## 2026-12-10 - Social e Chat Alvanista: iniciar conversa da Minha Rede, Ctrl+V no chat, perfil completo de contato e sincronizacao em lote da Colecao

- **Chat direto e colagem de imagem (`Network.tsx`, `ProfileHero.tsx`, `Messages.tsx`, `realtime.rs`):** cada Gamer listado em Minha Rede e cada pagina `/rede/:contactId` agora oferecem acao direta de mensagem abrindo `/mensagens?c=<AlvaID>`; `Messages.tsx` aceita colar imagens da area de transferencia com `Ctrl+V` (`alvanista_stage_chat_image`), validando magic bytes PNG/JPEG/GIF/WebP e teto de 10 MB antes de anexar no compositor.
- **Perfil completo de contato (`ContactProfile.tsx`, `social.rs`, `alvanista/client.rs`):** consulta `alvanista_contact_profile` (`/api/v1/public/profiles/:username`, respeitando `state: "restricted"`) e `alvanista_contact_checkins` (com filtro estrito por `actor_id` e paginacao sob demanda), exibindo capa, bio, nivel, plano, reino, selos recentes, estatisticas do Alvanista, plataformas principais, jogos em comum com a biblioteca local, zerados e check-ins publicos.
- **Sincronizacao da biblioteca com a Colecao (`collection.rs`, `AlvanistaGalleries.tsx`, `SettingsMetadata.tsx`):** `alvanista_collection_sync_library` agrupa os `game_uuid` resolvidos localmente (somando o tempo jogado entre copias), consulta `/api/partner/v1/collection/status` em lotes de 200 e vincula na Colecao do Alvanista apenas o que falta ou teve avanco de tempo de jogo.

## 2026-12-11 — Ícones revisados contra o Windows e o Xbox

- **Revisão:** os 121 ícones do frontend (`@fluentui/react-icons` 2.0.347, os Fluent System Icons do Windows 11). A navegação já segue o Xbox e o Windows: Início (Home), Biblioteca (Library), Configurações (engrenagem), Minha Rede (pessoas), Mensagens (balão), notificações (sino), energia (Power), conquistas (troféu), captura (câmera), tela cheia, e no hub de Configurações Perfil (pessoa, como Contas), Aparência (pincel, como Personalização), Áudio (alto-falante, como Som), Atalhos (teclado), Controles (controle do Xbox, como Jogos/Dispositivos) e Sistema (monitor).
- **"Atualizar" usa a seta circular:** oito botões de recarregar (Conquistas, Rankings, Minha Rede, Radar de Criadores, painéis de conquistas e rankings do jogo e "Buscar dados de novo" na página do jogo) usavam o ícone de sincronizar (`ArrowSync`), enquanto Mensagens e Perfil já usavam `ArrowClockwise`. No Windows, recarregar é a seta circular e as duas setas ficam para sincronização. O `ArrowSync` continua onde há sincronização ou atualização de pacote (nuvem, coleção, pacote de shaders, BIOS).
- **"TV e Transmissão" usa o ícone de transmitir (`CastRegular`):** antes era a TV, o mesmo ícone da aba Vídeo de Aparência.
- **Fontes:** Segoe Fluent Icons (<https://learn.microsoft.com/en-us/windows/apps/design/style/segoe-fluent-icons-font>): glifos separados "Refresh" (E72C) e "Sync" (E895), "ProjectToDevice" (F117) e "TVMonitor" (E7F4). A página não diz quando usar cada um: a escolha segue o uso do próprio Windows e fica marcada como não verificada na documentação. Fluent 2, iconografia (<https://fluent2.microsoft.design/iconography>): os ícones são nomeados pela forma, não pela função. Para o Xbox não há guia oficial de ícones publicado; a comparação é com a interface do app e do console.

## 2026-12-11 — Minha rede: abas dentro do card geral

- **`Network.tsx`:** as abas Gamers e Partidas saíram do papel de parede e foram para um cabeçalho dentro do card geral, no mesmo molde de Conquistas (`padding` L/XXL, `marginLeft: 0`). O título e o card ficam colados, como nas outras telas. Sem a parede atrás, as abas usam as cores do tema (saiu o `reemu-on-wallpaper` e o ajuste de cor no hover).

## 2026-12-11 — Simple Vibes revisado (contraste, só cinza, traço nos cards)

- **Contagem:** o tema escreve 28 valores (16 cinzas da rampa da marca, 10 neutros e 2 traços translúcidos); o tema completo tem 217 valores distintos em 403 tokens, quase todos da paleta pronta do Fluent que o app não usa. O código do ReEmu usa 29 cores sólidas: 19 cinzas e brancos e 10 coloridas, 9 delas de status.
- **Texto de marca no tom 70 da rampa (`#5B5D62`):** o tom 80 (`#6B6E74`) em `colorBrandForeground1`, `colorCompoundBrandForeground1`, `colorBrandForegroundOnLight` e no acento dava 4,49:1 sobre a página (`#F0F0F1`) e 3,68:1 sobre a superfície 3; o 70 dá 5,79:1 e 4,74:1. O teste antigo media só contra o branco do card, por isso não pegou; o novo mede contra a página.
- **Ícone das opções de shader em cinza:** era o verde fixo dos temas claros (`#287d24`), a única cor que não era de status.
- **Traço de 1 px nos cards de dentro (`reemuCardStroke`):** preto a 5,9 %, o `CardStrokeColorDefault` do WinUI no claro. O branco sobre a página tem só 1,14:1. É exceção à regra dos temas claros sem traço (como no app Xbox), que segue nos outros; o card geral da página continua sem borda.
- **Fontes:** Fluent 2, acessibilidade (<https://fluent2.microsoft.design/accessibility>): texto 4,5:1, componentes e ícones 3:1; Fluent 2, cor (<https://fluent2.microsoft.design/color>): não usar a cor como único sinal. WinUI, `Common_themeresources_any.xaml` (<https://github.com/microsoft/microsoft-ui-xaml/blob/main/controls/dev/CommonStyles/Common_themeresources_any.xaml>): `CardStrokeColorDefault` `#0F000000` no claro. O Fluent 2 não trata de traço contra sombra em cards; a escolha do traço segue o WinUI.

## 2026-12-11 — Contraste revisado em todos os temas (claros e escuros)

- **Ícone dos quadrados de Cores, BIOS, Bezels e Gerenciar biblioteca em branco:** antes era a cor do texto (quase preto nos claros) sobre a marca. O fundo do quadrado agora é a marca ajustada pra 3:1 contra o branco (`reemuSettingsTileBg`); o tom muda pouco no ReEmu, no Claro (o verde escurece para o branco passar), no PS1 claro, no SNES claro e no Serene. "Gerenciar biblioteca" passou a usar o mesmo quadrado das listas.
- **Auditoria:** em cada tema, texto (4,5:1) e indicadores (3:1) medidos sobre a página, a superfície e as camadas 2 e 3 (as misturas `color-mix` que o CSS resolve) — 115 pares abaixo do mínimo. O teste antigo media só contra o branco ou o `Background1`, por isso não pegava. Novo teste em `themes.test.ts` com as mesmas regras para todos os temas.
- **Correções em `make()` (`fixContrast`), sempre no tom do próprio tema:** texto de marca e links andam pela rampa (escurecem no claro, clareiam no escuro) até passar em todos os fundos; o acento considera também as camadas 2 e 3; o `Foreground3` vai em direção ao `Foreground1` só o necessário; o fundo do botão primário escurece até o texto branco ter 4,5:1 (no ReEmu, verde `#1E8216`, como os botões do Xbox; a cor viva fica nas abas e nos quadrados); o texto sobre a cor sólida do tema (`reemuOnBrand`) passa a ser o de maior contraste em vez do brilho YIQ — preto no Alva e no Dream, claros e escuros.
- **Ficou de fora:** PS azul (claro e escuro), aba selecionada e focada: nem branco (4,46) nem preto chegam a 4,5:1 sobre `#0A7BCB` sem mudar a cor-base do tema. Botão primário contra a página (PS1, SNES) não precisa de 3:1 porque o texto identifica o botão.
- **Fonte:** Fluent 2, acessibilidade (<https://fluent2.microsoft.design/accessibility>): "Standard text must have a contrast ratio of at least 4.5:1"; "Interactive components and non-textual components (like icons) must have a contrast ratio of at least 3:1 against adjacent colors."

## 2026-12-11 — Página do jogo: botões em duas linhas; Rewind em duas colunas

- **Hero da página do jogo (`RomDetail.tsx`, `useDetailStyles` em `xbox.ts`):** a linha de cima tem o Jogar e as ações só com ícone (favoritar, editar, informações, remover); a de baixo, Jogar online e Marcar partida, alinhados à esquerda e com a altura do Jogar. A coluna da esquerda (capa, nome e ações) passou de 5fr para 7fr e a do Tempo jogado, que vai receber mais informações, de 4fr para 3fr.
- **Rewind em Configurações › Sistema (`SettingBlock.tsx`, `SettingsSystem.tsx`):** "Ativar rewind" ocupa duas colunas e o "Limite de memória" fica ao lado, na mesma linha, quando a grade tem três colunas (a partir de 924 px: 3 × 300 + 2 × 12). Com menos colunas, um bloco por coluna, sem coluna extra. A grade só mede a própria largura (`container-type: inline-size`) nesse grupo (`BlockGroup measured`), porque a contenção não serve a um pai que encolhe ao conteúdo.
- **Fonte:** CSS Containment Module Level 3, container queries (<https://www.w3.org/TR/css-contain-3/#container-queries>); CSS Grid Level 1, `grid-column: span N` (<https://www.w3.org/TR/css-grid-1/#line-placement>).

## 2026-12-11 - Voz: portão do SDK do LiveKit (crate `voice-chat`)

- **O que é:** primeira tarefa do plano de voz do ReEmu. Prova se o SDK do LiveKit para Rust compila e liga em todos os alvos antes de qualquer código de voz. Crate novo `crates/voice-chat` (nome escolhido para o `mod voice` do app Tauri não ficar ambíguo com um crate `voice`), com `sdk_version()` e um teste de fumaça. Branch `feat/voice`, PR de rascunho TellurianCorp/reemu#31 (só no fork).
- **Versões:** `livekit =0.13.0` (a mais nova do crates.io em 2026-12-11, publicada em 2026-12-07; `libwebrtc 0.5.0`, `webrtc-sys 0.4.0`), `default-features = false`, features `native` e `rustls-tls-webpki-roots`. TLS por rustls para casar com o `reqwest` do projeto (`rustls-tls`). `cpal 0.18`, igual ao `audio-desktop`. O SDK não exporta constante de versão, então `SDK_VERSION` repete o número fixado e um teste confere o `Cargo.toml`.
- **Fontes:** <https://crates.io/crates/livekit> (versões e features), <https://docs.rs/livekit>, README do repositório <https://github.com/livekit/rust-sdks> (seção Building/Linux: libs de sistema e clang 21 ou mais novo), `.cargo/config.toml` do mesmo repositório (`+crt-static` no Windows msvc), `webrtc-sys/build.rs` (confere a versão do clang). A necessidade do clang 21 foi confirmada pelo próprio erro do build. Dívida para a próxima tarefa (plano 3, Task 2, conexão e processamento de áudio do `voice-chat`): docs.livekit.io e a documentação do áudio do libwebrtc não foram consultadas neste portão, só o README e o código do SDK; ler antes de decidir qualquer coisa de conexão ou áudio.
- **Windows msvc (local e CI `Windows (testes)`), primeira rodada:** `cargo test -p voice-chat` não ligava: `LNK2038 RuntimeLibrary 'MT_StaticRelease' doesn't match 'MD_DynamicRelease'` e `LNK1169`, porque o libwebrtc é compilado com a CRT estática (`/MT`) e o Rust usa `/MD` por padrão. Corrigido com `[target.x86_64-pc-windows-msvc] rustflags = ["-C", "target-feature=+crt-static"]` em `.cargo/config.toml` (o que o repositório do SDK faz), restrito ao alvo msvc e aplicado ao app inteiro por decisão do dono. Sem `RUSTFLAGS`, só com o arquivo de configuração, `cargo test -p voice-chat` passa (2 testes).
- **Linux glibc 2.35 (container `ubuntu:22.04`, local):** passa, 2 testes, depois de instalar `libasound2-dev` (cpal), `libglib2.0-dev`, `libclang-dev`, `libjpeg-turbo8-dev` e o clang 21 do apt.llvm.org (`CC=clang-21 CXX=clang++-21`). Sem clang 21 o `webrtc-sys` não compila.
- **CI, primeira rodada:** `Rust (fmt · clippy · test)` em ubuntu-24.04 falhou porque o `webrtc-sys` reprova o clang 18 do runner ("requires clang 21 or later"); corrigido instalando o clang 21 do apt.llvm.org no job e exportando `CC`/`CXX`. `Windows (testes)` falhou pelo mesmo erro de CRT do msvc, corrigido como acima. `Rust (cargo audit)` e `Windows (cargo check cruzado)` (x86_64-pc-windows-gnu) passaram desde o início. Depois disso, `Windows (testes)` foi cancelado duas vezes no limite de 60 minutos: com o cache frio o build do SDK leva cerca de 54 minutos sozinho, e um job cancelado não salva cache. O `timeout-minutes` do job foi para 120; a rodada seguinte completou (1h17) e salvou o cache. Um teste intermitente de `live-publish` (`intake_switches_sinks`, ordem de pacotes UDP) reprovou uma vez e passou na repetição; não é da voz. Com tudo isso o PR #31 ficou com os cinco checks verdes.
- **Tamanho (sonda fora do repositório, release, lto thin, programa que só referencia `RoomOptions`):** Windows sem o SDK 233.472 bytes, com o SDK 3.939.328 bytes (+3,7 MB); Linux glibc 2.35 (container ubuntu:22.04) sem o SDK 436.152 bytes, com o SDK 2.313.896 bytes (+1,9 MB). São pisos, a sonda não usa a pilha de áudio, e não são o crescimento do instalador. A medida do instalador fica adiada para o plano 3, Task 7: o `workflow_dispatch` da `release.yml` exige a aprovação do ambiente pelo Edward e a `release.yml` não foi disparada aqui. Por isso o passo do clang 21 na perna Linux (ubuntu-22.04, `llvm.sh 21`) está sem exercício, e o piso de glibc do instalador depois da troca para o clang 21 não foi verificado; uma quebra latente do release é possível até a Task 7.
- **Pendências:** (1) medir o instalador e exercitar o passo do clang 21 do `release.yml` (plano 3, Task 7); (2) conferir o piso de glibc do instalador Linux com o clang 21; (3) ler docs.livekit.io e a documentação do áudio do libwebrtc na Task 2 do plano 3.
- **Decisão do dono:** CRT estática no Windows msvc para o app inteiro (`[target.x86_64-pc-windows-msvc]` com `+crt-static` em `.cargo/config.toml`, restrito ao alvo) e clang 21 do apt.llvm.org no `ci.yml` (job de testes Rust) e no `release.yml` (perna Linux), com `CC`/`CXX` apontando para ele. As duas mudanças sobem para o upstream junto com o trabalho de voz.

## 2026-12-12 — Netplay: correções da revisão da PR #130

- **Core ausente só pelo diálogo.** `netplay_accept` volta a devolver `core_missing` quando o core do convite não está instalado. O fallback que baixava o core no backend não levava a uma partida: a verificação seguinte (`verify_core`) olha o core já carregado, que não pode ser o recém-instalado, e o download prendia o `op_lock` (recusar, sair, cancelar e convidar ficavam esperando). `install_core_by_id` voltou a ser o corpo de `download_core`, e o código de erro `core_install_failed` e os textos dele saíram dos três idiomas. Um teste confere que todo core de `NETPLAY_VERIFIED` está no catálogo, porque é por ele que o diálogo baixa.
- **Confirmação antes de fechar o jogo.** Em `NetplayInviteDialog.tsx`, aceitar antes de a lista de cores instalados chegar pulava a confirmação `closeRunning`: `coreMissing` vale `false` enquanto a lista não chega. Depois o diálogo descobria que faltava o core, baixava e navegava, fechando o jogo sem perguntar. Agora a ordem é descobrir se falta o core, conferir o catálogo (core fora dele avisa `coreMissing` e não baixa), pedir a confirmação e só então baixar e aceitar. Três testes novos cobrem a corrida; os três falham no diálogo anterior.
- **Release sem script do apt.llvm.org.** O passo que baixava `llvm.sh` e o rodava com `sudo` saiu do `release.yml`: o job recebe a chave de assinatura, e o release compila só `core-host-desktop` e o app, que não dependem de `voice-chat` (`webrtc-sys`). Isso também tira o risco, anotado na entrada do portão do LiveKit, de o clang 21 mudar o piso de glibc do instalador Linux. Quando a voz entrar no app, o passo volta fixado por checksum. No `ci.yml`, o script segue (o clippy compila o workspace inteiro) e só roda se o SHA-256 for o conferido em 2026-12-12 (`03878e08…`); uso oficial `sudo ./llvm.sh 21`, conforme <https://apt.llvm.org/>. Esta parte desfaz o clang 21 no `release.yml` da decisão registrada na entrada do portão do LiveKit.

## 2026-12-12 — Página do jogo: ações numa linha, região na grade e widescreen no core

- **Ações do hero numa linha (`RomDetail.tsx`, `useDetailStyles` em `xbox.ts`):** Jogar, Jogar online, Marcar partida e as ações só com ícone ficam na mesma linha, nessa ordem. Os dois botões de rede têm a largura do conteúdo e a altura do Jogar (`heroNetBtn`); a linha quebra quando falta espaço.
- **Versão e região na grade das opções de imagem:** o seletor entra depois da Proporção (Core, Proporção, Versão e região), no lugar que era do patch widescreen. Sem core escolhido, aparece sozinho.
- **Patch widescreen nas opções do core (`CoreOptions.tsx`):** é uma opção do próprio core (`lib/widescreen.ts` mapeia a chave de cada core), então saiu de `GameImageOptions` e virou o primeiro item das opções do core, no escopo do core e no "Personalizado" de cada jogo. A opção crua do core some da lista para não aparecer duas vezes. No escopo do core, `widescreenActiveAtCore` lê o valor do core (ou o padrão) em vez do valor por jogo.

## 2026-12-12 - Voz: peças de áudio e gancho do jogo (crate `voice-chat`, `audio-desktop`)

- **O que é:** segunda tarefa do plano de voz. Em `crates/voice-chat`: `frames.rs` (`Framer`, quadros de 10 ms), `resample.rs` (`ToMono48k`, estéreo na taxa do core para mono 48 kHz, linear, com estado entre chamadas), `reference.rs` (`Reference`, ring de no máximo 200 ms, soma saturada de jogo e voz, silêncio quando vazio) e `cues.rs` (quatro sons gerados, 60 a 400 ms). Constantes `RATE = 48_000` e `FRAME = 480` na raiz do crate. Em `crates/audio-desktop/src/tap.rs`: `set_voice_audio_hook`, terceiro gancho estático (`VOICE_HOOK_ACTIVE` mais `VOICE_HOOK`), chamado em `push_game_samples` ao lado do gancho ao vivo, sem depender do processo filho.
- **Fontes e o que cada uma decidiu:**
  - <https://docs.livekit.io/transport/media/publish/>: o fluxo de áudio publicado é PCM bruto numa taxa e contagem de canais fixas, dividido em quadros de duração configurável; o exemplo usa 48 kHz, mono e 480 amostras por canal (10 ms) e menciona um buffer interno de 50 ms. Decidiu `RATE = 48_000`, mono e `FRAME = 480`. A página não cobre o SDK Rust nem o cancelamento de eco (o exemplo é em Python).
  - <https://docs.rs/libwebrtc/0.5.0/libwebrtc/audio_frame/struct.AudioFrame.html>: `AudioFrame { data: Cow<[i16]>, sample_rate: u32, num_channels: u32, samples_per_channel: u32 }`. Decidiu o quadro de `i16`. A página não documenta intercalação nem faixas válidas.
  - <https://docs.rs/libwebrtc/0.5.0/libwebrtc/audio_source/native/struct.NativeAudioSource.html>: `NativeAudioSource::new(options, sample_rate, num_channels, queue_size_ms)` e `capture_frame(&AudioFrame)` assíncrono. Não declara restrições; a escolha de 48 kHz mono 10 ms fica sustentada pela página de publicação do LiveKit e pelo APM, e a tarefa que publica a faixa deve conferir no teste real.
  - Cabeçalho `modules/audio_processing/include/audio_processing.h` do WebRTC (<https://chromium.googlesource.com/external/webrtc/+/refs/heads/main/modules/audio_processing/include/audio_processing.h>): o APM aceita só PCM linear em blocos de 10 ms; as interfaces inteiras (`i16` intercalado) exigem taxas nativas 8, 16, 32 ou 48 kHz; `ProcessReverseStream` recebe o fim distante (a saída da caixa de som) e `ProcessStream` o microfone; `set_stream_delay_ms` informa o atraso entre os dois. Decidiu que a referência de eco é um quadro `i16` de 480 amostras a 48 kHz, e que o atraso de saída tem de ser estimado depois.
- **Conclusão:** 48 kHz mono com quadros de 480 amostras serve ao SDK e ao APM; nenhuma constante do plano mudou. Fica não verificado, por a documentação não cobrir: restrições de `queue_size_ms` e de `samples_per_channel` no `NativeAudioSource`.
- **Resolução:** fecha a pendência 3 da entrada "2026-12-11 - Voz: portão do SDK do LiveKit" (documentação do LiveKit e do áudio do libwebrtc lida, com as ressalvas acima). As pendências 1 e 2 seguem abertas.
- **Nota:** a `Reference` guarda jogo e voz em filas separadas, cada uma com teto de 200 ms; ao estourar, descarta as amostras mais antigas daquela fila.

## 2026-12-12 - Voz: motor de voz (conexão, microfone, cancelamento de eco e reprodução) (crate `voice-chat`)

- **O que é:** terceira tarefa do plano de voz. `VoiceSession` (`crates/voice-chat/src/engine.rs`) conecta numa sala do LiveKit, abre microfone e saída, passa o microfone pelo APM do WebRTC (AEC3, supressão de ruído, AGC2 adaptativo digital e filtro passa-alta, sempre ligados, D374) com o jogo mais a voz recebida como referência, publica o resultado como faixa `Microphone` com DTX (D373) e toca as vozes recebidas. Eventos `Connected`, `Reconnecting`, `Disconnected { reason }` e `Speakers`; chamadas `set_mic`, `play_cue`, `leave` e `list_devices`. Captura e reprodução rodam nas threads `reemu-voice-capture` e `reemu-voice-playout`. O gancho do jogo (`audio_desktop::tap::set_voice_audio_hook`) só copia quadros estéreo inteiros para um ring SPSC sem bloquear: `try_lock`, quadro descartado inteiro quando o ring enche, amostra ímpar guardada para a chamada seguinte.
- **Fontes da API e o que cada uma decidiu:**
  - Código do SDK no registro do cargo, `libwebrtc-0.5.0/src/native/apm.rs`, `webrtc-sys-0.4.0/include/livekit/apm.h` e `webrtc-sys-0.4.0/src/apm.cpp`, mais <https://docs.rs/libwebrtc/0.5.0/libwebrtc/native/apm/struct.AudioProcessingModule.html> (só assinaturas, sem texto): `AudioProcessingModule::new(echo_canceller, gain_controller, high_pass_filter, noise_suppression)` monta o APM embutido com AEC3, AGC2 adaptativo digital, HPF e NS; `process_reverse_stream` e `process_stream` recebem quadros `i16` de 10 ms; `set_stream_delay_ms` existe. Fecha a condição de parada da tarefa: o APM do SDK tem fluxo reverso, então o eco do jogo pode ser cancelado sem trazer outro APM.
  - Cabeçalho `modules/audio_processing/include/audio_processing.h` do WebRTC (<https://chromium.googlesource.com/external/webrtc/+/refs/heads/main/modules/audio_processing/include/audio_processing.h>): o atraso é `(t_render - t_analyze) + (t_process - t_capture)` e deve ser informado se e somente se o cancelamento de eco estiver ligado. Decidiu a ordem por quadro: `process_reverse_stream`, `set_stream_delay_ms` (limitado a 0..500), `process_stream`.
  - `libwebrtc-0.5.0/src/native/audio_source.rs` (linhas 36 a 55 e 101 a 121) e `webrtc-sys-0.4.0/src/audio_track.cpp` (linhas 136 a 177 e 222): `queue_size_ms` tem de ser múltiplo de 10 (o SDK faz `assert!`); com 0 o caminho é direto e síncrono, e cada `capture_frame` exige exatamente `sample_rate / 100` amostras por canal (480 a 48 kHz); com valor diferente de 0 entra um buffer com relógio de 10 ms que entrega silêncio quando falta áudio. Decidiu `NativeAudioSource::new(AudioSourceOptions::default(), 48000, 1, 0)`: o APM roda do nosso lado (as opções do SDK, todas desligadas no padrão, não processam de novo) e a fila 0 entrega cada quadro processado sem buffer extra. Fecha a ressalva sobre `queue_size_ms` e `samples_per_channel` da entrada "2026-12-12 - Voz: peças de áudio e gancho do jogo".
  - <https://docs.rs/livekit/0.13.0/livekit/options/struct.TrackPublishOptions.html> e `livekit-0.13.0/src/room/options.rs`: campos `source`, `dtx` e `red` (`red: true` no padrão). Publicado com `source: TrackSource::Microphone` e `dtx: true`, o resto no padrão.
  - <https://docs.rs/libwebrtc/0.5.0/libwebrtc/audio_stream/native/struct.NativeAudioStream.html>: `NativeAudioStream::new(track, 48000, 1)` para cada faixa de áudio recebida, já em 48 kHz mono.
- **Atraso informado ao APM e alinhamento (R-T3a):** o `tap` do audio-desktop expõe quanto o sumidouro do jogo tem na fila, em ms (`tap::game_output_latency_ms`, um `AtomicU32`, sem trava). O `CpalAudioSink` grava o valor antes de cada entrega ao gancho: amostras no ring mais `playback - callback` da placa, e apaga o valor quando é solto. A captura lê esse número e a latência de saída da voz a cada volta, e o `Aligner` segura o caminho mais longo pela diferença (`Reference::set_hold_ms`), até 300 ms, com histerese de 10 ms. Os dois componentes chegam ao APM com o mesmo atraso, cada um no seu canal (ver R-T3c abaixo). O atraso informado é o caminho comum (o menor dos dois) mais a latência de entrada (`callback - capture` do cpal). Sem sumidouro de jogo nada é segurado e o atraso é a latência de saída da voz mais a de entrada, como antes. A latência de saída da voz é o que a thread de reprodução mantém adiantado no ring da placa (no mínimo 40 ms ou dois pedidos da placa) mais `playback - callback`; a voz recebida entra na referência na hora da mistura, antes de tocar. A costura de teste modela as duas filas: `TestIo::with_output_latency_ms` para a voz e `test_io::play_game` para o jogo.
- **Desvio do texto da decisão:** a decisão fala em atrasar a voz pela diferença. No caso real o caminho do jogo é o mais longo (a referência do jogo entra quando o core entrega, e o sumidouro segura cerca de 125 ms antes da caixa de som); atrasar a voz poria a referência da voz depois do eco dela, e o AEC não cancela o que ainda não viu. O que alinha é segurar o caminho mais longo, seja ele qual for, e informar o menor como atraso comum. O `Aligner` faz isso nos dois sentidos. O coordenador aceitou o desvio e emendou a decisão (R-T3a emendada).
- **Deriva:** cada fila da referência tem a sua retenção e o teto de folga vale acima dela (200 ms), então o corte não come o alinhamento. A cada 50 quadros a fila vê a menor sobra acima da retenção no período; se passar de 20 ms, descarta o excesso e deixa 10 ms. Isso mantém o relógio da placa de saída e o do microfone sem abrir distância, no lugar do antigo corte fixo de 60 ms (`Reference::limit`, removido).
- **Atenuação medida, primeira versão do teste (só o jogo):** teste ao vivo `game_audio_fed_as_reference_is_removed_from_the_captured_signal`, contra `livekit/livekit-server` v1.14.0 em container local. O microfone de A ouve uma música sintética 40 ms depois e 6 dB abaixo; B mede 2 s sem referência (controle), A liga a referência pelo gancho do jogo, o teste espera 5 s e B mede 3 s. Três rodadas seguidas: 58,9, 58,8 e 58,9 dB contra o controle (59,6 dB contra o microfone nas três; RMS em B caiu de 2144 a 2154 para 2,4 a 2,5). Ao tirar a referência a música volta (RMS 2067 a 2242). O número ao vivo inclui a supressão de ruído e o DTX do Opus, que corta o resíduo baixo. O APM sozinho, no teste offline `the_echo_of_the_reference_is_removed_from_the_microphone` (6 s do zero, mede os últimos 3 s), dá 29,0 dB contra o controle. O limite de 15 dB dos dois testes ficou como o plano pede. O eco desses testes é linear e limpo: uma cópia atrasada e atenuada da própria referência, sem resposta de sala, sem distorção do alto-falante e sem ruído de fundo. Os 58,8 dB são um teto de laboratório, não o que uma sala real vai dar.
- **Atenuação com jogo e voz juntos (R-T3a):** o teste ao vivo passou a tocar os dois ao mesmo tempo. B fala (`test_io::talk`, sílabas de 180 ms com harmônicos e formantes); o microfone de A ouve a música do jogo 165 ms depois e a voz de B que A tocou 40 ms depois, as duas 6 dB abaixo. A costura informa 165 ms de fila do jogo e 40 ms de saída da voz, então o alinhador segura o jogo 125 ms e informa 40 ms. O teste exige 15 dB abaixo do eco do jogo e 15 dB abaixo do eco da voz. Medido (dB abaixo do jogo / da voz): três rodadas da suíte inteira 31,9/27,1, 29,1/24,3 e 30,3/25,6; cinco rodadas só desse teste 31,1/26,5, 30,9/26,2, 43,9/39,4, 32,4/27,8 e 28,2/23,3. Para comparar, com o mesmo teste: o motor alinhado com o alinhamento desligado (retenções zeradas) deu 30,1/25,5, 32,5/27,8 e 48,8/44,2; o motor de antes desta correção deu 49,6/45,1, 50,9/46,3 e 28,3/23,4. Ao vivo os números caem em dois grupos (perto de 30 dB ou entre 44 e 51 dB) e o alinhamento não separa das outras variantes com essas amostras; os 15 dB passam nas três, então o teste ao vivo prova que os dois ecos são cancelados, não que o alinhamento ajuda. O ganho aparece offline, no APM sozinho com a mesma geometria (dB abaixo do jogo / da voz, medido nos 3 s finais): soma mono sem alinhar 16,2/14,0 em 9 s e 24,5/22,7 em 20 s; soma mono alinhada exata 33,0/30,8 e 31,8/30,0; com 1 a 8 ms de erro 24,7 a 27,0 e 24,1 a 25,1 (dB abaixo do jogo). Uma referência de dois canais (jogo no canal 0, voz no canal 1) dá 16,2/14,0 e 7,3/5,5 sem alinhar, e 28,4/26,3 e 34,5/32,6 alinhada (32,9/31,0 com 8 ms de erro): o AEC3 tem um filtro por canal de referência, e com o alinhamento grosso essa é a forma que menos sofre com erro de medida. Os números ao vivo deste item são da referência somada; a de dois canais entrou depois (R-T3c, próximo item).
- **Referência em dois canais (R-T3c):** a `Reference` deixou de somar: `pop_frame` devolve um quadro intercalado de dois canais (jogo no 0, voz no 1, `RefFrame`), e o APM recebe `process_reverse_stream` com 2 canais de referência, alinhados como em R-T3a. Nada é somado, então nada satura; o que falta numa fila é silêncio só no canal dela. Teste offline `game_and_voice_echoes_are_removed_when_their_paths_differ`, pelo caminho do motor (`Reference` e `Aligner`): jogo e voz juntos, o jogo ecoa 165 ms depois de entrar na referência e a voz 40 ms, os dois 6 dB abaixo, 9 s, mede os segundos 6 a 9 e exige 20 dB nos dois. Alinhado: 28,4 dB abaixo do eco do jogo e 26,3 dB abaixo do eco da voz. Com as esperas forçadas a 0 dentro de `Reference::set_hold_ms` (só para provar que o teste falha): 16,2 e 14,0 dB, falha em "eco do jogo so 16.2 dB abaixo". Teste `two_channels_beat_the_aligned_sum_when_the_latency_is_off`, 20 s, mede os segundos 17 a 20, com a latência do jogo medida a menos: com 3 ms de erro, dois canais 31,5/29,7 dB (jogo/voz) e a soma alinhada do mesmo jeito 22,4/20,5 dB; com 8 ms de erro, 32,9/31,0 contra 25,0/23,1 dB. A música larga sozinha no canal do jogo dá 30,2 dB contra o controle nos segundos 3 a 6 (29,0 com a referência de um canal).
- **Música de chip (R-T3b, depois R-T3d):** teste offline `the_echo_of_chiptune_music_is_removed_from_the_microphone` com `test_io::chiptune`, no estilo do APU do NES: melodia em pulso de 25%, arpejo em onda quadrada e baixo em triângulo de 32 degraus, ondas cruas, sem canal de ruído; eco linear a 40 ms e 6 dB abaixo. O AEC3 converge devagar nesse sinal, e esse é o tempo de convergência conhecido: nos segundos 3 a 6 dá 7,4 dB contra o controle com a referência de um canal (9,3 dB contra o microfone) e 6,7 dB com a de dois canais. Por R-T3d o teste deixou de ser ignorado e exige 15 dB no regime, nos segundos 9 a 12: 17,6 dB com dois canais (21,1 dB com um canal). Janelas com dois canais: 9,8 dB (6 a 9 s), 17,6 (9 a 12), 21,5 (12 a 15), 18,2 (15 a 18) e 28,3 dB (27 a 30, igual ao de um canal). A referência em dois canais converge um pouco mais devagar no começo e chega ao mesmo ponto em 30 s. A música larga com dois canais dá 30,2, 30,0, 30,6 e 32,3 dB nas janelas 3 a 6, 6 a 9, 9 a 12 e 27 a 30 s. O coordenador leva o tempo de convergência ao dono do produto como limitação conhecida.
- **Achado:** música esparsa de uma voz só (melodia senoidal com notas espaçadas) derrota o AEC3: offline ficou em cerca de -2 dB, enquanto ruído branco dá 47 a 50 dB. O sinal estreito não dá ao filtro adaptativo informação para convergir. A música sintética de teste (`test_io::song`) passou a ser de banda larga: baixo em dente de serra, pad, lead quadrado, bumbo, caixa e chimbal a 120 bpm.
- **Costura de teste:** feature de cargo `test-io`, não `#[cfg(test)]`, porque o teste ao vivo é teste de integração e `#[cfg(test)]` não vale para ele. O crate se declara como dependência de desenvolvimento de si mesmo com a feature, então `cargo test --workspace` e `cargo clippy --all-targets` a ligam sem flag. `required-features` no `[[test]]` foi recusado porque faria `cargo test --workspace` pular o teste em silêncio. Com a feature, `VoiceSession::connect_test_io` troca microfone e saída por um ring alimentado pelo teste e por um sumidouro que guarda o que tocou, com o mesmo APM, a mesma publicação e a mesma reprodução do caminho real.
- **Tokens só de microfone:** os testes emitem tokens com `can_publish_sources: ["microphone"]`; o log do servidor mostrou `canPublishSources ["MICROPHONE"]`, fonte `MICROPHONE` e `usedtx=1` na faixa publicada. A recusa de outra fonte não foi exercitada.
- **Microfone desligado depois de reconexão completa:** `set_mic` silencia a `LocalAudioTrack`, não a publicação. Numa reconexão completa o SDK republica a mesma faixa numa publicação nova e liga o aviso de mute da faixa a ela; a publicação guardada fica sem faixa e o mute nela não chega à sala. O teste ao vivo `set_mic_mutes_the_published_track_even_after_a_full_reconnect` olha a sala por um `livekit::Room` cru, liga e desliga o microfone, força a reconexão completa (`VoiceSession::simulate_full_reconnect`, só com a feature `test-io`) e confere que a sala vê o mute e o fim do mute de novo. Com a publicação guardada, como era, o teste falhou em "depois da reconexao completa a sala devia ver a faixa silenciada".
- **Logs:** eventos `voice.*` (`voice.connect`, `voice.connected`, `voice.connect_failed`, `voice.reconnecting`, `voice.disconnected`, `voice.leave`, `voice.input_open`, `voice.output_fallback` e outros), sem token, URL, nome de dispositivo ou corpo de resposta. Os erros de sinalização do SDK `SignalError::Client` e `SignalError::Server` carregam o corpo HTTP; viram só o código de status.
- **Conferido:** `cargo fmt --all --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace` (sem `REEMU_VOICE_TEST_URL` os testes ao vivo passam sem rodar e escrevem PULADO direto no stderr do processo, fora da captura do libtest, então a linha aparece na saída normal do `cargo test`; na primeira versão o aviso ia por `eprintln!`, que o libtest engole em teste que passa, e a saída era só "5 passed" em 0,00 s); os seis testes ao vivo (`a_tone_spoken_by_one_is_heard_by_the_other`, `mic_off_sends_silence_and_mic_on_resumes`, `game_audio_fed_as_reference_is_removed_from_the_captured_signal`, `speakers_event_names_the_identity_that_talks`, `leave_disconnects_and_releases_the_devices`, `set_mic_mutes_the_published_track_even_after_a_full_reconnect`) três vezes seguidas contra o container local, com `REEMU_VOICE_TEST_URL=ws://127.0.0.1:7880`.
- **Limites:** o gancho do jogo é global no processo, e uma conexão por vez (D385) fica a cargo do app. Depois de uma desconexão vinda do servidor o microfone fica aberto até o app chamar `leave` (a Task 4 deve chamar). Com `queue_size_ms` 0 o SDK recusa quadro de tamanho errado; a captura só manda quadros do `Framer`, sempre de 480 amostras.

## 2026-12-12 - Voz: módulo `voice` do app (rotas de parceiro, estado da ligação, quadros do SSE e comandos)

- **O que é:** quarta tarefa do plano de voz. `apps/desktop/src-tauri/src/voice/` (`api.rs`, `dto.rs`, `mod.rs`, `tests.rs`): o cliente das rotas `/api/partner/v1/voice/*` (`start`, `accept`, `decline`, `hangup`, `active`, `can_call`, `prefs`, `set_prefs`, `report`), a máquina de estados da ligação movida pelos quadros `voice_call_ringing|answered|cancelled|ended` do SSE de parceiro e pelos eventos do motor (`voice_chat::EngineEvent`), o evento `voice-status` e os comandos `voice_state`, `voice_call_start|accept|decline|hangup`, `voice_set_mic`, `voice_can_call`, `voice_prefs_get|set`, `voice_report`, `voice_devices`, `voice_set_devices`. O atalho de teclado (`hotkey_toggle_mic`) é da Task 5, por decisão do preflight.
- **Contrato do servidor lido do código** (`alvanista` `origin/development`, plano 2): `internal/router/voice_routes.go` (`registerPartnerVoiceRoutes`, escopo `voice`), `internal/handlers/partner_voice.go`, `voice_calls.go` (formas JSON e códigos), `voice_report.go`, `internal/voice/calls.go` e `lifecycle.go` (payloads dos quadros e motivos de fim). Onde o plano e o servidor diferem, vale o servidor: `POST /calls` pede `{callee_alva_id}` e responde 201 `{call, join}`; `accept` responde `{join}`; `decline` e `hangup` respondem 204; `active` responde `{call: null}` ou `{call, join|null}`; o quadro de toque traz só `caller` (a pessoa chamada fica `None`).
- **Estado:** `Idle`, `Outgoing`, `Incoming`, `Connecting`, `Active`, `Ended`, e `Disabled` quando o servidor responde `voice_disabled`. Uma conexão por vez (D385): ligar, atender ou entrar sozinho com outra ligação viva é recusado no app, sem chamar a API (o gancho do som do jogo é global no processo). Um `VoiceSession::connect` em andamento nunca é largado no meio: um fim que chega durante o `join` espera ele terminar e só então chama `leave`. Qualquer `Disconnected` do motor chama `leave` (a sala que cai por fora deixa o microfone aberto até o `leave`). `DUPLICATE_IDENTITY` (a mesma conta entrou pelo site, que segura um Web Lock por ligação; o ReEmu não segura nenhum) sai sem chamar `hangup` e mostra `endedReason: "moved_elsewhere"`. `Connected` se repete a cada reconexão: o som "voz entrou" toca uma vez por ligação. O `voice_call_cancelled{answered_elsewhere}` que o servidor manda também ao aparelho que atendeu é ignorado para essa ligação e para o toque dos outros. Os motivos de fim vêm como o servidor manda (a outra parte de um mute, ban ou bloqueio recebe `hangup`).
- **Toque:** `Cue::Ringing` em laço de 2 s, até atender, recusar, cancelar ou 30 s. Antes de atender não existe `VoiceSession`, então o crate `voice-chat` ganhou `Ringer` (`ringer.rs`): abre só a saída de áudio, toca o som e fecha ao ser solto. Na partida nada aparece por cima do jogo (isso é da interface, Task 6).
- **Escopo `voice`:** `SCOPE_VOICE` em `alvanista/config.rs`, aceito por `allowed_extra_scope` e suficiente sozinho para abrir o stream (`has_realtime_scope_for`). É pedido sob demanda (ao ligar, atender ou ligar a voz automática), nunca no consentimento inicial (D381). `needs_consent` da API vira `needsScope: true` no status.
- **`realtime.rs`:** quadros `voice_call_*` seguem para `VoiceState::on_frame`; o `init` do stream dispara uma consulta a `calls/active` quando há o escopo (pega um toque perdido enquanto o stream estava fora); `PartnerMessageWire` e `PartnerMessageDto` guardam `metadata` (só a linha de ligação de voz a traz); `map_non_success` devolve o próprio código para `voice_disabled`, `busy`, `not_ringing`, `not_participant`, `voice_paused` e `report_limit_reached`.
- **Dispositivos:** a escolha fica em `voice.json` no diretório de dados, pelo nome que o `cpal` mostra (primeiro que casar). Um id seria mais firme com dois aparelhos de mesmo nome. Vale a partir da próxima ligação.
- **Logs:** eventos `voice.*` só com códigos curtos; nenhum token, URL, nome de dispositivo ou corpo de resposta (o `Debug` da credencial a esconde).
- **Limites:** o toque abre a saída de áudio na hora (alguns ms de trabalho síncrono dentro do laço do SSE); o chamador não tem temporizador próprio caso o quadro de fim nunca chegue (o servidor manda `timeout` a quem liga); uma ligação ativa encontrada ao abrir o app (processo reiniciado no meio dela) não é retomada.

## 2026-12-12 - Voz: atalho do microfone (`ToggleMicMute`, F7)

- **O que é:** quinta tarefa do plano de voz. `SystemAction::ToggleMicMute` (wire `toggle_mic_mute`, `ALL` com 8) liga e desliga o microfone da ligação, com o som de microfone aberto ou fechado. Padrão `F7`, semeado em `gamelog::seed_default_hotkeys_once` junto de `F8`, `F9` e `F10` (a semeadura pula a tecla já ocupada e a ação já configurada), configurável na tela de atalhos. `commands::poll_hotkeys` despacha para `voice::hotkey_toggle_mic`, que só acha o `VoiceState` e chama `VoiceState::toggle_mic_from_hotkey`; o método não bloqueia (`set_mic` é síncrono) e só age com a fase `active` e a sala ligada. Em qualquer outra fase não faz nada, sem som e sem erro. Log `voice.hotkey_mic`, sem dado da ligação.
- **Sincronização de configurações:** `sync/settings_groups.rs` não enumera as ações por `SystemAction::ALL` nem por lista própria. O grupo de atalhos guarda uma linha por ação em texto (`hotkeys`, coluna `action`) e, ao aplicar, só descarta a ação que `SystemAction::from_wire` não conhece (linha 2021). A ação nova entra sozinha, sem mudar o grupo nem os testes dele.
- **F7 com a janela fora de foco (por leitura de código; conferência manual na Task 7):** o atalho não é global do sistema. O teclado chega pela webview: `useKeyboardInput` escuta `keydown` e `keyup` da `window` e chama o comando `input_key`, que atualiza `input_desktop::held` e roda `poll_hotkeys`. Não há plugin de atalho global (`global-shortcut`), gancho de teclado do sistema nem leitura de teclado fora da webview no repositório; o `gilrs` e o poller de controle cobrem só gamepad. Consequência para Windows e Linux: com o foco em outra janela (o navegador, por exemplo) a webview do ReEmu não recebe `keydown`, então F7 não dispara em nenhum dos dois sistemas. O botão de microfone da barra e do HUD continua sendo o caminho nesse caso, e o `/help` deve dizer isso (frase para o plano 5). Dentro do ReEmu o atalho vale com a janela do app em foco, inclusive durante a partida. Ainda por conferir à mão: se a janela da partida é a mesma webview e recebe o teclado do mesmo jeito, e se o Linux (Wayland e X11) se comporta igual. Fontes consultadas: o código citado acima; a documentação do Tauri para atalho global (`tauri-plugin-global-shortcut`) não foi lida para esta nota, então a opção de adotá-lo fica como decisão futura, não verificada.
- **Correção 1: F7 chega a quem já tinha semeado.** A semeadura parava em `hotkeys_seeded`, então toda instalação anterior nunca receberia F7. Agora o arquivo de preferências guarda `seeded_hotkeys` (nomes de `SystemAction::as_wire`): cada execução trata só os padrões fora da lista, pula tecla ocupada e ação já gravada, e registra todos os tratados (o que a pessoa apagar depois não volta). `hotkeys_seeded` ligado e sem a lista conta como `CaptureScreenshot`, `ToggleAudioNote` e `ToggleVideoRecording` já semeados (era o que a lista tinha antes). O F1 de segurança só entra na primeira semeadura.
- **Correção 2: F7 e a navegação com cursor (R-T5c).** Fontes: a Microsoft confirma na issue <https://github.com/MicrosoftEdge/WebView2Feedback/issues/1738> que F7 abre "Ativar a navegação com cursor?" por padrão no WebView2 e que isso "pode ser sobreposto com os eventos AcceleratorKeyPressed ou KeyDown"; a página de recursos do navegador do WebView2 lista a navegação com cursor (F7) entre os atalhos que `AreBrowserAcceleratorKeysEnabled = false` desliga, o que não foi usado porque mexeria em F5 e F12. WebKitGTK: a propriedade `enable-caret-browsing` vem desligada por padrão e a página não cita F7 (<https://webkitgtk.org/reference/webkit2gtk/stable/property.Settings.enable-caret-browsing.html>), então no Linux não há o que suprimir. Conclusão: `useKeyboardInput` chama `preventDefault` no `keydown` de F7 e segue repassando a tecla ao `inputKey`. Que o `preventDefault` do `keydown` basta no WebView2 vem da resposta da Microsoft e não foi exercitado numa janela real: fica para a conferência manual da Task 7.

## 2026-12-12 - Voz: interface, denúncia, Netplay e ativação no release (Tasks 6 e 7)

- **Estado e ganchos (`useVoiceStore.ts`, `useVoice.ts`, `voiceErrors.ts`, `voicePrefs.ts`, `voiceCallLine.ts`):** `useVoiceEvents()` fica montado em `RootLayout` (cobrindo tanto as telas de navegação quanto `/play/:romId`), hidratando `voiceState()`, `voicePrefsGet()` e o ouvinte `voice-status`. `useVoiceConsent()` solicita o escopo `voice` sob demanda (D381, nunca no login inicial) ao ligar, atender ou ativar a entrada automática. `voiceErrorKey()` mapeia todos os códigos do backend e da API de parceiro (`busy`, `not_ringing`, `not_participant`, `voice_paused`, `report_limit_reached`, `not_friends`, `account_muted`, `email_not_verified`, `offline`, `rate_limited`, `voice_disabled` e códigos próprios de rede/conexão) para chaves dedicadas em `voice.errors.*` nos três idiomas (`pt-BR`, `en` e `es`).
- **Componentes de ligação e chat (`CallButton`, `IncomingCallDialog`, `CallBar`, `CallReportHost`, `CallLine`, `Messages.tsx`):** `CallButton` no cabeçalho da conversa 1:1 consulta `voiceCanCall(alvaId)` e esconde o controle quando o servidor está em `disabled`; `IncomingCallDialog` toca fora da partida e fica suprimido durante `/play/` (onde o convite aparece discreto no HUD); `CallBar` acompanha a ligação fora da tela de jogo com relógio, estado de microfone, reconexão e atalho de denúncia; `CallReportHost` preserva `reportTarget` no `useVoiceStore` para que o modal de denúncia permaneça aberto com o `callId` válido mesmo se a outra pessoa desligar enquanto o relato é preenchido; `CallLine` formata as mensagens de sistema `voice_call` no histórico do chat a partir de `metadata`.
- **Integração com Netplay e pausa (`NetplayVoiceHud`, `PauseVoiceSection`, `AutoVoiceQuestion`, `NetplayLobby`, `NetplayHud`, `PauseMenu`):** `NetplayHud` permanece montado mesmo com `showHud` desligado quando há estado de voz ativo ou toque recebido durante a partida; `PauseVoiceSection` permite ligar para o par da partida, atender, silenciar microfone, encerrar ou denunciar sem sair do jogo; `AutoVoiceQuestion` pergunta na primeira partida online se o jogador quer ligar automaticamente ao iniciar partidas (persistindo a escolha local em `voicePrefs.ts` e a preferência remota via `voicePrefsSet`), também editável em `SettingsNetplay.tsx`, enquanto `SettingsAudio.tsx` expõe a seleção de microfone e saída do `voice-chat`.
- **Release Linux e ajustes finais da revisão da PR #130 (`.github/workflows/release.yml`, `netplay/mod.rs`, `NetplayInviteDialog.tsx`):** com `reemu-desktop` passando a depender de `voice-chat` (`webrtc-sys`), o passo `Instalar clang 21 (Linux, webrtc-sys)` entra em `release.yml` (somente `runner.os == 'Linux'`) verificando o mesmo `LLVM_SH_SHA256` fixado em `ci.yml` antes de executar `sudo /tmp/llvm.sh 21`. Inclui também os quatro ajustes complementares combinados na revisão da PR #130: `verify_invited_loaded_core` (`core_mismatch` quando o core carregado difere de `inv.core_id`), checagem de `netplayCoreVerified` e de `currentCoreOnRoute === snapshot.coreId` em `NetplayInviteDialog.tsx`, e limpeza de menções residuais a `rom` em `netplay/dto.rs` e `docs/ai-context/33-netplay-rollback.md`.

## 2026-12-12 — Teclado: callback do core sem tirar o RetroPad dos computadores

- **O que mudou:** a PR #131 passou a mandar o teclado para os cores que registram `RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK` (comando 12 do `libretro.h`) e, nesses cores, deixava de traduzir as teclas para o RetroPad. Agora só os cores de ficção interativa (`frotz_libretro` e `mojozork_libretro`) ficam com o teclado exclusivo; nos demais a tecla vai para o callback e também para o mapa teclado→RetroPad, como no padrão do RetroArch (o modo exclusivo dele é o "Game Focus").
- **Por quê:** no core-host, VICE (`vice_x64sc`), PUAE, DOSBox Pure e UZDoom registram o callback. Com o modo exclusivo, quem jogava C64 ou Amiga com as setas no lugar do joystick perdia o controle.
- **Teste:** `keyboard_only_core` em `apps/desktop/src-tauri/src/commands/input.rs`.


## 2026-12-13 — Vibração do assento ao vivo: retomar da pausa e resposta do `set_rumble_state` (revisão do PR #135)

- **Pausa:** a pausa manda zero ao convidado sem mexer no estado guardado do core. Ao retomar, o core que repetia o mesmo valor não contava como mudança e o convidado ficava sem vibrar até a intensidade mudar. Agora, ao retomar, o `reemu-core-host` marca para reenvio as portas com motor ligado (`DesktopCore::resend_rumble`).
- **Resposta ao core:** o `set_rumble_state` respondia `true` em toda porta. O `libretro.h` diz que ele devolve `true` "if the requested rumble state was honored" e `false` quando o controle não tem vibração. O app passa a mandar a cada quadro, no `PortInput::rumble`, quais portas têm destino de vibração (hoje, um convidado de assento ao vivo), e o core só ouve `true` nelas. O estado continua guardado nas outras portas. Na rota de dentro do app (cores Vulkan sem processo filho), que ainda não leva a vibração ao app, a resposta é `false` em toda porta.
- **Em aberto, da mesma revisão:** levar a vibração da rota de dentro do app ao convidado; e, no convidado ReEmu, usar a vibração recebida, com prazo de validade, porque o canal `pad` perde pacotes e o zero sai uma vez só.
- **Fonte:** `libretro.h` de <https://github.com/libretro/libretro-common> (`retro_set_rumble_state_t`, `RETRO_ENVIRONMENT_GET_RUMBLE_INTERFACE`).
## 2026-12-12 — Cores: `nicaiemu` fora do catálogo e Supermodel (Sega Model 3) integrado

- **`nicaiemu` fica fora.** É o nome antigo do CoolbarEmu, já integrado: `github.com/AloysHF/NicaiEmu` redireciona (301) para `AloysHF/CoolbarEmu` ("formerly NicaiEmu"), o README avisa que nomes, assinaturas de save state e chaves de configuração anteriores não são suportados, e no buildbot o `nicaiemu_libretro` está parado em 2026-10-16, sem `.sig`, enquanto o `coolbaremu_libretro` é atual e assinado. O `.cbe` segue no CoolbarEmu. Com isso o grupo das plataformas clássicas fecha (sobram o `fsuae`, só Linux, e os bloqueados `oberon` e `pcem`). Fontes: Core Info `nicaiemu_libretro.info`, os índices do buildbot de Windows e Linux x64 e o repositório do CoolbarEmu.
- **Supermodel (`supermodel_libretro`, Sega Model 3).** Entrada `gl` no catálogo, sistema `model3` (a plataforma já existia na tabela libretro, com as pastas `model3`, `model 3` e `sega - model 3`), rewind desligado para o Model 3 (a documentação do core lista "Rewind: N") e fumaça própria. Não mudou nada no caminho de GPU.
  - **Contexto de GPU:** pelo `retro_load_game` do core (`Src/OSD/libretro/libretro.cpp`, revisão `9b4aece`), o renderizador padrão New3D pede `RETRO_HW_CONTEXT_OPENGL_CORE` 4.1 com depth, stencil e `bottom_left_origin`; o Legacy3D pede `RETRO_HW_CONTEXT_OPENGL` (compatibilidade). O valor 3 do `OPENGL_CORE` foi conferido no `libretro.h` do próprio core. O core-host do ReEmu já criava contexto core com versão escolhida (WGL no Windows, EGL no Linux).
  - **Conteúdo:** o core declara só `zip` e `block_extract` (o Core Info cita também `chd` e `7z`, e a documentação diz só ZIP): o loader passa o set inteiro. O `Games.xml` e o `Supermodel.ini` vêm embutidos e ficam em `system/supermodel/`; não há BIOS. NVRAM em `<jogo>.srm`.
  - **Fumaça (Windows x64, DLL do buildbot de 2026-12-12, `v0.3a`):** o probe abre o core; com um ZIP fora do `Games.xml`, o core-host registra `set_hw_render 3 4.1 aceito` e o core recusa o conteúdo sem cair. O `SET_HW_RENDER` vem antes da busca do jogo, por isso o ZIP desconhecido basta para testar o contexto.
  - **Não verificado:** não há set livre de Model 3, então imagem, áudio, save state, NVRAM, pistola e volante com um jogo de verdade, o Legacy3D e Linux x64 seguem pendentes. Capas: não há repositório `Sega - Model 3` no `libretro-thumbnails`, e não deu para confirmar pela API que os sets estão no repositório `MAME`, por isso o sistema fica sem capas por enquanto.
  - **Fontes:** <https://docs.libretro.com/library/supermodel/>, <https://github.com/libretro/libretro-core-info/blob/master/supermodel_libretro.info> e <https://github.com/libretro/Libretro-Supermodel> (README e `Src/OSD/libretro/libretro.cpp`, `libretro_core_options.h`). As três discordam em pontos (versão de OpenGL, extensões, pasta dos arquivos); valeu o código do core.

## 2026-12-12 — Cores: OpenLara (Tomb Raider clássico) integrado

- **O que entrou:** `openlara_libretro` no catálogo como core OpenGL do sistema `openlara` (a plataforma já existia na tabela libretro, pela pasta `Tomb Raider`, com `.phd`, `.psx` e `.tr2`) e uma recusa no loader antes de carregar a DLL.
- **Por que a recusa:** pelo código do core (`src/platform/libretro/main.cpp`, revisão `e4ce52e`), o `retro_load_game` aceita qualquer caminho absoluto e só lê a fase no `context_reset` (`Game::init`). Na fumaça, com a DLL do buildbot de 2026-12-12, um arquivo que não é fase derrubou o core-host sem saída (`0xC00000FF`), e um arquivo com o número mágico do TR1 PC e o resto zerado também (`0xC0000005`). O loader agora confere o número mágico (`MAGIC_TR*` de `src/format.h`, lido no offset 0 ou 4, como o `Level::Level` do core) e recusa arquivo compactado, porque a documentação pede a pasta do jogo extraída (`DATA`, `FMV`, `audio`). A fumaça confirma as duas recusas com erro limpo.
- **Contexto de GPU:** o build do Windows (MinGW, sem `CORE=1` no Makefile) pede `RETRO_HW_CONTEXT_OPENGL`; com `CORE=1` seria `OPENGL_CORE` 3.1. O ReEmu já oferece os dois. Não deu para observar a negociação na fumaça, porque o core cai antes de o core-host imprimir o rastro.
- **Não verificado:** sem dados livres do Tomb Raider, o jogo de verdade (contexto, imagem, áudio OGG, saves em `saves/openlara/`, controles) e Linux x64 seguem pendentes. Uma fase com o número certo e o resto corrompido ainda derruba o processo do core (o app segue de pé, porque o core roda em processo separado). O core não tem save state nem rewind.
- **Fontes:** <https://docs.libretro.com/library/openlara/>, <https://github.com/libretro/libretro-core-info/blob/master/openlara_libretro.info> e <https://github.com/libretro/OpenLara> (`src/platform/libretro/main.cpp`, `src/platform/libretro/Makefile`, `src/format.h`).

## 2026-12-12 — Cores: Boom 3 (motor do Doom 3) integrado

- **O que entrou:** `boom3_libretro` no catálogo como core OpenGL do sistema `doom3` (a plataforma já existia na tabela libretro, pelas pastas `Doom 3`, `doom_3` e `boom3`, com `.pk4`). O mapeamento do catálogo deixou de ligar "Doom 3" ao sistema `doom` do PrBoom. Uma conferência no loader antes de carregar a DLL.
- **GPU:** o core (`neo/sys/libretro/libretro.cpp`, revisão `3e85f71`) pergunta `GET_PREFERRED_HW_RENDER` e escolhe o renderizador: Vulkan, ES 3.1 sobre OpenGL core ou ARB2 sobre compatibilidade. Com a resposta padrão do ReEmu (`OPENGL_CORE`, 3 no `libretro.h`), a fumaça registrou `set_hw_render 3 4.3 aceito`. Não mudou nada no caminho de GPU.
- **Conferência:** sem `default.cfg` na pasta do `.pk4` (ou em `demo/` ao lado), solto ou dentro de um `.pk4`, o dhewm3 chama `FatalError("Couldn't load default.cfg")` e encerra o processo do core (`neo/framework/FileSystem.cpp`). O loader confere isso antes e recusa com uma mensagem que pede os `pak000` a `pak008` da 1.3.1. A fumaça confirma a recusa e, com um `.pk4` sintético que só traz o `default.cfg`, o contexto aceito; depois o motor para por falta dos materiais (`_default material not found`), o que é esperado sem os dados do jogo.
- **Não verificado:** sem os dados do Doom 3, imagem, áudio, saves (`savegames/` na pasta do jogo), controles, o renderizador Vulkan, o ARB2 e Linux x64. Resurrection of Evil é do `boom3_xp`, sem pacote no buildbot. Licença: a documentação diz GPLv3 e o Core Info diz GPLv2; ficou GPLv3, a do `COPYING.txt` citado pela documentação.
- **Fontes:** <https://docs.libretro.com/library/boom3/>, <https://github.com/libretro/libretro-core-info/blob/master/boom3_libretro.info> e <https://github.com/libretro/boom3> (`neo/sys/libretro/libretro.cpp`, `neo/framework/FileSystem.cpp`).

## 2026-12-12 — Cores: 3D Engine integrado

- **O que entrou:** `3dengine_libretro` no catálogo como core OpenGL e uma plataforma nova, `3dengine` ("3D Engine"), na tabela da varredura: pastas `3D Engine`, `3dengine` e `Libretro 3DEngine` (o nome de diretório da documentação), com `.obj`, `.png` e `.jpg` só dentro dessas pastas. O `.mtl`, que o Core Info também lista, ficou de fora porque é o arquivo de materiais que acompanha o `.obj`, e cada modelo apareceria duas vezes.
- **GPU:** no Windows o core pede `RETRO_HW_CONTEXT_OPENGL` (1 no `libretro.h`), com versão 0.0 e profundidade, depois de perguntar `GET_PREFERRED_HW_RENDER`. O ReEmu já aceitava esse pedido. Não mudou nada no caminho de GPU.
- **Fumaça:** um PNG 4×4 vermelho virou a textura dos cubos (o centro da imagem saiu 255,0,0), e um OBJ de um triângulo abriu no visualizador de modelos. Em teste manual, um PNG inválido rodou sem imagem e um OBJ inválido abriu sem cair, então o loader não ganhou conferência. As chamadas 25 (`GET_SENSOR_INTERFACE`) e 96 (`GET_VIDEO_VIEWS_STATUS`) respondem `false`; pelo `libretro.h` são opcionais, e o core segue sem sensor e sem VR.
- **Não verificado:** controle, JPG, modelo com material e textura, câmera, localização e Linux x64. O core não tem save state.
- **Fontes:** <https://docs.libretro.com/library/3dengine/>, <https://github.com/libretro/libretro-core-info/blob/master/3dengine_libretro.info>, <https://github.com/libretro/libretro-3dengine/blob/master/libretro.cpp> e <https://github.com/libretro/libretro-common/blob/master/include/libretro.h>.

## 2026-12-12 — Cores: Nuance (NUON) integrado

- **O que entrou:** `nuance_libretro` no catálogo como core OpenGL do sistema `nuon`, que já estava na tabela da varredura. A tabela de BIOS ganhou a NUON: `bios.cof`, `minibios.cof` e `minibiosX.cof` em `system/nuance/`, obrigatórios e sem MD5 (o Core Info não traz, e os arquivos mudam com o emulador), com notas em pt-BR, en e es.
- **BIOS:** pelo `notes` do Core Info, os três `.cof` são rotinas escritas para o emulador, não cópias do firmware da VM Labs. Vêm com o código do Nuance (andkrau/NuanceResurrection), não no pacote do buildbot. Sem qualquer um deles, o `retro_load_game` avisa por `SET_MESSAGE` e devolve `false`.
- **GPU:** o core pede `RETRO_HW_CONTEXT_OPENGL` 2.1 sem profundidade e sem stencil, antes de conferir a BIOS, e não pergunta `GET_PREFERRED_HW_RENDER`. O ReEmu aceita. Com a BIOS, o `minibios.cof` rodou como programa: o core registrou o framebuffer completo (`0x8CD5`) e nenhum erro de GL num contexto 3.1 da NVIDIA. Não mudou nada no caminho de GPU.
- **Achado em aberto:** o `create_platform` sobe a versão principal para 3 e mantém a secundária, e por isso o pedido de 2.1 virou 3.1. Pela `WGL_ARB_create_context`, um pedido até 3.0 garante um contexto compatível, mas num 3.1 a `GL_ARB_compatibility` "may or may not be implemented". Ficou no TASKS para conferir em outros drivers antes de mudar a estrutura de GPU.
- **Não verificado:** jogo de verdade (imagem, áudio, controle, saves e discos) e Linux x64. Licença não comercial.
- **Fontes:** <https://docs.libretro.com/library/nuance/>, <https://github.com/libretro/libretro-core-info/blob/master/nuance_libretro.info>, <https://github.com/andkrau/NuanceResurrection> (`src/libretro.cpp`, revisão `95e0e6c`) e <https://registry.khronos.org/OpenGL/extensions/ARB/WGL_ARB_create_context.txt>.

## 2026-12-12 — Cores: EDuke32 (Duke Nukem 3D) integrado

- **O que entrou:** `eduke32_libretro` no catálogo como core OpenGL e uma plataforma nova, `duke3d` ("Duke Nukem 3D", o `systemid` do Core Info), na tabela da varredura: pastas `Duke Nukem 3D`, `duke_nukem_3d`, `eduke32` e `Build Engine`, com `.grp`, `.con`, `.zip`, `.pk3` e `.pk4` só dentro delas. O `.con` é a extensão que o core anuncia no `retro_get_system_info` e que falta no Core Info.
- **Fontes e o que não deu para verificar:** só o Core Info (<https://github.com/libretro/libretro-core-info/blob/master/eduke32_libretro.info>) estava acessível. Não há página em `docs.libretro.com`, os endereços `libretro/eduke32` e `libretro/libretro-eduke32` no GitHub não existem, e o `git.libretro.com` recusa acesso automático. Tudo abaixo vem de testes com a DLL do buildbot de 2026-12-12 no core-host e fica **não verificado na fonte**.
- **GPU:** o core pede `RETRO_HW_CONTEXT_OPENGL` 3.0 (1 no `libretro.h`), que o ReEmu aceita. Ele avisa que o ReEmu não atende `RETRO_ENVIRONMENT_SET_HW_SHARED_CONTEXT` e que o menu pode ser afetado. Não mudou nada no caminho de GPU.
- **Conferência no loader:** sem nenhum `GAME.CON` na pasta (solto, dentro de um GRP ou na raiz de um ZIP/PK3/PK4), o core encerra o processo dentro do `retro_load_game` (saída 0, sem linha de resultado). Sem `PALETTE.DAT`, aceita o conteúdo, mas o jogo não inicia (`enginePostInit() failed`) e a tela fica preta. Um `.grp` sem o cabeçalho `KenSilverman` também roda sem imagem. O loader confere os três casos antes de carregar a DLL e pede o `DUKE3D.GRP`. Com um GRP sintético (`GAME.CON` vazio e `PALETTE.DAT` de 32 tons), o motor rodou 59 quadros a 1920x1080 e gerou áudio.
- **Não verificado:** os dados do jogo (DUKE3D.GRP, completo ou shareware), controles, saves, mods e Linux x64. O core não tem save state. Licença do Core Info: "GPLv2, Ken Silverman"; no catálogo ficou "GPLv2 + BUILDLIC".

## 2026-12-12 — Cores: UZDoom integrado ao Doom

- **O que entrou:** `uzdoom_libretro` no catálogo como core OpenGL do sistema `doom` (o `systemid` do Core Info), ao lado do PrBoom. O app ordena os cores do mesmo sistema pelo nome, então o PrBoom continua o padrão e o UZDoom aparece na escolha de core.
- **Fontes e o que não deu para verificar:** só o Core Info (<https://github.com/libretro/libretro-core-info/blob/master/uzdoom_libretro.info>) estava acessível. Não há página em `docs.libretro.com`, `libretro/uzdoom` não existe no GitHub, o upstream <https://github.com/UZDoom/UZDoom> não tem o port, e o build vem de `libretro/uzdoom` no `git.libretro.com`, que recusa acesso automático. O que segue vem dos testes com a DLL do buildbot de 2026-12-12 e fica **não verificado na fonte**.
- **GPU:** o core pergunta `GET_PREFERRED_HW_RENDER` e pede `RETRO_HW_CONTEXT_OPENGL` sem versão. O ReEmu cria um contexto 3.0 de compatibilidade, e o driver da NVIDIA entregou 4.6 Compatibility profile. Não mudou nada no caminho de GPU.
- **Teste com jogo:** com o `freedoom2.wad` do Freedoom 0.13.0 (SHA-256 do `freedoom-0.13.0.zip` conferido com o `CHECKSUM` do release), 299 de 300 quadros com cor a 640x480 e áudio audível. Um PWAD ao lado do IWAD carregou os dois. O `uzdoom.pk3` e o `game_support.pk3` vêm embutidos na DLL, e nada foi gravado na pasta do jogo nem em `Documentos\My Games`.
- **Conferência no loader:** sem IWAD, o motor registra "Cannot find a game IWAD" e pede `RETRO_ENVIRONMENT_SHUTDOWN` (7 no `libretro.h`), que o ReEmu responde com `false`, e a sessão fica com a tela preta. O loader recusa antes um `.wad` sem cabeçalho `IWAD`/`PWAD` e um PWAD sem IWAD na mesma pasta. A falta de suporte ao `SHUTDOWN` ficou no TASKS.
- **Fumaça:** `REEMU_DOOM_IWAD` aponta para um IWAD de verdade. Sem ele, o teste confere só as recusas e o contexto com um IWAD sintético.
- **Não verificado:** Heretic, Hexen e Strife fora da pasta do Doom, PK3/PK7 como conteúdo, controles, saves, Vulkan e Linux x64. O core não tem save state.

## 2026-12-12 — Cores: Vircon32 integrado

- **O que entrou:** `vircon32_libretro` no catálogo como core OpenGL da plataforma `vircon32`, que já estava na tabela (`.v32`).
- **GPU:** o core pede `RETRO_HW_CONTEXT_OPENGL_CORE` 3.0, sem profundidade nem stencil e com `bottom_left_origin` (`retro_init_hw_context` no `libretro.cpp`), e não pergunta `GET_PREFERRED_HW_RENDER`. O ReEmu aceita. Não mudou nada no caminho de GPU.
- **Cartucho:** o `retro_load_game` só guarda o caminho; o cartucho carrega no `context_reset`, dentro de um `try` que registra o erro e segue com a BIOS embutida. Um `.v32` inválido abria só a tela da BIOS, então o loader confere a assinatura `V32-CART` (`CartridgeSignature` em `VirconDefinitions/FileFormats.hpp`) e recusa com uma mensagem.
- **Teste com jogo:** o "Simple Tennis" do repositório oficial `libretro/libretro-content` rodou 299 quadros, 237 com cor, com áudio e save state; o cartão de memória foi criado na pasta de saves e a pasta do jogo ficou intacta. Na fumaça, `REEMU_VIRCON32_GAME` aponta para um cartucho de verdade (arquivos de terceiros não entram no repositório).
- **Rewind desligado:** o estado inclui a RAM (`RAMSize = 1024*1024*4` palavras de 32 bits, 16 MiB) e as texturas do cartucho (`GPUTextureSize = 1024`, 4 MiB cada) — `Constants.hpp` e `retro_serialize_size`.
- **Não verificado:** abertura sem conteúdo (o core declara `SET_SUPPORT_NO_GAME`), controles, netplay e Linux x64.
- **Fontes:** <https://docs.libretro.com/library/vircon32/>, <https://github.com/libretro/libretro-core-info/blob/master/vircon32_libretro.info> e <https://github.com/vircon32/vircon32-libretro> (`libretro.cpp`, `VirconDefinitions/FileFormats.hpp` e `Constants.hpp`, revisão `8b4ff35`).

## 2026-12-12 — Cores: doukutsu-rs integrado

- **O que entrou:** `doukutsu_rs_libretro` no catálogo como core OpenGL da plataforma nova `cavestory` ("Cave Story"). O Core Info manda carregar o `Doukutsu.exe` (`supported_extensions = "exe|dll|so"`), então a abertura sem conteúdo (etapa 4) não é necessária.
- **Biblioteca:** `.exe` só conta dentro de uma pasta do Cave Story (`Cave Story`, `Cave Story (en)`, `doukutsu`...), e ali só o `Doukutsu.exe`: o freeware traz também o `DoConfig.exe` e o `OrgView.exe`, que abririam o mesmo jogo como entradas repetidas.
- **GPU:** o port pede `RETRO_HW_CONTEXT_OPENGL_CORE` com versão 2.1 (`ContextType::OpenGlCore`, `version_major: 2`, `version_minor: 1` no `src/libretro.rs` do port, revisão `2e6504e`). O ReEmu aceita e cria o 3.1 de sempre; rodou na NVIDIA. Não mudou nada no caminho de GPU; o ponto do 3.1 pela `WGL_ARB_create_context` continua no TASKS.
- **Conteúdo:** o core lê a pasta `data` ao lado do executável e extrai músicas e o resto do próprio `Doukutsu.exe`. Sem a pasta, o `retro_load_game` dá certo e o jogo abre numa tela de erro ("Failed to load game data"); o loader recusa antes, com uma mensagem.
- **Tempo:** o port registra `SET_FRAME_TIME_CALLBACK` e anda pelo tempo que recebe. No app os quadros são em tempo real; no core-host sem `--paced` ele ficou na abertura "Studio Pixel presents". No ritmo real, chegou à tela de título com música.
- **Teste com jogo:** o Cave Story freeware dos assets do buildbot da libretro ("Cave Story (En).zip"). Na fumaça, `REEMU_CAVESTORY_DIR` aponta para a pasta do jogo (arquivos de terceiros não entram no repositório).
- **Efeito colateral:** o core grava um `imgui.ini` (da interface de depuração) na pasta de trabalho do processo, não nas pastas de saves ou de sistema; no teste apareceu em `crates/core-catalog/`. No app, onde ele cai depende da pasta de trabalho do core-host.
- **Não verificado:** outros ports do Cave Story, abertura sem conteúdo, controles, saves e Linux x64. Sem save state (Core Info). O Quit do menu pede `RETRO_ENVIRONMENT_SHUTDOWN` (`request_shutdown` no port), que o ReEmu não atende.
- **Fontes:** <https://github.com/libretro/libretro-core-info/blob/master/doukutsu_rs_libretro.info> e <https://github.com/DrGlaucous/doukutsu-rs-libretro> (`src/libretro.rs`, revisão `2e6504e`); `libretro.h` de <https://github.com/libretro/libretro-common> para `SET_FRAME_TIME_CALLBACK` e `SHUTDOWN`.

## 2026-12-12 — Cores: The Powder Toy integrado

- **O que entrou:** `thepowdertoy_libretro` no catálogo, na plataforma nova `powdertoy` ("The Powder Toy"). O Core Info aceita `.cps` (save da simulação), então a abertura sem conteúdo (etapa 4) não é necessária; `.cps` só conta dentro de uma pasta da plataforma.
- **GPU:** o Core Info diz `hw_render = true` e `required_hw_api = "OpenGL >= 3.0 | OpenGL ES >= 2.0"`, mas com `REEMU_HW_TRACE=1` o core não chamou `SET_HW_RENDER` e entregou quadros de software (629x424). Entrou como core de software; nada mudou no caminho de GPU.
- **Save inválido derruba o processo:** o `retro_load_game` do port (`src/PowderToyLibRetro.cpp`) passa os bytes ao `GameSave`, que lança `ParseException` quando o cabeçalho não é `OPS1`, `fuC` ou `PSv` ou o arquivo tem até 15 bytes (`GameSave::read` em `src/client/GameSave.cpp`), e ninguém a captura: no core-host o processo saiu com 127. O loader confere o cabeçalho antes. O resto do save (bzip2 e BSON) não é conferido; um save corrompido além do cabeçalho ainda cai (não verificado se o app se recupera melhor que o core-host).
- **Fumaça:** dois saves OPS1 sintéticos montados no teste (versão 92, CELL 4, 153x96 blocos, BSON em bzip2). O campo binário precisa do subtipo `BSON_BIN_USER` (0x80), senão o `CheckBsonFieldUser` o ignora. O vazio deixa o centro preto; o com `wallMap` todo de parede (tipo 8, `WL_WALL`) o deixa cinza. Save state aceito.
- **Rewind desligado:** cada `retro_serialize` salva e comprime a simulação inteira (`Simulation::Save` e `Serialise`), com tamanho variável.
- **Controle:** pelo código do port, o analógico esquerdo move o cursor, L2 desenha, R2 apaga, Y é o botão do meio e L/R mudam o pincel. O jogo é feito para mouse e teclado; o ReEmu ainda não repassa mouse nem pointer aos cores (`input_state_cb` responde 0), e o teclado depende do `SET_KEYBOARD_CALLBACK` da PR #131, que entra no rebase.
- **Não verificado:** saves reais da comunidade, mouse, teclado, abertura sem conteúdo e Linux x64.
- **Fontes:** <https://github.com/libretro/libretro-core-info/blob/master/thepowdertoy_libretro.info> e <https://github.com/libretro/ThePowderToy> (`src/PowderToyLibRetro.cpp` e `src/client/GameSave.cpp`, revisão `bb2d9f6`); `libretro.h` de <https://github.com/libretro/libretro-common> para os dispositivos de entrada.

## 2026-12-12 — Cores: Omicron integrado sem execução

- **Decisão:** o dono do projeto escolheu integrar o `omicron_libretro` sem testar. Só existe pacote para Linux x64 (no Windows o buildbot dá 404), o core é experimental, precisa de Java, e não havia Linux nem WSL na máquina de desenvolvimento.
- **Core só de Linux no catálogo:** `LINUX_ONLY` e `CatalogEntry::available_here()` em `core-catalog`. Fora do Linux o core some da lista de cores (`list_core_catalog`), o `download` recusa com mensagem e a fumaça o pula. É o primeiro caso; os outros cores seguem iguais.
- **Plataforma:** `omicron` nova na tabela, com `.omicron` (cartuchos do omicron-player) como extensão própria.
- **Requisitos, pelo código do port:** o `retro_load_game` devolve `false` sem `<sistema>/omicron/omicron.jar` e sem a JVM, que o `locateJavaDLL` procura pelo `JAVA_HOME` ou, sem ele, pela pasta real do `/usr/bin/java` (`libjvm.so` em `lib/server/` e outras). O Core Info diz `firmware_count = 0`, mas o jar é obrigatório; ele não vem no pacote nem nas releases e é gerado com `mvn clean package` no omicron-player (`libretro/README.md`). O loader confere o jar e o Java antes, com mensagem, e o jar entrou na tabela de BIOS (`system/omicron/`).
- **GPU (não verificado em execução):** o port pede `RETRO_HW_CONTEXT_OPENGL` sem versão, com `debug_context = true`, `depth` e `stencil` falsos e `bottom_left_origin`. Nada mudou no caminho de GPU do ReEmu.
- **Não verificado:** tudo o que depende de rodar o core: contexto GL no Linux, a JVM dentro do core-host, imagem, áudio, controles e encerramento.
- **Fontes:** <https://github.com/libretro/libretro-core-info/blob/master/omicron_libretro.info>, <https://github.com/msx80/Omicron> (`libretro/README.md`, `libretro/LibretroOmicronCore/omicron_libretro.c` e `ejava.c`, revisão `49e4e05`) e os índices do buildbot de Windows e Linux x64.

## 2026-12-12 — Cores: Azahar (3DS) integrado

- **O que entrou:** `azahar_libretro` no catálogo como core OpenGL da plataforma `n3ds`, que já estava na tabela com as extensões do Core Info.
- **GPU:** o core pergunta `GET_PREFERRED_HW_RENDER` (o ReEmu responde OpenGL core) e, com `citra_graphics_api` em Auto, pede `RETRO_HW_CONTEXT_OPENGL_CORE` 4.3 ("Using OpenGL hw renderer" no log; o Core Info pede OpenGL Core ≥ 3.3). O ReEmu aceita; o driver informou 4.3.0 NVIDIA. Pede também `SET_HW_SHARED_CONTEXT`, respondido `false`, e roda assim. O core oferece Vulkan, mas usá-lo mudaria a rota de GPU do ReEmu (fica para depois, com aviso). Nada mudou no caminho de GPU.
- **Duas telas:** o core entrega as duas num quadro só; no layout padrão ("Default Top-Bottom") o quadro tem 400x480. Os outros layouts (`citra_layout_option`: "Single Screen Only", "Large Screen, Small Screen", "Side by Side") e a tela em destaque ficam nas opções do core.
- **Toque:** pelo analógico direito (`citra_analog_function`, padrão "C-Stick and Touchscreen Pointer"). O core também lê mouse e pointer, que o ReEmu ainda não repassa (`input_state_cb` responde 0).
- **Mensagem de recusa:** o `retro_load_game` confere a ROM (`LoadKernelMemoryMode`) antes do vídeo e devolve `false` com o motivo por `SET_MESSAGE`. O loader passou a guardar essa mensagem também para o Azahar e traduz as conhecidas: ROM criptografada, formato desconhecido ("Failed to load ROM metadata", "The ROM format is not supported") e Virtual Console de GBA.
- **Teste com jogo:** o homebrew Super Haxagon 3.9.1 (`.3dsx`, GPL-3.0, release oficial) rodou com imagem. Sem som: homebrew precisa do firmware DSP copiado de um 3DS (README do jogo). O ftpd foi descartado porque o Azahar repassa sockets à rede real e ele abriria um servidor FTP na máquina. Na fumaça, `REEMU_3DS_GAME` aponta para um `.3dsx`; sem ele, só as recusas (arquivo inválido e NCCH sintético sem o flag `NoCrypto`).
- **Armazenamento:** a pasta `Azahar/` (`nand`, `sdmc`, `sysdata`, `shaders`, `cheats`) fica na pasta de saves (`citra_use_libretro_save_path` = "LibRetro Default").
- **Rewind desligado:** a documentação diz que o core não tem.
- **Não verificado:** áudio, jogos comerciais, Mii e arquivos de sistema, save state com jogo real, movimento (`GET_SENSOR_INTERFACE`), Vulkan e Linux x64.
- **Fontes:** <https://docs.libretro.com/library/azahar/>, <https://github.com/libretro/libretro-core-info/blob/master/azahar_libretro.info>, <https://github.com/azahar-emu/azahar> (`src/citra_libretro/citra_libretro.cpp`, `environment.cpp` e `src/audio_core/libretro_sink.cpp`, revisão `8a4f2cb`) e `libretro.h` de <https://github.com/libretro/libretro-common>.

## 2026-12-12 — Cores: Citra (3DS) e contexto OpenGL core na versão mais alta

- **O que entrou:** `citra_libretro` no catálogo como core OpenGL da plataforma `n3ds`, depois do Azahar, que continua o padrão pela ordem do catálogo.
- **Por que caía:** o core pede `RETRO_HW_CONTEXT_OPENGL_CORE` 3.3 (o Core Info diz "OpenGL Core >= 3.3") e o ReEmu criava exatamente 3.3; o driver da NVIDIA entregou 3.3.0. O renderizador do Citra usa funções do 4.x. Como o glad do core só carrega as funções das versões que o contexto anuncia, elas ficavam nulas, e o `context_reset` chamava uma delas (gdb: `rip=0` dentro da DLL; nenhum símbolo pedido ao `get_proc_address` voltou nulo). Desligar JIT, shaders de hardware e cache não mudou nada. Com o contexto em 4.6 o jogo rodou.
- **Mudança de GPU (aprovada pelo dono do projeto):** no Windows, `Wgl::create` tenta 4.6, 4.5, ... até a versão pedida quando o core pede perfil core 3.2 ou mais, e fica com a primeira que o driver criar (`core_profile_versions`, com teste). É o que o RetroArch faz em `gfx/drivers_context/wgl_ctx.c` (revisão `63537b0`). A `WGL_ARB_create_context` permite isso: para pedidos de 3.2 ou mais, o contexto pode ser "the requested profile of any later version, so long as no features have been removed from that later version and profile". Os perfis Compatibilidade e ES continuam na versão exata. O log mostra a versão pedida e a criada. O EGL (Linux) não mudou; ficou na tarefa de Linux.
- **Revalidação em 4.6 com jogos reais (RTX 3060, NVIDIA 621.47):** SwanStation (logo do PlayStation), Flycast (abertura de MSR, quadro escuro de fade com cor), Dolphin, PCSX2 (logo da Squaresoft) e melonDS DS (abertura de Advance Wars), mais Citra e Azahar com o Super Haxagon. Mupen64Plus-Next e ParaLLEl N64 pedem Compatibilidade e não mudaram. A fumaça do catálogo abriu os 20 cores OpenGL do Windows, e os com conteúdo (Azahar, Citra, doukutsu-rs, Vircon32, UZDoom, boom3, Supermodel, EDuke32) passaram. O PPSSPP ficou de fora para não rodar junto do app.
- **Mensagens de recusa:** o loader também guarda o `SET_MESSAGE` do Citra durante o `retro_load_game` e traduz as conhecidas (`citra_libretro.cpp`, `switch (load_result)`). Sem as chaves AES, o Citra registra "Secure1 KeyX missing" e recusa a ROM criptografada com a mesma mensagem de um arquivo que não é jogo ("Failed to determine system mode!"), por isso a tradução cobre os dois casos.
- **Fumaça:** `azahar_smoke` virou `n3ds_smoke`, usada pelos dois cores, com o trecho esperado de cada recusa e a versão de OpenGL pedida.
- **Armazenamento:** a pasta `Citra/` (`nand`, `sdmc`, `sysdata`, `shaders`, `cheats`) fica na pasta de saves (`citra_use_libretro_save_path` = "LibRetro Default"). Layouts e toque com as mesmas opções do Azahar.
- **Não verificado:** áudio, jogos comerciais, ROM criptografada real (o teste usa um NCCH sintético), save state com jogo real, Vulkan e Linux x64.
- **Fontes:** <https://registry.khronos.org/OpenGL/extensions/ARB/WGL_ARB_create_context.txt>, <https://github.com/libretro/RetroArch/blob/master/gfx/drivers_context/wgl_ctx.c> (revisão `63537b0`), <https://docs.libretro.com/library/citra/>, <https://github.com/libretro/libretro-core-info/blob/master/citra_libretro.info> e <https://github.com/libretro/citra> (`src/citra_libretro/citra_libretro.cpp` e `environment.cpp`, revisão `a0483e9`).

## 2026-12-12 — Cores: Citra 2018 (3DS) e scissor do core no blit de leitura

- **O que entrou:** `citra2018_libretro` no catálogo como core OpenGL da plataforma `n3ds`, depois do Azahar e do Citra. É o Citra de 2018 mantido em libretro/citra2018.
- **GPU:** pede `SET_HW_SHARED_CONTEXT` e OpenGL core 3.3 (o mesmo que o Citra); a escada de versões do WGL entrega 4.6.0 NVIDIA.
- **Tela de cima cortada:** no modo de leitura (`core-host --run` e o fallback sem interop), só os 240 px da esquerda da tela de cima apareciam. Um diagnóstico temporário mostrou que, depois do `retro_run`, o core deixa `GL_SCISSOR_TEST` ligado com a caixa (0, 0, 240, 400) em 95 de 120 quadros: o `SwapBuffers` do port chama `ResetGLState()` e depois reaplica o próprio estado, scissor incluído. O blit de inversão do ReEmu (`bind_read_source`) passa pelo scissor: "The only fragment operations which affect the blit are the pixel ownership test and the scissor test" (EXT_framebuffer_blit e ARB_framebuffer_object, registro Khronos). O refpage do `glReadPixels` não cita o scissor.
- **Correção (aprovada pelo dono do projeto):** o `bind_read_source` desliga o scissor só durante o blit e o religa se o core o deixou ligado; a caixa não muda. O `gfx/drivers/gl2.c` do RetroArch também desliga o `GL_SCISSOR_TEST` depois do quadro do core ("a core that leaves it enabled clips everything we draw afterwards"). Teste novo com GL real, `readback_ignores_the_scissor_the_core_left_on`: falha sem a correção (pixel `[0, 0, 0, 0]` no lugar do verde) e passa com ela.
- **Caminho do app:** com o anel compartilhado (interop GL→Vulkan), o core desenha direto na imagem do anel e não há blit. O teste `d3d11_zero_copy_frames_flow_through_the_ring`, ainda com o host antigo, levou 300 quadros sem cópia com a tela de cima inteira.
- **Fumaça:** a `n3ds_smoke` passou a exigir cor na metade direita da tela de cima (x de 240 a 400) no quadro capturado; antes da correção o Citra 2018 dava 0 de 38400 pixels.
- **Sem save state:** `retro_serialize_size` devolve 0, como o Core Info (`savestate = "false"`). Sem Rewind (`n3ds`).
- **Mensagens de recusa:** os mesmos textos do Citra, traduzidos pela mesma função.
- **Armazenamento:** a pasta `Citra/` fica na pasta de saves (`citra2018_use_libretro_save_path` = "LibRetro Default"). As opções usam o prefixo `citra2018_`.
- **Não verificado:** áudio, jogos comerciais, ROM criptografada real e Linux x64.
- **Fontes:** <https://registry.khronos.org/OpenGL/extensions/EXT/EXT_framebuffer_blit.txt>, <https://registry.khronos.org/OpenGL/extensions/ARB/ARB_framebuffer_object.txt>, <https://registry.khronos.org/OpenGL-Refpages/gl4/html/glReadPixels.xhtml>, <https://github.com/libretro/RetroArch/blob/master/gfx/drivers/gl2.c>, <https://github.com/libretro/libretro-core-info/blob/master/citra2018_libretro.info>, <https://docs.libretro.com/library/citra2018/> e <https://github.com/libretro/citra2018> (`src/citra_libretro/citra_libretro.cpp`, `environment.cpp`, `emu_window/libretro_window.cpp` e `src/video_core/renderer_opengl/renderer_opengl.cpp`, revisão `95e2f06`).

## 2026-12-12 — Cores: Panda3DS (3DS) integrado

- **O que entrou:** `panda3ds_libretro` no catálogo como core OpenGL da plataforma `n3ds`, depois do Azahar e dos dois Citra. Experimental pelo Core Info.
- **GPU:** pergunta `GET_PREFERRED_HW_RENDER` (o ReEmu responde OpenGL core) e pede `RETRO_HW_CONTEXT_OPENGL_CORE` 4.1; a escada de versões do WGL entrega 4.6.0 NVIDIA. Nada mudou no caminho de GPU.
- **Teste com jogo:** o Super Haxagon 3.9.1 rodou nas duas telas empilhadas (400x480): 599 quadros no `core-host --run` e 300 pelo anel compartilhado do app (`d3d11_zero_copy_frames_flow_through_the_ring`), 297 com cor.
- **Recusa:** o `retro_load_game` só devolve o resultado do `loadROM`, sem `SET_MESSAGE`. O loader escreve a mensagem para arquivo inválido ou ROM criptografada.
- **Sem save state:** `retro_serialize_size` devolve 0 e `retro_serialize` devolve `false`, embora o Core Info diga `savestate = "true"`. Sem Rewind (`n3ds`).
- **Toque:** o core lê o toque só de `RETRO_DEVICE_POINTER` e `RETRO_DEVICE_MOUSE`; o analógico direito não faz nada (C-Stick ainda não implementado no port). Sem mouse e pointer no ReEmu, não há toque.
- **Áudio:** desligado por padrão (`panda3ds_use_audio` = disabled, DSP `Null`). Com áudio ligado e DSP em HLE (o `config.toml` confirmou as opções), o homebrew não gerou nenhuma amostra; não deu para separar o efeito do homebrew sem firmware DSP de um problema do core. Fica não verificado, e o padrão do core foi mantido.
- **Armazenamento:** `config.toml` e `Emulator Files/` (NAND, dados de sistema, saves por jogo) ficam na pasta de saves.
- **Não verificado:** áudio, toque, jogos comerciais, ROM criptografada real e Linux x64.
- **Fontes:** <https://docs.libretro.com/library/panda3ds/>, <https://github.com/libretro/libretro-core-info/blob/master/panda3ds_libretro.info> e <https://github.com/wheremyfoodat/Panda3DS> (`src/libretro_core.cpp`, revisão `0e9550e`).

## 2026-12-12 — Cores: ParaLLEl DC (Dreamcast) integrado em OpenGL

- **O que entrou:** `parallel_dc_libretro` no catálogo, com os sistemas do Flycast (Dreamcast, NAOMI e Atomiswave). O Flycast continua o padrão pela ordem do catálogo. É o fork do Flycast mantido em libretro/parallel-dc.
- **GPU:** o core usa a API que o frontend prefere (README). Sem escolha no app, o ReEmu responde OpenGL ao `GET_PREFERRED_HW_RENDER`, e ele pede `RETRO_HW_CONTEXT_OPENGL_CORE` 3.0 ("OpenGL version: 4.6.0 NVIDIA" no log do core). As outras APIs vieram na rodada seguinte, abaixo.
- **BIOS:** não precisa. Sem `dc/dc_boot.bin` o core usa o BIOS reimplementado ("Did not load bios, using reios"); com BIOS real na pasta, usa o real (opção *Use Real BIOS*, ligada por padrão).
- **Teste com jogo:** MSR (CUE, do acervo do dono do projeto, só leitura) rodou com imagem e som no `core-host --run` (699 quadros, 662 com cor) e pelo anel do app (`d3d11_zero_copy_frames_flow_through_the_ring`: 600 quadros sem cópia, 562 com cor). O teste do anel levou 16,2 s, contra 11,5 s do Flycast; não medi se é a compilação de shaders na partida que o README descreve.
- **Fumaça:** `parallel_dc_smoke` roda o disco de `REEMU_DC_GAME` sem BIOS e exige imagem, som e o `SET_HW_RENDER` aceito.
- **Conquistas:** o core mapeia para Dreamcast quando o sistema salvo é genérico, como o Flycast.
- **Não verificado:** Vulkan, Direct3D 11/12, NAOMI e Atomiswave, save state idêntico após restaurar e Linux x64.
- **Fontes:** <https://github.com/libretro/libretro-core-info/blob/master/parallel_dc_libretro.info> e <https://github.com/libretro/parallel-dc> (`README.md`, revisão `c8a2ec8`). A página da documentação do libretro para o core não existe (404).

## 2026-12-12 — ParaLLEl DC em Vulkan, Direct3D 11 e Direct3D 12 (pedido do dono do projeto)

- **O que mudou:** a opção do app `reemu_renderer` passou a valer para o ParaLLEl DC, com padrão (OpenGL), OpenGL, Vulkan e, no Windows, Direct3D 11 e 12 (`app_renderer_choices`). O Vulkan entrou em `VK_CAPABLE_CORES` só com `reemu_renderer=vulkan`, como o Dolphin: sem a escolha, o core segue no filho em OpenGL. O Direct3D já era aceito pela opção do app (`D3D11_BY_OPTION` e `D3D12_BY_OPTION`, só comentários atualizados). `MORE_RENDERERS` lista OpenGL, Vulkan e Direct3D para o core.
- **Como o core negocia** (`core/libretro/libretro.c` e `lr_contexts.c` do `libretro/parallel-dc`, revisão `c8a2ec8`): escolhe pela resposta do `GET_PREFERRED_HW_RENDER`. Vulkan com a interface de negociação v2 quando o frontend a tem (`lr_vk_negotiation_interface`, `VkCreateDevice2`); Direct3D 11 e 12 pedem a v2 da interface (`set_dx11_hw_render`, `set_dx12_hw_render`). O D3D9 também existe no core, sem interface no ReEmu.
- **Teste pelo anel do app** (`d3d11_zero_copy_frames_flow_through_the_ring`, MSR, 600 quadros): Vulkan (device criado pelo core no filho, negociação v2; camada `VK_LAYER_KHRONOS_validation` com sincronização carregada, sem nenhum VUID nem SYNC-HAZARD), Direct3D 11 (interface v2, `set_texture`), Direct3D 12 (interface v2, 2 índices de sincronia, quadro com fence) e OpenGL: em todos, 600 quadros sem cópia, 562 com cor e o mesmo quadro. O tempo (16,1 a 16,5 s) é o mesmo nas quatro APIs, então a diferença para o Flycast vem do core, não da rota de GPU.
- **Renderizador por compute** (`reicast_rendering_method=compute`; o prefixo das opções do core é `reicast`): Vulkan desenhou 601 quadros pelo compute, sem fallback, com GPU em média 5,9 ms por quadro (0,14 ms no rasterizador), sem erro de validação; Direct3D 12 desenhou 602 quadros pelo compute, sem fallback. O core o marca como experimental.
- **Limite do teste:** até o quadro 600 o MSR só mostra a abertura em vídeo; cenas 3D de jogo não foram exercitadas.
- **Fontes:** <https://github.com/libretro/parallel-dc> (`README.md`, `core/libretro/libretro.c`, `core/libretro/lr_contexts.c` e `core/libretro/libretro_core_options.h`, revisão `c8a2ec8`), `libretro.h` e `libretro_vulkan.h` de <https://github.com/libretro/libretro-common> e o [guia de programação do Direct3D 12](https://learn.microsoft.com/en-us/windows/win32/direct3d12/directx-12-programming-guide) para o modelo de fences.

## 2026-12-13 — Cores: Play! (PlayStation 2), com pasta pessoal própria nos saves

- **O que entrou:** `play_libretro` no catálogo como alternativa ao LRPS2 no PS2 (o LRPS2 segue o padrão pela ordem). Primeiro piloto da etapa 6. Licença BSD-2-Clause pelo `License.txt` do projeto; o Core Info diz MIT e marca o core como experimental.
- **GPU:** o core pede `RETRO_HW_CONTEXT_OPENGL_CORE` 3.2 com profundidade e `bottom_left_origin`, e roda a GS na thread do libretro (`Source/ui_libretro/main_libretro.cpp`). O WGL cria 4.6 pela escada de versões. Nada mudou no caminho de GPU.
- **Onde o Play! grava:** ele não pede `GET_SAVE_DIRECTORY` nem `GET_SYSTEM_DIRECTORY`. `CAppConfig::GetBasePath()` é `PathUtils::GetPersonalDataPath() / "Play Data Files"` (`Source/app_shared/DefaultAppConfig.h`), criada já no `retro_init`, com `config.xml`, memory cards (`vfs/mc0`, `vfs/mc1`) e `states`. No Windows a pasta pessoal é Documentos (`SHGetFolderPathW(CSIDL_PERSONAL | CSIDL_FLAG_CREATE)`), no Linux `XDG_CONFIG_HOME` ou `~/.local/share` (`Play--Framework/src/PathUtils.cpp`).
- **Decisão do dono do projeto:** os saves ficam com os do ReEmu. O processo filho deste core parte com uma pasta pessoal própria em `<saves>/play_libretro` (`core_loader_desktop::core_home_env`): `USERPROFILE` no Windows, `XDG_CONFIG_HOME` no Linux. O smoke do catálogo usa a mesma regra, com a pasta ao lado do arquivo de saída.
- **Não verificado pela documentação:** a página do `SHGetFolderPathW` diz que ele está obsoleto, que desde o Vista só traduz o CSIDL e chama o `SHGetKnownFolderPath`, e que `CSIDL_FLAG_CREATE` cria a pasta; não fala de variáveis de ambiente. Ou seja, a Microsoft não documenta que a função expande o `%USERPROFILE%` do valor `Personal` (`User Shell Folders`) pelo ambiente do processo. Conferido em teste no Windows 11: com o `USERPROFILE` trocado, a função criou e devolveu `<pasta>\Documents`. Quem moveu Documentos para um caminho fixo (OneDrive, outra unidade) não tem `%USERPROFILE%` no valor, e o Play! volta a gravar em Documentos.
- **Testes:** a descoberta só carrega a DLL e lê `retro_get_system_info`, sem criar pasta. Viewtiful Joe (CHD, da biblioteca do dono, só leitura): `core-host --run` com 1799 quadros, 1521 com cor, som e save state de 2,5 MB que não volta idêntico ("diferente"); smoke do catálogo (`REEMU_PS2_GAME`) conferindo a `config.xml` na pasta própria; anel do app com 900 quadros sem cópia, 656 com cor. Em nenhum teste apareceu `Play Data Files` nos Documentos do usuário.
- **Fontes:** <https://github.com/jpd002/Play-> revisão `c15873b` (`Source/ui_libretro/main_libretro.cpp`, `Source/app_shared/DefaultAppConfig.h`, `Source/PS2VM.cpp`, `License.txt`), <https://github.com/jpd002/Play--Framework> (`src/PathUtils.cpp`), `play_libretro.info` de <https://github.com/libretro/libretro-core-info>, e [SHGetFolderPathW](https://learn.microsoft.com/en-us/windows/win32/api/shlobj_core/nf-shlobj_core-shgetfolderpathw) no Microsoft Learn.

## 2026-12-13 — BIOS do PS2 obrigatória só para o LRPS2

- **Problema:** a BIOS do PS2 era obrigatória no sistema inteiro. Com o Play! no catálogo, quem abria um jogo de PS2 com ele e sem BIOS via "Falta o BIOS obrigatório… o jogo pode não rodar", e o Play! roda sem BIOS (HLE).
- **Correção:** pela regra do `domain::bios` e do `scripts/gen_bios_table.py` (obrigatório só quando todos os cores do sistema no catálogo exigem), a entrada do PS2 passou a opcional no sistema, e o `bios_required_for_core` a exige para o `pcsx2_libretro`. A página do jogo segue avisando quem usa o LRPS2. O netplay, que só compara BIOS obrigatórias, não cobre o PS2 (`is_netplay_system_supported`).
- **Tabela gerada:** o gerador rodado com o `System.dat` atual, o `libretro-core-info` em `eac3a27` e o mapa do catálogo com o Play! produz `required: false` para o PS2, porque o `play_libretro.info` não declara firmware. Só essa linha foi trazida para o `bios_generated.rs`: a regeneração completa traria 73 linhas de outras mudanças (arquivos opcionais novos e descrições revistas à mão em `164a9f80`), fora do escopo.
- **Fontes:** `play_libretro.info` e `pcsx2_libretro.info` de <https://github.com/libretro/libretro-core-info>; `dat/System.dat` de <https://github.com/libretro/libretro-database>.

## 2026-12-13 — Barra de título própria no Windows, como a do app Xbox

- **O que mudou:** no Windows a janela perdeu a barra nativa (`tauri.windows.conf.json`, que o Tauri funde por JSON Merge Patch sobre o `tauri.conf.json`: a janela é a mesma, só com `decorations: false`; um teste em `src-tauri/src/lib.rs` garante que as duas não se separem). O conteúdo sobe até o topo e só os botões minimizar, maximizar/restaurar e fechar ficam por cima, à direita (`WindowCaption`, montado no `RootLayout`): 46×32 cada, glifos do Segoe Fluent Icons, Fechar vermelho `#C42B1C` no hover, meia opacidade com a janela inativa, brancos com sombra sobre a arte da página do jogo. No Linux e no macOS nada muda.
- **Arraste:** a topbar do `AppShell` e uma faixa de 32 px no topo (depois da barra lateral) levam `data-tauri-drag-region`; o clique duplo maximiza pelo próprio script do Tauri (`internal_toggle_maximize`). Permissões novas: `core:window:allow-minimize`, `allow-toggle-maximize`, `allow-close` e `allow-start-dragging`.
- **Decisões do dono do projeto:** em tela cheia não há barra. No jogo, o vídeo nativo (janela filha acima do WebView2) cobriria os botões, então a barra aparece só com o menu de pausa aberto; ali a faixa de arraste fica acima do fundo do `OverlayDrawer` (z-index 1000001, abaixo dos botões). Só o Tauri, sem plugin novo: perde-se o painel de Snap Layouts ao parar no Maximizar e o menu do sistema no clique direito (Win+setas seguem valendo).
- **Testado na página de teste (porta 1430, 1366×768):** temas `reemu` e `claro` no Início, página do jogo, onboarding, menu de pausa (some no jogo, aparece no menu, some de novo) e tela cheia (sem barra e sem área de arraste).
- **Não verificado (só no app):** bordas de redimensionar, sombra e cantos arredondados do Windows 11 sem a barra nativa (o `shadow` do Tauri diz que no Windows 11 a janela sem decoração tem cantos arredondados), arraste e clique duplo de verdade, e o fechar indo para a bandeja.
- **Fontes:** Tauri 2, [Window Customization](https://v2.tauri.app/learn/window-customization/) e [Configuration](https://v2.tauri.app/reference/config/) (`decorations`, `shadow`; `titleBarStyle` é só do macOS); `tauri-2.13.0/src/window/scripts/drag.js`; `tauri-utils` 2.11.0 (`config/parse.rs`, fusão das configurações por plataforma); Microsoft Learn, [Title bar](https://learn.microsoft.com/en-us/windows/apps/design/basics/titlebar-design) e [Title bar customization](https://learn.microsoft.com/en-us/windows/apps/develop/title-bar) (altura de 32 px, glifos E921/E922/E923/E8BB, área vazia arrastável, elementos semitransparentes com a janela inativa). O painel de Snap Layouts com barra própria não é coberto pela documentação do Tauri.

## 2026-12-13 — Cores: PCEE2 (PlayStation 2), em Vulkan pela rota do filho

- **O que entrou:** `pcee2_libretro` no catálogo como terceira opção de PS2 (o LRPS2 segue o padrão pela ordem). É o PCSX2 v2.9.138 (`ab0b401`) portado ao libretro (WizzardSK/pcee2-libretro, revisão `36de3ed`), GPLv3. Exige uma BIOS em `pcsx2/bios`, a mesma pasta do LRPS2: `bios_required_for_core` passou a exigir o arquivo para os dois, e o Play! segue sem. Conquistas do PS2 e a lista de cores pesados do rewind também o incluem.
- **GPU (aprovado pelo dono do projeto antes de mexer na rota):** a opção do core `pcsx2_renderer` vale `vulkan` (padrão), `parallel-gs`, `opengl` ou `software` (`libretro_core_options.h`). Com Vulkan o core pede `RETRO_HW_CONTEXT_VULKAN` 1.1 e a negociação v2 quando o frontend a tem (`retro_load_game` em `Libretro.cpp`). Como o app só manda ao filho as opções que o usuário mudou (`CoreOptionsRepo::values_for`), uma regra como a do LRPS2 ("só com a opção escolhida") deixaria o padrão fora da rota Vulkan. Entrou `VK_BY_DEFAULT_CORES` em `emu-session`: o PCEE2 vai para a rota Vulkan sem a opção ou com `vulkan`; com outro valor, não. Sem a regra, o teste do anel deu 0 quadros ("frame Vulkan no core-host (bug)"); com ela, o core criou o `VkDevice` no filho pela v2 e o anel entregou 900 quadros sem cópia, 483 com cor (Viewtiful Joe, CHD da biblioteca do dono, só leitura).
- **Caminho do jogo no Windows:** o PCSX2 passa todo caminho absoluto pelo `PathCchCanonicalizeEx` com `PATHCCH_ENSURE_IS_EXTENDED_LENGTH_PATH` (`FileSystem::GetWin32Path`). A Microsoft documenta que a função "does not convert forward slashes (/) into back slashes (\)" e que o prefixo `\\?\` desliga a interpretação do caminho; com `E:/...` a VM não iniciava (`VMManager::Initialize() failed`, sem mensagem). O loader troca `/` por `\` para os cores de `NATIVE_SEPARATOR_CORES` (só o PCEE2), pelo nome da DLL.
- **OpenGL no Windows fica de fora:** o core captura o contexto WGL do ReEmu e cria o próprio, num pbuffer, compartilhado com ele (`GLContextWGL::CreateShared`), e o driver recusa ("Failed to create any shared WGL context version"). O ReEmu cria o contexto com 32 bits de cor, alfa, profundidade e stencil; o PCEE2, com 24 bits e sem profundidade. A documentação do `wglShareLists` diz que os contextos que compartilham "must use an identical pixel format"; a do `WGL_ARB_create_context` lista `ERROR_INVALID_OPERATION` para contextos incompatíveis. **Não verificado:** o core descarta o código de erro do Windows. Mudar o formato do contexto do ReEmu afeta todos os cores em OpenGL e fica para outra rodada.
- **Saves:** memory cards em `<saves>/pcsx2/memcards` (padrão `saves` da opção `pcsx2_memcard_folder`; com a pasta vazia, o core copia os cartões de `<system>/pcsx2/memcards`). Config, cache e logs em `<system>/pcsx2`. O save na nuvem só lê `<system>/pcsx2/memcards`: os cartões do PCEE2 ainda não sobem.
- **Testes:** `core-host --run` em Vulkan (1721 quadros, som, save state "diferente") e por software (804 quadros, 407 com cor, som); anel do app em Vulkan (acima); smoke do catálogo (`REEMU_PS2_GAME`, `REEMU_PS2_BIOS`) com o caminho do jogo em `/`. Testes de unidade da regra Vulkan, da troca de separador e da BIOS.
- **Fontes:** <https://github.com/WizzardSK/pcee2-libretro> revisão `36de3ed` (`pcee2-libretro/Libretro.cpp`, `pcee2-libretro/libretro_core_options.h`, `pcsx2/GS/Renderers/OpenGL/GLLibretro.cpp`, `pcsx2/GS/Renderers/OpenGL/GLContextWGL.cpp`, `pcsx2/VMManager.cpp`, `common/FileSystem.cpp`, `README.md`); `pcee2_libretro.info` de <https://github.com/libretro/libretro-core-info>; <https://docs.libretro.com/library/pcee2/>; `libretro.h` e `libretro_vulkan.h` de <https://github.com/libretro/libretro-common>; Microsoft Learn: [PathCchCanonicalizeEx](https://learn.microsoft.com/en-us/windows/win32/api/pathcch/nf-pathcch-pathcchcanonicalizeex), [Naming Files, Paths, and Namespaces](https://learn.microsoft.com/en-us/windows/win32/fileio/naming-a-file) e [wglShareLists](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-wglsharelists); Khronos: [WGL_ARB_create_context](https://registry.khronos.org/OpenGL/extensions/ARB/WGL_ARB_create_context.txt).

## 2026-12-13 — PCEE2: memory cards com os do LRPS2, paraLLEl-GS e o diagnóstico do OpenGL

- **Memory cards (decisão do dono do projeto):** o PCEE2 passa a usar `<system>/pcsx2/memcards`, a pasta do LRPS2 e a que o save na nuvem lê (`sync::local::PS2_CORE`). O ReEmu passa `pcsx2_memcard_folder=system` quando o usuário não mudou a opção (`core_catalog::APP_OPTION_DEFAULTS`, aplicado ao abrir o jogo em `commands/game.rs`); a lista de opções mostra esse valor como o padrão, e limpar a opção em hardcore volta para ele. Conferido no `core-host --run`: com `system` o core cria `Mcd001.ps2` e `Mcd002.ps2` em `system/pcsx2/memcards` e nada em saves, e uma cópia de um cartão do PCSX2 (`Mcd001.ps2` do RetroBat, só leitura; o original ficou com o mesmo SHA-256) abriu como `Formatted`.
- **paraLLEl-GS:** entrou na regra `VK_BY_DEFAULT_CORES` do PCEE2. Pelo anel do app, com `pcsx2_renderer=parallel-gs`: o core criou instância e device pela negociação v2 e entregou 900 quadros sem cópia, 467 com cor, imagem certa.
- **OpenGL no Windows (diagnóstico):** reproduzido fora do ReEmu com um script `ctypes` que faz o que o core faz (`GLContextWGL::CreateShared`). O formato de pixel não importa: o `wglCreateContextAttribsARB` com `hShareContext` falha com `ERROR_INVALID_OPERATION` (`0xC00710DD`) sempre que o contexto compartilhado está current em outra thread, com o formato do ReEmu ou o do PCEE2, num pbuffer ou numa janela; com ele liberado, funciona. Criar o contexto compartilhado na thread em que o do frontend está current funciona, e depois ele fica current na thread da GS sem tirar o do frontend. O PCEE2 captura o contexto no `context_reset` e cria o da GS na thread da GS, com o do frontend current: é isso que o driver recusa. A correção é no core (criar o contexto no `context_reset` e entregá-lo à GS). Soltar o contexto do ReEmu entre quadros dependeria de corrida e mudaria todos os cores em OpenGL: descartado. A issue no upstream não foi aberta, por decisão do dono do projeto. **Não verificado pela documentação:** a especificação do `WGL_ARB_create_context` não trata do contexto current em outra thread; o comportamento foi medido só no driver NVIDIA 32.0.16.2147 (RTX 3060), sem AMD nem Intel.
- **Fontes:** `pcee2-libretro/libretro_core_options.h`, `pcee2-libretro/Libretro.cpp` (`OnGLContextReset`) e `pcsx2/GS/Renderers/OpenGL/GLContextWGL.cpp` de <https://github.com/WizzardSK/pcee2-libretro> revisão `36de3ed`; Khronos [WGL_ARB_create_context](https://registry.khronos.org/OpenGL/extensions/ARB/WGL_ARB_create_context.txt) (`ERROR_INVALID_OPERATION` para contextos que não podem ser compartilhados) e [WGL_ARB_create_context_robustness](https://registry.khronos.org/OpenGL/extensions/ARB/WGL_ARB_create_context_robustness.txt); Microsoft Learn, [wglShareLists](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-wglsharelists).

## 2026-12-13 — Cores: Cemu (Wii U), com as chaves de disco como arquivo de sistema

- **O que entrou:** `cemu_libretro` no catálogo, para a plataforma `wiiu` que a varredura já reconhecia. É o Cemu portado ao libretro (WizzardSK/cemu-libretro, revisão `290dd22`, Core Info `2.6`), MPL-2.0. Os discos criptografados (`.wud`, `.wux`) precisam das chaves de disco em `system/Cemu/keys.txt` (documentação e `notes` do Core Info). Por decisão do dono do projeto, o arquivo entrou como dependência igual a BIOS e firmware: uma entrada do Wii U em `domain::bios` (subpasta `Cemu`, sem MD5, porque cada usuário tem o seu), que o painel de BIOS importa para o lugar certo. Fica opcional: o Core Info declara `firmware_count = 0`, e `.wua`, `.rpx` e jogos instalados abrem sem as chaves. Nota traduzida em pt-BR, en e es (`bios.notes.wiiu_keys_txt`).
- **GPU (aprovado pelo dono do projeto antes de mexer na rota):** a documentação diz que o padrão de `cemu_gpu_api` é OpenGL, mas o código da revisão declara `Vulkan` (`libretro_core_options.h`), e o ReEmu semeia as opções com o padrão declarado (`install_core_options`); o `core-host` confirmou (`REEMU_HW_OPTION cemu_gpu_api Vulkan`). Em Vulkan o core pede `RETRO_HW_CONTEXT_VULKAN` 1.1 com a negociação v2 (`retro_load_game` em `CemuLibretro.cpp`); entrou em `VK_BY_DEFAULT_CORES`, como o PCEE2: sem a opção ou com `Vulkan`, rota Vulkan do filho; com `OpenGL`, não. Pelo anel do app, sem a opção: o core criou o `VkDevice` no filho pela v2 e entregou 900 quadros sem cópia, 800 com cor, imagem certa (logo da Namco na abertura do Tekken Tag Tournament 2).
- **OpenGL:** pede OpenGL core 4.5 (cai para 4.1) com `SET_HW_SHARED_CONTEXT`. Ao contrário do PCEE2, cria o contexto da thread da GPU no `context_reset`, na thread do frontend, com `wglCreateContext` e `wglShareLists` (`libretro_create_shared_wgl_context`), e só o torna current na thread da GPU depois: é o caso que o driver NVIDIA aceita no diagnóstico do PCEE2. No `core-host --run` com Tekken Tag Tournament 2 (`.wux`, cópia da biblioteca do dono; o original só foi lido): 1198 quadros, 1041 com cor, 1280x720 e som.
- **Saves:** a memória do console (`mlc01`: saves, atualizações e DLC) fica em `<saves>/Cemu/mlc01`, criada na primeira execução; config, cache de shaders, logs e `titles/` em `<system>/Cemu`. Sem save state nem rewind (`retro_serialize_size` devolve 0; o Cemu não serializa a máquina).
- **Testes:** `core-host --run` em OpenGL (acima) e em Vulkan (1145 quadros, som; o `--run` não lê quadros Vulkan); smoke do catálogo (`REEMU_WIIU_GAME`, `REEMU_WIIU_KEYS`); testes de unidade da regra Vulkan, do sistema `wiiu` no catálogo e da entrada `keys.txt`.
- **Fontes:** <https://github.com/WizzardSK/cemu-libretro> revisão `290dd22` (`src/libretro/CemuLibretro.cpp`, `src/libretro/libretro_core_options.h`); `cemu_libretro.info` de <https://github.com/libretro/libretro-core-info>; <https://docs.libretro.com/library/cemu/>; `libretro.h` e `libretro_vulkan.h` de <https://github.com/libretro/libretro-common>; Microsoft Learn, [wglShareLists](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-wglsharelists) e [wglCreateContext](https://learn.microsoft.com/en-us/windows/win32/api/wingdi/nf-wingdi-wglcreatecontext).

## 2026-12-13 — Toque na tela pelo mouse (`RETRO_DEVICE_POINTER`)

- **Pedido do dono do projeto,** para a tela do GamePad do Cemu, com o desenho aprovado antes de mexer em entrada, IPC, loader e compositor. O Cemu lê o toque por `RETRO_DEVICE_POINTER` na porta 0 (X, Y e PRESSED) e o leva à parte da imagem que é a tela do GamePad (`CemuLibretro.cpp`, revisão `290dd22`).
- **Contrato (`libretro.h`):** X e Y em `[-0x7fff, 0x7fff]` sobre a imagem do jogo como ela aparece na tela, seja qual for a escala; fora dela (faixas pretas), vale a borda, e `PRESSED` só é 1 dentro dela. Um toque só (índice 0); outro índice responde 0. `COUNT` está documentado no bloco do touchpad, não no do pointer: responde 0 ou 1 (**não verificado** para o pointer).
- **Captura (Windows, vídeo nativo):** o jogo fica numa janela filha `WS_DISABLED`, que passa o mouse à janela pai, e o WebView2 segue com o teclado. Em vez de tratar mensagens de janela, o pump de vídeo amostra a cada volta: janela do app em primeiro plano (`GetForegroundWindow` contra `GetAncestor(GA_ROOT)`), `GetCursorPos` + `ScreenToClient` + `GetClientRect`, e o botão esquerdo lógico por `GetAsyncKeyState`, que lê o botão físico: com `SM_SWAPBUTTON`, o esquerdo lógico é o `VK_RBUTTON` (Microsoft Learn). Só com o jogo à mostra (`VideoMenu::Playing`); no menu, no load ou sem foco, o toque é solto. Manda só o que mudou. **Não verificado:** as páginas da Microsoft não dizem se essas funções podem ser chamadas fora da thread dona da janela.
- **Onde está a imagem:** o compositor guarda, a cada `render_to_surface`, o retângulo da imagem na surface (`pointer::game_area`): a saída da chain centrada com a meia extensão do `blit_rect` e, com moldura, o `game_rect` dentro da composição. Proporção, escala inteira, preencher e moldura entram; a curvatura de shaders CRT, não. Com rotação, o toque segue a imagem como aparece (**não verificado** contra o RetroArch).
- **Caminho:** `Session::send_pointer` → `ToChild::Pointer` (mensagem nova, sem mexer no `PortInput`) → `core_loader_desktop::pointer()`, lido pelo `input_state`; no core Vulkan in-process, direto. Durante uma partida de netplay o filho descarta o toque (não vai no input sincronizado e dessincronizaria os dois lados). O estado é zerado ao carregar e ao descarregar um core.
- **Dependência:** a feature `Win32_UI_Input_KeyboardAndMouse` do `windows-sys` 0.61, que o app já usa (o `Cargo.lock` não muda).
- **Testes:** mapeamento com tela cheia, faixas pretas e moldura; o envio só do que muda e a soltura sem amostra; a resposta do `input_state` ao pointer. O toque num jogo de verdade fica para o teste no app. Modo `<canvas>`, mouse relativo (`RETRO_DEVICE_MOUSE`) e Linux pendentes (TASKS).
- **Fontes:** `libretro.h` de <https://github.com/libretro/libretro-common> (`RETRO_DEVICE_POINTER`, `RETRO_DEVICE_ID_POINTER_*`); `src/libretro/CemuLibretro.cpp` de <https://github.com/WizzardSK/cemu-libretro> revisão `290dd22`; Microsoft Learn: [GetAsyncKeyState](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getasynckeystate), [GetCursorPos](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getcursorpos), [ScreenToClient](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-screentoclient), [GetSystemMetrics](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getsystemmetrics), [GetForegroundWindow](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getforegroundwindow) e [GetClientRect](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getclientrect).

## 2026-12-13 — Cores: RPCS3 (PlayStation 3), com o firmware como arquivo de sistema

- **O que entrou:** `rpcs3_libretro` no catálogo, para a plataforma `ps3` que a varredura já reconhecia. É o RPCS3 portado ao libretro (WizzardSK/rpcs3-libretro, revisão `3705f6d`, Core Info `v0.0.43-20243`), GPLv2. O catálogo mapeava "PlayStation 3" para `psx`; agora vai para `ps3`. O core exige o firmware `PS3UPDAT.PUP` (`firmware0_opt = false` no Core Info), procurado em `system/rpcs3`, `system` e `system/rpcs3/firmware` (`find_firmware_pup` em `libretro_core.cpp`) e instalado em `rpcs3/dev_flash` no primeiro jogo. Entrou como arquivo de sistema obrigatório do PS3 em Configurações › BIOS, na pasta `rpcs3`, com nota em pt-BR, en e es.
- **GPU (aprovado pelo dono do projeto antes de mexer na rota):** `rpcs3_renderer` declara `vulkan` como padrão (`libretro_core_options.h`), com `opengl` e `null`. Em Vulkan o core pede `RETRO_HW_CONTEXT_VULKAN` 1.2 com a negociação v1 e monta, no `create_device` dela, a cadeia de troca libretro que o renderizador usa; o quadro vai por `set_image`. Sem a regra de rota a sessão mandava o core pela rota OpenGL, o `create_device` não era chamado e o renderizador caía numa superfície de janela própria (`VK_ERROR_SURFACE_LOST` em `swapchain_WSI::init_surface_capabilities`). Com `("rpcs3", "rpcs3_renderer", &["vulkan"])` em `VK_BY_DEFAULT_CORES`, vai pela rota do filho com o anel compartilhado. Em OpenGL pede core 4.6 (cai até 3.3) e desenha num FBO do frontend.
- **Pilha do `reemu-core-host` (aprovado pelo dono do projeto):** na rota Vulkan uma thread do core estourava a pilha no boot (`thread '<unknown>' has overflowed its stack`; `<unknown>` é thread criada fora do Rust). Thread criada com tamanho 0 usa "the default size for the executable" (Microsoft Learn, `CreateThread`), o `/STACK` do linker, que é 1 MB por padrão (Microsoft Learn, `/STACK`). Com o cabeçalho de uma cópia do executável trocado para 8 MiB, o jogo rodou; o `build.rs` do `core-host-desktop` passa `/STACK:8388608` só no alvo Windows MSVC (`cargo:rustc-link-arg-bins`, lido por `CARGO_CFG_TARGET_OS`/`CARGO_CFG_TARGET_ENV`, Cargo Book, "Build Scripts"). É só reserva de endereço; o commit segue em 4 KB. Não verificado: que tamanho o RPCS3 e o RetroArch usam por conta própria.
- **Dados:** HD do console (`dev_hdd0`, com os saves em `home/00000001/savedata`), cache, config e logs em `<system>/rpcs3`. Sem save state (`retro_serialize_size` devolve 0).
- **Testes:** anel do app (`d3d11_zero_copy_frames_flow_through_the_ring`) com The Simpsons Game (ISO, BLUS30065) em Vulkan (900 quadros sem cópia, a tela de título) e em OpenGL (a abertura da Gracie Films); smoke do catálogo (`REEMU_PS3_GAME`, `REEMU_PS3_FIRMWARE`), que confere o firmware instalado e o OpenGL aceito (o `--run` não espera pelo ritmo e o `retro_run` do RPCS3 volta na hora durante o boot, então ali não se contam quadros; e o `--run` cria o device Vulkan ele mesmo, sem a negociação que o RPCS3 precisa, então o Vulkan fica só no teste do anel); testes de unidade da regra Vulkan, do sistema `ps3` no catálogo e da entrada do firmware.
- **Fontes:** <https://github.com/WizzardSK/rpcs3-libretro> revisão `3705f6d` (`libretro_core.cpp`, `libretro_core_options.h`, `libretro_video.cpp`, `VKLibretro.cpp`); `rpcs3_libretro.info` de <https://github.com/libretro/libretro-core-info>; <https://docs.libretro.com/library/rpcs3/>; `libretro.h` e `libretro_vulkan.h` de <https://github.com/libretro/libretro-common>; Microsoft Learn, [CreateThread](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createthread) e [/STACK](https://learn.microsoft.com/en-us/cpp/build/reference/stack-stack-allocations); Cargo Book, [Build Scripts](https://doc.rust-lang.org/cargo/reference/build-scripts.html).

## 2026-12-14 — Barra de título: botões como os do app Xbox

- **Pedido do dono do projeto,** com capturas do app Xbox: minimizar, maximizar/restaurar e fechar iguais aos dele.
- **Glifos de 10 px:** eram 15 px, com base numa leitura errada do app Xbox. Medidos nas capturas pela barra de tarefas (48 epx), em escala 200% e 300%, os glifos do app Xbox têm 10 epx e os botões 46 × 32 epx, como os nossos. O Microsoft Learn ("Title bar") dá a faixa de 32 px e os glifos E921/E922/E923/E8BB, mas não o tamanho do glifo: valor não verificado na documentação.
- **Hover só com o fundo:** o anel de 3 px e o brilho verde do hover global (`index.css`) pegavam qualquer `<button>`, inclusive estes. A classe `reemu-caption` os tira das duas regras.
- **Janela inativa:** a opacidade de 50% valia para o grupo inteiro e apagava o vermelho do Fechar no hover. Agora só os glifos ficam semitransparentes ("All title bar elements should be semi-transparent when the window is inactive", Learn), e o botão sob o cursor fica cheio.
- **Testes:** página de teste na 1430, temas escuro e claro: 46 × 32 px, glifo de 10 px, Fechar com `#C42B1C` e glifo branco no hover, sem `outline` nem `::before`; `tsc -b` e o teste do componente.
- **Fontes:** Microsoft Learn, [Title bar](https://learn.microsoft.com/en-us/windows/apps/design/basics/titlebar-design) e [Segoe Fluent Icons](https://learn.microsoft.com/en-us/windows/apps/design/style/segoe-fluent-icons-font).

## 2026-12-14 — Cores: Vita3K (PlayStation Vita), com os três pacotes do firmware como arquivos de sistema

- **O que entrou:** `vita3k_libretro` no catálogo, para a plataforma `psvita` que a varredura já reconhecia. É o Vita3K portado ao libretro (WizzardSK/vita3k-libretro, revisão `9e0f0fd`, upstream `66ddb35d6`), GPLv2+. O catálogo mapeava "PlayStation Vita" para `psx`; agora vai para `psvita`.
- **Firmware:** o core separa os três `.pup` pelo nome, porque a Sony publica todos como `PSP2UPDAT.PUP`: "preinst" no nome é o pacote preinst (`pd0`), "font" o de fontes (`sa0`) e qualquer outro o firmware do sistema (`vs0`, `os0`) (`pup_kind` em `libretro_installer.cpp`). O Core Info exige firmware e preinst e deixa as fontes opcionais. Entraram em Configurações › BIOS, na pasta `vita3k`: `PSVUPDAT.PUP` (o nome da página oficial da Sony), `preinst.pup` e `font.pup`, com nota em pt-BR, en e es. Os MD5 são os da 3.74 e foram conferidos com o código que as URLs oficiais da Sony trazem: `rel_f2c7b12f…` na página de atualização do sistema, `pre_efd1ef6c…` e `sd_59dcf059…` nos links que o próprio core indica; o preinst e as fontes foram baixados para conferir. Dos arquivos da biblioteca do dono do projeto, o `PSVUPDAT.PUP` é o firmware 3.74 oficial e o `PSP2UPDAT.PUP` é o pacote de fontes 3.73 (instalados pelo core em `vs0` e `sa0`); faltava o preinst.
- **GPU (aprovado pelo dono do projeto antes de mexer na rota):** `vita3k_backend_renderer` declara `auto`, que segue o `GET_PREFERRED_HW_RENDER` (`libretro_init_hw_render` em `libretro_vita3k.cpp`); `Vulkan` e `OpenGL` forçam. Em Vulkan pede `RETRO_HW_CONTEXT_VULKAN` 1.1 e cria o device no `create_device` da negociação v1, com as extensões que o memory mapping usa (`VK_KHR_buffer_device_address`): um device feito pelo frontend não as tem. Com `("vita3k", "vita3k_backend_renderer", &["auto", "Vulkan"])` em `VK_BY_DEFAULT_CORES` ele vai pela rota do filho, onde o ReEmu responde Vulkan e chama esse `create_device`; com `OpenGL`, pela rota OpenGL, com core 4.4.
- **Dados:** cartão de memória emulado (`ux0`, saves em `ux0/user/00/savedata`), partições do firmware, caches e config em `<system>/vita3k`; os dados e shaders embutidos no core são desempacotados lá na primeira carga. Por padrão o jogo roda sem instalar ("Run Without Installing"). Sem save state (Core Info `savestate = "false"`).
- **Testes:** anel do app (`d3d11_zero_copy_frames_flow_through_the_ring`) com o homebrew vitaSnake (GPL-3.0, release v1.5 no GitHub, jogável na lista oficial de compatibilidade de homebrew do Vita3K), numa pasta de sistema com os três `.pup` nos nomes do painel: em Vulkan (900 quadros sem cópia, todos com cor) e em OpenGL (900, 851 com cor), o menu do jogo em 960×544; smoke do catálogo (`REEMU_PSVITA_GAME`), que confere o OpenGL 4.4 aceito e os dados do core (o jogo e o firmware são preparados em segundo plano e o `--run` não espera pelo ritmo); testes de unidade da regra Vulkan, do sistema `psvita` no catálogo e das entradas de BIOS.
- **Fontes:** <https://github.com/WizzardSK/vita3k-libretro> revisão `9e0f0fd` (`vita3k/libretro/libretro_vita3k.cpp`, `libretro_installer.cpp`, `libretro_core_options.h`); `vita3k_libretro.info` de <https://github.com/libretro/libretro-core-info>; <https://docs.libretro.com/library/vita3k/>; página de atualização do sistema do PS Vita da Sony (<https://www.playstation.com/en-us/support/hardware/psvita/system-software/>); <https://github.com/Vita3K/homebrew-compatibility>; `libretro.h` e `libretro_vulkan.h` de <https://github.com/libretro/libretro-common>.

## 2026-12-14 — Cores: xemu (Xbox), com o boot ROM e a BIOS flash como arquivos de sistema

- **O que entrou:** `xemu_libretro` no catálogo, para a plataforma `xbox` que a varredura já reconhecia. É o xemu portado ao libretro (WizzardSK/xemu-libretro, revisão `5bf7ad7` do binário do buildbot; probe `xemu 0.8.136-53`), GPLv2. O catálogo não mapeava "Xbox"; agora vai para `xbox` (e "Xbox 360" fica de fora).
- **BIOS:** o core procura o boot ROM `mcpx_1.0.bin` e a BIOS flash como `Complex_4627v1.03.bin` ou `Complex_4627.bin`, em `system/xemu/` e depois em `system/` (`retro_load_game` em `ui/libretro.c`). Entraram em Configurações › BIOS, na pasta `xemu`, como obrigatórios, com os nomes e os MD5 do `System.dat` do libretro-database (`d49c52a4…` e `39cee882…`) e nota em pt-BR, en e es. O `Complex_4627.bin` da biblioteca do dono do projeto tem o MD5 do `Complex_4627v1.03.bin`. O HD e a EEPROM não entraram no painel: na falta deles o core grava o HD que traz embutido (`xbox_hdd.qcow2`, com o xemu-dashboard) e uma EEPROM nova em `<system>/xemu`.
- **GPU (aprovado pelo dono do projeto antes de mexer na rota):** a opção `xemu_renderer` decide a API, não o `GET_PREFERRED_HW_RENDER` (que o core só registra no log); o padrão declarado é `vulkan`. Em Vulkan o core pede 1.3 pelo `get_application_info` e cria o device no `create_device` da negociação v1, com as extensões e features do renderizador (`xemu_vk_create_device`). Com `("xemu", "xemu_renderer", &["vulkan"])` em `VK_BY_DEFAULT_CORES` ele vai pela rota do filho. Em OpenGL pede core 4.0 com `SET_HW_SHARED_CONTEXT`, e roda: o contexto da thread da emulação funciona com o WGL do driver NVIDIA.
- **Dados:** HD do console com os saves (`xbox_hdd.qcow2`), EEPROM, cache de cada jogo (`xemu/cache/<jogo>.qcow2`) e cache de shaders em `<system>/xemu`. Jogos em XISO (os três da biblioteca já estavam). A documentação diz que não há save state, mas a revisão implementa (`ui/libretro-state.c`: o estado da máquina pelo fluxo de migração do QEMU, com um snapshot interno do cache do jogo); no `core-host --run` a ida e volta restaurou sem ficar idêntica byte a byte. O save state pelo app fica por testar.
- **Testes:** anel do app (`d3d11_zero_copy_frames_flow_through_the_ring`) com Burnout (XISO) em Vulkan (1200 quadros sem cópia, 1123 com cor) e em OpenGL (1200, 1164 com cor), o logo da RenderWare em 640×480; smoke do catálogo (`REEMU_XBOX_GAME`, `REEMU_XBOX_MCPX`, `REEMU_XBOX_BIOS`) em OpenGL, com imagem e o HD criado (o Vulkan fica no teste do anel: o `--run` cria o device ele mesmo, sem a negociação); testes de unidade da regra Vulkan, do sistema `xbox` no catálogo e das entradas de BIOS.
- **Fontes:** <https://github.com/WizzardSK/xemu-libretro> revisão `5bf7ad7` (`ui/libretro.c`, `ui/libretro_core_options.h`, `ui/libretro-state.c`); `xemu_libretro.info` de <https://github.com/libretro/libretro-core-info>; <https://docs.libretro.com/library/xemu/>; `dat/System.dat` de <https://github.com/libretro/libretro-database>; `libretro.h` e `libretro_vulkan.h` de <https://github.com/libretro/libretro-common>.

## 2026-12-14 — Cores: Xenia Edge (Xbox 360), sem teste com imagem

- **O que entrou:** `xenia_edge_libretro` no catálogo, para a plataforma `xbox360` que a varredura já reconhecia (o `.xex` pelo cabeçalho `XEX2`). É o Xenia Edge portado ao libretro (WizzardSK/xenia-libretro, revisão `7835b9e`, a que o binário do buildbot de 2026-12-13 informa no log), BSD. O catálogo não mapeava "Xbox 360"; agora vai para `xbox360`. Sem BIOS (`firmware_count = 0`), então nada entrou em Configurações › BIOS nem nos idiomas.
- **GPU (aprovado pelo dono do projeto antes de mexer na rota):** a opção `xenia_graphics_api` decide a API (`vulkan`, o padrão, ou `d3d12`, só no Windows), não o `GET_PREFERRED_HW_RENDER`. Em Vulkan o core pede `RETRO_HW_CONTEXT_VULKAN`, registra a negociação v1 com `get_application_info` (Vulkan 1.3) e `create_device` (`xenia_vk_create_device`, que cria o device compartilhado e usa o `lock_queue` do frontend), e só lança o jogo no `context_reset` (`retro_load_game` e `vulkan_context_reset` em `libretro/libretro.cpp`). Com `("xenia_edge", "xenia_graphics_api", &["vulkan"])` em `VK_BY_DEFAULT_CORES` ele vai pela rota do filho, onde o loader chama esse `create_device`. Em `d3d12` o core pede `RETRO_HW_CONTEXT_D3D12` (interface v1, `set_texture`); o loader recusa fora do `D3D12_BY_OPTION`, o core registra "RetroArch gave no D3D12 context" e devolve `false` no load. O D3D12 ficou como item da Fase 4 do [roteiro de GPU](ai-context/24-direct3d-por-core.md).
- **Dados:** saves, atualizações (TUs) e DLC em `content/` (como no Xenia avulso), caches, `install/`, `xbl_profilename.txt` e `xenia.log` em `<system>/Xenia-Edge`. Sem save state (Core Info `savestate = "false"`). A opção "Break on Unimplemented Instructions" vem ligada e encerra o frontend numa instrução não implementada (documentação do libretro); ficou como está.
- **Testes, sem imagem:** não havia jogo de Xbox 360 (a pasta `xbox360` da biblioteca está vazia, e as pastas do Xenia avulso só têm configuração), e não se achou homebrew de distribuição livre que rode no Xenia (não verificado). Com um XEX falso (só o cabeçalho), pelo teste do anel (`d3d11_zero_copy_frames_flow_through_the_ring`): "core criou o VkDevice no processo filho (negociação v1, queue family 0)", anel 1280x720 recebido, e o core recusou o lançamento (`LaunchPath failed 0xC0000005`, capturado pelo próprio core, que mostra "Xenia could not start the game - see the log" e segue sem quadros). Pelo `core-host --run`, que cria o device ele mesmo, o core aceita o device do frontend: o smoke do catálogo (`REEMU_XBOX360_GAME`) confere o `SET_HW_RENDER` Vulkan aceito, a negociação v1 registrada e `Xenia-Edge/content` criada, e só relata os quadros com cor. Testes de unidade da regra Vulkan e do sistema `xbox360` no catálogo.
- **Pendentes:** imagem num jogo, controles, saves em `content/`, `.m3u` multidisco, TUs e DLC, D3D12 e Linux x64.
- **Fontes:** <https://github.com/WizzardSK/xenia-libretro> revisão `7835b9e` (`libretro/libretro.cpp`, `libretro/libretro_core_options.h`, `libretro/xenia_edge_libretro.info`); <https://docs.libretro.com/library/xenia_edge/>; `libretro.h`, `libretro_vulkan.h` e `libretro_d3d12.h` de <https://github.com/libretro/libretro-common>.

## 2026-12-14 — Janela: tela cheia aplicada no `setup` no Windows

- **Defeito:** desde a barra de título própria (2cd9575b, `decorations: false` no `tauri.windows.conf.json`), a janela criada já em tela cheia abria com uma faixa de 6 px físicos da área de trabalho no topo (medida numa captura do dono do projeto em 3840×2160), que só sumia ao sair e voltar da tela cheia.
- **Correção:** no Windows a janela é criada fora da tela cheia e entra nela em `system::apply_startup_window_mode`, como faz o F11. As janelas do config, com a webview, são criadas antes do `setup` do app (`tauri::app::setup`, Tauri 2.13). Quem inicia na bandeja volta em tela cheia, como antes. Conferido no app pelo dono do projeto: a faixa sumiu.
- **Não verificado:** a causa dentro do tao 0.38 (tela cheia aplicada logo depois do `CreateWindowExW`, antes da webview, numa janela sem decoração); o código do `WM_NCCALCSIZE` em tela cheia devolve a área cliente inteira.
- **Fontes:** `tauri-2.13.0/src/app.rs` (`setup`), `tao-0.38.0/src/platform_impl/windows/window.rs` (`set_fullscreen`, criação da janela) e `event_loop.rs` (`WM_NCCALCSIZE`).

## 2026-12-14 — Testes em Linux x64 em tarefas ordenadas

- O item único do backlog virou 13 tarefas em ordem (CI e ambiente; instalação e janela; bandeja, notificações e instância única; vídeo e ritmo; BIOS; consoles e portáteis; computadores; arcade e LaserDisc; engines e ports; cores com rota gráfica; pilotos da etapa 6; multiplayer; serviços online), depois de um levantamento no `TASKS.md`, no histórico, no inventário e nos planos de `docs/ai-context/`.
- Entraram os itens de Linux que estavam só nesses documentos: Supermodel, OpenLara, Boom 3, EDuke32, UZDoom, 3D Engine, doukutsu-rs, The Powder Toy, Vircon32, Nuance e Dolphin; o FBO do core no interop `dma_buf`; o piso de glibc com a voz; a tela cheia ao abrir; bandeja, notificações, `reemu://` e instância única; papéis de parede animados; transmissão ao vivo e voz.

## 2026-12-14 — App: pasta atual própria para os cores (`<dados>/cores-cwd`)

- **Defeito:** no `tauri dev` o app reiniciava a cada ~50 s. Ao montar a lista de cores, o app espia cada DLL no próprio processo (`discover_cores` → `peek`: `LoadLibrary`, `retro_get_system_info` e descarga), e o Nuance grava `FlashEEPROM.bin` (2 MiB) na pasta atual ao ser descarregado, pelos destrutores estáticos, mesmo sem `retro_init` (medido com uma cópia da DLL num processo isolado). A pasta atual do `tauri dev` é `apps/desktop/src-tauri`, que o Tauri vigia: a gravação reiniciava o app, que espiava de novo. No app instalado o arquivo ia para a pasta de onde o app foi aberto.
- **Correção:** no `setup`, logo depois de resolver a pasta de dados, o app passa a usar `<dados>/cores-cwd` como pasta atual (`enter_core_cwd`); o `reemu-core-host` a herda. `REEMU_DATA_DIR` relativo vira absoluto antes da troca, em `data_dir` e em `deep_link::early_data_dir` (o guarda de instância única guarda caminhos dessa pasta). `std::path::absolute` ficou de fora por ser da 1.79, acima do MSRV do crate (1.77.2).
- **Conferido no app (`tauri dev`, 2026-12-14):** o `FlashEEPROM.bin` passou a aparecer em `cores-cwd` e o app parou de reiniciar. Enquanto a correção não existia, o ciclo foi interrompido marcando `apps/desktop/src-tauri/FlashEEPROM.bin` como somente leitura (o Nuance descarrega sem erro quando não consegue gravar).
- **Fontes:** documentação da std (`std::env::set_current_dir`: vale para o processo inteiro; `std::path::absolute`: estável desde a 1.79).

## 2026-12-14 — Minha rede, Radar de Criadores e Mensagens: título na barra do topo

- **Pedido do usuário:** nessas três telas a barra do topo mostra o título da página, como Configurações, e a busca de jogos da biblioteca sai; o relógio, os ícones de status e o botão de tela cheia ficam.
- **Como ficou:** `AppShell` troca o `SearchBox` por um `<h1>` com o título (`TOPBAR_TITLES`: `nav.network`, `creatorRadar.title`, `chat.title`) na mesma letra e linha de 32 px do título de Configurações; em Mensagens as dicas do controle (`ButtonHints` "inline") vão ao lado do título, na barra. O `<h1>` de cada página saiu, e o card geral começa em `PAGE_TOP` (116), onde antes ficava o título. O `messageHints` do contexto da casca deixou de existir. Sem a busca do topo em Mensagens, a dica (Y) Buscar também sai lá; em Minha rede e no Radar ela continua, ligada à busca da própria página (`data-local-search`).
- **Conferido no Vite de teste (1920×1080, tema `reemu`):** nas três rotas, Voltar em x=115, y=32; o texto do título começa em x=168 (21 px depois do Voltar), y=34, com 28 px, negrito, Bahnschrift e linha de 30 px, as mesmas medidas do título em `/settings` (o `<h1>` repete o 1 px de borda e os 8 px de padding do `BreadcrumbButton`); card de y=116 a 1048 (932 px, antes começava abaixo do título). Na `/library` a busca continua. `tsc -b` e os 1050 testes do frontend passaram. As dicas de Mensagens na barra dependem da conta conectada e não foram vistas no Vite de teste.
- **Transição:** o título da barra entra com o mesmo fade da página (`useRouteFadeStyles`, exportado de `RouteTransition`: `durationNormal`, `curveEasyEase`), remontado pela rota (`key`); medido no `<h1>` e na página: mesma animação, 0,2 s, `cubic-bezier(0.33, 0, 0.67, 1)`.
- **Configurações com a barra:** a barra deixou de sumir em `/settings`; fica sem Voltar e sem busca (o cabeçalho da página já tem os dois), com tela cheia, controle, rede e relógio. O cabeçalho passa por baixo da barra, então nela só os botões e o status recebem clique (`pointer-events`); medido: o clique em (131, 48) cai no Voltar da página e o da tela cheia cai no botão. O cabeçalho reserva 200 px à direita (os controles medem 134 px sem controle conectado) e o Voltar alinha com a primeira linha do caminho (`alignItems: start`) quando ele quebra, como em Shaders a 1024×768.
- **Base:** o padrão já usado no título de Configurações (`SettingsLayout`) e as regras de `docs/design/console-hub-ux.md` (Voltar explícito, sem padding duplicado); nenhuma API nova do Fluent foi usada.

## 2026-12-14 — "Núcleos" na interface e lista de núcleos mais enxuta

- **Nome:** em pt-BR, "core(s)" virou "núcleo(s)" em todos os textos da interface (aba Configurações › Núcleos, avisos, netplay, BIOS, opções); o espanhol, que já usava "Núcleos" na aba, trocou os ~40 "core" que restavam; o inglês segue "core(s)". Só os valores mudaram: chaves, variáveis `{{core}}` e "Cores de destaque" (de cor) ficaram. Os testes de convite de netplay e de Gerenciar biblioteca acompanharam o texto novo.
- **Texto de introdução:** saiu "com mais de um, o renderizador se escolhe nas opções do core" (e os equivalentes em en/es).
- **Lista de núcleos (pedido do usuário):** a licença saiu da linha e fica só no diálogo de informações; no lugar dela vão os selos de render, e núcleo só por software ganha um selo preto "CPU" (`cores.cpuBadge`), com a borda transparente padrão do `Badge`, como os outros. Sem a coluna de situação: o check ao lado do nome indica instalado, e o botão Atualizar, que há atualização ("instalado" e "atualização disponível" seguem no diálogo). Grade `max(310px, 26%) minmax(0, 1fr) auto`: o nome cabe numa linha até "nSide (Super Famicom Balanced)", os sistemas quebram só entre um sistema e outro e ficam com o resto.
- **Conferido no Vite de teste e no app pelo dono do projeto:** em 1280×720 a lista de sistemas tem 482 a 594 px conforme os botões da linha; a do Mesen 2 (106 caracteres, a mais longa do catálogo) em 2 linhas; nomes e os três selos do Flycast numa linha; em 1920×1080 tudo em uma linha. `tsc -b`, oxlint e os testes de Configurações, idiomas e netplay passaram.
- **Base:** `Badge` do Fluent UI v9 (borda `colorTransparentStroke`, lida em `useBadgeStyles.styles` da `@fluentui/react-badge` 9.5.8); CSS Grid `auto`/`fr`/`max()` (MDN, `grid-template-columns`).

## 2026-12-14 — Testes que esperavam "core" depois da troca por "núcleo"

- **Defeito:** o 6087d641 trocou "core" por "núcleo" nos textos, mas antes do commit só os testes de Configurações, idiomas e netplay foram rodados. Dez testes em `GamePresets`, `RomDetail`, `errors`, `settingsSync` e `CopySettingsDialog` ainda esperavam o texto antigo, e a tarefa "Frontend (lint · build)" do CI da main falhou.
- **Correção:** os testes esperam o texto novo; a suíte completa do frontend (1055 testes) passou. Lição: depois de mexer em texto compartilhado, rodar a suíte inteira.

## 2026-12-14 — Minha rede em uma coluna e abas com o hover igual ao foco

- **Minha rede (pedido do usuário):**
  - os Gamers ficam em uma coluna;
  - o resumo (conectados, online, plataformas) sobe para a linha das abas, à direita, por um portal no cabeçalho do card;
  - a chave de mostrar online fica à direita, logo abaixo;
  - o botão Atualizar não tem ícone.
- **Partidas:** as abas Próximas, Convites e Passadas ficam no centro; o ícone da agenda nos estados vazios tem 64 px.
- **Padding medido** (1366×768): Gamers e busca a 24 px das bordas do card, como em Configurações e Conquistas; as abas na mesma posição que em Conquistas.
- **Abas do app:** a aba selecionada sob o mouse ganha o mesmo preenchimento do foco: cor primária do tema, texto `reemuOnBrand` e sem o traço de baixo (`TAB_STATES` em `styles/xbox.ts`). Medido em `reemu` e `claro`: fundo e texto iguais no hover e no foco. As pílulas `filled-circular` já ficavam iguais.

## 2026-12-14 — Configurações › Emuladores (Núcleos e BIOS)

- **Pedido do usuário:** uma categoria Emuladores com Núcleos e BIOS dentro.
- **Como ficou:**
  - `/settings/emuladores` abre a grade de cards, como Aparência e Sistema;
  - os endereços novos são `/settings/emuladores/nucleos`, `/settings/emuladores/nucleos/:coreId` e `/settings/emuladores/bios`;
  - `/settings/cores`, `/settings/cores/:coreId` e `/settings/bios` redirecionam, por causa dos avisos já guardados;
  - o aviso de atualização de núcleos, os botões de correção dos erros e a página do jogo apontam para os endereços novos;
  - o contador de atualizações aparece no card Emuladores;
  - textos novos: `settings.tabs.emulators` e `settings.desc.emulators`.
- **Conferido no Vite de teste:** os três redirecionamentos e o caminho do topo, "Configurações › Emuladores › Núcleos › mGBA".

## 2026-12-14 — Volta a barra de título do Windows

- **Defeito:** com a barra própria (2cd9575b, `decorations: false`), a janela fora da tela cheia mostrava uma faixa clara no topo e nas bordas.
- **Primeira tentativa:** `shadow: false`. A documentação da opção `shadow` em `tauri-utils` 2.11.0 diz que, no Windows, `true` numa janela sem decoração desenha uma borda branca de 1 px. O dono do projeto conferiu no app e a faixa continuou.
- **Decisão do dono do projeto:** sem solução para a faixa, volta a barra normal do sistema e sai a barra própria.
- **O que saiu:**
  - o `tauri.windows.conf.json`;
  - a entrada em tela cheia forçada no `setup` do Windows (f05152a0);
  - as permissões `core:window:allow-minimize`, `allow-toggle-maximize`, `allow-close` e `allow-start-dragging`;
  - o teste do config do Windows;
  - o `WindowCaption` e o teste dele;
  - a área de arrastar da topbar;
  - a exceção `reemu-caption` do CSS;
  - os textos dos botões da janela.

  A janela volta a ser criada em tela cheia pelo `tauri.conf.json`, como antes de 2cd9575b.

## 2026-12-14 — Gerenciar biblioteca com o cabeçalho fixo

- **Pedido do usuário:** em Configurações › Gerenciar biblioteca, as abas Plataformas e Pastas e os botões ficam fixos enquanto a lista rola, e o Salvar sobe para o lado de "Atualizar biblioteca" e "Limpar tudo".
- **Como ficou:** a página usa o esquema da lista de Núcleos (`useSettingsCatalogStyles`, `paneFixed` no `SettingsLayout`): cabeçalho parado e lista com rolagem própria. O `ManageLibraryHeader` ganhou um `actions` opcional para o Salvar, que aparece só na aba Plataformas; o diálogo da Biblioteca não muda.
- **Conferido no Vite de teste (1366×768):** com 400 px de rolagem, as abas continuam em y=140; o Salvar fica na linha dos botões (y=145) e some na aba Pastas. `tsc -b` e os testes de Configurações passaram.

## 2026-12-14 — Minha rede sem a chave "Mostrar quem está online"

- **Pedido do usuário:** a chave era redundante. Os filtros Todos, Online e Jogando continuam, e o que o gamer está jogando aparece direto no card da lista.
- **O que mudou:** sai a preferência `reemu.network.showOnline` (`useNetworkShowOnline`) e a chave em `Network.tsx`. A presença do Alvanista agora sempre aparece, na lista e no perfil do contato (`ContactProfile.tsx`), e a atualização a cada 60 s só roda com a janela em foco e em primeiro plano. O card mostra o selo Online e, numa linha, "Jogando: <jogo>", a plataforma num `Badge` e a mensagem personalizada (`friendActivity` em `lib/networkCatalog.ts`). O resumo à direita das abas mostra sempre os gamers conectados, os online e as plataformas ativas. A chave `network.showOnlineToggle` saiu dos três idiomas.
- **Conferido:** `tsc -b`; vitest completo 1052/1052; render de `/rede` na porta 1430 com um gamer jogando (Chrono Trigger · SNES · mensagem), um online e um offline, sem nenhuma chave na tela.

- **Mesmo dia, depois:** o resumo de Minha rede virou indicadores no estilo do Radar de Criadores, com ícone, rótulo e número: Gamers conectados, Online agora, Jogando agora e Plataformas ativas (`network.statConnected` nos três idiomas; saem `countTotal` e `countWithOnline`). Os estilos estão em `consoleHub.ts` (`statRow`, `stat`, `statIcon`), usados pelas duas telas. Texto de 13 para 14 px e ícone de 16 para 20 px.
- **Padding do card geral: 24 px em todos os lados** (pedido do usuário). Os cabeçalhos fixos de Minha rede, Radar de Criadores, Conquistas e Rankings passam de 16 para 24 px em cima, com 4 px embaixo, porque os ícones dos botões passavam 3 px e abriam uma barra de rolagem. Nas listas fixas de Configurações, o padding de baixo vai de 0 a 24 px, e o direito desconta o `SCROLLBAR_W` que a lista já reserva (antes o conteúdo ficava a 30 px). Regra registrada em `docs/design/console-hub-ux.md` §2. Medido na porta 1430: topo, esquerda e direita a 24 px em /rede, /radar, /conquistas, /rankings e /settings/biblioteca. A escala de espaçamento do Fluent 2 (`L` = 16 px, `XXL` = 24 px) bate com as medidas da tela; o arquivo de tokens não foi consultado (não verificado na fonte).
- **Resumo visível nas duas abas:** os indicadores saem da aba Gamers (antes iam por `createPortal`) e passam a ser desenhados no cabeçalho das abas (`NetworkStats`), então continuam visíveis na aba Partidas. A consulta dos gamers fica em `useNetworkFriends()`, usado pelo cabeçalho e pela aba Gamers; o React Query compartilha a chave, sem requisição em dobro. Teste novo: `keeps the gamer stats visible on the Partidas tab`. Na porta 1430, os mesmos números aparecem em Gamers → Partidas → Gamers.

## 2026-12-14 — Biblioteca: filtro de plataforma em um card com colunas

- **Pedido do usuário:** o seletor de plataforma abre um card grande com as plataformas em colunas, na largura útil da página. Ele não fica na página inicial: é o botão "Plataforma" da Biblioteca.
- **O que mudou:** o `Menu` com `MenuItemRadio` virou `components/PlatformPicker.tsx`, um `Popover` (`trapFocus`, `autoSize: "height"`). Uma grade `repeat(auto-fill, minmax(200px, 1fr))` traz o número de jogos de cada plataforma, com "Todas as plataformas" como primeiro item comum, sem tamanho nem cor de destaque. A plataforma marcada usa `appearance="primary"` e um check; "Todas", que é o padrão, mostra só o check. Todas as opções levam `aria-pressed`. Ao abrir, o card mede a largura do contêiner da Biblioteca (`widthRef`), o foco vai para a opção marcada e, depois da escolha, volta ao botão (antes ficava na página). O controle e as setas andam pela grade com `lib/focusNav.ts` (`.fui-PopoverSurface`), e B/Esc fecha.
- **Fontes:** guia de uso do Fluent 2 para Menu ("max width of 300 pixels") e Popover ("Popovers can have structured content and interactive components"; `trapFocus` "sets aria-hidden to true on parent elements"), em fluent2.microsoft.design/components/web/react/core/{menu,popover}/usage. Os detalhes de `positioning`, `autoSize` e da volta do foco não estão nessas páginas: não verificado na fonte, só conferido na tela.
- **Conferido:** `tsc -b`; vitest completo 1055/1055 (com o novo `PlatformPicker.test.tsx`). Na porta 1430, com 32 plataformas: o card vai de x=115 a 1319, a mesma largura das prateleiras, em 5 colunas. Com o controle, para baixo, direita e confirmar escolhem a plataforma, o foco volta ao botão e B fecha. Testado nos temas reemu e claro.

## 2026-12-15 — Configurações › Emuladores › BIOS: cabeçalho fixo e filtros numa linha

- **Pedido do usuário:** o texto, a busca e os filtros ficam parados enquanto a lista rola; o "Escanear e importar BIOS" vai para o lado da busca; a chave "Só sistemas da minha biblioteca" usa a aparência padrão do app, menor, ao lado do botão; o contador fica fixo na direita; o texto de explicação fica mais curto.
- **O que mudou:** `SettingsBios.tsx` usa `useSettingsCatalogStyles` (root/header/list), como Gerenciar biblioteca, e o `SettingsLayout` inclui `emuladores/bios` no `fixedCatalog`. A chave passou a ser o `FilterSwitch` (o mesmo de Rankings), que ganhou a prop `disabled`. Aqui ele tem 32 px, como a busca e o botão: `minHeight` de 32 px, sem padding vertical e indicador do `Switch` com margem de 6 px. O contador usa `marginInlineStart: auto`. `bios.intro` foi reescrito nos três idiomas: "Alguns núcleos exigem ou aceitam BIOS e outros arquivos com copyright de seus fabricantes. Importe apenas os arquivos que você possui legalmente. O ReEmu nunca baixa BIOS."
- **Conferido:** `tsc -b`; vitest completo 1055/1055. Na porta 1430: busca, botão e chave com 32 px de altura na mesma linha (x=139, 475 e 672) e o contador terminando em x=1295 (24 px da borda do card). Depois de rolar a lista 800 px, a busca continua em y=180.
- **Chave com o comportamento padrão:** o `FilterSwitch` (BIOS e Rankings) passou a seguir o `ToggleBlock` de `SettingBlock.tsx`. A caixa leva a classe `reemu-block`, então o anel de foco e de hover contorna a caixa inteira e não o switch de dentro (`index.css`). O fundo muda no hover e ao pressionar (`colorNeutralBackground3Hover`/`Pressed`), o cursor vira mãozinha e o indicador fica sem margem. Medido na porta 1430: na BIOS, caixa com 32 px, anel de 3 px no hover e no foco do controle e o A alternando a chave; em Rankings, caixa com 48 px e o anel na caixa.
- **Núcleos:** o contador vai para o fim da linha de filtros, sempre encostado na direita como na BIOS (`count` com `marginLeft: auto`, cor `colorNeutralForeground3`). O "Atualizar todos" fica junto das abas. O `updateAll` de `settingsList.ts` continua, porque `BezelLibrary.tsx` o usa. Medido: os contadores de Núcleos e de BIOS terminam em x=1295.
- **Biblioteca › card de plataformas:** o padding cai pela metade, de 24 para 12 px (`spacingHorizontalM`). O check sai das opções e a selecionada, inclusive "Todas as plataformas", é marcada só pelo fundo primary.

## 2026-12-15 — Plano do Steam Deck no backlog

- **Pedido do usuário:** levantar, na documentação oficial, o que o ReEmu precisa para ter a confirmação oficial de compatível com o Steam Deck e pôr o plano no backlog.
- **O que a documentação diz:** o selo (Verified, Playable, Unsupported, Unknown) vem da revisão da Valve pelo Steamworks, depois da revisão do build. Pelo resumo da página de compatibilidade, o processo vale só para jogos. A Steam aceita software que não é jogo apenas em categorias listadas, e emulador não está entre elas. Os critérios são: controle completo na configuração padrão com o teclado na tela automático; 1280×800 com texto de no mínimo 9 px (12 px recomendado); nenhum aviso de sistema não suportado; e rodar no Proton ou nativo no Linux.
- **O que foi feito:** plano em `docs/ai-context/36-steam-deck.md` e a seção "Steam Deck" no `TASKS.md`: a decisão sobre publicar na Steam (bloqueia o selo), a auditoria em 1280×800, a entrada só pelo controle, o Flatpak, o teste no hardware, a publicação e a revisão.
- **Fontes:** partner.steamgames.com/doc/steamdeck/{compat,recommendations,faq}, steamdeck.com/en/verified e partner.steamgames.com/doc/gettingstarted/{onboarding,appfee}. O mínimo de 9 px e o "só para jogos" vieram de um resumo da página, sem o texto literal: não verificado palavra por palavra.

## 2026-12-15 — Minha rede: indicadores no peso de Núcleos, "Online" em texto e selos na cor da plataforma

- **Pedido do usuário:** os indicadores do topo do card com o tamanho e o peso do texto informativo de Núcleos, mantendo o destaque nos números, e ícones no novo tamanho; o "Online" do cartão do gamer só como texto semibold verde, sem selo; o ícone do controle centrado com o "Jogando"; os selos de plataforma na cor de cada marca; sem contador nos botões de filtro (Todos, Online, Jogando).
- **O que mudou:** `hub.statCompact`/`statIconCompact` em `consoleHub.ts` (usados só em Minha rede; o Radar continua igual): 14 px/20 px regular como o `cores.intro`, número em semibold (600) e ícone de 16 px. O "Online" é um `span` com `colorPaletteGreenForeground1` (a cor do anel do avatar). O ícone do pill "Jogando" ganhou `display: block` e o pill `lineHeight: 16px`. Novo `lib/platformBrand.ts` reconhece a plataforma pelo nome livre do Alvanista e devolve a cor da marca, o texto de maior contraste (WCAG) e um contorno para fundos quase pretos (Steam, Apple, Epic); sem marca conhecida, fica o selo neutro de antes. `network.scopeAll/scopeOnline/scopePlaying` perderam o `{{count}}` nos três idiomas.
- **Fontes das cores:** Simple Icons (`data/simple-icons.json`, que registra a página oficial de cada cor): PlayStation #0070D1, PS3–PS5/PSP/Vita #003791, Steam #000000, Steam Deck #1A9FFF (Steamworks › Branding), GOG #86328A (CD PROJEKT), Epic #313131, Android #3DDC84, RetroAchievements #1065DF, Sega #0089CF, Atari #E4202E, Battle.net #4381C3. Xbox #107C10 vem do Xbox Brand Guidelines (2019, PMS 362). Nintendo #E60012 e Windows #0078D4 não têm guia público acessível: valores de uso corrente, não verificados.
- **Conferido:** `tsc -b`, oxlint e vitest completo 1058/1058 (com `platformBrand.test.ts`). Na porta 1430, nos temas reemu e claro, os indicadores ficam com 14 px/20 px, peso 400, número em 600 e ícone de 16 px; o centro do ícone do controle e o do texto ficam ambos em y=632; o "Online" aparece em verde (rgb 84,176,84 no escuro e 14,112,14 no claro) com peso 600.

## 2026-12-15 — Estados vazios com ícone em primary, fundo das conversas e drawer de notificações

- **Pedido do usuário:** no Radar de Criadores, tirar o ícone do botão Atualizar; o ícone de rede no centro do card maior e na cor primary do tema, e o mesmo em todo estado com esse modelo. Nas Mensagens, um fundo de padrão com ícones do sistema que lembram jogos e contatos, no espírito do WhatsApp Web. No drawer de notificações, "Marcar todas como lidas" e "Abrir no Alvanista" um abaixo do outro, com a altura do "Mostrar apenas não lidas", e o filtro com o mesmo padding nos dois lados.
- **Estados vazios (`EmptyState.tsx`):** o ícone do Fluent no centro fica com 64 px e `--reemuBrandAccent`, sem opacidade, tanto em `icon` quanto em `art` (regra `:has(> .fui-Icon-regular)`). As telas deixaram de passar tamanho e cor no ícone: 47 trocas em Conquistas, Rankings, Minha rede, Mensagens, Partidas, Radar e nos painéis de conquistas e rankings do jogo. As ilustrações de linha (`EmptyArt`: lupa, estrela) continuam iguais (160×120, opacidade 0,85, `--reemuBrandText`), e o tamanho grande (`size="large"`) continua com 160 px.
- **Fundo das conversas (`components/ChatPattern.tsx`):** um `<pattern>` de SVG (W3C SVG 1.1 › Paint Servers › Patterns) com ladrilho de 360 px e 20 ícones `*Regular` do Fluent (controle, joystick, troféu, pessoas, chat, fone, medalha, quebra-cabeça...), girados e em tamanhos variados, em `colorNeutralForeground1` com opacidade de 0,06. Fica num invólucro parado atrás do `role="log"`, então só as mensagens rolam. O desenho é próprio; só a ideia vem do WhatsApp.
- **Drawer de notificações:** `sectionActions` virou coluna, com os botões a 100% e `minHeight` de 42 px, como o filtro. O filtro passou de `3px 4px 3px 16px` para 16 px nos dois lados.
- **Conferido:** `tsc -b` e vitest completo 1058/1058. Na porta 1430: Radar e Mensagens com o ícone de 64 px em primary nos temas reemu e claro; Favoritos com a ilustração sem mudança; fundo cobrindo a área da conversa (819×467) nos dois temas; no drawer, filtro de 371×42 com 16 px de cada lado (até o fim do switch) e botões de 371×42 um abaixo do outro.

## 2026-12-15 — TLS com aws-lc-rs no lugar do ring (junto da #138)

- **Pedido do usuário:** trocar o provedor de criptografia do rustls para o aws-lc-rs junto da atualização da #138 (rustls 0.23.49 e outras), que quebrava o clippy com `-D warnings`.
- **Por quê:** o rustls 0.23.48 marcou `rustls::crypto::ring::default_provider()` como obsoleto, porque o ring não tem troca de chaves pós-quântica. A 0.23.49 põe as chaves pós-quânticas primeiro (fontes: notas de versão do rustls 0.23.48 e 0.23.49 no GitHub). O aws-lc-rs já estava no build pelo `live-publish → str0m → dimpl → rcgen`.
- **O que mudou:** `netplay-transport` (quinn `rustls-aws-lc-rs`, rustls `aws_lc_rs`, rcgen `aws_lc_rs`) e `remote-play` (tokio-rustls e rustls `aws_lc_rs`, rcgen `aws_lc_rs`). `cert.rs` usa `tls_provider()` = `rustls::crypto::aws_lc_rs::default_provider()`. `stun.rs`, `cast.rs` e `moonlight.rs` também passaram para o aws-lc-rs. O `Cargo.lock` tem as versões da #138: rustls 0.23.49, rcgen 0.14.12, tokio 1.54.2, serde 1.0.230, cc 1.14.0 e outras.
- **Build:** o aws-lc-rs fora do modo FIPS precisa de compilador C e, no Windows x86-64, de NASM. Na falta do NASM, a feature `prebuilt-nasm` (ligada pelo `aws_lc_rs` do rustls) usa os objetos pré-montados. CMake e bindgen não são necessários (fonte: requisitos de build do aws-lc-rs no docs.rs/GitHub).
- **Conferido:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -D warnings` e os testes do workspace passaram. `netplay-transport`, `remote-play` e `pc-saves` passaram por inteiro. O `app_lib` passou 1160/1160 com `--test-threads=1`, passou em paralelo sem os testes de GPU (1133) e passou com só os de GPU (27).
- **Travamento que já existia (não é desta troca):** com a suíte inteira do `app_lib` em paralelo, os testes de GPU às vezes travam num deadlock do loader lock dentro do driver da NVIDIA. No gdb, uma thread fica no `nvoglv64!DllMain → LoadLibraryExW`, a `wgpu-hal WGL Instance Thread` também no `DllMain`, os outros testes de GPU em `vulkan-1` → `RtlEnterCriticalSection` e as threads que terminavam em `LdrShutdownThread`. A main sem a troca também travou em 2 de 3 rodadas. O CI não tem GPU NVIDIA e não pega isso.
- **Falta antes do push:** testar de verdade o netplay pela internet, o Moonlight e o Cast, porque a troca de chaves do TLS mudou.

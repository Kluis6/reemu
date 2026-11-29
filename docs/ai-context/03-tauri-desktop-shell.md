# 03 — Tauri Desktop Shell + Surface Nativa

## Objetivo desta etapa

Montar o app Tauri v2 que hospeda a webview React (menu Fluent) e a
surface nativa de renderização do jogo (fora da WebView), com o overlay
de menu sempre sobreposto.

## Decisões relevantes (não renegociar sem discutir)

- **O jogo renderiza fora da WebView**, numa `wl_subsurface` nativa — **padrão
  no Linux/Wayland desde 2026-09-04** (`src/video.rs`; `REEMU_NATIVE_VIDEO=0`
  volta pro `<canvas>`; fallback automático pro canvas se não for Wayland ou o
  attach falhar). O caminho até aqui — 4 tentativas:
  1. `wgpu::Surface` na `wl_surface` do GTK → `Gdk Error 71`.
  2. child window X11 → o backend X11 faz a webview não pintar (código removido).
  3. `wl_subsurface` `place_below` + webview **transparente** → o lado Rust
     funciona, mas o WebKitGTK **não entrega webview transparente** nesse combo
     NVIDIA (bug upstream tauri#14924, sem fix): compositing off → transparente
     vira preto; on → opaca; DMA-BUF renderer on → webview em branco.
  4. ✅ **`wl_subsurface` `place_above` a webview OPACA + esconder no menu**. Sem
     transparência = sem o bug. Jogando, a subsurface (wgpu, zero-cópia) cobre a
     webview; ao abrir o menu o Rust captura 1 frame, esconde a subsurface
     (`attach(None)`) e a webview reaparece com o print borrado (menu de pausa
     estilo RetroArch). Coreografia = máquina de estado `commands::VideoMenu` no
     `reemu-video-pump`. Posição da subsurface = `(0,0)` em fullscreen (o caso
     comum), deslocada pela espessura da CSD em janela (best-effort via
     `inner_position - outer_position`).

  Env do WebKitGTK (`main.rs::configure_webkit_gpu`, Linux): **só no NVIDIA
  proprietário** força `WEBKIT_DISABLE_DMABUF_RENDERER=1` +
  `WEBKIT_DISABLE_COMPOSITING_MODE=1` (compositing on → loop de
  `internallyFailedLoadTimerFired` → tela branca). Em AMD/Intel (Mesa) o
  compositing acelerado fica **ligado** — as animações do frontend rodam na
  GPU em vez da CPU. `REEMU_WEBKIT_COMPOSITING=1|0` força. Detecção de NVIDIA:
  `/proc/driver/nvidia/version`, `/dev/nvidia0`, `__GLX_VENDOR_LIBRARY_NAME`.
  Como a página é **opaca**, o vídeo nativo (subsurface) funciona nos dois casos.
- **O menu Fluent fica sempre sobreposto** (nunca escondido durante
  `MenuFocused`, e mesmo em `GameFocused` a webview continua viva, só sem
  captar input) — não implemente um modelo de "esconder a webview
  inteira" como alternativa.
- **Entrar em `MenuFocused` pausa o core** (emulação + `AudioSink`) — ver
  `domain::focus::FocusManager`. Isso é orquestrado aqui, no shell, porque
  é quem tem visão dos dois lados (core loop + UI).
- O estado de foco (`InputFocus`) é decidido no lado Rust e propagado pro
  React via evento Tauri (`emit("focus-changed", ...)`) — não tente
  decidir foco no lado JS.

## Estado atual (2026-09-04 — `done`, surface nativa é o padrão)

Fechado. O app abre com a webview React, carrega e roda jogos (SNES + N64 +
bezel validados), alterna foco pausando/resumindo o core, e o vídeo sai numa
**`wl_subsurface` nativa** (Linux/Wayland) ou num **`<canvas>`** (fallback):

- **Surface nativa** (`src/video.rs` + `gpu.rs::render_to_surface` +
  `reemu-video-pump` em `lib.rs`) — a shader chain desenha direto na imagem do
  swapchain da subsurface (zero cópia de CPU). Menu de pausa: captura de 1
  frame + `set_hidden` + webview opaca com o print borrado (CSS). Resize/CSD:
  `RunEvent::WindowEvent::Resized` → `VideoSurface::reconfigure`.
- **`poll_frame`** (`commands.rs`) — caminho `<canvas>`: `take_latest_frame()`
  → GPU (etapa 04) ou CPU (`to_rgba8`) → `[w u32][h u32][rgba8…]`. Corpo vazio
  quando não há frame novo. `PlayScreen` roda o loop de canvas só quando
  `native_video_active()` é `false`.
- `FocusController` pausa/resume a `EmuSession` na transição de foco; o único
  gatilho é o comando `toggle_focus` (via hotkey/gamepad/menu), nunca o React.
- Shutdown: `RunEvent::ExitRequested` → `session.unload()` (flush da `.srm`).

Caminho nativo (detalhes de implementação):

## Histórico da surface nativa (2026-08-27)

Spine testável pronto:
- `crates/emu-session` — `EmuSession` roda o core numa thread dedicada
  (`emu-core-loop`), API de comandos (`load`/`set_paused`/`save_state`/...),
  saída por `take_latest_frame()` / `drain_audio()` / `frame_seq()`.
- `FocusController` implementa `domain::focus::FocusManager`: `toggle()`/`set()`
  pausam/resumem a `EmuSession` na transição de foco.
- `apps/desktop/src-tauri/src/commands/` — `AppState` (managed, em `mod.rs`), comandos
  `toggle_focus` (emite `focus-changed`), `load_game`, `current_focus`,
  `session_state`.

Renderer pronto e testado: `crates/video-surface` — `Renderer` wgpu que sobe o
`SoftwareRawBuffer` numa textura e desenha com letterbox. Testado headless
(render p/ textura offscreen + readback). `examples/play.rs` = player standalone
(winit+wgpu+emu-session), roda.

Integração feita: `video-surface::WindowTarget` cria a `wgpu::Surface` de raw
handles; `apps/desktop/src-tauri/src/video.rs` liga na janela; render na thread
principal a cada `RunEvent::MainEventsCleared`. Janela `transparent: true`.

**Linux — resolvido via child window X11**. `wgpu::Surface` Vulkan na
`wl_surface` da janela GTK (com OU sem webview) → `Gdk-Message: Error 71`,
crash: o GTK é dono da submissão de buffer daquela surface. Solução (como
mpv/RetroArch embutidos): sob X11/XWayland, `XCreateSimpleWindow` filha do XID
do GTK + `XLowerWindow` (fica atrás do conteúdo da webview) + `wgpu::Surface`
na child. Implementado em `src/video.rs` (mod `x11`, dep `x11-dl`) +
`video-surface::WindowTarget`. `main.rs` força `GDK_BACKEND=x11` e
`WEBKIT_DISABLE_DMABUF_RENDERER=1` (webkitgtk+XWayland+NVIDIA).

Verificado: child window criada, wgpu Vulkan anexado, `cargo tauri dev
--features dev-autoload` roda sem crash. **Não verificado visualmente** que o
jogo aparece atrás da webview transparente (sem acesso à tela) — o pipeline
está montado.

Windows/macOS: surface direto no handle da janela principal (webview
transparente compõe sobre a camada nativa). Código pronto, não verificado.

O player standalone (`cargo run -p video-surface --example play`) é o caminho
de vídeo puro-Wayland / sem shell.

## Estrutura sugerida

```
apps/desktop/src-tauri/src/
  main.rs
  video_surface.rs     -- cria e gerencia a surface nativa (wgpu)
  focus_manager.rs      -- implementa domain::focus::FocusManager
  game_loop.rs            -- orquestra retro_run + FrameSource + pause/resume
  commands.rs               -- comandos Tauri (#[tauri::command]) expostos ao frontend
```

## Pontos de atenção técnica

- Resize da janela precisa redimensionar a surface nativa em sincronia
  (sem delay de um frame) — trate o evento de resize do Tauri e propague
  pra surface antes do próximo frame ser desenhado.
- Ao pausar (`MenuFocused`), congele o último frame renderizado em vez de
  limpar a tela — evita salto visual feio atrás do menu.
- **Bug reportado 2026-09-12: trocar de ROM/plataforma deixava o último
  frame do jogo anterior "grudado" na tela durante o load do próximo,
  SEMPRE** (não era uma corrida de timing). `Subsurface::set_hidden`
  fazia `attach(None)` + `commit` + `flush` — protocolarmente correto,
  mas detach de buffer sozinho depende do compositor recompor a região
  que a subsurface cobria (ela nasce ACIMA do parent); nem todo
  compositor/driver faz isso de forma confiável.
  - **Tentativa que NÃO FUNCIONOU e foi revertida**: mandar
    `damage_buffer` + `commit` no PARENT (a `wl_surface` da própria janela
    GTK) — quebrou na hora com `Gdk-Message: Error 22 (Argumento
    inválido) dispatching to Wayland display`, porque aquela surface é
    gerenciada pelo GDK e um commit nosso por fora do ciclo dele corrompe
    o estado pendente. **Nunca chamar `commit()`/`damage_buffer()` em
    `self.parent`** — só nos objetos que criamos (`self.subsurface`/
    `self.video`).
  - **Fix tentado (não confirmado em campo ainda)**: em vez de confiar só
    no detach de buffer, `set_hidden(true)` agora TAMBÉM manda a
    subsurface pra trás do parent (`wl_subsurface.place_below`) — mudança
    de ordem de empilhamento é um mecanismo bem mais básico/testado do
    protocolo que "compositor percebe buffer nulo", e com o parent opaco
    na frente o conteúdo dele aparece garantido. Como mostrar deixou de
    ser implícito no próximo present, `Subsurface::show()` (novo,
    `place_above` de volta) precisa ser chamado ANTES de anexar o
    primeiro frame novo — feito no `reemu-video-pump` (`lib.rs`, ramo
    `Playing` quando `hidden` era `true`). Se esquecer de chamar `show()`
    em algum caminho que anexa frame, o jogo volta a rodar mas fica
    invisível (atrás do parent) — checar isso primeiro se aparecer uma
    tela preta/webview presa depois de mexer aqui de novo.
- O comando Tauri que alterna foco deve ser o único ponto de entrada que
  aciona `FocusManager::toggle()` — não deixe o React decidir isso
  diretamente, só solicitar via `invoke`.

## Depende de

`02-core-loader-desktop.md` já funcional (pelo menos o caminho
software-only) — este passo não faz sentido sem um `FrameSource` real
produzindo frames.

## Critério de pronto

- [x] Janela abre com a webview React e, ao carregar um jogo, o vídeo do core
  aparece (surface nativa no Wayland, `<canvas>` no fallback) sem cobrir o menu
  de pausa.
- [x] Alternar foco via hotkey pausa/resume o core de forma perceptível
  (áudio para e volta, frame congela e descongela) — validado com SNES e N64.

Follow-up (não bloqueia): posição da subsurface no rect exato da área de jogo
em janela com CSD (hoje best-effort); verificar o caminho nativo em
Windows/macOS quando houver máquina; medir latência nativo vs. canvas.

## Modo Segundo Plano (System Tray) e `BackgroundRuntime` Agnóstico

O ReEmu suporta operação contínua em segundo plano no System Tray (`src/background.rs` + `src/system.rs`) com consumo proporcional exclusivamente ao que estiver em execução:

- **Preferências e entradas (`SystemPrefs`):**
  - `minimize_to_tray`: recolhe para a bandeja ao minimizar (`_`).
  - `close_to_tray`: intercepta o fechamento da janela (`X` / `Alt+F4`), descarrega qualquer partida aberta com flush seguro de `.srm` + upload assíncrono no Cloud Save e mantém o processo na bandeja; `quit_app` e o item `Sair` da bandeja marcam `explicit_exit` para encerrar de fato.
  - `start_in_tray`: inicia silenciosamente na bandeja (ideal junto ao `autostart`).
  - `enter_tray`: comando Tauri exposto no menu de energia (`PowerMenuDialog`) para enviar o app ao segundo plano usando apenas o controle.
- **Orçamento proporcional via leases RAII (`WorkloadGuard` + `ResourceCaps`):**
  - Nenhum módulo é acoplado a `system.rs`. Qualquer subsistema adquire um lease `bg.acquire(WorkloadSpec::new(kind, title, caps))` declarando apenas as capacidades necessárias:
    - `ResourceCaps::NONE` (repouso): `emu-gamepad`, `reemu-input-bridge`, `reemu-video-pump` (com surface nativa oculta) e `reemu-play-clock` ficam estacionados em `Condvar` (**0 wakeups/s**), e a WebView suspende timers/animações via evento `background-state`.
    - `ResourceCaps::NETWORK_IO` (ex.: passadas de Cloud Save e Catálogo): utiliza apenas tarefas assíncronas do Tokio; GPU, vídeo e controles permanecem estacionados.
    - `ResourceCaps::AUDIO_OUTPUT` (ex.: futuro player de podcasts ou trilha sonora): mantém apenas o pipeline de áudio e controles de mídia ativos na bandeja, com GPU e controles estacionados.
    - `ResourceCaps::CONTROLLER_INPUT` / `ResourceCaps::VIDEO_SURFACE`: acordam os respectivos barramentos apenas se explicitamente exigidos pela carga ativa.
- **Ações dinâmicas na bandeja (`register_tray_action`):**
  - Subsistemas registram ações contextuais no menu do System Tray sem tocar em `system.rs` (hoje `sync.run_now` para Cloud Save; futuramente `podcast.toggle`, `podcast.next`, fila de downloads etc.).


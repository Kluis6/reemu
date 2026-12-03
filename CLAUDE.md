# Instruções do projeto ReEmu

Comece por [`TASKS.md`](TASKS.md) (o que está em aberto) e
[`docs/historico.md`](docs/historico.md) (o que foi feito e por quê). O
contexto de cada etapa está em `docs/ai-context/`.

## Regra geral: documentação oficial antes de trabalhar

**Antes de começar qualquer trabalho, consulte sempre a documentação
oficial do que ele envolve** — DirectX (Direct3D 11/12, DXGI), OpenGL,
Vulkan e qualquer outra API, biblioteca, formato, protocolo ou plataforma
que tenha documentação oficial (libretro, Tauri, wgpu, Fluent 2, React,
SQLite/sqlx, Windows, Linux...). Vale para planejar, implementar e revisar,
e para cada decisão, não só as grandes. Pesquise na internet a documentação
oficial quando ela não estiver no repositório, cite a fonte usada e, se a
documentação não cobrir o caso, diga isso e marque a decisão como não
verificada. A seção abaixo detalha a regra para as APIs gráficas.

## Regra de documentação oficial para APIs gráficas

Sempre que o trabalho tocar DirectX (Direct3D 11/12, DXGI), OpenGL, Vulkan,
WGL, EGL, GLX, wgpu, shaders ou qualquer API de GPU, **consulte a
documentação oficial antes de decidir ou escrever código** — não implemente
de memória. Vale para **cada decisão**
sobre GPU, inclusive as pequenas (um formato de textura, um flag, a ordem de
duas chamadas), não só para as grandes; as fontes de partida indicadas pelo
dono do projeto são <https://www.vulkan.org/> e <https://www.opengl.org/>. Confira nela os valores de
constantes, a ordem das chamadas, os requisitos de sincronização e o que a
especificação garante (ou não) em cada plataforma. Registre no commit ou no
`docs/historico.md` qual documento embasou a decisão.

Fontes oficiais, nesta ordem de preferência:

- **Especificações e extensões Khronos** (OpenGL, OpenGL ES, EGL, WGL, GLX,
  Vulkan): <https://registry.khronos.org/> — ex.:
  `OpenGL/extensions/ARB/WGL_ARB_create_context.txt`,
  `EGL/extensions/EXT/EGL_EXT_image_dma_buf_import.txt`.
- **Vulkan** (a partir de <https://www.vulkan.org/>, indicado pelo dono do
  projeto): especificação em <https://docs.vulkan.org/spec/latest/index.html>,
  Vulkan Guide <https://github.com/KhronosGroup/Vulkan-Guide>, exemplos
  oficiais <https://github.com/KhronosGroup/Vulkan-Samples> e o registro
  <https://registry.khronos.org/vulkan/>.
- **OpenGL** (a partir de <https://www.opengl.org/>, indicado pelo dono do
  projeto): registro com as especificações de OpenGL e GLSL
  <https://registry.khronos.org/OpenGL/index_gl.php>, páginas de referência
  <https://registry.khronos.org/OpenGL-Refpages/gl4/> (e `gl2.1/` para o
  perfil antigo) e o OpenGL Wiki <https://www.khronos.org/opengl/wiki/>.
- **Slang (linguagem de shader)**: <https://shader-slang.org/docs/>
  (indicado pelo dono do projeto) — sintaxe, semântica e compilação de
  shaders Slang para SPIR-V, GLSL, HLSL e WGSL. Para o que o Slang gera,
  confira também a especificação da API de destino (SPIR-V/Vulkan no
  registro Khronos, WGSL na W3C).
- **wgpu**: <https://docs.rs/wgpu> (a versão usada está no `Cargo.lock`) e
  <https://www.w3.org/TR/webgpu/> para a semântica.
- **Windows (WGL, DXGI, Direct3D)** — Microsoft Learn para o contrato da API.
  Em todo trabalho que envolva DirectX 12, consulte o
  [guia oficial de programação do Direct3D 12](https://learn.microsoft.com/en-us/windows/win32/direct3d12/directx-12-programming-guide)
  antes de planejar, implementar ou revisar mudanças.
  Em decisões sobre Direct3D por core, confira também os cabeçalhos oficiais
  do libretro e a documentação ou o código upstream da versão do core.
  Registre a fonte consultada e a versão da interface usada.
  [Direct3D 11](https://learn.microsoft.com/en-us/windows/win32/direct3d11/atoc-dx-graphics-direct3d-11) ·
  [Referências do ReEmu](docs/ai-context/REFERENCES.md#direct3d-11-e-12-no-windows).
- **libretro (HW render, `retro_hw_render_callback`, interface Vulkan)**:
  `libretro.h` e `libretro_vulkan.h` do repositório oficial
  <https://github.com/libretro/libretro-common>.
- **Linux (DRM/GBM/dma_buf)**: <https://docs.kernel.org/gpu/> e as páginas
  de manual do Mesa.

Se a documentação oficial não cobrir o caso, diga isso explicitamente e
marque a decisão como não verificada em vez de apresentá-la como certa.

## Idiomas da interface (pt-BR, en, es)

Texto que aparece para o usuário no frontend passa por `useTranslation()` →
`t('chave')` (react-i18next), nunca fixo no componente. Base em
`packages/app-desktop/src/i18n/`:

- `locales/pt-BR.ts` é a **origem**: chave nova entra aqui primeiro e define
  o formato (`Messages`); `en.ts` e `es.ts` são tipados por ele, então
  esquecer uma chave não compila, e `locales.test.ts` confere as mesmas
  chaves e as mesmas variáveis `{{x}}` nos três.
- As chaves são tipadas (`i18next.d.ts`): `t('chave.errada')` é erro de
  compilação.
- Listas fixas fora do componente guardam a **chave** (ex.: `label:
  "nav.home"`) e traduzem na renderização.
- Idioma: preferência em Configurações › Aparência (`reemu.language`:
  idioma ou `auto`); `auto` segue o sistema; sem correspondência, pt-BR.

## Diretrizes obrigatórias de UX para telas e painéis (Modo Console)

Ao criar ou alterar telas secundárias, hubs ou diálogos (`Minha Rede`,
`Conquistas`, `Radar de Criadores` e futuras rotas sob `AppShell`), siga
sempre [`docs/design/console-hub-ux.md`](docs/design/console-hub-ux.md) e
reutilize `useConsoleHubStyles` (`packages/app-desktop/src/styles/consoleHub.ts`):

- **Superfícies opacas sobre papéis de parede:** nunca use `var(--reemuControlFill)`
  (`8%` de alfa) nem `var(--reemuFillWeak)` direto sobre o fundo da página.
  Use `var(--reemuSurface1)` nos painéis, barras de filtros e cartões, subindo
  para `var(--reemuSurface2)` / `var(--reemuSurface3)` nos elementos internos.
- **Sem padding duplicado:** `AppShell` (`.scroll`) já aplica as margens de TV
  (`PAGE_TOP`, `PAGE_PAD_L`, `SCROLL_PAD_R`, `PAGE_PAD_B`).
- **Retorno e alvos de controle:** toda tela secundária e todo `FullscreenDialog`
  precisam de botão explícito `Voltar` além do `(B)` / `Esc`. Cada cartão de grade
  deve ser um único `<button type="button">` (`interactiveCard`), e buscas locais
  devem marcar `data-local-search=""` no `<SearchBox>` para responder ao `(Y) Buscar`.

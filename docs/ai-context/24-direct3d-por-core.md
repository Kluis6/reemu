# 24 — Direct3D 11 e 12 por core no Windows

**Estado** — Fases 0 e 1 feitas em 2026-12-03; Fase 2 em andamento (PPSSPP aguarda o teste no app). Revisado em 2026-12-03 contra os cabeçalhos
oficiais do libretro, o código libretro de cada core e o Microsoft Learn.
O ReEmu oferece hoje software, OpenGL e Vulkan aos cores. Pedidos de
contexto Direct3D caem em `retro_hw_context_type … não suportado no
desktop` ([loader.rs](../../crates/core-loader-desktop/src/loader.rs)).
Este plano descreve como dar Direct3D 11 e 12 aos cinco cores que o
implementam nas DLLs do Buildbot. O [plano 23](23-direct3d11-ppsspp.md) guarda os detalhes do
piloto PPSSPP.

Isto é mudança estrutural no loader e no caminho de vídeo. Cada fase pede
aviso prévio ao dono do projeto e passa pelo portão de desempenho do
[plano unificado](19-plano-unificado.md).

**Regra de decisão** — Consulte as fontes oficiais antes de cada decisão
de ABI, formato, estado de recurso, sincronização ou compartilhamento.
Para o contrato do frontend, use os cabeçalhos do libretro. Para o
Direct3D e o DXGI, use o Microsoft Learn: em trabalho com D3D12, leia
antes o [guia de programação do Direct3D 12](https://learn.microsoft.com/en-us/windows/win32/direct3d12/directx-12-programming-guide).
Para o comportamento do core, use o upstream na versão da DLL. Marque
como não verificado o que essas fontes não cobrirem
([CLAUDE.md](../../CLAUDE.md)).

## Cores no escopo

Levantamento feito no código libretro de cada projeto (busca pelos
identificadores `RETRO_HW_CONTEXT_D3D*` e `RETRO_HW_RENDER_INTERFACE_D3D*`).

| Core | Sistema | API | Como escolhe o renderizador | Versão da interface | No ReEmu hoje |
| --- | --- | --- | --- | --- | --- |
| **PPSSPP** · `ppsspp_libretro` | PSP | D3D11 | Opção `ppsspp_backend=d3d11` | Negocia v2, aceita v1 | OpenGL ou Vulkan |
| **SwanStation** · `swanstation_libretro` | PS1 | D3D11 (a DLL não tem D3D12) | Opção `swanstation_GPU_Renderer` e `GET_PREFERRED_HW_RENDER` | v1 | OpenGL |
| **Flycast** · `flycast_libretro` | Dreamcast, NAOMI e Atomiswave | D3D11 (`RETRO_HW_CONTEXT_DIRECT3D`, versão 11) | `GET_PREFERRED_HW_RENDER` | v1 | OpenGL ou Vulkan |
| **ParaLLEl PS2** · `pcsx2_libretro` (o catálogo ainda o chama de LRPS2) | PS2 | D3D11 e D3D12 | Opção `pcsx2_renderer` e `GET_PREFERRED_HW_RENDER` | v1 | OpenGL |
| **Dolphin** · `dolphin_libretro` | GameCube e Wii | D3D11 e D3D12 | `GET_PREFERRED_HW_RENDER` | v1 | OpenGL |

Arquivos consultados:

- [PPSSPP `libretro.cpp`](https://github.com/hrydgard/ppsspp/blob/master/libretro/libretro.cpp) e [`LibretroD3D11Context.cpp`](https://github.com/hrydgard/ppsspp/blob/master/libretro/LibretroD3D11Context.cpp);
- [SwanStation `libretro_host_interface.cpp`](https://github.com/libretro/swanstation/blob/main/src/libretro/libretro_host_interface.cpp);
- [Flycast `libretro.cpp`](https://github.com/flyinghead/flycast/blob/master/shell/libretro/libretro.cpp);
- [`main.c` do `libretro/ps2`](https://github.com/libretro/ps2/blob/master/libretro/main.c), hoje o ParaLLEl PS2;
- [Dolphin `Video.cpp`](https://github.com/libretro/dolphin/blob/master/Source/Core/DolphinLibretro/Video.cpp);
- [ParaLLEl PS2 `main.c`](https://github.com/libretro/parallel-ps2/blob/master/libretro/main.c).

Mupen64Plus-Next, ParaLLEl N64, Beetle PSX HW, Kronos, YabaSanshiro,
melonDS DS e Citra não implementam Direct3D e continuam nas rotas
atuais.

**Ressalva** — o levantamento cobre o branch principal de cada projeto.
A [Fase 0](#resultado-da-fase-0-2026-12-03) mostrou o que as DLLs do
Buildbot fazem de fato, e isso corrige a tabela acima em três pontos:
o `pcsx2_libretro` do Buildbot já é o ParaLLEl PS2, a DLL do SwanStation
não tem D3D12 e o Flycast não volta para OpenGL quando o D3D11 é recusado.

## Resultado da Fase 0 (2026-12-03)

**Como foi feito** — `reemu-core-host --run` com `REEMU_HW_TRACE=1` e
`REEMU_HW=d3d11` ou `d3d12`. O loader passou a:

- responder a preferência pedida em `GET_PREFERRED_HW_RENDER`;
- registrar cada `SET_HW_RENDER`, consulta de negociação e
  `GET_HW_RENDER_INTERFACE`;
- **recusar** contextos Direct3D em `SET_HW_RENDER`, como manda o
  `libretro.h` ("`false` if … the frontend can't provide the requested
  rendering API"). Antes o loader aceitava e o load falhava depois.

Foram 60 quadros por modo (padrão, D3D11 e D3D12), com as DLLs do
Buildbot de 2026-12-03 (a do `pcsx2` é de 2026-11-27), jogos da biblioteca
local e uma RTX 3060.

| Core (DLL) | Versão | Opção de renderizador anunciada | Preferência D3D11 | Preferência D3D12 |
| --- | --- | --- | --- | --- |
| `ppsspp_libretro` | `efb77661` | `ppsspp_backend`: auto, opengl, vulkan, d3d11, none | Pede D3D11 11.0. Recusado, segue sem contexto de GPU | Não pede contexto nenhum e segue sem GPU |
| `swanstation_libretro` | `1.0.0 631f0fb` | `swanstation_GPU_Renderer`: Auto, D3D11, OpenGL, Vulkan, Software. **Sem D3D12** | Pede D3D11 11.0. Recusado, segue sem tentar OpenGL | Pede D3D11 11.0, não D3D12 |
| `flycast_libretro` | `f62ddf7` | Nenhuma: só `GET_PREFERRED_HW_RENDER` | Pede D3D11 11.0. Recusado, **`retro_load_game` falha** (sem volta ao OpenGL) | Toma a preferência desconhecida como Vulkan e **cai com acesso nulo** em `retro_vk_context_reset` |
| `pcsx2_libretro` | **ParaLLEl PS2 `v2.0.0-1d3e1a47`** | `pcsx2_renderer`: Auto, OpenGL, D3D11, D3D12, Vulkan, paraLLEl-GS, Software (HW), Software (SW) | Pede D3D11, D3D12 e D3D11. Todos recusados, volta ao OpenGL 3.3 | Pede D3D12 duas vezes e D3D11. Todos recusados, volta ao OpenGL 3.3 |
| `dolphin_libretro` | `2609.0.171+ef51acdf91` | `dolphin_renderer`: só Hardware | Pede D3D11 11.0. Recusado, volta ao OpenGL 3.3 | Pede D3D12 12.0. Recusado, volta ao OpenGL 3.3 |

**O que muda no plano:**

- **ParaLLEl PS2 = `pcsx2_libretro`.** O nome LRPS2 do catálogo está
  desatualizado. O repositório `libretro/parallel-ps2` não tem DLL própria
  no Buildbot, então a Fase 6 deixa de existir e o core entra pela rota do
  `pcsx2_libretro`. O catálogo pode ser renomeado numa etapa à parte.
- **SwanStation só em D3D11.** A DLL distribuída não oferece D3D12. O
  piloto de D3D12 passa para o **Dolphin** e o `pcsx2_libretro`.
- **Flycast é frágil.** Só pode receber preferência D3D11 quando o ReEmu
  de fato aceitar D3D11, e **nunca** preferência D3D12. Na seleção, ele
  precisa de uma regra própria.
- **PPSSPP e SwanStation não voltam sozinhos ao OpenGL** quando o D3D11 é
  recusado: seguem sem contexto de GPU. Ao escolher Direct3D para eles, o
  ReEmu precisa garantir que a rota existe antes de abrir o jogo.
- **Negociação da v2.** Nenhum core consultou a negociação D3D nesta
  sondagem, porque ela só acontece depois que o contexto é aceito
  (`context_reset`). A confirmação de que o PPSSPP pede a v2 fica para a
  Fase 1.
- **Referências de desempenho.** Ainda não medidas. Os 60 quadros da
  sondagem não servem de referência: o SwanStation, o `pcsx2` e o Dolphin
  ainda não tinham entregado imagem nesse trecho. A medição de imagem e
  tempo de quadro na rota atual fica para o início da Fase 1, com cenas
  escolhidas pelo dono do projeto, usando o [roteiro de desempenho](../perf/README.md).

## Contrato libretro

Fontes: [`libretro.h`](https://github.com/libretro/libretro-common/blob/master/include/libretro.h),
[`libretro_d3d11.h`](https://github.com/libretro/libretro-common/blob/master/include/libretro_d3d11.h)
e [`libretro_d3d12.h`](https://github.com/libretro/libretro-common/blob/master/include/libretro_d3d12.h)
(libretro-common `ae22debd`).

**Constantes:**

- contexto: `RETRO_HW_CONTEXT_D3D11 = 7` (alias `RETRO_HW_CONTEXT_DIRECT3D`, com a versão em `version_major`), `D3D10 = 8`, `D3D12 = 9` e `D3D9 = 10`;
- interface: `RETRO_HW_RENDER_INTERFACE_D3D11 = 3` e `D3D12 = 4`;
- negociação: `RETRO_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_D3D12 = 1` e `D3D11 = 2`.

**D3D11 v1** — o frontend entrega device, contexto imediato, nível de
recurso e um ponteiro para `D3DCompile`. O quadro é o shader resource view
que o core deixa no slot 0 do pixel shader ao chamar
`video_refresh(RETRO_HW_FRAME_BUFFER_VALID)`. A v1 só funciona se o
frontend desenhar na mesma thread do core, porque o contexto imediato não
pode ser usado por duas threads ao mesmo tempo.

**D3D11 v2** — o core precisa pedir por negociação. Os dois lados se
revezam no contexto com `lock_context` e `unlock_context`, o core entrega
a textura do quadro com `set_texture` e há um índice de sincronização
para entregar o quadro sem cópia.

**D3D12 v1** — o frontend entrega device, fila, `D3DCompile` e o
`required_state` da textura. O core entrega o quadro com
`set_texture(recurso, formato)`. A v1 não diz quando a textura está pronta
nem quando o core volta a escrever nela. Por isso o frontend precisa
copiá-la antes de `video_refresh` retornar, na thread do core.

**D3D12 v2** — índice de sincronização e
`set_texture_fenced(textura, formato, fence, valor)`: o frontend só lê a
textura depois que a fence atinge o valor.

**Negociação da v2** — o core consulta
`GET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE_SUPPORT`. Se o frontend
responder versão ≥ 1, o core chama `SET_HW_RENDER_CONTEXT_NEGOTIATION_INTERFACE`
com `max_render_interface_version`. O frontend então entrega
`min(máximo do core, o que ele implementa)`. Um frontend que responde 0
mantém todos os cores na v1.

**Consequência para o ReEmu** — só o PPSSPP pede a v2. Implementar a v1
primeiro atende os seis cores. A v2 entra depois, só se as medições
mostrarem ganho.

## Arquitetura

### Onde o Direct3D roda

O core roda no processo filho `reemu-core-host`, como as rotas OpenGL e
Vulkan. O device D3D é do filho e o compositor do app continua em wgpu
sobre Vulkan, sem mudanças.

A captura acontece dentro do `video_refresh`, na thread do core. Isso
atende a regra da v1 do D3D11 (o frontend desenha na thread do core) e a
cópia obrigatória da v1 do D3D12.

### Escolha do adaptador

O device D3D precisa ser criado na **mesma GPU** do compositor Vulkan.
Caso contrário, o compartilhamento sem cópia é impossível.

- O app lê `VkPhysicalDeviceIDProperties::deviceLUID` e passa o LUID ao
  filho ([vk.xml](https://github.com/KhronosGroup/Vulkan-Docs/blob/main/xml/vk.xml)).
- O filho obtém o adaptador com `IDXGIFactory4::EnumAdapterByLuid`
  ([Microsoft Learn](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgifactory4-enumadapterbyluid))
  e cria o device com `D3D11CreateDevice` ou `D3D12CreateDevice` nesse
  adaptador. Passar `NULL` escolhe o primeiro adaptador enumerado, que
  pode ser outro em notebooks com duas GPUs
  ([D3D12CreateDevice](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-d3d12createdevice)).

### `D3DCompile`

As duas interfaces exigem o ponteiro de `D3DCompile`. Carregar
`d3dcompiler_47.dll` com `LoadLibraryW` e resolver `D3DCompile` com
`GetProcAddress`. Sem a DLL, recusar a rota com mensagem clara.

**Não verificado:** se a DLL vem em todas as instalações do Windows 10 e 11
ou precisa ser distribuída junto. Conferir no Microsoft Learn antes da
Fase 2.

### Entrega do quadro, em dois níveis

**Nível 1 — leitura pela CPU (primeira entrega).** Usa o anel de quadros
por memória compartilhada que o software e o readback OpenGL já usam.

- **D3D11:**
  1. Em `video_refresh`, pegar o recurso do SRV no slot 0 com `PSGetShaderResources` (v1) ou a textura de `set_texture` (v2).
  2. Copiar com `CopyResource` para uma textura `D3D11_USAGE_STAGING` com `D3D11_CPU_ACCESS_READ`.
  3. Fazer `Map(D3D11_MAP_READ)` e percorrer as linhas por `RowPitch`, nunca por largura × bytes, porque o runtime pode acrescentar padding.
  4. Usar duas texturas de staging alternadas e `D3D11_MAP_FLAG_DO_NOT_WAIT`, para não travar na cópia que acabou de ser emitida.

  Fontes: [D3D11_USAGE](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ne-d3d11-d3d11_usage) · [D3D11_MAPPED_SUBRESOURCE](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ns-d3d11-d3d11_mapped_subresource) · [D3D11_MAP](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ne-d3d11-d3d11_map).
- **D3D12:**
  1. Em `set_texture`, montar uma command list com barreira de `required_state` para `COPY_SOURCE`, `CopyTextureRegion` para um buffer em heap `D3D12_HEAP_TYPE_READBACK` (layout por `GetCopyableFootprints`) e barreira de volta.
  2. Submeter na fila da interface, sinalizar uma fence e esperar no CPU antes de `Map`, porque `Map` não sincroniza com a GPU.
  3. Respeitar o `RowPitch` do footprint.

  Fontes: [Read back data via a buffer](https://learn.microsoft.com/en-us/windows/win32/direct3d12/readback-data-using-heaps) · [Uploading texture data through buffers](https://learn.microsoft.com/en-us/windows/win32/direct3d12/upload-and-readback-of-texture-data) · [Barreiras](https://learn.microsoft.com/en-us/windows/win32/direct3d12/using-resource-barriers-to-synchronize-resource-states-in-direct3d-12) · [Sincronização multi-engine](https://learn.microsoft.com/en-us/windows/win32/direct3d12/user-mode-heap-synchronization).

**Nível 2 — compartilhamento sem cópia pela CPU (depois de medir o nível 1).**

É o mesmo molde do interop OpenGL → Vulkan
([win_interop.rs](../../apps/desktop/src-tauri/src/gpu/win_interop.rs)),
com uma diferença: aqui quem aloca é o **filho, em D3D**, e o app importa
em Vulkan. O Vulkan sabe importar texturas e fences do D3D. O inverso, o
D3D abrindo memória exportada pelo Vulkan como `OPAQUE_WIN32`, não está
documentado pela Microsoft e fica como não verificado.

- O filho cria um anel de texturas compartilháveis, copia nelas o quadro
  do core pela GPU e passa os handles NT ao app com `DuplicateHandle`.
  - **D3D11:** `D3D11_RESOURCE_MISC_SHARED_NTHANDLE` combinado com
    `D3D11_RESOURCE_MISC_SHARED_KEYEDMUTEX`, que é a combinação recomendada
    desde o Windows 8, com handle de `IDXGIResource1::CreateSharedHandle`.
    A sincronização usa o keyed mutex (`AcquireSync` e `ReleaseSync`) ou,
    no D3D11.4, uma `ID3D11Fence` compartilhada.
    Fontes: [D3D11_RESOURCE_MISC_FLAG](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ne-d3d11-d3d11_resource_misc_flag) · [CreateSharedHandle](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgiresource1-createsharedhandle) · [IDXGIKeyedMutex](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nn-dxgi-idxgikeyedmutex) · [ID3D11Fence::CreateSharedHandle](https://learn.microsoft.com/en-us/windows/win32/api/d3d11_3/nf-d3d11_3-id3d11fence-createsharedhandle).
  - **D3D12:** recurso committed com `D3D12_HEAP_FLAG_SHARED` e fence com
    `D3D12_FENCE_FLAG_SHARED`, com handles de
    `ID3D12Device::CreateSharedHandle`.
    Fontes: [CreateSharedHandle](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-createsharedhandle) · [Shared heaps](https://learn.microsoft.com/en-us/windows/win32/direct3d12/shared-heaps).
- O app importa no Vulkan com `VK_KHR_external_memory_win32`:
  - memória com o tipo de handle `D3D11_TEXTURE_BIT` ou `D3D12_RESOURCE_BIT`;
  - fence com `VK_KHR_external_semaphore_win32` e o tipo `D3D12_FENCE_BIT` (alias `D3D11_FENCE_BIT`);
  - keyed mutex com `VK_KHR_win32_keyed_mutex`.

  Tudo confirmado no [vk.xml](https://github.com/KhronosGroup/Vulkan-Docs/blob/main/xml/vk.xml).
- **A confirmar na especificação Vulkan antes da Fase 5:** os requisitos
  de alocação dedicada, as regras do semáforo importado de fence D3D12
  (binário com `VkD3D12FenceSubmitInfoKHR` ou timeline) e o layout em que
  a imagem chega.
- Qualquer falha de import cai no nível 1 sem travar, como no interop
  OpenGL.

### Seleção pelo usuário e persistência

- `RenderBackend` ganha `Direct3D11` e `Direct3D12`
  ([domain](../../crates/domain/src/core_loader.rs)). É preciso revisar o
  IPC (`core-ipc`), a conversão no banco, os tipos do frontend e o
  diagnóstico. Instalações e configurações existentes ficam preservadas:
  o valor salvo hoje descreve a última rota que o core usou.
- Distinguir três coisas: o que o core **sabe** fazer (detectado no
  primeiro load), o que o usuário **escolheu** e o backend **efetivo** da
  sessão.
- Em Configurações › Cores › core, um seletor "Renderizador" com
  Automático, OpenGL, Vulkan, Direct3D 11 e Direct3D 12, mostrando só as
  opções que o core oferece e que já foram validadas. Os textos passam por
  `t()` nos três idiomas.
- A escolha vira, por core:
  - opção do core no PPSSPP (`ppsspp_backend`), no SwanStation
    (`swanstation_GPU_Renderer`) e no `pcsx2_libretro` (`pcsx2_renderer`);
  - resposta de `GET_PREFERRED_HW_RENDER` no Dolphin e no Flycast (este só
    com D3D11, nunca D3D12).

  A troca vale ao reabrir o jogo. Se a inicialização falhar, o app
  informa a causa e oferece voltar ao renderizador anterior.
- **O padrão de cada core não muda** até a combinação core e API passar
  nos critérios de liberação.

### Dependências

O loader usa hoje só o `windows-sys`, que não traz as interfaces COM do
D3D11, do D3D12 e do DXGI. O caminho natural é o crate `windows`, que já
está na árvore pelo Tauri e pelo wgpu, como dependência direta do
`core-loader-desktop`, só no Windows, com os recursos
`Win32_Graphics_Direct3D11`, `Win32_Graphics_Direct3D12`,
`Win32_Graphics_Dxgi` e `Win32_Graphics_Direct3D_Fxc`.

Isso é uma dependência nova e **precisa da autorização do dono do
projeto** antes da Fase 1. Usar a mesma versão que já está no
`Cargo.lock`.

## Fases

Cada fase termina com um teste e é aprovada pelo dono do projeto antes da
seguinte.

### Fase 0 — Inventário das DLLs (sem código no app)

- [x] Para cada core do escopo, registrar a versão e o commit da DLL do
      Buildbot, as opções de renderizador que ela anuncia e o contexto que
      ela pede no `SET_HW_RENDER` quando o frontend prefere D3D11 e D3D12.
      Feito em 2026-12-03 com `REEMU_HW_TRACE`
      ([resultado](#resultado-da-fase-0-2026-12-03)).
- [ ] Escolher, para cada core, a ROM e a cena de referência e medir a rota
      atual (OpenGL ou Vulkan) para comparação: imagem, tempo de quadro
      p95/p99, CPU e GPU.

### Fase 1 — Base D3D11 no filho

- [x] Tipos FFI de `libretro_d3d11.h`, `libretro_d3d12.h` e da negociação
      em [`d3d_sys.rs`](../../crates/core-loader-desktop/src/d3d_sys.rs),
      só no Windows, com testes de offsets e tamanho no x64.
- [x] `SET_HW_RENDER` aceita o contexto 7 com `version_major` 11 só quando
      a sessão escolheu D3D11 (`REEMU_HW=d3d11`). O 9 (D3D12) segue
      recusado até a Fase 3, que traz o device D3D12.
      `GET_HW_RENDER_INTERFACE` entrega a struct v1. A negociação não é
      respondida, então todos ficam na v1.
- [x] Device D3D11 em
      [`d3d11_context.rs`](../../crates/core-loader-desktop/src/d3d11_context.rs):
      no adaptador do LUID de `REEMU_D3D_LUID` (sem ele, o adaptador
      padrão), níveis 11_1 e 11_0, `D3DCompile` de `d3dcompiler_47.dll`
      carregada só da System32, `context_reset` depois de publicar a
      interface e `context_destroy` antes do `retro_unload_game`. O device e
      a DLL caem depois do `retro_deinit`.
- [x] Captura de nível 1: no `video_refresh`, `CopySubresourceRegion` do
      slot 0 para uma staging do tamanho do quadro; depois do `retro_run`,
      `Map` e leitura por `RowPitch` para RGBA8 compacto, com conversão de
      BGRA e BGRX. A staging é reaproveitada enquanto tamanho e formato não
      mudam. Ainda sem o par de stagings com `DO_NOT_WAIT`.
- [x] Camada de depuração (2026-12-03): `REEMU_D3D_DEBUG=1` cria o device
      com `D3D11_CREATE_DEVICE_DEBUG` e registra as mensagens da
      `ID3D11InfoQueue`. A camada vem com o recurso opcional "Ferramentas
      Gráficas" do Windows (`d3d11_3SDKLayers.dll`).
  - Controle positivo: um `CopyResource` entre texturas de tamanhos
    diferentes gerou 1 mensagem, contada como erro.
  - Teste `d3d11_zero_copy_frames_flow_through_the_ring` com a camada do
    D3D11 no filho e `VK_LAYER_KHRONOS_validation` com
    `VK_KHRONOS_VALIDATION_VALIDATE_SYNC=true` no app (RTX 3060, Tekken):
    1x, 900 quadros pelo anel; 8x, anel 3840×2160, 1.200 quadros. Nenhuma
    mensagem da camada do D3D11 (nem de nível informativo) e nenhum `VUID`
    ou `SYNC-HAZARD` do Vulkan.
  - **Fora da cobertura:** a `ID3D11InfoQueue` só traz mensagens do D3D11.
    As do DXGI (keyed mutex, handles compartilhados) vão para a
    `IDXGIInfoQueue`, que o ReEmu não lê.
  - Fonte: [Software layers](https://learn.microsoft.com/en-us/windows/win32/direct3d11/overviews-direct3d-11-devices-layers).
- **Teste (2026-12-03, RTX 3060):**
  - `reemu-core-host --run` com o PPSSPP `efb77661` e `REEMU_HW=d3d11`: o
    core pede 7 v11.0, consulta a negociação D3D11, recebe a interface v1
    e roda Tekken: Dark Resurrection por 1500 quadros, com 1119 quadros
    com cor, áudio e imagem conferida a olho (`REEMU_RUN_DUMP`).
  - `Map` mais cópia: média de 0,24 ms a 0,30 ms por quadro de 480×270.
    O pior quadro (4,5 a 17 ms) cai na partida.
  - A fumaça do catálogo abre o PPSSPP pela rota D3D11, mas não tem ROM
    de teste de PSP: o jogo rodando só foi conferido no `--run`.
  - Sem `REEMU_HW`, o PPSSPP continua no OpenGL, como antes.
- **Ficou para a Fase 2:** o app passar o LUID do Vulkan e a escolha do
  renderizador ao filho (feito, ver a Fase 2).
- **Não verificado:** se a `d3dcompiler_47.dll` vem com toda instalação do
  Windows 10 e 11. A página de `D3DCompile` no Microsoft Learn só nomeia a
  DLL. Na máquina de teste ela está na System32.

### Fase 2 — D3D11 nos cores, um por vez

Ordem: **PPSSPP → SwanStation → Dolphin → `pcsx2_libretro` → Flycast**.
O Flycast fica por último por não ter volta ao OpenGL (ver a Fase 0). Cada core só
entra depois do anterior estar estável.

- [x] **Base no app (2026-12-03):**
  - O `VkInteropId` que o app manda no `Load` leva o `deviceLUID` do
    Vulkan, só quando `deviceLUIDValid` (a especificação diz que, senão, o
    valor "is poison"). No Windows ele "can be cast to an LUID object" igual
    ao do `IDXGIAdapter1` da mesma GPU
    ([VkPhysicalDeviceIDProperties](https://docs.vulkan.org/refpages/latest/refpages/source/VkPhysicalDeviceIDProperties.html)).
    O filho cria o device D3D11 nesse adaptador. Na RTX 3060 o LUID do
    Vulkan (`0x9fe9`) levou o `EnumAdapterByLuid` à mesma placa.
  - O device D3D11 nasce no `SET_HW_RENDER`. Se falhar (adaptador,
    `d3dcompiler_47.dll`), o core recebe `false`, como o `libretro.h` prevê,
    e segue por outra rota. Antes ele aceitava e falhava depois, e o PPSSPP
    caía no `retro_unload_game` sem ter recebido o `context_reset`.
  - O filho aceita D3D11 quando a opção do próprio core o escolhe, numa
    lista dos cores já validados (`D3D11_BY_OPTION` em `ffi_state.rs`).
    Hoje o PPSSPP (`ppsspp_backend=d3d11`) e o SwanStation
    (`swanstation_GPU_Renderer=D3D11`).
- [ ] **PPSSPP:** passou no teste `ppsspp_d3d11_through_the_session`
      (sessão, IPC e processo filho, com quadro com imagem, pausa, save
      state e duas cargas seguidas). Falta o teste no app: trocar de
      resolução interna, encerrar e trocar de jogo, molduras e shaders.
- [x] **Leitura pela CPU em par de stagings (2026-12-03):** a cópia do
      quadro N vai para uma staging enquanto o `Map` lê a do quadro N-1,
      que a GPU já terminou, com um `Flush` por quadro (o core não chama
      `Present` na v1). No Tekken (RTX 3060, `--run` sem ritmo): em 4x, de
      10,0 para 7,4 ms por quadro; em 8x, de 37,8 para 26,9 ms.
      `REEMU_D3D_READBACK=sync` volta à leitura do próprio quadro.
- [x] **Cópia zero D3D11 → Vulkan (2026-12-03), o nível 2 adiantado da
      Fase 5 a pedido do dono do projeto:**
  - O filho cria um anel de 3 texturas com `SHARED_NTHANDLE` e
    `SHARED_KEYEDMUTEX`, do tamanho e formato da textura do core
    (`R8G8B8A8_UNORM` ou `B8G8R8A8_UNORM`; os outros seguem pela CPU), e
    manda os handles NT (`ToParent::D3d11InteropRequest`). O app duplica
    os handles a partir do processo do filho, importa cada um como
    `VkImage` (`D3D11_TEXTURE_BIT`, alocação dedicada, tipo de memória de
    `vkGetMemoryWin32HandlePropertiesKHR`), fecha o duplicado e responde
    `D3d11InteropReady`.
  - Por quadro, o filho entra no keyed mutex com a chave 0, copia na GPU
    (`CopySubresourceRegion`), sai com a 1 e manda só o slot. O app
    submete um lote que entra com a 1, faz o *acquire* de
    `VK_QUEUE_FAMILY_EXTERNAL`, copia para a textura do anel do wgpu com
    `vkCmdBlitImage` (converte BGRA → RGBA; mesmo tamanho e `NEAREST`, texel
    a texel), devolve a textura ao D3D11 e sai com a 0. Os slots voltam pelo
    mesmo `InteropSlotFree` do interop OpenGL.
  - O device do app pede `VK_KHR_win32_keyed_mutex` quando a GPU tem. Sem
    ela, sem o app (`--run`) ou com `REEMU_D3D_ZERO_COPY=0`, tudo segue
    pela CPU.
  - **Não verificado:** a especificação Vulkan não diz em que layout chega
    o conteúdo escrito pelo D3D11, nem o que acontece quando o
    `pAcquireTimeouts` vence. Usamos `GENERAL` sem transição nos dois
    lados, e o filho solta a chave antes de mandar o quadro.
  - Resultado no Tekken (RTX 3060, teste
    `d3d11_zero_copy_frames_flow_through_the_ring`): 1x, 900 quadros pelo
    anel, nenhum pela CPU; 8x (anel 3840×2160), 1.200 quadros pelo anel,
    `retro_run` médio entre 0,8 e 1,4 ms por quadro, contra 26,9 ms da
    leitura pela CPU. Cores conferidas na imagem lida da chain.
  - Fontes: [D3D11_RESOURCE_MISC_FLAG](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/ne-d3d11-d3d11_resource_misc_flag) · [CreateSharedHandle](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgiresource1-createsharedhandle) · [AcquireSync](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgikeyedmutex-acquiresync) · [ReleaseSync](https://learn.microsoft.com/en-us/windows/win32/api/dxgi/nf-dxgi-idxgikeyedmutex-releasesync) · [VkWin32KeyedMutexAcquireReleaseInfoKHR](https://docs.vulkan.org/refpages/latest/refpages/source/VkWin32KeyedMutexAcquireReleaseInfoKHR.html) · [VkMemoryWin32HandlePropertiesKHR](https://docs.vulkan.org/refpages/latest/refpages/source/VkMemoryWin32HandlePropertiesKHR.html).
- [ ] **SwanStation (2026-12-03):** liberado em `D3D11_BY_OPTION` com
      `swanstation_GPU_Renderer=D3D11`; `Auto` continua em OpenGL.
  - Código conferido (`libretro/swanstation`, `src/core/gpu_hw_d3d11.cpp`):
    pede D3D11 11.0 v1, grava o quadro numa textura `R8G8B8A8_UNORM` do
    tamanho da tela vezes a escala e a deixa no slot 0 do pixel shader antes
    do `video_refresh`; sem quadro novo, chama `video_refresh(NULL)`.
  - `--run` (DLL `1.0.0 631f0fb`, Akuji - The Heartless): com a opção,
    1.288 quadros, 986 com cor, áudio e save state ok, imagem conferida; sem
    a opção, segue em OpenGL.
  - Teste `d3d11_zero_copy_frames_flow_through_the_ring` com
    `REEMU_TEST_D3D_CORE=swanstation_libretro`, a camada de depuração do
    D3D11 e a validação do Vulkan com sincronização: escala 1, 1.200
    quadros pelo anel e nenhum pela CPU; escala 8 (até 5120×3824), 1.200
    pelo anel e 3 pela CPU, nas trocas de tamanho. Nenhuma mensagem das
    duas camadas. O jogo troca o tamanho do quadro entre telas entrelaçadas
    e não entrelaçadas (640×478, 640×472, 512×240), e o anel é recriado a
    cada troca.
  - Comparação com o OpenGL no mesmo teste (opção
    `swanstation_GPU_Renderer=OpenGL`, mesmo jogo, 1.200 quadros, validação
    do Vulkan ligada, sem mensagens). "App" é o tempo médio do app por
    quadro (cópia na GPU e chain):

    | Escala | D3D11: app, quadros pela CPU, tempo total | OpenGL: app, quadros pela CPU, tempo total |
    | --- | --- | --- |
    | 1 | 0,81 ms, 0, 23,8 s | 0,94 ms, 1, 23,7 s |
    | 8 | 8,66 ms, 3, 29,9 s | 10,02 ms, 40, 32,3 s |

    O anel do OpenGL é do tamanho máximo da geometria (8192×4096 em 8x); o
    do D3D11, do tamanho do quadro. Em 8x o OpenGL mandou 40 quadros pela
    CPU nas trocas de tamanho, contra 3. A imagem saiu igual nas duas rotas.
    O SwanStation avisa no OpenGL que falta `GL_EXT/OES_copy_image`.
  - Falta o teste no app: pausar, save state, troca de disco, encerrar e
    trocar de jogo.
- [ ] Dolphin, `pcsx2_libretro` e Flycast: fumaça no catálogo, depois no
      app, com abrir, pausar, trocar de resolução interna, save state, troca
      de disco quando houver, encerrar e trocar de jogo.
- [ ] Seletor "Renderizador". No PPSSPP, no SwanStation e no
      `pcsx2_libretro` a escolha é a opção do core, que o app já mostra nas
      opções de cada core. Dolphin e Flycast escolhem pela resposta de
      `GET_PREFERRED_HW_RENDER` e vão precisar de um seletor do app.
- **Decisão — coluna `render_backend`:** fica como está. O `CHECK` de
  `0001_init.sql` só aceita software, opengl e vulkan, e mudar um `CHECK`
  no SQLite pede recriar a tabela `installed_cores`. Ela é referenciada
  por chaves estrangeiras com `ON DELETE CASCADE`, e apagar a tabela velha
  com elas ligadas dispara as remoções em cascata
  ([SQLite: foreign keys, seção 5](https://www.sqlite.org/foreignkeys.html)). O
  `PRAGMA foreign_keys=OFF`, que evitaria isso, não tem efeito dentro de
  uma transação, e o sqlx roda cada migração dentro de uma.
  O risco não compensa: a coluna só aparece em Configurações › Cores. Uma
  sessão Direct3D grava `NULL` nela.
- [ ] **Pontos de atenção:**
  - **Flycast:** ordenação de transparências, framebuffer completo e VMU.
  - **Dolphin:** um jogo de GameCube e um de Wii.
  - **`pcsx2_libretro`:** tela preta relatada em algumas GPUs na rota D3D11
    ([Libretro Docs](https://docs.libretro.com/library/lrps2/)), BIOS e
    cartões locais.
- **Teste:** cada core passa nos critérios de liberação comparado à sua
  referência da Fase 0.

### Fase 3 — Base D3D12 no filho

Leia antes o [guia do Direct3D 12](https://learn.microsoft.com/en-us/windows/win32/direct3d12/directx-12-programming-guide).

- [ ] Device D3D12 no adaptador do LUID, com fila direta (a que vai na
      interface), command allocator e command list próprios para a cópia,
      fence própria e evento para a espera no CPU.
- [ ] Captura de nível 1 pela cópia `CopyTextureRegion` para o heap de
      readback, com as barreiras partindo e voltando ao `required_state`,
      na thread do core, antes de `video_refresh` retornar (exigência da v1).
- [ ] Camada de depuração, validação na GPU nos testes e DRED configurado
      antes de criar o device, para diagnosticar perda de dispositivo.
      Fontes: [Debug layer](https://learn.microsoft.com/en-us/windows/win32/direct3d12/understanding-the-d3d12-debug-layer) · [DRED](https://learn.microsoft.com/en-us/windows/win32/direct3d12/use-dred).
- **Teste:** o Dolphin roda em D3D12 sem erros da camada de depuração
  nem perda de dispositivo.

### Fase 4 — D3D12 nos cores

Ordem: **Dolphin → `pcsx2_libretro`**.

- [ ] Mesma matriz da Fase 2 para cada core.
- **Teste:** critérios de liberação contra a referência da Fase 0 e contra
  a rota D3D11 do mesmo core.

### Fase 5 — Sem cópia pela CPU (só se as medições pedirem)

- [x] D3D11: feito na Fase 2 (2026-12-03), com keyed mutex — ver lá.
- [ ] D3D12: anel de texturas compartilhadas no filho, import no Vulkan do
      app e sincronização por fence, com retorno automático ao nível 1.
- [ ] Avaliar a v2 no PPSSPP (D3D11) e a v2 do D3D12 nos cores que
      passarem a pedi-la.

## Critérios de liberação de cada combinação core e API

- **Imagem e sessão** — primeiro quadro, resolução e proporção, alpha,
  quadros repetidos, pausa, troca de jogo, save state, save do jogo e
  encerramento. Shaders e molduras do app iguais aos da rota de
  referência. Se o core não aceitar um save state entre renderizadores,
  registrar a limitação.
- **Estabilidade** — sem erros da camada de depuração. Encerramento limpo.
  Perda de dispositivo derruba só o processo filho, com o app aberto e uma
  mensagem clara.
- **Desempenho** — tempo de quadro p95/p99, quadros perdidos, áudio, CPU e
  GPU medidos com o [roteiro de desempenho](../perf/README.md). A medição
  começa na NVIDIA disponível e depois vai para AMD e Intel, incluindo GPU
  integrada. Se a rota D3D não for competitiva com a atual, ela fica como
  opção experimental com o motivo registrado.
- **Sem regressão** — software, OpenGL e Vulkan continuam iguais.

## Fontes

- **libretro:** [libretro.h](https://github.com/libretro/libretro-common/blob/master/include/libretro.h) · [libretro_d3d11.h](https://github.com/libretro/libretro-common/blob/master/include/libretro_d3d11.h) · [libretro_d3d12.h](https://github.com/libretro/libretro-common/blob/master/include/libretro_d3d12.h).
- **Direct3D 12:** [Guia de programação](https://learn.microsoft.com/en-us/windows/win32/direct3d12/directx-12-programming-guide) · [D3D12CreateDevice](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-d3d12createdevice) · [OpenSharedHandle](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device-opensharedhandle) · [Multi-adapter](https://learn.microsoft.com/en-us/windows/win32/direct3d12/multi-engine).
- **Direct3D 11:** [D3D11CreateDevice](https://learn.microsoft.com/en-us/windows/win32/api/d3d11/nf-d3d11-d3d11createdevice) · [OpenSharedResource1](https://learn.microsoft.com/en-us/windows/win32/api/d3d11_1/nf-d3d11_1-id3d11device1-opensharedresource1) · [Contextos imediato e diferido](https://learn.microsoft.com/en-us/windows/win32/direct3d11/overviews-direct3d-11-render-multi-thread-render).
- **DXGI:** [EnumAdapterByLuid](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgifactory4-enumadapterbyluid).
- **Vulkan:** [vk.xml](https://github.com/KhronosGroup/Vulkan-Docs/blob/main/xml/vk.xml), com os tipos de handle D3D11 e D3D12, `VK_KHR_win32_keyed_mutex` e `deviceLUID`.

# Qualidade e desempenho dos shaders nativos do ReEmu

**Status** `backlog` · 2026-11-24 · [Tarefa principal](../../TASKS.md#vídeo--gpu)

## Estado atual

O ReEmu oferece os presets WGSL `plain`, `crt` e `lcd` e distribui o port do
AMD FidelityFX CAS em Slang. Os quatro funcionam sem baixar o pacote de
shaders. A mesma tela também oferece atalhos para efeitos do pacote, como
CRT Guest, NTSC, xBR, ScaleFX, FSR e NIS. Esses efeitos servem de referência
visual e de regressão para futuras mudanças no caminho compartilhado.
[Presets nativos e curados](../../apps/desktop/src-tauri/src/gpu/presets.rs) ·
[CAS embutido](../../apps/desktop/src-tauri/src/bundled_shaders.rs)

| Preset | Implementação | Oportunidade |
|---|---|---|
| `plain` | Um passe de cópia em resolução de origem. O blit final da superfície usa filtro linear. | Medir a eliminação da cópia intermediária em casos simples. Testar uma opção de escala nítida para pixel art, incluindo escala fracionária. |
| `crt` | Filtro horizontal de três amostras na origem. Segundo passe com escala fixa de 3× por eixo, scanlines, máscara RGB, vinheta e compensação de brilho. | Ajustar scanlines à escala do conteúdo e ancorar a máscara nos pixels físicos do retângulo do jogo. Evitar filtrá-la de novo e verificar cintilação, moiré e estouro em altas luzes. |
| `lcd` | Um passe em 2× por eixo, com amostragem vizinho mais próximo, grade, transformação tonal e ganho fixo. | Fazer a grade sobreviver à amostragem e ao redimensionamento. Preservar paleta e legibilidade em telas pequenas. |
| `curated:cas` | Um passe na resolução da origem, cinco leituras por pixel, aproximação de gama 2,0 e nitidez ajustável. | Revisar a conversão de cor de acordo com a entrada e limitar halos em textos e bordas. Manter o caso principal de nitidez sem ampliação. |

O CRT gera 9 pixels no segundo passe para cada pixel do quadro recebido.
Uma entrada de 1280×720 vira um alvo de 3840×2160, mesmo se a imagem for
exibida em 1080p. Os dois alvos RGBA8 totalizam aproximadamente 35,2 MiB
de armazenamento lógico nesse exemplo. O valor exclui entrada, composição
e superfície e serve para dimensionar o trabalho, sem estimar tempo de GPU
ou tráfego de memória real. [Escala dos presets](../../apps/desktop/src-tauri/src/gpu/specs.rs) ·
[Renderização dos passes](../../apps/desktop/src-tauri/src/gpu/chain.rs) ·
[Blit final](../../apps/desktop/src-tauri/src/gpu/surface.rs)

No LCD, com a imagem alinhada e o passe em 2×, as duas amostras por eixo
caem nas fases 0,25 e 0,75 de cada texel. Ambas ficam além do limite de 0,12
usado em `smoothstep`, de modo que a grade fica neutra nesse caso. No CAS,
o teste atual valida a matemática do port com uma imagem em cinza, útil
como referência para ampliar a cobertura a cores saturadas, sombras e
transições de alto contraste. [WGSL dos presets](../../apps/desktop/src-tauri/src/gpu/presets.rs) ·
[Slang do CAS](../../apps/desktop/src-tauri/shaders/cas/cas.slang) ·
[Testes de GPU](../../apps/desktop/src-tauri/src/gpu/tests.rs)

O diagnóstico `REEMU_PERF` cobre cadência, tempo observado na CPU, espera
da superfície e perdas de quadro. A referência existente da RTX 3060
inclui CRT Guest, um efeito externo. A primeira entrega deve medir os
presets nativos individualmente. A prévia usa uma instância de
`FrameProcessor` separada, quatro quadros e uma leitura para PNG. Seu
tempo de resposta precisa de uma medida própria. [Roteiro de captura](../perf/README.md) ·
[Prévia nativa](../../apps/desktop/src-tauri/src/commands/shader_preview.rs)

## Etapas em backlog

### 1. Medir o estado atual

- [ ] Capturar `plain`, `crt`, `lcd` e CAS sobre as mesmas sequências
  determinísticas. Cobrir entradas de 160×144 e 320×240, um core 3D com
  escala interna e saídas a 1080p e 4K. Registrar resolução da origem e do
  retângulo exibido, GPU, driver, backend, Hz, SDR/HDR e escopo do preset.
- [ ] Reaproveitar `REEMU_PERF` e o relatório atual. Medir GPU por passe e
  no blit final via `TIMESTAMP_QUERY` quando o dispositivo oferecer a
  capacidade. Converter os ticks com `Queue::get_timestamp_period` e ler
  resultados em buffers rotativos, sem bloquear a fila de apresentação.
  Nos dispositivos sem a capacidade, registrar tempo de CPU, cadência e
  perdas e indicar que a duração na GPU está indisponível.
  [Consultas por passe no wgpu](https://wgpu.rs/doc/wgpu/struct.RenderPassTimestampWrites.html) ·
  [Período dos timestamps](https://wgpu.rs/doc/wgpu/struct.Queue.html#method.get_timestamp_period)
- [ ] Registrar sessões repetidas de pelo menos 60 s após aquecimento.
  Publicar p50, p95 e p99 da GPU, ritmo e perdas de quadros, custo na CPU,
  tamanho dos alvos e tempo da primeira e das próximas prévias. Usar a
  RTX 3060 de referência e uma GPU integrada, como Intel ou AMD. Quando
  houver contador disponível, registrar memória e consumo como medições
  distintas do cálculo lógico dos alvos.

### 2. Estabilizar a imagem do CRT

- [ ] Criar uma variante leve para comparar com o CRT atual. Calcular a
  fase da scanline nas linhas da fonte e a máscara de fósforo no espaço
  do retângulo final. Usar cobertura de pixel ou derivadas de coordenadas
  contínuas para atenuar detalhes em escala fracionária ou reduzida.
  Comparar redimensionamento, rotação, conteúdo 240p/480i, se o core
  expuser essa distinção, e fontes 3D de maior resolução.
  [Derivadas em WGSL](https://www.w3.org/TR/WGSL/#derivative-builtin-functions) ·
  [Amostragem e escala Libretro](https://docs.libretro.com/development/shader/slang-shaders/)
- [ ] Comparar um passe final integrado à apresentação com uma variante
  que mantém o filtro horizontal em baixa resolução. Medir ambas a
  1080p e 4K. Testar duas amostras bilineares do filtro horizontal apenas
  para o caso de alinhamento que reproduz os pesos 0,25/0,50/0,25. A
  qualidade da máscara e o custo medido decidem a configuração.
  [Amostras bilineares combinadas](https://developer.nvidia.com/gpugems/gpugems2/part-iii-high-quality-rendering/chapter-20-fast-third-order-texture-filtering)
- [ ] Avaliar controle de scanlines, máscara e brilho. Comparar rampas e
  altas luzes em SDR e HDR. Diferenciar a variante com efeitos mais caros
  pela escolha do usuário e pelo orçamento medido.

### 3. Melhorar LCD, escala e CAS

- [ ] **LCD.** Fazer a grade pela distância simétrica à borda do texel,
  com cobertura estimada no pixel de saída. Atenuá-la onde o retângulo
  exibido tiver resolução insuficiente. Conferir a presença da grade em
  2× exato e estabilidade com escala fracionária, janela e tela cheia.
  Comparar contraste de leitura e cores de Game Boy, GBC e GBA.
- [ ] **Escala.** Comparar vizinho mais próximo em escala inteira e
  filtragem consciente do texel em escala fracionária. Usar texto fino,
  barras, diagonais e movimento lento. Conferir proporção, letterbox,
  molduras e rotação antes de expor a opção ao usuário.
  [Regras de filtragem Libretro](https://docs.libretro.com/development/shader/slang-shaders/)
- [ ] **CAS.** Mapear a codificação da textura de origem, o formato dos
  alvos e a apresentação final SDR/HDR. Validar conversão de ida e volta
  ao linear sem duplicá-la para texturas sRGB. Cobrir pretos, cores
  saturadas, halos e os extremos de nitidez. Registrar diferenças em
  relação ao port atual antes de trocar o padrão. Se houver protótipo de
  ampliação, limitar ao intervalo documentado pela referência adotada.
  O cabeçalho original define até 4× na **área**.
  [Integração AMD CAS](https://gpuopen.com/manuals/fidelityfx_sdk/techniques/contrast-adaptive-sharpening/) ·
  [Referência `ffx_cas.h`](https://github.com/GPUOpen-Effects/FidelityFX-CAS/blob/master/ffx-cas/ffx_cas.h) ·
  [Formatos de textura WebGPU](https://www.w3.org/TR/webgpu/#texture-formats)

### 4. Reduzir trabalho por quadro e na prévia

- [ ] Medir a cópia de `plain`, o `BindGroup` criado no blit a cada
  quadro e a reconstrução dos grupos quando muda o slot de entrada.
  Prototipar reutilização conforme a identidade dos recursos e um blit
  direto para o caminho sem efeito. Conferir invalidação por resize,
  troca de preset, HDR e recuperação de surface. Preservar recursos
  intermediários quando a leitura seguinte depende deles, incluindo
  composição, feedback, histórico, captura e canvas.
  [Validação WebGPU](https://www.w3.org/TR/webgpu/) ·
  [Custo dos anexos de renderização, Khronos](https://docs.vulkan.org/samples/latest/samples/performance/render_passes/README.html)
- [ ] Medir compilação, desenho, cópia para CPU e compressão da prévia
  separadamente. Para presets sem histórico ou feedback, testar o menor
  número de quadros necessário ao readback. Reusar a prévia por preset,
  cena, parâmetros e tamanho, com limite de memória. Coalescer pedidos
  de sliders e manter o resultado mais recente, reaproveitando o debounce
  existente. Preservar o aquecimento necessário aos efeitos temporais.
- [ ] Validar a equivalência entre a prévia e a tela do jogo no mesmo
  tamanho e modo de cor. Comparar recortes em escala de pixel e uma
  sequência curta em movimento para revelar cintilação.

### 5. Validar e preparar a entrega

- [ ] Comparar lado a lado as sequências de pixel art, texto, movimento
  diagonal, 3D e rampas de cinza. Registrar perda de detalhe, moiré,
  cintilação, halos, alteração de paleta e clipping, incluindo escala
  inteira e fracionária. Para caminhos equivalentes, usar comparação de
  pixels com tolerância explícita. Para efeitos com aparência nova,
  revisar também movimento e legibilidade no tamanho real.
- [ ] Executar a matriz no Windows com cores de software, OpenGL e Vulkan.
  Conferir janela, tela cheia, moldura, rotação, SDR/HDR, captura, pausa,
  troca de jogo e resolução dinâmica. Usar alguns presets do pacote com
  múltiplos passes e feedback para cobrir o caminho compartilhado.
  A matriz Linux está no [backlog de Linux x64](../../TASKS.md#testes-em-linux-x64).
- [ ] Manter os IDs e parâmetros persistidos por padrão, plataforma e
  jogo ao oferecer uma variante nova. Se os resultados justificarem mais
  de um nível de qualidade, usar controles Fluent UI 2 com i18n, opção
  explícita de escolha e navegação por controle. Testar recuperação com
  `plain` se a GPU rejeitar o preset escolhido.

### 6. Aprender com o pacote `slang-shaders` (2026-12-20)

A revisão do pacote baixado (2.698 `.slangp`) serve para **aprender técnicas
e melhorar os shaders que o ReEmu já tem**, não para trocá-los. Só os
arquivos com licença de domínio público declarada no cabeçalho entram no app
como estão; o resto (boa parte é GPL, e o ReEmu é MIT) é só leitura.

#### 6.1 Presets de domínio público embutidos (feito em 2026-12-20)

Copiados sem mudança para `apps/desktop/src-tauri/shaders/` e listados como
curados com `bundled: true`: funcionam sem baixar o pacote. Todos estão no
`docs/shaders/working-presets.txt`, e o teste
`bundled_public_domain_presets_render` roda cada um na GPU.

| Preset (id) | Origem no pacote | Para que serve |
|---|---|---|
| `sharp-bilinear` | `pixel-art-scaling/shaders/sharp-bilinear-simple.slang` | pixel nítido em escala não inteira |
| `sharp-shimmerless` | `pixel-art-scaling/shaders/sharp-shimmerless.slang` | o mesmo, sem cintilar ao rolar |
| `crt-lottes` | `crt/shaders/crt-lottes.slang` | CRT de passe único |
| `gba-color`, `gbc-color`, `nds-color`, `psp-color` | `handheld/shaders/color/<x>-color.slang` | cor da tela do portátil |

Os de cor usam só o passe da matriz de cor: o passe de LUT do pacote depende
de imagens auxiliares e do `reshade/shaders/LUT/multiLUT.slang`, sem licença
declarada.

#### 6.2 O que aprender para os shaders do ReEmu

Leitura de referência (não copiar código GPL): `crt-lottes` e `crt-easymode`
(CRT), `sharp-bilinear-simple` e `sharp-shimmerless` (escala), `lcd-grid-v2`,
`lcd1x` e os `gameboy*` (LCD), `rca_sharpen` e `fsr` (nitidez).

- [ ] **`crt`: trabalhar em luz linear.** Hoje o passe 2 aplica `pow(col,
  1.15)` direto sobre o sRGB e mistura scanline e máscara nesse espaço. Os
  CRTs do pacote convertem para linear no começo e voltam para sRGB no fim, o
  que deixa a transição das scanlines mais suave e mantém as cores.
- [ ] **`crt`: scanline que varia com o brilho.** Hoje a scanline é um
  `sin²` fixo de 30%. No `crt-lottes` e no `crt-easymode` o feixe é uma
  gaussiana cuja largura cresce com o brilho do pixel: partes claras ficam
  cheias e as escuras mostram a linha, como num tubo de verdade.
- [ ] **`crt`: máscara e scanlines no pixel da tela.** Hoje o passe 2 roda em
  3× fixo e o blit final reescala com filtro linear, o que gera moiré e borra
  a máscara. Rodar o passe final no tamanho de saída (`scale_type =
  viewport`, como o `crt-lottes`) e calcular a máscara pela coordenada do
  pixel de saída. Isso também tira o alvo de 3×, que custa 35 MiB a partir
  de 1280×720 de entrada (ver "Estado atual").
- [ ] **`crt`: compensar o brilho sem estourar.** Hoje há um ganho fixo de
  1,25 seguido de `clamp`, que queima as altas luzes. Compensar pela perda
  média da máscara e da scanline, como os CRTs do pacote fazem com os
  parâmetros de brilho da máscara.
- [ ] **`crt`: filtro horizontal melhor.** Trocar o filtro de 3 amostras
  (0,25/0,5/0,25) por um kernel com nitidez ajustável (a técnica de
  `hardPix` do `crt-lottes`), que separa melhor pixels vizinhos de cores
  diferentes.
- [ ] **`plain`: escala nítida.** Aplicar a técnica do `sharp-bilinear`:
  amplia na maior escala inteira e só interpola a borda de cada texel. Avaliar
  se vira o comportamento do `plain` ou uma opção ao lado dele, já que o
  `sharp-bilinear` embutido cobre o caso enquanto isso.
- [ ] **`lcd`: grade no pixel da tela.** Hoje a grade roda em 2× e fica neutra
  quando as amostras caem nas fases 0,25 e 0,75 (ver "Estado atual"). Os LCDs
  do pacote calculam a distância até a borda do texel em pixels de saída e
  desenham a grade com largura fixa em pixels da tela, então ela aparece em
  qualquer escala.
- [ ] **`lcd`: cor da tela por portátil.** Usar a mesma ideia das matrizes de
  `handheld/shaders/color`: aplicar a cor da tela do aparelho (em luz linear)
  dentro do `lcd`, escolhida pela plataforma do jogo.
- [ ] **CAS: limitar halos.** Comparar com o `rca_sharpen` e o RCAS do `fsr`,
  que limitam a nitidez pelo mínimo e máximo dos vizinhos e têm redução de
  ruído; usar isso para evitar halos em texto e bordas duras (etapa 3).
- [ ] **Medir antes e depois** com as cenas da prévia e a etapa 1, e comparar
  lado a lado com a referência do pacote que inspirou cada mudança.

#### 6.3 Varredura do pacote como ferramenta

Leitor corrigido em 2026-12-20 com base na varredura (dos 239 presets sem
imagem, 236 carregam; 97 dão imagem certa):

- comentários (`//` e `/* */`) são apagados antes de procurar `uniform
  sampler2D`, que pegava palavras como `parameter` e `iChannel1`;
- `#define NOME outro_nome` é resolvido ao classificar o sampler
  (`PastSampler`, `NNEDI3_PREV_TEXTURE`); o GLSL continua com o nome
  declarado. O manual do GLSL não trata disso: **não verificado em
  documento**;
- LUT `.jpg`/`.jpeg` lido com `zune-jpeg` 0.5.17 (MIT/Apache-2.0/Zlib),
  saída RGBA conforme <https://docs.rs/zune-jpeg/0.5.17>;
- preset recusado chama `queue.submit([])`: a documentação de
  `Queue::write_texture` do wgpu 31 diz que a memória de staging só é
  liberada depois da próxima submissão. Sem isso, ~170 recusas seguidas com
  LUTs de 3840×2160 (`scanline-classic`) esgotavam a memória.

Variáveis do diagnóstico ignorado `field_preview_black_presets`:
`REEMU_SHADER_DIR`, `REEMU_SHADER_FILTER`, `REEMU_SHADER_EXCLUDE`,
`REEMU_SHADER_LIST` (arquivo com um caminho relativo por linha) e
`REEMU_DIAG_OUT` (TSV). Ele imprime a memória do alocador a cada preset.

- [ ] Transformar o diagnóstico da prévia (compila, gera imagem, brilho, alfa
  e tempo por preset) num teste de campo do repositório e usar o resultado
  para ampliar os atalhos curados com presets rápidos (ex.: `fxaa` e `smaa`,
  16 a 200 ms na prévia numa amostra), esconder ou marcar na biblioteca o que
  não compila no caminho wgpu e regerar o `known_issues.txt`. Falta nele o
  `bezel/Mega_Bezel/Presets/Base_CRT_Presets/MBZ__0__SMOOTH-ADV-GLASS__GDV-NTSC.slangp`,
  que derrubou a GPU numa RTX 3060 em 2026-12-20. Rodar o Mega Bezel com o
  app fechado.

## Critérios de aceite

- A melhora visual deve aparecer nas capturas e nas sequências da matriz.
  CRT e LCD devem conservar texto legível e padrões estáveis na escala
  fracionária. CAS deve passar o teste existente e os novos casos de cor.
- Aplicar o [portão de desempenho do projeto](19-plano-unificado.md#portão-de-desempenho)
  e o [relatório de comparação](../perf/README.md), incluindo p99 de
  cadência, perdas e áudio. Como meta inicial sujeita à primeira medição,
  buscar acréscimo de até **1 ms no p95 de GPU** sobre `plain` para a
  variante leve em 1080p na GPU integrada escolhida. Registrar o resultado
  correspondente a 4K e validar à parte cada variante mais cara.
- Registrar a documentação oficial e a versão da API usadas em cada
  mudança. A revisão da integração inclui os recursos do `wgpu 30.0.2`
  fixado no `Cargo.lock` e os limites do dispositivo real. A especificação
  e os exemplos de Khronos e W3C descrevem contratos e técnicas. Ganhos de
  desempenho dependem da medição no ReEmu.
  [Regra do projeto](../../CLAUDE.md#regra-de-documentação-oficial-para-apis-gráficas) ·
  [Capacidades wgpu](https://wgpu.rs/doc/wgpu/struct.Features.html)

## Evidência desta análise

No Windows com Vulkan, passaram os testes existentes da prévia 2D/3D com
CRT, do CAS contra a referência CPU do port e do mapeamento SDR para HDR
em scRGB. Eles fornecem uma verificação funcional. Tempos por preset,
quantificação de artefatos e a matriz de hardware ficam na etapa 1.
[Testes de GPU](../../apps/desktop/src-tauri/src/gpu/tests.rs)

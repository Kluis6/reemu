# 37 — Apps para TV: Android TV / Google TV e loja da LG (webOS)

**Status:** planejamento (2026-12-20). Nada implementado a partir deste doc.
Onde este plano conflita com o [`11-android-port.md`](11-android-port.md), vale
este; as correções estão na seção 3.

**Regras que valem para todo o plano:**

- Documentação oficial antes de cada decisão (`CLAUDE.md`). O que a
  documentação não cobre está marcado **não verificado** e listado na seção 9.
- Mudança estrutural em core, Vulkan ou OpenGL exige aviso ao dono do projeto
  antes de começar (as fases 4 e 5 mexem nisso).
- Cada fase fica local até o dono do projeto testar e aprovar.

## 1. Objetivo

Levar o ReEmu para as TVs, com foco em **Android TV / Google TV**, e publicar o
cliente para **TVs LG (webOS)** na loja da LG (LG Apps / LG Content Store), com
as telas funcionando bem em qualquer tamanho de TV, só com o controle remoto
ou um gamepad.

## 2. Estado atual (levantado no código em 2026-12-20)

### Android

- Nada implementado. A etapa 11 está `todo`, adiada pelo dono do projeto em
  2026-08-30 (`TASKS.md`).
- O workspace já reserva os nomes `crates/core-loader-mobile` e
  `apps/mobile/src-tauri`, comentados em `Cargo.toml`.
- O app desktop já compila a lib como `cdylib` (`apps/desktop/src-tauri/Cargo.toml`)
  e tem `#[cfg_attr(mobile, tauri::mobile_entry_point)]` em `lib.rs`;
  `tauri.conf.json` tem um bloco `bundle.android` só com `debugApplicationIdSuffix`.
  Ou seja: o esqueleto do Tauri para Android existe, mas nunca foi gerado
  (`gen/android` não existe) nem testado.
- O desktop roda cada core num **processo filho executável**
  (`crates/core-host-desktop`, `reemu-core-host`) e fala com ele por IPC
  (`crates/core-ipc`). Esse desenho não passa direto para o Android (seção 4.2).
- Hoje um Android TV já pode jogar pelo PC: o servidor LAN de
  `crates/remote-play` serve o cliente web `/tv` e responde como host
  compatível com Moonlight (`docs/ai-context/30-streaming-cast-appletv.md`).
  Nenhum dos dois foi validado num aparelho Android TV real.

### LG webOS (`apps/webos`)

- Cliente de transmissão feito no PR #126 (mesclado em 2026-12-10): o jogo roda
  no ReEmu Desktop e a TV mostra o vídeo (WebRTC H.264 60 fps, com reserva fMP4
  MSE e JPEG) e manda o controle. Web app empacotado (`.ipk`, `com.reemu.tv`,
  versão `0.1.0`), JavaScript sem framework (~1,7 mil linhas em `app/app.js`),
  pt-BR, en e es, Magic Remote, Voltar `461`, teclas coloridas, gamepad pela
  Gamepad API, vários PCs salvos, descoberta na rede e pareamento por PIN.
- Instalação só pelo **Developer Mode** (sessão com prazo; apps somem quando ela
  expira) ou pelo Homebrew Channel. **Não está na loja da LG.**
- O que falta para a loja está na seção 6.3.

## 3. Correções no plano do doc 11 (com fonte)

O doc 11 decidiu distribuir fora da Google Play com `targetSdkVersion` 28,
"para evitar a restrição de `dlopen()`". As fontes oficiais dizem outra coisa:

| Ponto | O que a fonte diz | Efeito no plano |
|---|---|---|
| Android 10 (target 29+) | Proíbe `execve()` em arquivos do diretório do app ("W^X") e recomenda carregar só código embutido no APK. Sobre `dlopen()`, só proíbe alterar na memória um `.so` aberto e esperar que a mudança vá para o disco (ex.: `.so` com *text relocations*). **Não proíbe** `dlopen()` de um `.so` baixado. [Behavior changes 10](https://developer.android.com/about/versions/10/behavior-changes-10) | O motivo do target 28 não se sustenta para `dlopen`. Mas o **processo filho executável** do desktop esbarra no `execve()` (seção 4.2). |
| Android 14 (target 34+) | "Safer dynamic code loading": arquivos carregados dinamicamente precisam ser só leitura; os exemplos são DEX/JAR/APK, a página **não fala de `.so`**. [Behavior changes 14](https://developer.android.com/about/versions/14/behavior-changes-14) | Marcar o `.so` baixado como só leitura antes de carregar, por precaução (**não verificado** que se aplica a nativos). |
| Target mínimo instalável | Android 14 recusa instalar target < 23; Android 15 recusa target < 24. [14 all](https://developer.android.com/about/versions/14/behavior-changes-all), [15 all](https://developer.android.com/about/versions/15/behavior-changes-all) | O piso do doc 11 ("não ir abaixo de 23") sobe para **24**. |
| Google Play, target | Apps de Android TV novos e atualizações: target **API 34** ou mais (desde 31/08/2025). [Play Console Help](https://support.google.com/googleplay/android-developer/answer/11926878) | Target 28 = fora da Play. |
| Google Play, código baixado | "an app may not download executable code (such as dex, JAR, .so files) from a source other than Google Play". Exceção só para código em VM/interpretador (ex.: JavaScript num WebView). [Device and Network Abuse](https://support.google.com/googleplay/android-developer/answer/16559646) | Baixar cores do buildbot é **proibido na Play**, qualquer que seja o target. |
| Qualidade de TV na Play | App Bundle obrigatório (TV-G1); 64 bits e páginas de 16 KB desde 01/08/2026 (TV-G6); `minSdk` ≤ 31 (TV-PS). [TV app quality](https://developer.android.com/docs/quality-guidelines/tv-app-quality) | Cores embutidos precisam sair em `arm64-v8a` com alinhamento de 16 KB. |
| Tauri | Android mínimo 7.0 (SDK 24); NDK 28+ gera binários com 16 KB, senão `-Wl,-z,max-page-size=16384`. [Google Play](https://v2.tauri.app/distribute/google-play/), [Mobile plugins](https://v2.tauri.app/develop/plugins/develop-mobile/) | `minSdk` 24 a 31 atende Tauri e Play. |

**Conclusão:** "fora da Play" deixa de ser uma escolha neutra. Num Google TV o
caminho normal de instalação é a Play; fora dela o usuário precisa instalar o
APK por conta própria (quanto isso é difícil em cada aparelho é **não
verificado**). A distribuição volta a ser uma decisão do dono do projeto (tarefa 0.2).

## 4. Opções para o Android TV e tradeoff

### 4.1 As opções

| | A. Moonlight (já existe) | B. Cliente de TV próprio | C. App nativo (emula na TV) |
|---|---|---|---|
| O que é | O usuário instala o Moonlight da Play e joga pelo host Moonlight do ReEmu | Casca Android com WebView rodando o mesmo cliente do webOS (`/tv`) | O ReEmu inteiro no Android: Tauri + React + `core-loader-mobile` |
| Precisa de PC ligado | Sim | Sim | Não |
| Esforço | Validar e documentar | Baixo a médio | Muito alto |
| Hardware da TV | Indiferente (só decodifica vídeo) | Indiferente | Decisivo: TV boxes têm 2 a 4 GB de RAM ([Google TV Streamer](https://store.google.com/us/product/google_tv_streamer_specs?hl=en-US): 4 GB; Chromecast com Google TV 4K: 2 GB) |
| Play Store | Sem publicação nossa | Sem código nativo baixado: cabe na política | Só com cores embutidos (seção 4.3) |
| Experiência ReEmu | Lista de jogos do Moonlight, sem a interface do ReEmu | Interface do ReEmu para TV, igual à da LG | Completa, sem PC |
| Reaproveitamento | Host já pronto em `remote-play` | Mesmo cliente da LG; mantém um só cliente de TV | Frontend React e lógica Rust; troca vídeo, áudio, input e carga de core |
| Risco técnico | Baixo (falta validar no aparelho) | Baixo (Gamepad API e foco no WebView da TV: **não verificado**) | Alto: vídeo nativo sob o WebView, processo do core, GPU fraca, cores pesados |

### 4.2 Por que o app nativo é caro

- **Processo do core.** O desktop isola o core num executável filho; no
  Android, a partir do target 29, `execve()` de arquivo do diretório do app é
  proibido (seção 3). Saídas: rodar o core num processo separado do próprio app
  (serviço com `android:process`, falando por JNI e memória compartilhada) ou no
  mesmo processo, perdendo o isolamento contra crash. É mudança estrutural de
  core: **exige aviso** e um spike (tarefa 4.3). Nenhuma das duas foi verificada.
- **Vídeo.** No Tauri Android o WebView é o conteúdo da activity; a
  documentação do Tauri não cobre pôr uma `SurfaceView` com o jogo embaixo ou em
  cima do WebView (spike 4.2).
- **GPU.** TV boxes usam GPUs de entrada; cores HW (PS1 HW, N64, PSP, Dreamcast)
  e os shaders de várias passadas podem não fechar 60 fps. Portão de desempenho
  por sistema em aparelho real (tarefa 4.6) antes de prometer qualquer sistema.
- **Cores na Play.** Cores precisam ir dentro do App Bundle (sem download), em
  64 bits e 16 KB, com revisão de licença de cada um. Alguns cores têm licença
  não comercial (ex.: snes9x, Genesis Plus GX); distribuir embutido numa loja
  pede revisão caso a caso (**não verificado**).
- **Armazenamento.** ROMs em pendrive ou pasta compartilhada pelo Storage Access
  Framework; TV boxes têm pouco espaço (8 a 32 GB).

### 4.3 Distribuição do app nativo (decisão 0.2)

| Canal | Cores | Prós | Contras |
|---|---|---|---|
| Google Play | Só embutidos no AAB | Instalação normal na TV, atualização automática | Catálogo fixo; licença de cada core; revisão de TV da Play |
| Play Feature Delivery | Um módulo por core, baixado pela Play | Catálogo maior sem baixar de fora | A página oficial não diz se módulos podem levar `.so` nem fala de TV: **não verificado** |
| APK por fora (GitHub) | Buildbot, como no desktop | Catálogo completo, mesmo fluxo do desktop | Instalação manual na TV; sem atualização pela Play |

### 4.4 Recomendação

Fazer em fases, do barato para o caro:

1. **Agora:** validar o Moonlight no Android TV (A) e fazer o **cliente de TV
   próprio** (B), compartilhado com o webOS. Entrega rápido, cabe na Play e não
   depende do hardware da TV.
2. **Em paralelo:** preparar a interface React para TV (seção 5). Isso ajuda o
   desktop em TV hoje e é pré-requisito do app nativo.
3. **Depois, com portão:** o app nativo (C) só começa depois dos spikes da fase
   4 em aparelho real e da decisão 0.2. Primeiro só cores de software de 8 e 16
   bits.

## 5. Responsividade em todas as telas

### 5.1 O que as fontes pedem

- **Android TV:** desenhar em **960 × 540 dp** (MDPI, 1 px = 1 dp) com recursos
  pensados para 1080p; margem de overscan de 5%: 48 dp nas laterais e 27 dp em
  cima e embaixo. A mesma página também cita 58 × 28 dp e diz que a maioria das
  TVs modernas não tem mais overscan ([Layouts](https://developer.android.com/design/ui/tv/guides/styles/layouts)).
  Paisagem sem tarja, nada cortado nas bordas, fundo opaco em tela cheia
  (TV-LO, TV-OV, TV-TR), tudo pelo D-pad (TV-DP), sem depender do botão Menu
  (TV-DM), Voltar leva à tela inicial do Android TV (TV-DB) e nunca funciona como
  liga/desliga ([TV app quality](https://developer.android.com/docs/quality-guidelines/tv-app-quality),
  [Controllers](https://developer.android.com/training/tv/get-started/controllers)).
- **LG webOS:** web app em 1920 × 1080 (padrão) ou 1280 × 720, sem UHD para web
  app ([appinfo.json](https://webostv.developer.lge.com/develop/references/appinfo-json)).
  O self-checklist recomenda botão de pelo menos 75 × 75 px e texto de pelo
  menos 20 px em 1920 × 1080 (50 × 50 e 14 px em 1280 × 720), estado de seleção
  em todo objeto e indicação de carregamento sem tela preta
  ([App self-checklist](https://webostv.developer.lge.com/distribute/app-self-checklist)).

### 5.2 O que muda no ReEmu

- `lib/uiScale.ts` escala a partir de 1280 × 720 lógicos; abaixo disso o zoom
  para em 1 e a tela se reorganiza (doc 18, etapa 3). Num Android TV 1080p o
  WebView provavelmente mostra **960 × 540 px de CSS** (densidade 2): o app
  entraria no modo "janela pequena" em vez de escalar como numa TV 1080p.
  **Não verificado**: nenhuma página oficial diz o viewport do WebView em TV
  (tarefa 3.1 mede). Proposta, a confirmar: no modo TV, calcular o zoom pela
  resolução física (viewport × `devicePixelRatio`), para a TV ficar igual ao
  desktop em 1080p.
- A margem de TV (0, 2,5% ou 5%) já existe; no Android TV o padrão passa a 5%
  até a medição mostrar que o aparelho não tem overscan.
- Telas que não fazem sentido na TV saem do menu no Android:
  `pc-game/:gameKey`, `settings/jogos-pc` e o que depender de janela de PC.

### 5.3 Matriz de auditoria (vale para o cliente de TV e para o app React)

- **Tamanhos:** 960 × 540 (dp do Android TV), 1280 × 720 (TV 720p e opção da
  LG), 1920 × 1080 (padrão da LG), cada um com margem de 0 e 5%.
- **Entrada:** só D-pad (cima, baixo, esquerda, direita, OK, Voltar, Home),
  gamepad (A confirma, B volta), ponteiro (Magic Remote; no Android,
  `android.software.leanback.supports_touch`).
- **Temas:** um claro e um escuro.
- **Telas do app React** (rotas de `router.tsx`): Início; Biblioteca e
  plataforma; página do jogo (`rom/:romId`); Conquistas; Rankings; Minha rede e
  contato; Radar de criadores; Artigos e leitor; Mensagens; Perfil; Assento da
  live (`live-seat/:liveId`); Onboarding; jogo em execução (`play/:romId`, com
  menu de pausa e HUD); Configurações e todas as subpáginas (perfil,
  sincronização, conquistas, aparência e subpáginas, biblioteca, áudio, vídeo,
  metadados, atalhos, controles, TV, jogo online, emuladores, núcleos, BIOS,
  sistema).
- **Telas do cliente de TV:** escolha de PC e descoberta, pareamento por PIN,
  Início com hero e prateleiras, biblioteca, detalhe do jogo, jogo em
  transmissão com o menu rápido, configurações e erros (PC fora do ar, sem rede).
- **Critério de pronto por tela:** sem rolagem horizontal; nada fora da margem
  segura; todo elemento alcançável pelo D-pad e com foco visível; Voltar sempre
  volta (e na tela inicial segue a regra da plataforma); nada só no hover; campo
  de texto abre o teclado da TV; texto e alvos nos mínimos acima.
- **Ferramenta:** `scripts/ui-render.py` já mede por tamanho; falta emular
  `devicePixelRatio` 2 e a navegação só por D-pad (tarefa 3.2).

## 6. Loja da LG (webOS)

### 6.1 Processo

1. **Cadastro de vendedor** no [LG Seller Lounge](https://seller.lgappstv.com/):
   pessoa física (aparece o nome) ou empresa (aparece a razão social)
   ([App ecosystem](https://webostv.developer.lge.com/distribute/app-ecosystem)).
2. **Envio:** pacote `.ipk`, imagens, **UX scenario** (roteiro para o testador
   da LG, o mais detalhado possível) e **self-checklist** preenchido com os
   resultados reais dos testes. Sem o checklist, ou com o modelo antigo, o app é
   recusado ([App approval process](https://webostv.developer.lge.com/distribute/app-approval-process)).
3. **Testes da LG:** pré-teste (dados enviados), teste de função (roda sem erro)
   e teste de conteúdo. Se reprovar, volta com a lista de problemas.
4. **Aprovação** e publicação na LG Apps (36 países, 17 idiomas, segundo a LG).
   **Toda atualização passa de novo pela aprovação** e cada versão só pode ser
   enviada uma vez.

### 6.2 Requisitos levantados nas páginas da LG

- `appinfo.json`: `id` (não muda depois de publicar), `title` com até 20
  caracteres, `type: "web"`, `main`, `icon` 80 × 80, `version` com três números
  ([appinfo.json](https://webostv.developer.lge.com/develop/references/appinfo-json)).
- Imagens: ícones 80 × 80 e 130 × 130 (só para teste), **ícone de 400 × 400 na
  Seller Lounge** (o da loja), **splash 1920 × 1080 em PNG que não seja tela
  preta**, cor do app em `iconColor`; caminhos relativos ao `index.html`
  ([App resources](https://webostv.developer.lge.com/develop/getting-started/app-resources)).
- **ACG:** `requiredACG` lista as permissões das chamadas Luna. No webOS TV 26 é
  opcional; **a partir do webOS TV 27 é obrigatório para enviar**, e chamada sem
  a permissão volta negada ([ACG guide](https://webostv.developer.lge.com/develop/guides/acg-guide)).
- **Voltar:** com página anterior, volta; na tela de entrada, popup de saída no
  webOS 6.0+ (ou Home no 5.0 e anteriores), com `webOS.platformBack()` ou um
  popup próprio seguido de `window.close()`
  ([Back button](https://webostv.developer.lge.com/develop/guides/back-button)).
  O self-checklist diz outra coisa para webOS 23 a 25 (Voltar na tela de entrada
  mostra a Home): conferir no modelo atual do checklist (tarefa 2.1).
- **Obrigatório no checklist:** todas as teclas de navegação funcionam (cima,
  baixo, esquerda, direita, OK, Voltar), o cursor funciona em tudo, todo objeto
  tem efeito de seleção.
- **Conteúdo recusado:** sexo, violência realista, discriminação, crime e
  drogas, incentivo a fumar ou beber para jovens, jogos de azar (inclusive
  compra e saque de moeda de jogo), temas contra religião ou nação.
- **Segurança:** nada de senha, token ou chave no código nem no nome de arquivo;
  criptografar configurações importantes guardadas.
- **Política de privacidade:** o app deve ter uma, dizendo o que coleta, como usa
  e com quem compartilha.
- **Motor por versão:** webOS 4.x usa Chromium 53; 22, Chromium 87; 25,
  Chromium 120; 26, Chromium 132
  ([Web engine](https://webostv.developer.lge.com/develop/specifications/web-api-and-web-engine)).

### 6.3 O que falta no `apps/webos` para a loja

| Item | Hoje | Falta |
|---|---|---|
| Splash 1920 × 1080 | Não tem `splashBackground` | Criar e declarar |
| Ícone 400 × 400 | Não existe | Criar para a Seller Lounge |
| ACG | `requiredACG: []`, mas o app chama `luna://com.webos.service.tvpower/power/registerScreenSaverRequest` e `responseScreenSaverRequest` por `PalmServiceBridge` (`app.js`) | Descobrir o grupo ACG dessas chamadas (ou trocar pelo caminho documentado de descanso de tela, se houver) e declarar; sem isso, no webOS 27 a chamada é negada e o envio falha |
| Voltar na tela de entrada | `webOS.platformBack()` e `window.close()` | Conferir contra o checklist atual (popup ou Home) |
| Token do PC | Salvo em texto no `localStorage` (`reemu_webos_hosts_v1`) | Avaliar contra "criptografar configurações importantes" |
| Tamanhos mínimos | Não auditado | Auditar 75 × 75 px e 20 px em 1920 × 1080 |
| Política de privacidade | Não existe para o app de TV | Escrever (dados do PC pareado, PIN, nada enviado para fora da rede) |
| UX scenario e self-checklist | Não existem | Preencher com testes reais em TV LG |
| Versão | `0.1.0` no `.ipk`, separada do desktop | Definir a regra de versão (cada envio é uma versão nova) |
| Teste sem o PC | O app não faz nada sem um ReEmu Desktop na rede | Ver risco abaixo |

**Riscos para a aprovação (não cobertos pelas páginas lidas):**

- **O app depende de um PC.** O teste de função da LG precisa ver o app
  funcionando. Explicar no UX scenario e oferecer um jeito de testar (vídeo do
  fluxo, um PC de demonstração acessível ou um modo de demonstração no app).
  Qual dessas a LG aceita: **não verificado** (perguntar no 1:1 da Seller Lounge).
- **Emuladores e marcas.** As páginas da LG não falam de emulador. O app de TV
  não traz ROM nem core (só mostra o que o PC transmite), mas capturas e textos
  da loja não devem usar marcas nem capas de terceiros. **Não verificado.**

## 7. Plano em tarefas (espelhado no `TASKS.md`, seção "Apps para TV")

### Fase 0 — Decisões do dono do projeto (`blocked` até decidir)

- **0.1 Caminho no Android:** a recomendação da seção 4.4 (Moonlight e cliente
  próprio agora; app nativo depois, com portão) ou outro.
- **0.2 Distribuição do app nativo:** Play com cores embutidos, Play Feature
  Delivery, APK por fora, ou mais de um canal (seção 4.3).
- **0.3 Loja da LG:** publicar ou não; vendedor pessoa física ou empresa; quem
  assina o app e a política de privacidade.
- **0.4 Aparelhos de referência:** pelo menos um Google TV de entrada (2 GB) e
  um intermediário (4 GB), e uma TV LG com webOS recente.

### Fase 1 — Android TV pelo PC

- **1.1** Validar o Moonlight do Android TV com o host do ReEmu (pareamento,
  lista, vídeo, áudio, controle) e documentar.
- **1.2** Separar o cliente de `apps/webos` em núcleo comum e adaptadores por
  plataforma (teclas, Voltar, descanso de tela, armazenamento), sem mudar o
  comportamento no webOS.
- **1.3** Casca Android TV para o cliente: activity em paisagem com
  `LEANBACK_LAUNCHER`, banner 320 × 180 com o nome, `touchscreen` e `leanback`
  não obrigatórios, `android.hardware.gamepad` não obrigatório, `isGame`,
  Voltar segundo TV-DB, tela ligada durante o jogo (`FLAG_KEEP_SCREEN_ON`, TV-BU),
  App Bundle de 64 bits e 16 KB, `minSdk` ≤ 31 e target ≥ 34. Kotlin simples ou
  Tauri: decidir no começo (o Tauri ganhou suporte a Android TV no PR #10602,
  não lido; **não verificado**).
- **1.4** Gamepad, D-pad e foco do cliente dentro do WebView do Android TV
  (Gamepad API no WebView: **não verificado**; se faltar, ponte por
  `InputDevice`).
- **1.5** Auditoria de responsividade do cliente (seção 5.3) no Android TV.
- **1.6** Publicação na Play: TV opt-in, capturas da TV, política de
  privacidade, instruções de teste para quem revisa (o app precisa de um PC: mesmo
  risco da LG).

### Fase 2 — Loja da LG

- **2.1** Baixar o self-checklist e o modelo de UX scenario atuais na Seller
  Lounge; conferir a regra do Voltar e os requisitos de imagens, capturas e
  política de privacidade que as páginas públicas não trazem.
- **2.2** Corrigir as pendências da tabela 6.3 (splash, ícone 400, ACG, Voltar,
  token, tamanhos mínimos).
- **2.3** Testar nas TVs LG por versão (pelo menos 4.x/Chromium 53, 22 e 25 ou
  26) e preencher o self-checklist com os resultados.
- **2.4** Escrever o UX scenario e resolver como a LG testa sem PC (perguntar no
  1:1 da Seller Lounge).
- **2.5** Cadastro de vendedor, envio, acompanhamento e correções até a
  aprovação. Regra de versão e de atualização (cada versão passa pela LG).

### Fase 3 — Interface React pronta para TV

- **3.1** Medir no Android TV (emulador e aparelho) o viewport do WebView e o
  `devicePixelRatio` em TVs 720p, 1080p e 4K.
- **3.2** `ui-render.py`: emular `devicePixelRatio` e um modo só D-pad.
- **3.3** Modo TV no `uiScale` conforme a medição (proposta da seção 5.2) e
  margem de 5% como padrão no Android TV.
- **3.4** Auditoria da matriz 5.3 em todas as telas do app React, com correções.
- **3.5** Entrada de texto sem teclado físico (teclado da TV) e nada que exija
  diálogo de arquivo ou navegador.
- **3.6** Esconder no Android as telas só de PC.

### Fase 4 — Spikes do app nativo (cada um com aviso ao dono do projeto)

- **4.1** Gerar o projeto Android do Tauri e rodar o frontend no emulador de
  Android TV com o backend falso.
- **4.2** Vídeo: `SurfaceView` do jogo junto do WebView do Tauri (camadas,
  transparência, foco).
- **4.3** Processo do core: serviço em processo separado com JNI e memória
  compartilhada contra core no mesmo processo; crash, IPC e latência.
- **4.4** GPU: EGL/GLES e Vulkan nos aparelhos de referência; cores HW e
  shaders (`shader-slang` gerando para GLES/Vulkan).
- **4.5** Áudio: AAudio/Oboe com o controle de taxa do doc 06.
- **4.6** Portão de desempenho: medir por sistema nos aparelhos de referência e
  publicar a lista do que roda a 60 fps.

### Fase 5 — App nativo MVP (doc 11 revisto)

- **5.1** `crates/core-loader-mobile` e `apps/mobile/src-tauri` (ou alvo Android
  do app atual), com o modelo de processo escolhido no 4.3.
- **5.2** Cores de software de 8 e 16 bits, na forma de distribuição da
  decisão 0.2.
- **5.3** ROMs por pasta escolhida (Storage Access Framework) e pendrive; saves
  e save states.
- **5.4** Controles Bluetooth e controle remoto; mapa A/B do Android TV.
- **5.5** Login no Alvanista sem teclado (código no celular).
- **5.6** Empacotamento, assinatura e atualização no(s) canal(is) escolhido(s).

### Fase 6 — Publicação do app nativo

- **6.1** Play: revisão de TV, listagem, classificação etária.
- **6.2** Canal fora da Play (se escolhido): APK assinado no GitHub e instruções
  de instalação na TV.

## 8. Fontes

Android e Google Play:
[TV app quality](https://developer.android.com/docs/quality-guidelines/tv-app-quality) ·
[TV apps checklist](https://developer.android.com/training/tv/publishing/checklist) ·
[Create and run a TV app](https://developer.android.com/training/tv/get-started/create) ·
[TV layouts](https://developer.android.com/design/ui/tv/guides/styles/layouts) ·
[TV controllers](https://developer.android.com/training/tv/get-started/controllers) ·
[TV hardware](https://developer.android.com/training/tv/get-started/hardware) ·
[TV games](https://developer.android.com/training/tv/games) ·
[Behavior changes 10](https://developer.android.com/about/versions/10/behavior-changes-10) ·
[14](https://developer.android.com/about/versions/14/behavior-changes-14) ·
[14 all](https://developer.android.com/about/versions/14/behavior-changes-all) ·
[15 all](https://developer.android.com/about/versions/15/behavior-changes-all) ·
[16 all](https://developer.android.com/about/versions/16/behavior-changes-all) ·
[Dynamic code loading](https://developer.android.com/privacy-and-security/risks/dynamic-code-loading) ·
[Play Feature Delivery](https://developer.android.com/guide/playcore/feature-delivery) ·
[Target API level (Play)](https://support.google.com/googleplay/android-developer/answer/11926878) ·
[Device and Network Abuse](https://support.google.com/googleplay/android-developer/answer/16559646) ·
[Google TV Streamer specs](https://store.google.com/us/product/google_tv_streamer_specs?hl=en-US).

Tauri:
[Prerequisites](https://v2.tauri.app/start/prerequisites/) ·
[Google Play](https://v2.tauri.app/distribute/google-play/) ·
[Mobile plugin development](https://v2.tauri.app/develop/plugins/develop-mobile/) ·
[Configuration](https://v2.tauri.app/reference/config/).

LG webOS TV:
[App approval process](https://webostv.developer.lge.com/distribute/app-approval-process) ·
[App ecosystem](https://webostv.developer.lge.com/distribute/app-ecosystem) ·
[App self-checklist](https://webostv.developer.lge.com/distribute/app-self-checklist) ·
[appinfo.json](https://webostv.developer.lge.com/develop/references/appinfo-json) ·
[App resources](https://webostv.developer.lge.com/develop/getting-started/app-resources) ·
[ACG guide](https://webostv.developer.lge.com/develop/guides/acg-guide) ·
[Back button](https://webostv.developer.lge.com/develop/guides/back-button) ·
[Web API and web engine](https://webostv.developer.lge.com/develop/specifications/web-api-and-web-engine) ·
[Developer Mode app](https://webostv.developer.lge.com/develop/getting-started/developer-mode-app) ·
[LG Seller Lounge](https://seller.lgappstv.com/).

## 9. Pendências de verificação

- Se a regra "Safer dynamic code loading" do Android 14 vale para `.so`
  carregado por `dlopen`/`System.load`.
- Se Play Feature Delivery aceita `.so` em módulos sob demanda e funciona em
  Android TV.
- Viewport e `devicePixelRatio` do WebView em Android TV 720p, 1080p e 4K.
- Gamepad API e navegação por D-pad dentro do WebView do Android TV.
- O que o PR #10602 do Tauri ("support AndroidTV by default") gera no manifesto.
- Processador e GPU dos Google TV de referência (a Google não informa o chip nas
  páginas lidas).
- Licença de cada core para distribuição embutida numa loja.
- Grupo ACG das chamadas `tvpower` de descanso de tela no webOS.
- Regra atual do Voltar na tela de entrada (guia × self-checklist) e exigências
  de capturas, descrição e política de privacidade na Seller Lounge.
- Como a LG e a Play testam um app que só funciona com um PC na rede.
- Posição da LG sobre apps ligados a emulação.

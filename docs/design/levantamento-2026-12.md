# Levantamento do projeto — dezembro de 2026

Avaliação do ReEmu em 2026-12-24 com foco na meta do projeto: **navegação 100% por
controle, no padrão do Xbox**. Cobre navegação, arquitetura da informação, design,
desempenho e segurança, comparando o código com a documentação oficial (fontes no
fim). O plano está na última seção; o andamento de cada item fica no `TASKS.md`
("Levantamento de 2026-12") e em `docs/historico.md`.

> Números medidos nesta data: build de produção do frontend (Vite 8, fora do
> repositório), contagem no código e leitura das páginas oficiais. O que não foi
> medido nem está na documentação aparece como **não verificado**.

---

## O que já está bom

- **Caminho do jogo:** portão de desempenho com referência medida
  ([`docs/perf`](../perf/README.md)); o core não aloca por quadro.
- **Atalhos do controle iguais aos da Microsoft** ("Gamepad and remote control
  interactions"): LT/RT página, LB/RB abas, Y busca, Menu contexto, View painel de
  navegação (barra lateral), "focus engagement" (A entra e B sai de slider e seletor).
  No ReEmu, a seta Voltar do cabeçalho some ao navegar pelo controle com a barra
  de dicas ativa e reaparece ao usar mouse, toque ou teclado ou ao desconectar.
- **Memória de foco por tela:** `useFocusMemory` devolve o foco ao card de onde se saiu.
- **Lista longa:** a Biblioteca só desenha os cards visíveis (`VirtualGrid`); as
  prateleiras param em 40.
- **Segurança:** CSP restrita (`script-src 'self'`, `object-src 'none'`,
  `base-uri 'none'`), tokens no keyring do sistema, auto-update assinado com a chave só
  no ambiente `release`, `cargo audit` e Dependabot no CI.
- **Banco:** SQLite em WAL, `synchronous=NORMAL`, `foreign_keys` ligados.

## 1. Navegação por controle

| Diretriz oficial | ReEmu (2026-12-24) | Recomendação |
|---|---|---|
| O foco volta ao último item de um controle: o XY do WinUI considera "o elemento focado antes" e o teclado devolve o foco ao "último valor conhecido" | Entre prateleiras o foco vai ao card mais próximo pela geometria; subir de volta pode cair em outro | Cada fileira (`data-nav-group`) lembra o último item e devolve o foco a ele |
| Estratégia padrão do XYFocus: **Projection** | `moveFocus` usa a distância entre centros com peso 2,5 no eixo cruzado: saltos estranhos entre itens de tamanhos diferentes | Dar prioridade a quem se sobrepõe no eixo cruzado; a distância só desempata |
| Menus lineares dão a volta; grades não; opção para desligar (XAG 112) | Nunca dá a volta | Volta em listas lineares (`data-nav-loop`), com interruptor em Acessibilidade |
| Ao abrir um diálogo, o foco vai ao 1º controle (XAG 113) | O modal "Onde aplicar o shader" abre com o foco no painel (pedido do dono, 2026-12-20) | Divergência consciente; o 1º toque vai ao 1º campo. Rever se a XAG for a regra |
| Texto: 26 px a 1080p no console, 18 px no PC; escala até 200% (XAG 101) | Em 1080p, o corpo de 14 epx passa de 21 px no padrão para 42 px a 200%. A legenda de 12 epx passa de 18 para 36 px. | Validar a leitura na TV |
| Acessibilidade alcançável desde a abertura (XAG 112) | Categoria própria nas Configurações e no primeiro acesso, após escolher o idioma | Conferir a navegação com controle físico |

A XAG 101 mede a altura do corpo das letras, um pouco menor que o `font-size` do CSS:
os números do ReEmu acima são um teto.

Por padrão, a navegação pelo controle começa a repetir após 380 ms, a cada 150 ms.
Em Acessibilidade › Interação, a opção de acelerar reduz o intervalo para 75 ms
após quatro repetições, até soltar a direção (`crates/input-desktop/src/gamepad.rs`).

## 2. Arquitetura da informação

- **Configurações com 14 categorias soltas.** O Xbox agrupa em poucas (confirmadas nas
  páginas de suporte: Geral, Conta, Acessibilidade, Dispositivos e conexões; Preferências
  e Sistema não apareceram nas páginas lidas). Proposta de 6 grupos: **Conta** (perfil,
  sincronização, RetroAchievements), **Personalização** (aparência, idioma),
  **Acessibilidade** (nova), **Dispositivos e conexões** (controles, atalhos, áudio, TV,
  jogo online), **Jogos e emuladores** (biblioteca, metadados, jogos de PC, núcleos,
  BIOS, decorações) e **Sistema**.
- **Barra lateral mistura conteúdo e sistema:** Configurações fica entre Biblioteca e
  Minha rede; no Xbox ela fica em "Perfil e sistema", no guia. Proposta: levá-la para
  baixo, junto do sino e da energia.
- **Documentos com a base antiga:** `xbox-mode-reference.md` falava em 1366×768; o
  código usa 1280×720 desde as capturas de 2026-10-30 (`lib/uiScale.ts`).

## 3. Design (Fluent 2)

- **Foco global no `index.css`:** 748 linhas e 78 `!important`. Causou os bugs de
  2026-12-20 (cantos dos cards somindo no foco, modal pulando para o topo, anel escondido
  em Minha rede). Em 2026-12-27 o controle passou a ativar o Keyborg antes de mover
  o foco. Os botões usam `createCustomFocusIndicatorStyle` do Fluent e os estilos
  dos campos compostos acompanham o foco do Tabster.
- **Telas grandes:** `Messages.tsx` (1.807 linhas), `RomDetail.tsx` (1.503) e
  `Achievements.tsx` (1.470) merecem ser divididas.

## 4. Desempenho sem perder qualidade

- **Pacote inicial:** `index-*.js` com 1,92 MB minificado (571 kB gzip), 15% maior que
  na build de 2026-12-09. Os três idiomas entram juntos (~500 kB de fonte); o i18next
  documenta carregar só o ativo (`addResourceBundle`, `resources-to-backend`).
- **Sem limite de tamanho no CI:** o Vite só avisa acima de 500 kB
  (`build.chunkSizeWarningLimit`, comparado com o tamanho sem compressão).
- **Cada toque no direcional lê a geometria de todos os focáveis**
  (`getBoundingClientRect` + `getComputedStyle` em `navCandidates`). Procurar primeiro
  na fileira atual reduz o custo (Steam Deck, TVs).
- **React Compiler:** ativo no app desktop via Babel e Vite. O compilador decide
  quais componentes e hooks podem reutilizar resultados seguindo as regras do React.
- **Medir a interface:** [referência no navegador](../perf/README.md#medir-a-interface)
  para abertura da Início, foco e rolagem. Falta validar no app nativo com controle físico.

## 5. Segurança

- **Comandos IPC do desktop:** o registro em `src/ipc_commands.rs` alimenta o
  `generate_handler!` e o `AppManifest::commands`. A janela local `main` recebe
  permissões explícitas em `capabilities/default.json`. As páginas da mesma janela
  compartilham esse acesso, inclusive às ações de energia. Ver
  [capabilities do Tauri](https://v2.tauri.app/security/capabilities/) e
  [AppManifest::commands](https://docs.rs/tauri-build/latest/tauri_build/struct.AppManifest.html#method.commands).
- **Iframes do YouTube e da Twitch sem `sandbox`** (`CreatorVideoDialog.tsx`,
  `ArticleReader.tsx`). O Tauri avisa: "On Linux and Android, Tauri is unable to
  distinguish between requests from an embedded `<iframe>` and the window itself."
- **Dependências npm sem auditoria no CI** (o Rust tem `cargo audit`).
- **`unwrap()`:** 5.256 no total, contando os testes (não separados). A regra do projeto
  proíbe fora dos testes; `clippy::unwrap_used` só no código de produção faria valer.
- **`style-src 'unsafe-inline'`:** custo aceito, o Griffel cria estilos em tempo de
  execução (`dangerousDisableAssetCspModification: ["style-src"]`).

## 6. Maiores tradeoffs

| Escolha | Ganho | Custo |
|---|---|---|
| Foco por geometria, automático | Tela nova funciona com o controle sem configurar | Imprevisível em layout irregular; o melhor é híbrido, com regras explícitas onde a geometria erra |
| Interface web (React + Fluent) sobre o jogo nativo | Velocidade de desenvolvimento, visual consistente | Pacote inicial pesado; o navegador não sabe que o foco veio do controle (daí o CSS paralelo) |
| Fluent v9 com visual Xbox | Tokens, acessibilidade e temas prontos | Sobrescritas com `!important` |
| Muitas integrações (25 crates, 384 comandos) | Netplay, live, Alvanista, jogos de PC | Superfície grande de manutenção e de segurança |
| Lista explícita de comandos | Menor privilégio | Atrito a cada comando novo |

## 7. Plano

**Rápidos**

- [x] Memória de foco por fileira (`data-nav-group`, nas prateleiras de `Shelf.tsx`):
      ao entrar de novo numa fileira, o foco volta ao item de onde saiu, se ele ainda
      estiver na tela (`lib/focusNav.ts`).
- [x] Volta ao início em listas lineares: menus, `listbox` e `data-nav-loop`; grades não
      dão a volta (XAG 112). Desliga com `reemu.navLoop = off`; o interruptor entra com
      a categoria Acessibilidade.
- [x] Carregar só o idioma ativo: pt-BR no pacote, en e es por `import()` (backend do
      i18next com `partialBundledLanguages`). Pacote inicial de 1.921 kB para 1.640 kB
      (gzip 571 → 476 kB); en e es viraram arquivos de ~45 kB gzip.
- [x] `sandbox` nos iframes do YouTube e da Twitch (`lib/embed.ts`): sem navegação do
      topo, pop-ups, formulários nem downloads. Os dois players carregam iguais no
      Chromium; tocar e tela cheia dentro do app ficam para conferir no WebView2.
- [x] Limite de tamanho do pacote inicial no CI (`scripts/bundle-budget.mjs`: 1.750 kB
      e 520 kB gzip do que carrega ao abrir).
- [x] Documentos com a base 1280×720 (`uiScale.ts`, `metrics.ts`, `xbox.ts`,
      `xbox-mode-reference.md`, `18-experiencia-console-tv.md`, `36-steam-deck.md`).
- [x] **Achado ao corrigir os documentos:** `CARD_W` (`styles/metrics.ts`) saía da conta
      com 1366, e na base de 1280×720 cabiam só 5 cards de ~208 epx. Decisão do dono do
      projeto: 6 por fileira, como no Xbox. Agora `CARD_W` = 168 (conta com `BASE_W`) e a
      prateleira estica os 6 até ~170 epx; janela menor ou escala maior mostram menos
      cards, sem encolher abaixo de 168.

**Médios**

- [x] Categoria Acessibilidade (2026-12-24), em `/settings/acessibilidade`: tamanho da
      interface (XAG 101) e alto contraste (XAG 102) em Visão; reduzir movimento (XAG 117);
      volta ao início nas listas (XAG 112). Tamanho e movimento saíram de Sistema › Opções.
- [x] Acessibilidade no primeiro acesso, logo depois da escolha do idioma. O primeiro
      acesso e as Configurações usam o mesmo componente `AccessibilityOptions`.
- [x] Aceleração opcional do direcional e do analógico esquerdo nos menus.
- [x] Escalas de 150%, 175% e 200% (XAG 101). O zoom do WebView amplia também os
      controles. A 200%, a referência de 1280×720 tem 640×360 epx e a janela mínima,
      400×300 epx. O `scripts/ui-smoke.py` verifica as duas áreas e a rolagem do painel.
- [x] Configurações em 6 grupos (2026-12-24, §9): Conta, Personalização, Acessibilidade,
      Dispositivos e conexões, Jogos e emuladores, Sistema. As rotas das categorias não mudaram.
- [x] Configurações para baixo na barra lateral (2026-12-24): entre o sino e a energia, como o
      item de Configurações do NavigationView do Windows (o último do painel).
- [x] `AppManifest::commands` e permissões da janela principal. Testes em
      `commands.test.ts` e `tests/command_acl.rs`.
- [x] Auditoria das dependências npm no CI (job `npm (pnpm audit)`, falha a partir de
      "high"; 2026-12-24).

**Estruturais**

- [x] Indicador de foco compartilhado via Fluent (`react-tabster`, `keyborg`).
- [x] Projeção no `moveFocus`: priorizar itens alinhados, com diagonal como alternativa.
- [x] Medições de desempenho da interface no navegador (`scripts/ui-perf.py`).
- [x] React Compiler no app desktop (`packages/app-desktop/vite.config.ts`).

## 8. Dependências (checagem de 2026-12-24)

Só verificado, nada atualizado (atualizar pede autorização). Fontes: `pnpm outdated`,
`cargo update --dry-run`, a API do crates.io (`max_stable_version`), `pnpm audit` e
`cargo audit` com os mesmos `--ignore` do CI.

- **Segurança:** `pnpm audit` sem nenhum aviso. `cargo audit` passa (saída 0). Os avisos
  restantes são de crates sem manutenção (`bincode` 2, `chrono`, `ttf-parser`,
  `zbus_names`, `zvariant`) e três "unsound" no `heapless` 0.8, que vem do
  `flacenc` → `chd` (CHD das conquistas).
- **Pilares já na última estável:** Tauri 2.13.1, wry 0.58.2, wgpu 31.0.1, sqlx 0.9.1,
  gilrs 0.11.2, cpal 0.18.2, `windows` 0.101, plugins do Tauri (updater 2.14.1, dialog
  2.9.0).
- **npm, patch e minor (baixo risco):** `@tanstack/react-query` 5.108.9, `i18next`
  27.2.16, `react-i18next` 18.0.4, `react-router-dom` 7.18.8, `zustand` 5.1.1, `vite`
  8.4.5, `@vitejs/plugin-react` 6.4.0, `oxlint` 1.99.0, `@types/react` 19.3.4, `pnpm`
  12.30.1; no site, `@radix-ui/react-dialog` 1.3.6, `@radix-ui/react-popover` 1.4.1 e
  `motion` 15.0.3.
- **npm, rodada própria:** TypeScript 7.0.2 → 7.1.2 (minor; o `tsc -b` é o portão).
- **Rust, compatíveis (`cargo update`):** 167 pacotes, todos patch ou minor
  (`tokio` 1.55, `hyper` 1.13, `reqwest` 0.13.5, `webrtc`/`rtc` 0.21.5...). Rodar com o
  teste completo e a fumaça dos cores.
- **Rust, majors (mudam a API):** `livekit` 0.13 → 0.15 (fixado em `=0.13.0`),
  `keyring` 3 → 4 (tokens), `reqwest` 0.12 → 0.13 nos crates `net`, `pc-saves`,
  `core-catalog` e no app, `sevenz-rust2` 0.27 → 0.30, `walkdir` 2 → 3, `base64` 0.22 →
  0.23, `md-5` 0.10 → 0.11, `sha2` 0.10 → 0.11 no `netplay-transport` (o app já usa a
  0.11) e `bincode` 2 → 3 (resolve o aviso de sem manutenção do IPC do core-host).
- **Exceções do `cargo audit` removidas do CI:** o lock já tem sqlx 0.9.1 com
  `libsqlite3-sys` 0.40 (corrige o RUSTSEC-2026-0459), e o `rsa` (RUSTSEC-2023-0071) não
  está mais nele; sem os dois `--ignore`, o `cargo audit` continua com saída 0.

## 9. Configurações e ícones comparados com o Windows 11 e o Xbox (2026-12-24)

Fontes: [Exploring Windows Settings](https://support.microsoft.com/en-us/windows/experience/exploring-windows-settings),
[Understand and explore Windows Settings](https://support.microsoft.com/en-us/accessibility/windows/understand-and-explore-windows-settings),
[Fluent 2 Iconography](https://fluent2.microsoft.design/iconography) e os trechos das páginas de
suporte do Xbox (as páginas em si não abrem fora do navegador; a lista do Xbox abaixo vem dos
caminhos citados nelas, como "Profile & system > Settings > General > Network settings").
Os ícones do console Xbox não têm documentação pública; o equivalente aberto da Microsoft são os
Fluent System Icons, que o ReEmu já usa.

- **Windows 11:** System · Bluetooth & devices · Network & internet · Personalization · Apps ·
  Accounts · Time & language · Gaming · Accessibility (Vision, Hearing, Interaction) · Privacy &
  security · Windows Update.
- **Xbox:** General (rede, personalização, energia) · Account (entrada, segurança) · Accessibility
  · Devices & connections (acessórios, disco e Blu-ray) · System (idioma, local, hora,
  armazenamento, atualizações).
- **Ícones (Fluent 2):** Regular para o que se escolhe; Filled para o item selecionado (a barra
  lateral já faz isso); metáforas literais ("Shield, not security").
- **Ajustado:** Emuladores com o console (`XboxOneConsole`, deitado; o de pé lia como caixa alta),
  Núcleos com a peça de quebra-cabeça (complementos) e BIOS com o chip; antes Emuladores e
  Núcleos repetiam o chip. Acessibilidade com os grupos do Windows: Visão (tamanho, alto
  contraste, reduzir movimento) e Interação (voltar ao início).
- **Agrupamento (feito em 2026-12-24):** Conta (Perfil, Sincronização, Conquistas) ·
  Personalização (Aparência) · Acessibilidade · Dispositivos e conexões (Controles, Atalhos,
  Áudio, TV e Transmissão, Jogo online) · Jogos e emuladores (Biblioteca, Informações dos jogos,
  Jogos do PC, Emuladores, Decorações) · Sistema (idioma, hardware, sobre). Decorações subiu de
  dentro de Emuladores para o grupo (`/settings/decoracoes`; os endereços antigos redirecionam).

---

## Fontes

- Microsoft Learn — [Gamepad and remote control interactions](https://learn.microsoft.com/en-us/windows/apps/design/input/gamepad-and-remote-interactions),
  [Programmatic focus navigation](https://learn.microsoft.com/en-us/windows/apps/design/input/focus-navigation-programmatic),
  [Keyboard interactions](https://learn.microsoft.com/en-gb/windows/apps/develop/input/keyboard-interactions),
  [XYFocusNavigationStrategy](https://learn.microsoft.com/en-us/windows/windows-app-sdk/api/winrt/microsoft.ui.xaml.uielement.xyfocusupnavigationstrategy?view=windows-app-sdk-2.0),
  [Visual feedback / Reveal Focus](https://learn.microsoft.com/en-gb/windows/apps/develop/input/guidelines-for-visualfeedback).
- Xbox Accessibility Guidelines — [índice](https://learn.microsoft.com/en-us/xbox/accessibility/guidelines),
  [XAG 101](https://learn.microsoft.com/en-us/xbox/accessibility/xbox-accessibility-guidelines/101),
  [XAG 112](https://learn.microsoft.com/en-us/xbox/accessibility/xbox-accessibility-guidelines/112),
  [XAG 113](https://learn.microsoft.com/en-us/gaming/accessibility/xbox-accessibility-guidelines/113)
  (arquivadas; a versão atual fica em docs.xbox.com).
- Suporte do Xbox — [acessibilidade](https://support.xbox.com/en-US/help/account-profile/accessibility/xbox-accessibility-settings),
  [rede](https://support.xbox.com/en-CA/help/hardware-network/connect-network/network-settings),
  [entrada](https://support.xbox.com/en-US/help/account-profile/signin-security/change-signin-preferences).
- Tauri — [Capabilities](https://v2.tauri.app/security/capabilities/),
  [Security](https://v2.tauri.app/security/), [CSP](https://v2.tauri.app/security/csp/).
- [React Compiler](https://react.dev/learn/react-compiler/introduction) ·
  [i18next: carregar traduções](https://www.i18next.com/how-to/add-or-load-translations) ·
  [Vite: build](https://vite.dev/guide/build) e [opções de build](https://vite.dev/config/build-options).

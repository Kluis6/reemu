# Diretrizes e Template de UX para Telas de Hub (Modo Console)

Este documento define as regras obrigatórias de UX, acessibilidade por controle e
hierarquia de superfícies para todas as telas secundárias e hubs do ReEmu
(`Minha Rede`, `Conquistas`, `Radar de Criadores` e futuras páginas dentro do
`AppShell`).

> **Template pronto em código:** importe `useConsoleHubStyles` de
> `packages/app-desktop/src/styles/consoleHub.ts` ao criar ou revisar qualquer
> tela de hub. Não recrie estilos translúcidos ad-hoc por tela.

---

## 1. Hierarquia de Superfícies Sobre Papéis de Parede (Regra Crítica)

O usuário pode ativar papéis de parede estáticos ou animados em **todas as telas**
(`Configurações › Aparência › Papel de parede › Em todas as telas`), incluindo
artes vibrantes e claras.

- **PROIBIDO** usar `var(--reemuControlFill)` (`8%` de alfa) ou
  `var(--reemuFillWeak)` diretamente como fundo de cabeçalhos, barras de filtros
  ou cartões soltos sobre a página. Sobre papéis de parede coloridos, `8%` de
  opacidade fica quase invisível e destrói o contraste WCAG AA de textos e badges.
- **OBRIGATÓRIO** usar a escada opaca do tema (`styles/themes.ts` e
  `styles/consoleHub.ts`):
  1. **Nível 1 (Painéis, Hero, Barra de filtros, Abas e Cartões):**
     `backgroundColor: 'var(--reemuSurface1)'` com
     `boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)'`.
     O card geral da tela (`pagePanel.card`) leva também a sombra dos cards
     gerais (`CARD_SHADOW`, em `styles/elevation.ts`). Os cards de dentro
     dele, os cards de jogo e os cards de opção das Configurações ficam sem
     sombra.
  2. **Nível 2 (Avatares, miniaturas, chips internos, hover/foco de cartão):**
     `var(--reemuSurface2)` em repouso, `var(--reemuSurface2Hover)` no hover/foco
     e `var(--reemuSurface2Pressed)` no clique.
  3. **Nível 3 (Pílulas de modo e campos dentro de um painel `Surface1`):**
     `var(--reemuSurface3)`. Dentro de `heroCard` e `toolbar`, remapeie
     `--colorNeutralBackground2: var(--reemuSurface2)` e
     `--colorNeutralBackground3: var(--reemuSurface3)` para que `SearchBox`,
     `MenuButton` e `Switch` do Fluent subam automaticamente um degrau de contraste.
  4. **Botões soltos fora de um painel** (`Voltar`, `Atualizar`): use `solidBtn`
     (`tokens.colorNeutralBackground2`), igual aos controles da topbar.

---

## 2. Geometria e Padding Dentro do `AppShell`

- A área `.scroll` do `AppShell` (`useShellStyles.scroll` em `styles/xbox.ts`)
  **já aplica** `PAGE_TOP` (`116 epx`), `PAGE_PAD_L` (`47 epx`), `SCROLL_PAD_R` e
  `PAGE_PAD_B` (`84 epx` para limpar a barra inferior `ButtonHints`).
- **PROIBIDO** reaplicar `padding: PAGE_TOP PAGE_PAD_R PAGE_PAD_B PAGE_PAD_L` no
  contêiner raiz da tela: isso duplica as margens e desalinha a página em relação
  ao botão `<` e ao relógio da topbar.
- Use `hub.page` de `useConsoleHubStyles()`, que já calcula o `minHeight` exato
  para centralizar estados vazios (`hub.empty`) sem gerar barra de rolagem fantasma.
- **Padding do card geral: 24 px em todos os lados** (`spacingHorizontalXXL`),
  pedido do dono do projeto em 2026-12-14. O `pane` de `usePagePanelStyles` já
  aplica; o cabeçalho fixo (abas, busca, filtros) usa `24px 24px 4px`. Os 4 px
  de baixo evitam a barra de rolagem: os ícones dos botões passam 3 px da caixa.
  A lista abaixo começa com os 24 px do `pane`. Entre as abas e os filtros, use
  `spacingVerticalL` (16 px). Quando a lista reservar `SCROLLBAR_W` para a
  barra, desconte isso do padding direito, para o conteúdo terminar nos 24 px.
- **Indicadores no topo do card** (contagens como "Ao vivo agora 3"): use
  `hub.statRow`, `hub.stat` e `hub.statIcon`, com ícone de 20 px na cor de
  destaque, texto de 14 px e o número em `<strong>`.

---

## 3. Navegação por Controle, Foco e Retorno

1. **Saída garantida sem teclado:** nas telas secundárias, o cabeçalho oculta a seta
   quando o controle está em uso e a barra de dicas oferece `(B) Voltar`. A seta
   reaparece ao usar mouse, toque ou teclado ou ao desconectar o último controle.
   Cada `FullscreenDialog` oferece sua própria saída explícita. Testar também
   `Escape`, `Alt+SetaEsquerda` e o botão `B` via `navigateBack(navigate)`.
2. **Um cartão = um único `<button type="button">` (`hub.interactiveCard`):**
   - Em grades de jogos, Gamers, conquistas ou episódios, o cartão inteiro deve
     ser o elemento focável (`<button type="button" className={hub.interactiveCard}>`).
   - Evite cartões `<div>` não focáveis com microbotões `subtle` no canto
     (ex.: botão pequeno `Perfil` ou `Ver`): no controle de videogame, alvos
     grandes com o anel padrão de `3 epx` (`tokens.colorBrandStroke1`) e ação
     imediata no `(A) Selecionar` são muito mais rápidos e legíveis a 3 metros da TV.
   - Se um cartão precisar de uma ação secundária opcional, use menu de contexto
     (`X` / clique direito) ou botões dedicados apenas em barras/diálogos de detalhe.
3. **Integração com `(Y) Buscar` e `/` na própria tela:**
   - Telas com busca própria devem marcar o `<SearchBox>` com
     `data-local-search=""`.
   - Assim, apertar `Y` no controle abre o teclado virtual (`OnScreenKeyboard`)
     direto para o filtro da tela atual (e `/` ou `F3` foca o campo no teclado
     físico), sem expulsar a pessoa para `/library`.

---

## 4. Curadoria, Filtros e Paginação para Grandes Coleções

Qualquer tela cuja lista possa crescer além de ~20 itens (ex.: centenas de ROMs,
dezenas/centenas de Gamers conectados, episódios de podcast) deve seguir a
anatomia padrão de 4 blocos:

1. **Hero de Resumo (`hub.heroCard` + `hub.statsGrid`):**
   - Identidade clara no topo (ícone/avatar, título `Title2`, status/modo em
     `hub.heroPill` e ações primárias à direita).
   - Faixa de **4 métricas numéricas** (`fontVariantNumeric: 'tabular-nums'`,
     fonte display `Bahnschrift`) resumindo o estado geral num bater de olhos.
2. **Faixa de Destaque / Curadoria (`Spotlight`, opcional quando houver atividade):**
   - Destaca até `6` itens acionáveis imediatamente (ex.: *"Continuar conquistando"*,
     *"Em atividade agora"*, *"Ao vivo agora"*). Oculta automaticamente quando
     vazia ou redundante com uma lista muito curta.
3. **Barra de Ferramentas Opaca (`hub.toolbar`):**
   - `SearchBox` (`data-local-search`), pílulas de escopo com contagem
     (`Todos`, `Online`, `Jogando`, etc.), seletor de ordenação (`Menu` com
     `MenuItemRadio`) e botão `Limpar filtros` quando houver filtro ativo.
   - Filtros não salvos em banco devem resetar a página durante a renderização
     (estado derivado por chave de filtro, nunca `setState` síncrono em `useEffect`).
4. **Grade Paginada (`24` a `36` itens por página + `hub.paginationRow`):**
   - Evita montar centenas de nós focáveis simultaneamente no DOM, mantendo a
     navegação espacial por controle (`focusNav`) instantânea e previsível.

---

## 5. Checklist Rápido Antes de Abrir PR de UI

- [ ] A tela continua 100% legível com um papel de parede claro/colorido ativo em todas as telas?
- [ ] Nenhum `var(--reemuControlFill)` foi usado direto sobre o fundo da página?
- [ ] O alinhamento lateral/superior bate com a topbar (sem padding duplicado)?
- [ ] Todo fluxo permite voltar com `B` e `Esc` e oferece saída visível para o mouse?
- [ ] Os cartões da grade são `<button type="button">` completos com `aria-label` descritivo?
- [ ] A busca local tem `data-local-search=""` no `<SearchBox>` para funcionar com `(Y) Buscar`?
- [ ] Textos adicionados em `pt-BR.ts`, `en.ts` e `es.ts`, sem travessão longo (`U+2014`)?

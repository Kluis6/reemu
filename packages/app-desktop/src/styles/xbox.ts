/**
 * Linguagem visual do "modo Xbox" (ver docs/design/xbox-mode-reference.md e
 * docs/design/fluent2.md) em **Griffel** (`makeStyles` + `tokens` do Fluent 2),
 * substituindo o antigo `xbox.css`.
 *
 * Cor de marca, elevações e fundo da casca vêm do TEMA (ver styles/themes.ts):
 * tokens Fluent (`colorBrand*`, `colorNeutralBackground*` já escurecidos) +
 * tokens custom `--reemu*`. Trocar de tema reajusta tudo. Só o que não é cor
 * (raio 12/16, rail 68px) fica em `shell`.
 *
 * CUIDADO (WebKitGTK, ver src-tauri/src/main.rs): nada de `backdrop-filter`
 * nem `radial-gradient` multicamada em elemento `position: fixed`.
 */
import { makeStyles, shorthands, tokens } from "@fluentui/react-components";
import { cardSizeCss, SHELF_GAP, SHELF_PAD } from "../lib/shelf";
import { PANEL_BUTTON_MIN_WIDTH, STROKE } from "./buttons";
import * as M from "./metrics";
import { CARD_SHADOW } from "./elevation";

// Só os valores NÃO-cor do "console look". Cor de marca, elevações e o fundo
// da casca vêm do tema (tokens Fluent + tokens custom `--reemu*`, ver
// styles/themes.ts) — trocar de tema reajusta tudo.
//
// Medidas em epx (styles/metrics.ts): a tela lógica tem sempre pelo menos
// 1280×720 (lib/uiScale.ts) e cresce com a resolução pelo zoom da tela inteira
// (lib/uiScale.ts) — por isso nada aqui usa `vw`.
export const shell = {
  radius: `${M.RADIUS}px`,
  radiusLg: `${M.RADIUS_LG}px`,
  railW: `${M.RAIL_W}px`,
};

// Gradiente de superfície elevada (cartões, hero) a partir dos neutros do tema.
/** Hover/pressionado sólidos dos botões do topo da página do jogo: o fundo do
 *  tema clareado (escuro) ou escurecido (claro) pela cor do texto. */
const HERO_BTN_HOVER = `color-mix(in srgb, var(--reemuSurface1), ${tokens.colorNeutralForeground1} 10%)`;
const HERO_BTN_PRESSED = `color-mix(in srgb, var(--reemuSurface1), ${tokens.colorNeutralForeground1} 4%)`;
const elevGradient = `linear-gradient(135deg, ${tokens.colorNeutralBackground4}, ${tokens.colorNeutralBackground3})`;
/** Fundo dos cards de jogo/2×2 (tokens `reemuCard*`, ver `cardSurface` em
 *  themes.ts) e o traço deles por dentro (não muda o tamanho do card). */
const cardGradient = "linear-gradient(160deg, var(--reemuCardTop), var(--reemuCardBottom))";
const cardStroke = "inset 0 0 0 1px var(--reemuCardStroke)";

// Largura de um card (a mesma que o JS usa pra contar quantos cabem — ver
// lib/shelf.ts): 6 por fileira numa tela 16:9.
const gameCardSize = cardSizeCss;

// Foco padrão do ReEmu (o do card de jogo, calibrado pelo dashboard do
// Xbox — ver `useCardStyles.card` e docs/historico.md 2026-10-12): anel de
// 3 epx na cor de destaque, afastado 3 epx do elemento, e um brilho curto
// (~12 epx) do destaque a 45%. Fora do card de jogo o brilho sai da borda do
// elemento e tinge de leve o vão até o anel, como no Xbox; no card de jogo o
// vão fica transparente (pedido do usuário) e o brilho vai num `::before`.
// Esse `::before` fica a −4 px (raio + 4), no meio do traço do anel (de −3 a
// −6), e não rente à borda externa dele: rente, com zoom ou DPI fracionado
// sobrava meio pixel sem cor entre o anel e o brilho, uma linha clara em
// volta do anel (print do usuário, 2026-11-06). O anel é opaco e cobre o
// começo do brilho.
const FOCUS_OFFSET = 3;
const FOCUS_GLOW = `0 0 12px color-mix(in srgb, ${tokens.colorBrandStroke1} 45%, transparent)`;

// Largura do scrollbar customizado da `.scroll` (`::-webkit-scrollbar`
// abaixo) — a `.topbar` compensa exatamente esse valor no próprio padding.
const SCROLLBAR_W = M.SCROLLBAR_W;

// Folga vertical pra limpar a `.topbar` flutuante. Publicada como
// `--reemuTopbarH` em `.app` (ver abaixo) porque páginas com hero "colado no
// topo" (RomDetail) cancelam exatamente esse valor via margin negativo.
const TOPBAR_CLEARANCE = `${M.TOPBAR_CLEARANCE}px`;
// Destaque dos botões da rail (hover/foco/clique), como no app Xbox: o item
// em destaque fica bem mais claro que a rail nos prints (+22 a +35). Uma camada
// da cor do texto por cima da rail dá isso em qualquer tema (clareia no
// escuro, escurece no claro); o `Background3` de antes mal aparecia.
const RAIL_HL = `color-mix(in srgb, ${tokens.colorNeutralForeground1} 12%, transparent)`;
const RAIL_HL_PRESS = `color-mix(in srgb, ${tokens.colorNeutralForeground1} 16%, transparent)`;
const layer = (c: string) => `linear-gradient(${c}, ${c})`;
// Topo do conteúdo das páginas (`.scroll`), com o respiro do Xbox abaixo da
// topbar. Publicado como `--reemuPageTop` pro hero colado no topo cancelar.
const PAGE_TOP = `${M.PAGE_TOP}px`;

// Padding lateral compartilhado por `.topbar`/`.scroll` — um hero de sangria
// total (RomDetail) cancela exatamente esse valor com margin negativo. A
// direita fecha na área segura da TV (48 epx da borda): a `.scroll` perde
// `SCROLLBAR_W` pro próprio gutter, a `.topbar` não — por isso dois nomes.
const PAGE_PAD_L = `${M.PAGE_PAD_L}px`;
const SCROLL_PAD_R = `${M.PAGE_PAD_R - SCROLLBAR_W}px`;
// A topbar é mais larga que o conteúdo, como no app Xbox (ver metrics.ts).
const TOPBAR_PAD_L = `${M.TOPBAR_PAD_L}px`;
const TOPBAR_PAD_R = `${M.TOPBAR_PAD_R}px`;

/** Casca: app / rail / topbar / área de rolagem + anel de foco global. */
export const useShellStyles = makeStyles({
  app: {
    position: "fixed",
    top: 0,
    right: 0,
    bottom: 0,
    left: 0,
    // Altura + linha explícitas: o WebKitGTK não estica a linha implícita (`auto`)
    // de um grid `position: fixed` de forma confiável — sem isto, em monitores
    // altos o rail e o `.main` colapsam pra altura do conteúdo e sobra um vazio
    // escuro embaixo ("tela preta").
    height: "100vh",
    // Fallback literal: se o `--reemuAppBg` do FluentProvider não resolver, a
    // área de conteúdo cai pra este quase-preto (mesmo tom do rail).
    backgroundColor: "#0b0b0d",
    backgroundImage:
      "var(--reemuAppBg, linear-gradient(180deg, #121214 0%, #0b0b0d 45%))",
    color: tokens.colorNeutralForeground1,
    fontFamily: tokens.fontFamilyBase,
    display: "grid",
    gridTemplateColumns: `${shell.railW} 1fr`,
    gridTemplateRows: "minmax(0, 1fr)",
    // Largura da rail como var CSS (quem precisa alinhar com ela lê daqui).
    ["--reemuRailW" as string]: shell.railW,
    // Folga vertical que a `.scroll` reserva pra topbar flutuante não
    // cobrir o início do conteúdo (topbar é `position:absolute` por cima).
    // Publicada aqui pra páginas com hero "colado no topo" (RomDetail)
    // poderem cancelar essa folga com margin negativo em vez de duplicar
    // o valor (ver `.hero` em `useDetailStyles`).
    ["--reemuTopbarH" as string]: TOPBAR_CLEARANCE,
    ["--reemuPageTop" as string]: PAGE_TOP,
    ["--reemuScrollPadR" as string]: SCROLL_PAD_R,
    ["--reemuScrollPadB" as string]: `${M.PAGE_PAD_B}px`,
    overflowX: "hidden",
    overflowY: "hidden",
    // brilho de canto (1 camada só — multicamada quebra o WebKitGTK)
    "::before": {
      content: '""',
      position: "absolute",
      top: 0,
      right: 0,
      bottom: 0,
      left: 0,
      backgroundImage:
        "radial-gradient(760px 420px at 8% -8%, var(--reemuAccentSoft), transparent 70%)",
      pointerEvents: "none",
    },
    // Anel de foco forte pra navegação por controle. `:focus` (não só
    // `:focus-visible`): o pulso do gamepad vem de um evento Tauri, sem
    // keydown, então o WebKitGTK não marca `:focus-visible` no `.focus()`
    // programático — e o usuário não via onde estava o foco.
    // Cor de marca (verde no tema padrão/claro) — igual ao destaque do item
    // selecionado no dashboard Xbox de verdade, não um cinza neutro.
    // Campos, switches, rádios, sliders e os portais do Fluent (menus,
    // diálogos) ganham o mesmo anel pelo CSS global (`index.css`, seção
    // "foco") — pedido do usuário, 2026-10-13: o foco padrão em todo
    // componente focável.
    "& a:focus, & [tabindex]:focus": {
      outlineWidth: "3px",
      outlineStyle: "solid",
      outlineColor: tokens.colorBrandStroke1,
      // Na rail ocupa 3 + 3 = 6 de cada lado do item de 50 e cabe nos 9
      // que sobram dos 68.
      outlineOffset: `${FOCUS_OFFSET}px`,
      boxShadow: "none",
    },
    // Abas (`<Tab>` do Fluent): são `<button>` sem `tabindex`, então a regra
    // de cima não pega — valia o anel do próprio Fluent, um `box-shadow`
    // branco (`colorStrokeFocus2`) em vez da cor de destaque do tema. Mesmo
    // anel do resto do app; o do Fluent sai.
    "& .fui-Tab:focus": {
      outlineWidth: "3px",
      outlineStyle: "solid",
      outlineColor: tokens.colorBrandStroke1,
      outlineOffset: `${FOCUS_OFFSET}px`,
      boxShadow: "none",
    },
    "& .fui-Tab[data-fui-focus-visible]": {
      boxShadow: "none",
    },
    // Botões do Fluent: o foco de teclado deles (`[data-fui-focus-visible]`)
    // é uma borda + `box-shadow` rente ao botão, sem afastamento. Troca pelo
    // mesmo anel de cima. `!important`: a regra do Fluent é classe+atributo.
    "& .fui-Button[data-fui-focus-visible]": {
      // Griffel não aceita a abreviada `borderColor`; `shorthands` expande nas
      // quatro bordas.
      ...shorthands.borderColor("transparent !important"),
      boxShadow: "none !important",
      outline: `3px solid ${tokens.colorBrandStroke1} !important`,
      outlineOffset: `${FOCUS_OFFSET}px !important`,
    },
    // Botões focados pelo CONTROLE (ou pelas setas): o `.focus()` da
    // navegação não liga o `data-fui-focus-visible` do Fluent, então o anel
    // vem daqui enquanto o `<html>` tem `data-nav-focus` (ver
    // lib/focusNav.ts — sai no primeiro clique do mouse).
    ":global(html[data-nav-focus]) & button:focus": {
      ...shorthands.borderColor("transparent !important"),
      boxShadow: "none !important",
      outline: `3px solid ${tokens.colorBrandStroke1} !important`,
      outlineOffset: `${FOCUS_OFFSET}px !important`,
    },
  },

  rail: {
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    // Itens a cada 56 epx, avatar centrado em y = 31 (app Xbox, metrics.ts).
    rowGap: `${M.RAIL_GAP}px`,
    // Com zoom alto, o sino, as Configurações e a energia continuam acessíveis.
    overflowY: "auto",
    scrollbarWidth: "none",
    "@media (max-height: 500px)": { rowGap: "clamp(2px, calc(10vh - 34px), 4px)" },
    paddingTop: `${M.RAIL_TOP}px`,
    paddingBottom: `${M.RAIL_TOP}px`,
    borderRight: "none",
    // Hierarquia visual (Fluent 2): chrome de navegação persistente fica um
    // tom ACIMA do conteúdo (`colorNeutralBackground1`), não no mesmo tom —
    // é o que separa a rail (estrutural, sempre visível) da área de
    // conteúdo (rola por baixo). Mesmo tom que os cards/paineis já usam
    // (`useCardStyles`, diálogos), então o rail lê como "uma superfície",
    // igual a eles.
    backgroundColor: tokens.colorNeutralBackground2,
  },
  railSpacer: { flexGrow: 1 },
  railSep: {
    "@media (max-height: 370px)": { display: "none" },
    flexShrink: 0,
    width: "28px",
    height: "1px",
    backgroundColor: tokens.colorNeutralStroke1,
    marginTop: "4px",
    marginBottom: "4px",
  },
  railItem: {
    position: "relative",
    borderRadius: tokens.borderRadiusLarge,
    // No foco de teclado (que o controle também liga) o Fluent volta o raio
    // para o dele (`borderRadiusMedium`); o mesmo raio aqui mantém a forma.
    "&[data-fui-focus-visible]": { borderRadius: tokens.borderRadiusLarge },
    "--reemuFocusRadius": tokens.borderRadiusLarge,
    // !important: essa classe também vai num <Button> do Fluent (botão de
    // fechar) — o Button tem width/height/padding/minWidth próprios (do
    // tamanho "medium" default) que competiam com isso e deixavam ele fora
    // de proporção com o <NavLink> (um <a> puro, sem essa disputa).
    // 50×46 epx, o retângulo do item ativo no app Xbox.
    width: `${M.RAIL_ITEM_W}px !important`,
    height: `${M.RAIL_ITEM_H}px !important`,
    "@media (max-height: 500px)": {
      height: "clamp(32px, calc(10vh - 2px), 36px) !important",
      width: "44px !important",
    },
    minWidth: "0 !important",
    maxWidth: "none !important",
    padding: "0 !important",
    display: "grid",
    alignItems: "center",
    justifyItems: "center",
    flex: "none",
    color: tokens.colorNeutralForeground3,
    textDecorationLine: "none",
    // Ícone de 24 epx, como na rail do app Xbox (múltiplo de 4: o SVG não
    // borra).
    fontSize: `${M.RAIL_ICON}px`,
    border: "none",
    backgroundColor: "transparent",
    cursor: "pointer",
    transitionProperty: "background-color, color",
    transitionDuration: tokens.durationFast,
    transitionTimingFunction: tokens.curveEasyEase,
    ":hover": {
      backgroundColor: RAIL_HL,
      color: tokens.colorNeutralForeground1,
    },
    ":focus": {
      backgroundColor: RAIL_HL,
      color: tokens.colorNeutralForeground1,
    },
    ":active": { backgroundColor: RAIL_HL_PRESS },
    // Página atual: a cor do tema com a mesma camada por cima, pra não
    // ficar mais apagada que o hover.
    '&[aria-current="page"]': {
      backgroundColor: "var(--reemuActiveBg)",
      backgroundImage: layer(RAIL_HL),
      color: "var(--reemuActiveFg)",
    },
    '&[aria-current="page"]:active': { backgroundImage: layer(RAIL_HL_PRESS) },
    // Zoom só no glifo (não na pílula inteira) — cresce suave no hover/foco
    // e volta sozinho ao sair, via transition no próprio ícone.
    // Cresce pelo TAMANHO (redesenha nítido), não por `scale` (que amplia a
    // imagem já rasterizada — borrava no Windows): 24 → ~29 epx.
    "& svg": {
      fontSize: "1em",
      transitionProperty: "font-size, transform",
      transitionDuration: tokens.durationGentle,
      transitionTimingFunction: tokens.curveEasyEase,
    },
    "&:hover svg, &:focus svg, &:focus-visible svg": {
      fontSize: "1.2em",
    },
    // Feedback de clique: encolhe (zoom out) no instante do toque/clique —
    // Griffel prioriza o bucket `:active` acima de `:hover`/`:focus`, então
    // isto já ganha deles sem precisar de `!important`.
    "&:active svg": {
      transform: "scale(0.85)",
    },
    "@media (prefers-reduced-motion: reduce)": {
      "& svg": { transitionProperty: "none" },
    },
  },
  railButtonIcon: {
    // O slot de ícone do <Button> do Fluent tem tamanho FIXO (20px, ver
    // fui-Button__icon) — não acompanha o fontSize do railItem (nem o
    // aumento no foco) como o ícone cru do <NavLink>. Reajusta pra igualar.
    "& .fui-Button__icon": {
      fontSize: "1em",
      width: "1em",
      height: "1em",
    },
  },
  // Botão do avatar: vai junto com `railItem` (mesmo hover, clique e anel
  // de foco dos itens da rail, como no app Xbox). A caixa de 46 sobe 7 pra o
  // avatar continuar centrado em y = 31, e o 1º item segue em y = 64
  // (8 + 46 + rowGap 10).
  railBrand: {
    "@media (max-height: 500px)": { marginTop: "0" },
    marginTop: "-7px",
    lineHeight: 0,
    // `<button>` sem `tabindex`: a regra global de `.app` não pega.
    ":focus": {
      outlineWidth: "3px",
      outlineStyle: "solid",
      outlineColor: tokens.colorBrandStroke1,
      outlineOffset: `${FOCUS_OFFSET}px`,
      boxShadow: "none",
    },
  },

  main: {
    position: "relative",
    display: "flex",
    flexDirection: "column",
    minWidth: 0,
    minHeight: 0,
  },
  topbar: {
    position: "absolute",
    top: 0,
    right: 0,
    left: 0,
    zIndex: 2,
    display: "flex",
    alignItems: "center",
    columnGap: "12px",
    // Controles a partir de y = 32; altura total = TOPBAR_CLEARANCE.
    paddingTop: `${M.TOPBAR_TOP}px`,
    paddingBottom: "16px",
    paddingLeft: TOPBAR_PAD_L,
    // Mesmas margens do conteúdo (ver `metrics.ts`).
    paddingRight: TOPBAR_PAD_R,
    boxSizing: "border-box",
    flexShrink: 0,
    backgroundColor: "transparent",
    backgroundImage: "none",
    border: "none",
    boxShadow: "none",
  },
  topbarSpacer: { flexGrow: 1 },
  // Página do jogo (`/rom/...`, arte do jogo de fundo): controle, rede e
  // relógio sempre brancos, em qualquer tema e modo (pedido do usuário,
  // 2026-11-14), com uma sombra leve pra ler sobre arte clara.
  topbarOnArt: {
    // o relógio e os ícones têm cor própria (`clock`, `gamepadStatus`)
    "& > *": {
      color: "#ffffff !important",
      filter: "drop-shadow(0 1px 2px rgba(0, 0, 0, 0.55))",
    },
  },
  // Botões de ícone "soltos" da topbar/rail (Voltar, Tela cheia, Adicionar
  // ROM, Gerenciar biblioteca…) — cor/borda continuam no `navBtn` local de
  // cada tela; aqui só width/height/fontSize: o alvo mínimo de 32 epx, um
  // degrau abaixo do `railItem` (40). `!important`: o `<Button>` do Fluent
  // injeta width/height/padding próprios do tamanho "medium" depois da nossa
  // classe.
  navIconBtn: {
    flexShrink: 0,
    borderRadius: tokens.borderRadiusLarge,
    // No foco de teclado (que o controle também liga) o Fluent volta o raio
    // para o dele (`borderRadiusMedium`); o mesmo raio aqui mantém a forma.
    "&[data-fui-focus-visible]": { borderRadius: tokens.borderRadiusLarge },
    "--reemuFocusRadius": tokens.borderRadiusLarge,
    width: `${M.TARGET_MIN}px !important`,
    height: `${M.TARGET_MIN}px !important`,
    minWidth: "0 !important",
    // O Fluent injeta `max-width: 32px` sozinho em `<Button icon>` sem
    // texto (pra travar o botão "quadrado") — sem isto, `max-width` vence
    // o `width` acima (regra do CSS, independe de `!important`) e o botão
    // nunca cresce além de 32px.
    maxWidth: `${M.TARGET_MIN}px !important`,
    padding: "0 !important",
    fontSize: "16px !important",
    // O slot de ícone do <Button> tem tamanho fixo (20px) — não acompanha o
    // fontSize acima sozinho (mesmo caso do `railButtonIcon`).
    "& .fui-Button__icon": {
      fontSize: "1em",
      width: "1em",
      height: "1em",
    },
  },
  // Ícone um pouco maior no mesmo botão (voltar, adicionar ROM, gerenciar
  // biblioteca) — vem depois de `navIconBtn` no mergeClasses.
  navIconLg: {
    fontSize: `${M.ICON}px !important`,
  },
  // Avatar do perfil (rail): um degrau abaixo do `railItem`, como sempre
  // foi em relação aos ícones de navegação abaixo dele.
  railAvatarSize: {
    width: "32px !important",
    height: "32px !important",
  },
  iconBtn: {
    width: "38px",
    height: "38px",
    display: "grid",
    alignItems: "center",
    justifyItems: "center",
    borderRadius: shell.radius,
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: tokens.colorNeutralBackground3,
    color: tokens.colorNeutralForeground1,
    fontSize: "17px",
    cursor: "pointer",
    ":hover": { backgroundColor: tokens.colorNeutralBackground3 },
    ":disabled": { opacity: 0.4, cursor: "default" },
  },
  // Busca global em cápsula, centralizada pela caixa e com o fundo da sidebar.
  search: {
    position: "absolute",
    borderRadius: tokens.borderRadiusCircular,
    "--reemuFocusRadius": tokens.borderRadiusCircular,
    left: "50%",
    transform: "translateX(-50%)",
    // 500 epx, como a busca do app Xbox — centralizada na área à direita da
    // rail.
    width: `${M.SEARCH_W}px`,
    // Centralizada, então reserva dos dois lados o que os botões da direita ocupam:
    // em janela estreita ela encolhe em vez de cobri-los.
    maxWidth: "calc(100% - 480px)",
    minWidth: "160px",
    "@media (max-width: 760px)": {
      position: "static",
      transform: "none",
      flex: "1 1 0",
      minWidth: 0,
      maxWidth: "none",
      width: "0px",
      "& input": { minWidth: 0 },
    },
    backgroundColor: `${tokens.colorNeutralBackground2} !important`,
    ":hover:not(:focus-within)": {
      backgroundColor: `color-mix(in srgb, ${tokens.colorNeutralBackground2}, ${tokens.colorNeutralForeground1} 8%) !important`,
    },
    ":focus-within": {
      backgroundColor: `color-mix(in srgb, ${tokens.colorNeutralBackground2}, ${tokens.colorNeutralForeground1} 14%) !important`,
    },
    "& input::placeholder": { color: tokens.colorNeutralForeground2, opacity: 1 },
    "& .fui-SearchBox__dismiss": {
      width: "22px",
      height: "22px",
      alignItems: "center",
      justifyContent: "center",
      borderRadius: tokens.borderRadiusCircular,
      "& > svg, & > .fui-Icon-font": { fontSize: "16px" },
      '&:not([aria-disabled="true"]):is(:hover, :focus)': {
        outline: `2px solid ${tokens.colorBrandStroke1} !important`,
        outlineOffset: "-2px !important",
      },
      "&::before": { display: "none" },
    },
    "::after": { display: "none" },
  },
  // Relógio do app Xbox no modo XBOX (print a 1366×768): "08:20" com 46 de
  // largura e algarismos de 14 de altura, branco, regular — 20 px na Segoe
  // UI Variable (48 × 14). Em px da tela de referência: o zoom da interface
  // (`lib/uiScale.ts`) escala junto com o resto em outros tamanhos de tela.
  clock: {
    "@media (max-width: 520px)": { display: "none" },
    // Centralizado pela caixa, a DIN fica acima do centro dos botões ao lado.
    position: "relative",
    top: "1px",
    color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground1})`,
    textShadow: "var(--reemuWallpaperTextShadow, none)",
    fontVariantNumeric: "tabular-nums",
    fontFamily: "var(--reemuFontDisplay)",
    fontSize: "20px",
    fontWeight: tokens.fontWeightSemibold,
    lineHeight: 1,
    letterSpacing: "0.01em",
  },
  gamepadStatus: {
    display: "flex",
    alignItems: "center",
    // Mesma cor do relógio ao lado (`clock`).
    color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground1})`,
    // 28 px: o desenho do controle ocupa ~58% da altura da caixa (y 4,5 a
    // 16 no quadro de 20), então fica com ~16 de altura — entre os
    // algarismos do relógio (14) e o ícone vertical do Xbox (20).
    fontSize: "28px",
    // Caixa do tamanho exato do ícone, pra a topbar (`alignItems: center`)
    // centralizar o desenho junto com o botão de tela cheia e o relógio. Sem
    // isto a caixa tinha a altura de linha do texto (~1,33 × 28) e o `<svg>`
    // inline ficava na linha de base, fora do meio.
    lineHeight: 0,
    height: "28px",
    "& svg": { display: "block" },
  },
  scroll: {
    scrollBehavior: "smooth",
    flexGrow: 1,
    minWidth: 0,
    overflowY: "auto",
    scrollbarGutter: "stable",
    boxSizing: "border-box",
    // Camada própria: o `zIndex` de dentro (card em hover/foco = 2, abas do
    // detalhe = 10) fica preso aqui e nunca passa por cima da `.topbar`
    // (`zIndex: 2`, antes no DOM — no empate o card ganhava e cobria a busca).
    isolation: "isolate",
    // Limpa a `.topbar` flutuante e deixa o respiro do Xbox (y = 116).
    paddingTop: `var(--reemuPageTop, ${PAGE_TOP})`,
    // A rolagem do foco (`scrollIntoView`, lib/focusNav.ts) conta a topbar
    // como área coberta: voltando com o controle pro destaque, a página
    // rola até ele aparecer INTEIRO abaixo da topbar (antes ficava cortado
    // embaixo dela, print do usuário).
    scrollPaddingTop: `var(--reemuPageTop, ${PAGE_TOP})`,
    // Mesmo padding da `.topbar` — o conteúdo alinha com o botão de voltar
    // (esquerda) e o fim do relógio (direita).
    paddingLeft: PAGE_PAD_L,
    paddingRight: SCROLL_PAD_R,
    // Área segura de baixo + a barra de dicas, que não pode cobrir nada.
    paddingBottom: `${M.PAGE_PAD_B}px`,
  },
});

/** Animações de entrada compartilhadas (estilo Xbox full-screen: fade + subida
 *  suave, com stagger por índice via `animationDelay` inline). */
export const useMotionStyles = makeStyles({
  riseIn: {
    animationName: {
      from: { opacity: 0, transform: "translateY(10px)" },
      to: { opacity: 1, transform: "translateY(0)" },
    },
    animationDuration: tokens.durationGentle,
    animationTimingFunction: tokens.curveDecelerateMid,
    // `backwards`: ver RouteTransition (texto nítido depois da entrada)
    animationFillMode: "backwards",
    "@media (prefers-reduced-motion: reduce)": {
      animationName: "none",
      opacity: 1,
      transform: "none",
    },
  },
  fadeIn: {
    animationName: { from: { opacity: 0 }, to: { opacity: 1 } },
    animationDuration: tokens.durationNormal,
    animationTimingFunction: tokens.curveEasyEase,
    animationFillMode: "backwards",
    "@media (prefers-reduced-motion: reduce)": {
      animationName: "none",
      opacity: 1,
    },
  },
});

/** Seções, cabeçalho, toolbar/chips, grade, estado vazio, gerenciar bibliotecas. */
export const useBrowseStyles = makeStyles({
  // Do fim de uma fileira ao título da próxima (app Xbox, metrics.ts).
  section: { marginTop: `${M.SECTION_GAP}px` },
  // Prateleira em destaque dentro de um card, como "Transmita seu próprio
  // jogo" no app Xbox (print a 3840×2160, 3,07 px por epx: 32 epx do card
  // aos cards de jogo). O card fica dentro das margens da
  // página (mesmas bordas do destaque e das outras prateleiras) e o
  // conteúdo dentro dele com o mesmo padding nos 4 lados — a prateleira
  // mede a própria largura (`Shelf`) e reajusta quantos cards cabem e o
  // tamanho deles (pedido do usuário).
  //
  // Fundo no tom do sidebar (abaixo), um degrau acima da página pela escala
  // do Fluent 2 ("Use lighter neutrals on surfaces").
  // Os cards de jogo dentro (`Background4` → `Background3`) ficam mais um
  // degrau acima. Degradê leve na diagonal entre a cor do sidebar (o rail,
  // `colorNeutralBackground2`) e a cor de destaque do tema: o canto de cima
  // à esquerda é o tom do rail com 14% do destaque e some no tom do rail
  // até 60% do card (pedido do usuário; o tom lembra o card "Transmita seu
  // próprio jogo" do app Xbox).
  featured: {
    padding: "32px",
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: tokens.colorNeutralBackground2,
    // Destaque do tema (`reemuBrandAccent`) a 35%, não a marca a 14%: com a
    // marca o canto ficava de 1,07:1 a 1,49:1 do fundo do card e o degradê
    // quase sumia (print do usuário, 2026-10-29); assim, medido nos 15
    // temas, fica de 1,52:1 (Alva claro) a 3,01:1 (alto contraste).
    backgroundImage: `linear-gradient(135deg, color-mix(in srgb, ${tokens.colorNeutralBackground2}, var(--reemuBrandAccent) 35%) 0%, ${tokens.colorNeutralBackground2} 60%)`,
    // Sem borda; a sombra dos cards gerais (`CARD_SHADOW`, aprovada no
    // "Adicionados recentemente" e levada aos outros em 2026-12-05).
    boxShadow: CARD_SHADOW,
  },
  featuredPlayed: {
    backgroundImage: `linear-gradient(135deg, color-mix(in srgb, ${tokens.colorNeutralBackground2}, var(--reemuBg3) 35%) 0%, color-mix(in srgb, ${tokens.colorNeutralBackground2}, var(--reemuBg4) 24%) 34%, ${tokens.colorNeutralBackground2} 60%)`,
  },

  grid: {
    display: "grid",
    // `auto-fit` + `minmax(MIN, 1fr)`: o número de colunas que cabem ainda
    // varia com a tela (de 2 na janela estreita a dezenas em 4K), mas cada
    // coluna ESTICA pra dividir a largura toda da linha — sem isto
    // (`auto-fill` + card de largura fixa em `vw`), a última coluna quase
    // nunca batia exatamente na borda direita do container (mesma borda
    // onde termina a topbar/relógio), sobrando uma faixa morta variável. Sem
    // teto: numa grade rala (poucos favoritos, poucos jogos de uma
    // plataforma) os cards crescem pra preencher mesmo assim — é o
    // comportamento "dinâmico" pedido, prioriza alinhar com a borda a manter
    // um teto de tamanho fixo.
    //
    // Mínimo = o MESMO tamanho do card das prateleiras da tela inicial
    // (`cardSizeCss`, 6 por fileira em 16:9).
    //
    // `auto-fill` (não `auto-fit`): com a linha cheia as colunas continuam
    // esticando até a borda; numa grade rala as colunas vazias ficam
    // reservadas e o card mantém o tamanho da prateleira — com `auto-fit`, 3
    // jogos viravam cards de 1/3 da tela cada, fora de escala com o resto do
    // app (revisão de UI, 2026-09-25).
    gridTemplateColumns: `repeat(auto-fill, minmax(${gameCardSize}, 1fr))`,
    rowGap: `${SHELF_GAP}px`,
    columnGap: `${SHELF_GAP}px`,
    "& > *": { width: "100%", minWidth: 0 },
  },

  toolbar: {
    display: "flex",
    alignItems: "center",
    columnGap: "10px",
    rowGap: "10px",
    marginTop: "6px",
    // Da última linha de filtros ao topo dos cards: 27, como na biblioteca
    // do app Xbox (print a 1366×768: filtros 180–211, chip 230–261, cards
    // em 289). É o espaço até a grade da aba Favoritos.
    marginBottom: "27px",
    flexWrap: "wrap",
  },
  // Botão-pílula dos filtros da biblioteca do app Xbox (print a 3840×2160,
  // 3,07 px por epx): 32 de altura, texto regular e borda de 1 epx mais
  // clara que o preenchimento (#6B7584 sobre #3E434B). O preenchimento é o
  // mesmo dos outros botões do tema (voltar, tela cheia, filtros da
  // biblioteca: `colorNeutralBackground2`, pedido do usuário); a borda sai
  // do tema ativo — o fundo da página misturado com a cor do texto.
  // Mesmo fundo, borda e raio do botão de tela cheia da barra superior
  // (`navBtn` no AppShell).
  pillBtn: {
    height: "32px",
    fontWeight: `${tokens.fontWeightRegular} !important`,
    backgroundColor: `${tokens.colorNeutralBackground2} !important`,
    border: `1px solid ${tokens.colorNeutralBackground2} !important`,
    color: `${tokens.colorNeutralForeground1} !important`,
    ":hover": {
      backgroundColor: `${tokens.colorNeutralBackground2Hover} !important`,
      border: `1px solid ${tokens.colorNeutralBackground2Hover} !important`,
    },
    ":active": {
      backgroundColor: `${tokens.colorNeutralBackground2Pressed} !important`,
    },
  },
  chip: {
    display: "inline-flex",
    alignItems: "center",
    columnGap: "6px",
    height: "32px",
    paddingLeft: "12px",
    paddingRight: "12px",
    borderRadius: tokens.borderRadiusCircular,
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    backgroundColor: "var(--reemuFillWeak)",
    color: tokens.colorNeutralForeground1,
    fontSize: tokens.fontSizeBase200,
    cursor: "pointer",
    ":hover": { backgroundColor: tokens.colorNeutralBackground3 },
  },
  chipOn: {
    border: `1px solid ${tokens.colorBrandStroke1}`,
    backgroundColor: "var(--reemuAccentSoft)",
  },
  count: {
    color: tokens.colorNeutralForeground3,
    fontSize: tokens.fontSizeBase200,
  },
  // Quantidade de jogos (ao lado do título da prateleira e a contagem geral
  // ao lado de "Adicionar ROM"): mesmo tamanho e peso do subtítulo da
  // prateleira (`SectionHeader`, medido no app Xbox).
  shelfCount: {
    color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground2})`,
    fontWeight: tokens.fontWeightRegular,
    fontSize: `${M.SECTION_SUB}px`,
    lineHeight: `${M.SECTION_SUB_LINE}px`,
  },

  libManage: {
    marginTop: "14px",
    paddingTop: "12px",
    paddingBottom: "12px",
    paddingLeft: "14px",
    paddingRight: "14px",
    border: `1px solid ${tokens.colorNeutralStroke2}`,
    borderRadius: shell.radius,
    backgroundColor: "var(--reemuFillWeak)",
    maxWidth: "640px",
  },
  libRow: {
    display: "flex",
    alignItems: "center",
    columnGap: "16px",
    paddingTop: "8px",
    paddingBottom: "8px",
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
    ":first-of-type": { borderTop: "none" },
  },
  libPath: {
    flexGrow: 1,
    minWidth: 0,
    fontSize: tokens.fontSizeBase100,
    overflowX: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
  },
});

/** Prateleira horizontal (faixas curadas da Início). */
export const useShelfStyles = makeStyles({
  wrap: {
    position: "relative",
    minWidth: 0,
    width: `calc(100% + ${2 * SHELF_PAD}px)`,
    maxWidth: "none",
    marginLeft: `-${SHELF_PAD}px`,
    marginRight: `-${SHELF_PAD}px`,
    // Compensa o padding do `.shelf` (folga pro anel de foco não ser
    // cortado pelo `overflow` do scroller — o 1º/último card de cada linha
    // só tem essa margem pra respirar, os do meio ainda têm o SHELF_GAP).
    marginTop: "-16px",
    marginBottom: "-16px",
  },
  // Prateleira que só mostra o que cabe (`fill`): não rola. `clip` (não
  // `hidden`) não cria contêiner de rolagem — o `scrollIntoView` do foco por
  // controle não tem o que deslocar, e o Y continua visível pro anel de foco
  // e o zoom da capa. Sem isto a fila "dançava" a cada foco (Windows,
  // 2026-09-25). `!important`: ganha do `overflowX: auto` de `.shelf`.
  shelfFit: {
    overflowX: "clip !important" as "clip",
    overflowY: "visible !important" as "visible",
    scrollSnapType: "none",
  },
  shelf: {
    display: "flex",
    minWidth: 0,
    width: "100%",
    maxWidth: "none",
    boxSizing: "border-box",
    // Sempre alinhado à esquerda: quem controla o preenchimento da linha é a
    // quantidade de cards (Shelf mede a largura), não `space-between` — que com
    // poucos itens abria buracos gigantes e jogava o último card pra fora.
    justifyContent: "flex-start",
    alignItems: "flex-start",
    columnGap: `${SHELF_GAP}px`,
    overflowX: "auto",
    scrollSnapType: "x proximity",
    scrollBehavior: "smooth",
    scrollbarWidth: "none",
    // Foco por controle centraliza o card na faixa (moveFocus faz o
    // scrollIntoView; isto dá a margem).
    scrollPaddingLeft: "48px",
    scrollPaddingRight: "48px",
    paddingTop: "16px",
    paddingBottom: "16px",
    paddingLeft: `${SHELF_PAD}px`,
    paddingRight: `${SHELF_PAD}px`,
    "::-webkit-scrollbar": { display: "none" },
    "& > *": {
      // `--reemuCardW` (px, calculado por `useShelfCapacity`/`Shelf.tsx` pra
      // encher a linha exatamente) tem prioridade; o nominal fica só de
      // fallback até a 1ª medição do `ResizeObserver` resolver (1º paint) ou
      // se JS estiver desligado.
      width: `var(--reemuCardW, ${gameCardSize})`,
      flexBasis: `var(--reemuCardW, ${gameCardSize})`,
      scrollSnapAlign: "start",
      flexShrink: 0,
      flexGrow: 0,
    },
  },
});

/** Cartão de jogo — arte + título + plataforma embaixo (modelo modo XBOX). */
export const useCardStyles = makeStyles({
  // O card É a imagem (quadrado). Sem escala no card — o zoom é na imagem.
  // O nome fica sobre a imagem e só aparece no hover/foco.
  card: {
    position: "relative",
    width: "100%",
    aspectRatio: "1 / 1",
    display: "block",
    border: "none",
    backgroundColor: "transparent",
    borderRadius: tokens.borderRadiusLarge,
    // SEM overflow:hidden aqui — quem clipa a arte/zoom é o `.art`
    // (embaixo), não o card inteiro.
    padding: 0,
    cursor: "pointer",
    textAlign: "left",
    color: "inherit",
    // O <Card> do Fluent desenha o próprio "anel" de foco via `::after` COM
    // BORDA (`[data-fui-focus-visible]`/`[data-fui-focus-within]`, ver
    // @fluentui/react-card useCardStyles) — some daqui. O anel que fica é o
    // `outline` global do `.app` (`& [tabindex]:focus`), o mesmo usado em
    // todo o resto do app pra navegação por controle. `!important` porque o
    // Card injeta essa regra DEPOIS da nossa (perde no empate de ordem).
    "&[data-fui-focus-visible]::after, &[data-fui-focus-within]::after": {
      border: "none !important",
    },
    "&:hover, &:focus-within, &:focus-visible": {
      zIndex: 2,
    },
    // Foco do card de jogo = foco padrão do app (ver `FOCUS_GLOW`): anel de
    // 3 px na cor de destaque, afastado 3 px, e um brilho curto por fora —
    // calibrado nos prints do dashboard do Xbox (docs/historico.md,
    // 2026-10-12; é o "Reveal Focus" da Microsoft, sem o pulso). Aqui o vão
    // entre o card e o anel é TRANSPARENTE (pedido do usuário): o anel é
    // `outline` (deixa o vão vazio e segue o raio do card no Chromium e no
    // WebKit atual) e o brilho vai num `::before` do tamanho da borda externa
    // do anel, porque `box-shadow` só pinta pra fora da caixa. Cabe na folga
    // da prateleira (`SHELF_PAD`, 16). Sem a sombra do <Card> em repouso.
    boxShadow: "none !important",
    "&:hover, &:focus, &:focus-visible, &:focus-within": {
      outlineWidth: "3px !important",
      outlineStyle: "solid",
      outlineColor: `${tokens.colorBrandStroke1} !important`,
      outlineOffset: `${FOCUS_OFFSET}px !important`,
    },
    "::before": {
      content: '""',
      position: "absolute",
      inset: "-4px",
      borderRadius: `calc(${tokens.borderRadiusLarge} + 4px)`,
      boxShadow: FOCUS_GLOW,
      opacity: 0,
      transitionProperty: "opacity",
      transitionDuration: tokens.durationNormal,
      transitionTimingFunction: tokens.curveEasyEase,
      pointerEvents: "none",
    },
    // O <Card> do Fluent põe `overflow: hidden` na raiz — cortava o brilho
    // (que fica fora da caixa). Quem recorta a arte/zoom é o `.art`.
    overflow: "visible !important",
    "&:hover::before": { opacity: 1 },
    "&:focus::before": { opacity: 1 },
    "&:focus-within::before": { opacity: 1 },
    // o card focado clareia um pouco, como no Xbox (#303030 → #454545)
    "&:hover [data-art]::after, &:focus-within [data-art]::after": {
      opacity: 1,
    },
    // zoom da imagem (não do card) — sutil, não um "salto"
    "&:hover [data-art] img, &:focus-within [data-art] img": {
      transform: "scale(1.045)",
    },
    // revela o nome sobreposto
    "&:hover [data-meta], &:focus-within [data-meta]": {
      opacity: 1,
      transform: "translateY(0)",
    },
    "@media (prefers-reduced-motion: reduce)": {
      "&:hover [data-art] img, &:focus-within [data-art] img": {
        transform: "none",
      },
    },
  },
  art: {
    position: "absolute",
    top: 0,
    right: 0,
    bottom: 0,
    left: 0,
    borderRadius: "inherit",
    overflowX: "hidden",
    overflowY: "hidden",
    backgroundImage: cardGradient,
    boxShadow: cardStroke,
    display: "grid",
    alignItems: "center",
    justifyItems: "center",
    // véu claro do card focado (ver `card`)
    "::after": {
      content: '""',
      position: "absolute",
      inset: 0,
      backgroundColor: "rgba(255, 255, 255, 0.08)",
      opacity: 0,
      transitionProperty: "opacity",
      transitionDuration: tokens.durationNormal,
      transitionTimingFunction: tokens.curveEasyEase,
      pointerEvents: "none",
    },
    "& img": {
      width: "100%",
      height: "100%",
      objectFit: "cover",
      objectPosition: "center",
      // Some até o onLoad disparar — uma capa remota ainda decodificando
      // (linha por linha) podia aparecer com uma faixa escura no topo por
      // um instante; agora só fica visível já pronta.
      opacity: 0,
      transitionProperty: "transform, opacity",
      // Zoom suave mas sem arrastar: nem o "salto" de antes nem lento demais.
      transitionDuration: `${tokens.durationSlow}, ${tokens.durationGentle}`,
      transitionTimingFunction: tokens.curveEasyEase,
      "&[data-loaded]": { opacity: 1 },
    },
  },
  meta: {
    position: "absolute",
    left: 0,
    right: 0,
    bottom: 0,
    // Cantos de baixo arredondados igual à arte — o card não clipa
    // (`overflow` fica na `.art`), então quem tem que ficar arredondado
    // por conta própria é cada camada. Os cantos seguem a caixa do card.
    borderBottomLeftRadius: "inherit",
    borderBottomRightRadius: "inherit",
    display: "flex",
    flexDirection: "column",
    rowGap: "1px",
    paddingTop: "18px",
    paddingBottom: "9px",
    paddingLeft: "10px",
    paddingRight: "10px",
    backgroundImage:
      "linear-gradient(to top, rgb(0 0 0 / 94%), rgb(0 0 0 / 72%) calc(100% - 18px), transparent)",
    opacity: 0,
    transform: "translateY(6px)",
    transitionProperty: "opacity, transform",
    transitionDuration: tokens.durationNormal,
    transitionTimingFunction: tokens.curveEasyEase,
    pointerEvents: "none",
    "@media (prefers-reduced-motion: reduce)": { transform: "none" },
  },
  titleText: {
    fontSize: tokens.fontSizeBase400,
    fontWeight: tokens.fontWeightSemibold,
    lineHeight: tokens.lineHeightBase400,
    color: "#ffffff",
    // Uma linha com reticências (pedido do dono do projeto, 2026-12-24); o
    // nome inteiro fica no `aria-label` do card.
    display: "-webkit-box",
    WebkitLineClamp: 1,
    WebkitBoxOrient: "vertical",
    overflowX: "hidden",
    overflowY: "hidden",
  },
  subText: {
    fontSize: tokens.fontSizeBase200,
    lineHeight: tokens.lineHeightBase200,
    color: "#e0e0e0",
    whiteSpace: "nowrap",
    overflowX: "hidden",
    textOverflow: "ellipsis",
  },
});

/** Barra de dicas de botão do controle (canto inferior direito). */
export const useHintStyles = makeStyles({
  // Chip HUD sempre escuro, IMUNE ao tema (igual overlay de botão de
  // controle em qualquer console/jogo — inclusive no próprio Xbox, os
  // glifos de botão ficam sobre um fundo escuro mesmo com o dashboard no
  // modo claro). Por isso o texto é branco literal, não um token que
  // inverteria com o tema e ficaria ilegível (branco no claro).
  //
  // Medidas do app Xbox no modo XBOX (print a 1366×768, "Ⓨ Pesquisar
  // Ⓑ Voltar"): barra de 42 de altura a 25 da direita e de baixo, fundo
  // #080809; anéis de 26 com contorno de ~2 e a letra na cor do botão;
  // texto ~19 regular; 8 de margem interna, 9 do anel ao texto, 17 entre
  // as dicas.
  hints: {
    position: "fixed",
    right: "25px",
    bottom: "25px",
    display: "flex",
    alignItems: "center",
    columnGap: "17px",
    height: "42px",
    boxSizing: "border-box",
    paddingLeft: "8px",
    paddingRight: "9px",
    borderRadius: tokens.borderRadiusMedium,
    // A transparência fica na cor de fundo para manter os rótulos e
    // glifos opacos. O texto branco mantém contraste sobre fundos claros.
    backgroundColor: "rgba(8, 8, 9, 0.46)",
    backdropFilter: "blur(16px)",
    border: "none",
    fontSize: "19px",
    fontWeight: tokens.fontWeightRegular,
    lineHeight: 1,
    color: "#ffffff",
    // Acima de `.fui-DialogSurface` e `.fui-OverlayDrawer` (1000000), para as
    // dicas (A) Selecionar / (B) Fechar continuarem visíveis em diálogos de tela cheia.
    zIndex: 1000001,
    pointerEvents: "none",
  },
  // Variante no meio da tela, embaixo (onboarding: o modal ocupa o centro e
  // o canto direito ficava colado nele — pedido do usuário).
  hintsInline: {
    position: "static",
    height: "auto",
    minHeight: "42px",
    maxWidth: "100%",
    marginInlineStart: "auto",
    paddingBlock: "8px",
    flexWrap: "wrap",
    justifyContent: "flex-end",
    rowGap: "8px",
  },
  hint: { display: "flex", alignItems: "center", columnGap: "9px" },
  glyph: {
    width: "26px",
    height: "26px",
    boxSizing: "border-box",
    borderRadius: "50%",
    // sem borda (pedido do usuário): o círculo é só o preenchimento
    border: "none",
    backgroundColor: "transparent",
    display: "grid",
    alignItems: "center",
    justifyItems: "center",
    // A grade centraliza a caixa da linha, mas a maiúscula fica 1,5 px abaixo
    // do meio dela (medido numa réplica); 3 px embaixo sobem o conteúdo
    // 1,5 px e a letra cai no centro do anel.
    paddingBottom: "3px",
    // letra maior dentro do círculo de 26 (pedido do usuário; era 13)
    fontSize: "17px",
    fontWeight: tokens.fontWeightSemibold,
    lineHeight: 1,
  },
  // O contorno e a letra usam a cor do botão do controle.
  face: {
    paddingBottom: 0,
    "& svg": { width: "26px", height: "26px" },
  },
  a: { color: "#16c60c" },
  b: { color: "#ff0000" },
  x: { color: "#0078d4" },
  y: { color: "#ffb900" },
  // o ícone (svg) não tem a folga da letra: sem o `paddingBottom` do glifo
  menu: {
    backgroundColor: "#ffffff",
    color: "#000000",
    paddingBottom: 0,
    "& svg": { width: "18px", height: "18px" },
  },
  // botões de ombro: pílula, porque o nome não cabe no círculo
  shoulder: {
    width: "auto",
    borderRadius: "13px",
    paddingLeft: "8px",
    paddingRight: "8px",
    paddingBottom: 0,
    fontSize: "13px",
    backgroundColor: "#ffffff",
    color: "#000000",
  },
});

// Página do jogo: altura dos botões do hero (o app Xbox usa 55) e o
// degradê que dissolve a arte do hero no fundo da página.
const HERO_BTN_H = 56;
// A arte fica inteira até 70% da altura da tela e se dissolve no fundo da
// página até 85% (pedido do usuário, 2026-10-29) — a camada `heroBackdrop`
// tem 85vh, então os stops em `vh` caem no lugar certo.
const HERO_FADE =
  "linear-gradient(180deg, #000 0, #000 70vh, transparent 85vh)";

/** Drawer flutuante (menu de pausa, Informações do jogo): afastado 24 das
 *  bordas e com o raio grande do app, como o guia do Xbox (pedido do usuário,
 *  2026-10-29). A raiz do OverlayDrawer do Fluent já é `position: fixed` com
 *  `top`/`bottom: 0` — o afastamento vai nos próprios `top`/`bottom` e no
 *  lado em que ele encosta (`side`), não em `margin`. */
export const floatingDrawer = (side: "left" | "right") =>
  ({
    top: `${DRAWER_GAP}px`,
    bottom: `${DRAWER_GAP}px`,
    [side]: `${DRAWER_GAP}px`,
    borderRadius: shell.radiusLg,
    overflow: "hidden",
    backgroundColor: tokens.colorNeutralBackground1,
    // Base neutra até 35% da altura, com 25% do destaque do tema no pé.
    backgroundImage: `linear-gradient(180deg, ${tokens.colorNeutralBackground1} 0%, ${tokens.colorNeutralBackground1} 35%, color-mix(in srgb, ${tokens.colorNeutralBackground1}, var(--reemuBrandAccent) 25%) 100%) !important`,
  }) as const;
const DRAWER_GAP = 24;

/** Página de detalhe do jogo (RomDetail) — estilo "página de jogo" do Xbox:
 *  hero com arte, título grande, botão Jogar, seções em painéis. */
export const useDetailStyles = makeStyles({
  // A página na altura da tela, com o card no pé: só rola se o conteúdo não
  // couber (janela pequena, interface ampliada), e nesse caso nada é cortado.
  root: {
    display: "flex",
    flexDirection: "column",
    rowGap: "20px",
    opacity: 1,
    transform: "translateY(0)",
    transitionProperty: "opacity, transform",
    transitionDuration: tokens.durationGentle,
    transitionTimingFunction: tokens.curveEasyEase,
    '&[data-loading="true"]': {
      opacity: 0.72,
      transform: "translateY(6px)",
    },
    "@media (prefers-reduced-motion: reduce)": {
      '&[data-loading="true"]': { transform: "none" },
    },
    minHeight: `calc(100vh - var(--reemuOverscan, 0) * 1vh - var(--reemuPageTop, ${PAGE_TOP}) - ${M.SAFE_Y}px)`,
    marginBottom: `-${M.PAGE_PAD_B - M.SAFE_Y}px`,
    // Com controle conectado, a barra de dicas fixa (`ButtonHints`, 42 px a
    // 25 px do fundo) sobrepõe os botões da direita do painel se a página
    // descer até `SAFE_Y`: devolve a folga de `--reemuScrollPadB` da `.scroll`.
    ":global(.reemu-app:has(.reemu-hints))": {
      minHeight: `calc(100vh - var(--reemuOverscan, 0) * 1vh - var(--reemuPageTop, ${PAGE_TOP}) - var(--reemuScrollPadB, ${M.PAGE_PAD_B}px))`,
      marginBottom: 0,
    },
  },
  hero: {
    position: "relative",
    // Colado no topo da página (atrás da topbar flutuante, igual à
    // referência de Store/app Xbox) — cancela a `paddingTop` que a
    // `.scroll` reserva pra topbar (`--reemuPageTop`) com margin negativo
    // em vez de deixar aquele vão em branco acima do hero.
    marginTop: "calc(-1 * var(--reemuPageTop, 0px))",
    // Sangria total nos lados também — cancela o padding lateral da
    // `.scroll` (mesmos `PAGE_PAD_L`/`SCROLL_PAD_R` que ela usa) pra o
    // hero ocupar a largura inteira da página, rente à rail de um lado e
    // à borda da janela do outro (`width:auto` + margin negativo já
    // estica sozinho, sem precisar declarar `width` à mão). `heroBody`
    // devolve esse respiro pro conteúdo (ícone/título) não ficar colado
    // na rail.
    marginLeft: `calc(-1 * ${PAGE_PAD_L})`,
    marginRight: `-${M.PAGE_PAD_R}px`,
    // Mais alto ainda (pedido do usuário) — a imagem precisa continuar
    // visível por trás da faixa de tabs, não só encostar nela. Calibrado
    // junto com `.tabsOverlap` (folga sobrando abaixo da linha de botões
    // continua maior que o quanto a faixa sobe, então não colide).
    // Cabe topbar + capa + ações + aviso de core e ainda sobra a faixa que
    // as abas sobrepõem (`.tabsOverlap`). 420 epx: a arte do app Xbox se
    // dissolve no fundo por volta de y = 420 (1366×768). Depois, mais alto
    // ainda (pedido do usuário, 2026-10-17): o conteúdo desceu 36 pra
    // começar no `PAGE_TOP` (ver `heroBody`) e a arte ganhou mais ~64.
    // Ocupa o que sobra acima do card; o mínimo é a altura do próprio conteúdo.
    flexGrow: 1,
    // Sem raio: hero de sangria total (encosta na rail e na borda da
    // janela) não tem mais canto pra arredondar, igual à referência.
    borderRadius: 0,
    display: "flex",
    // Modelo "página de produto de loja" (não mais "hub Xbox" com texto
    // ancorado embaixo): ícone + título + botões ficam no TOPO do hero, o
    // resto do banner só é pano de fundo decorativo.
    alignItems: "flex-start",
  },
  // Fundo do hero (degradê, arte e véu) numa camada própria, mais alta que
  // o hero: o hero segura o lugar das abas (`tabsOverlap` sobe sobre ele) e
  // a arte desce até 70% da tela por trás das abas e do painel. `zIndex -1`
  // dentro do contexto de empilhamento do `root` (o `transform` cria um):
  // fica atrás de todo o conteúdo da página. A máscara vai na camada
  // inteira — arte, véu e fundo somem juntos, sem corte reto, como na
  // página de jogo do app Xbox.
  heroBackdrop: {
    position: "absolute",
    top: 0,
    left: 0,
    right: 0,
    height: "max(85vh, 100%)",
    zIndex: -1,
    overflow: "hidden",
    pointerEvents: "none",
    backgroundImage: elevGradient,
    maskImage: HERO_FADE,
    WebkitMaskImage: HERO_FADE,
  },
  heroArt: {
    position: "absolute",
    top: 0,
    right: 0,
    bottom: 0,
    left: 0,
    width: "100%",
    height: "100%",
    objectFit: "cover",
  },
  heroScrim: {
    position: "absolute",
    top: 0,
    right: 0,
    bottom: 0,
    left: 0,
    // Escurecimento leve na arte inteira (pedido do usuário, 2026-10-31) e um
    // véu mais forte no canto SUPERIOR-esquerdo (ícone/título, texto branco).
    // A arte se dissolve no fundo da página pela máscara do `heroBackdrop`.
    backgroundImage: [
      "linear-gradient(rgba(0,0,0,0.25), rgba(0,0,0,0.25))",
      "linear-gradient(90deg, rgba(0,0,0,0.45) 0%, transparent 45%)",
      "linear-gradient(180deg, rgba(0,0,0,0.6) 0%, rgba(0,0,0,0.22) 32%, transparent 58%)",
    ].join(", "),
  },
  heroBody: {
    position: "relative",
    zIndex: 1,
    display: "grid",
    // Esquerda (nome e ações) mais larga; a direita (tempo jogado e, no
    // futuro, mais informações) fica com 30% (pedido do usuário).
    gridTemplateColumns: "minmax(0, 7fr) minmax(0, 3fr)",
    gridTemplateAreas: '"title activity" "actions activity"',
    columnGap: "32px",
    rowGap: "16px",
    "@media (max-width: 1020px)": {
      gridTemplateColumns: "minmax(0, 1fr)",
      gridTemplateAreas: '"title" "actions" "activity"',
    },
    // Esquerda usa o MESMO padding da página (`PAGE_PAD_L`, o `.hero` pai
    // cancelou com margin negativo) — ícone/título alinham com o resto do
    // conteúdo (tabs, título das seções) em vez de ficar colado na rail.
    paddingLeft: PAGE_PAD_L,
    paddingRight: PAGE_PAD_L,
    // As abas de baixo sobem 96 sobre o hero (`tabsOverlap`); o conteúdo
    // termina 24 acima delas (o TabList começa 20 abaixo do topo da seção):
    // 96 − 20 + 24 = 100. Com o hero no tamanho mínimo isso não muda nada;
    // quando o conteúdo cresce (capa, aviso de core), o hero cresce junto
    // e as abas não sobem por cima do aviso.
    paddingBottom: "100px",
    // O hero cola no topo (por baixo da topbar flutuante — ver `marginTop`
    // negativo em `.hero`); o conteúdo devolve a folga do topo da página
    // (`--reemuPageTop`, o `PAGE_TOP` de 116): a capa começa na mesma altura
    // do destaque da Início e dos títulos das outras telas (pedido do
    // usuário; antes ficava logo abaixo da topbar, em y = 80).
    paddingTop: "var(--reemuPageTop, 116px)",
    width: "100%",
    boxSizing: "border-box",
  },
  heroHeader: {
    gridArea: "title",
    display: "flex",
    flexDirection: "row",
    alignItems: "center",
    columnGap: "16px",
  },
  heroIcon: {
    flexShrink: 0,
    // 128 epx, cantos de 4, como a capa da página de jogo do app Xbox.
    width: "128px",
    height: "128px",
    borderRadius: tokens.borderRadiusMedium,
    objectFit: "cover",
    // Sem borda (pedido do usuário) — a sombra já separa a capa do banner.
    // Token da escala de elevação do Fluent 2, não um rgba fixo: a capa é um
    // "card without edge", nível 16 (fluent2.microsoft.design/elevation), e
    // o token acompanha o tema claro/escuro.
    boxShadow: tokens.shadow16,
    backgroundColor: tokens.colorNeutralBackground3,
  },
  // Capa ausente: igual ao `noArt` do `GameCard` (a galeria), no tamanho
  // da capa daqui (128).
  heroNoArt: {
    display: "flex",
    flexDirection: "column",
    alignItems: "center",
    justifyContent: "center",
    gap: "4px",
    padding: "10px",
    boxSizing: "border-box",
    textAlign: "center",
    backgroundImage: "linear-gradient(160deg, var(--reemuCardTop), var(--reemuCardBottom))",
    // contorno de 1 px do card, com a sombra de elevação da capa
    boxShadow: `inset 0 0 0 1px var(--reemuCardStroke), ${tokens.shadow16}`,
  },
  heroNoArtTitle: {
    color: tokens.colorNeutralForeground1,
    fontWeight: tokens.fontWeightRegular,
    fontSize: "14px",
    lineHeight: 1.25,
    overflowWrap: "anywhere",
    display: "-webkit-box",
    WebkitLineClamp: "3",
    WebkitBoxOrient: "vertical",
    overflow: "hidden",
  },
  heroNoArtSub: {
    color: tokens.colorNeutralForeground3,
    fontSize: "12px",
  },
  // Abas da página do jogo: abas e conteúdo num card só, as abas centralizadas e
  // o respiro de cima igual ao do painel (pedido do usuário, 2026-10-31). A cor
  // do texto volta a ser a do tema.
  // Sem caixa própria: só passa aos blocos de dentro a camada mais clara, como no
  // card das Configurações. O card visível é o `panel`.
  tabsCard: {
    "--colorNeutralBackground2": "var(--reemuSurface2)",
    "--colorNeutralBackground2Hover": "var(--reemuSurface2Hover)",
    "--colorNeutralBackground2Pressed": "var(--reemuSurface2Pressed)",
    "--colorNeutralBackground2Selected": "var(--reemuSurface2Selected)",
    "--colorNeutralBackground3": "var(--reemuSurface3)",
    "--colorNeutralBackground3Hover": "var(--reemuSurface3Hover)",
    "--colorNeutralBackground3Pressed": "var(--reemuSurface3Pressed)",
    "--colorNeutralBackground3Selected": "var(--reemuSurface3Selected)",
  },
  // Botões que abrem os dialogs da página do jogo, em colunas iguais como as
  // predefinições.
  panelButtons: {
    display: "grid",
    gridTemplateColumns: `repeat(auto-fit, minmax(${PANEL_BUTTON_MIN_WIDTH}, 1fr))`,
    gap: tokens.spacingHorizontalM,
  },
  heroTitleCol: {
    display: "flex",
    flexDirection: "column",
    minWidth: 0,
  },
  platform: {
    display: "block",
    fontSize: tokens.fontSizeBase300,
    fontWeight: tokens.fontWeightRegular,
    letterSpacing: "0.02em",
    // mesma cor do título do jogo (branco sobre o `heroScrim`, em qualquer
    // tema) — pedido do usuário; antes era a cor de marca do tema
    color: "#fff",
    marginBottom: "4px",
  },
  title: {
    // Título da página de jogo do app Xbox: ~36 epx, semibold.
    fontFamily: "var(--reemuFontDisplay)",
    fontSize: "36px",
    fontWeight: tokens.fontWeightSemibold,
    lineHeight: 1.2,
    margin: 0,
    // Sempre branco: o hero tem `heroScrim` escuro por baixo em qualquer
    // tema (claro ou escuro) — a cor do tema (`colorNeutralForeground1`)
    // ficaria ilegível no tema claro.
    color: "#fff",
  },
  badges: {
    display: "flex",
    alignItems: "center",
    columnGap: "8px",
    rowGap: "6px",
    marginTop: "8px",
    flexWrap: "wrap",
  },
  badge: {
    // Centraliza visualmente os glifos do Segoe UI dentro da altura do Badge.
    paddingBottom: "2px",
    // O fundo mantém contraste com o texto branco mesmo sobre artes claras.
    backgroundColor: "rgba(0, 0, 0, 0.6)",
    color: "#fff",
    ...shorthands.borderColor("rgba(255, 255, 255, 0.45)"),
  },
  // Descrição: fora do hero agora (modelo "página de loja" — banner só
  // com ícone/título/ações, sinopse vem depois, sobre o fundo normal da
  // página) — `.root` já dá o espaçamento (`rowGap`) entre ela e o hero.
  actions: {
    gridArea: "actions",
    display: "flex",
    // 16 epx entre os botões, como no app Xbox.
    columnGap: "16px",
    rowGap: "16px",
    alignItems: "center",
    flexWrap: "wrap",
    "& .fui-Button": {
      borderRadius: tokens.borderRadiusLarge,
      "--reemuFocusRadius": tokens.borderRadiusLarge,
    },
    // O `[tabindex]:focus` global do `.app` (useShellStyles) não cobre
    // `<button>` puro (o `<Button>` do Fluent não recebe `tabindex` — só
    // `a`/`input`/elementos com `tabindex` explícito ganham o anel dali).
    // Mesmo par de regras já usado em `usePauseStyles.scrim` (que também
    // precisa do seu próprio anel): apaga o "halo" nativo do Fluent
    // (`boxShadow`/`border-color` via `[data-fui-focus-visible]` na própria
    // raiz `.fui-Button`, não um `::after` como o Card) e desenha o anel
    // padrão do reemu direto no `:focus` (não só `:focus-visible`: o pulso
    // do gamepad foca via `.focus()` sem keydown).
    "& .fui-Button[data-fui-focus-visible]": {
      // o raio de repouso daqui (o do botão é o padrão do Fluent, então a
      // regra do index.css o levaria ao Medium no foco)
      borderRadius: `${tokens.borderRadiusLarge} !important`,
      border: "1px solid var(--reemuHeroActionBorder, transparent) !important",
      boxShadow: "none !important",
    },
    // Hover igual ao foco, como no card de jogo (pedido do usuário): anel e
    // brilho também com o mouse em cima. O brilho é um `::before` do tamanho
    // da borda externa do anel (o mesmo do index.css, regra 4).
    "& button:focus, & button:hover": {
      outline: `3px solid ${tokens.colorBrandStroke1} !important`,
      outlineOffset: `${FOCUS_OFFSET}px !important`,
      boxShadow: "none !important",
      overflow: "visible !important",
    },
    "& button": { position: "relative" },
    "& button:hover::before": {
      content: '""',
      position: "absolute",
      inset: "-4px",
      borderRadius: `calc(${tokens.borderRadiusLarge} + 4px)`,
      boxShadow: FOCUS_GLOW,
      pointerEvents: "none",
    },
  },
  // Favoritar/Editar/Informações/Remover: icon-only, quadrados de 56 epx (a altura
  // do "Jogar" ao lado; o "…" do app Xbox tem 56×55). `max-width` porque o
  // Fluent injeta um próprio que vence o `width` mesmo com `!important`.
  heroActionBtn: {
    "--reemuHeroActionBorder": `color-mix(in srgb, ${tokens.colorNeutralForeground1} 24%, transparent)`,
    border: "1px solid var(--reemuHeroActionBorder) !important",
    width: `${HERO_BTN_H}px !important`,
    height: `${HERO_BTN_H}px !important`,
    minWidth: "0 !important",
    maxWidth: `${HERO_BTN_H}px !important`,
    fontSize: `${M.ICON}px !important`,
    "& .fui-Button__icon": {
      fontSize: "1em",
      width: "1em",
      height: "1em",
    },
    // Sobre a arte do jogo o fundo é SÓLIDO, na cor do tema (pedido do
    // usuário, 2026-11-15): o preenchimento translúcido dos botões
    // (`buttonHooks.ts`) sumia sobre a imagem. `--reemuSurface1` é o
    // `Background1` do tema resolvido no `FluentProvider` — dentro do botão o
    // gancho redefine o `colorNeutralBackground1` para o translúcido.
    backgroundColor: "var(--reemuSurface1) !important",
    // Foco igual ao do card de jogo (pedido do usuário): além do anel e do
    // brilho, o botão clareia; hover igual ao foco, sólido também.
    ":hover, :focus": { backgroundColor: `${HERO_BTN_HOVER} !important` },
    ":hover:active": { backgroundColor: `${HERO_BTN_PRESSED} !important` },
  },
  heroActivity: {
    gridArea: "activity",
    alignSelf: "end",
    display: "flex",
    flexDirection: "column",
    rowGap: tokens.spacingVerticalM,
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: "rgba(0, 0, 0, 0.6)",
    boxShadow: "none",
    ":empty": { display: "none" },
    "& .fui-Button": {
      backgroundColor: "var(--reemuSurface1) !important",
      color: `${tokens.colorNeutralForeground1} !important`,
      ":hover, :focus": { backgroundColor: `${HERO_BTN_HOVER} !important` },
    },
  },
  heroStats: {
    display: "flex",
    alignItems: "center",
    columnGap: "8px",
    fontSize: tokens.fontSizeBase400,
    color: "#fff",
  },
  heroStatsIcon: { fontSize: `${M.ICON}px`, flexShrink: 0 },
  // Coração de favorito preenchido: cor de marca (mesmo token do "Nintendo
  // 64" no kicker do hero) em vez do branco padrão dos outros ícones —
  // destaca visualmente que está favoritado.
  // ícone (não texto): o destaque do tema, 3:1 garantido (`pickAccent`)
  favIconOn: { color: "var(--reemuBrandAccent)" },
  // Botão "Jogar": 180×56 epx com texto de 14.
  // Jogar online e Marcar partida, logo depois do Jogar: mesma altura dele,
  // largura do próprio texto.
  heroNetBtn: {
    height: `${HERO_BTN_H}px !important`,
    fontSize: `${tokens.fontSizeBase300} !important`,
    flexShrink: 0,
  },
  playBtn: {
    minWidth: "180px !important",
    height: `${HERO_BTN_H}px !important`,
    fontSize: `${tokens.fontSizeBase300} !important`,
    "--reemuButtonFontWeight": tokens.fontWeightSemibold,
    // foco igual ao do card de jogo: clareia como no hover do `primary`
    ":focus": { backgroundColor: tokens.colorBrandBackgroundHover },
  },
  // Remover: mesma cor de ícone das outras ações (pedido do usuário). O
  // vermelho só aparece no 2º toque pendente, abaixo.
  // 2º toque pendente: botão vermelho cheio — a confirmação fica visível
  // sem depender do tooltip.
  dangerConfirm: {
    backgroundColor: `${tokens.colorPaletteRedBackground3} !important`,
    color: "#ffffff !important",
  },
  // Mesmo espaço dos outros itens do hero (o `rowGap` de 16), sem margem a mais.
  noCoreBar: {
    gridColumn: "1 / -1",
    maxWidth: "720px",
  },
  section: { display: "flex", flexDirection: "column", rowGap: "10px" },
  // Puxa a seção de tabs (Emulador/Save states/Shader) por cima da borda
  // de baixo do hero — pedido do usuário, estilo "card flutuante"
  // (Netflix/Steam). `zIndex:10` garante que fica por cima da arte do
  // hero (que não declara z-index próprio, mas isto blinda contra
  // qualquer ordem de pintura).
  tabsOverlap: {
    position: "relative",
    zIndex: 10,
    // Sobe mais que antes (pedido do usuário — as tabs devem ficar um
    // pouco POR CIMA da imagem, não só encostadas nela). A imagem é bem
    // mais alta que a versão original (`.hero` acima) e o gradiente de
    // baixo foi reforçado junto (`.heroScrim`), então ainda sobra folga
    // abaixo da linha de botões — não colide (conferido até em janela
    // 1600×700, o caso mais apertado testado). -72: mais 16 pra cima
    // (pedido do usuário); a 1366×768 ainda sobram 47 até o aviso de core.
    // -96: subiu pra -120 e desceu 24 (pedidos do usuário, 2026-10-17),
    // com o `paddingBottom` do `heroBody` acompanhando.
    marginTop: "-96px",
    // Abas → painel: 24, como nas outras abas do app.
    rowGap: "24px",
  },
  sectionTitle: { fontSize: "16px", fontWeight: tokens.fontWeightSemibold, margin: 0 },
  panel: {
    display: "flex",
    flexDirection: "column",
    rowGap: "12px",
    paddingTop: "14px",
    paddingBottom: "14px",
    paddingLeft: "16px",
    paddingRight: "16px",
    borderRadius: shell.radiusLg,
    // Borda na MESMA cor do fundo (pedido do usuário) — fica "sem borda"
    // visualmente, sem tirar a propriedade (mantém a caixa com o mesmo
    // tamanho de antes, sem o realce de contorno).
    border: "1px solid var(--reemuSurface1)",
    // Sólido (não `--reemuFillWeak`, que é translúcido) — e sem `maxWidth`:
    // acompanha a largura do hero/ações acima, como o resto da página.
    backgroundColor: "var(--reemuSurface1)",
  },
  field: { display: "flex", flexDirection: "column", rowGap: "4px" },
  // Aba Shader: escolha à esquerda, ajustes do shader escolhido à direita.
  // Conteúdo dos dialogs de tela cheia: sem card de fundo, na altura do dialog.
  // Nos shaders cada coluna rola por dentro.
  dialogPanel: {
    display: "flex",
    flexDirection: "column",
    rowGap: "12px",
    height: "100%",
    minHeight: 0,
    boxSizing: "border-box",
  },
  shaderCols: {
    flexGrow: 1,
    minHeight: 0,
    display: "grid",
    gridTemplateColumns: "minmax(0, 1fr) minmax(0, 1fr)",
    gridTemplateRows: "minmax(0, 1fr)",
    columnGap: "48px",
  },
  shaderParams: {
    minHeight: 0,
    overflowY: "auto",
    padding: tokens.spacingHorizontalM,
  },
  // Escolha de shader (abas + lista de cards), na altura da coluna.
  shaderPicker: {
    display: "flex",
    flexDirection: "column",
    rowGap: "8px",
    minHeight: 0,
    // O painel já é `Background2`, o fundo dos cards: aqui eles sobem uma
    // camada (`reemuSurface3`, um passo mais claro — ver `liftTokens`), como
    // os cards sobre o card das Configurações.
    "--colorNeutralBackground2": "var(--reemuSurface3)",
    "--colorNeutralBackground2Hover": "var(--reemuSurface3Hover)",
    "--colorNeutralBackground2Pressed": "var(--reemuSurface3Pressed)",
    "--colorNeutralBackground2Selected": "var(--reemuSurface3Selected)",
  },
  // Mesma matemática do grid de 3 colunas do `CoreOptions` (`repeat(3,
  // minmax(0, 1fr))` + `columnGap: spacingHorizontalM`) — alinha a borda
  // direita do seletor de core com a da 1ª coluna das opções do core.
  stateRow: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    columnGap: "10px",
    paddingTop: "8px",
    paddingBottom: "8px",
    paddingLeft: "12px",
    paddingRight: "12px",
    borderRadius: shell.radius,
    backgroundColor: tokens.colorNeutralBackground3,
  },
  hint: {
    fontSize: tokens.fontSizeBase100,
    color: tokens.colorNeutralForeground3,
  },
  // Um terço da janela, com espaço para as abas e o botão de atualizar
  // mesmo na menor janela do app.
  infoDrawer: {
    ["--fui-Drawer--size" as string]: `min(max(320px, 33.34vw), calc(100vw - ${2 * DRAWER_GAP}px))`,
    ...floatingDrawer("right"),
  },
  infoBody: {
    display: "flex",
    flexDirection: "column",
    rowGap: "16px",
    // afasta a capa do cabeçalho do drawer
    paddingTop: "16px",
    paddingBottom: "24px",
  },
  infoSummary: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    gap: tokens.spacingHorizontalL,
    padding: tokens.spacingHorizontalM,
    borderRadius: shell.radius,
    backgroundColor: tokens.colorNeutralBackground2,
  },
  infoIdentity: {
    display: "flex",
    flexDirection: "column",
    alignItems: "flex-start",
    gap: tokens.spacingVerticalXS,
    flex: "1 1 140px",
    minWidth: 0,
  },
  infoGameTitle: {
    margin: 0,
    fontSize: tokens.fontSizeBase500,
    lineHeight: tokens.lineHeightBase500,
    fontWeight: tokens.fontWeightSemibold,
    overflowWrap: "anywhere",
  },
  infoCover: {
    width: "clamp(64px, 23%, 104px)",
    maxHeight: "140px",
    borderRadius: tokens.borderRadiusMedium,
    objectFit: "contain",
  },
  infoMediaGrid: {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fit, minmax(min(100%, 144px), 1fr))",
    gap: tokens.spacingHorizontalM,
  },
  infoShot: {
    width: "100%",
    aspectRatio: "16 / 9",
    objectFit: "contain",
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground3,
  },
  infoLogo: {
    width: "100%",
    aspectRatio: "16 / 9",
    objectFit: "contain",
    boxSizing: "border-box",
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground3,
  },
  // Seções da gaveta (Sobre o jogo / Descrição / Na sua biblioteca).
  // Galeria (aba da página do jogo): logo, vídeo e as capturas em grade
  // responsiva — 2 a 3 por linha na tela de referência.
  gallery: { display: "flex", flexDirection: "column", gap: tokens.spacingVerticalL },
  galleryLogo: { maxHeight: "96px", maxWidth: "320px", objectFit: "contain", alignSelf: "flex-start" },
  galleryVideo: {
    width: "100%",
    maxWidth: "720px",
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: "#000",
  },
  galleryGrid: {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fill, minmax(280px, 1fr))",
    gap: tokens.spacingHorizontalL,
  },
  galleryItem: { margin: 0, display: "flex", flexDirection: "column", gap: tokens.spacingVerticalXS },
  galleryShot: {
    width: "100%",
    aspectRatio: "4 / 3",
    objectFit: "cover",
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground3,
  },
  galleryCaption: { color: tokens.colorNeutralForeground3, fontSize: tokens.fontSizeBase200 },
  editMetadataContent: { scrollbarGutter: "stable" },
  editMetadataDialog: {
    width: "100%",
    boxSizing: "border-box",
    // Reserva espaço para o anel de foco dentro da área rolável do diálogo.
    padding: "6px",
  },
  editMetadataTabs: { marginLeft: 0 },
  editMetadataFields: { display: "flex", flexDirection: "column", gap: tokens.spacingVerticalL },
  editIdentityFields: {
    display: "grid",
    gridTemplateColumns: "repeat(auto-fit, minmax(min(100%, max(310px, 40%)), 1fr))",
    columnGap: tokens.spacingHorizontalL,
    rowGap: tokens.spacingVerticalS,
  },
  editPlatformHint: {
    gridColumn: "-2 / -1",
    color: tokens.colorNeutralForeground3,
  },
  infoToolbar: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    gap: tokens.spacingHorizontalS,
    marginTop: tokens.spacingVerticalS,
  },
  infoSection: {
    display: "flex",
    flexDirection: "column",
    rowGap: "10px",
    paddingTop: "4px",
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  infoHeading: {
    margin: "10px 0 2px",
    fontSize: tokens.fontSizeBase400,
    fontWeight: tokens.fontWeightSemibold,
    color: tokens.colorNeutralForeground1,
  },
  // Lista rótulo → valor em duas colunas (rótulos alinhados à esquerda).
  infoList: {
    margin: 0,
    display: "grid",
    gridTemplateColumns: "minmax(110px, 34%) 1fr",
    columnGap: "16px",
    rowGap: "12px",
    alignItems: "baseline",
  },
  // 12 px no mínimo — o guia de TV da Microsoft pede ≥12 px até pro texto
  // secundário (antes era fontSizeBase100, 10 px).
  infoLabel: {
    fontSize: tokens.fontSizeBase200,
    color: tokens.colorNeutralForeground3,
  },
  infoValue: {
    margin: 0,
    fontSize: tokens.fontSizeBase300,
    color: tokens.colorNeutralForeground1,
    overflowWrap: "anywhere",
  },
  infoTags: {
    display: "flex",
    flexWrap: "wrap",
    gap: "6px",
  },
  infoPara: {
    margin: 0,
    fontSize: tokens.fontSizeBase300,
    lineHeight: tokens.lineHeightBase400,
    color: tokens.colorNeutralForeground2,
  },
  infoFileName: {
    display: "block",
    fontWeight: tokens.fontWeightSemibold,
  },
  infoFileDir: {
    display: "block",
    marginTop: "2px",
    fontSize: tokens.fontSizeBase200,
    color: tokens.colorNeutralForeground3,
  },
});

// Estados das abas horizontais (biblioteca, detalhe do jogo,
// Configurações) — como no app Xbox
// (prints da biblioteca), com a cor primária do tema no lugar do branco:
// - mouse em cima: só o fundo cinza; apertando: um tom acima;
// - foco numa aba inativa: fundo cinza + anel de 2 a 5 de distância;
// - foco na aba ativa: fundo preenchido na cor primária, texto/ícone sobre
//   ela e sem o indicador.
// O `::before` do Fluent (risco cinza de hover/clique) sai: o fundo já marca
// (no foco ele vira o brilho, ver abaixo).
// `!important`: ganha do anel global do `.app` (`& .fui-Tab:focus`) e das
// regras do próprio Tab. Propriedades separadas, como a regra global.
const TAB_STATES = {
  "& .fui-Tab": {
    // Raio padrão do ReEmu (`metrics.RADIUS`).
    borderRadius: `${M.RADIUS}px`,
    color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground1}) !important`,
  },
  "& .fui-Tab__content": {
    color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground1}) !important`,
  },
  // Fora do foco o `::before` some; no foco ele vira o brilho por fora do
  // anel (index.css, regra 4) — sem isto as abas eram o único foco sem o
  // brilho do card de jogo (auditoria de foco, 2026-10-29). O fundo e a
  // altura do traço do Fluent saem pra sobrar só o brilho.
  "& .fui-Tab:not(:focus)::before": { display: "none" },
  "& .fui-Tab:focus::before": {
    backgroundColor: "transparent !important",
    height: "auto !important",
    width: "auto !important",
  },
  "& .fui-Tab:hover": {
    backgroundColor: `${tokens.colorNeutralBackground4} !important`,
  },
  "& .fui-Tab:active": {
    backgroundColor: `${tokens.colorNeutralBackground4Pressed} !important`,
  },
  // Foco como nas abas do app Xbox (prints do usuário, 2026-10-13): a aba
  // focada ganha o fundo de realce (#3E434B no Xbox = `Background3`, o
  // degrau acima da superfície); a SELECIONADA e focada é preenchida com a
  // cor primária do tema (`reemuBrandSolid`, texto em `reemuOnBrand` — par
  // com contraste garantido em `themes.test.ts`; no Xbox é o branco), sem o
  // traço de baixo. O anel é o padrão do app.
  "& .fui-Tab:focus": {
    backgroundColor: `${tokens.colorNeutralBackground3} !important`,
    // Foco padrão do app (ver `FOCUS_GLOW`).
    outlineWidth: "3px !important",
    // Sem `!important` (o tipo do Griffel não aceita); a global já é solid.
    outlineStyle: "solid",
    outlineColor: `${tokens.colorBrandStroke1} !important`,
    outlineOffset: `${FOCUS_OFFSET}px !important`,
    boxShadow: "none !important",
  },
  // A aba selecionada sob o mouse ganha o mesmo preenchimento do foco
  // (pedido do usuário, 2026-12-14); o anel continua só no foco.
  '& .fui-Tab[aria-selected="true"]:focus, & .fui-Tab[aria-selected="true"]:hover': {
    backgroundColor: "var(--reemuBrandSolid) !important",
  },
  '& .fui-Tab[aria-selected="true"]:focus .fui-Tab__content, & .fui-Tab[aria-selected="true"]:focus .fui-Tab__icon, & .fui-Tab[aria-selected="true"]:hover .fui-Tab__content, & .fui-Tab[aria-selected="true"]:hover .fui-Tab__icon':
    { color: "var(--reemuOnBrand) !important" },
  '& .fui-Tab[aria-selected="true"]:focus::after, & .fui-Tab[aria-selected="true"]:hover::after': {
    opacity: 0,
  },
} as const;

/** Menu de pausa da PlayScreen (fora do `.xb-app`, então tem seu próprio
 *  anel de foco pra navegação por controle). */
export const usePauseStyles = makeStyles({
  // Superfície do OverlayDrawer do menu de pausa: 480 de largura (a variável
  // do Fluent, como a gaveta de Informações da página do jogo). O drawer
  // fica num portal fora do `.xb-app`, então traz o próprio anel de foco
  // (`:focus`, não só `:focus-visible`: o controle foca via `.focus()`).
  drawer: {
    ["--fui-Drawer--size" as string]: `min(480px, calc(100vw - ${2 * DRAWER_GAP}px))`,
    ...floatingDrawer("left"),
    color: tokens.colorNeutralForeground1,
    "& a:focus, & button:focus": {
      outline: `3px solid ${tokens.colorBrandStroke1} !important`,
      outlineOffset: `${FOCUS_OFFSET}px !important`,
      boxShadow: "none !important",
    },
    // O <Button> do Fluent muda a própria borda e põe um box-shadow no foco
    // de teclado; o anel que sobra é o outline acima.
    "& .fui-Button[data-fui-focus-visible]": {
      border: "1px solid transparent !important",
      boxShadow: "none !important",
    },
  },
  // Cabeçalho: as abas e, embaixo, o título da aba ativa.
  header: {
    display: "flex",
    flexDirection: "column",
    rowGap: "8px",
    paddingBottom: "4px",
  },
  // Corpo do drawer: é ele que rola (`DrawerBody`); o espaço lateral deixa o
  // anel de foco dos itens sem corte.
  drawerBody: {
    paddingTop: "8px",
    paddingBottom: "8px",
    paddingLeft: "22px",
    paddingRight: "22px",
  },
  title: {
    fontFamily: "var(--reemuFontDisplay)",
    fontSize: "18px",
    fontWeight: tokens.fontWeightSemibold,
    margin: "8px 0 6px",
  },
  // Abas só de ícone no topo, com LB/RB (ou Q/E) nas pontas como no guia
  // do Xbox; separadas do conteúdo por um traço.
  tabsRow: {
    display: "flex",
    alignItems: "center",
    columnGap: "8px",
    paddingBottom: "8px",
    borderBottom: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  tabs: {
    ...TAB_STATES,
    flexGrow: 1,
    justifyContent: "space-around",
    "& .fui-Tab": {
      ...TAB_STATES["& .fui-Tab"],
      padding: "10px 14px",
    },
    "& .fui-Tab__icon": { fontSize: `${M.ICON}px`, width: "1em", height: "1em" },
    "& .fui-Tab::after": {
      left: "8px",
      right: "8px",
      height: "4px",
      borderRadius: tokens.borderRadiusCircular,
    },
    '& .fui-Tab[aria-selected="true"]::after': {
      backgroundColor: "var(--reemuBrandAccent)",
    },
  },
  // Aba Conquistas antes do RetroAchievements: ícone grande e o aviso
  soon: {
    display: "flex",
    flexDirection: "column",
    alignItems: "flex-start",
    rowGap: "12px",
    color: tokens.colorNeutralForeground2,
  },
  soonIcon: { fontSize: "48px", color: "var(--reemuBrandAccent)" },
  // LB/RB: só a dica visual do atalho (o leitor de tela já tem as abas)
  shoulder: {
    minWidth: "32px",
    padding: "4px 8px",
    borderRadius: tokens.borderRadiusMedium,
    border: `1px solid ${tokens.colorNeutralStroke1}`,
    backgroundColor: tokens.colorNeutralBackground3,
    color: tokens.colorNeutralForeground1,
    fontFamily: "inherit",
    fontSize: tokens.fontSizeBase200,
    fontWeight: tokens.fontWeightSemibold,
    textAlign: "center",
  },
  // Conteúdo da aba: rola sozinho, as abas ficam paradas em cima. O padding
  // (com a margem negativa) deixa espaço pro anel de foco não ser cortado.
  // O anel (foco e hover) avança 6 px para fora de cada botão (3 de distância
  // e 3 de traço, `index.css`): com 4 px entre os itens, o do focado e o do
  // vizinho com o mouse se sobrepunham. 16 px (`spacingVerticalL`, escala de
  // espaçamento do Fluent 2) deixam 4 px livres entre os dois anéis.
  body: {
    display: "flex",
    flexDirection: "column",
    rowGap: tokens.spacingVerticalL,
    padding: "6px",
    margin: "-6px",
  },
  // Linha inteira com ícone e sem caixa em repouso, como no drawer de perfil.
  item: {
    justifyContent: "flex-start",
    width: "100%",
    maxWidth: "none",
    minHeight: "48px",
    columnGap: "12px",
    fontWeight: tokens.fontWeightRegular,
  },
  // Fileira de baixo: botões quadrados só de ícone (guia do Xbox)
  footer: {
    display: "flex",
    flexDirection: "row",
    justifyContent: "center",
    // Mesma folga entre os anéis da lista (ver `body`).
    columnGap: tokens.spacingHorizontalL,
    paddingTop: "14px",
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  iconAction: {
    width: "56px",
    height: "56px",
    minWidth: "56px",
    maxWidth: "56px",
    padding: 0,
  },
  states: {
    display: "flex",
    flexDirection: "column",
    rowGap: "8px",
    marginTop: "2px",
    marginBottom: "2px",
  },
  // Card do save state: miniatura à esquerda e, ao lado, nome, data e os
  // botões Carregar/Apagar — tudo alinhado à esquerda. Mesmo fundo e
  // contorno dos botões (`STROKE`, ≥3:1 em todos os temas).
  stateRow: {
    display: "flex",
    alignItems: "center",
    columnGap: "12px",
    padding: "8px",
    borderRadius: tokens.borderRadiusMedium,
    border: `1px solid ${STROKE}`,
    backgroundColor: tokens.colorNeutralBackground3,
    color: tokens.colorNeutralForeground1,
  },
  stateInfo: {
    display: "flex",
    flexDirection: "column",
    alignItems: "flex-start",
    rowGap: "6px",
    flexGrow: 1,
    minWidth: 0,
  },
  stateLabel: {
    fontSize: tokens.fontSizeBase200,
    lineHeight: 1.3,
    minWidth: 0,
  },
  // quebra linha quando não cabe (Carregar, Apagar e Substituir; textos
  // maiores em en/es)
  stateActions: { display: "flex", flexWrap: "wrap", columnGap: "8px", rowGap: "4px" },
  stateDate: {
    fontSize: tokens.fontSizeBase100,
    color: tokens.colorNeutralForeground3,
  },
});


/** Abas horizontais (`TabList`) no estilo do app Xbox: biblioteca, detalhe
 *  do jogo, Configurações. A lista vertical das Configurações usa o padrão do
 *  Fluent. */
export const useTabStyles = makeStyles({
  tabs: {
    ...TAB_STATES,
    // O texto da 1ª aba na mesma coluna do conteúdo de baixo, como nas
    // Configurações do Windows 11 (título da seção, rótulos e controles
    // começam no mesmo x): a aba tem 13 de padding + 2 do conteúdo do
    // Fluent, então a lista volta 15 — o fundo do hover/o anel da 1ª aba
    // ficam na margem (medido: texto em 155 com o conteúdo em 140).
    marginLeft: "-15px",
    "& .fui-Tab": {
      ...TAB_STATES["& .fui-Tab"],
      paddingTop: "11px",
      paddingBottom: "11px",
      paddingLeft: "13px",
      paddingRight: "13px",
    },
    "& .fui-Tab__content": {
      ...TAB_STATES["& .fui-Tab__content"],
      fontWeight: tokens.fontWeightRegular,
    },
    // como no console: só a aba ativa em negrito
    '& .fui-Tab[aria-selected="true"] .fui-Tab__content': {
      fontWeight: tokens.fontWeightBold,
    },
    "& .fui-Tab::after": {
      left: "3px",
      right: "3px",
      height: "4px",
      borderRadius: tokens.borderRadiusCircular,
    },
    // Indicador da aba ativa na cor de destaque do tema (no Serene, branco
    // como no app Xbox).
    '& .fui-Tab[aria-selected="true"]::after': {
      backgroundColor: "var(--reemuBrandAccent)",
    },
  },
});

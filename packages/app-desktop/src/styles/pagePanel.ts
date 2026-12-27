import { makeStyles, tokens } from "@fluentui/react-components";
import { CARD_SHADOW } from "./elevation";
import { PAGE_PAD_B, PAGE_TOP, SAFE_Y, SCROLLBAR_W } from "./metrics";

export const usePagePanelStyles = makeStyles({
  // O painel desce até a margem segura. A margem negativa compensa a reserva
  // de espaço que a área de rolagem da casca faz para os atalhos do controle.
  root: {
    height: `calc(100vh - var(--reemuOverscan, 0) * 1vh - var(--reemuPageTop, ${PAGE_TOP}px) - ${SAFE_Y}px)`,
    marginBottom: `-${PAGE_PAD_B - SAFE_Y}px`,
    minHeight: "240px",
    "@media (max-height: 500px)": {
      minHeight: 0,
      height: `calc(100vh - var(--reemuPageTop) - var(--reemuInsetY) - var(--reemuScrollPadB))`,
      marginBottom: 0,
    },
  },
  page: {
    height: "100%",
    display: "flex",
    flexDirection: "column",
    rowGap: tokens.spacingVerticalXL,
    "@media (max-height: 500px)": { rowGap: tokens.spacingVerticalM },
  },
  title: {
    margin: 0,
    // Corresponde à borda de 1 px dos botões no breadcrumb de Configurações.
    paddingBlock: "1px",
    color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground1})`,
    textShadow: "var(--reemuWallpaperTextShadow, none)",
    fontFamily: "var(--reemuFontDisplay)",
    fontSize: tokens.fontSizeHero700,
    lineHeight: tokens.lineHeightHero700,
    fontWeight: tokens.fontWeightBold,
  },
  // As superfícies internas têm contraste com o fundo principal do painel.
  card: {
    flexGrow: 1,
    minHeight: 0,
    display: "flex",
    // `Background1`, um pouco mais fechado nos temas claros (`liftTokens`)
    backgroundColor: "var(--reemuSurface1)",
    // Sem borda (pedido do usuário, como no modo XBOX); a sombra é a dos
    // cards gerais (`CARD_SHADOW`). Os cards de dentro ficam sem.
    boxShadow: CARD_SHADOW,
    borderRadius: tokens.borderRadiusLarge,
    overflow: "hidden",
    // Camadas de dentro (cards, linhas, campos): os tokens do Fluent viram
    // os `reemuSurface*` do tema — um passo fixo e sempre mais claro que o
    // fundo do card, em qualquer tema (ver `liftTokens` em themes.ts). Os
    // componentes do Fluent leem esses mesmos tokens (variáveis CSS), então
    // tudo aqui dentro acompanha.
    "--colorNeutralBackground2": "var(--reemuSurface2)",
    "--colorNeutralBackground2Hover": "var(--reemuSurface2Hover)",
    "--colorNeutralBackground2Pressed": "var(--reemuSurface2Pressed)",
    "--colorNeutralBackground2Selected": "var(--reemuSurface2Selected)",
    // campos (`filled-darker`) e superfícies de 3º nível
    "--colorNeutralBackground3": "var(--reemuSurface3)",
    "--colorNeutralBackground3Hover": "var(--reemuSurface3Hover)",
    "--colorNeutralBackground3Pressed": "var(--reemuSurface3Pressed)",
    "--colorNeutralBackground3Selected": "var(--reemuSurface3Selected)",
  },
  accentCard: {
    backgroundImage:
      "linear-gradient(135deg, color-mix(in srgb, var(--reemuSurface1), var(--reemuBrandAccent) 22%), var(--reemuSurface1) 58%)",
  },
  pane: {
    flexGrow: 1,
    minWidth: 0,
    overflowY: "auto",
    scrollbarGutter: "stable",
    padding: tokens.spacingHorizontalXXL,
    paddingRight: `calc(${tokens.spacingHorizontalXXL} - ${SCROLLBAR_W}px)`,
    // Permite rolar os últimos controles acima da barra de atalhos.
    paddingBottom: `${PAGE_PAD_B - SAFE_Y + 24}px`,
    "@media (max-width: 760px), (max-height: 500px)": {
      padding: "12px",
    },
  },
  // Card geral que não rola: 24 px nos quatro lados e só a lista de dentro
  // rola (`useSettingsCatalogStyles`), com o cabeçalho parado. Padrão de
  // BIOS, Núcleos, Molduras e Biblioteca, usado também em Minha rede e
  // Artigos do Alvanista (pedido do dono do projeto, 2026-12-20).
  paneFixed: {
    minHeight: 0,
    overflow: "hidden",
    "@media (max-height: 500px)": { overflowY: "auto" },
    scrollbarGutter: "auto",
    // A lista reserva `SCROLLBAR_W` para a barra; sem descontar aqui, o
    // conteúdo ficava a 30 px da borda direita.
    paddingRight: `calc(${tokens.spacingHorizontalXXL} - ${SCROLLBAR_W}px)`,
    paddingBottom: tokens.spacingHorizontalXXL,
  },
  paneWithPlayer: {
    paddingBottom: `${PAGE_PAD_B - SAFE_Y + 24 + 92}px`,
    scrollPaddingBottom: "140px",
  },
});

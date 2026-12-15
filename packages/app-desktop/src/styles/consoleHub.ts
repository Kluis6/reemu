import { makeStyles, tokens } from '@fluentui/react-components'
import { PAGE_PAD_B, PAGE_TOP } from './metrics'

/**
 * Folha de estilos canônica para telas de hub do ReEmu (Minha Rede, Conquistas,
 * Radar de Criadores e futuras páginas secundárias dentro do `AppShell`).
 *
 * Regras garantidas por construção (ver `docs/design/console-hub-ux.md`):
 * 1. Zero padding duplicado: `AppShell` (`.scroll`) já aplica `PAGE_TOP`,
 *    `PAGE_PAD_L`, `SCROLL_PAD_R` e `PAGE_PAD_B`.
 * 2. Superfícies 100% opacas sobre papéis de parede personalizados: painéis,
 *    barras de ferramentas, abas e cartões usam `var(--reemuSurface1)` e
 *    remapeiam controles filhos para `var(--reemuSurface2)` / `var(--reemuSurface3)`,
 *    nunca `var(--reemuControlFill)` (8% alfa) direto sobre o fundo da página.
 * 3. Alvo único de foco para controle (`interactiveCard`): cada cartão da grade é
 *    um `<button type="button">` completo, recebendo o anel de foco de 3 epx na
 *    cor de destaque do tema e abrindo a ação principal com `(A) Selecionar`.
 */
export const useConsoleHubStyles = makeStyles({
  page: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXL,
    minHeight: `calc(100vh - var(--reemuPageTop, ${PAGE_TOP}px) - var(--reemuScrollPadB, ${PAGE_PAD_B}px) - var(--reemuInsetY, 0px))`,
  },
  empty: {
    flexGrow: 1,
    minHeight: 0,
  },
  topRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  topActions: {
    display: 'inline-flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  solidBtn: {
    backgroundColor: `${tokens.colorNeutralBackground2} !important`,
    border: `1px solid ${tokens.colorNeutralBackground2} !important`,
    color: `${tokens.colorNeutralForeground1} !important`,
    ':hover': {
      backgroundColor: `${tokens.colorNeutralBackground2Hover} !important`,
      border: `1px solid ${tokens.colorNeutralBackground2Hover} !important`,
    },
    ':active': {
      backgroundColor: `${tokens.colorNeutralBackground2Pressed} !important`,
    },
  },
  tabSurface: {
    display: 'inline-flex',
    alignItems: 'center',
    paddingInline: '8px',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  tabs: {
    marginLeft: '0 !important',
    '& .fui-Tab': {
      color: `${tokens.colorNeutralForeground2} !important`,
    },
    '& .fui-Tab[aria-selected="true"], & .fui-Tab:is(:hover, :focus, :active)': {
      color: `${tokens.colorNeutralForeground1} !important`,
    },
  },
  heroCard: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalL,
    padding: tokens.spacingHorizontalXL,
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: 'var(--reemuSurface1)',
    backgroundImage:
      'linear-gradient(135deg, color-mix(in srgb, var(--reemuSurface1), var(--reemuBrandAccent) 22%) 0%, var(--reemuSurface1) 58%)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    ['--colorNeutralBackground2' as string]: 'var(--reemuSurface2)',
    ['--colorNeutralBackground3' as string]: 'var(--reemuSurface3)',
  },
  heroHeader: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalL,
  },
  heroIdentity: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalL,
    minWidth: 0,
  },
  heroIconBadge: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    width: '64px',
    height: '64px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface2)',
    color: 'var(--reemuBrandAccent)',
    boxShadow: '0 0 0 2px var(--reemuBrandAccent)',
    fontSize: '28px',
    flexShrink: 0,
  },
  heroMeta: {
    display: 'flex',
    flexDirection: 'column',
    gap: '6px',
    minWidth: 0,
  },
  heroTitleLine: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  heroActions: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  heroPill: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '6px',
    padding: '3px 10px',
    borderRadius: tokens.borderRadiusCircular,
    fontSize: '12px',
    fontWeight: tokens.fontWeightSemibold,
    backgroundColor: 'var(--reemuSurface3)',
    color: tokens.colorNeutralForeground1,
  },
  statsGrid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(4, minmax(0, 1fr))',
    gap: tokens.spacingHorizontalM,
    paddingTop: tokens.spacingVerticalM,
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
    '@media (max-width: 860px)': {
      gridTemplateColumns: 'repeat(2, minmax(0, 1fr))',
    },
  },
  statItem: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
    minWidth: 0,
  },
  statValueRow: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '6px',
    fontSize: '24px',
    fontFamily: 'var(--reemuFontDisplay)',
    fontWeight: tokens.fontWeightSemibold,
    lineHeight: 1.2,
    fontVariantNumeric: 'tabular-nums',
    color: tokens.colorNeutralForeground1,
  },
  statAccentIcon: {
    color: 'var(--reemuBrandAccent)',
    fontSize: '20px',
    flexShrink: 0,
  },
  statLabel: {
    color: tokens.colorNeutralForeground2,
    fontSize: '12.5px',
  },
  section: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalM,
  },
  toolbar: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: '10px',
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    ['--colorNeutralBackground2' as string]: 'var(--reemuSurface2)',
    ['--colorNeutralBackground3' as string]: 'var(--reemuSurface3)',
  },
  searchBox: {
    minWidth: '220px',
    maxWidth: '340px',
    flexGrow: 1,
  },
  scopeGroup: {
    display: 'inline-flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: '6px',
  },
  menuPopover: {
    overflowY: 'auto',
    maxHeight: '65vh',
  },
  radioMenuList: {
    '& .fui-MenuItemRadio__content': {
      order: 1,
      textAlign: 'left',
    },
    '& .fui-MenuItemRadio__checkmark': {
      order: 2,
    },
  },
  spotlightGrid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fill, minmax(min(340px, 100%), 1fr))',
    gap: tokens.spacingHorizontalM,
  },
  grid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fill, minmax(min(300px, 100%), 1fr))',
    gap: tokens.spacingHorizontalM,
  },
  interactiveCard: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    width: '100%',
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusLarge,
    '--reemuFocusRadius': tokens.borderRadiusLarge,
    border: 'none',
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    color: tokens.colorNeutralForeground1,
    textAlign: 'left',
    cursor: 'pointer',
    fontFamily: tokens.fontFamilyBase,
    transitionProperty: 'background-color',
    transitionDuration: tokens.durationFast,
    ':hover': {
      backgroundColor: 'var(--reemuSurface2Hover)',
    },
    ':focus-visible': {
      backgroundColor: 'var(--reemuSurface2Hover)',
    },
    ':active': {
      backgroundColor: 'var(--reemuSurface2Pressed)',
    },
  },
  // Indicadores do topo do card geral (Radar de Criadores, Minha rede):
  // ícone na cor de destaque, rótulo e número em negrito.
  statRow: {
    display: 'flex',
    flexWrap: 'wrap',
    alignItems: 'center',
    gap: `${tokens.spacingVerticalXS} ${tokens.spacingHorizontalXL}`,
    color: tokens.colorNeutralForeground2,
    minWidth: 0,
  },
  stat: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    fontSize: tokens.fontSizeBase300,
    lineHeight: tokens.lineHeightBase300,
    fontVariantNumeric: 'tabular-nums',
    '& strong': { color: tokens.colorNeutralForeground1 },
  },
  statIcon: { display: 'inline-flex', color: 'var(--reemuBrandAccent)', fontSize: '20px' },
  // Variante com o peso dos textos informativos de Configurações (intro da
  // página de Núcleos: 14px/20px regular, destaque em semibold) e ícone de
  // 16px, o par do Fluent para texto de 14px.
  statCompact: {
    gap: tokens.spacingHorizontalXS,
    '& strong': { fontWeight: tokens.fontWeightSemibold },
  },
  statIconCompact: { fontSize: '16px' },
  surfacePill: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '4px',
    padding: '2px 8px',
    borderRadius: tokens.borderRadiusSmall,
    backgroundColor: 'var(--reemuSurface2)',
    color: tokens.colorNeutralForeground1,
    fontSize: '12px',
    fontWeight: tokens.fontWeightSemibold,
    maxWidth: '100%',
  },
  cardTrailing: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    flexShrink: 0,
    color: tokens.colorNeutralForeground3,
    fontSize: '18px',
  },
  paginationRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
    padding: tokens.spacingVerticalS,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
})

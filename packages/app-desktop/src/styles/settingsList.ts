import { makeStyles, tokens } from '@fluentui/react-components'
import { SCROLLBAR_W } from './metrics'

export const SETTINGS_LIST_STATUS_WIDTH = '190px'

export const useSettingsCatalogStyles = makeStyles({
  root: { display: 'flex', flexDirection: 'column', height: '100%', minHeight: 0, gap: tokens.spacingVerticalM },
  header: {
    display: 'flex', flexDirection: 'column', flexShrink: 0, gap: tokens.spacingVerticalM,
    paddingInlineEnd: `${SCROLLBAR_W}px`,
  },
  filterRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  search: { flex: '1 1 230px', minWidth: 0, maxWidth: '420px' },
  filters: {
    flexWrap: 'wrap',
    rowGap: tokens.spacingVerticalS,
    '& .fui-Tab': {
      boxSizing: 'border-box',
      minWidth: '96px',
      paddingBlock: '5px',
      paddingInline: tokens.spacingHorizontalM,
      borderRadius: tokens.borderRadiusMedium,
      fontSize: tokens.fontSizeBase300,
    },
    '& .fui-Tab__content': { fontWeight: tokens.fontWeightRegular },
    '& .fui-Tab[aria-selected="false"]': {
      backgroundColor: 'var(--reemuControlFill)',
      color: tokens.colorNeutralForeground1,
      ':hover': { backgroundColor: 'var(--reemuControlFillHover)' },
      ':active': { backgroundColor: 'var(--reemuControlFillPressed)' },
    },
  },
  updateAll: { marginLeft: 'auto', flexShrink: 0 },
  list: {
    flexGrow: 1,
    minHeight: 0,
    overflowY: 'auto',
    overscrollBehavior: 'contain',
    scrollbarGutter: 'stable',
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    // Só o respiro pro anel de foco do último item: a folga da barra de
    // dicas (`PAGE_PAD_B`) já fica fora do cartão, no `AppShell` (pedido do
    // dono do projeto, 2026-12-20; antes eram 80 px dentro da rolagem).
    paddingBottom: tokens.spacingVerticalS,
  },
})

export const useSettingsListStyles = makeStyles({
  row: {
    display: 'grid',
    alignItems: 'center',
    columnGap: tokens.spacingHorizontalL,
    padding: tokens.spacingHorizontalM,
    boxSizing: 'border-box',
    flexShrink: 0,
    borderRadius: tokens.borderRadiusMedium,
    background: tokens.colorNeutralBackground2,
  },
  lead: { display: 'flex', alignItems: 'center', gap: tokens.spacingHorizontalM, minWidth: 0 },
  tile: {
    width: '48px',
    height: '48px',
    flexShrink: 0,
    display: 'grid',
    placeItems: 'center',
    borderRadius: tokens.borderRadiusMedium,
    // Ícone na cor do texto dos selos de render (OpenGL/Vulkan/DirectX), o
    // `ForegroundOnBrand` que o Badge preenchido do Fluent usa: branco na
    // maioria dos temas, escuro onde a marca é branca. O fundo tem 3:1
    // contra ele (`reemuSettingsTileBg`, `themes.ts`).
    backgroundColor: 'var(--reemuSettingsTileBg)',
    color: tokens.colorNeutralForegroundOnBrand,
    fontSize: '28px',
  },
  titleLine: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    columnGap: tokens.spacingHorizontalS,
    rowGap: tokens.spacingVerticalXS,
  },
  titleName: {
    display: 'inline-flex',
    alignItems: 'center',
    columnGap: tokens.spacingHorizontalXS,
    minWidth: 0,
  },
  installedCheck: {
    color: 'var(--reemuBrandText)',
    fontSize: '20px',
    flexShrink: 0,
  },
})

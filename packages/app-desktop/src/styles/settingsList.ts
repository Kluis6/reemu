import { makeStyles, tokens } from '@fluentui/react-components'
import { PAGE_PAD_B, SAFE_Y, SCROLLBAR_W } from './metrics'

export const SETTINGS_LIST_STATUS_WIDTH = '190px'

export const useSettingsCatalogStyles = makeStyles({
  root: {
    display: 'flex', flexDirection: 'column', height: '100%', minHeight: 0, gap: tokens.spacingVerticalM,
    // Quando os filtros quebram em várias linhas, rolam junto com os resultados.
    '@media (max-height: 500px)': { height: 'auto' },
  },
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
    minWidth: 0,
    maxWidth: '100%',
    rowGap: tokens.spacingVerticalS,
    '& .fui-Tab': {
      boxSizing: 'border-box',
      minWidth: '96px',
      maxWidth: '100%',
      paddingBlock: '5px',
      paddingInline: tokens.spacingHorizontalM,
      borderRadius: tokens.borderRadiusMedium,
      fontSize: tokens.fontSizeBase300,
    },
    '& .fui-Tab__content': { fontWeight: tokens.fontWeightRegular, whiteSpace: 'normal' },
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
    '@media (max-height: 500px)': { overflowY: 'visible', flexShrink: 0 },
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
  // Lista de cartões que recebem foco inteiros (Minha rede, Artigos): o anel
  // avança 6 px para fora do cartão (`index.css`) e a rolagem o cortava. O
  // padding com a margem negativa abre esse espaço sem mudar onde o conteúdo
  // fica (mesmo recurso de `xbox.ts`, corpo das abas). Embaixo valem os 8 px
  // da lista.
  listFocusRoom: {
    marginTop: '-6px',
    marginLeft: '-6px',
    marginRight: '-6px',
    paddingTop: '6px',
    paddingLeft: '6px',
    paddingRight: '6px',
  },
  // Com o player de podcast aberto (Minha rede, Artigos): o último item
  // termina acima dele, na mesma altura que no `paneWithPlayer`
  // (`pagePanel.ts`), descontados os 24 px do card fixo.
  listWithPlayer: {
    paddingBottom: `${PAGE_PAD_B - SAFE_Y + 92}px`,
    scrollPaddingBottom: '140px',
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

/** Linha de núcleo do catálogo (`components/CoreSummary.tsx`). */
export const useCoreRowStyles = makeStyles({
  // ícone + nome | sistemas | botões
  row: {
    // Nome numa linha só, até o mais longo do catálogo ("nSide (Super
    // Famicom Balanced)") e os três selos; botões só com a largura que usam,
    // à direita; os sistemas ficam com o resto, para a lista mais longa
    // (Mesen 2) caber em duas linhas. Sem coluna de situação: o check ao lado
    // do nome diz que está instalado e o botão Atualizar, que há atualização
    // (pedido do usuário, 2026-12-14). Cada linha é uma grade própria: o nome
    // em % da largura mantém os sistemas alinhados entre as linhas.
    gridTemplateColumns: `max(310px, 26%) minmax(0, 1fr) auto`,
    // janela estreita / interface grande: os sistemas vão pra
    // baixo do nome
    '@media (max-width: 900px)': { gridTemplateColumns: 'minmax(0, 1fr) auto' },
  },
})

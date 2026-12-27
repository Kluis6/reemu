import {
  Badge,
  Caption1,
  Spinner,
  Tab,
  TabList,
  ToggleButton,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import { EyeOffRegular, EyeRegular } from '@fluentui/react-icons'
import { useQuery } from '@tanstack/react-query'
import { useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { useBlobUrl } from '../hooks/useBlobUrl'
import { STACK_SHADERS } from '../styles/metrics'
import { renderShaderPreview, shaderPreviewSource, type PreviewScene } from '../lib/tauri'

/** Tamanho em que o shader é renderizado (3× a cena de 320×240, 4:3). */
const OUT_W = 960
const OUT_H = 720

/** Altura da área abaixo da imagem (`footer`): um `SelectBlock` compacto. */
const FOOTER_H = 52
/** Espaço entre a imagem e o `footer`. */
const FOOTER_GAP = 16
/** Com `fill`: barra (42) + 6 de margem + 8 de `gap` até a imagem. */
const BAR_SPACE = 42 + 6 + 8

const useStyles = makeStyles({
  root: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
  },
  // `fill`: a prévia ocupa a coluna. A imagem fica sempre em 4:3, sem cortar
  // as bordas (pedido do dono do projeto, 2026-12-19): usa a largura da
  // coluna e, se a altura não der, a prévia inteira (barra, imagem e
  // `footer`) estreita junto, pra as bordas continuarem alinhadas. A conta
  // usa a altura do container de tamanho mais próximo (`cqh`), que é a área
  // das colunas em Configurações › Shaders (`columnsBox`, mesma altura da
  // coluna).
  rootFill: {
    width: `min(100%, calc((100cqh - ${BAR_SPACE}px) * 4 / 3))`,
    [STACK_SHADERS]: { width: '100%' },
    minHeight: 0,
  },
  rootFillFooter: {
    width: `min(100%, calc((100cqh - ${BAR_SPACE + FOOTER_GAP + FOOTER_H}px) * 4 / 3))`,
    [STACK_SHADERS]: { width: '100%' },
  },
  footer: {
    height: `${FOOTER_H}px`,
    marginTop: `${FOOTER_GAP - 8}px`,
    flexShrink: 0,
    display: 'flex',
    alignItems: 'stretch',
    minWidth: 0,
  },
  // Shader ativo sobre a imagem, no canto de baixo à esquerda (pedido do dono
  // do projeto, 2026-12-19). Badge "placed on top" do que ele descreve, texto
  // curto (Fluent 2 › Badge › Usage).
  activeBadge: {
    position: 'absolute',
    bottom: tokens.spacingVerticalM,
    left: tokens.spacingHorizontalM,
    maxWidth: `calc(100% - 2 * ${tokens.spacingHorizontalM})`,
    pointerEvents: 'none',
  },
  // Shader ligado: verde escuro com texto verde (pedido do dono do projeto,
  // 2026-12-19). Cores da rampa `green` do Fluent (@fluentui/tokens,
  // global/colors): fundo no tom mais escuro (shade50, pedido de fundo "bem
  // escuro"), texto e borda do par `colorPaletteGreen*` do tema escuro
  // (Foreground1 = tint30, Border1 = primary). Fixas em qualquer tema porque
  // o badge fica sempre sobre a imagem. Contraste do texto ≈ 7:1.
  activeOn: {
    backgroundColor: '#031403',
    color: '#54b054',
    border: '1px solid #107c10',
  },
  // "Badges don't have a built-in max-width" (Fluent 2 › Badge › Usage): o
  // corte do nome longo de um preset do pacote é nosso.
  badgeText: {
    minWidth: 0,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  // Barra acima da imagem, da mesma largura dela: cenas à esquerda, ligar/
  // desligar o shader à direita. 24 até a imagem (8 do `gap` + 16).
  bar: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    columnGap: tokens.spacingHorizontalM,
    rowGap: tokens.spacingVerticalS,
    minHeight: '32px',
    marginBottom: '16px',
  },
  // `fill` (Configurações › Shaders): a barra na altura das abas da lista ao
  // lado (TabList medium, 42) e a imagem começando junto com a lista
  // (42 + 6 + 8 de `gap`), com os textos das duas colunas na mesma linha.
  barFill: { minHeight: '42px', marginBottom: '6px' },
  // "Shader ligado" e o `barAction` juntos, à direita da barra.
  barEnd: {
    display: 'flex',
    flexWrap: 'wrap',
    rowGap: tokens.spacingVerticalS,
    alignItems: 'center',
    columnGap: tokens.spacingHorizontalS,
    marginLeft: 'auto',
  },
  tabs: {
    // raio padrão do ReEmu (4) no lugar da pílula do `filled-circular`
    '& .fui-Tab': { borderRadius: tokens.borderRadiusMedium },
  },
  frame: {
    position: 'relative',
    // a coluna inteira; a altura sai do 4:3
    width: '100%',
    aspectRatio: '4 / 3',
    [STACK_SHADERS]: {
      maxWidth: 'max(144px, calc((100vh - 200px) * 4 / 3))',
      alignSelf: 'center',
    },
    overflow: 'hidden',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: '#000',
  },
  // Ampliado sem suavizar, como a tela do jogo mostra um quadro que o shader
  // não escalou (o "plain" sai no tamanho nativo).
  img: {
    position: 'absolute',
    inset: 0,
    width: '100%',
    height: '100%',
    imageRendering: 'pixelated',
    userSelect: 'none',
  },
  busy: {
    position: 'absolute',
    inset: 0,
    display: 'grid',
    placeItems: 'center',
    backgroundColor: 'rgba(0, 0, 0, 0.35)',
  },
  // sobre o fundo preto do quadro, em qualquer tema
  error: { color: '#ffffff', padding: tokens.spacingHorizontalL, textAlign: 'center' },
})

/**
 * Prévia do shader ativo numa cena de exemplo gerada pelo app (2D em pixel
 * art ou 3D no jeito de PS1/N64). O botão sobre a imagem liga e desliga o
 * shader já carregado. Renderizada na GPU pelo mesmo código do jogo
 * (`render_shader_preview`), com os mesmos parâmetros.
 */
export function ShaderPreview({
  reloadKey,
  fill = false,
  activeLabel,
  footer,
  barAction,
}: {
  reloadKey: string
  fill?: boolean
  /** Nome do shader ativo, num badge verde sobre a imagem. */
  activeLabel?: string
  /** Conteúdo abaixo da imagem (só com `fill`), na altura de `FOOTER_H`. */
  footer?: ReactNode
  /** Botão extra na barra de cima, à direita depois do "Shader ligado". */
  barAction?: ReactNode
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const [scene, setScene] = useState<PreviewScene>('2d')
  const [on, setOn] = useState(true)

  const source = useQuery({
    queryKey: ['shader-preview-source', scene],
    queryFn: () => shaderPreviewSource(scene),
    staleTime: Infinity,
    retry: false,
  })
  const preview = useQuery({
    queryKey: ['shader-preview', scene, reloadKey],
    queryFn: () => renderShaderPreview(OUT_W, OUT_H, scene),
    retry: false,
    // mantém a imagem anterior na tela enquanto a nova é gerada
    placeholderData: (prev) => prev,
  })
  const before = useBlobUrl(source.data)
  const after = useBlobUrl(preview.data)
  const shown = on ? after : before

  const frame = (
    <div className={s.frame}>
      {shown && (
        <img
          className={s.img}
          src={shown}
          alt={on ? t('video.preview.shader') : t('video.preview.original')}
          draggable={false}
        />
      )}
      {/* o shader que está valendo; com o shader desligado na prévia, a
          imagem é a original */}
      {activeLabel && (
        <Badge
          className={mergeClasses(s.activeBadge, on && s.activeOn)}
          appearance="filled"
          size="large"
          color={on ? 'success' : 'informative'}
          data-testid="shader-preview-active"
        >
          <span className={s.badgeText}>
            {on ? activeLabel : t('video.preview.original')}
          </span>
        </Badge>
      )}
      {on && preview.isFetching && (
        <div className={s.busy}>
          <Spinner size="small" />
        </div>
      )}
      {/* a prévia falhou (preset que o WebGPU recusa): o aviso no lugar
          da imagem */}
      {on && preview.isError && !preview.isFetching && (
        <div className={s.busy}>
          <Caption1 className={s.error}>{t('video.preview.error')}</Caption1>
        </div>
      )}
    </div>
  )

  return (
    <div className={mergeClasses(s.root, fill && s.rootFill, fill && !!footer && s.rootFillFooter)}>
      {/* Aparência de botão: `filled-circular` do próprio TabList do Fluent
          (pílulas; a escolhida preenchida na cor do tema). */}
      <div className={mergeClasses(s.bar, fill && s.barFill)}>
        <TabList
          className={s.tabs}
          appearance="filled-circular"
          selectedValue={scene}
          onTabSelect={(_, d) => setScene(d.value as PreviewScene)}
        >
          <Tab value="2d">{t('video.preview.scene2d')}</Tab>
          <Tab value="3d">{t('video.preview.scene3d')}</Tab>
        </TabList>
        {/* liga/desliga o shader já carregado: troca entre as duas imagens,
            sem renderizar de novo */}
        <div className={s.barEnd}>
          <ToggleButton
            checked={on}
            appearance={on ? 'primary' : 'secondary'}
            icon={on ? <EyeRegular /> : <EyeOffRegular />}
            aria-label={t('video.preview.toggle')}
            onClick={() => setOn((v) => !v)}
          >
            {on ? t('video.preview.on') : t('video.preview.off')}
          </ToggleButton>
          {barAction}
        </div>
      </div>
      {frame}
      {fill && footer && <div className={s.footer}>{footer}</div>}
    </div>
  )
}

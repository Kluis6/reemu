import { Badge, Body1, Caption1, Text, makeStyles, mergeClasses, tokens } from '@fluentui/react-components'
import { CheckmarkCircleFilled, PuzzlePieceRegular } from '@fluentui/react-icons'
import { useTranslation } from 'react-i18next'
import type { CatalogCore } from '../lib/tauri'
import { useSettingsListStyles } from '../styles/settingsList'

/**
 * Partes da linha de um núcleo do catálogo, as mesmas em Configurações ›
 * Emuladores › Núcleos e no passo de núcleos do onboarding: ícone, nome com
 * o check de instalado e os selos da API de vídeo (`CoreLead`) e a coluna dos
 * sistemas (`CoreSystems`). A grade da linha vem de `useCoreRowStyles().row`
 * (`styles/settingsList.ts`) junto com `useSettingsListStyles().row`.
 */
const useStyles = makeStyles({
  // `minWidth: 0` deixa o texto quebrar dentro da coluna
  meta: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
    minWidth: 0,
    overflowWrap: 'anywhere',
  },
  sub: { color: tokens.colorNeutralForeground3 },
  // colunas do meio: some na janela estreita (o nome mostra os sistemas)
  col: {
    minWidth: 0,
    overflowWrap: 'anywhere',
    '@media (max-width: 900px)': { display: 'none' },
  },
  // Sistemas: folga antes da coluna de situação e quebra só entre um sistema
  // e outro (pedido do usuário, 2026-12-14), nunca no meio do nome.
  systems: { paddingInlineEnd: tokens.spacingHorizontalXXL },
  system: { whiteSpace: 'nowrap' },
  narrowOnly: { display: 'none', '@media (max-width: 900px)': { display: 'inline' } },
  // Selo da API de vídeo do core, preenchido (pedido do usuário, 2026-11-06):
  // Vulkan em vermelho (`danger` do Fluent), DirectX em verde (`success`),
  // OpenGL em azul. O azul é fixo da
  // paleta do Fluent, não a cor de destaque, que muda com o tema; com o texto
  // branco passa de 4.5:1.
  hwOpenGl: {
    backgroundColor: tokens.colorPaletteBlueBorderActive,
    color: tokens.colorNeutralForegroundOnBrand,
  },
  // Core só por software: selo preto "CPU" (pedido do usuário, 2026-12-14),
  // com a borda transparente padrão do Badge, como os outros selos da lista.
  cpu: {
    backgroundColor: '#000000',
    color: '#ffffff',
  },
})

/** Ícone, nome (com o check de instalado) e os selos da API de vídeo. */
export function CoreLead({ core }: { core: CatalogCore }) {
  const { t } = useTranslation()
  const s = useStyles()
  const item = useSettingsListStyles()
  return (
    <span className={item.lead}>
      <span className={item.tile} aria-hidden>
        <PuzzlePieceRegular />
      </span>
      <span className={s.meta}>
        <Body1 className={item.titleLine}>
          <span className={item.titleName}>
            <Text as="strong" weight="semibold">{core.name}</Text>
            {core.installed && <CheckmarkCircleFilled className={item.installedCheck} aria-hidden />}
          </span>
        </Body1>
        {/* A licença fica só no diálogo de informações (pedido do
            usuário, 2026-12-14); aqui, abaixo do nome, vão os selos
            da API de vídeo. */}
        <Caption1 className={mergeClasses(item.titleLine, s.sub)}>
          <span className={s.narrowOnly}>{core.systems}</span>
          {core.renderers.map((r) =>
            r === 'opengl' ? (
              <Badge key={r} appearance="filled" className={s.hwOpenGl}>
                OpenGL
              </Badge>
            ) : r === 'vulkan' ? (
              <Badge key={r} appearance="filled" color="danger">
                Vulkan
              </Badge>
            ) : (
              <Badge key={r} appearance="filled" color="success">
                DirectX
              </Badge>
            ),
          )}
          {core.renderers.length === 0 && (
            <Badge appearance="filled" className={s.cpu}>
              {t('cores.cpuBadge')}
            </Badge>
          )}
        </Caption1>
      </span>
    </span>
  )
}

/** Coluna dos sistemas, com a quebra só entre um sistema e outro. */
export function CoreSystems({ systems }: { systems: string }) {
  const s = useStyles()
  return (
    <Body1 className={mergeClasses(s.col, s.systems)}>
      {systems
        .split(' / ')
        .map((name, i, all) => (
          <span key={i} className={s.system}>
            {name}
            {i < all.length - 1 && ' /'}
          </span>
        ))
        .flatMap((el, i) => (i === 0 ? [el] : [' ', el]))}
    </Body1>
  )
}

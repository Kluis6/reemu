import {
  Body1,
  Body1Strong,
  Button,
  Caption1,
  DialogActions,
  DialogContent,
  DialogTitle,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { FolderAddRegular, FolderRegular } from '@fluentui/react-icons'
import { useTranslation } from 'react-i18next'
import { pickFolder } from '../../lib/tauri'
import { useLibraryScan } from '../../lib/useLibraryScan'
import { useModalButtonStyles } from '../../styles/buttons'

const useStyles = makeStyles({
  content: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXL,
    overflowY: 'auto',
  },
  muted: { color: tokens.colorNeutralForeground3, maxWidth: '640px' },
  // "Adicionar pasta" grande, no começo da coluna: é a ação do passo
  add: { alignSelf: 'flex-start' },
  list: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    margin: 0,
    padding: 0,
    listStyleType: 'none',
  },
  // uma pasta por linha: ícone e caminho
  row: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  rowIcon: { fontSize: '24px', color: tokens.colorBrandForeground1, flexShrink: 0 },
  path: { overflowWrap: 'anywhere', minWidth: 0 },
  empty: { color: tokens.colorNeutralForeground3 },
})

// Fila das varreduras: uma pasta por vez (o aviso de progresso do
// `useLibraryScan` acompanha uma varredura só). No módulo, e não no
// componente, para seguir depois que o passo sai da tela.
let scanQueue: Promise<unknown> = Promise.resolve()

/**
 * Passo "Onde estão seus jogos?" do onboarding: escolhe a pasta das ROMs e
 * varre em segundo plano, com o aviso de progresso de sempre
 * (`useLibraryScan`, o mesmo de Biblioteca › Adicionar ROMs); o onboarding
 * segue sem esperar. A lista mostra só as pastas escolhidas aqui (`dirs`,
 * guardadas pelo `Onboarding` para não sumirem ao voltar), sem as subpastas
 * que a varredura registra. Opcional: sem pasta, o botão principal vira
 * "Pular por agora"; com uma, "Continuar".
 */
export function OnboardingLibrary({
  dirs,
  onAdd,
  onBack,
  onNext,
}: {
  dirs: readonly string[]
  onAdd: (dir: string) => void
  onBack: () => void
  onNext: () => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const btn = useModalButtonStyles()
  const scan = useLibraryScan()

  const add = async () => {
    const dir = await pickFolder()
    if (!dir || dirs.includes(dir)) return
    onAdd(dir)
    // Os callbacks do `useMutation` (aviso, recarregar a biblioteca) rodam
    // mesmo com o componente desmontado; os do `mutate` não (TanStack Query,
    // guia de mutations).
    scanQueue = scanQueue.then(() => scan.mutateAsync(dir).catch(() => {}))
  }

  return (
    <>
      <DialogTitle>{t('onboarding.libraryTitle')}</DialogTitle>
      <DialogContent className={s.content}>
        <Body1 className={s.muted}>{t('onboarding.libraryText')}</Body1>
        <Button
          appearance="primary"
          size="large"
          className={s.add}
          icon={<FolderAddRegular />}
          onClick={() => void add()}
        >
          {t('onboarding.libraryAdd')}
        </Button>

        {dirs.length > 0 ? (
          <ul className={s.list} aria-label={t('onboarding.libraryFolders')}>
            {dirs.map((dir) => (
              <li key={dir} className={s.row}>
                <FolderRegular className={s.rowIcon} aria-hidden />
                <Body1Strong className={s.path}>{dir}</Body1Strong>
              </li>
            ))}
          </ul>
        ) : (
          <Caption1 className={s.empty}>{t('onboarding.libraryEmpty')}</Caption1>
        )}
      </DialogContent>
      <DialogActions>
        <Button appearance="secondary" size="large" className={btn.secondary} onClick={onBack}>
          {t('common.back')}
        </Button>
        <Button appearance="primary" size="large" onClick={onNext}>
          {dirs.length > 0 ? t('onboarding.continue') : t('onboarding.skipForNow')}
        </Button>
      </DialogActions>
    </>
  )
}

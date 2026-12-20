import {
  Body1,
  Button,
  Caption1,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  SearchBox,
  makeStyles,
  tokens,
  mergeClasses,
} from '@fluentui/react-components'
import { useQuery } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { DIALOG_FADE_ONLY } from '../../lib/motion'
import { platformLabel } from '../../lib/platform'
import { listRoms, partySetRom, type PartyDto, type RomEntry } from '../../lib/tauri'
import { errorToast } from '../../lib/toast'
import { useToastStore } from '../../stores/useToastStore'
import { useModalButtonStyles } from '../../styles/buttons'

const useStyles = makeStyles({
  surface: { maxWidth: '560px', width: 'calc(100vw - 32px)' },
  content: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalM },
  search: { maxWidth: 'none' },
  list: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalXS,
    maxHeight: '50vh',
    overflowY: 'auto',
  },
  row: {
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'flex-start',
    justifyContent: 'center',
    textAlign: 'start',
    minHeight: '52px',
    maxWidth: 'none',
    rowGap: '2px',
  },
  file: {
    color: tokens.colorNeutralForeground3,
    overflowWrap: 'anywhere',
  },
})

const romTitle = (r: RomEntry) => r.userTitle ?? r.title
const fileName = (r: RomEntry) => r.filePath.split(/[\\/]/).pop() ?? r.filePath

/**
 * "Qual ROM?": a pessoa escolhe, entre as ROMs da biblioteca do sistema da
 * partida, a que vai usar. A escolha fica guardada no pai (`party_set_rom`).
 * Só aparecem ROMs do mesmo sistema: o comando aceita qualquer ROM que
 * exista, e uma escolha guardada vence a checagem de sistema.
 */
export function WhichRomDialog({
  open,
  party,
  onClose,
  onChosen,
}: {
  open: boolean
  party: PartyDto | null
  onClose: () => void
  onChosen: (romId: string) => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const btn = useModalButtonStyles()
  const push = useToastStore((st) => st.push)
  const [query, setQuery] = useState('')
  const [busy, setBusy] = useState(false)
  const roms = useQuery({ queryKey: ['roms'], queryFn: listRoms, retry: false, enabled: open })

  const system = party?.game.system ?? ''
  const shown = useMemo(() => {
    const q = query.trim().toLowerCase()
    return (roms.data ?? [])
      .filter((r) => r.systemId === system)
      .filter((r) => !q || romTitle(r).toLowerCase().includes(q) || fileName(r).toLowerCase().includes(q))
      .sort((a, b) => romTitle(a).localeCompare(romTitle(b)))
  }, [query, roms.data, system])

  if (!open || !party) return null
  const systemName = platformLabel(system)
  const hasAny = (roms.data ?? []).some((r) => r.systemId === system)

  const choose = (rom: RomEntry) => {
    if (busy) return
    setBusy(true)
    void partySetRom(party.id, rom.id)
      .then(() => {
        setQuery('')
        onChosen(rom.id)
      })
      .catch((e: unknown) => push(errorToast(e, 'party')))
      .finally(() => setBusy(false))
  }

  return (
    <Dialog open onOpenChange={(_, d) => !d.open && onClose()} surfaceMotion={DIALOG_FADE_ONLY}>
      <DialogSurface className={s.surface}>
        <DialogBody>
          <DialogTitle>{t('parties.whichRom.title')}</DialogTitle>
          <DialogContent className={s.content}>
            <Body1>
              {t('parties.whichRom.body', { game: party.game.title, system: systemName })}
            </Body1>
            {roms.isSuccess && !hasAny ? (
              <Body1>{t('parties.whichRom.none', { system: systemName })}</Body1>
            ) : (
              <>
                <SearchBox
                  className={mergeClasses('reemu-no-ring reemu-list-search', s.search)}
                  appearance="filled-darker"
                  value={query}
                  placeholder={t('parties.whichRom.search')}
                  aria-label={t('parties.whichRom.search')}
                  onChange={(_, d) => setQuery(d.value)}
                />
                <div className={s.list}>
                  {shown.map((rom) => (
                    <Button
                      key={rom.id}
                      appearance="subtle"
                      className={s.row}
                      disabled={busy}
                      onClick={() => choose(rom)}
                    >
                      {romTitle(rom)}
                      <Caption1 className={s.file}>{fileName(rom)}</Caption1>
                    </Button>
                  ))}
                </div>
              </>
            )}
          </DialogContent>
          <DialogActions>
            <Button className={btn.secondary} onClick={onClose}>
              {t('common.cancel')}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  )
}

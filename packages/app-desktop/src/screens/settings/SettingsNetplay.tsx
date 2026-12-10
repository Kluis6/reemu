import { makeStyles, tokens } from '@fluentui/react-components'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo } from 'react'
import { useTranslation } from 'react-i18next'
import { LoadingState } from '../../components/EmptyState'
import {
  BlockGroup,
  SelectBlock,
  ToggleBlock,
} from '../../components/SettingBlock'
import {
  getNetplaySettings,
  setNetplaySettings,
  type NetplaySettings,
} from '../../lib/tauri'
import { errorToast } from '../../lib/toast'
import { useToastStore } from '../../stores/useToastStore'

const NETPLAY_SETTINGS_KEY = ['netplay-settings'] as const

const useStyles = makeStyles({
  root: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalXXL,
  },
})

export function SettingsNetplay() {
  const { t } = useTranslation()
  const s = useStyles()
  const qc = useQueryClient()
  const pushToast = useToastStore((st) => st.push)

  const { data: settings, isLoading } = useQuery({
    queryKey: NETPLAY_SETTINGS_KEY,
    queryFn: getNetplaySettings,
    retry: false,
  })

  const saveMut = useMutation({
    mutationFn: (next: NetplaySettings) => setNetplaySettings(next),
    onSuccess: (saved) => {
      qc.setQueryData<NetplaySettings>(NETPLAY_SETTINGS_KEY, saved)
    },
    onError: (err) => {
      pushToast(errorToast(err, 'netplay'))
    },
  })

  const delayOptions = useMemo(
    () => [
      { value: '0', label: t('netplay.lobby.inputDelayAuto') },
      { value: '1', label: t('netplay.lobby.inputDelayFrames', { n: 1 }) },
      { value: '2', label: t('netplay.lobby.inputDelayFrames', { n: 2 }) },
      { value: '3', label: t('netplay.lobby.inputDelayFrames', { n: 3 }) },
      { value: '4', label: t('netplay.lobby.inputDelayFrames', { n: 4 }) },
    ],
    [t],
  )

  if (isLoading || !settings) return <LoadingState />

  const update = (patch: Partial<NetplaySettings>) => {
    saveMut.mutate({ ...settings, ...patch })
  }

  return (
    <div className={s.root}>
      <BlockGroup title={t('netplay.settings.title')}>
        <SelectBlock
          label={t('netplay.settings.inputDelay')}
          description={t('netplay.settings.inputDelayDesc')}
          value={String(settings.inputDelay)}
          options={delayOptions}
          disabled={saveMut.isPending}
          onChange={(val) => {
            const frames = Number(val)
            if (!Number.isNaN(frames)) update({ inputDelay: frames })
          }}
        />
        <ToggleBlock
          label={t('netplay.settings.relayOnly')}
          description={t('netplay.settings.relayOnlyDesc')}
          checked={settings.relayOnly}
          busy={saveMut.isPending}
          onChange={(relayOnly) => update({ relayOnly })}
        />
        <ToggleBlock
          label={t('netplay.settings.showHud')}
          description={t('netplay.settings.showHudDesc')}
          checked={settings.showHud}
          busy={saveMut.isPending}
          onChange={(showHud) => update({ showHud })}
        />
      </BlockGroup>
    </div>
  )
}

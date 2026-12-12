import {
  Badge,
  Body1Strong,
  Button,
  Caption1,
  MessageBar,
  MessageBarBody,
  Spinner,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { AlvanistaButton } from '../../components/AlvanistaButton'
import { LoadingState } from '../../components/EmptyState'
import {
  BlockGroup,
  SelectBlock,
  ToggleBlock,
} from '../../components/SettingBlock'
import { useAlvanistaCachedStatus } from '../../hooks/useCreatorRadar'
import {
  isNetplayAuthorized,
  useNetplayConsent,
} from '../../hooks/useNetplayConsent'
import {
  getNetplaySettings,
  setNetplaySettings,
  type NetplaySettings,
} from '../../lib/tauri'
import { errorToast, sysToast } from '../../lib/toast'
import { voiceErrorKey } from '../../lib/voiceErrors'
import { useHasVoiceScope, useVoiceConsent } from '../../hooks/useVoice'
import { useVoiceStore } from '../../stores/useVoiceStore'
import { useToastStore } from '../../stores/useToastStore'

const NETPLAY_SETTINGS_KEY = ['netplay-settings'] as const

const useStyles = makeStyles({
  root: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalXXL,
  },
  accountBox: {
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'flex-start',
    rowGap: tokens.spacingVerticalS,
  },
  waitingRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  hint: {
    color: tokens.colorNeutralForeground3,
  },
})

export function SettingsNetplay() {
  const { t } = useTranslation()
  const s = useStyles()
  const qc = useQueryClient()
  const pushToast = useToastStore((st) => st.push)

  const alva = useAlvanistaCachedStatus()
  const consent = useNetplayConsent()

  const voicePhase = useVoiceStore((st) => st.status.phase)
  const autoNetplay = useVoiceStore((st) => st.autoNetplay)
  const hasVoiceScope = useHasVoiceScope()
  const voiceConsent = useVoiceConsent()
  const [voiceBusy, setVoiceBusy] = useState(false)
  // Ligar a voz automática é um clique: pede o escopo se faltar (D381).
  const changeAutoVoice = async (on: boolean) => {
    setVoiceBusy(true)
    try {
      if (on && !hasVoiceScope && !(await voiceConsent.ask())) return
      const err = await useVoiceStore.getState().setAutoNetplay(on)
      if (err) pushToast(sysToast(t(voiceErrorKey(err)), 'Error'))
    } finally {
      setVoiceBusy(false)
    }
  }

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

  const alvaData = alva.data
  const connected = Boolean(alvaData?.connected && !alvaData?.ended)
  const authorized = isNetplayAuthorized(alvaData)

  return (
    <div className={s.root}>
      <BlockGroup title={t('netplay.settings.accountTitle')}>
        <div className={s.accountBox}>
          {authorized ? (
            <Badge appearance="tint" color="success">
              {alvaData?.username
                ? t('netplay.settings.authorizedBadge', {
                    name: alvaData.username,
                  })
                : t('netplay.settings.authorizedAnonBadge')}
            </Badge>
          ) : (
            <>
              <Caption1 className={s.hint}>
                {connected
                  ? t('netplay.settings.needsScopeDesc')
                  : t('netplay.settings.needsAccountDesc')}
              </Caption1>
              {consent.connecting ? (
                <div className={s.waitingRow}>
                  <Spinner size="tiny" />
                  <Body1Strong>{t('alvanista.waiting')}</Body1Strong>
                  <Button appearance="secondary" onClick={consent.cancel}>
                    {t('alvanista.cancel')}
                  </Button>
                </div>
              ) : connected ? (
                <Button appearance="primary" onClick={consent.connect}>
                  {t('netplay.authorizeAction')}
                </Button>
              ) : (
                <AlvanistaButton onClick={consent.connect} />
              )}
              {consent.outcome && (
                <MessageBar intent="warning">
                  <MessageBarBody>
                    {t(`alvanista.${consent.outcome}`)}
                  </MessageBarBody>
                </MessageBar>
              )}
            </>
          )}
        </div>
      </BlockGroup>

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
        {voicePhase !== 'disabled' && (
          <ToggleBlock
            label={t('voice.autoNetplaySetting')}
            description={t('voice.autoNetplaySettingHint')}
            checked={autoNetplay}
            busy={voiceBusy}
            onChange={(on) => void changeAutoVoice(on)}
          />
        )}
      </BlockGroup>
    </div>
  )
}

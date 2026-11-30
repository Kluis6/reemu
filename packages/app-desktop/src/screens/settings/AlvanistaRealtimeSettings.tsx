import {
  Badge,
  Body1,
  Button,
  Caption1,
  Spinner,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { ArrowClockwiseRegular } from '@fluentui/react-icons'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { BlockGroup, ToggleBlock } from '../../components/SettingBlock'
import { loadRealtimeSnapshot, useRealtimeConsent } from '../../hooks/useAlvanistaRealtime'
import {
  alvanistaRealtimeReconnect,
  alvanistaSetRealtimePrefs,
  type AlvanistaStatus,
  type RealtimePrefs,
} from '../../lib/tauri'
import { errorToast } from '../../lib/toast'
import { useRealtimeStore } from '../../stores/useRealtimeStore'
import { useToastStore } from '../../stores/useToastStore'

const useStyles = makeStyles({
  root: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalM },
  title: { margin: 0 },
  status: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  hint: { color: tokens.colorNeutralForeground3 },
  consent: {
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'flex-start',
    rowGap: tokens.spacingVerticalS,
  },
})

/**
 * Configurações › Perfil › "Notificações e chat": se o stream do Alvanista
 * está ligado, o convite quando falta um dos escopos e as duas preferências
 * dos avisos, gravadas pelo Rust (`alvanista_set_realtime_prefs`). `status`
 * é o que a tela de Perfil já leu (os escopos vêm dele).
 */
export function AlvanistaRealtimeSettings({ status }: { status: AlvanistaStatus }) {
  const { t } = useTranslation()
  const s = useStyles()
  const push = useToastStore((st) => st.push)
  const connected = status.connected && !status.ended
  const hasNotifications = connected && status.scopes.includes('notifications')
  const hasChat = connected && status.scopes.includes('chat')
  const consent = useRealtimeConsent()
  const loaded = useRealtimeStore((st) => st.loaded)
  const streamConnected = useRealtimeStore((st) => st.streamConnected)
  const prefs = useRealtimeStore((st) => st.prefs)
  const [busy, setBusy] = useState<keyof RealtimePrefs | null>(null)
  const [reconnecting, setReconnecting] = useState(false)

  // A raiz já lê o retrato; esta tela também, caso tenha aberto antes dele.
  useEffect(() => {
    if (!useRealtimeStore.getState().loaded) void loadRealtimeSnapshot()
  }, [])

  if (!connected) return null

  const anyScope = hasNotifications || hasChat
  const missingScope = !hasNotifications || !hasChat

  const setPref = (key: keyof RealtimePrefs, value: boolean) => {
    const store = useRealtimeStore.getState()
    const prev = store.prefs
    store.setPrefs({ ...prev, [key]: value })
    setBusy(key)
    alvanistaSetRealtimePrefs({ [key]: value })
      .then((next) => useRealtimeStore.getState().setPrefs(next))
      .catch((e: unknown) => {
        useRealtimeStore.getState().setPrefs(prev)
        push(errorToast(e, 'saveChanges'))
      })
      .finally(() => setBusy(null))
  }

  const reconnect = () => {
    setReconnecting(true)
    alvanistaRealtimeReconnect()
      .catch(() => {})
      .finally(() => setReconnecting(false))
  }

  return (
    <section className={s.root} aria-label={t('realtime.settingsTitle')}>
      <Body1 as="h3" className={s.title}>
        {t('realtime.settingsTitle')}
      </Body1>
      {anyScope && loaded && (
        <div className={s.status}>
          <Badge appearance="tint" color={streamConnected ? 'success' : 'warning'}>
            {streamConnected ? t('realtime.settingsLive') : t('realtime.settingsOffline')}
          </Badge>
          {!streamConnected && (
            <Button
              appearance="secondary"
              size="small"
              icon={reconnecting ? <Spinner size="extra-tiny" /> : <ArrowClockwiseRegular />}
              disabledFocusable={reconnecting}
              onClick={reconnect}
            >
              {t('realtime.settingsReconnect')}
            </Button>
          )}
        </div>
      )}
      {missingScope && (
        <div className={s.consent}>
          <Caption1 className={s.hint}>{t('realtime.settingsConsentHint')}</Caption1>
          <Button appearance="primary" disabledFocusable={consent.connecting} onClick={consent.connect}>
            {consent.connecting ? t('realtime.connecting') : t('realtime.consentAction')}
          </Button>
        </div>
      )}
      {anyScope && loaded && (
        <BlockGroup>
          <ToggleBlock
            label={t('realtime.toastsEnabled')}
            description={t('realtime.toastsEnabledHint')}
            checked={prefs.toastsEnabled}
            busy={busy === 'toastsEnabled'}
            onChange={(on) => setPref('toastsEnabled', on)}
          />
          <ToggleBlock
            label={t('realtime.toastsInGame')}
            description={t('realtime.toastsInGameHint')}
            checked={prefs.toastsEnabled && prefs.toastsInGame}
            disabled={!prefs.toastsEnabled}
            busy={busy === 'toastsInGame'}
            onChange={(on) => setPref('toastsInGame', on)}
          />
        </BlockGroup>
      )}
    </section>
  )
}

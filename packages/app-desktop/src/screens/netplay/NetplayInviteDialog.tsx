import {
  Badge,
  Body1,
  Button,
  MessageBar,
  MessageBarBody,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { useQuery } from '@tanstack/react-query'
import { useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useLocation, useNavigate } from 'react-router-dom'
import { FullscreenDialog } from '../../components/FullscreenDialog'
import { realtimeToastsAllowed } from '../../hooks/useAlvanistaRealtime'
import { errorText } from '../../lib/errors'
import {
  listInstalledCores,
  netplayAccept,
  netplayDecline,
} from '../../lib/tauri'
import { sysToast } from '../../lib/toast'
import { useNetplayStore } from '../../stores/useNetplayStore'
import { useRealtimeStore } from '../../stores/useRealtimeStore'
import { useToastStore } from '../../stores/useToastStore'

const useStyles = makeStyles({
  content: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalM,
  },
  metaRow: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    flexWrap: 'wrap',
  },
})

export function NetplayInviteDialog() {
  const { t } = useTranslation()
  const s = useStyles()
  const navigate = useNavigate()
  const location = useLocation()

  const invite = useNetplayStore((st) => st.invite)
  const setInvite = useNetplayStore((st) => st.setInvite)
  const pushToast = useToastStore((st) => st.push)

  const [nowMs, setNowMs] = useState(() => Date.now())
  const [busy, setBusy] = useState(false)
  const toastedRef = useRef<string | null>(null)

  const coresQuery = useQuery({
    queryKey: ['installed-cores'],
    queryFn: listInstalledCores,
    enabled: invite !== null,
    retry: false,
  })

  useEffect(() => {
    if (!invite) return
    if (toastedRef.current === invite.sessionId) return
    toastedRef.current = invite.sessionId
    const prefs = useRealtimeStore.getState().prefs
    if (realtimeToastsAllowed(prefs)) {
      pushToast(
        sysToast(
          t('netplay.invite.body', {
            name: invite.host.username,
            game: invite.gameTitle,
            system: invite.system,
          }),
          'Info',
        ),
      )
    }
  }, [invite, pushToast, t])

  useEffect(() => {
    if (!invite) return
    const parsed = Date.parse(invite.expiresAt)
    const remainingMs = Number.isNaN(parsed)
      ? 120_000
      : Math.max(0, parsed - Date.now())

    const expireTimer = window.setTimeout(() => {
      const current = useNetplayStore.getState().invite
      if (current?.sessionId === invite.sessionId) {
        useNetplayStore.getState().setInvite(null)
      }
    }, remainingMs)

    const tickTimer = window.setInterval(() => {
      setNowMs(Date.now())
    }, 1000)

    return () => {
      window.clearTimeout(expireTimer)
      window.clearInterval(tickTimer)
    }
  }, [invite])

  const secondsLeft = useMemo(() => {
    if (!invite) return 0
    const parsed = Date.parse(invite.expiresAt)
    if (Number.isNaN(parsed)) return 0
    return Math.max(0, Math.round((parsed - nowMs) / 1000))
  }, [invite, nowMs])

  if (!invite) return null

  const coreMissing =
    coresQuery.isSuccess &&
    !coresQuery.data.some((c) => c.coreId === invite.coreId)

  const canAccept =
    invite.hasContent && Boolean(invite.romId) && !coreMissing && !busy

  const handleDecline = () => {
    const sid = invite.sessionId
    setInvite(null)
    void netplayDecline(sid).catch(() => {})
  }

  const handleAccept = () => {
    if (!invite.hasContent || !invite.romId || coreMissing) return
    const targetPlayPath = `/play/${invite.romId}`

    if (location.pathname === targetPlayPath) {
      setBusy(true)
      const sid = invite.sessionId
      void netplayAccept(sid)
        .then(() => {
          setInvite(null)
        })
        .catch((err: unknown) => {
          const code = errorText(err).replace(/^Error:\s*/i, '').trim()
          const translate = t as unknown as (k: string) => string
          const key = `netplay.errors.${code}`
          const msg = translate(key)
          pushToast(
            sysToast(
              msg && msg !== key ? msg : t('netplay.errors.failed'),
              'Error',
            ),
          )
        })
        .finally(() => {
          setBusy(false)
        })
      return
    }

    if (location.pathname.startsWith('/play/')) {
      if (!window.confirm(t('netplay.invite.closeRunning'))) {
        return
      }
    }

    const sid = invite.sessionId
    const romId = invite.romId
    const coreId = invite.coreId
    setInvite(null)
    navigate(`/play/${romId}?core=${encodeURIComponent(coreId)}`, {
      state: {
        netplay: { kind: 'accept', sessionId: sid },
      },
    })
  }

  return (
    <FullscreenDialog
      open
      onClose={handleDecline}
      title={t('netplay.invite.title')}
      actions={
        <>
          <Button appearance="secondary" onClick={handleDecline}>
            {t('netplay.invite.decline')}
          </Button>
          <Button
            appearance="primary"
            disabled={!canAccept}
            onClick={handleAccept}
          >
            {t('netplay.invite.accept')}
          </Button>
        </>
      }
    >
      <div className={s.content}>
        <Body1>
          {t('netplay.invite.body', {
            name: invite.host.username,
            game: invite.gameTitle,
            system: invite.system,
          })}
        </Body1>

        <div className={s.metaRow}>
          <Badge
            appearance="tint"
            color={invite.hasContent ? 'success' : 'warning'}
          >
            {invite.hasContent
              ? t('netplay.invite.haveGame')
              : t('netplay.invite.missingGame')}
          </Badge>
          <Badge appearance="tint" color="informative">
            {t('netplay.invite.expiresIn', { s: secondsLeft })}
          </Badge>
        </div>

        {coreMissing && (
          <MessageBar intent="warning">
            <MessageBarBody>
              {t('netplay.invite.coreMissing', { core: invite.coreId })}
            </MessageBarBody>
          </MessageBar>
        )}
      </div>
    </FullscreenDialog>
  )
}

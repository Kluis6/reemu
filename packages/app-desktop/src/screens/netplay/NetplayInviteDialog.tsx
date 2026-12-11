import {
  Badge,
  Body1,
  Button,
  Caption1,
  MessageBar,
  MessageBarBody,
  ProgressBar,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useLocation, useNavigate } from 'react-router-dom'
import { FullscreenDialog } from '../../components/FullscreenDialog'
import { realtimeToastsAllowed } from '../../hooks/useAlvanistaRealtime'
import { PARTIES_QUERY_KEY, useParties } from '../../hooks/useParties'
import { errorText } from '../../lib/errors'
import {
  listInstalledCores,
  netplayAccept,
  netplayDecline,
  netplayLeave,
  partyDeclineInvite,
  type NetplayInviteDto,
  type PartyDto,
} from '../../lib/tauri'
import { errorToast, sysToast } from '../../lib/toast'
import { useNetplayStore } from '../../stores/useNetplayStore'
import { effectiveStatus, usePartiesStore } from '../../stores/usePartiesStore'
import { useRealtimeStore } from '../../stores/useRealtimeStore'
import { useToastStore } from '../../stores/useToastStore'
import { partyStartsLabel } from '../parties/partyTime'
import { useNow } from '../parties/useNow'
import { EPHEMERAL_NETPLAY_ROM_ID } from '../play/useLaunchInfo'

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
  progressBox: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalXS,
  },
})

function formatMb(bytes: number): string {
  return (bytes / (1024 * 1024)).toFixed(1)
}

export function NetplayInviteDialog() {
  const { t } = useTranslation()
  const s = useStyles()
  const navigate = useNavigate()
  const location = useLocation()
  const qc = useQueryClient()

  const invite = useNetplayStore((st) => st.invite)
  const status = useNetplayStore((st) => st.status)
  const setInvite = useNetplayStore((st) => st.setInvite)
  const pushToast = useToastStore((st) => st.push)

  // Relido a cada segundo enquanto há convite, e logo ao chegar um: o
  // relógio parado desde o último convite não vaza para a contagem.
  const nowMs = useNow(1000, invite !== null)
  const [busy, setBusy] = useState(false)
  const [ephemeralAccept, setEphemeralAccept] =
    useState<NetplayInviteDto | null>(null)
  const toastedRef = useRef<string | null>(null)

  const activeInvite = invite ?? ephemeralAccept

  const coresQuery = useQuery({
    queryKey: ['installed-cores'],
    queryFn: listInstalledCores,
    enabled: activeInvite !== null,
    retry: false,
  })
  // Só o que já está em `['parties']`: o diálogo não busca a lista.
  const partiesList = useParties(false).data
  const statusById = usePartiesStore((st) => st.statusById)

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

    return () => {
      window.clearTimeout(expireTimer)
    }
  }, [invite])

  const secondsLeft = useMemo(() => {
    if (!activeInvite) return 0
    const parsed = Date.parse(activeInvite.expiresAt)
    if (Number.isNaN(parsed)) return 0
    return Math.max(0, Math.round((parsed - nowMs) / 1000))
  }, [activeInvite, nowMs])

  if (!activeInvite) return null

  const coreMissing =
    coresQuery.isSuccess &&
    !coresQuery.data.some((c) => c.coreId === activeInvite.coreId)

  const usesOfferedRom = !activeInvite.hasContent && activeInvite.romOffer

  const canAccept =
    (activeInvite.hasContent
      ? Boolean(activeInvite.romId)
      : activeInvite.romOffer) &&
    !coreMissing &&
    !busy

  const showAcceptError = (err: unknown) => {
    const code = errorText(err).replace(/^Error:\s*/i, '').trim()
    if (code === 'guest_left') return
    const translate = t as unknown as (k: string) => string
    const key = `netplay.errors.${code}`
    const msg = translate(key)
    pushToast(
      sysToast(
        msg && msg !== key ? msg : t('netplay.errors.failed'),
        'Error',
      ),
    )
  }

  const handleDecline = () => {
    const sid = activeInvite.sessionId
    if (busy && ephemeralAccept) {
      setEphemeralAccept(null)
      setBusy(false)
      setInvite(null)
      void netplayLeave().catch(() => {})
      return
    }
    setEphemeralAccept(null)
    setInvite(null)
    void netplayDecline(sid).catch(() => {})
  }

  /** Convidado de partida marcada: recusa a partida e depois o convite de
   *  agora. Falha na partida avisa, mas o convite de agora é recusado igual. */
  const handleDeclineParty = () => {
    const sid = activeInvite.sessionId
    const partyId = activeInvite.partyId
    if (!partyId || busy) return
    setEphemeralAccept(null)
    setInvite(null)
    void (async () => {
      try {
        await partyDeclineInvite(partyId)
        const st = usePartiesStore.getState()
        if (st.pendingInvite?.partyId === partyId) st.setPendingInvite(null)
        void qc.invalidateQueries({ queryKey: PARTIES_QUERY_KEY })
      } catch (e) {
        pushToast(errorToast(e, 'party'))
      }
      await netplayDecline(sid).catch(() => {})
    })()
  }

  const handleAccept = () => {
    if (coreMissing || busy) return

    if (usesOfferedRom) {
      if (location.pathname.startsWith('/play/')) {
        if (!window.confirm(t('netplay.invite.closeRunning'))) {
          return
        }
      }
      const snapshot = activeInvite
      setEphemeralAccept(snapshot)
      setBusy(true)
      void netplayAccept(snapshot.sessionId)
        .then(() => {
          setEphemeralAccept(null)
          setInvite(null)
          navigate(
            `/play/${EPHEMERAL_NETPLAY_ROM_ID}?core=${encodeURIComponent(snapshot.coreId)}`,
            {
              state: {
                coreId: snapshot.coreId,
                title: snapshot.gameTitle,
                system: snapshot.system,
                netplay: { kind: 'ephemeral', sessionId: snapshot.sessionId },
              },
            },
          )
        })
        .catch((err: unknown) => {
          setEphemeralAccept(null)
          showAcceptError(err)
        })
        .finally(() => {
          setBusy(false)
        })
      return
    }

    if (!activeInvite.hasContent || !activeInvite.romId) return
    const targetPlayPath = `/play/${activeInvite.romId}`

    if (location.pathname === targetPlayPath) {
      setBusy(true)
      const sid = activeInvite.sessionId
      void netplayAccept(sid)
        .then(() => {
          setInvite(null)
        })
        .catch((err: unknown) => {
          showAcceptError(err)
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

    const sid = activeInvite.sessionId
    const romId = activeInvite.romId
    const coreId = activeInvite.coreId
    setInvite(null)
    navigate(`/play/${romId}?core=${encodeURIComponent(coreId)}`, {
      state: {
        netplay: { kind: 'accept', sessionId: sid },
      },
    })
  }

  const romTransfer =
    busy &&
    usesOfferedRom &&
    status.transfer &&
    status.transfer.total > 0 &&
    (status.transferKind === 'rom' || status.transferKind === null)
      ? status.transfer
      : null
  const romPct = romTransfer
    ? Math.min(100, Math.round((romTransfer.received / romTransfer.total) * 100))
    : null

  const invitedToParty =
    activeInvite.partyId !== null && activeInvite.partyMemberStatus === 'invited'
  let partyLine: string | null = null
  if (activeInvite.partyId) {
    const id = activeInvite.partyId
    const known: PartyDto | undefined = partiesList
      ? [
          ...partiesList.invites,
          ...partiesList.member,
          ...partiesList.hosting,
          ...partiesList.requests,
          ...partiesList.closed,
        ].find((p) => p.id === id)
      : undefined
    const user = activeInvite.host.username
    const translate = t as unknown as (k: string, o?: Record<string, unknown>) => string
    partyLine = known
      ? t('netplay.invite.partyLine', {
          user,
          when: partyStartsLabel(
            { ...known, status: effectiveStatus(known, statusById) },
            nowMs,
            translate,
          ),
        })
      : t('netplay.invite.partyLineShort', { user })
  }

  return (
    <FullscreenDialog
      open
      onClose={handleDecline}
      title={t('netplay.invite.title')}
      actions={
        <>
          <Button appearance="secondary" onClick={handleDecline}>
            {busy ? t('netplay.lobby.cancel') : t('netplay.invite.decline')}
          </Button>
          {invitedToParty && !busy && (
            <Button appearance="secondary" onClick={handleDeclineParty}>
              {t('netplay.invite.declineParty')}
            </Button>
          )}
          <Button
            appearance="primary"
            disabled={!canAccept}
            onClick={handleAccept}
          >
            {usesOfferedRom
              ? t('netplay.invite.acceptWithRom')
              : t('netplay.invite.accept')}
          </Button>
        </>
      }
    >
      <div className={s.content}>
        <Body1>
          {t('netplay.invite.body', {
            name: activeInvite.host.username,
            game: activeInvite.gameTitle,
            system: activeInvite.system,
          })}
        </Body1>
        {partyLine && <Body1>{partyLine}</Body1>}

        <div className={s.metaRow}>
          <Badge
            appearance="tint"
            color={
              activeInvite.hasContent
                ? 'success'
                : usesOfferedRom
                  ? 'informative'
                  : 'warning'
            }
          >
            {activeInvite.hasContent
              ? t('netplay.invite.haveGame')
              : usesOfferedRom
                ? t('netplay.invite.hostOffersRom')
                : t('netplay.invite.missingGame')}
          </Badge>
          {!busy && (
            <Badge appearance="tint" color="informative">
              {t('netplay.invite.expiresIn', { s: secondsLeft })}
            </Badge>
          )}
        </div>

        {usesOfferedRom && (
          <MessageBar intent="info">
            <MessageBarBody>
              {t('netplay.invite.romOfferNotice', {
                name: activeInvite.host.username,
              })}
            </MessageBarBody>
          </MessageBar>
        )}

        {busy && usesOfferedRom && (
          <div className={s.progressBox} role="status" aria-live="polite">
            <ProgressBar
              value={
                romTransfer
                  ? Math.min(1, romTransfer.received / romTransfer.total)
                  : undefined
              }
            />
            <Caption1>
              {romTransfer && romPct !== null
                ? t('netplay.invite.receivingProgress', {
                    received: formatMb(romTransfer.received),
                    total: formatMb(romTransfer.total),
                    pct: romPct,
                  })
                : t('netplay.invite.preparingReceive')}
            </Caption1>
          </div>
        )}

        {coreMissing && (
          <MessageBar intent="warning">
            <MessageBarBody>
              {t('netplay.invite.coreMissing', { core: activeInvite.coreId })}
            </MessageBarBody>
          </MessageBar>
        )}
      </div>
    </FullscreenDialog>
  )
}

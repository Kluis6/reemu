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
  downloadCore,
  listCoreCatalog,
  listInstalledCores,
  netplayAccept,
  netplayCoreVerified,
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

export function NetplayInviteDialog() {
  const { t } = useTranslation()
  const s = useStyles()
  const navigate = useNavigate()
  const location = useLocation()
  const qc = useQueryClient()

  const invite = useNetplayStore((st) => st.invite)
  const setInvite = useNetplayStore((st) => st.setInvite)
  const pushToast = useToastStore((st) => st.push)

  // Relido a cada segundo enquanto há convite, e logo ao chegar um: o
  // relógio parado desde o último convite não vaza para a contagem.
  const nowMs = useNow(1000, invite !== null)
  const [busy, setBusy] = useState(false)
  const [installingCore, setInstallingCore] = useState(false)
  const [ephemeralAccept, setEphemeralAccept] =
    useState<NetplayInviteDto | null>(null)
  const toastedRef = useRef<string | null>(null)
  const attemptRef = useRef(0)
  const acceptInFlightRef = useRef(false)

  const activeInvite = invite ?? ephemeralAccept

  const coresQuery = useQuery({
    queryKey: ['installed-cores'],
    queryFn: listInstalledCores,
    enabled: activeInvite !== null,
    retry: false,
  })
  const verifiedQuery = useQuery({
    queryKey: [
      'netplay-core-verified',
      activeInvite?.coreId ?? null,
      activeInvite?.romId ?? null,
    ],
    queryFn: () =>
      netplayCoreVerified(activeInvite!.coreId, activeInvite!.romId),
    enabled: activeInvite !== null,
    retry: false,
  })
  const coreMissing =
    activeInvite !== null &&
    coresQuery.isSuccess &&
    !coresQuery.data.some((c) => c.coreId === activeInvite.coreId)
  const catalogQuery = useQuery({
    queryKey: ['core-catalog'],
    queryFn: listCoreCatalog,
    enabled: activeInvite !== null && coreMissing,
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

  const coreVerified =
    !verifiedQuery.isSuccess || verifiedQuery.data !== null
  const coreUnverified =
    verifiedQuery.isSuccess && verifiedQuery.data === null
  const coreInCatalog =
    !catalogQuery.isSuccess ||
    catalogQuery.data.some((c) => c.coreId === activeInvite.coreId)
  const canAutoInstallCore = coreMissing && coreVerified && coreInCatalog

  const hasPlayableContent =
    activeInvite.hasContent && Boolean(activeInvite.romId)

  const canAccept =
    hasPlayableContent &&
    coreVerified &&
    (!coreMissing || canAutoInstallCore) &&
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
    attemptRef.current += 1
    const sid = activeInvite.sessionId
    if (acceptInFlightRef.current) {
      acceptInFlightRef.current = false
      setInstallingCore(false)
      setEphemeralAccept(null)
      setBusy(false)
      setInvite(null)
      void netplayLeave().catch(() => {})
      return
    }
    setInstallingCore(false)
    setEphemeralAccept(null)
    setBusy(false)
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
    if (!canAccept) return
    if (!activeInvite.hasContent || !activeInvite.romId) return

    const snapshot = activeInvite
    const romId = activeInvite.romId
    const pathname = location.pathname
    const currentCoreOnRoute =
      new URLSearchParams(location.search).get('core') ??
      (location.state as { coreId?: string } | null)?.coreId ??
      null
    const myAttempt = ++attemptRef.current
    const stale = () => attemptRef.current !== myAttempt
    const giveUp = () => {
      if (stale()) return
      setInstallingCore(false)
      setBusy(false)
      setEphemeralAccept(null)
    }
    setEphemeralAccept(snapshot)
    setBusy(true)

    void (async () => {
      if (!verifiedQuery.isSuccess) {
        try {
          const verified = await qc.fetchQuery({
            queryKey: [
              'netplay-core-verified',
              snapshot.coreId,
              snapshot.romId,
            ],
            queryFn: () =>
              netplayCoreVerified(snapshot.coreId, snapshot.romId),
          })
          if (stale()) return
          if (verified === null) {
            giveUp()
            pushToast(sysToast(t('netplay.errors.unverified_core'), 'Error'))
            return
          }
        } catch {
          // Sem a checagem local, o backend valida o core em `netplay_accept`.
        }
        if (stale()) return
      }

      // Primeiro descobre se falta o core: é isso que diz se o jogo aberto
      // serve para a partida e, portanto, se é preciso confirmar o fechamento.
      let needsCoreInstall = coreMissing
      if (!coresQuery.isSuccess) {
        try {
          const installed = await qc.fetchQuery({
            queryKey: ['installed-cores'],
            queryFn: listInstalledCores,
          })
          needsCoreInstall = !installed.some((c) => c.coreId === snapshot.coreId)
        } catch {
          // Sem a lista, segue sem instalar; o backend devolve `core_missing`.
          needsCoreInstall = false
        }
        if (stale()) return
      }

      if (needsCoreInstall) {
        let inCatalog = true
        try {
          const catalog = catalogQuery.isSuccess
            ? catalogQuery.data
            : await qc.fetchQuery({
                queryKey: ['core-catalog'],
                queryFn: listCoreCatalog,
              })
          inCatalog = catalog.some((c) => c.coreId === snapshot.coreId)
        } catch {
          // Catálogo indisponível: o download abaixo mostra o erro.
        }
        if (stale()) return
        if (!inCatalog) {
          giveUp()
          pushToast(
            sysToast(
              t('netplay.invite.coreMissing', { core: snapshot.coreId }),
              'Error',
            ),
          )
          return
        }
      }

      const alreadyOnMatchingSession =
        pathname === `/play/${romId}` &&
        !needsCoreInstall &&
        currentCoreOnRoute === snapshot.coreId

      // A confirmação vem antes do download: aceitar fecha o jogo aberto.
      if (!alreadyOnMatchingSession && pathname.startsWith('/play/')) {
        if (!window.confirm(t('netplay.invite.closeRunning'))) {
          giveUp()
          return
        }
        if (stale()) return
      }

      if (needsCoreInstall) {
        setInstallingCore(true)
        try {
          await downloadCore(snapshot.coreId)
          void qc.invalidateQueries({ queryKey: ['core-catalog'] })
          await qc.invalidateQueries({ queryKey: ['installed-cores'] })
        } catch (err: unknown) {
          if (!stale()) {
            giveUp()
            pushToast(errorToast(err, 'downloadCore'))
          }
          return
        }
        if (stale()) return
        setInstallingCore(false)
      }

      if (alreadyOnMatchingSession) {
        acceptInFlightRef.current = true
        try {
          await netplayAccept(snapshot.sessionId)
          if (stale()) return
          setEphemeralAccept(null)
          setInvite(null)
        } catch (err: unknown) {
          if (!stale()) {
            setEphemeralAccept(null)
            showAcceptError(err)
          }
        } finally {
          acceptInFlightRef.current = false
          if (!stale()) {
            setBusy(false)
          }
        }
        return
      }

      setEphemeralAccept(null)
      setBusy(false)
      setInvite(null)
      navigate(
        `/play/${romId}?core=${encodeURIComponent(snapshot.coreId)}`,
        {
          state: {
            netplay: { kind: 'accept', sessionId: snapshot.sessionId },
          },
        },
      )
    })()
  }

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
            {canAutoInstallCore
              ? t('netplay.invite.installCoreAndAccept')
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
            color={activeInvite.hasContent ? 'success' : 'warning'}
          >
            {activeInvite.hasContent
              ? t('netplay.invite.haveGame')
              : t('netplay.invite.missingGame')}
          </Badge>
          {!busy && (
            <Badge appearance="tint" color="informative">
              {t('netplay.invite.expiresIn', { s: secondsLeft })}
            </Badge>
          )}
        </div>

        {hasPlayableContent && canAutoInstallCore && !busy && (
          <MessageBar intent="info">
            <MessageBarBody>
              {t('netplay.invite.coreAutoInstallNotice', {
                core: activeInvite.coreId,
              })}
            </MessageBarBody>
          </MessageBar>
        )}

        {busy && installingCore && (
          <div className={s.progressBox} role="status" aria-live="polite">
            <ProgressBar />
            <Caption1>
              {t('netplay.invite.installingCore', {
                core: activeInvite.coreId,
              })}
            </Caption1>
          </div>
        )}

        {coreUnverified && (
          <MessageBar intent="warning">
            <MessageBarBody>
              {t('netplay.errors.unverified_core')}
            </MessageBarBody>
          </MessageBar>
        )}

        {!coreUnverified && coreMissing && !canAutoInstallCore && (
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

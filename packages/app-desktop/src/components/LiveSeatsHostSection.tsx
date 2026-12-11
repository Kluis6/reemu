import {
  Avatar,
  Badge,
  Body1,
  Button,
  Caption1,
  makeStyles,
  MessageBar,
  MessageBarBody,
  Select,
  Subtitle2,
  Switch,
  tokens,
} from '@fluentui/react-components'
import { useCallback, useEffect, useMemo, useState, type JSX } from 'react'
import { useTranslation } from 'react-i18next'
import {
  liveSeatsAccept,
  liveSeatsBlock,
  liveSeatsDecline,
  liveSeatsHostState,
  liveSeatsRemove,
  liveSeatsRestoreBackup,
  liveSeatsRestoreControl,
  liveSeatsSetRequestsOpen,
  onLiveSeatsHostChanged,
  type HostLiveSeatsStateDto,
  type HostSeatRequestDto,
} from '../lib/tauri'
import { errorToast, sysToast } from '../lib/toast'
import { useToastStore } from '../stores/useToastStore'

const useStyles = makeStyles({
  card: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalS,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground2,
    border: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  section: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalXS,
  },
  row: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  spaceBetween: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  itemCard: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalXS,
    padding: tokens.spacingHorizontalS,
    borderRadius: tokens.borderRadiusSmall,
    backgroundColor: tokens.colorNeutralBackground3,
  },
  muted: {
    color: tokens.colorNeutralForeground3,
  },
})

export function LiveSeatsHostSection({ open = true }: { open?: boolean }): JSX.Element | null {
  const s = useStyles()
  const { t } = useTranslation()
  const push = useToastStore((st) => st.push)
  const [state, setState] = useState<HostLiveSeatsStateDto | null>(null)
  const [busy, setBusy] = useState(false)
  const [confirmTakeoverId, setConfirmTakeoverId] = useState<string | null>(null)
  const [chosenPorts, setChosenPorts] = useState<Record<string, number>>({})

  useEffect(() => {
    const off = onLiveSeatsHostChanged((next) => {
      setState(next)
    })
    return () => off()
  }, [])

  useEffect(() => {
    if (!open) return
    let alive = true
    void liveSeatsHostState(true)
      .then((snap) => {
        if (alive) setState(snap)
      })
      .catch(() => {})
    return () => {
      alive = false
    }
  }, [open])

  const freeCoopPorts = useMemo(() => {
    if (!state) return []
    const occupied = new Set(state.seats.map((seat) => seat.port))
    const ports: number[] = []
    for (let p = 1; p < Math.max(1, state.ports); p += 1) {
      if (!occupied.has(p)) ports.push(p)
    }
    return ports
  }, [state])

  const runHostMutation = useCallback(
    (fn: () => Promise<HostLiveSeatsStateDto>) => {
      if (busy) return
      setBusy(true)
      void fn()
        .then((next) => {
          setState(next)
          setConfirmTakeoverId(null)
        })
        .catch((err: unknown) => push(errorToast(err, 'liveSeats')))
        .finally(() => setBusy(false))
    },
    [busy, push],
  )

  const handleRestoreBackup = useCallback(
    (backupId: string) => {
      if (busy) return
      setBusy(true)
      void liveSeatsRestoreBackup(backupId)
        .then((report) => {
          if (report.hardcoreBlockedState) {
            push(sysToast(t('live.seats.restoredHardcoreToast'), 'Warning'))
          } else {
            push(sysToast(t('live.seats.restoredToast'), 'Success'))
          }
        })
        .catch((err: unknown) => push(errorToast(err, 'liveSeats')))
        .finally(() => setBusy(false))
    },
    [busy, push, t],
  )

  if (!state) return null
  const showLiveControls = state.available && state.supported
  if (!showLiveControls && state.backups.length === 0) return null

  const activeRequests = state.requests.filter(
    (r) => r.state === 'pending' || r.state === 'accepted',
  )
  const takeoverSeat = state.seats.find((seat) => seat.port === 0)
  const coopSeats = [...state.seats]
    .filter((seat) => seat.port >= 1)
    .sort((a, b) => a.port - b.port)

  const portForRequest = (req: HostSeatRequestDto): number => {
    const picked = chosenPorts[req.id]
    if (picked !== undefined && freeCoopPorts.includes(picked)) return picked
    return freeCoopPorts[0] ?? 1
  }

  return (
    <div className={s.card} data-testid="live-seats-host-section">
      <Subtitle2>{t('live.seats.hostTitle')}</Subtitle2>

      {showLiveControls && (
        <>
          <Switch
            checked={!state.requestsOpen}
            disabled={busy}
            label={t('live.seats.pauseRequests')}
            onChange={(_, d) =>
              runHostMutation(() => liveSeatsSetRequestsOpen(!d.checked))
            }
          />

          <div className={s.section}>
            <Body1>{t('live.seats.requestsHeading', { count: activeRequests.length })}</Body1>
            {activeRequests.length === 0 ? (
              <Caption1 className={s.muted}>{t('live.seats.noRequests')}</Caption1>
            ) : (
              activeRequests.map((req) => {
                const gamer = req.username || t('live.seats.unknownGamer')
                const isTakeover = req.mode === 'takeover'
                const selectedPort = portForRequest(req)
                return (
                  <div key={req.id} className={s.itemCard} data-testid={`live-seat-req-${req.id}`}>
                    <div className={s.spaceBetween}>
                      <div className={s.row}>
                        <Avatar
                          name={gamer}
                          image={req.avatarUrl ? { src: req.avatarUrl } : undefined}
                          size={24}
                        />
                        <Body1>{`@${gamer}`}</Body1>
                        <Badge appearance="tint" color={isTakeover ? 'warning' : 'informative'}>
                          {isTakeover ? t('live.seats.modeTakeover') : t('live.seats.modeCoop')}
                        </Badge>
                        <Caption1 className={s.muted}>
                          {req.client === 'reemu' ? 'ReEmu' : 'Web'}
                        </Caption1>
                      </div>
                    </div>

                    {req.state === 'accepted' ? (
                      <Caption1 className={s.muted}>{t('live.seats.preparingSave')}</Caption1>
                    ) : isTakeover && confirmTakeoverId === req.id ? (
                      <>
                        <MessageBar intent="warning">
                          <MessageBarBody>{t('live.seats.takeoverWarning')}</MessageBarBody>
                        </MessageBar>
                        <div className={s.row}>
                          <Button
                            size="small"
                            appearance="primary"
                            disabled={busy}
                            onClick={() => runHostMutation(() => liveSeatsAccept(req.id, 0))}
                          >
                            {t('live.seats.confirmTakeover')}
                          </Button>
                          <Button
                            size="small"
                            appearance="subtle"
                            disabled={busy}
                            onClick={() => setConfirmTakeoverId(null)}
                          >
                            {t('live.seats.cancel')}
                          </Button>
                        </div>
                      </>
                    ) : (
                      <div className={s.row}>
                        {!isTakeover && freeCoopPorts.length > 1 && (
                          <Select
                            size="small"
                            aria-label={t('live.seats.choosePort')}
                            value={String(selectedPort)}
                            disabled={busy}
                            onChange={(_, d) => {
                              const nextPort = Number(d.value)
                              if (!Number.isNaN(nextPort)) {
                                setChosenPorts((prev) => ({ ...prev, [req.id]: nextPort }))
                              }
                            }}
                          >
                            {freeCoopPorts.map((p) => (
                              <option key={p} value={String(p)}>
                                {`P${p + 1}`}
                              </option>
                            ))}
                          </Select>
                        )}
                        {isTakeover ? (
                          <Button
                            size="small"
                            appearance="primary"
                            disabled={busy || !state.canTakeover}
                            onClick={() => setConfirmTakeoverId(req.id)}
                          >
                            {t('live.seats.accept')}
                          </Button>
                        ) : (
                          <Button
                            size="small"
                            appearance="primary"
                            disabled={busy || freeCoopPorts.length === 0}
                            onClick={() =>
                              runHostMutation(() => liveSeatsAccept(req.id, selectedPort))
                            }
                          >
                            {t('live.seats.acceptAs', { player: selectedPort + 1 })}
                          </Button>
                        )}
                        <Button
                          size="small"
                          appearance="secondary"
                          disabled={busy}
                          onClick={() => runHostMutation(() => liveSeatsDecline(req.id))}
                        >
                          {t('live.seats.decline')}
                        </Button>
                        <Button
                          size="small"
                          appearance="subtle"
                          disabled={busy}
                          onClick={() => runHostMutation(() => liveSeatsBlock(req.id))}
                        >
                          {t('live.seats.block')}
                        </Button>
                      </div>
                    )}
                  </div>
                )
              })
            )}
          </div>

          <div className={s.section}>
            <Body1>{t('live.seats.seatsHeading')}</Body1>
            <div className={s.itemCard}>
              <div className={s.spaceBetween}>
                <Body1>
                  {takeoverSeat
                    ? `P1 @${takeoverSeat.username || t('live.seats.unknownGamer')}`
                    : `P1 (${t('live.seats.you')})`}
                </Body1>
                {takeoverSeat?.seatId && (
                  <Button
                    size="small"
                    appearance="primary"
                    disabled={busy}
                    onClick={() =>
                      runHostMutation(() => liveSeatsRestoreControl(takeoverSeat.seatId!))
                    }
                  >
                    {t('live.seats.restoreControl')}
                  </Button>
                )}
              </div>
            </div>
            {coopSeats.map((seat) => (
              <div key={`${seat.port}-${seat.alvaId}`} className={s.itemCard}>
                <div className={s.spaceBetween}>
                  <Body1>{`P${seat.port + 1} @${seat.username || t('live.seats.unknownGamer')}`}</Body1>
                  {seat.seatId && (
                    <Button
                      size="small"
                      appearance="secondary"
                      disabled={busy}
                      onClick={() => runHostMutation(() => liveSeatsRemove(seat.seatId!))}
                    >
                      {t('live.seats.removeSeat')}
                    </Button>
                  )}
                </div>
              </div>
            ))}
          </div>
        </>
      )}

      {state.backups.length > 0 && (
        <div className={s.section}>
          {state.backups.map((b) => (
            <Button
              key={b.backupId}
              size="small"
              appearance="subtle"
              disabled={busy}
              onClick={() => handleRestoreBackup(b.backupId)}
            >
              {t('live.seats.restoreSaveBefore', {
                guest: b.guestUsername || t('live.seats.unknownGamer'),
              })}
            </Button>
          ))}
        </div>
      )}
    </div>
  )
}

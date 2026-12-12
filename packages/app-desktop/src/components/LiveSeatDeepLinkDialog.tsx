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
  makeStyles,
  MessageBar,
  MessageBarBody,
  Spinner,
  tokens,
} from '@fluentui/react-components'
import { useQuery } from '@tanstack/react-query'
import { useEffect, useState, type JSX } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router-dom'
import { useAlvanistaConnect } from '../hooks/useAlvanistaConnect'
import { ALVANISTA_CACHED_KEY } from '../hooks/useEffectiveProfile'
import { DIALOG_FADE_ONLY } from '../lib/motion'
import {
  alvanistaCachedStatus,
  deepLinkTakePending,
  liveSeatGuestPreview,
  liveSeatGuestStart,
  liveSeatsShowRequestNotice,
  onDeepLink,
  onLiveSeatRequestChime,
  type DeepLinkAction,
} from '../lib/tauri'
import { errorToast, sysToast } from '../lib/toast'
import { playUiSound } from '../lib/uiPrefs'
import { useToastStore } from '../stores/useToastStore'
import { useModalButtonStyles } from '../styles/buttons'

const useStyles = makeStyles({
  surface: { maxWidth: '520px', width: 'calc(100vw - 32px)' },
  content: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalM },
  actions: { flexWrap: 'wrap', justifyContent: 'flex-end' },
  row: { display: 'flex', alignItems: 'center', gap: tokens.spacingHorizontalS },
})

/**
 * Ouvinte global para:
 * 1. Som discreto (`liveSeatRequest`) quando chega pedido de assento na live do host.
 * 2. Deep links `reemu://live/<id>/seat?mode=coop|takeover`, sempre pedindo
 *    confirmacao explicita antes de enviar o pedido ao servidor (D347).
 */
export function LiveSeatDeepLinkDialog(): JSX.Element | null {
  const s = useStyles()
  const btn = useModalButtonStyles()
  const { t } = useTranslation()
  const navigate = useNavigate()
  const push = useToastStore((st) => st.push)
  const [action, setAction] = useState<DeepLinkAction | null>(null)
  const [starting, setStarting] = useState(false)

  const alva = useQuery({
    queryKey: ALVANISTA_CACHED_KEY,
    queryFn: alvanistaCachedStatus,
    retry: false,
  })
  const { connect, cancel, connecting } = useAlvanistaConnect({
    scopes: ['live', 'gamelog'],
  })

  useEffect(() => {
    const offChime = onLiveSeatRequestChime((req) => {
      playUiSound('liveSeatRequest')
      const user = req?.username?.trim() || t('live.seats.unknownGamer')
      const title = t('live.seats.requestNoticeTitle')
      const body = t(
        req?.mode === 'takeover'
          ? 'live.seats.requestNoticeTakeover'
          : 'live.seats.requestNoticeCoop',
        { user },
      )
      useToastStore.getState().push(sysToast(body, 'Info'))
      void liveSeatsShowRequestNotice(title, body).catch(() => {})
    })
    const offLink = onDeepLink((incoming) => {
      setAction(incoming)
    })
    void deepLinkTakePending()
      .then((pending) => {
        if (pending) setAction(pending)
      })
      .catch(() => {})
    return () => {
      offChime()
      offLink()
    }
  }, [t])

  const hasLiveScope = Boolean(
    alva.data?.connected && (alva.data.scopes ?? []).includes('live'),
  )

  const previewQuery = useQuery({
    queryKey: ['live-seat-preview', action?.liveId ?? ''],
    queryFn: () => liveSeatGuestPreview(action!.liveId),
    enabled: Boolean(action && hasLiveScope),
    retry: false,
  })

  if (!action) return null

  const close = () => {
    if (connecting) cancel()
    setAction(null)
  }

  const preview = previewQuery.data
  const isTakeover = action.mode === 'takeover'
  const canAcceptThisMode = preview
    ? isTakeover
      ? preview.canTakeover
      : preview.canCoop
    : false
  const canJoin = Boolean(
    preview &&
      preview.state === 'live' &&
      preview.supported &&
      preview.requestsOpen &&
      canAcceptThisMode,
  )

  const confirmJoin = () => {
    if (!preview || starting) return
    setStarting(true)
    const target = action
    void liveSeatGuestStart(
      target.liveId,
      target.mode,
      preview.hostUsername,
      preview.gameTitle,
    )
      .then(() => {
        setAction(null)
        navigate(`/live-seat/${target.liveId}`)
      })
      .catch((err: unknown) => {
        push(errorToast(err, 'liveSeats'))
      })
      .finally(() => setStarting(false))
  }

  return (
    <Dialog
      open
      modalType="non-modal"
      onOpenChange={(_, d) => !d.open && close()}
      surfaceMotion={DIALOG_FADE_ONLY}
    >
      <DialogSurface className={s.surface} data-testid="live-seat-deeplink-dialog">
        <DialogBody>
          <DialogTitle>
            {preview?.hostUsername
              ? t('live.seats.deepLinkTitle', { host: preview.hostUsername })
              : t('live.seats.deepLinkTitleGeneric')}
          </DialogTitle>
          <DialogContent className={s.content}>
            {!hasLiveScope ? (
              <>
                <Body1>{t('live.seats.deepLinkConnectHint')}</Body1>
                {connecting && (
                  <div className={s.row}>
                    <Spinner size="tiny" />
                    <Caption1>{t('collection.connecting')}</Caption1>
                  </div>
                )}
              </>
            ) : previewQuery.isPending ? (
              <div className={s.row}>
                <Spinner size="small" />
              </div>
            ) : previewQuery.isError || !canJoin ? (
              <MessageBar intent="warning">
                <MessageBarBody>{t('live.seats.deepLinkUnavailable')}</MessageBarBody>
              </MessageBar>
            ) : (
              <Body1>
                {t(
                  isTakeover
                    ? 'live.seats.deepLinkConfirmTakeover'
                    : 'live.seats.deepLinkConfirmCoop',
                  {
                    host: preview!.hostUsername || t('live.seats.unknownGamer'),
                    game: preview!.gameTitle,
                  },
                )}
              </Body1>
            )}
          </DialogContent>
          <DialogActions fluid className={s.actions}>
            <Button className={btn.secondary} disabled={starting} onClick={close}>
              {t('live.seats.cancel')}
            </Button>
            {!hasLiveScope ? (
              <Button appearance="primary" disabled={connecting} onClick={connect}>
                {t('live.seats.deepLinkConnectBtn')}
              </Button>
            ) : (
              canJoin && (
                <Button
                  appearance="primary"
                  disabled={starting}
                  onClick={confirmJoin}
                >
                  {t('live.seats.deepLinkConfirmBtn')}
                </Button>
              )
            )}
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  )
}

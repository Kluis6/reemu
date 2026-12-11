import {
  Badge,
  Body1,
  Button,
  Caption1,
  makeStyles,
  MessageBar,
  MessageBarBody,
  Spinner,
  Title3,
  tokens,
} from '@fluentui/react-components'
import { useCallback, useEffect, useRef, useState, type JSX } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router-dom'
import { useKeyboardInput } from '../hooks/useKeyboardInput'
import {
  liveSeatGuestLeave,
  liveSeatGuestState,
  liveSeatGuestWhepStart,
  liveSeatGuestWhepStop,
  onLiveSeatGuestChanged,
  type GuestLiveSeatStateDto,
} from '../lib/tauri'

const useStyles = makeStyles({
  root: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalM,
    padding: tokens.spacingHorizontalL,
    height: '100%',
    boxSizing: 'border-box',
  },
  header: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  titleGroup: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: '2px',
  },
  badges: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    flexWrap: 'wrap',
  },
  stage: {
    position: 'relative',
    flex: 1,
    minHeight: '320px',
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: '#000',
    overflow: 'hidden',
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    border: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  video: {
    width: '100%',
    height: '100%',
    objectFit: 'contain',
    backgroundColor: '#000',
  },
  overlayStatus: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
  },
  muted: {
    color: tokens.colorNeutralForeground3,
  },
})

function waitForIceGathering(pc: RTCPeerConnection, timeoutMs = 800): Promise<void> {
  if (pc.iceGatheringState === 'complete') return Promise.resolve()
  return new Promise((resolve) => {
    const done = () => {
      pc.removeEventListener('icegatheringstatechange', onChange)
      clearTimeout(timer)
      resolve()
    }
    const onChange = () => {
      if (pc.iceGatheringState === 'complete') done()
    }
    const timer = setTimeout(done, timeoutMs)
    pc.addEventListener('icegatheringstatechange', onChange)
  })
}

export function LiveSeatGuestScreen(): JSX.Element {
  const s = useStyles()
  const { t } = useTranslation()
  const navigate = useNavigate()
  const [guest, setGuest] = useState<GuestLiveSeatStateDto | null>(null)
  const [leaving, setLeaving] = useState(false)
  const videoRef = useRef<HTMLVideoElement | null>(null)

  useKeyboardInput()

  useEffect(() => {
    const off = onLiveSeatGuestChanged((next) => {
      setGuest(next)
    })
    void liveSeatGuestState()
      .then((snap) => setGuest(snap))
      .catch(() => {})
    return () => off()
  }, [])

  const whepReady = Boolean(guest?.whepReady && guest?.liveId)
  const liveId = guest?.liveId ?? null

  useEffect(() => {
    if (!whepReady || !liveId || typeof RTCPeerConnection === 'undefined') return
    let cancelled = false
    const pc = new RTCPeerConnection()
    const media = new MediaStream()

    pc.addTransceiver('video', { direction: 'recvonly' })
    pc.addTransceiver('audio', { direction: 'recvonly' })
    pc.ontrack = (ev) => {
      if (ev.streams && ev.streams[0]) {
        if (videoRef.current) {
          videoRef.current.srcObject = ev.streams[0]
          void videoRef.current.play().catch(() => {})
        }
      } else {
        media.addTrack(ev.track)
        if (videoRef.current) {
          videoRef.current.srcObject = media
          void videoRef.current.play().catch(() => {})
        }
      }
    }

    void (async () => {
      try {
        const offer = await pc.createOffer()
        if (cancelled) return
        await pc.setLocalDescription(offer)
        await waitForIceGathering(pc)
        if (cancelled) return
        const localSdp = pc.localDescription?.sdp ?? offer.sdp ?? ''
        if (!localSdp) return
        const answerSdp = await liveSeatGuestWhepStart(localSdp)
        if (cancelled) return
        await pc.setRemoteDescription({ type: 'answer', sdp: answerSdp })
      } catch {
        // O estado do assento segue pelo canal de sinalizacao; o video tenta reconectar se mudar.
      }
    })()

    return () => {
      cancelled = true
      try {
        pc.close()
      } catch {
        // ignore
      }
      if (videoRef.current) {
        videoRef.current.srcObject = null
      }
      void liveSeatGuestWhepStop().catch(() => {})
    }
  }, [whepReady, liveId])

  const handleLeave = useCallback(() => {
    if (leaving) return
    setLeaving(true)
    void liveSeatGuestLeave()
      .catch(() => {})
      .finally(() => {
        setLeaving(false)
        navigate('/')
      })
  }, [leaving, navigate])

  const host = guest?.hostUsername || t('live.seats.unknownGamer')
  const phase = guest?.phase ?? 'idle'
  const isPlaying = phase === 'playing'
  const isEnded = phase === 'idle' || phase === 'closed' || phase === 'error'

  let statusLine: string | null = null
  if (phase === 'joining' || phase === 'pending') {
    statusLine = t('live.seats.guestWaiting', { host })
  } else if (phase === 'accepted') {
    statusLine = t('live.seats.guestAccepted', { host })
  } else if (phase === 'connecting') {
    statusLine = t('live.seats.guestConnecting')
  } else if (phase === 'playing') {
    statusLine = t('live.seats.guestPadHint')
  } else if (phase === 'closed' || phase === 'error') {
    statusLine = t('live.seats.guestClosed', { reason: guest?.reason ?? 'closed' })
  }

  return (
    <div
      className={s.root}
      data-testid="live-seat-guest-screen"
      {...(isPlaying ? { 'data-live-seat-playing': '' } : {})}
    >
      <div className={s.header}>
        <div className={s.titleGroup}>
          <Title3>{t('live.seats.guestScreenTitle', { host })}</Title3>
          {guest?.gameTitle && <Caption1 className={s.muted}>{guest.gameTitle}</Caption1>}
        </div>
        <div className={s.badges}>
          {isPlaying && (
            <Badge appearance="filled" color="brand">
              {guest?.mode === 'takeover'
                ? t('live.seats.guestPlayingTakeover')
                : t('live.seats.guestPlayingAs', { player: (guest?.port ?? 1) + 1 })}
            </Badge>
          )}
          <Button
            appearance={isEnded ? 'primary' : 'secondary'}
            disabled={leaving}
            onClick={handleLeave}
          >
            {isEnded ? t('live.seats.guestBackHome') : t('live.seats.guestLeave')}
          </Button>
        </div>
      </div>

      {statusLine && (
        <MessageBar intent={phase === 'error' ? 'warning' : 'info'}>
          <MessageBarBody>
            <span className={s.overlayStatus}>
              {(phase === 'joining' ||
                phase === 'pending' ||
                phase === 'accepted' ||
                phase === 'connecting') && <Spinner size="tiny" />}
              <Body1>{statusLine}</Body1>
            </span>
          </MessageBarBody>
        </MessageBar>
      )}

      <div className={s.stage}>
        <video ref={videoRef} className={s.video} autoPlay playsInline />
      </div>
    </div>
  )
}

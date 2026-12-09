import {
  Body1,
  Button,
  Caption1,
  Slider,
  Tooltip,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowClockwiseRegular,
  ArrowCounterclockwiseRegular,
  DismissRegular,
  HeadphonesRegular,
  PauseFilled,
  PlayFilled,
  Speaker2Regular,
  SpeakerMuteRegular,
} from '@fluentui/react-icons'
import { useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useRef } from 'react'
import { useTranslation } from 'react-i18next'
import { useLocation, useNavigate } from 'react-router-dom'
import { formatMediaDuration } from '../lib/creatorRadarCatalog'
import { ListenTracker } from '../lib/listenTracker'
import {
  alvanistaRadarReportListen,
  alvanistaRadarSaveProgress,
  alvanistaRadarTrackEvents,
  onPodcastTrayCommand,
  podcastSetPlaybackState,
} from '../lib/tauri'
import { TOOLTIP_POSITION } from '../lib/tooltip'
import {
  saveLocalPodcastResume,
  usePodcastPlayerStore,
} from '../stores/usePodcastPlayerStore'

const PROGRESS_SAVE_INTERVAL_MS = 10_000

const useStyles = makeStyles({
  dock: {
    position: 'fixed',
    left: 'calc(var(--reemuRailW, 64px) + 20px)',
    right: '20px',
    bottom: '54px',
    zIndex: 900,
    display: 'grid',
    ':global(body:has([data-settings-surface])) &': { display: 'none' },
    gridTemplateColumns: 'minmax(200px, 1.3fr) minmax(260px, 2fr) auto',
    alignItems: 'center',
    gap: tokens.spacingHorizontalL,
    padding: '10px 16px',
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: `${tokens.shadow16}, inset 0 0 0 1px var(--reemuCardStroke)`,
    ['--colorNeutralBackground2' as string]: 'var(--reemuSurface2)',
    ['--colorNeutralBackground3' as string]: 'var(--reemuSurface3)',
    '@media (max-width: 960px)': {
      gridTemplateColumns: 'minmax(0, 1fr) auto',
      rowGap: tokens.spacingVerticalS,
    },
  },
  dockHidden: {
    display: 'none',
  },
  trackBtn: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    minWidth: 0,
    padding: '4px 6px',
    border: 'none',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'transparent',
    color: tokens.colorNeutralForeground1,
    textAlign: 'left',
    cursor: 'pointer',
    fontFamily: tokens.fontFamilyBase,
    ':hover': {
      backgroundColor: 'var(--reemuSurface2Hover)',
    },
    ':focus-visible': {
      backgroundColor: 'var(--reemuSurface2Hover)',
    },
  },
  artwork: {
    width: '44px',
    height: '44px',
    borderRadius: tokens.borderRadiusMedium,
    objectFit: 'cover',
    backgroundColor: 'var(--reemuSurface2)',
    flexShrink: 0,
    display: 'grid',
    placeItems: 'center',
    color: 'var(--reemuBrandAccent)',
    fontSize: '20px',
  },
  meta: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
    minWidth: 0,
  },
  title: {
    fontWeight: tokens.fontWeightSemibold,
    whiteSpace: 'nowrap',
    overflow: 'hidden',
    textOverflow: 'ellipsis',
  },
  sub: {
    color: tokens.colorNeutralForeground2,
    whiteSpace: 'nowrap',
    overflow: 'hidden',
    textOverflow: 'ellipsis',
  },
  center: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    minWidth: 0,
    '@media (max-width: 960px)': {
      gridColumn: '1 / -1',
    },
  },
  transportRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    gap: tokens.spacingHorizontalS,
  },
  timelineRow: {
    display: 'grid',
    gridTemplateColumns: 'auto minmax(0, 1fr) auto',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
  },
  timeLabel: {
    fontVariantNumeric: 'tabular-nums',
    color: tokens.colorNeutralForeground2,
    minWidth: '42px',
    textAlign: 'center',
  },
  slider: {
    width: '100%',
    minWidth: '100px',
  },
  trailing: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalXS,
  },
  rateBtn: {
    minWidth: '48px',
    fontVariantNumeric: 'tabular-nums',
    fontWeight: tokens.fontWeightSemibold,
  },
})

/**
 * Player global de podcasts do Radar de Criadores, montado no `RootLayout` para
 * continuar tocando ao navegar entre telas e tambem em segundo plano no System Tray
 * (segurando apenas `ResourceCaps::AUDIO_OUTPUT` enquanto `playing === true`).
 */
export function PodcastDockPlayer() {
  const { t, i18n } = useTranslation()
  const s = useStyles()
  const qc = useQueryClient()
  const navigate = useNavigate()
  const { pathname } = useLocation()

  const track = usePodcastPlayerStore((st) => st.track)
  const playing = usePodcastPlayerStore((st) => st.playing)
  const positionS = usePodcastPlayerStore((st) => st.positionS)
  const durationS = usePodcastPlayerStore((st) => st.durationS)
  const playbackRate = usePodcastPlayerStore((st) => st.playbackRate)
  const muted = usePodcastPlayerStore((st) => st.muted)
  const volume = usePodcastPlayerStore((st) => st.volume)
  const commandSeq = usePodcastPlayerStore((st) => st.commandSeq)
  const lastCommand = usePodcastPlayerStore((st) => st.lastCommand)
  const togglePlay = usePodcastPlayerStore((st) => st.togglePlay)
  const pause = usePodcastPlayerStore((st) => st.pause)
  const seekBy = usePodcastPlayerStore((st) => st.seekBy)
  const seekTo = usePodcastPlayerStore((st) => st.seekTo)
  const cyclePlaybackRate = usePodcastPlayerStore((st) => st.cyclePlaybackRate)
  const toggleMute = usePodcastPlayerStore((st) => st.toggleMute)
  const stop = usePodcastPlayerStore((st) => st.stop)
  const syncAudioSnapshot = usePodcastPlayerStore((st) => st.syncAudioSnapshot)
  const reset = usePodcastPlayerStore((st) => st.reset)

  const audioRef = useRef<HTMLAudioElement>(null)
  const trackerRef = useRef<ListenTracker | null>(null)
  const lastSavedAtRef = useRef<number>(0)
  const reportedPlayRef = useRef<string | null>(null)
  const resumeAppliedForIdRef = useRef<string | null>(null)
  const trackRef = useRef(track)
  trackRef.current = track

  const persistCheckpoint = useCallback(
    (posS: number, durS: number, completed: boolean, invalidateFeed = false) => {
      const cur = trackRef.current
      if (!cur) return
      const key = cur.postId ?? cur.id
      saveLocalPodcastResume(key, posS, durS, completed)
      if (cur.postId) {
        void alvanistaRadarSaveProgress(
          cur.postId,
          completed ? 0 : Math.max(0, Math.round(posS * 1000)),
          Math.max(0, Math.round(durS * 1000)),
          completed,
        )
          .then(() => {
            if (invalidateFeed) {
              void qc.invalidateQueries({ queryKey: ['alvanista-radar'] })
            }
          })
          .catch(() => {})
      }
    },
    [qc],
  )

  const flushTracker = useCallback((posS?: number, durS?: number) => {
    const tracker = trackerRef.current
    if (!tracker) return
    const report =
      posS !== undefined && durS !== undefined && durS > 0
        ? tracker.flush(posS * 1000, durS * 1000)
        : tracker.flush()
    if (report) {
      void alvanistaRadarReportListen(report).catch(() => {})
    }
  }, [])

  // Troca de faixa: prepara rastreador estatistico e retoma posicao inicial
  const trackId = track?.id ?? null
  const trackPostId = track?.postId ?? null
  const trackAudioUrl = track?.audioUrl ?? null

  useEffect(() => {
    const audio = audioRef.current
    if (!trackId || !trackAudioUrl || !audio) return

    if (trackPostId) {
      if (!trackerRef.current || trackerRef.current.currentPostId !== trackPostId) {
        trackerRef.current = new ListenTracker(trackPostId, 'roster')
      }
    } else {
      trackerRef.current = null
    }

    if (audio.src !== trackAudioUrl) {
      resumeAppliedForIdRef.current = null
      audio.src = trackAudioUrl
      audio.playbackRate = usePodcastPlayerStore.getState().playbackRate
      audio.muted = usePodcastPlayerStore.getState().muted
      audio.volume = usePodcastPlayerStore.getState().volume
      void audio.play().catch(() => {
        syncAudioSnapshot({ playing: false })
      })
    }
  }, [syncAudioSnapshot, trackAudioUrl, trackId, trackPostId])

  // Se `postId` foi resolvido de forma assincrona depois que o episodio comecou a tocar
  useEffect(() => {
    if (!track?.postId) return
    if (!trackerRef.current || trackerRef.current.currentPostId !== track.postId) {
      trackerRef.current = new ListenTracker(track.postId, 'roster')
      const audio = audioRef.current
      if (audio && Number.isFinite(audio.currentTime)) {
        trackerRef.current.anchor(
          audio.currentTime * 1000,
          Number.isFinite(audio.duration) && audio.duration > 0
            ? audio.duration * 1000
            : track.durationS * 1000,
        )
      }
    }
  }, [track?.durationS, track?.postId])

  // Sincroniza velocidade, volume e mute no elemento HTMLAudioElement
  useEffect(() => {
    const audio = audioRef.current
    if (!audio) return
    audio.playbackRate = playbackRate
    audio.muted = muted
    audio.volume = volume
  }, [muted, playbackRate, volume])

  // Executa comandos imperativos disparados pela store, bandeja ou MediaSession
  useEffect(() => {
    const audio = audioRef.current
    if (!lastCommand || !audio) return

    if (lastCommand.type === 'play') {
      void audio.play().catch(() => {
        syncAudioSnapshot({ playing: false })
      })
      return
    }
    if (lastCommand.type === 'pause') {
      audio.pause()
      return
    }
    if (lastCommand.type === 'toggle') {
      if (audio.paused) {
        void audio.play().catch(() => {
          syncAudioSnapshot({ playing: false })
        })
      } else {
        audio.pause()
      }
      return
    }
    if (lastCommand.type === 'seekTo') {
      const next = Math.max(0, lastCommand.seconds)
      audio.currentTime = next
      trackerRef.current?.anchor(next * 1000)
      syncAudioSnapshot({ positionS: next })
      const dur =
        (Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : durationS) || 0
      persistCheckpoint(next, dur, false)
      return
    }
    if (lastCommand.type === 'seekBy') {
      const dur =
        (Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : durationS) || 0
      const base = Number.isFinite(audio.currentTime) ? audio.currentTime : positionS
      const clamped = Math.max(
        0,
        dur > 0 ? Math.min(dur, base + lastCommand.deltaSeconds) : base + lastCommand.deltaSeconds,
      )
      audio.currentTime = clamped
      trackerRef.current?.anchor(clamped * 1000)
      syncAudioSnapshot({ positionS: clamped })
      persistCheckpoint(clamped, dur, false)
      return
    }
    if (lastCommand.type === 'stop') {
      const dur =
        (Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : durationS) || 0
      const curPos = Number.isFinite(audio.currentTime) ? audio.currentTime : positionS
      flushTracker(curPos, dur)
      persistCheckpoint(curPos, dur, false, true)
      audio.pause()
      audio.removeAttribute('src')
      audio.load()
      trackerRef.current = null
      reportedPlayRef.current = null
      resumeAppliedForIdRef.current = null
      reset()
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [commandSeq])

  // Pausa automaticamente ao iniciar um jogo (`/play/:romId`) para nao disputar audio
  useEffect(() => {
    if (pathname.startsWith('/play/') && playing) {
      pause()
    }
  }, [pathname, pause, playing])

  // Sincroniza lease `AUDIO_OUTPUT` e itens de menu no System Tray (`BackgroundRuntime`)
  const progressPct =
    durationS > 0 ? Math.min(100, Math.max(0, Math.round((positionS / durationS) * 100))) : null

  useEffect(() => {
    const loaded = track !== null
    const trayTitle = track
      ? track.communityName
        ? `${track.title} · ${track.communityName}`
        : track.title
      : null
    const toggleLabel = playing
      ? t('creatorRadar.trayPausePodcast')
      : t('creatorRadar.trayResumePodcast')
    void podcastSetPlaybackState({
      loaded,
      playing,
      title: trayTitle,
      progressPct,
      toggleLabel,
      forwardLabel: t('creatorRadar.trayForward15'),
      stopLabel: t('creatorRadar.trayClosePlayer'),
    }).catch(() => {})
  }, [i18n.language, playing, progressPct, t, track])

  // Escuta cliques nos controles do menu de contexto do System Tray
  useEffect(() => {
    let cancelled = false
    let unlisten: (() => void) | null = null
    void onPodcastTrayCommand((cmd) => {
      if (cancelled) return
      if (cmd === 'toggle') usePodcastPlayerStore.getState().togglePlay()
      else if (cmd === 'forward') usePodcastPlayerStore.getState().seekBy(15)
      else if (cmd === 'stop') usePodcastPlayerStore.getState().stop()
    }).then((fn) => {
      if (cancelled) fn()
      else unlisten = fn
    })
    return () => {
      cancelled = true
      unlisten?.()
    }
  }, [])

  // Integra controles de midia nativos do SO (`navigator.mediaSession`)
  useEffect(() => {
    if (typeof navigator === 'undefined' || !('mediaSession' in navigator) || !navigator.mediaSession) {
      return
    }
    const ms = navigator.mediaSession
    if (!track) {
      ms.metadata = null
      ms.playbackState = 'none'
      return
    }
    if (typeof MediaMetadata !== 'undefined') {
      ms.metadata = new MediaMetadata({
        title: track.title,
        artist: track.publisherHandle ? `@${track.publisherHandle}` : track.communityName,
        album: track.communityName || 'Alvanista',
        artwork: track.artworkUrl ? [{ src: track.artworkUrl }] : [],
      })
    }
    ms.playbackState = playing ? 'playing' : 'paused'
    try {
      ms.setActionHandler('play', () => usePodcastPlayerStore.getState().resume())
      ms.setActionHandler('pause', () => usePodcastPlayerStore.getState().pause())
      ms.setActionHandler('seekbackward', () => usePodcastPlayerStore.getState().seekBy(-15))
      ms.setActionHandler('seekforward', () => usePodcastPlayerStore.getState().seekBy(15))
      ms.setActionHandler('stop', () => usePodcastPlayerStore.getState().stop())
    } catch {
      // Alguns ambientes WebView nao implementam todos os action handlers.
    }
  }, [playing, track])

  const hideVisualBar = !track || pathname.startsWith('/play/') || pathname === '/onboarding'
  const effectiveDur = durationS > 0 ? durationS : track?.durationS ?? 0

  return (
    <>
      <audio
        ref={audioRef}
        preload="metadata"
        data-testid="podcast-audio-element"
        onLoadedMetadata={(e) => {
          const el = e.currentTarget
          const dur =
            Number.isFinite(el.duration) && el.duration > 0
              ? Math.floor(el.duration)
              : track?.durationS ?? 0
          let startPos = el.currentTime
          if (track && resumeAppliedForIdRef.current !== track.id) {
            resumeAppliedForIdRef.current = track.id
            if (track.initialResumeS > 0 && (dur <= 0 || track.initialResumeS < dur * 0.98)) {
              el.currentTime = track.initialResumeS
              startPos = track.initialResumeS
            }
          }
          trackerRef.current?.anchor(startPos * 1000, dur * 1000)
          syncAudioSnapshot({ durationS: dur, positionS: startPos })
        }}
        onPlay={(e) => {
          const el = e.currentTarget
          syncAudioSnapshot({ playing: true, error: null })
          const dur =
            Number.isFinite(el.duration) && el.duration > 0
              ? el.duration
              : track?.durationS ?? 0
          trackerRef.current?.anchor(el.currentTime * 1000, dur * 1000)
          if (track && reportedPlayRef.current !== track.id) {
            reportedPlayRef.current = track.id
            void alvanistaRadarTrackEvents([
              {
                kind: 'roster_item_play',
                itemId: track.postId ?? track.id,
                itemType: 'podcast_episode',
                communityId: track.communityId || null,
                position: Math.floor(el.currentTime),
                pct: dur > 0 ? Math.round((el.currentTime / dur) * 100) : 0,
                msPlayed: 0,
              },
            ]).catch(() => {})
          }
        }}
        onPause={(e) => {
          const el = e.currentTarget
          if (el.ended) return
          const dur =
            Number.isFinite(el.duration) && el.duration > 0
              ? el.duration
              : track?.durationS ?? 0
          syncAudioSnapshot({ playing: false, positionS: el.currentTime })
          flushTracker(el.currentTime, dur)
          persistCheckpoint(el.currentTime, dur, false, true)
        }}
        onTimeUpdate={(e) => {
          const el = e.currentTarget
          const pos = Number.isFinite(el.currentTime) ? el.currentTime : 0
          const dur =
            Number.isFinite(el.duration) && el.duration > 0
              ? el.duration
              : track?.durationS ?? 0
          syncAudioSnapshot({ positionS: pos, durationS: dur > 0 ? Math.floor(dur) : durationS })

          if (dur > 0 && trackerRef.current) {
            const report = trackerRef.current.tick(pos * 1000, dur * 1000)
            if (report) {
              void alvanistaRadarReportListen(report).catch(() => {})
            }
          }

          const now = Date.now()
          if (now - lastSavedAtRef.current >= PROGRESS_SAVE_INTERVAL_MS && dur > 0) {
            lastSavedAtRef.current = now
            persistCheckpoint(pos, dur, false)
          }
        }}
        onEnded={(e) => {
          const el = e.currentTarget
          const dur =
            Number.isFinite(el.duration) && el.duration > 0
              ? el.duration
              : track?.durationS ?? 0
          flushTracker(dur, dur)
          persistCheckpoint(0, dur, true, true)
          syncAudioSnapshot({ playing: false, positionS: 0 })
        }}
        onError={() => {
          syncAudioSnapshot({
            playing: false,
            error: t('creatorRadar.audioError'),
          })
        }}
      />

      <div
        role="region"
        aria-label={t('creatorRadar.playerRegion')}
        className={mergeClasses(s.dock, hideVisualBar && s.dockHidden)}
      >
        {track && (
          <>
            <button
              type="button"
              className={s.trackBtn}
              onClick={() => navigate('/radar')}
              aria-label={t('creatorRadar.openInRadar', { title: track.title })}
            >
              {track.artworkUrl ? (
                <img src={track.artworkUrl} alt="" className={s.artwork} draggable={false} />
              ) : (
                <span className={s.artwork} aria-hidden>
                  <HeadphonesRegular />
                </span>
              )}
              <span className={s.meta}>
                <Body1 className={s.title}>{track.title}</Body1>
                <Caption1 className={s.sub}>
                  {track.communityName}
                  {track.publisherHandle ? ` · @${track.publisherHandle}` : ''}
                </Caption1>
              </span>
            </button>

            <div className={s.center}>
              <div className={s.transportRow}>
                <Tooltip
                  positioning={TOOLTIP_POSITION}
                  content={t('creatorRadar.rewind15')}
                  relationship="label"
                >
                  <Button
                    appearance="subtle"
                    size="small"
                    icon={<ArrowCounterclockwiseRegular />}
                    aria-label={t('creatorRadar.rewind15')}
                    onClick={() => seekBy(-15)}
                  />
                </Tooltip>
                <Button
                  appearance="primary"
                  size="medium"
                  icon={playing ? <PauseFilled /> : <PlayFilled />}
                  aria-label={
                    playing ? t('creatorRadar.pause') : t('creatorRadar.play')
                  }
                  onClick={togglePlay}
                />
                <Tooltip
                  positioning={TOOLTIP_POSITION}
                  content={t('creatorRadar.forward15')}
                  relationship="label"
                >
                  <Button
                    appearance="subtle"
                    size="small"
                    icon={<ArrowClockwiseRegular />}
                    aria-label={t('creatorRadar.forward15')}
                    onClick={() => seekBy(15)}
                  />
                </Tooltip>
              </div>
              <div className={s.timelineRow}>
                <Caption1 className={s.timeLabel}>{formatMediaDuration(positionS)}</Caption1>
                <Slider
                  className={s.slider}
                  min={0}
                  max={Math.max(1, Math.floor(effectiveDur))}
                  value={Math.min(Math.max(0, Math.floor(positionS)), Math.max(1, Math.floor(effectiveDur)))}
                  disabled={effectiveDur <= 0}
                  aria-label={t('creatorRadar.seekSlider')}
                  onChange={(_, d) => seekTo(d.value)}
                />
                <Caption1 className={s.timeLabel}>{formatMediaDuration(effectiveDur)}</Caption1>
              </div>
            </div>

            <div className={s.trailing}>
              <Tooltip
                positioning={TOOLTIP_POSITION}
                content={t('creatorRadar.playbackSpeed')}
                relationship="label"
              >
                <Button
                  appearance="secondary"
                  size="small"
                  className={s.rateBtn}
                  aria-label={`${t('creatorRadar.playbackSpeed')}: ${playbackRate}x`}
                  onClick={cyclePlaybackRate}
                >
                  {`${playbackRate}x`}
                </Button>
              </Tooltip>
              <Tooltip
                positioning={TOOLTIP_POSITION}
                content={muted ? t('creatorRadar.unmute') : t('creatorRadar.mute')}
                relationship="label"
              >
                <Button
                  appearance="subtle"
                  size="small"
                  icon={muted ? <SpeakerMuteRegular /> : <Speaker2Regular />}
                  aria-label={muted ? t('creatorRadar.unmute') : t('creatorRadar.mute')}
                  onClick={toggleMute}
                />
              </Tooltip>
              <Tooltip
                positioning={TOOLTIP_POSITION}
                content={t('creatorRadar.closePlayer')}
                relationship="label"
              >
                <Button
                  appearance="subtle"
                  size="small"
                  icon={<DismissRegular />}
                  aria-label={t('creatorRadar.closePlayer')}
                  onClick={stop}
                />
              </Tooltip>
            </div>
          </>
        )}
      </div>
    </>
  )
}

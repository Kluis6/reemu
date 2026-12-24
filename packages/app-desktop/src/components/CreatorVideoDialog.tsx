import {
  Body1,
  Button,
  Caption1,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import {
  LiveRegular,
  OpenRegular,
  VideoRegular,
} from '@fluentui/react-icons'
import { useEffect, useMemo, useRef } from 'react'
import { useTranslation } from 'react-i18next'
import { isLiveKind, resolveVideoEmbed } from '../lib/creatorRadarCatalog'
import { EMBED_SANDBOX } from '../lib/embed'
import { ListenTracker } from '../lib/listenTracker'
import {
  alvanistaRadarOpenExternal,
  alvanistaRadarReportListen,
  alvanistaRadarSaveProgress,
  alvanistaRadarTrackEvents,
  type RadarItem,
} from '../lib/tauri'
import { usePodcastPlayerStore } from '../stores/usePodcastPlayerStore'
import { FullscreenDialog } from './FullscreenDialog'

const useStyles = makeStyles({
  layout: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalL,
    height: '100%',
  },
  stage: {
    position: 'relative',
    width: '100%',
    maxWidth: '1120px',
    marginInline: 'auto',
    aspectRatio: '16 / 9',
    borderRadius: tokens.borderRadiusLarge,
    overflow: 'hidden',
    backgroundColor: '#000',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  frame: {
    width: '100%',
    height: '100%',
    border: 'none',
    display: 'block',
    backgroundColor: '#000',
  },
  fallbackBox: {
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'center',
    justifyContent: 'center',
    gap: tokens.spacingVerticalM,
    width: '100%',
    height: '100%',
    padding: tokens.spacingHorizontalXL,
    textAlign: 'center',
    backgroundColor: 'var(--reemuSurface1)',
  },
  metaCard: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
    maxWidth: '1120px',
    width: '100%',
    marginInline: 'auto',
    padding: tokens.spacingHorizontalL,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  metaInfo: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    minWidth: 0,
  },
  liveChip: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '6px',
    padding: '2px 10px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: tokens.colorPaletteRedBackground3,
    color: tokens.colorNeutralForegroundOnBrand,
    fontSize: '12px',
    fontWeight: tokens.fontWeightSemibold,
    width: 'fit-content',
  },
})

export function CreatorVideoDialog({
  item,
  onClose,
}: {
  item: RadarItem | null
  onClose: () => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const pausePodcast = usePodcastPlayerStore((st) => st.pause)
  const trackerRef = useRef<ListenTracker | null>(null)
  const videoRef = useRef<HTMLVideoElement>(null)

  const embed = useMemo(() => (item ? resolveVideoEmbed(item) : null), [item])

  useEffect(() => {
    if (!item) return
    // Pausa podcast em reproducao para nao misturar duas fontes de audio
    pausePodcast()

    if (embed?.mode === 'native') {
      trackerRef.current = new ListenTracker(item.id, 'roster')
    } else {
      trackerRef.current = null
    }

    void alvanistaRadarTrackEvents([
      {
        kind: isLiveKind(item.kind) ? 'roster_item_click' : 'roster_item_play',
        itemId: item.id,
        itemType: item.kind,
        communityId: item.community.id || null,
        position: 0,
        pct: 0,
        msPlayed: 0,
      },
    ]).catch(() => {})

    const videoEl = videoRef.current
    return () => {
      if (videoEl && trackerRef.current && Number.isFinite(videoEl.duration) && videoEl.duration > 0) {
        const rep = trackerRef.current.flush(videoEl.currentTime * 1000, videoEl.duration * 1000)
        if (rep) {
          void alvanistaRadarReportListen(rep).catch(() => {})
        }
      }
      trackerRef.current = null
    }
  }, [embed?.mode, item, pausePodcast])

  if (!item || !embed) {
    return null
  }

  const externalUrl = embed.externalUrl
  const postUrl = item.media.postUrl && item.media.postUrl !== externalUrl ? item.media.postUrl : null

  return (
    <FullscreenDialog
      open
      onClose={onClose}
      title={item.title}
      actions={
        <>
          {externalUrl && (
            <Button
              appearance="primary"
              icon={<OpenRegular />}
              onClick={() => void alvanistaRadarOpenExternal(externalUrl).catch(() => {})}
            >
              {t('creatorRadar.openInBrowser')}
            </Button>
          )}
          {postUrl && (
            <Button
              appearance="secondary"
              icon={<OpenRegular />}
              onClick={() => void alvanistaRadarOpenExternal(postUrl).catch(() => {})}
            >
              {t('creatorRadar.openPostOnAlvanista')}
            </Button>
          )}
        </>
      }
    >
      <div className={s.layout}>
        <div className={s.stage}>
          {embed.mode === 'native' ? (
            <video
              ref={videoRef}
              className={s.frame}
              src={embed.src}
              poster={item.media.thumbnailUrl ?? item.media.artworkUrl ?? undefined}
              controls
              autoPlay
              onLoadedMetadata={(e) => {
                const el = e.currentTarget
                if (
                  item.media.resumePositionS &&
                  item.media.resumePositionS > 0 &&
                  Number.isFinite(el.duration) &&
                  item.media.resumePositionS < el.duration * 0.98
                ) {
                  el.currentTime = item.media.resumePositionS
                }
                if (Number.isFinite(el.duration) && el.duration > 0) {
                  trackerRef.current?.anchor(el.currentTime * 1000, el.duration * 1000)
                }
              }}
              onTimeUpdate={(e) => {
                const el = e.currentTarget
                if (!Number.isFinite(el.duration) || el.duration <= 0) return
                const rep = trackerRef.current?.tick(el.currentTime * 1000, el.duration * 1000)
                if (rep) {
                  void alvanistaRadarReportListen(rep).catch(() => {})
                }
              }}
              onPause={(e) => {
                const el = e.currentTarget
                if (!Number.isFinite(el.duration) || el.duration <= 0) return
                const rep = trackerRef.current?.flush(el.currentTime * 1000, el.duration * 1000)
                if (rep) {
                  void alvanistaRadarReportListen(rep).catch(() => {})
                }
                void alvanistaRadarSaveProgress(
                  item.id,
                  Math.round(el.currentTime * 1000),
                  Math.round(el.duration * 1000),
                  false,
                ).catch(() => {})
              }}
              onEnded={(e) => {
                const el = e.currentTarget
                const dur = Number.isFinite(el.duration) && el.duration > 0 ? el.duration : 0
                const rep = trackerRef.current?.flush(dur * 1000, dur * 1000)
                if (rep) {
                  void alvanistaRadarReportListen(rep).catch(() => {})
                }
                void alvanistaRadarSaveProgress(item.id, 0, Math.round(dur * 1000), true).catch(
                  () => {},
                )
              }}
            />
          ) : embed.mode === 'youtube' || embed.mode === 'twitch' ? (
            <iframe
              className={s.frame}
              src={embed.src}
              title={item.title}
              allow="autoplay; encrypted-media; fullscreen; picture-in-picture"
              allowFullScreen
              referrerPolicy="origin"
              sandbox={EMBED_SANDBOX}
            />
          ) : (
            <div className={s.fallbackBox}>
              <VideoRegular fontSize={40} />
              <Body1>{t('creatorRadar.externalStreamHint')}</Body1>
              {externalUrl && (
                <Button
                  appearance="primary"
                  icon={<OpenRegular />}
                  onClick={() => void alvanistaRadarOpenExternal(externalUrl).catch(() => {})}
                >
                  {t('creatorRadar.openInBrowser')}
                </Button>
              )}
            </div>
          )}
        </div>

        <div className={s.metaCard}>
          <div className={s.metaInfo}>
            {isLiveKind(item.kind) && (
              <span className={s.liveChip}>
                <LiveRegular />
                {t('creatorRadar.liveNowBadge')}
              </span>
            )}
            <Body1>{item.community.name || item.community.slug}</Body1>
            <Caption1>{item.community.slug}</Caption1>
          </div>
          <Caption1>{t('creatorRadar.embedFallbackNote')}</Caption1>
        </div>
      </div>
    </FullscreenDialog>
  )
}

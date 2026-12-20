import { makeStyles, mergeClasses, tokens } from '@fluentui/react-components'
import { useQuery } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router-dom'
import { useAlvanistaHome } from '../hooks/useAlvanistaHome'
import { useCreatorRadarFeed } from '../hooks/useCreatorRadar'
import { isVideoKind, pickLiveSpotlight, radarItemArtwork } from '../lib/creatorRadarCatalog'
import {
  alvanistaArticlesList,
  alvanistaOpenHomeItem,
  alvanistaOpenHomeSection,
  type AlvanistaArticleDto,
} from '../lib/tauri'
import { wallpaperPosterUrl } from '../lib/wallpapers'
import { CARD_SHADOW } from '../styles/elevation'
import { CARD_GAP } from '../styles/metrics'
import { useBrowseStyles } from '../styles/xbox'
import { SectionHeader } from './SectionHeader'

const useStyles = makeStyles({
  grid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(2, minmax(0, 1fr))',
    gap: `${CARD_GAP}px`,
    '@media (max-width: 760px)': { gridTemplateColumns: 'minmax(0, 1fr)' },
  },
  card: {
    display: 'grid',
    alignItems: 'end',
    position: 'relative',
    isolation: 'isolate',
    overflow: 'hidden',
    aspectRatio: '2 / 1',
    minHeight: '140px',
    width: '100%',
    padding: 0,
    border: 'none',
    fontFamily: 'inherit',
    textAlign: 'left',
    cursor: 'pointer',
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: `inset 0 0 0 1px var(--reemuCardStroke), ${CARD_SHADOW}`,
    color: '#fff',
    transitionProperty: 'transform, box-shadow',
    transitionDuration: tokens.durationFaster,
    transitionTimingFunction: tokens.curveEasyEase,
    '&:hover': {
      boxShadow: `inset 0 0 0 1px ${tokens.colorNeutralStroke1Hover}, ${CARD_SHADOW}`,
    },
    '&:active': {
      transform: 'scale(0.992)',
    },
    '&:focus': { outlineStyle: 'none' },
    '&:focus-visible': {
      outlineStyle: 'none',
      boxShadow: `0 0 0 3px ${tokens.colorBrandStroke1}, ${CARD_SHADOW}`,
    },
    '@media (prefers-reduced-motion: reduce)': {
      transitionDuration: '0ms',
      '&:active': { transform: 'none' },
    },
    '@media (forced-colors: active)': {
      color: 'CanvasText',
      backgroundColor: 'Canvas',
      border: '1px solid CanvasText',
    },
  },
  compact: {
    aspectRatio: 'auto',
    minHeight: 'clamp(108px, 9.5vw, 148px)',
  },
  // A capa e o degradê seguem o raio do card por conta própria: no foco e no
  // hover o `index.css` abre o `overflow` do botão (para o brilho do anel
  // aparecer) e o card deixa de recortá-los — os cantos ficavam retos. O
  // degradê é um elemento e não o `::before` do card, que o `index.css` usa
  // para esse brilho (antes, no foco, ele puxava o degradê 4 px para fora).
  art: {
    position: 'absolute',
    inset: 0,
    zIndex: -2,
    width: '100%',
    height: '100%',
    objectFit: 'cover',
    borderRadius: 'inherit',
    '@media (forced-colors: active)': { display: 'none' },
  },
  // No compacto a capa fica à direita: só os cantos da direita são do card.
  compactArt: {
    left: 'auto',
    width: '72%',
    borderTopLeftRadius: 0,
    borderBottomLeftRadius: 0,
  },
  shade: {
    position: 'absolute',
    inset: 0,
    zIndex: -1,
    borderRadius: 'inherit',
    pointerEvents: 'none',
    backgroundImage:
      'linear-gradient(180deg, rgb(12 14 20 / 28%) 0%, transparent 28%, rgb(12 14 20 / 80%) 62%, rgb(12 14 20 / 96%) 100%)',
    '@media (forced-colors: active)': { display: 'none' },
  },
  compactShade: {
    backgroundImage:
      'linear-gradient(90deg, #0c0e14 8%, rgb(12 14 20 / 90%) 52%, rgb(12 14 20 / 35%) 100%), linear-gradient(0deg, rgb(12 14 20 / 70%), transparent 80%)',
  },
  topBadges: {
    position: 'absolute',
    top: 'clamp(10px, 1.1vw, 16px)',
    left: 'clamp(12px, 1.4vw, 20px)',
    right: 'clamp(12px, 1.4vw, 20px)',
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '8px',
    pointerEvents: 'none',
  },
  kickerPill: {
    display: 'inline-flex',
    alignItems: 'center',
    padding: '2px 10px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'rgb(12 14 20 / 82%)',
    boxShadow: 'inset 0 0 0 1px rgb(255 255 255 / 16%)',
    fontSize: tokens.fontSizeBase200,
    lineHeight: tokens.lineHeightBase200,
    fontWeight: tokens.fontWeightSemibold,
    color: '#f2f4f8',
    maxWidth: '70%',
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  livePill: {
    display: 'inline-flex',
    alignItems: 'center',
    padding: '2px 10px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: tokens.colorPaletteRedBackground3,
    color: tokens.colorNeutralForegroundOnBrand,
    fontSize: tokens.fontSizeBase200,
    lineHeight: tokens.lineHeightBase200,
    fontWeight: tokens.fontWeightSemibold,
    letterSpacing: '0.03em',
    flexShrink: 0,
  },
  datePill: {
    display: 'inline-flex',
    alignItems: 'center',
    padding: '2px 10px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'rgb(12 14 20 / 86%)',
    boxShadow: 'inset 0 0 0 1px rgb(255 255 255 / 18%)',
    color: '#e5e9f0',
    fontSize: tokens.fontSizeBase200,
    lineHeight: tokens.lineHeightBase200,
    fontWeight: tokens.fontWeightSemibold,
    flexShrink: 0,
  },
  text: {
    display: 'grid',
    gap: '4px',
    padding: 'clamp(12px, 1.4vw, 20px)',
    paddingTop: '40px',
    overflowWrap: 'anywhere',
  },
  title: {
    margin: 0,
    fontSize: tokens.fontSizeBase500,
    lineHeight: tokens.lineHeightBase500,
    fontWeight: tokens.fontWeightSemibold,
    display: '-webkit-box',
    WebkitLineClamp: 2,
    WebkitBoxOrient: 'vertical',
    overflow: 'hidden',
  },
  description: {
    margin: 0,
    fontSize: tokens.fontSizeBase300,
    lineHeight: tokens.lineHeightBase300,
    color: '#e0e0e0',
    display: '-webkit-box',
    WebkitLineClamp: 2,
    WebkitBoxOrient: 'vertical',
    overflow: 'hidden',
    '@media (forced-colors: active)': { color: 'CanvasText' },
  },
})

type HighlightCardItem = {
  id: string
  kicker?: string
  statusBadge?: { label: string; live: boolean }
  title: string
  description?: string
  imageUrl: string
  fallbackImageUrl: string
  ariaLabel: string
  onActivate: () => void
}

function formatEventSchedule(
  startsAt: string | null | undefined,
  lang: string,
  liveLabel: string,
): { label: string; live: boolean } | undefined {
  if (!startsAt) return undefined
  const ms = Date.parse(startsAt)
  if (!Number.isFinite(ms)) return undefined
  if (ms <= Date.now()) {
    return { label: liveLabel, live: true }
  }
  try {
    const formatted = new Intl.DateTimeFormat(lang, {
      day: '2-digit',
      month: 'short',
      hour: '2-digit',
      minute: '2-digit',
    }).format(new Date(ms))
    return { label: formatted, live: false }
  } catch {
    return undefined
  }
}

export function HomeHighlights() {
  const { t, i18n } = useTranslation()
  const navigate = useNavigate()
  const s = useStyles()
  const browse = useBrowseStyles()
  const uiLang = i18n.resolvedLanguage ?? i18n.language

  const alvaHome = useAlvanistaHome(uiLang)
  const radarFeed = useCreatorRadarFeed()
  const [brokenImages, setBrokenImages] = useState<Record<string, boolean>>({})

  const radarItems = radarFeed.data?.items ?? []

  // Card de artigos: a capa do último artigo publicado (pedido do dono do
  // projeto, 2026-12-20). Mesma consulta e mesma chave da 1ª página de
  // Artigos (`Articles.tsx`), então as duas telas dividem o cache.
  const articlesPage = useQuery({
    queryKey: ['alvanista-articles', 'all', 1, '', uiLang, 0],
    queryFn: () => alvanistaArticlesList({ scope: 'all', page: 1, lang: uiLang }),
    retry: false,
    staleTime: 60_000,
    enabled: alvaHome.data?.enabled !== false,
  })
  // O mais recente pela data de publicação, sem depender da ordem da API
  // (hoje ela já vem do mais novo para o mais antigo).
  const latestArticle = useMemo<AlvanistaArticleDto | undefined>(() => {
    const list = articlesPage.data?.items ?? []
    const at = (a: AlvanistaArticleDto) => Date.parse(a.publishedAt ?? '') || 0
    return list.reduce<AlvanistaArticleDto | undefined>(
      (best, it) => (!best || at(it) > at(best) ? it : best),
      undefined,
    )
  }, [articlesPage.data?.items])

  const items = useMemo<HighlightCardItem[]>(() => {
    // Sem a lista de artigos (offline, erro), cai no destaque editorial.
    const editorial = latestArticle ?? alvaHome.data?.items?.[0]
    const latestVideo = radarItems.find((it) => isVideoKind(it.kind))
    const radarLive = pickLiveSpotlight(radarItems, 1)[0]
    const publicLive = alvaHome.data?.lives?.[0]
    const communityEvent = alvaHome.data?.events?.[0]
    const liveOnAirLabel = t('live.onAir')

    const fallbackArt1 = wallpaperPosterUrl('1')
    const fallbackArt3 = wallpaperPosterUrl('3')
    const fallbackArt2 = wallpaperPosterUrl('2')
    const fallbackArt6 = wallpaperPosterUrl('6')

    const alvanistaCard: HighlightCardItem = editorial
      ? {
          id: 'alvanista',
          kicker:
            editorial.kind === 'review'
              ? t('home.alvanista.reviewKicker')
              : t('home.alvanista.articleKicker'),
          title: editorial.title,
          description: editorial.summary || t('home.highlights.alvanista'),
          imageUrl: editorial.imageUrl || fallbackArt1,
          fallbackImageUrl: fallbackArt1,
          ariaLabel: `${t('home.highlights.alvanista')}: ${editorial.title}`,
          // Leva para a página Artigos do ReEmu, com todos os artigos (pedido
          // do dono do projeto, 2026-12-20).
          onActivate: () => {
            navigate('/artigos')
          },
        }
      : {
          id: 'alvanista',
          title: t('home.highlights.alvanista'),
          description: t('home.highlights.alvanistaPreview'),
          imageUrl: fallbackArt1,
          fallbackImageUrl: fallbackArt1,
          ariaLabel: `${t('home.highlights.alvanista')}: ${t('home.highlights.alvanistaPreview')}`,
          onActivate: () => {
            navigate('/artigos')
          },
        }

    const videoCreatorLabel = latestVideo
      ? latestVideo.publisher.handle
        ? `@${latestVideo.publisher.handle}`
        : latestVideo.community.name || latestVideo.community.slug
      : ''

    const videosCard: HighlightCardItem = latestVideo
      ? {
          id: 'videos',
          kicker: t('home.highlights.videos'),
          title: latestVideo.title,
          description: videoCreatorLabel,
          imageUrl: radarItemArtwork(latestVideo) || fallbackArt3,
          fallbackImageUrl: fallbackArt3,
          ariaLabel: `${t('home.highlights.videos')}: ${latestVideo.title}`,
          onActivate: () => {
            navigate(`/radar?scope=video&focus=${encodeURIComponent(latestVideo.id)}`)
          },
        }
      : {
          id: 'videos',
          title: t('home.highlights.videos'),
          description: t('home.highlights.videosPreview'),
          imageUrl: fallbackArt3,
          fallbackImageUrl: fallbackArt3,
          ariaLabel: `${t('home.highlights.videos')}: ${t('home.highlights.videosPreview')}`,
          onActivate: () => {
            navigate('/radar?scope=video')
          },
        }

    const streamsCard: HighlightCardItem = radarLive
      ? {
          id: 'streams',
          kicker: t('home.highlights.streams'),
          statusBadge: { label: liveOnAirLabel, live: true },
          title: radarLive.title,
          description:
            radarLive.community.name ||
            (radarLive.publisher.handle ? `@${radarLive.publisher.handle}` : ''),
          imageUrl: radarItemArtwork(radarLive) || fallbackArt2,
          fallbackImageUrl: fallbackArt2,
          ariaLabel: `${t('home.highlights.streams')} (${liveOnAirLabel}): ${radarLive.title}`,
          onActivate: () => {
            navigate(`/radar?scope=live_stream&focus=${encodeURIComponent(radarLive.id)}`)
          },
        }
      : publicLive
        ? {
            id: 'streams',
            kicker: t('home.highlights.streams'),
            statusBadge: { label: liveOnAirLabel, live: true },
            title: publicLive.title,
            description: publicLive.summary || t('home.highlights.streamsWatchOnAlvanista'),
            imageUrl: publicLive.imageUrl || fallbackArt2,
            fallbackImageUrl: fallbackArt2,
            ariaLabel: `${t('home.highlights.streams')} (${liveOnAirLabel}): ${publicLive.title}`,
            onActivate: () => {
              void alvanistaOpenHomeItem(publicLive.id).catch(() => {})
            },
          }
        : {
            id: 'streams',
            title: t('home.highlights.streams'),
            description: t('home.highlights.streamsPreview'),
            imageUrl: fallbackArt2,
            fallbackImageUrl: fallbackArt2,
            ariaLabel: `${t('home.highlights.streams')}: ${t('home.highlights.streamsPreview')}`,
            onActivate: () => {
              navigate('/radar?scope=live_stream')
            },
          }

    const eventBadge = communityEvent
      ? formatEventSchedule(communityEvent.startsAt, uiLang, liveOnAirLabel)
      : undefined

    const communityCard: HighlightCardItem = communityEvent
      ? {
          id: 'community',
          kicker: t('home.highlights.community'),
          statusBadge: eventBadge,
          title: communityEvent.title,
          description: communityEvent.summary || t('home.highlights.communityPreview'),
          imageUrl: communityEvent.imageUrl || fallbackArt6,
          fallbackImageUrl: fallbackArt6,
          ariaLabel: `${t('home.highlights.community')}: ${communityEvent.title}`,
          onActivate: () => {
            void alvanistaOpenHomeItem(communityEvent.id).catch(() => {})
          },
        }
      : {
          id: 'community',
          title: t('home.highlights.community'),
          description: t('home.highlights.communityPreview'),
          imageUrl: fallbackArt6,
          fallbackImageUrl: fallbackArt6,
          ariaLabel: `${t('home.highlights.community')}: ${t('home.highlights.communityPreview')}`,
          onActivate: () => {
            void alvanistaOpenHomeSection('coop').catch(() => {})
          },
        }

    return [alvanistaCard, videosCard, streamsCard, communityCard]
  }, [alvaHome.data, latestArticle, navigate, radarItems, t, uiLang])

  if (alvaHome.data && !alvaHome.data.enabled) {
    return null
  }

  const sectionTitle = t('home.highlights.title')

  return (
    <section className={browse.section} aria-label={sectionTitle}>
      <SectionHeader title={sectionTitle} onSeeAll={() => navigate('/artigos')} />
      <div className={s.grid} data-nav-group>
        {items.map((item, index) => {
          const compact = index >= 2
          const resolvedSrc = brokenImages[item.imageUrl] ? item.fallbackImageUrl : item.imageUrl
          return (
            <button
              key={item.id}
              type="button"
              data-testid={`home-highlight-${item.id}`}
              aria-label={item.ariaLabel}
              onClick={item.onActivate}
              className={mergeClasses(s.card, compact && s.compact)}
            >
              <img
                alt=""
                className={mergeClasses(s.art, compact && s.compactArt)}
                src={resolvedSrc}
                loading="lazy"
                onError={() => {
                  if (resolvedSrc !== item.fallbackImageUrl) {
                    setBrokenImages((prev) => ({ ...prev, [item.imageUrl]: true }))
                  }
                }}
              />
              <span className={mergeClasses(s.shade, compact && s.compactShade)} aria-hidden />
              {(item.kicker || item.statusBadge) && (
                <div className={s.topBadges}>
                  {item.kicker ? <span className={s.kickerPill}>{item.kicker}</span> : <span />}
                  {item.statusBadge && (
                    <span className={item.statusBadge.live ? s.livePill : s.datePill}>
                      {item.statusBadge.label}
                    </span>
                  )}
                </div>
              )}
              <div className={s.text}>
                <h3 className={s.title}>{item.title}</h3>
                {item.description && <p className={s.description}>{item.description}</p>}
              </div>
            </button>
          )
        })}
      </div>
    </section>
  )
}

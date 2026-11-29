import {
  Body1,
  Button,
  Caption1,
  Menu,
  MenuItemRadio,
  MenuList,
  MenuPopover,
  MenuTrigger,
  SearchBox,
  Spinner,
  Title2,
  Title3,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowClockwiseRegular,
  CheckmarkCircleRegular,
  CheckmarkRegular,
  ChevronDownRegular,
  ChevronLeftRegular,
  ChevronRightRegular,
  FilterRegular,
  HeadphonesRegular,
  LiveRegular,
  PauseFilled,
  PlayFilled,
  SparkleRegular,
  VideoRegular,
} from '@fluentui/react-icons'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { CreatorVideoDialog } from '../components/CreatorVideoDialog'
import { EmptyState } from '../components/EmptyState'
import { FullscreenDialog } from '../components/FullscreenDialog'
import { useAlvanistaConnect } from '../hooks/useAlvanistaConnect'
import {
  RADAR_FEED_KEY,
  useAlvanistaCachedStatus,
  useCreatorRadarFeed,
} from '../hooks/useCreatorRadar'
import {
  filterRadarItems,
  formatMediaDuration,
  isLiveKind,
  isPodcastKind,
  pickLiveSpotlight,
  summarizeRadarFeed,
  type RadarScope,
} from '../lib/creatorRadarCatalog'
import { navigateBack } from '../lib/focusNav'
import {
  alvanistaRadarCommunityEpisodes,
  alvanistaRadarMarkSeen,
  alvanistaRadarResolveMedia,
  alvanistaRadarTrackEvents,
  type RadarEpisode,
  type RadarItem,
} from '../lib/tauri'
import {
  resolveEffectiveResumeS,
  usePodcastPlayerStore,
} from '../stores/usePodcastPlayerStore'
import { useConsoleHubStyles } from '../styles/consoleHub'

const PAGE_SIZE = 36
const EMPTY_RADAR_ITEMS: RadarItem[] = []

const useLocalStyles = makeStyles({
  thumbWrap: {
    position: 'relative',
    width: '64px',
    height: '64px',
    borderRadius: tokens.borderRadiusMedium,
    overflow: 'hidden',
    backgroundColor: 'var(--reemuSurface2)',
    flexShrink: 0,
    display: 'grid',
    placeItems: 'center',
    color: 'var(--reemuBrandAccent)',
    fontSize: '24px',
  },
  thumbImg: {
    width: '100%',
    height: '100%',
    objectFit: 'cover',
    display: 'block',
  },
  cardBody: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    minWidth: 0,
    flexGrow: 1,
  },
  cardTitle: {
    fontWeight: tokens.fontWeightSemibold,
    display: '-webkit-box',
    WebkitLineClamp: 2,
    WebkitBoxOrient: 'vertical',
    overflow: 'hidden',
  },
  cardSub: {
    color: tokens.colorNeutralForeground2,
    whiteSpace: 'nowrap',
    overflow: 'hidden',
    textOverflow: 'ellipsis',
  },
  badgeRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: '6px',
    marginTop: '2px',
  },
  liveBadge: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '4px',
    padding: '2px 8px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: tokens.colorPaletteRedBackground3,
    color: tokens.colorNeutralForegroundOnBrand,
    fontSize: '11px',
    fontWeight: tokens.fontWeightSemibold,
  },
  unseenDot: {
    width: '8px',
    height: '8px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuBrandAccent)',
    flexShrink: 0,
  },
  activeCard: {
    boxShadow: 'inset 0 0 0 2px var(--reemuBrandAccent)',
  },
  catalogRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: '8px',
  },
  episodesList: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
  },
  centerLoading: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    padding: tokens.spacingVerticalXXL,
  },
})

function CommunityEpisodesDialog({
  community,
  onClose,
}: {
  community: { id: string; slug: string; name: string } | null
  onClose: () => void
}) {
  const { t } = useTranslation()
  const c = useConsoleHubStyles()
  const l = useLocalStyles()
  const [page, setPage] = useState(1)
  const playTrack = usePodcastPlayerStore((st) => st.playTrack)
  const togglePlay = usePodcastPlayerStore((st) => st.togglePlay)
  const updateTrackPostId = usePodcastPlayerStore((st) => st.updateTrackPostId)
  const currentTrack = usePodcastPlayerStore((st) => st.track)
  const playing = usePodcastPlayerStore((st) => st.playing)

  const query = useQuery({
    queryKey: ['alvanista-radar', 'episodes', community?.id ?? '', page],
    queryFn: () => alvanistaRadarCommunityEpisodes(community!.id, page),
    enabled: Boolean(community?.id),
    retry: false,
  })

  if (!community) return null

  const data = query.data
  const totalPages = data && data.pageSize > 0 ? Math.max(1, Math.ceil(data.total / data.pageSize)) : 1

  const handleEpisodePress = (ep: RadarEpisode) => {
    const audioUrl = ep.audioR2Url || ep.audioUrl
    if (!audioUrl) return
    const trackId = ep.postId || ep.id
    if (currentTrack && currentTrack.id === trackId) {
      togglePlay()
      return
    }
    const resumeS = resolveEffectiveResumeS(
      trackId,
      ep.postId,
      ep.resumePositionS,
      ep.completed,
      ep.durationSeconds,
    )
    playTrack({
      id: trackId,
      postId: ep.postId,
      title: ep.title,
      communityId: community.id,
      communityName: community.name,
      communitySlug: community.slug,
      publisherHandle: data?.podcast?.author ?? '',
      audioUrl,
      artworkUrl: ep.imageUrl ?? data?.podcast?.imageUrl ?? null,
      postUrl: null,
      durationS: ep.durationSeconds,
      initialResumeS: resumeS,
    })

    if (!ep.postId) {
      void alvanistaRadarResolveMedia('podcast_episode', community.id, ep.id)
        .then((resolvedPostId) => {
          updateTrackPostId(trackId, resolvedPostId)
        })
        .catch(() => {})
    }
  }

  return (
    <FullscreenDialog
      open
      onClose={onClose}
      title={t('creatorRadar.episodesDialogTitle', { community: community.name })}
    >
      {query.isLoading ? (
        <div className={l.centerLoading}>
          <Spinner label={t('creatorRadar.loadingEpisodes')} />
        </div>
      ) : query.isError || !data ? (
        <EmptyState
          icon={<HeadphonesRegular />}
          title={t('creatorRadar.episodesUnavailableTitle')}
        >
          {t('creatorRadar.episodesUnavailableDesc')}
        </EmptyState>
      ) : data.items.length === 0 ? (
        <EmptyState
          icon={<HeadphonesRegular />}
          title={t('creatorRadar.episodesEmptyTitle')}
        >
          {t('creatorRadar.episodesEmptyDesc')}
        </EmptyState>
      ) : (
        <div className={c.section}>
          <div className={l.episodesList}>
            {data.items.map((ep) => {
              const trackId = ep.postId || ep.id
              const isCurrent = currentTrack?.id === trackId
              const effResume = resolveEffectiveResumeS(
                trackId,
                ep.postId,
                ep.resumePositionS,
                ep.completed,
                ep.durationSeconds,
              )
              return (
                <button
                  key={ep.id}
                  type="button"
                  className={mergeClasses(c.interactiveCard, isCurrent && l.activeCard)}
                  onClick={() => handleEpisodePress(ep)}
                >
                  <span className={l.thumbWrap} aria-hidden>
                    {ep.imageUrl || data.podcast?.imageUrl ? (
                      <img
                        src={ep.imageUrl ?? data.podcast?.imageUrl ?? ''}
                        alt=""
                        className={l.thumbImg}
                        draggable={false}
                      />
                    ) : isCurrent && playing ? (
                      <PauseFilled />
                    ) : (
                      <PlayFilled />
                    )}
                  </span>
                  <span className={l.cardBody}>
                    <Body1 className={l.cardTitle}>{ep.title}</Body1>
                    <div className={l.badgeRow}>
                      {isCurrent ? (
                        <span className={c.surfacePill}>
                          {playing ? <PauseFilled /> : <PlayFilled />}
                          {playing ? t('creatorRadar.playingNow') : t('creatorRadar.pausedBadge')}
                        </span>
                      ) : effResume > 0 ? (
                        <span className={c.surfacePill}>
                          <PlayFilled />
                          {t('creatorRadar.resumeFrom', {
                            time: formatMediaDuration(effResume),
                          })}
                        </span>
                      ) : ep.completed ? (
                        <span className={c.surfacePill}>
                          <CheckmarkCircleRegular />
                          {t('creatorRadar.completedBadge')}
                        </span>
                      ) : (
                        <span className={c.surfacePill}>
                          <HeadphonesRegular />
                          {t('creatorRadar.listenAction')}
                        </span>
                      )}
                      {ep.durationSeconds > 0 && (
                        <Caption1 className={l.cardSub}>
                          {formatMediaDuration(ep.durationSeconds)}
                        </Caption1>
                      )}
                    </div>
                  </span>
                  <span className={c.cardTrailing} aria-hidden>
                    {isCurrent && playing ? <PauseFilled /> : <PlayFilled />}
                  </span>
                </button>
              )
            })}
          </div>

          {totalPages > 1 && (
            <div className={c.paginationRow}>
              <Button
                appearance="secondary"
                disabled={page <= 1}
                onClick={() => setPage((p) => Math.max(1, p - 1))}
              >
                {t('creatorRadar.prevPage')}
              </Button>
              <Caption1>
                {t('creatorRadar.pageIndicator', { page, total: totalPages })}
              </Caption1>
              <Button
                appearance="secondary"
                disabled={page >= totalPages}
                onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
              >
                {t('creatorRadar.nextPage')}
              </Button>
            </div>
          )}
        </div>
      )}
    </FullscreenDialog>
  )
}

export function CreatorRadar() {
  const { t } = useTranslation()
  const c = useConsoleHubStyles()
  const l = useLocalStyles()
  const navigate = useNavigate()
  const qc = useQueryClient()
  const [searchParams, setSearchParams] = useSearchParams()

  const alva = useAlvanistaCachedStatus()
  const connected = Boolean(alva.data?.connected && !alva.data?.ended)
  const hasScope = Boolean(connected && alva.data?.scopes?.includes('roster'))
  const { connect, connecting } = useAlvanistaConnect({ scopes: ['roster'] })

  const feedQuery = useCreatorRadarFeed(hasScope)
  const items = feedQuery.data?.items ?? EMPTY_RADAR_ITEMS

  const [query, setQuery] = useState('')
  const [scope, setScope] = useState<RadarScope>('all')
  const [onlyUnseen, setOnlyUnseen] = useState(false)
  const [communityId, setCommunityId] = useState('all')
  const [page, setPage] = useState(1)
  const [activeVideo, setActiveVideo] = useState<RadarItem | null>(null)
  const [episodesCommunity, setEpisodesCommunity] = useState<{
    id: string
    slug: string
    name: string
  } | null>(null)

  const playTrack = usePodcastPlayerStore((st) => st.playTrack)
  const togglePlay = usePodcastPlayerStore((st) => st.togglePlay)
  const currentTrack = usePodcastPlayerStore((st) => st.track)
  const playing = usePodcastPlayerStore((st) => st.playing)

  const summary = useMemo(() => summarizeRadarFeed(items), [items])
  const liveSpotlight = useMemo(() => pickLiveSpotlight(items, 4), [items])
  const filtered = useMemo(
    () =>
      filterRadarItems(items, {
        query,
        scope,
        communityId,
        onlyUnseen,
      }),
    [communityId, items, onlyUnseen, query, scope],
  )

  const totalPages = Math.max(1, Math.ceil(filtered.length / PAGE_SIZE))
  const safePage = Math.min(page, totalPages)
  const pageItems = useMemo(
    () => filtered.slice((safePage - 1) * PAGE_SIZE, safePage * PAGE_SIZE),
    [filtered, safePage],
  )

  const podcastCommunities = useMemo(() => {
    const map = new Map<string, { id: string; slug: string; name: string }>()
    for (const it of items) {
      if (isPodcastKind(it.kind) && it.community.id) {
        map.set(it.community.id, {
          id: it.community.id,
          slug: it.community.slug,
          name: it.community.name || it.community.slug,
        })
      }
    }
    return Array.from(map.values())
  }, [items])

  const openRadarItem = useCallback(
    (item: RadarItem, idx = 0) => {
      if (isPodcastKind(item.kind)) {
        if (!item.media.audioUrl) return
        if (currentTrack?.id === item.id) {
          togglePlay()
          return
        }
        const durS = item.media.durationS ?? 0
        const resumeS = resolveEffectiveResumeS(
          item.id,
          item.id,
          item.media.resumePositionS,
          item.media.completed,
          durS,
        )
        playTrack({
          id: item.id,
          postId: item.id,
          title: item.title,
          communityId: item.community.id,
          communityName: item.community.name || item.community.slug,
          communitySlug: item.community.slug,
          publisherHandle: item.publisher.handle,
          audioUrl: item.media.audioUrl,
          artworkUrl: item.media.artworkUrl ?? item.publisher.avatarUrl ?? null,
          postUrl: item.media.postUrl ?? null,
          durationS: durS,
          initialResumeS: resumeS,
        })
        return
      }

      void alvanistaRadarTrackEvents([
        {
          kind: 'roster_item_click',
          itemId: item.id,
          itemType: item.kind,
          communityId: item.community.id || null,
          position: idx,
          pct: 0,
          msPlayed: 0,
        },
      ]).catch(() => {})
      setActiveVideo(item)
    },
    [currentTrack?.id, playTrack, togglePlay],
  )

  // Registra impressao do Radar quando carrega
  useEffect(() => {
    if (!items.length) return
    void alvanistaRadarTrackEvents([
      {
        kind: 'roster_impression',
        itemId: null,
        itemType: null,
        communityId: null,
        position: items.length,
        pct: 0,
        msPlayed: 0,
      },
    ]).catch(() => {})
  }, [items.length])

  // Abre automaticamente um item vindo de notificacao (`?focus=<id>`)
  const focusId = searchParams.get('focus')
  useEffect(() => {
    if (!focusId || !items.length) return
    const target = items.find((it) => it.id === focusId)
    const next = new URLSearchParams(searchParams)
    next.delete('focus')
    setSearchParams(next, { replace: true })
    if (target) {
      queueMicrotask(() => openRadarItem(target, 0))
    }
  }, [focusId, items, openRadarItem, searchParams, setSearchParams])

  const handleMarkAllSeen = () => {
    void alvanistaRadarMarkSeen(feedQuery.data?.generatedAt ?? null)
      .then(() => {
        void qc.invalidateQueries({ queryKey: RADAR_FEED_KEY })
      })
      .catch(() => {})
  }

  const needsConsentFromApi = feedQuery.isError && String(feedQuery.error) === 'needs_consent'

  if (!connected) {
    return (
      <div className={c.page}>
        <div className={c.topRow}>
          <Button
            appearance="secondary"
            className={c.solidBtn}
            icon={<ChevronLeftRegular />}
            onClick={() => navigateBack(navigate)}
          >
            {t('hints.back')}
          </Button>
        </div>
        <div className={c.empty}>
          <EmptyState
            icon={<LiveRegular />}
            title={t('creatorRadar.notConnectedTitle')}
            action={
              <Button appearance="primary" disabled={connecting} onClick={connect}>
                {connecting ? t('creatorRadar.connecting') : t('creatorRadar.connectAction')}
              </Button>
            }
          >
            {t('creatorRadar.notConnectedDesc')}
          </EmptyState>
        </div>
      </div>
    )
  }

  if (!hasScope || needsConsentFromApi) {
    return (
      <div className={c.page}>
        <div className={c.topRow}>
          <Button
            appearance="secondary"
            className={c.solidBtn}
            icon={<ChevronLeftRegular />}
            onClick={() => navigateBack(navigate)}
          >
            {t('hints.back')}
          </Button>
        </div>
        <div className={c.empty}>
          <EmptyState
            icon={<LiveRegular />}
            title={t('creatorRadar.consentTitle')}
            action={
              <Button appearance="primary" disabled={connecting} onClick={connect}>
                {connecting ? t('creatorRadar.connecting') : t('creatorRadar.authorizeAction')}
              </Button>
            }
          >
            {t('creatorRadar.consentDesc')}
          </EmptyState>
        </div>
      </div>
    )
  }

  const selectedCommunityLabel =
    communityId === 'all'
      ? t('creatorRadar.allCommunities')
      : summary.communities.find((cm) => cm.id === communityId)?.name ??
        t('creatorRadar.allCommunities')

  const showSpotlight =
    liveSpotlight.length > 0 &&
    scope === 'all' &&
    !onlyUnseen &&
    communityId === 'all' &&
    query.trim().length === 0

  return (
    <div className={c.page}>
      <div className={c.topRow}>
        <Button
          appearance="secondary"
          className={c.solidBtn}
          icon={<ChevronLeftRegular />}
          onClick={() => navigateBack(navigate)}
        >
          {t('hints.back')}
        </Button>

        <div className={c.topActions}>
          {summary.unseenCount > 0 && (
            <Button
              appearance="secondary"
              className={c.solidBtn}
              icon={<CheckmarkRegular />}
              onClick={handleMarkAllSeen}
            >
              {t('creatorRadar.markAllSeen')}
            </Button>
          )}
          <Button
            appearance="secondary"
            className={c.solidBtn}
            icon={<ArrowClockwiseRegular />}
            disabled={feedQuery.isFetching}
            onClick={() => void feedQuery.refetch()}
          >
            {t('creatorRadar.refresh')}
          </Button>
        </div>
      </div>

      <section className={c.heroCard} aria-label={t('creatorRadar.title')}>
        <div className={c.heroHeader}>
          <div className={c.heroIdentity}>
            <span className={c.heroIconBadge} aria-hidden>
              <LiveRegular />
            </span>
            <div className={c.heroMeta}>
              <div className={c.heroTitleLine}>
                <Title2 as="h1">{t('creatorRadar.title')}</Title2>
                {feedQuery.data?.offline && (
                  <span className={c.heroPill}>{t('creatorRadar.offlineBadge')}</span>
                )}
              </div>
              <Body1>{t('creatorRadar.subtitle')}</Body1>
            </div>
          </div>

          {currentTrack && (
            <div className={c.heroActions}>
              <span className={c.heroPill}>
                <HeadphonesRegular />
                {playing ? t('creatorRadar.playingNow') : t('creatorRadar.pausedBadge')}:{' '}
                {currentTrack.title}
              </span>
            </div>
          )}
        </div>

        <div className={c.statsGrid}>
          <div className={c.statItem}>
            <span className={c.statValueRow}>
              <LiveRegular className={c.statAccentIcon} aria-hidden />
              {summary.liveCount}
            </span>
            <Caption1 className={c.statLabel}>{t('creatorRadar.statLives')}</Caption1>
          </div>
          <div className={c.statItem}>
            <span className={c.statValueRow}>
              <HeadphonesRegular className={c.statAccentIcon} aria-hidden />
              {summary.podcastCount}
            </span>
            <Caption1 className={c.statLabel}>{t('creatorRadar.statPodcasts')}</Caption1>
          </div>
          <div className={c.statItem}>
            <span className={c.statValueRow}>
              <VideoRegular className={c.statAccentIcon} aria-hidden />
              {summary.videoCount}
            </span>
            <Caption1 className={c.statLabel}>{t('creatorRadar.statVideos')}</Caption1>
          </div>
          <div className={c.statItem}>
            <span className={c.statValueRow}>
              <SparkleRegular className={c.statAccentIcon} aria-hidden />
              {summary.unseenCount}
            </span>
            <Caption1 className={c.statLabel}>{t('creatorRadar.statUnseen')}</Caption1>
          </div>
        </div>

        {podcastCommunities.length > 0 && (
          <div className={l.catalogRow}>
            <Caption1>{t('creatorRadar.communityCatalogsLabel')}</Caption1>
            {podcastCommunities.map((cm) => (
              <Button
                key={cm.id}
                size="small"
                appearance="secondary"
                icon={<HeadphonesRegular />}
                onClick={() => setEpisodesCommunity(cm)}
              >
                {cm.name}
              </Button>
            ))}
          </div>
        )}
      </section>

      {showSpotlight && (
        <section className={c.section} aria-label={t('creatorRadar.liveSpotlightTitle')}>
          <Title3 as="h2">{t('creatorRadar.liveSpotlightTitle')}</Title3>
          <div className={c.spotlightGrid}>
            {liveSpotlight.map((item, idx) => {
              const thumb =
                item.media.thumbnailUrl ?? item.media.artworkUrl ?? item.publisher.avatarUrl
              return (
                <button
                  key={`spot-${item.id}`}
                  type="button"
                  className={c.interactiveCard}
                  onClick={() => openRadarItem(item, idx)}
                >
                  <span className={l.thumbWrap} aria-hidden>
                    {thumb ? (
                      <img src={thumb} alt="" className={l.thumbImg} draggable={false} />
                    ) : (
                      <LiveRegular />
                    )}
                  </span>
                  <span className={l.cardBody}>
                    <Body1 className={l.cardTitle}>{item.title}</Body1>
                    <Caption1 className={l.cardSub}>
                      {item.community.name}
                      {item.publisher.handle ? ` · @${item.publisher.handle}` : ''}
                    </Caption1>
                    <span className={l.badgeRow}>
                      <span className={l.liveBadge}>{t('creatorRadar.liveNowBadge')}</span>
                      {item.media.platform && (
                        <span className={c.surfacePill}>{item.media.platform}</span>
                      )}
                    </span>
                  </span>
                  <span className={c.cardTrailing} aria-hidden>
                    <ChevronRightRegular />
                  </span>
                </button>
              )
            })}
          </div>
        </section>
      )}

      <div className={c.toolbar} role="search">
        <SearchBox
          data-local-search=""
          className={mergeClasses('reemu-no-ring', c.searchBox)}
          appearance="filled-darker"
          value={query}
          placeholder={t('creatorRadar.searchPlaceholder')}
          aria-label={t('creatorRadar.searchPlaceholder')}
          onChange={(_, d) => {
            setQuery(d.value)
            setPage(1)
          }}
        />

        <div className={c.scopeGroup} role="group" aria-label={t('creatorRadar.filterGroupLabel')}>
          {(
            [
              ['all', t('creatorRadar.scopeAll')],
              ['live_stream', t('creatorRadar.scopeLives')],
              ['podcast_episode', t('creatorRadar.scopePodcasts')],
              ['video', t('creatorRadar.scopeVideos')],
            ] as const
          ).map(([key, label]) => (
            <Button
              key={key}
              size="small"
              appearance={scope === key ? 'primary' : 'secondary'}
              onClick={() => {
                setScope(key)
                setPage(1)
              }}
            >
              {label}
            </Button>
          ))}
          <Button
            size="small"
            appearance={onlyUnseen ? 'primary' : 'secondary'}
            onClick={() => {
              setOnlyUnseen((v) => !v)
              setPage(1)
            }}
          >
            {t('creatorRadar.scopeUnseen')}
          </Button>
        </div>

        {summary.communities.length > 1 && (
          <Menu
            checkedValues={{ community: [communityId] }}
            onCheckedValueChange={(_, data) => {
              const next = data.checkedItems[0] ?? 'all'
              setCommunityId(next)
              setPage(1)
            }}
          >
            <MenuTrigger disableButtonEnhancement>
              <Button
                size="small"
                appearance="secondary"
                icon={<FilterRegular />}
                iconPosition="before"
              >
                {selectedCommunityLabel}
                <ChevronDownRegular style={{ marginLeft: 6 }} />
              </Button>
            </MenuTrigger>
            <MenuPopover className={c.menuPopover}>
              <MenuList className={c.radioMenuList}>
                <MenuItemRadio name="community" value="all">
                  {t('creatorRadar.allCommunities')}
                </MenuItemRadio>
                {summary.communities.map((cm) => (
                  <MenuItemRadio key={cm.id} name="community" value={cm.id}>
                    {`${cm.name} (${cm.count})`}
                  </MenuItemRadio>
                ))}
              </MenuList>
            </MenuPopover>
          </Menu>
        )}
      </div>

      {feedQuery.isLoading ? (
        <div className={l.centerLoading}>
          <Spinner label={t('creatorRadar.loadingFeed')} />
        </div>
      ) : feedQuery.isError ? (
        <div className={c.empty}>
          <EmptyState
            icon={<LiveRegular />}
            title={t('creatorRadar.errorTitle')}
            action={
              <Button appearance="primary" onClick={() => void feedQuery.refetch()}>
                {t('creatorRadar.retry')}
              </Button>
            }
          >
            {t('creatorRadar.errorDesc')}
          </EmptyState>
        </div>
      ) : items.length === 0 ? (
        <div className={c.empty}>
          <EmptyState
            icon={<LiveRegular />}
            title={t('creatorRadar.emptyFeedTitle')}
          >
            {t('creatorRadar.emptyFeedDesc')}
          </EmptyState>
        </div>
      ) : filtered.length === 0 ? (
        <div className={c.empty}>
          <EmptyState
            icon={<FilterRegular />}
            title={t('creatorRadar.noMatchesTitle')}
            action={
              <Button
                appearance="secondary"
                onClick={() => {
                  setQuery('')
                  setScope('all')
                  setOnlyUnseen(false)
                  setCommunityId('all')
                  setPage(1)
                }}
              >
                {t('creatorRadar.clearFilters')}
              </Button>
            }
          >
            {t('creatorRadar.noMatchesDesc')}
          </EmptyState>
        </div>
      ) : (
        <section className={c.section} aria-label={t('creatorRadar.feedSectionTitle')}>
          <div className={c.grid}>
            {pageItems.map((item, idx) => {
              const isPodcast = isPodcastKind(item.kind)
              const isLive = isLiveKind(item.kind)
              const isCurrent = isPodcast && currentTrack?.id === item.id
              const thumb =
                item.media.artworkUrl ?? item.media.thumbnailUrl ?? item.publisher.avatarUrl
              const durS = item.media.durationS ?? 0
              const effResume = isPodcast
                ? resolveEffectiveResumeS(
                    item.id,
                    item.id,
                    item.media.resumePositionS,
                    item.media.completed,
                    durS,
                  )
                : 0

              return (
                <button
                  key={item.id}
                  type="button"
                  className={mergeClasses(c.interactiveCard, isCurrent && l.activeCard)}
                  onClick={() => openRadarItem(item, idx)}
                >
                  <span className={l.thumbWrap} aria-hidden>
                    {thumb ? (
                      <img src={thumb} alt="" className={l.thumbImg} draggable={false} />
                    ) : isLive ? (
                      <LiveRegular />
                    ) : isPodcast ? (
                      <HeadphonesRegular />
                    ) : (
                      <VideoRegular />
                    )}
                  </span>

                  <span className={l.cardBody}>
                    <Body1 className={l.cardTitle}>{item.title}</Body1>
                    <Caption1 className={l.cardSub}>
                      {item.community.name}
                      {item.publisher.handle ? ` · @${item.publisher.handle}` : ''}
                    </Caption1>

                    <span className={l.badgeRow}>
                      {item.unseen && <span className={l.unseenDot} title={t('creatorRadar.unseenLabel')} />}
                      {isLive ? (
                        <span className={l.liveBadge}>{t('creatorRadar.liveNowBadge')}</span>
                      ) : isPodcast ? (
                        isCurrent ? (
                          <span className={c.surfacePill}>
                            {playing ? <PauseFilled /> : <PlayFilled />}
                            {playing ? t('creatorRadar.playingNow') : t('creatorRadar.pausedBadge')}
                          </span>
                        ) : effResume > 0 ? (
                          <span className={c.surfacePill}>
                            <PlayFilled />
                            {t('creatorRadar.resumeFrom', {
                              time: formatMediaDuration(effResume),
                            })}
                          </span>
                        ) : item.media.completed ? (
                          <span className={c.surfacePill}>
                            <CheckmarkCircleRegular />
                            {t('creatorRadar.completedBadge')}
                          </span>
                        ) : (
                          <span className={c.surfacePill}>
                            <HeadphonesRegular />
                            {t('creatorRadar.listenAction')}
                          </span>
                        )
                      ) : (
                        <span className={c.surfacePill}>
                          <VideoRegular />
                          {t('creatorRadar.watchAction')}
                        </span>
                      )}

                      {durS > 0 && (
                        <Caption1 className={l.cardSub}>{formatMediaDuration(durS)}</Caption1>
                      )}
                    </span>
                  </span>

                  <span className={c.cardTrailing} aria-hidden>
                    {isPodcast ? (
                      isCurrent && playing ? (
                        <PauseFilled />
                      ) : (
                        <PlayFilled />
                      )
                    ) : (
                      <ChevronRightRegular />
                    )}
                  </span>
                </button>
              )
            })}
          </div>

          {totalPages > 1 && (
            <div className={c.paginationRow}>
              <Button
                appearance="secondary"
                disabled={safePage <= 1}
                onClick={() => setPage((p) => Math.max(1, p - 1))}
              >
                {t('creatorRadar.prevPage')}
              </Button>
              <Caption1>
                {t('creatorRadar.pageIndicator', { page: safePage, total: totalPages })}
              </Caption1>
              <Button
                appearance="secondary"
                disabled={safePage >= totalPages}
                onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
              >
                {t('creatorRadar.nextPage')}
              </Button>
            </div>
          )}
        </section>
      )}

      <CreatorVideoDialog item={activeVideo} onClose={() => setActiveVideo(null)} />
      <CommunityEpisodesDialog
        key={episodesCommunity?.id ?? 'closed'}
        community={episodesCommunity}
        onClose={() => setEpisodesCommunity(null)}
      />
    </div>
  )
}

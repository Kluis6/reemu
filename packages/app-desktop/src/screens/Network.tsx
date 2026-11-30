import {
  Badge,
  Button,
  Caption1,
  Menu,
  MenuButton,
  MenuItemRadio,
  MenuList,
  MenuPopover,
  MenuTrigger,
  SearchBox,
  Switch,
  Text,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowSortRegular,
  ArrowSyncRegular,
  ChevronLeftRegular,
  ChevronRightRegular,
  DismissRegular,
  GamesRegular,
  PeopleRegular,
} from '@fluentui/react-icons'
import { useQuery } from '@tanstack/react-query'
import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router-dom'
import { EmptyState, LoadingState } from '../components/EmptyState'
import { SectionHeader } from '../components/SectionHeader'
import { useAlvanistaConnect } from '../hooks/useAlvanistaConnect'
import { ALVANISTA_CACHED_KEY } from '../hooks/useEffectiveProfile'
import {
  socialErrorCode,
  useAlvanistaFriends,
  useNetworkShowOnline,
} from '../hooks/useSocial'
import {
  computeNetworkSummary,
  curateSpotlightFriends,
  filterAndSortFriends,
  formatFriendActivity,
  type NetworkScopeFilter,
  type NetworkSortMode,
} from '../lib/networkCatalog'
import { alvanistaCachedStatus, type PartnerFriend } from '../lib/tauri'
import { usePodcastPlayerStore } from '../stores/usePodcastPlayerStore'
import { useConsoleHubStyles } from '../styles/consoleHub'
import { usePagePanelStyles } from '../styles/pagePanel'

const PAGE_SIZE = 36
const SPOTLIGHT_LIMIT = 6
const SORT_KEYS: readonly NetworkSortMode[] = ['activity', 'username']

const useStyles = makeStyles({
  panel: { flexDirection: 'column' },
  header: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalM,
    flexShrink: 0,
    maxHeight: '55%',
    overflowY: 'auto',
    boxSizing: 'border-box',
    padding: `${tokens.spacingVerticalL} ${tokens.spacingHorizontalXXL}`,
    backgroundColor: 'var(--reemuSurface1)',
    borderBottom: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  headerRow: {
    display: 'flex',
    flexWrap: 'wrap',
    justifyContent: 'space-between',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
  },
  summary: {
    display: 'flex',
    flexWrap: 'wrap',
    alignItems: 'center',
    gap: `${tokens.spacingVerticalXS} ${tokens.spacingHorizontalM}`,
    color: tokens.colorNeutralForeground2,
  },
  stats: { fontVariantNumeric: 'tabular-nums' },
  filters: { display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: tokens.spacingHorizontalM },
  search: { minWidth: 'min(220px, 100%)' },
  directory: { display: 'flex', flexDirection: 'column', gap: tokens.spacingVerticalXL },
  pane: { minHeight: 0 },
  empty: { minHeight: '100%', paddingBlock: tokens.spacingVerticalXL, boxSizing: 'border-box' },
  contactCard: { backgroundColor: 'var(--reemuSurface2)' },
  avatarWrap: {
    position: 'relative',
    width: '52px',
    height: '52px',
    flexShrink: 0,
  },
  avatarWrapSpotlight: {
    width: '58px',
    height: '58px',
  },
  avatar: {
    width: '100%',
    height: '100%',
    borderRadius: tokens.borderRadiusCircular,
    objectFit: 'cover',
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: `0 0 0 1px ${tokens.colorNeutralStroke2}`,
  },
  avatarOnlineRing: {
    boxShadow: `0 0 0 2px ${tokens.colorPaletteGreenForeground1}`,
  },
  avatarInitial: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    width: '100%',
    height: '100%',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface2)',
    color: 'var(--reemuBrandAccent)',
    fontWeight: tokens.fontWeightSemibold,
    fontSize: '19px',
    boxShadow: `0 0 0 1px ${tokens.colorNeutralStroke2}`,
  },
  onlineDot: {
    position: 'absolute',
    right: '0',
    bottom: '0',
    width: '13px',
    height: '13px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: tokens.colorPaletteGreenForeground1,
    boxShadow: '0 0 0 2px var(--reemuSurface1)',
  },
  cardBody: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    minWidth: 0,
    flexGrow: 1,
  },
  nameLine: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalXS,
    minWidth: 0,
  },
  username: {
    fontSize: '15px',
    lineHeight: '20px',
    fontWeight: tokens.fontWeightSemibold,
    color: tokens.colorNeutralForeground1,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  activityPillIcon: {
    color: 'var(--reemuBrandAccent)',
    fontSize: '14px',
    flexShrink: 0,
  },
  activityText: {
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  dim: {
    color: tokens.colorNeutralForeground2,
  },
})

function GamerCard({
  friend,
  showOnline,
  onSelect,
  spotlight = false,
}: {
  friend: PartnerFriend
  showOnline: boolean
  onSelect: (friend: PartnerFriend) => void
  spotlight?: boolean
}) {
  const { t } = useTranslation()
  const hub = useConsoleHubStyles()
  const s = useStyles()

  const initial = (friend.username.trim()[0] ?? '?').toUpperCase()
  const visibleOnline = showOnline && friend.online
  const activityLine = formatFriendActivity(friend, showOnline)
  const ariaLabel = activityLine
    ? t('network.cardAriaPlaying', { user: friend.username, game: activityLine })
    : visibleOnline
      ? t('network.cardAriaOnline', { user: friend.username })
      : t('network.cardAriaOffline', { user: friend.username })

  return (
    <button
      type="button"
      className={mergeClasses(hub.interactiveCard, s.contactCard)}
      data-testid={spotlight ? `gamer-spotlight-${friend.username}` : `gamer-card-${friend.username}`}
      aria-label={ariaLabel}
      onClick={() => onSelect(friend)}
    >
      <span className={mergeClasses(s.avatarWrap, spotlight && s.avatarWrapSpotlight)}>
        {friend.avatarUrl ? (
          <img
            className={mergeClasses(s.avatar, visibleOnline && s.avatarOnlineRing)}
            src={friend.avatarUrl}
            alt=""
            loading="lazy"
          />
        ) : (
          <span
            className={mergeClasses(s.avatarInitial, visibleOnline && s.avatarOnlineRing)}
            aria-hidden
          >
            {initial}
          </span>
        )}
        {visibleOnline && <span className={s.onlineDot} aria-hidden />}
      </span>

      <span className={s.cardBody}>
        <span className={s.nameLine}>
          <span className={s.username}>{friend.username}</span>
          {visibleOnline && (
            <Badge size="small" appearance="tint" color="success">
              {t('network.onlineBadge')}
            </Badge>
          )}
        </span>

        {activityLine ? (
          <span className={hub.surfacePill}>
            <GamesRegular className={s.activityPillIcon} aria-hidden />
            <span className={s.activityText}>
              {t('network.playingNow', { game: activityLine })}
            </span>
          </span>
        ) : (
          <Caption1 className={s.dim}>@{friend.username}</Caption1>
        )}
      </span>

      <span className={hub.cardTrailing} aria-hidden>
        <ChevronRightRegular />
      </span>
    </button>
  )
}

/** Tela Minha rede (`/rede`): Gamers conectados no Alvanista, somente leitura (D166, D169). */
export function Network() {
  const { t } = useTranslation()
  const panel = usePagePanelStyles()
  const s = useStyles()
  const hasPlayer = usePodcastPlayerStore((st) => st.track !== null)

  return (
    <div className={panel.root} data-testid="network-screen">
      <div className={panel.page}>
        <h1 className={mergeClasses(panel.title, 'reemu-on-wallpaper')}>{t('nav.network')}</h1>
        <div className={mergeClasses(panel.card, panel.accentCard, s.panel)}>
          <NetworkDirectory pane={mergeClasses(panel.pane, s.pane, hasPlayer && panel.paneWithPlayer)} />
        </div>
      </div>
    </div>
  )
}

function NetworkDirectory({ pane }: { pane: string }) {
  const { t } = useTranslation()
  const hub = useConsoleHubStyles()
  const s = useStyles()
  const navigate = useNavigate()
  const openContact = (friend: PartnerFriend) => {
    navigate(`/rede/${encodeURIComponent(friend.id)}`)
  }
  const [showOnline, setShowOnline] = useNetworkShowOnline()
  const [query, setQuery] = useState('')
  const [scope, setScope] = useState<NetworkScopeFilter>('all')
  const [sort, setSort] = useState<NetworkSortMode>('activity')
  const contactsPane = useRef<HTMLDivElement>(null)
  const [pageState, setPageState] = useState<{ filterKey: string; page: number }>({
    filterKey: '',
    page: 1,
  })

  const alva = useQuery({
    queryKey: ALVANISTA_CACHED_KEY,
    queryFn: alvanistaCachedStatus,
    retry: false,
  })

  const connected = Boolean(alva.data?.connected && !alva.data?.ended)
  const hasScope = Boolean(alva.data?.scopes?.includes('friends:read'))

  const { connect, cancel, connecting } = useAlvanistaConnect({
    scopes: ['friends:read'],
  })

  const friends = useAlvanistaFriends(
    connected && hasScope,
    alva.data?.username,
    alva.data?.connected_at,
    showOnline,
  )
  const errCode = friends.isError ? socialErrorCode(friends.error) : null
  const needsConsent = !hasScope || errCode === 'needs_consent'

  const rawList = friends.data
  const effectiveScope: NetworkScopeFilter = showOnline ? scope : 'all'

  const summary = useMemo(
    () => computeNetworkSummary(rawList ?? [], showOnline),
    [rawList, showOnline],
  )
  const spotlight = useMemo(
    () => curateSpotlightFriends(rawList ?? [], showOnline, SPOTLIGHT_LIMIT),
    [rawList, showOnline],
  )
  const filtered = useMemo(
    () =>
      filterAndSortFriends(rawList ?? [], {
        query,
        scope: effectiveScope,
        sort,
        showOnline,
      }),
    [effectiveScope, query, rawList, showOnline, sort],
  )

  const filterKey = `${query.trim().toLowerCase()}|${effectiveScope}|${sort}|${showOnline ? '1' : '0'}`
  const totalPages = Math.max(1, Math.ceil(filtered.length / PAGE_SIZE))
  const currentPage = Math.min(
    pageState.filterKey === filterKey ? pageState.page : 1,
    totalPages,
  )
  const pageItems = filtered.slice((currentPage - 1) * PAGE_SIZE, currentPage * PAGE_SIZE)
  const hasActiveFilter = query.trim().length > 0 || effectiveScope !== 'all'

  useLayoutEffect(() => {
    if (contactsPane.current) contactsPane.current.scrollTop = 0
  }, [filterKey, currentPage])

  const clearFilters = () => {
    setQuery('')
    setScope('all')
    setPageState({ filterKey: '', page: 1 })
  }

  if (alva.isLoading) return <LoadingState />

  if (!connected) {
    return (
      <div className={pane}>
        <EmptyState
          className={s.empty}
          onCard
          size="large"
          art={<PeopleRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
          artAccent
          title={t('nav.network')}
          action={
            <Button appearance="primary" onClick={() => navigate('/settings/perfil')}>
              {t('network.openProfileSettings')}
            </Button>
          }
        >
          {t('network.notConnectedHint')}
        </EmptyState>
      </div>
    )
  }

  if (needsConsent) {
    return (
      <div className={pane}>
        <EmptyState
          className={s.empty}
          onCard
          size="large"
          art={<PeopleRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
          artAccent
          title={t('nav.network')}
          action={
            connecting ? (
              <Button appearance="secondary" onClick={cancel}>
                {t('network.cancelConnect')}
              </Button>
            ) : (
              <Button appearance="primary" onClick={connect}>
                {t('network.connectButton')}
              </Button>
            )
          }
        >
          {connecting ? t('network.connecting') : t('network.consentHint')}
        </EmptyState>
      </div>
    )
  }

  if (friends.isLoading) return <LoadingState />

  if (errCode) {
    return (
      <div className={pane}>
        <EmptyState
          className={s.empty}
          onCard
          size="large"
          art={<PeopleRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
          artAccent
          title={t('nav.network')}
          action={
            <Button appearance="secondary" onClick={() => void friends.refetch()}>
              {t('network.retry')}
            </Button>
          }
        >
          {t('network.offlineHint')}
        </EmptyState>
      </div>
    )
  }

  return (
    <>
      <header className={s.header}>
        <div className={s.headerRow}>
          <div className={s.summary}>
            <Text weight="semibold" className={s.stats}>
              {showOnline
                ? t('network.countWithOnline', { total: summary.total, online: summary.online })
                : t('network.countTotal', { total: summary.total })}
            </Text>
            {showOnline && (
              <Caption1 className={s.stats}>
                {t('network.statPlatforms')} <strong>{summary.platforms}</strong>
              </Caption1>
            )}
          </div>
          <div className={hub.topActions}>
            <Switch
              checked={showOnline}
              onChange={(_, d) => setShowOnline(d.checked)}
              label={t('network.showOnlineToggle')}
            />
            <Button
              appearance="secondary"
              className={hub.solidBtn}
              icon={<ArrowSyncRegular />}
              disabled={friends.isFetching}
              onClick={() => void friends.refetch()}
            >
              {t('network.refresh')}
            </Button>
          </div>
        </div>

        <div className={s.filters}>
          <SearchBox
            className={mergeClasses(hub.searchBox, s.search)}
            appearance="filled-darker"
            data-local-search=""
            value={query}
            placeholder={t('network.searchPlaceholder')}
            aria-label={t('network.searchPlaceholder')}
            onChange={(_, d) => setQuery(d.value)}
          />

          <div className={hub.scopeGroup}>
            <Button
              size="small"
              appearance={effectiveScope === 'all' ? 'primary' : 'secondary'}
              aria-pressed={effectiveScope === 'all'}
              onClick={() => setScope('all')}
            >
              {t('network.scopeAll', { count: summary.total })}
            </Button>
            {showOnline && (
              <>
                <Button
                  size="small"
                  appearance={effectiveScope === 'online' ? 'primary' : 'secondary'}
                  aria-pressed={effectiveScope === 'online'}
                  onClick={() => setScope('online')}
                >
                  {t('network.scopeOnline', { count: summary.online })}
                </Button>
                <Button
                  size="small"
                  appearance={effectiveScope === 'playing' ? 'primary' : 'secondary'}
                  aria-pressed={effectiveScope === 'playing'}
                  onClick={() => setScope('playing')}
                >
                  {t('network.scopePlaying', { count: summary.playing })}
                </Button>
              </>
            )}
          </div>

          <Menu
            checkedValues={{ sort: [sort] }}
            onCheckedValueChange={(_, data) => {
              const picked = data.checkedItems[0] as NetworkSortMode | undefined
              if (picked) setSort(picked)
            }}
          >
            <MenuTrigger disableButtonEnhancement>
              <MenuButton size="small" appearance="secondary" icon={<ArrowSortRegular />}>
                {t('network.sortLabel', { sort: t(`network.sort.${sort}`) })}
              </MenuButton>
            </MenuTrigger>
            <MenuPopover className={hub.menuPopover}>
              <MenuList className={hub.radioMenuList}>
                {SORT_KEYS.map((key) => (
                  <MenuItemRadio key={key} name="sort" value={key}>
                    {t(`network.sort.${key}`)}
                  </MenuItemRadio>
                ))}
              </MenuList>
            </MenuPopover>
          </Menu>

          {hasActiveFilter && (
            <Button
              size="small"
              appearance="subtle"
              icon={<DismissRegular />}
              onClick={clearFilters}
            >
              {t('network.clearFilters')}
            </Button>
          )}
        </div>
      </header>

      <div ref={contactsPane} className={pane}>
        <div className={s.directory}>
          {spotlight.length > 0 && !hasActiveFilter && currentPage === 1 && (
            <section className={hub.section} data-testid="network-spotlight">
              <SectionHeader
                title={t('network.spotlightTitle')}
                subtitle={t('network.spotlightSubtitle')}
                onCard
              />
              <div className={hub.spotlightGrid}>
                {spotlight.map((friend) => (
                  <GamerCard key={`spot-${friend.id}`} friend={friend} showOnline={showOnline} onSelect={openContact} spotlight />
                ))}
              </div>
            </section>
          )}

          <section className={hub.section}>
            <SectionHeader
              title={t('network.directoryTitle')}
              subtitle={t('network.directoryCount', { count: filtered.length })}
              onCard
            />

            {!rawList?.length ? (
              <Text>{t('network.emptyHint')}</Text>
            ) : pageItems.length === 0 ? (
              <EmptyState
                size="medium"
                onCard
                art={<PeopleRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
                title={t('network.noMatchesTitle')}
                action={
                  <Button appearance="secondary" onClick={clearFilters}>
                    {t('network.clearFilters')}
                  </Button>
                }
              >
                {t('network.noMatchesHint')}
              </EmptyState>
            ) : (
              <div className={hub.grid}>
                {pageItems.map((friend) => (
                  <GamerCard key={friend.id} friend={friend} showOnline={showOnline} onSelect={openContact} />
                ))}
              </div>
            )}

            {totalPages > 1 && (
              <div className={hub.paginationRow} data-testid="network-pagination">
                <Button
                  size="small"
                  appearance="secondary"
                  icon={<ChevronLeftRegular />}
                  disabled={currentPage <= 1}
                  onClick={() =>
                    setPageState({
                      filterKey,
                      page: Math.max(1, currentPage - 1),
                    })
                  }
                >
                  {t('network.prevPage')}
                </Button>
                <Text weight="semibold">
                  {t('network.pageIndicator', { page: currentPage, total: totalPages })}
                </Text>
                <Button
                  size="small"
                  appearance="secondary"
                  icon={<ChevronRightRegular />}
                  iconPosition="after"
                  disabled={currentPage >= totalPages}
                  onClick={() =>
                    setPageState({
                      filterKey,
                      page: Math.min(totalPages, currentPage + 1),
                    })
                  }
                >
                  {t('network.nextPage')}
                </Button>
              </div>
            )}
          </section>
        </div>
      </div>
    </>
  )
}

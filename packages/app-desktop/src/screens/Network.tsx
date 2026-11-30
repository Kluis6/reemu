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
  Title2,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowLeftRegular,
  ArrowSortRegular,
  ArrowSyncRegular,
  ChevronLeftRegular,
  ChevronRightRegular,
  DismissRegular,
  GamesRegular,
  GlobeRegular,
  PeopleRegular,
  PulseRegular,
} from '@fluentui/react-icons'
import { useQuery } from '@tanstack/react-query'
import { useMemo, useState, type ReactNode } from 'react'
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
import { navigateBack } from '../lib/focusNav'
import {
  computeNetworkSummary,
  curateSpotlightFriends,
  filterAndSortFriends,
  formatFriendActivity,
  type NetworkScopeFilter,
  type NetworkSortMode,
} from '../lib/networkCatalog'
import { alvanistaCachedStatus, type PartnerFriend } from '../lib/tauri'
import { useConsoleHubStyles } from '../styles/consoleHub'

const PAGE_SIZE = 36
const SPOTLIGHT_LIMIT = 6
const SORT_KEYS: readonly NetworkSortMode[] = ['activity', 'username']

const useStyles = makeStyles({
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
  drawerBody: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalM,
    alignItems: 'flex-start',
  },
  drawerList: { display: 'grid', width: '100%', gap: tokens.spacingVerticalS },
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
      className={hub.interactiveCard}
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
export function Network({ drawer }: { drawer?: { search: string; onClose: (restoreFocus?: boolean) => void } }) {
  const { t } = useTranslation()
  const hub = useConsoleHubStyles()
  const s = useStyles()
  const navigate = useNavigate()
  const openContact = (friend: PartnerFriend) => {
    drawer?.onClose(false)
    navigate(`/rede/${encodeURIComponent(friend.id)}`)
  }
  const [showOnline, setShowOnline] = useNetworkShowOnline()
  const [pageQuery, setQuery] = useState('')
  const query = drawer?.search ?? pageQuery
  const [scope, setScope] = useState<NetworkScopeFilter>('all')
  const [sort, setSort] = useState<NetworkSortMode>('activity')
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

  const clearFilters = () => {
    setQuery('')
    setScope('all')
    setPageState({ filterKey: '', page: 1 })
  }

  if (alva.isLoading) return <LoadingState />

  if (drawer) {
    const status = (hint: string, action?: ReactNode) => (
      <div className={s.drawerBody}>
        <Text role="status">{hint}</Text>
        {action}
      </div>
    )
    if (alva.isError && !alva.data) {
      return status(t('network.offlineHint'), <Button onClick={() => void alva.refetch()}>{t('network.retry')}</Button>)
    }
    if (!connected) {
      return status(t('network.notConnectedHint'), (
        <Button appearance="primary" onClick={() => {
          drawer.onClose()
          navigate('/settings/perfil')
        }}>
          {t('network.openProfileSettings')}
        </Button>
      ))
    }
    if (needsConsent) {
      return status(t(connecting ? 'network.connecting' : 'network.consentHint'), connecting
        ? <Button onClick={cancel}>{t('network.cancelConnect')}</Button>
        : <Button appearance="primary" onClick={connect}>{t('network.connectButton')}</Button>)
    }
    if (friends.isLoading) return <LoadingState />
    if (friends.isError && !rawList) {
      return status(t('network.offlineHint'), <Button onClick={() => void friends.refetch()}>{t('network.retry')}</Button>)
    }
    if (summary.total === 0) return status(t('network.emptyHint'))
    return (
      <div className={s.drawerBody}>
        <Caption1 className={s.dim}>
          {showOnline
            ? t('network.countWithOnline', { total: summary.total, online: summary.online })
            : t('network.countTotal', { total: summary.total })}
        </Caption1>
        <div className={hub.topActions}>
          <Switch
            checked={showOnline}
            onChange={(_, data) => setShowOnline(data.checked)}
            label={t('network.showOnlineToggle')}
          />
          <Button
            className={hub.solidBtn}
            icon={<ArrowSyncRegular />}
            disabled={friends.isFetching}
            onClick={() => void friends.refetch()}
          >
            {t('network.refresh')}
          </Button>
        </div>
        {filtered.length === 0 ? (
          <Caption1 role="status">{t('network.noMatches')}</Caption1>
        ) : (
          <div className={s.drawerList}>
            {filtered.map((friend) => <GamerCard key={friend.id} friend={friend} showOnline={showOnline} onSelect={openContact} />)}
          </div>
        )}
      </div>
    )
  }

  const topBar = (
    <div className={hub.topRow}>
      <Button
        appearance="secondary"
        className={hub.solidBtn}
        icon={<ArrowLeftRegular />}
        onClick={() => navigateBack(navigate)}
      >
        {t('hints.back')}
      </Button>
      {connected && !needsConsent && (
        <div className={hub.topActions}>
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
      )}
    </div>
  )

  if (!connected) {
    return (
      <div className={hub.page}>
        {topBar}
        <EmptyState
          className={hub.empty}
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
      <div className={hub.page}>
        {topBar}
        <EmptyState
          className={hub.empty}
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

  if (errCode === 'offline') {
    return (
      <div className={hub.page}>
        {topBar}
        <EmptyState
          className={hub.empty}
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

  const list = rawList ?? []

  if (list.length === 0) {
    return (
      <div className={hub.page}>
        {topBar}
        <EmptyState
          className={hub.empty}
          size="large"
          art={<PeopleRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
          artAccent
          title={t('nav.network')}
        >
          {t('network.emptyHint')}
        </EmptyState>
      </div>
    )
  }

  return (
    <div className={hub.page} data-testid="network-screen">
      {topBar}

      <section className={hub.heroCard}>
        <div className={hub.heroHeader}>
          <div className={hub.heroIdentity}>
            <span className={hub.heroIconBadge} aria-hidden>
              <PeopleRegular />
            </span>
            <div className={hub.heroMeta}>
              <div className={hub.heroTitleLine}>
                <Title2>{t('nav.network')}</Title2>
                <span className={hub.heroPill}>
                  {showOnline ? t('network.modeRealtime') : t('network.modeQuiet')}
                </span>
              </div>
              <Caption1 className={s.dim}>
                {showOnline
                  ? t('network.countWithOnline', {
                      total: summary.total,
                      online: summary.online,
                    })
                  : t('network.countTotal', { total: summary.total })}
              </Caption1>
            </div>
          </div>

          <div className={hub.heroActions}>
            <Switch
              checked={showOnline}
              onChange={(_, d) => setShowOnline(d.checked)}
              label={t('network.showOnlineToggle')}
            />
          </div>
        </div>

        <div className={hub.statsGrid}>
          <div className={hub.statItem}>
            <span className={hub.statValueRow}>
              <PeopleRegular className={hub.statAccentIcon} aria-hidden />
              <span>{summary.total}</span>
            </span>
            <span className={hub.statLabel}>{t('network.statTotal')}</span>
          </div>
          <div className={hub.statItem}>
            <span className={hub.statValueRow}>
              <PulseRegular className={hub.statAccentIcon} aria-hidden />
              <span>{showOnline ? summary.online : '--'}</span>
            </span>
            <span className={hub.statLabel}>{t('network.statOnline')}</span>
          </div>
          <div className={hub.statItem}>
            <span className={hub.statValueRow}>
              <GamesRegular className={hub.statAccentIcon} aria-hidden />
              <span>{showOnline ? summary.playing : '--'}</span>
            </span>
            <span className={hub.statLabel}>{t('network.statPlaying')}</span>
          </div>
          <div className={hub.statItem}>
            <span className={hub.statValueRow}>
              <GlobeRegular className={hub.statAccentIcon} aria-hidden />
              <span>{showOnline ? summary.platforms : '--'}</span>
            </span>
            <span className={hub.statLabel}>{t('network.statPlatforms')}</span>
          </div>
        </div>
      </section>

      {spotlight.length > 0 && !hasActiveFilter && currentPage === 1 && (
        <section className={hub.section} data-testid="network-spotlight">
          <SectionHeader
            title={t('network.spotlightTitle')}
            subtitle={t('network.spotlightSubtitle')}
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
        />

        <div className={hub.toolbar}>
          <SearchBox
            className={hub.searchBox}
            appearance="filled-darker"
            data-local-search=""
            value={query}
            placeholder={t('network.searchPlaceholder')}
            onChange={(_, d) => setQuery(d.value)}
          />

          <div className={hub.scopeGroup}>
            <Button
              size="small"
              appearance={effectiveScope === 'all' ? 'primary' : 'secondary'}
              onClick={() => setScope('all')}
            >
              {t('network.scopeAll', { count: summary.total })}
            </Button>
            {showOnline && (
              <>
                <Button
                  size="small"
                  appearance={effectiveScope === 'online' ? 'primary' : 'secondary'}
                  onClick={() => setScope('online')}
                >
                  {t('network.scopeOnline', { count: summary.online })}
                </Button>
                <Button
                  size="small"
                  appearance={effectiveScope === 'playing' ? 'primary' : 'secondary'}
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

        {pageItems.length === 0 ? (
          <EmptyState
            size="medium"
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
  )
}

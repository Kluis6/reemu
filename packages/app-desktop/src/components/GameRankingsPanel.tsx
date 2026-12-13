import {
  Badge,
  Body1,
  Button,
  Caption1,
  MessageBar,
  MessageBarBody,
  Spinner,
  Text,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowClockwiseRegular,
  OpenRegular,
  PeopleRegular,
  TrophyRegular,
} from '@fluentui/react-icons'
import { useQuery } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { EmptyState, LoadingState } from './EmptyState'
import { useAlvanistaConnect } from '../hooks/useAlvanistaConnect'
import {
  isKnownRankingPlatform,
  useAlvanistaGameRankings,
  useCompetitiveStatus,
  useRaLeaderboardEntries,
} from '../hooks/useRankings'
import { raGameKey } from '../hooks/useRetroAchievements'
import {
  alvanistaFriends,
  alvanistaOpenSite,
  alvanistaOpenUser,
  raGameAchievements,
  type RaLeaderboard,
} from '../lib/tauri'

const useStyles = makeStyles({
  root: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalM,
  },
  sourceBar: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  pillGroup: {
    display: 'inline-flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: '6px',
  },
  filterCard: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  filterRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  metaRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
    color: tokens.colorNeutralForeground2,
  },
  list: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXS,
  },
  rowBtn: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    width: '100%',
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    border: 'none',
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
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
  rowStatic: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    width: '100%',
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    color: tokens.colorNeutralForeground1,
  },
  rowSelf: {
    boxShadow: 'inset 0 0 0 2px var(--reemuBrandAccent)',
    backgroundImage:
      'linear-gradient(90deg, color-mix(in srgb, var(--reemuSurface1), var(--reemuBrandAccent) 16%) 0%, var(--reemuSurface1) 60%)',
  },
  rowLeft: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    minWidth: 0,
  },
  rankBadge: {
    display: 'inline-flex',
    alignItems: 'center',
    justifyContent: 'center',
    minWidth: '42px',
    height: '30px',
    paddingInline: '8px',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface2)',
    fontFamily: 'var(--reemuFontDisplay)',
    fontWeight: tokens.fontWeightSemibold,
    fontVariantNumeric: 'tabular-nums',
    flexShrink: 0,
  },
  rankGold: {
    backgroundColor: 'color-mix(in srgb, var(--reemuSurface2), #f5b942 32%)',
    color: '#ffd666',
  },
  rankSilver: {
    backgroundColor: 'color-mix(in srgb, var(--reemuSurface2), #c4cad4 28%)',
    color: '#e5e9f0',
  },
  rankBronze: {
    backgroundColor: 'color-mix(in srgb, var(--reemuSurface2), #d48b59 30%)',
    color: '#f2b88c',
  },
  avatar: {
    width: '38px',
    height: '38px',
    borderRadius: tokens.borderRadiusCircular,
    objectFit: 'cover',
    flexShrink: 0,
    backgroundColor: 'var(--reemuSurface3)',
  },
  avatarInitial: {
    display: 'inline-flex',
    alignItems: 'center',
    justifyContent: 'center',
    width: '38px',
    height: '38px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface3)',
    fontWeight: tokens.fontWeightSemibold,
    flexShrink: 0,
  },
  userInfo: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
    minWidth: 0,
  },
  userLine: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: '6px',
    minWidth: 0,
  },
  username: {
    fontWeight: tokens.fontWeightSemibold,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  dim: {
    color: tokens.colorNeutralForeground3,
  },
  rowRight: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    flexShrink: 0,
  },
  scoreValue: {
    fontFamily: 'var(--reemuFontDisplay)',
    fontSize: '16px',
    fontWeight: tokens.fontWeightSemibold,
    fontVariantNumeric: 'tabular-nums',
  },
  lbDescription: {
    color: tokens.colorNeutralForeground3,
  },
})

function errorCodeOf(err: unknown): string {
  if (typeof err === 'string') return err
  if (err instanceof Error) return err.message
  return 'failed'
}

function raFormatKey(format: RaLeaderboard['format']) {
  if (format === 'time') return 'achievements.leaderboardFormatTime' as const
  if (format === 'score') return 'achievements.leaderboardFormatScore' as const
  return 'achievements.leaderboardFormatValue' as const
}

export interface GameRankingsPanelProps {
  romId: string
  gameUuid?: string | null
  onPickCatalogGame?: () => void
  onNavigateSettings?: () => void
}

export function GameRankingsPanel({
  romId,
  gameUuid,
  onPickCatalogGame,
  onNavigateSettings,
}: GameRankingsPanelProps) {
  const { t, i18n } = useTranslation()
  const s = useStyles()
  const locale = i18n.resolvedLanguage ?? i18n.language

  const {
    status,
    connected,
    alvaParticipatesRankings,
    reemuRankingsEnabled,
    canShowAlvanistaRankings,
    canShowGameRankings,
  } = useCompetitiveStatus()

  const raGameQuery = useQuery({
    queryKey: raGameKey(romId),
    queryFn: () => raGameAchievements(romId),
    staleTime: 60_000,
    retry: false,
    enabled: Boolean(romId) && canShowGameRankings,
  })
  const raLeaderboards = useMemo(
    () => raGameQuery.data?.leaderboards ?? [],
    [raGameQuery.data?.leaderboards],
  )
  const hasRaLeaderboards = raLeaderboards.length > 0

  const [mode, setMode] = useState<'alvanista' | 'ra_native'>('alvanista')
  const [scope, setScope] = useState<'global' | 'friends'>('global')
  const [platformSelection, setPlatformSelection] = useState<{
    gameUuid: string | null | undefined
    value: string | null
  }>({ gameUuid, value: null })
  const platformFilter =
    platformSelection.gameUuid === gameUuid ? platformSelection.value : null
  const setPlatformFilter = (value: string | null) =>
    setPlatformSelection({ gameUuid, value })

  const [selectedLbId, setSelectedLbId] = useState<number | null>(null)
  const [raViewMode, setRaViewMode] = useState<'global' | 'around_user' | 'friends'>('global')

  const effectiveMode: 'alvanista' | 'ra_native' =
    !connected && hasRaLeaderboards
      ? 'ra_native'
      : !gameUuid && hasRaLeaderboards && mode !== 'alvanista'
        ? 'ra_native'
        : mode === 'ra_native' && !hasRaLeaderboards
          ? 'alvanista'
          : mode

  const friendsConsent = useAlvanistaConnect({ scopes: ['friends:read'] })

  const gameRankingsQuery = useAlvanistaGameRankings({
    gameId: gameUuid,
    scope,
    platform: platformFilter,
    limit: 50,
    enabled:
      canShowAlvanistaRankings && Boolean(gameUuid) && effectiveMode === 'alvanista',
  })

  const knownPlatforms = useMemo(() => {
    const incoming = gameRankingsQuery.data?.availablePlatforms ?? []
    if (platformFilter && !incoming.includes(platformFilter)) {
      return [platformFilter, ...incoming]
    }
    return incoming
  }, [gameRankingsQuery.data?.availablePlatforms, platformFilter])

  const activeLb = useMemo(
    () => raLeaderboards.find((l) => l.id === selectedLbId) ?? raLeaderboards[0] ?? null,
    [raLeaderboards, selectedLbId],
  )

  const raEntriesQuery = useRaLeaderboardEntries({
    leaderboardId: activeLb?.id ?? null,
    scope: raViewMode === 'around_user' ? 'around_user' : 'global',
    count: raViewMode === 'friends' ? 100 : 50,
    enabled:
      canShowGameRankings && effectiveMode === 'ra_native' && Boolean(activeLb),
  })

  const friendsListQuery = useQuery({
    queryKey: ['alvanista-friends'],
    queryFn: alvanistaFriends,
    enabled:
      connected && effectiveMode === 'ra_native' && raViewMode === 'friends',
    staleTime: 60_000,
    retry: false,
  })

  const selfUsernameLower = status?.username?.toLowerCase() ?? ''
  const alvaErrCode = gameRankingsQuery.isError
    ? errorCodeOf(gameRankingsQuery.error)
    : null
  const raFriendsErrCode = friendsListQuery.isError
    ? errorCodeOf(friendsListQuery.error)
    : null

  const friendNamesLower = useMemo(() => {
    const set = new Set<string>()
    for (const f of friendsListQuery.data ?? []) {
      set.add(f.username.toLowerCase())
    }
    if (selfUsernameLower) set.add(selfUsernameLower)
    return set
  }, [friendsListQuery.data, selfUsernameLower])

  const raFilteredEntries = useMemo(() => {
    const raw = raEntriesQuery.data?.entries ?? []
    if (raViewMode !== 'friends') return raw
    return raw.filter(
      (e) => e.isSelf || friendNamesLower.has(e.user.toLowerCase()),
    )
  }, [friendNamesLower, raEntriesQuery.data?.entries, raViewMode])

  if (!canShowGameRankings) {
    if (connected && !alvaParticipatesRankings) {
      return (
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
          artAccent
          title={t('rankings.disabledOnAlvanistaTitle')}
          action={
            <Button
              appearance="primary"
              onClick={() => void alvanistaOpenSite('privacy').catch(() => {})}
            >
              {t('rankings.manageOnAlvanista')}
            </Button>
          }
        >
          {t('rankings.disabledOnAlvanistaHint')}
        </EmptyState>
      )
    }
    if (!reemuRankingsEnabled) {
      return (
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
          artAccent
          title={t('rankings.locallyDisabledTitle')}
          action={
            onNavigateSettings ? (
              <Button appearance="primary" onClick={onNavigateSettings}>
                {t('nav.settings')}
              </Button>
            ) : undefined
          }
        >
          {t('rankings.locallyDisabledHint')}
        </EmptyState>
      )
    }
  }

  const showModeSwitch = hasRaLeaderboards && (connected || Boolean(gameUuid))

  return (
    <div className={s.root} data-testid="game-rankings-panel">
      {showModeSwitch && (
        <div className={s.sourceBar}>
          <div className={s.pillGroup} role="tablist">
            <Button
              size="small"
              appearance={effectiveMode === 'alvanista' ? 'primary' : 'secondary'}
              onClick={() => setMode('alvanista')}
            >
              {t('rankings.game.alvanistaSourceTab')}
            </Button>
            <Button
              size="small"
              appearance={effectiveMode === 'ra_native' ? 'primary' : 'secondary'}
              onClick={() => setMode('ra_native')}
            >
              {t('rankings.game.raNativeSourceTab')}
            </Button>
          </div>
          <Button
            size="small"
            appearance="subtle"
            icon={<ArrowClockwiseRegular />}
            disabled={
              effectiveMode === 'alvanista'
                ? gameRankingsQuery.isFetching
                : raEntriesQuery.isFetching
            }
            onClick={() => {
              if (effectiveMode === 'alvanista') void gameRankingsQuery.refetch()
              else void raEntriesQuery.refetch()
            }}
          >
            {t('network.refresh')}
          </Button>
        </div>
      )}

      {friendsConsent.outcome && (
        <MessageBar intent="warning">
          <MessageBarBody>{t(`alvanista.${friendsConsent.outcome}`)}</MessageBarBody>
        </MessageBar>
      )}

      {effectiveMode === 'alvanista' ? (
        !connected ? (
          <EmptyState
            art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
            artAccent
            title={t('rankings.notConnectedTitle')}
            action={
              onNavigateSettings ? (
                <Button appearance="primary" onClick={onNavigateSettings}>
                  {t('network.openProfileSettings')}
                </Button>
              ) : undefined
            }
          >
            {t('rankings.notConnectedHint')}
          </EmptyState>
        ) : !gameUuid ? (
          <EmptyState
            art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
            artAccent
            title={t('rankings.game.unmappedTitle')}
            action={
              <div className={s.pillGroup}>
                {onPickCatalogGame && (
                  <Button appearance="primary" onClick={onPickCatalogGame}>
                    {t('rankings.game.pickCatalogButton')}
                  </Button>
                )}
                {hasRaLeaderboards && (
                  <Button appearance="secondary" onClick={() => setMode('ra_native')}>
                    {t('rankings.game.raNativeSourceTab')}
                  </Button>
                )}
              </div>
            }
          >
            {t('rankings.game.unmappedHint')}
          </EmptyState>
        ) : (
          <>
            <div className={s.filterCard}>
              <div className={s.filterRow}>
                <div className={s.pillGroup} role="group" aria-label={t('rankings.title')}>
                  <Button
                    size="small"
                    appearance={scope === 'global' ? 'primary' : 'secondary'}
                    onClick={() => setScope('global')}
                  >
                    {t('rankings.game.worldScope')}
                  </Button>
                  <Button
                    size="small"
                    appearance={scope === 'friends' ? 'primary' : 'secondary'}
                    icon={<PeopleRegular />}
                    onClick={() => setScope('friends')}
                  >
                    {t('rankings.game.friendsScope')}
                  </Button>
                </div>

                {!showModeSwitch && (
                  <Button
                    size="small"
                    appearance="subtle"
                    icon={<ArrowClockwiseRegular />}
                    disabled={gameRankingsQuery.isFetching}
                    onClick={() => void gameRankingsQuery.refetch()}
                  >
                    {t('network.refresh')}
                  </Button>
                )}
              </div>

              {knownPlatforms.length > 0 && (
                <div className={s.filterRow}>
                  <Caption1 className={s.dim}>{t('rankings.game.dataSourceLabel')}</Caption1>
                  <div
                    className={s.pillGroup}
                    role="group"
                    aria-label={t('rankings.game.dataSourceLabel')}
                  >
                    <Button
                      size="small"
                      appearance={platformFilter === null ? 'primary' : 'secondary'}
                      onClick={() => setPlatformFilter(null)}
                    >
                      {t('rankings.platforms.all')}
                    </Button>
                    {knownPlatforms.map((plat) => (
                      <Button
                        key={plat}
                        size="small"
                        appearance={platformFilter === plat ? 'primary' : 'secondary'}
                        onClick={() => setPlatformFilter(plat)}
                      >
                        {isKnownRankingPlatform(plat)
                          ? t(`rankings.platforms.${plat}`)
                          : plat}
                      </Button>
                    ))}
                  </div>
                </div>
              )}

              {gameRankingsQuery.data && (
                <div className={s.metaRow}>
                  <Caption1>
                    {t('rankings.game.totalPlayers', {
                      count: gameRankingsQuery.data.totalPlayers,
                    })}
                  </Caption1>
                  {gameRankingsQuery.data.yourPosition && (
                    <Badge appearance="tint" color="brand">
                      {t('rankings.game.yourGameRank', {
                        rank: gameRankingsQuery.data.yourPosition.rank,
                        score:
                          gameRankingsQuery.data.yourPosition.score.toLocaleString(locale),
                      })}
                    </Badge>
                  )}
                </div>
              )}
            </div>

            {gameRankingsQuery.isLoading ? (
              <LoadingState />
            ) : alvaErrCode === 'needs_consent' && scope === 'friends' ? (
              <EmptyState
                art={
                  <PeopleRegular
                    style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }}
                  />
                }
                artAccent
                title={t('rankings.friendsConsentTitle')}
                action={
                  friendsConsent.connecting ? (
                    <Button appearance="secondary" onClick={friendsConsent.cancel}>
                      <Spinner size="tiny" />
                      {t('network.cancelConnect')}
                    </Button>
                  ) : (
                    <Button appearance="primary" onClick={friendsConsent.connect}>
                      {t('rankings.friendsConsentButton')}
                    </Button>
                  )
                }
              >
                {t('rankings.friendsConsentHint')}
              </EmptyState>
            ) : alvaErrCode === 'rankings_disabled' ? (
              <EmptyState
                art={
                  <TrophyRegular
                    style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }}
                  />
                }
                artAccent
                title={t('rankings.disabledOnAlvanistaTitle')}
                action={
                  <Button
                    appearance="primary"
                    onClick={() => void alvanistaOpenSite('privacy').catch(() => {})}
                  >
                    {t('rankings.manageOnAlvanista')}
                  </Button>
                }
              >
                {t('rankings.disabledOnAlvanistaHint')}
              </EmptyState>
            ) : gameRankingsQuery.isError ? (
              <EmptyState
                art={
                  <TrophyRegular
                    style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }}
                  />
                }
                artAccent
                title={t('game.tabs.rankings')}
                action={
                  <Button
                    appearance="primary"
                    onClick={() => void gameRankingsQuery.refetch()}
                  >
                    {t('network.retry')}
                  </Button>
                }
              >
                {t('rankings.offlineHint')}
              </EmptyState>
            ) : (gameRankingsQuery.data?.entries.length ?? 0) === 0 ? (
              <EmptyState
                art={
                  <TrophyRegular
                    style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }}
                  />
                }
                artAccent
                title={t('game.tabs.rankings')}
              >
                {scope === 'friends'
                  ? t('rankings.emptyFriendsBoard')
                  : t('rankings.emptyBoard')}
              </EmptyState>
            ) : (
              <div className={s.list} data-testid="game-rankings-entries">
                {gameRankingsQuery.data!.entries.map((entry) => {
                  const isSelf =
                    (Boolean(selfUsernameLower) &&
                      entry.username.toLowerCase() === selfUsernameLower) ||
                    gameRankingsQuery.data?.yourPosition?.rank === entry.rank
                  const rankClass =
                    entry.rank === 1
                      ? s.rankGold
                      : entry.rank === 2
                        ? s.rankSilver
                        : entry.rank === 3
                          ? s.rankBronze
                          : undefined
                  return (
                    <button
                      key={`${entry.id}-${entry.rank}`}
                      type="button"
                      className={mergeClasses(s.rowBtn, isSelf && s.rowSelf)}
                      aria-label={t('rankings.openUserAria', { user: entry.username })}
                      onClick={() => void alvanistaOpenUser(entry.username).catch(() => {})}
                    >
                      <div className={s.rowLeft}>
                        <span className={mergeClasses(s.rankBadge, rankClass)}>
                          {`#${entry.rank}`}
                        </span>
                        {entry.avatarUrl ? (
                          <img
                            className={s.avatar}
                            src={entry.avatarUrl}
                            alt=""
                            loading="lazy"
                          />
                        ) : (
                          <span className={s.avatarInitial} aria-hidden>
                            {entry.username.slice(0, 1).toUpperCase()}
                          </span>
                        )}
                        <div className={s.userInfo}>
                          <div className={s.userLine}>
                            <Body1 className={s.username}>{entry.username}</Body1>
                            {isSelf && (
                              <Badge appearance="filled" color="brand">
                                {t('rankings.youBadge')}
                              </Badge>
                            )}
                          </div>
                          <Caption1 className={s.dim}>
                            {t('rankings.game.earnedOf', {
                              earned: entry.earned,
                              total: entry.total,
                              percent: Math.round(entry.completionPercentage),
                            })}
                          </Caption1>
                        </div>
                      </div>
                      <div className={s.rowRight}>
                        <Text className={s.scoreValue}>
                          {t('rankings.pointsUnit', {
                            score: entry.score.toLocaleString(locale),
                          })}
                        </Text>
                        <OpenRegular className={s.dim} aria-hidden />
                      </div>
                    </button>
                  )
                })}
              </div>
            )}
          </>
        )
      ) : raGameQuery.isLoading ? (
        <LoadingState />
      ) : !activeLb ? (
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
          artAccent
          title={t('rankings.game.raNativeSourceTab')}
        >
          {t('achievements.emptyLeaderboards')}
        </EmptyState>
      ) : (
        <>
          <div className={s.filterCard}>
            <div className={s.filterRow}>
              <Caption1 className={s.dim}>
                {t('rankings.game.raSelectLeaderboard')}
              </Caption1>
              <div className={s.pillGroup}>
                {raLeaderboards.map((lb) => (
                  <Button
                    key={lb.id}
                    size="small"
                    appearance={lb.id === activeLb.id ? 'primary' : 'secondary'}
                    onClick={() => setSelectedLbId(lb.id)}
                  >
                    {lb.title}
                  </Button>
                ))}
              </div>
            </div>

            <div className={s.filterRow}>
              <div className={s.pillGroup}>
                <Badge appearance="outline" color="subtle">
                  {t(raFormatKey(activeLb.format))}
                </Badge>
                {activeLb.lowerIsBetter && (
                  <Badge appearance="outline" color="subtle">
                    {t('achievements.leaderboardLowerBetter')}
                  </Badge>
                )}
                <Caption1 className={s.lbDescription}>{activeLb.description}</Caption1>
              </div>
              <div className={s.pillGroup}>
                <Button
                  size="small"
                  appearance={raViewMode === 'global' ? 'primary' : 'secondary'}
                  onClick={() => setRaViewMode('global')}
                >
                  {t('rankings.game.raGlobalTop')}
                </Button>
                <Button
                  size="small"
                  appearance={raViewMode === 'around_user' ? 'primary' : 'secondary'}
                  onClick={() => setRaViewMode('around_user')}
                >
                  {t('rankings.game.raAroundMe')}
                </Button>
                {connected && (
                  <Button
                    size="small"
                    appearance={raViewMode === 'friends' ? 'primary' : 'secondary'}
                    icon={<PeopleRegular />}
                    onClick={() => setRaViewMode('friends')}
                  >
                    {t('rankings.game.raFriendsFilter')}
                  </Button>
                )}
              </div>
            </div>

            {raEntriesQuery.data?.status === 'loaded' && (
              <div className={s.metaRow}>
                <Caption1>
                  {t('rankings.game.raTotalEntries', {
                    count: raEntriesQuery.data.totalEntries,
                  })}
                </Caption1>
              </div>
            )}
          </div>

          {raViewMode === 'friends' && raFriendsErrCode === 'needs_consent' ? (
            <EmptyState
              art={
                <PeopleRegular
                  style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }}
                />
              }
              artAccent
              title={t('rankings.friendsConsentTitle')}
              action={
                friendsConsent.connecting ? (
                  <Button appearance="secondary" onClick={friendsConsent.cancel}>
                    <Spinner size="tiny" />
                    {t('network.cancelConnect')}
                  </Button>
                ) : (
                  <Button appearance="primary" onClick={friendsConsent.connect}>
                    {t('rankings.friendsConsentButton')}
                  </Button>
                )
              }
            >
              {t('rankings.friendsConsentHint')}
            </EmptyState>
          ) : raEntriesQuery.isLoading ||
            (raViewMode === 'friends' && friendsListQuery.isLoading) ? (
            <LoadingState />
          ) : raEntriesQuery.isError ? (
            <EmptyState
              art={
                <TrophyRegular
                  style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }}
                />
              }
              artAccent
              title={activeLb.title}
              action={
                <Button
                  appearance="primary"
                  onClick={() => void raEntriesQuery.refetch()}
                >
                  {t('network.retry')}
                </Button>
              }
            >
              {raEntriesQuery.error instanceof Error
                ? raEntriesQuery.error.message
                : String(raEntriesQuery.error)}
            </EmptyState>
          ) : raEntriesQuery.data?.status === 'not_connected' ? (
            <EmptyState
              art={
                <TrophyRegular
                  style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }}
                />
              }
              artAccent
              title={t('achievements.notConnectedTitle')}
              action={
                onNavigateSettings ? (
                  <Button appearance="primary" onClick={onNavigateSettings}>
                    {t('achievements.openSettings')}
                  </Button>
                ) : undefined
              }
            >
              {t('achievements.notConnectedHint')}
            </EmptyState>
          ) : raFilteredEntries.length === 0 ? (
            <EmptyState
              art={
                <TrophyRegular
                  style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }}
                />
              }
              artAccent
              title={activeLb.title}
            >
              {raViewMode === 'friends'
                ? t('rankings.game.raEmptyFriendsEntries')
                : t('rankings.game.raEmptyEntries')}
            </EmptyState>
          ) : (
            <div className={s.list} data-testid="ra-leaderboard-entries">
              {raFilteredEntries.map((entry) => {
                const rankClass =
                  entry.rank === 1
                    ? s.rankGold
                    : entry.rank === 2
                      ? s.rankSilver
                      : entry.rank === 3
                        ? s.rankBronze
                        : undefined
                return (
                  <div
                    key={`${entry.index}-${entry.user}`}
                    className={mergeClasses(s.rowStatic, entry.isSelf && s.rowSelf)}
                  >
                    <div className={s.rowLeft}>
                      <span className={mergeClasses(s.rankBadge, rankClass)}>
                        {`#${entry.rank}`}
                      </span>
                      {entry.avatarUrl ? (
                        <img
                          className={s.avatar}
                          src={entry.avatarUrl}
                          alt=""
                          loading="lazy"
                        />
                      ) : (
                        <span className={s.avatarInitial} aria-hidden>
                          {entry.user.slice(0, 1).toUpperCase()}
                        </span>
                      )}
                      <div className={s.userInfo}>
                        <div className={s.userLine}>
                          <Body1 className={s.username}>{entry.user}</Body1>
                          {entry.isSelf && (
                            <Badge appearance="filled" color="brand">
                              {t('rankings.youBadge')}
                            </Badge>
                          )}
                        </div>
                      </div>
                    </div>
                    <div className={s.rowRight}>
                      <Text className={s.scoreValue}>{entry.display}</Text>
                    </div>
                  </div>
                )
              })}
            </div>
          )}
        </>
      )}
    </div>
  )
}

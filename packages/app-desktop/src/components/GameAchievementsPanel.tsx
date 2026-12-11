import {
  Badge,
  Body1,
  Button,
  Caption1,
  MessageBar,
  MessageBarBody,
  ProgressBar,
  SearchBox,
  Text,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowClockwiseRegular,
  CheckmarkCircleFilled,
  LockClosedRegular,
  TrophyFilled,
  TrophyRegular,
} from '@fluentui/react-icons'
import { useQuery } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useAlvanistaConnect } from '../hooks/useAlvanistaConnect'
import { useAlvanistaCachedStatus } from '../hooks/useCreatorRadar'
import { raGameKey } from '../hooks/useRetroAchievements'
import {
  preferredAlvanistaAchievementPlatform,
  socialErrorCode,
  useAlvanistaGameAchievements,
} from '../hooks/useSocial'
import { isRaCompatibleRom } from '../lib/achievementsCatalog'
import {
  raGameAchievements,
  type PartnerGameAchievementItem,
  type RaAchievement,
  type RaLeaderboard,
} from '../lib/tauri'
import { EmptyState, LoadingState } from './EmptyState'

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
  summaryCard: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    padding: tokens.spacingHorizontalL,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    backgroundImage:
      'linear-gradient(135deg, color-mix(in srgb, var(--reemuSurface1), var(--reemuBrandAccent) 16%) 0%, var(--reemuSurface1) 62%)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    ['--colorNeutralBackground2' as string]: 'var(--reemuSurface2)',
    ['--colorNeutralBackground3' as string]: 'var(--reemuSurface3)',
  },
  summaryCompact: {
    padding: tokens.spacingHorizontalM,
  },
  summaryTop: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
  },
  gameBadge: {
    width: '56px',
    height: '56px',
    borderRadius: tokens.borderRadiusMedium,
    objectFit: 'cover',
    flexShrink: 0,
    backgroundColor: 'var(--reemuSurface2)',
  },
  gameBadgeCompact: {
    width: '44px',
    height: '44px',
  },
  summaryMeta: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    minWidth: 0,
    flexGrow: 1,
  },
  titleRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  progressMetaRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    flexWrap: 'wrap',
  },
  percentLabel: {
    fontVariantNumeric: 'tabular-nums',
    fontWeight: tokens.fontWeightSemibold,
    color: tokens.colorNeutralForeground1,
  },
  richPresenceRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
    marginTop: '2px',
  },
  liveStrip: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXS,
  },
  liveItem: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalS,
    padding: `${tokens.spacingVerticalS} ${tokens.spacingHorizontalM}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    flexWrap: 'wrap',
  },
  liveItemMain: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    minWidth: 0,
  },
  challengeThumb: {
    width: '28px',
    height: '28px',
    borderRadius: tokens.borderRadiusSmall,
    objectFit: 'cover',
    flexShrink: 0,
  },
  trackerValue: {
    fontVariantNumeric: 'tabular-nums',
    fontWeight: tokens.fontWeightSemibold,
  },
  dim: {
    color: tokens.colorNeutralForeground2,
  },
  subtle: {
    color: tokens.colorNeutralForeground3,
  },
  sections: {
    display: 'flex',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalXS,
  },
  toolbarRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  filters: {
    display: 'flex',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalXS,
  },
  searchBox: {
    minWidth: '220px',
    maxWidth: '320px',
    flexGrow: 1,
  },
  list: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
  },
  row: {
    display: 'flex',
    alignItems: 'flex-start',
    gap: tokens.spacingHorizontalM,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  rowUnlocked: {
    boxShadow: 'inset 3px 0 0 0 var(--reemuBrandAccent), inset 0 0 0 1px var(--reemuCardStroke)',
  },
  achBadge: {
    width: '52px',
    height: '52px',
    borderRadius: tokens.borderRadiusSmall,
    objectFit: 'cover',
    flexShrink: 0,
    backgroundColor: 'var(--reemuSurface2)',
  },
  achBadgeLocked: {
    opacity: 0.72,
  },
  achBadgeCompact: {
    width: '40px',
    height: '40px',
  },
  achPlaceholder: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    color: tokens.colorNeutralForeground3,
    fontSize: '20px',
  },
  achBody: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    minWidth: 0,
    flexGrow: 1,
  },
  achHeader: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalS,
    flexWrap: 'wrap',
  },
  pills: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalXS,
  },
  measuredRow: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    marginTop: '2px',
  },
})

type FilterMode = 'all' | 'locked' | 'unlocked'
type SectionMode = 'achievements' | 'leaderboards'
type SourceMode = 'ra' | 'alvanista'

function kindBadgeMeta(kind: RaAchievement['kind']): {
  key: 'achievements.badgeMissable' | 'achievements.badgeProgression' | 'achievements.badgeWin'
  color: 'informative' | 'warning' | 'success'
} | null {
  if (kind === 'missable') return { key: 'achievements.badgeMissable', color: 'warning' }
  if (kind === 'progression') return { key: 'achievements.badgeProgression', color: 'informative' }
  if (kind === 'win_condition') return { key: 'achievements.badgeWin', color: 'success' }
  return null
}

function leaderboardStateMeta(state: RaLeaderboard['state']): {
  key:
    | 'achievements.leaderboardTracking'
    | 'achievements.leaderboardActive'
    | 'achievements.badgeUnsupported'
    | 'achievements.leaderboardInactive'
  color: 'warning' | 'informative' | 'danger' | 'subtle'
} {
  if (state === 'tracking') {
    return { key: 'achievements.leaderboardTracking', color: 'warning' }
  }
  if (state === 'active') {
    return { key: 'achievements.leaderboardActive', color: 'informative' }
  }
  if (state === 'disabled') {
    return { key: 'achievements.badgeUnsupported', color: 'danger' }
  }
  return { key: 'achievements.leaderboardInactive', color: 'subtle' }
}

function leaderboardFormatKey(
  format: RaLeaderboard['format'],
):
  | 'achievements.leaderboardFormatTime'
  | 'achievements.leaderboardFormatScore'
  | 'achievements.leaderboardFormatValue' {
  if (format === 'time') return 'achievements.leaderboardFormatTime'
  if (format === 'score') return 'achievements.leaderboardFormatScore'
  return 'achievements.leaderboardFormatValue'
}

type PlatformLabelKey =
  | 'achievements.platformPsn'
  | 'achievements.platformXbox'
  | 'achievements.platformSteam'
  | 'achievements.platformRetroachievements'
  | 'achievements.platformGog'
  | 'achievements.platformEpic'
  | 'achievements.platformRawg'

function alvanistaPlatformKey(platform: string): PlatformLabelKey | null {
  switch (platform.toLowerCase()) {
    case 'psn':
      return 'achievements.platformPsn'
    case 'xbox':
      return 'achievements.platformXbox'
    case 'steam':
      return 'achievements.platformSteam'
    case 'retroachievements':
      return 'achievements.platformRetroachievements'
    case 'gog':
      return 'achievements.platformGog'
    case 'epic':
      return 'achievements.platformEpic'
    case 'rawg':
      return 'achievements.platformRawg'
    default:
      return null
  }
}

function rarityMeta(rarity: string | null): {
  key:
    | 'achievements.rarityPlatinum'
    | 'achievements.rarityGold'
    | 'achievements.raritySilver'
    | 'achievements.rarityBronze'
  color: 'brand' | 'warning' | 'subtle' | 'informative'
} | null {
  switch (rarity?.toLowerCase()) {
    case 'platinum':
      return { key: 'achievements.rarityPlatinum', color: 'brand' }
    case 'gold':
      return { key: 'achievements.rarityGold', color: 'warning' }
    case 'silver':
      return { key: 'achievements.raritySilver', color: 'informative' }
    case 'bronze':
      return { key: 'achievements.rarityBronze', color: 'subtle' }
    default:
      return null
  }
}

export function GameAchievementsPanel({
  romId,
  gameUuid,
  systemId,
  compact = false,
  onNavigateSettings,
  onNavigateAlvanistaSettings,
  onPickCatalogGame,
  onSelectRom,
}: {
  romId: string
  gameUuid?: string | null
  systemId?: string
  compact?: boolean
  onNavigateSettings?: () => void
  onNavigateAlvanistaSettings?: () => void
  onPickCatalogGame?: () => void
  onSelectRom?: (nextRomId: string) => void
}) {
  const { t, i18n } = useTranslation()
  const s = useStyles()
  const [filter, setFilter] = useState<FilterMode>('all')
  const [section, setSection] = useState<SectionMode>('achievements')
  const [searchText, setSearchText] = useState('')
  const [sourceChoice, setSourceChoice] = useState<SourceMode | null>(null)
  const [selectedPlatformByGame, setSelectedPlatformByGame] = useState<{
    gameId: string
    platform: string | null
  }>({ gameId: '', platform: null })

  const knownNonRaSystem = Boolean(
    systemId &&
      systemId !== 'disc' &&
      !isRaCompatibleRom({ systemId, filePath: '' }),
  )

  const raQuery = useQuery({
    queryKey: raGameKey(romId),
    queryFn: () => raGameAchievements(romId),
    enabled: Boolean(romId) && !knownNonRaSystem,
    staleTime: 15_000,
    retry: false,
  })

  const alvaStatus = useAlvanistaCachedStatus()
  const alvaConnected = Boolean(alvaStatus.data?.connected && !alvaStatus.data?.ended)
  const hasAlvaScope = Boolean(alvaStatus.data?.scopes?.includes('achievements:read'))
  const alvaConnect = useAlvanistaConnect({ scopes: ['achievements:read'] })

  const raUnsupported = knownNonRaSystem || raQuery.data?.status === 'unsupported_system'
  const canUseAlvanista = !compact && (raUnsupported || Boolean(gameUuid) || alvaConnected)
  const raFallbackCandidate =
    canUseAlvanista &&
    alvaConnected &&
    hasAlvaScope &&
    Boolean(gameUuid) &&
    (raQuery.data?.status === 'not_connected' || raQuery.data?.status === 'unidentified')

  const selectedAlvaPlatform =
    gameUuid && selectedPlatformByGame.gameId === gameUuid
      ? selectedPlatformByGame.platform
      : null
  const preferPlatform = useMemo(
    () => preferredAlvanistaAchievementPlatform(systemId),
    [systemId],
  )

  const alvaFetchEnabled =
    alvaConnected &&
    hasAlvaScope &&
    Boolean(gameUuid) &&
    (raUnsupported || sourceChoice === 'alvanista' || raFallbackCandidate)

  const alvaQuery = useAlvanistaGameAchievements({
    gameId: gameUuid,
    platform: selectedAlvaPlatform,
    preferPlatform,
    enabled: alvaFetchEnabled,
  })

  const alvaHasItems = (alvaQuery.data?.achievements.length ?? 0) > 0
  const effectiveSource: SourceMode = (() => {
    if (raUnsupported && canUseAlvanista) return 'alvanista'
    if (sourceChoice === 'alvanista' && canUseAlvanista) return 'alvanista'
    if (sourceChoice === 'ra') return 'ra'
    if (raFallbackCandidate && alvaHasItems) return 'alvanista'
    return 'ra'
  })()

  const showSourceSwitcher = !compact && !raUnsupported && canUseAlvanista
  const locale = i18n.resolvedLanguage ?? i18n.language
  const normalizedSearch = searchText.trim().toLowerCase()

  const raItems = useMemo(() => raQuery.data?.achievements ?? [], [raQuery.data?.achievements])
  const leaderboards = useMemo(
    () => raQuery.data?.leaderboards ?? [],
    [raQuery.data?.leaderboards],
  )
  const activeChallenges = useMemo(
    () => raQuery.data?.activeChallenges ?? [],
    [raQuery.data?.activeChallenges],
  )
  const activeTrackers = useMemo(
    () => raQuery.data?.activeTrackers ?? [],
    [raQuery.data?.activeTrackers],
  )
  const raUnlockedCount = useMemo(() => raItems.filter((a) => a.unlocked).length, [raItems])
  const raLockedCount = raItems.length - raUnlockedCount
  const raFiltered = useMemo(() => {
    let base = raItems
    if (filter === 'unlocked') base = raItems.filter((a) => a.unlocked)
    else if (filter === 'locked') base = raItems.filter((a) => !a.unlocked)
    if (!normalizedSearch) return base
    return base.filter(
      (a) =>
        a.title.toLowerCase().includes(normalizedSearch) ||
        a.description.toLowerCase().includes(normalizedSearch),
    )
  }, [filter, raItems, normalizedSearch])

  const alvaItems = useMemo(
    () => alvaQuery.data?.achievements ?? [],
    [alvaQuery.data?.achievements],
  )
  const alvaHasProgress = Boolean(alvaQuery.data?.hasUserProgress)
  const alvaUnlockedCount = useMemo(
    () => alvaItems.filter((a) => a.unlocked).length,
    [alvaItems],
  )
  const alvaLockedCount = alvaItems.length - alvaUnlockedCount
  const alvaFiltered = useMemo(() => {
    let base: PartnerGameAchievementItem[] = alvaItems
    if (alvaHasProgress) {
      if (filter === 'unlocked') base = alvaItems.filter((a) => a.unlocked)
      else if (filter === 'locked') base = alvaItems.filter((a) => !a.unlocked)
    }
    if (!normalizedSearch) return base
    return base.filter(
      (a) =>
        a.name.toLowerCase().includes(normalizedSearch) ||
        (a.description ?? '').toLowerCase().includes(normalizedSearch),
    )
  }, [alvaHasProgress, alvaItems, filter, normalizedSearch])

  const platformDisplay = (plat: string) => {
    const key = alvanistaPlatformKey(plat)
    return key ? t(key) : plat.toUpperCase()
  }

  const formatUnlockDate = (iso: string | null) => {
    if (!iso) return null
    const d = new Date(iso)
    if (Number.isNaN(d.getTime())) return null
    return d.toLocaleDateString(locale)
  }

  const renderSourceBar = () => {
    if (!showSourceSwitcher) return null
    return (
      <div className={s.sourceBar} data-testid="achievements-source-bar">
        <div className={s.pillGroup} role="tablist">
          <Button
            size="small"
            appearance={effectiveSource === 'ra' ? 'primary' : 'secondary'}
            onClick={() => {
              setSourceChoice('ra')
              setFilter('all')
              setSearchText('')
            }}
          >
            {t('achievements.sourceRaTab')}
          </Button>
          <Button
            size="small"
            appearance={effectiveSource === 'alvanista' ? 'primary' : 'secondary'}
            onClick={() => {
              setSourceChoice('alvanista')
              setFilter('all')
              setSearchText('')
            }}
          >
            {t('achievements.sourceAlvanistaTab')}
          </Button>
        </div>
        {effectiveSource === 'alvanista' && alvaFetchEnabled && (
          <Button
            size="small"
            appearance="subtle"
            icon={<ArrowClockwiseRegular />}
            disabled={alvaQuery.isFetching}
            onClick={() => void alvaQuery.refetch()}
          >
            {t('network.refresh')}
          </Button>
        )}
      </div>
    )
  }

  const renderAlvanistaContent = () => {
    if (!alvaConnected) {
      return (
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
          artAccent
          title={t('achievements.alvanistaGameNotConnectedTitle')}
          action={
            onNavigateAlvanistaSettings ? (
              <Button appearance="primary" onClick={onNavigateAlvanistaSettings}>
                {t('network.openProfileSettings')}
              </Button>
            ) : undefined
          }
        >
          {t('achievements.alvanistaGameNotConnectedHint')}
        </EmptyState>
      )
    }

    const alvaErr = alvaQuery.isError ? socialErrorCode(alvaQuery.error) : null
    if (!hasAlvaScope || alvaErr === 'needs_consent') {
      return (
        <>
          {alvaConnect.outcome && (
            <MessageBar intent="warning">
              <MessageBarBody>{t(`alvanista.${alvaConnect.outcome}`)}</MessageBarBody>
            </MessageBar>
          )}
          <EmptyState
            art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
            artAccent
            title={t('achievements.alvanistaGameNotConnectedTitle')}
            action={
              alvaConnect.connecting ? (
                <Button appearance="secondary" onClick={alvaConnect.cancel}>
                  {t('network.cancelConnect')}
                </Button>
              ) : (
                <Button appearance="primary" onClick={alvaConnect.connect}>
                  {t('achievements.alvanistaConnectButton')}
                </Button>
              )
            }
          >
            {alvaConnect.connecting
              ? t('network.connecting')
              : t('achievements.alvanistaConsentHint')}
          </EmptyState>
        </>
      )
    }

    if (!gameUuid) {
      return (
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
          artAccent
          title={t('achievements.alvanistaGameNotLinkedTitle')}
          action={
            onPickCatalogGame ? (
              <Button appearance="primary" onClick={onPickCatalogGame}>
                {t('catalog.pick.button')}
              </Button>
            ) : undefined
          }
        >
          {t('achievements.alvanistaGameNotLinkedHint')}
        </EmptyState>
      )
    }

    if (alvaQuery.isLoading) return <LoadingState />

    if (alvaQuery.isError) {
      return (
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
          artAccent
          title={t('game.tabs.achievements')}
          action={
            <Button appearance="secondary" onClick={() => void alvaQuery.refetch()}>
              {t('common.retry')}
            </Button>
          }
        >
          {t('achievements.alvanistaOfflineHint')}
        </EmptyState>
      )
    }

    const data = alvaQuery.data
    if (!data || data.achievements.length === 0) {
      return (
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
          artAccent
          title={t('game.tabs.achievements')}
        >
          {t('achievements.alvanistaGameEmpty')}
        </EmptyState>
      )
    }

    const activePlatform = data.platform ?? data.availablePlatforms[0] ?? null
    const ratio = data.total > 0 ? data.earned / data.total : 0
    const mastered = data.hasUserProgress && data.total > 0 && data.earned >= data.total
    const percentText = new Intl.NumberFormat(locale, { style: 'percent' }).format(
      Math.min(1, Math.max(0, ratio)),
    )

    return (
      <div className={s.root} data-testid="alvanista-game-achievements">
        {data.availablePlatforms.length > 1 && (
          <div className={s.sections} data-testid="alvanista-platform-pills">
            {data.availablePlatforms.map((plat) => (
              <Button
                key={plat}
                size="small"
                appearance={activePlatform === plat ? 'primary' : 'secondary'}
                onClick={() => {
                  setSelectedPlatformByGame({ gameId: gameUuid, platform: plat })
                  setFilter('all')
                }}
              >
                {platformDisplay(plat)}
              </Button>
            ))}
          </div>
        )}

        <div className={mergeClasses(s.summaryCard, compact && s.summaryCompact)}>
          <div className={s.summaryTop}>
            <div className={s.summaryMeta}>
              <div className={s.titleRow}>
                <Text weight="semibold" size={400}>
                  {data.gameTitle ?? t('game.tabs.achievements')}
                </Text>
                {activePlatform && (
                  <Badge appearance="tint" color="brand">
                    {platformDisplay(activePlatform)}
                  </Badge>
                )}
                {!data.hasUserProgress && (
                  <Badge appearance="outline" color="subtle">
                    {t('achievements.alvanistaCatalogOnlyBadge')}
                  </Badge>
                )}
                {mastered && (
                  <Badge appearance="filled" color="warning" icon={<TrophyFilled />}>
                    {t('achievementsHub.masteredBadge')}
                  </Badge>
                )}
              </div>
              <div className={s.progressMetaRow}>
                <Caption1 className={s.dim}>
                  {data.hasUserProgress
                    ? data.totalPoints > 0
                      ? t('achievements.alvanistaProgressSummaryPoints', {
                          unlocked: data.earned,
                          total: data.total,
                          unlockedPoints: data.earnedPoints,
                          totalPoints: data.totalPoints,
                        })
                      : t('achievements.alvanistaProgressSummary', {
                          unlocked: data.earned,
                          total: data.total,
                        })
                    : t('achievements.alvanistaCatalogCount', { total: data.total })}
                </Caption1>
                {data.hasUserProgress && data.total > 0 && (
                  <Caption1 className={s.percentLabel}>{percentText}</Caption1>
                )}
              </div>
            </div>
          </div>
          {data.hasUserProgress && data.total > 0 && (
            <ProgressBar
              thickness="large"
              value={Math.min(1, Math.max(0, ratio))}
              color={ratio >= 1 ? 'success' : 'brand'}
            />
          )}
        </div>

        {(data.hasUserProgress || (!compact && alvaItems.length >= 6)) && (
          <div className={s.toolbarRow}>
            {data.hasUserProgress ? (
              <div className={s.filters}>
                {(
                  [
                    { id: 'all', label: t('achievements.filterAll', { count: alvaItems.length }) },
                    {
                      id: 'locked',
                      label: t('achievements.filterLocked', { count: alvaLockedCount }),
                    },
                    {
                      id: 'unlocked',
                      label: t('achievements.filterUnlocked', { count: alvaUnlockedCount }),
                    },
                  ] as const
                ).map((f) => (
                  <Button
                    key={f.id}
                    size="small"
                    appearance={filter === f.id ? 'primary' : 'secondary'}
                    onClick={() => setFilter(f.id)}
                  >
                    {f.label}
                  </Button>
                ))}
              </div>
            ) : (
              <div />
            )}
            {!compact && alvaItems.length >= 6 && (
              <SearchBox
                appearance="filled-darker"
                size="small"
                data-local-search=""
                className={mergeClasses('reemu-list-search', s.searchBox)}
                value={searchText}
                placeholder={t('achievementsHub.searchAchievementsPlaceholder')}
                onChange={(_, d) => setSearchText(d.value)}
              />
            )}
          </div>
        )}

        {alvaFiltered.length === 0 ? (
          <Caption1 className={s.subtle}>{t('achievementsHub.noAchievementsFilterMatch')}</Caption1>
        ) : (
          <div className={s.list}>
            {alvaFiltered.map((ach) => {
              const rMeta = rarityMeta(ach.rarity)
              const unlockDate = formatUnlockDate(ach.unlockedAt)
              return (
                <div
                  key={ach.id}
                  className={mergeClasses(s.row, ach.unlocked && s.rowUnlocked)}
                >
                  {ach.iconUrl ? (
                    <img
                      className={mergeClasses(
                        s.achBadge,
                        data.hasUserProgress && !ach.unlocked && s.achBadgeLocked,
                        compact && s.achBadgeCompact,
                      )}
                      src={ach.iconUrl}
                      alt=""
                      loading="lazy"
                    />
                  ) : (
                    <span
                      className={mergeClasses(
                        s.achBadge,
                        compact && s.achBadgeCompact,
                        s.achPlaceholder,
                      )}
                      aria-hidden
                    >
                      {ach.unlocked ? (
                        <CheckmarkCircleFilled />
                      ) : data.hasUserProgress ? (
                        <LockClosedRegular />
                      ) : (
                        <TrophyRegular />
                      )}
                    </span>
                  )}

                  <div className={s.achBody}>
                    <div className={s.achHeader}>
                      <Body1>
                        <Text weight="semibold">{ach.name}</Text>
                      </Body1>
                      <div className={s.pills}>
                        {ach.points > 0 && (
                          <Badge appearance="tint" color={ach.unlocked ? 'success' : 'subtle'}>
                            {t('achievements.pointsShort', { points: ach.points })}
                          </Badge>
                        )}
                        {rMeta && (
                          <Badge appearance="tint" color={rMeta.color}>
                            {t(rMeta.key)}
                          </Badge>
                        )}
                        {ach.rarityPercentage != null && (
                          <Badge appearance="outline" color="subtle">
                            {t('achievements.rarityPercent', {
                              percent: ach.rarityPercentage,
                            })}
                          </Badge>
                        )}
                        {ach.unlocked && (
                          <Badge appearance="tint" color="success">
                            {unlockDate ?? t('achievements.unlockedLabel')}
                          </Badge>
                        )}
                      </div>
                    </div>
                    {ach.description && <Caption1 className={s.dim}>{ach.description}</Caption1>}
                  </div>
                </div>
              )
            })}
          </div>
        )}
      </div>
    )
  }

  if (effectiveSource === 'alvanista') {
    return (
      <div className={s.root}>
        {renderSourceBar()}
        {renderAlvanistaContent()}
      </div>
    )
  }

  if (raQuery.isLoading) {
    return (
      <div className={s.root}>
        {renderSourceBar()}
        <LoadingState />
      </div>
    )
  }

  if (raQuery.isError) {
    return (
      <div className={s.root}>
        {renderSourceBar()}
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
          artAccent
          title={t('game.tabs.achievements')}
          action={
            <Button appearance="secondary" onClick={() => void raQuery.refetch()}>
              {t('common.retry')}
            </Button>
          }
        >
          {raQuery.error instanceof Error ? raQuery.error.message : String(raQuery.error)}
        </EmptyState>
      </div>
    )
  }

  const view = raQuery.data
  if (!view || view.status === 'not_connected') {
    return (
      <div className={s.root}>
        {renderSourceBar()}
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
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
          {compact ? t('achievements.notConnectedPauseHint') : t('achievements.notConnectedHint')}
        </EmptyState>
      </div>
    )
  }

  if (view.status === 'unsupported_system') {
    return (
      <div className={s.root}>
        {renderSourceBar()}
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
          artAccent
          title={t('game.tabs.achievements')}
        >
          {t('achievements.unsupportedSystem')}
        </EmptyState>
      </div>
    )
  }

  if (view.status === 'unidentified' || view.status === 'incompatible_version') {
    const canSwitch = Boolean(view.compatibleRomId && onSelectRom && !compact)
    return (
      <div className={s.root}>
        {renderSourceBar()}
        <EmptyState
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '40px' }} />}
          artAccent
          title={
            view.status === 'incompatible_version'
              ? t('achievements.incompatibleVersionTitle')
              : t('game.tabs.achievements')
          }
          action={
            canSwitch && view.compatibleRomId ? (
              <Button appearance="primary" onClick={() => onSelectRom?.(view.compatibleRomId!)}>
                {t('achievements.switchCompatibleVersion')}
              </Button>
            ) : undefined
          }
        >
          {view.status === 'incompatible_version'
            ? t('achievements.incompatibleVersionHint')
            : t('achievements.unidentifiedGame')}
        </EmptyState>
      </div>
    )
  }

  const ratio = view.totalAchievements > 0 ? view.unlockedAchievements / view.totalAchievements : 0
  const mastered = view.totalAchievements > 0 && view.unlockedAchievements >= view.totalAchievements
  const percentText = new Intl.NumberFormat(locale, { style: 'percent' }).format(
    Math.min(1, Math.max(0, ratio)),
  )
  const effectiveSection: SectionMode =
    leaderboards.length === 0 ? 'achievements' : section

  return (
    <div className={s.root}>
      {renderSourceBar()}
      {view.hardcoreDowngraded && (
        <MessageBar intent="info">
          <MessageBarBody>{t('achievements.hardcorePendingApproval')}</MessageBarBody>
        </MessageBar>
      )}
      <div className={mergeClasses(s.summaryCard, compact && s.summaryCompact)}>
        <div className={s.summaryTop}>
          {view.badgeUrl && (
            <img
              className={mergeClasses(s.gameBadge, compact && s.gameBadgeCompact)}
              src={view.badgeUrl}
              alt=""
              loading="lazy"
            />
          )}
          <div className={s.summaryMeta}>
            <div className={s.titleRow}>
              <Text weight="semibold" size={400}>
                {view.title ?? t('game.tabs.achievements')}
              </Text>
              <Badge appearance="tint" color={view.hardcore ? 'warning' : 'brand'}>
                {view.hardcore ? t('achievements.badgeHardcore') : t('achievements.badgeSoftcore')}
              </Badge>
              {mastered && (
                <Badge appearance="filled" color="warning" icon={<TrophyFilled />}>
                  {t('achievementsHub.masteredBadge')}
                </Badge>
              )}
            </div>
            <div className={s.progressMetaRow}>
              <Caption1 className={s.dim}>
                {t('achievements.progressSummary', {
                  unlocked: view.unlockedAchievements,
                  total: view.totalAchievements,
                  unlockedPoints: view.unlockedPoints,
                  totalPoints: view.totalPoints,
                })}
              </Caption1>
              {view.totalAchievements > 0 && (
                <Caption1 className={s.percentLabel}>{percentText}</Caption1>
              )}
            </div>
            {view.playingLive && view.richPresence && (
              <div className={s.richPresenceRow} data-testid="ra-rich-presence">
                <Badge appearance="tint" color="success">
                  {t('achievements.richPresenceLabel')}
                </Badge>
                <Caption1>{view.richPresence}</Caption1>
              </div>
            )}
          </div>
        </div>
        {view.totalAchievements > 0 && (
          <ProgressBar
            thickness="large"
            value={Math.min(1, Math.max(0, ratio))}
            color={ratio >= 1 ? 'success' : 'brand'}
          />
        )}
      </div>

      {view.playingLive && (activeChallenges.length > 0 || activeTrackers.length > 0) && (
        <div className={s.liveStrip} data-testid="ra-live-indicators">
          {activeChallenges.map((ch) => (
            <div key={`ch-${ch.id}`} className={s.liveItem}>
              <div className={s.liveItemMain}>
                {ch.badgeUrl && (
                  <img className={s.challengeThumb} src={ch.badgeUrl} alt="" loading="lazy" />
                )}
                <Badge appearance="tint" color="warning">
                  {t('achievements.activeChallengeBadge')}
                </Badge>
                <Text weight="semibold">{ch.title}</Text>
              </div>
              <Badge appearance="tint" color="subtle">
                {t('achievements.pointsShort', { points: ch.points })}
              </Badge>
            </div>
          ))}
          {activeTrackers.map((tr) => (
            <div key={`tr-${tr.id}`} className={s.liveItem}>
              <div className={s.liveItemMain}>
                <Badge appearance="tint" color="brand">
                  {t('achievements.activeTrackerBadge')}
                </Badge>
              </div>
              <Text className={s.trackerValue}>{tr.display}</Text>
            </div>
          ))}
        </div>
      )}

      {leaderboards.length > 0 && (
        <div className={s.sections}>
          <Button
            size="small"
            appearance={effectiveSection === 'achievements' ? 'primary' : 'secondary'}
            onClick={() => setSection('achievements')}
          >
            {t('achievements.sectionAchievements', { count: raItems.length })}
          </Button>
          <Button
            size="small"
            appearance={effectiveSection === 'leaderboards' ? 'primary' : 'secondary'}
            onClick={() => setSection('leaderboards')}
          >
            {t('achievements.sectionLeaderboards', { count: leaderboards.length })}
          </Button>
        </div>
      )}

      {effectiveSection === 'leaderboards' ? (
        leaderboards.length === 0 ? (
          <Caption1 className={s.dim}>{t('achievements.emptyLeaderboards')}</Caption1>
        ) : (
          <div className={s.list} data-testid="ra-leaderboards-list">
            {leaderboards.map((lb) => {
              const stateBadge = leaderboardStateMeta(lb.state)
              return (
                <div key={lb.id} className={s.row}>
                  <div className={s.achBody}>
                    <div className={s.achHeader}>
                      <Body1>
                        <Text weight="semibold">{lb.title}</Text>
                      </Body1>
                      <div className={s.pills}>
                        {lb.trackerValue && (
                          <Badge
                            appearance={lb.state === 'tracking' ? 'filled' : 'tint'}
                            color="brand"
                          >
                            {lb.trackerValue}
                          </Badge>
                        )}
                        <Badge appearance="tint" color={stateBadge.color}>
                          {t(stateBadge.key)}
                        </Badge>
                        <Badge appearance="outline" color="subtle">
                          {t(leaderboardFormatKey(lb.format))}
                        </Badge>
                        {lb.lowerIsBetter && (
                          <Badge appearance="outline" color="subtle">
                            {t('achievements.leaderboardLowerBetter')}
                          </Badge>
                        )}
                      </div>
                    </div>
                    <Caption1 className={s.dim}>{lb.description}</Caption1>
                  </div>
                </div>
              )
            })}
          </div>
        )
      ) : raItems.length === 0 ? (
        <Caption1 className={s.dim}>{t('achievements.emptySet')}</Caption1>
      ) : (
        <>
          <div className={s.toolbarRow}>
            <div className={s.filters}>
              {(
                [
                  { id: 'all', label: t('achievements.filterAll', { count: raItems.length }) },
                  { id: 'locked', label: t('achievements.filterLocked', { count: raLockedCount }) },
                  {
                    id: 'unlocked',
                    label: t('achievements.filterUnlocked', { count: raUnlockedCount }),
                  },
                ] as const
              ).map((f) => (
                <Button
                  key={f.id}
                  size="small"
                  appearance={filter === f.id ? 'primary' : 'secondary'}
                  onClick={() => setFilter(f.id)}
                >
                  {f.label}
                </Button>
              ))}
            </div>
            {!compact && raItems.length >= 6 && (
              <SearchBox
                appearance="filled-darker"
                size="small"
                data-local-search=""
                className={mergeClasses('reemu-list-search', s.searchBox)}
                value={searchText}
                placeholder={t('achievementsHub.searchAchievementsPlaceholder')}
                onChange={(_, d) => setSearchText(d.value)}
              />
            )}
          </div>

          {raFiltered.length === 0 ? (
            <Caption1 className={s.subtle}>{t('achievementsHub.noAchievementsFilterMatch')}</Caption1>
          ) : (
            <div className={s.list}>
              {raFiltered.map((ach) => {
                const badgeSrc = ach.unlocked ? ach.badgeUrl : (ach.badgeLockedUrl ?? ach.badgeUrl)
                const kindBadge = kindBadgeMeta(ach.kind)
                return (
                  <div
                    key={ach.id}
                    className={mergeClasses(s.row, ach.unlocked && s.rowUnlocked)}
                  >
                    {badgeSrc ? (
                      <img
                        className={mergeClasses(
                          s.achBadge,
                          !ach.unlocked && s.achBadgeLocked,
                          compact && s.achBadgeCompact,
                        )}
                        src={badgeSrc}
                        alt=""
                        loading="lazy"
                      />
                    ) : (
                      <span
                        className={mergeClasses(
                          s.achBadge,
                          compact && s.achBadgeCompact,
                          s.achPlaceholder,
                        )}
                        aria-hidden
                      >
                        {ach.unlocked ? <CheckmarkCircleFilled /> : <LockClosedRegular />}
                      </span>
                    )}

                    <div className={s.achBody}>
                      <div className={s.achHeader}>
                        <Body1>
                          <Text weight="semibold">{ach.title}</Text>
                        </Body1>
                        <div className={s.pills}>
                          {!ach.unlocked && ach.measuredProgress && (
                            <Badge appearance="tint" color="brand">
                              {ach.measuredProgress}
                            </Badge>
                          )}
                          <Badge appearance="tint" color={ach.unlocked ? 'success' : 'subtle'}>
                            {t('achievements.pointsShort', { points: ach.points })}
                          </Badge>
                          {ach.unlockedHardcore && (
                            <Badge appearance="tint" color="warning">
                              {t('achievements.badgeHardcore')}
                            </Badge>
                          )}
                          {kindBadge && (
                            <Badge appearance="tint" color={kindBadge.color}>
                              {t(kindBadge.key)}
                            </Badge>
                          )}
                          {ach.unofficial && (
                            <Badge appearance="outline" color="subtle">
                              {t('achievements.badgeUnofficial')}
                            </Badge>
                          )}
                          {ach.unsupported && (
                            <Badge appearance="tint" color="danger">
                              {t('achievements.badgeUnsupported')}
                            </Badge>
                          )}
                        </div>
                      </div>
                      <Caption1 className={s.dim}>{ach.description}</Caption1>
                      {!ach.unlocked && ach.measuredProgress && (
                        <div className={s.measuredRow}>
                          <ProgressBar
                            style={{ flexGrow: 1 }}
                            value={Math.min(1, Math.max(0, ach.measuredPercent / 100))}
                          />
                          <Caption1 className={s.dim}>{ach.measuredProgress}</Caption1>
                        </div>
                      )}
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

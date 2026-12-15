import {
  Badge,
  Body1,
  Button,
  Caption1,
  MessageBar,
  MessageBarBody,
  SearchBox,
  Spinner,
  Text,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowClockwiseRegular,
  ChevronLeftRegular,
  ChevronRightRegular,
  OpenRegular,
  PeopleRegular,
  TrophyRegular,
} from '@fluentui/react-icons'
import { useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { EmptyState, LoadingState } from '../components/EmptyState'
import { FilterSwitch } from '../components/FilterSwitch'
import { useAlvanistaConnect } from '../hooks/useAlvanistaConnect'
import {
  RANKING_PLATFORMS,
  isKnownRankingPlatform,
  useAlvanistaRankings,
  useCompetitiveStatus,
} from '../hooks/useRankings'
import {
  alvanistaOpenSite,
  alvanistaOpenUser,
  type AlvanistaRankingPlatform,
  type AlvanistaRankingScope,
  type AlvanistaRankingWindow,
} from '../lib/tauri'
import { errorToast } from '../lib/toast'
import { usePodcastPlayerStore } from '../stores/usePodcastPlayerStore'
import { useToastStore } from '../stores/useToastStore'
import { useConsoleHubStyles } from '../styles/consoleHub'
import { usePagePanelStyles } from '../styles/pagePanel'

const PER_PAGE = 50

const useStyles = makeStyles({
  panel: { flexDirection: 'column' },
  header: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalM,
    flexShrink: 0,
    maxHeight: '55%',
    boxSizing: 'border-box',
    overflowY: 'auto',
    // 24 px em cima e dos lados, como o resto do card geral; embaixo, a
    // lista já começa com os 24 px do `pane` (os 4 px evitam a barra de
    // rolagem: os ícones dos botões passam 3 px da caixa).
    padding: `${tokens.spacingHorizontalXXL} ${tokens.spacingHorizontalXXL} ${tokens.spacingVerticalXS}`,
  },
  headerRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  summary: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
    color: tokens.colorNeutralForeground2,
    fontVariantNumeric: 'tabular-nums',
  },
  filters: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  search: { flex: '1 1 220px', minWidth: 'min(220px, 100%)' },
  pane: { minHeight: 0 },
  empty: { minHeight: '100%', paddingBlock: tokens.spacingVerticalXL, boxSizing: 'border-box' },
  list: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    listStyle: 'none',
    margin: 0,
    padding: 0,
  },
  rowCard: {
    justifyContent: 'space-between',
    backgroundColor: 'var(--reemuSurface2)',
  },
  rowSelf: {
    boxShadow: 'inset 0 0 0 2px var(--reemuBrandAccent)',
    backgroundImage:
      'linear-gradient(90deg, color-mix(in srgb, var(--reemuSurface2), var(--reemuBrandAccent) 16%) 0%, var(--reemuSurface2) 60%)',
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
    minWidth: '44px',
    height: '32px',
    paddingInline: '8px',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface3)',
    color: tokens.colorNeutralForeground1,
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
    width: '44px',
    height: '44px',
    borderRadius: tokens.borderRadiusCircular,
    objectFit: 'cover',
    flexShrink: 0,
    backgroundColor: 'var(--reemuSurface3)',
  },
  avatarInitial: {
    display: 'inline-flex',
    alignItems: 'center',
    justifyContent: 'center',
    width: '44px',
    height: '44px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface3)',
    color: tokens.colorNeutralForeground1,
    fontWeight: tokens.fontWeightSemibold,
    flexShrink: 0,
  },
  userCol: {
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
  rowRight: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    flexShrink: 0,
  },
  scoreText: {
    fontFamily: 'var(--reemuFontDisplay)',
    fontSize: '18px',
    fontWeight: tokens.fontWeightSemibold,
    fontVariantNumeric: 'tabular-nums',
    color: tokens.colorNeutralForeground1,
  },
  openIcon: {
    color: tokens.colorNeutralForeground3,
    fontSize: '16px',
  },
  pagination: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    gap: tokens.spacingHorizontalM,
    flexWrap: 'wrap',
    paddingTop: tokens.spacingVerticalS,
  },
})

function errorCodeOf(err: unknown): string {
  if (typeof err === 'string') return err
  if (err instanceof Error) return err.message
  return 'failed'
}

export function Rankings() {
  const { t, i18n } = useTranslation()
  const hub = useConsoleHubStyles()
  const s = useStyles()
  const panel = usePagePanelStyles()
  const paneRef = useRef<HTMLDivElement>(null)
  const hasPlayer = usePodcastPlayerStore((st) => st.track !== null)
  const navigate = useNavigate()
  const push = useToastStore((st) => st.push)
  const [searchParams, setSearchParams] = useSearchParams()
  const [page, setPage] = useState(1)
  const [search, setSearch] = useState('')
  const locale = i18n.resolvedLanguage ?? i18n.language

  const rawScope = searchParams.get('scope')
  const scope: AlvanistaRankingScope =
    rawScope === 'friends' || rawScope === 'platform' ? rawScope : 'global'
  const rawWindow = searchParams.get('window')
  const windowParam: AlvanistaRankingWindow = rawWindow === 'monthly' ? 'monthly' : 'alltime'
  const rawPlatform = searchParams.get('platform')
  const platform: AlvanistaRankingPlatform = isKnownRankingPlatform(rawPlatform)
    ? rawPlatform
    : 'retroachievements'

  const {
    status,
    connected,
    alvaParticipatesRankings,
    reemuRankingsEnabled,
    canShowAlvanistaRankings,
    prefsLoading,
    setRankingsEnabled,
  } = useCompetitiveStatus()

  const friendsConsent = useAlvanistaConnect({ scopes: ['friends:read'] })

  const rankingsQuery = useAlvanistaRankings({
    scope,
    window: windowParam,
    platform: scope === 'platform' ? platform : null,
    page,
    perPage: PER_PAGE,
    enabled: canShowAlvanistaRankings,
  })

  const updateFilter = (next: {
    scope?: AlvanistaRankingScope
    window?: AlvanistaRankingWindow
    platform?: AlvanistaRankingPlatform
  }) => {
    const targetScope = next.scope ?? scope
    const targetWindow = next.window ?? windowParam
    const targetPlatform = next.platform ?? platform
    const qs = new URLSearchParams()
    qs.set('scope', targetScope)
    qs.set('window', targetWindow)
    if (targetScope === 'platform') {
      qs.set('platform', targetPlatform)
    }
    setPage(1)
    setSearchParams(qs, { replace: true })
  }

  const errCode = rankingsQuery.isError ? errorCodeOf(rankingsQuery.error) : null
  const entries = useMemo(
    () => rankingsQuery.data?.entries ?? [],
    [rankingsQuery.data?.entries],
  )
  const normalizedSearch = search.trim().toLowerCase()
  const filteredEntries = useMemo(() => {
    if (!normalizedSearch) return entries
    return entries.filter((e) => e.username.toLowerCase().includes(normalizedSearch))
  }, [entries, normalizedSearch])

  useLayoutEffect(() => {
    if (paneRef.current) paneRef.current.scrollTop = 0
  }, [page, platform, scope, windowParam, normalizedSearch])

  const actions = (
    <div className={hub.topActions}>
      {connected && alvaParticipatesRankings && (
        <FilterSwitch
          checked={reemuRankingsEnabled}
          label={t('rankings.hideInReemuQuick')}
          onCheckedChange={(checked) =>
            setRankingsEnabled.mutate(checked, {
              onError: (e) => push(errorToast(e, 'saveChanges')),
            })
          }
        />
      )}
      {canShowAlvanistaRankings && (
        <Button
          appearance="secondary"
          className={hub.solidBtn}
          icon={<ArrowClockwiseRegular />}
          disabled={rankingsQuery.isFetching}
          onClick={() => void rankingsQuery.refetch()}
        >
          {t('network.refresh')}
        </Button>
      )}
      {connected && (
        <Button
          appearance="secondary"
          className={hub.solidBtn}
          icon={<OpenRegular />}
          onClick={() => void alvanistaOpenSite('rankings').catch(() => {})}
        >
          {t('rankings.openOnWeb')}
        </Button>
      )}
    </div>
  )

  let unavailable: ReactNode = null
  if (prefsLoading) {
    unavailable = <LoadingState />
  } else if (!connected) {
    unavailable = (
      <EmptyState
        onCard
        className={s.empty}
        size="large"
        art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
        artAccent
        title={t('rankings.notConnectedTitle')}
        action={
          <Button appearance="primary" onClick={() => navigate('/settings/perfil')}>
            {t('network.openProfileSettings')}
          </Button>
        }
      >
        {t('rankings.notConnectedHint')}
      </EmptyState>
    )
  } else if (!alvaParticipatesRankings || errCode === 'rankings_disabled') {
    unavailable = (
      <EmptyState
        onCard
        className={s.empty}
        size="large"
        art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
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
  } else if (!reemuRankingsEnabled) {
    unavailable = (
      <EmptyState
        onCard
        className={s.empty}
        size="large"
        art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
        artAccent
        title={t('rankings.locallyDisabledTitle')}
        action={
          <Button
            appearance="primary"
            onClick={() =>
              setRankingsEnabled.mutate(true, {
                onError: (e) => push(errorToast(e, 'saveChanges')),
              })
            }
          >
            {t('rankings.enableInReemuButton')}
          </Button>
        }
      >
        {t('rankings.locallyDisabledHint')}
      </EmptyState>
    )
  }

  const yourPos = rankingsQuery.data?.yourPosition
  const displayRank =
    yourPos?.rank != null
      ? yourPos.rankApproximate
        ? t('rankings.yourRankApprox', { rank: yourPos.rank.toLocaleString(locale) })
        : t('rankings.yourRankValue', { rank: yourPos.rank.toLocaleString(locale) })
      : t('rankings.unranked')
  const displayScore =
    yourPos?.score != null ? yourPos.score.toLocaleString(locale) : '0'
  const displayLevel =
    yourPos?.level ?? status?.card?.identity?.level ?? null

  const activeScopeLabel =
    scope === 'global'
      ? t('rankings.scopes.global')
      : scope === 'friends'
        ? t('rankings.scopes.friends')
        : t(`rankings.platforms.${platform}`)

  const selfUsernameLower = status?.username?.toLowerCase() ?? ''

  const filters = (
    <div className={s.filters}>
      <SearchBox
        data-local-search=""
        aria-label={t('rankings.searchPlaceholder')}
        appearance="filled-darker"
        className={s.search}
        placeholder={t('rankings.searchPlaceholder')}
        value={search}
        onChange={(_, d) => setSearch(d.value)}
      />
      <div className={hub.scopeGroup} role="group" aria-label={t('rankings.activeWindowLabel')}>
        {(['alltime', 'monthly'] as const).map((w) => (
          <Button
            key={w}
            size="medium"
            appearance={windowParam === w ? 'primary' : 'secondary'}
            aria-pressed={windowParam === w}
            onClick={() => updateFilter({ window: w })}
          >
            {t(`rankings.windows.${w}`)}
          </Button>
        ))}
      </div>
      <div className={hub.scopeGroup} role="group" aria-label={t('rankings.title')}>
        <Button
          size="medium"
          appearance={scope === 'global' ? 'primary' : 'secondary'}
          aria-pressed={scope === 'global'}
          onClick={() => updateFilter({ scope: 'global' })}
        >
          {t('rankings.scopes.global')}
        </Button>
        <Button
          size="medium"
          appearance={scope === 'friends' ? 'primary' : 'secondary'}
          aria-pressed={scope === 'friends'}
          icon={<PeopleRegular />}
          onClick={() => updateFilter({ scope: 'friends' })}
        >
          {t('rankings.scopes.friends')}
        </Button>
        {RANKING_PLATFORMS.map((p) => {
          const active = scope === 'platform' && platform === p
          return (
            <Button
              key={p}
              size="medium"
              appearance={active ? 'primary' : 'secondary'}
              aria-pressed={active}
              onClick={() => updateFilter({ scope: 'platform', platform: p })}
            >
              {t(`rankings.platforms.${p}`)}
            </Button>
          )
        })}
      </div>
    </div>
  )

  const board = (
    <>
      {friendsConsent.outcome && (
        <MessageBar intent="warning">
          <MessageBarBody>{t(`alvanista.${friendsConsent.outcome}`)}</MessageBarBody>
        </MessageBar>
      )}

      {rankingsQuery.isLoading ? (
        <LoadingState />
      ) : errCode === 'needs_consent' && scope === 'friends' ? (
        <EmptyState
          onCard
          art={<PeopleRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '42px' }} />}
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
      ) : rankingsQuery.isError ? (
        <EmptyState
          onCard
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '42px' }} />}
          artAccent
          title={t('rankings.title')}
          action={
            <Button appearance="primary" onClick={() => void rankingsQuery.refetch()}>
              {t('network.retry')}
            </Button>
          }
        >
          {t('rankings.offlineHint')}
        </EmptyState>
      ) : entries.length === 0 ? (
        <EmptyState
          onCard
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '42px' }} />}
          artAccent
          title={activeScopeLabel}
        >
          {scope === 'friends' ? t('rankings.emptyFriendsBoard') : t('rankings.emptyBoard')}
        </EmptyState>
      ) : filteredEntries.length === 0 ? (
        <EmptyState
          onCard
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)', fontSize: '42px' }} />}
          artAccent
          title={t('rankings.noSearchMatches', { query: search.trim() })}
          action={
            <Button appearance="secondary" onClick={() => setSearch('')}>
              {t('rankings.clearSearch')}
            </Button>
          }
        />
      ) : (
        <>
          <ol className={s.list} role="list" data-testid="rankings-entries">
            {filteredEntries.map((entry) => {
              const isSelf =
                Boolean(selfUsernameLower) &&
                entry.username.toLowerCase() === selfUsernameLower
              const rankClass =
                entry.rank === 1
                  ? s.rankGold
                  : entry.rank === 2
                    ? s.rankSilver
                    : entry.rank === 3
                      ? s.rankBronze
                      : undefined
              return (
                <li key={`${entry.id}-${entry.rank}`}>
                  <button
                    type="button"
                    className={mergeClasses(
                      hub.interactiveCard,
                      s.rowCard,
                      isSelf && s.rowSelf,
                    )}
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
                      <div className={s.userCol}>
                        <div className={s.userLine}>
                          <Body1 className={s.username}>{entry.username}</Body1>
                          {isSelf && (
                            <Badge appearance="filled" color="brand">
                              {t('rankings.youBadge')}
                            </Badge>
                          )}
                          <span className={hub.surfacePill}>
                            {t('rankings.levelPill', { level: entry.level })}
                          </span>
                        </div>
                      </div>
                    </div>
                    <div className={s.rowRight}>
                      <Text className={s.scoreText}>
                        {t('rankings.xpUnit', { score: entry.score.toLocaleString(locale) })}
                      </Text>
                      <OpenRegular className={s.openIcon} aria-hidden />
                    </div>
                  </button>
                </li>
              )
            })}
          </ol>

          {(page > 1 || rankingsQuery.data?.hasMore) && (
            <div className={s.pagination}>
              <Button
                appearance="secondary"
                className={hub.solidBtn}
                icon={<ChevronLeftRegular />}
                disabled={page <= 1 || rankingsQuery.isFetching}
                onClick={() => setPage((p) => Math.max(1, p - 1))}
              >
                {t('rankings.prevPage')}
              </Button>
              <Caption1>{t('rankings.pageIndicator', { page })}</Caption1>
              <Button
                appearance="secondary"
                className={hub.solidBtn}
                icon={<ChevronRightRegular />}
                iconPosition="after"
                disabled={!rankingsQuery.data?.hasMore || rankingsQuery.isFetching}
                onClick={() => setPage((p) => p + 1)}
              >
                {t('rankings.nextPage')}
              </Button>
            </div>
          )}
        </>
      )}
    </>
  )

  return (
    <div className={panel.root} data-testid="rankings-screen">
      <div className={panel.page}>
        <h1 className={mergeClasses(panel.title, 'reemu-on-wallpaper')}>{t('rankings.title')}</h1>
        <div className={mergeClasses(panel.card, s.panel)}>
          {!prefsLoading && connected && (
            <header className={s.header}>
              <div className={s.headerRow}>
                {!unavailable && (
                  <div className={s.summary}>
                    <Text weight="semibold">{t('rankings.yourRankLabel')} {displayRank}</Text>
                    <Text>{t('rankings.xpUnit', { score: displayScore })}</Text>
                    {displayLevel != null && <Text>{t('rankings.levelPill', { level: displayLevel })}</Text>}
                  </div>
                )}
                {actions}
              </div>
              {!unavailable && filters}
            </header>
          )}
          <div
            ref={paneRef}
            className={mergeClasses(panel.pane, s.pane, hasPlayer && panel.paneWithPlayer)}
          >
            {unavailable ?? board}
          </div>
        </div>
      </div>
    </div>
  )
}

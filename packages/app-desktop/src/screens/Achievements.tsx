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
  ProgressBar,
  SearchBox,
  Tab,
  TabList,
  Text,
  Title2,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowSortRegular,
  ArrowClockwiseRegular,
  ChevronLeftRegular,
  ChevronRightRegular,
  ClockRegular,
  DismissRegular,
  FilterRegular,
  GamesRegular,
  HeartFilled,
  SettingsRegular,
  TrophyFilled,
  TrophyRegular,
} from '@fluentui/react-icons'
import { useQueries, useQuery, useQueryClient } from '@tanstack/react-query'
import { useId, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router-dom'
import { EmptyState, LoadingState } from '../components/EmptyState'
import { FullscreenDialog } from '../components/FullscreenDialog'
import { GameAchievementsPanel } from '../components/GameAchievementsPanel'
import { SearchChip } from '../components/SearchChip'
import { SectionHeader } from '../components/SectionHeader'
import { useAlvanistaConnect } from '../hooks/useAlvanistaConnect'
import { ALVANISTA_CACHED_KEY } from '../hooks/useEffectiveProfile'
import { RA_STATUS_KEY, raGameKey } from '../hooks/useRetroAchievements'
import { socialErrorCode, useAlvanistaAchievements } from '../hooks/useSocial'
import {
  curateAchievementLibrary,
  sortAchievementGames,
  type AchievementScopeFilter,
  type AchievementSortMode,
  type CachedAchievementProgress,
} from '../lib/achievementsCatalog'
import { platformLabel } from '../lib/platform'
import { formatPlayTime } from '../lib/playTime'
import { formatCardGroupBadge, type GroupedRomEntry } from '../lib/romGrouping'
import {
  alvanistaCachedStatus,
  listRoms,
  raGameAchievements,
  raStatus,
  type RaGameView,
} from '../lib/tauri'
import { usePodcastPlayerStore } from '../stores/usePodcastPlayerStore'
import { useSearchStore } from '../stores/useSearchStore'
import { usePagePanelStyles } from '../styles/pagePanel'
import { useBrowseStyles, useTabStyles } from '../styles/xbox'
import { pickText } from './profile/profileData'

const PAGE_SIZE = 24
const SPOTLIGHT_QUERY_LIMIT = 8
const SPOTLIGHT_DISPLAY_LIMIT = 6
const GAME_ACHIEVEMENTS_STALE_MS = 2 * 60 * 1000

const SORT_KEYS: readonly AchievementSortMode[] = ['activity', 'title', 'playtime', 'recent']

const useStyles = makeStyles({
  panel: { flexDirection: 'column' },
  header: {
    flexShrink: 0,
    // 24 px em cima e dos lados, como o resto do card geral; embaixo, a
    // lista já começa com os 24 px do `pane` (os 4 px evitam a barra de
    // rolagem: os ícones dos botões passam 3 px da caixa).
    padding: `${tokens.spacingHorizontalXXL} ${tokens.spacingHorizontalXXL} ${tokens.spacingVerticalXS}`,
  },
  pane: {
    minHeight: 0,
  },
  content: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXL,
    minHeight: '100%',
  },
  empty: {
    flexGrow: 1,
    minHeight: 0,
    paddingBlock: tokens.spacingVerticalXL,
  },
  solidBtn: {
    backgroundColor: `${tokens.colorNeutralBackground2} !important`,
    border: `1px solid ${tokens.colorNeutralBackground2} !important`,
    color: `${tokens.colorNeutralForeground1} !important`,
    ':hover': {
      backgroundColor: `${tokens.colorNeutralBackground2Hover} !important`,
      border: `1px solid ${tokens.colorNeutralBackground2Hover} !important`,
    },
    ':active': {
      backgroundColor: `${tokens.colorNeutralBackground2Pressed} !important`,
    },
  },
  tabsAligned: {
    marginLeft: 0,
    flexWrap: 'wrap',
  },
  heroCard: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalL,
    padding: tokens.spacingHorizontalXL,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface2)',
    backgroundImage:
      'linear-gradient(135deg, color-mix(in srgb, var(--reemuSurface2), var(--reemuBrandAccent) 22%) 0%, var(--reemuSurface2) 58%)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  heroHeader: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalL,
  },
  identity: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalL,
    minWidth: 0,
  },
  avatar: {
    width: '72px',
    height: '72px',
    borderRadius: tokens.borderRadiusCircular,
    objectFit: 'cover',
    flexShrink: 0,
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: '0 0 0 2px var(--reemuBrandAccent)',
  },
  avatarFallback: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    width: '72px',
    height: '72px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface2)',
    color: 'var(--reemuBrandAccent)',
    boxShadow: '0 0 0 2px var(--reemuBrandAccent)',
    fontSize: '32px',
    flexShrink: 0,
  },
  meta: {
    display: 'flex',
    flexDirection: 'column',
    gap: '6px',
    minWidth: 0,
  },
  titleLine: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  modePill: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '6px',
    padding: '3px 10px',
    borderRadius: tokens.borderRadiusCircular,
    fontSize: '12px',
    fontWeight: tokens.fontWeightSemibold,
    backgroundColor: 'var(--reemuSurface3)',
    color: tokens.colorNeutralForeground1,
  },
  modePillHardcore: {
    backgroundColor: tokens.colorPaletteMarigoldBackground2,
    color: tokens.colorNeutralForeground1,
  },
  statsGrid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(4, minmax(0, 1fr))',
    gap: tokens.spacingHorizontalM,
    paddingTop: tokens.spacingVerticalM,
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
    '@media (max-width: 860px)': {
      gridTemplateColumns: 'repeat(2, minmax(0, 1fr))',
    },
  },
  statItem: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
    minWidth: 0,
  },
  statValueRow: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '6px',
    fontSize: '24px',
    fontFamily: 'var(--reemuFontDisplay)',
    fontWeight: tokens.fontWeightSemibold,
    lineHeight: 1.2,
    fontVariantNumeric: 'tabular-nums',
  },
  statAccentIcon: {
    color: 'var(--reemuBrandAccent)',
    fontSize: '20px',
    flexShrink: 0,
  },
  statLabel: {
    color: tokens.colorNeutralForeground2,
    fontSize: '12.5px',
  },
  section: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalM,
  },
  toolbar: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: '10px',
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  searchBox: {
    minWidth: 'min(220px, 100%)',
    maxWidth: '320px',
    flexGrow: 1,
  },
  scopeGroup: {
    display: 'inline-flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: '6px',
  },
  menuPopover: {
    overflowY: 'auto',
    maxHeight: '65vh',
  },
  radioMenuList: {
    '& .fui-MenuItemRadio__content': {
      order: 1,
      textAlign: 'left',
    },
    '& .fui-MenuItemRadio__checkmark': {
      order: 2,
    },
  },
  spotlightGrid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fill, minmax(min(340px, 100%), 1fr))',
    gap: tokens.spacingHorizontalM,
  },
  grid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fill, minmax(min(320px, 100%), 1fr))',
    gap: tokens.spacingHorizontalM,
  },
  gameCard: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    width: '100%',
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    border: 'none',
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    color: tokens.colorNeutralForeground1,
    textAlign: 'left',
    cursor: 'pointer',
    fontFamily: tokens.fontFamilyBase,
    transitionProperty: 'background-color',
    transitionDuration: tokens.durationFast,
    ':hover': {
      backgroundColor: 'var(--reemuSurface2Hover)',
    },
    ':focus-visible': {
      backgroundColor: 'var(--reemuSurface2Hover)',
    },
    ':active': {
      backgroundColor: 'var(--reemuSurface2Pressed)',
    },
  },
  coverWrap: {
    position: 'relative',
    width: '64px',
    height: '64px',
    borderRadius: tokens.borderRadiusSmall,
    overflow: 'hidden',
    flexShrink: 0,
    display: 'grid',
    placeItems: 'center',
    backgroundColor: 'var(--reemuSurface2)',
    color: tokens.colorNeutralForeground3,
    fontSize: '24px',
  },
  coverWrapSpotlight: {
    width: '72px',
    height: '72px',
  },
  coverImg: {
    position: 'absolute',
    inset: 0,
    width: '100%',
    height: '100%',
    objectFit: 'cover',
  },
  favDot: {
    position: 'absolute',
    top: '4px',
    right: '4px',
    width: '18px',
    height: '18px',
    borderRadius: tokens.borderRadiusCircular,
    display: 'grid',
    placeItems: 'center',
    backgroundColor: 'var(--reemuPage)',
    color: 'var(--reemuBrandAccent)',
    fontSize: '11px',
  },
  cardBody: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    minWidth: 0,
    flexGrow: 1,
  },
  cardTitle: {
    fontSize: '15px',
    lineHeight: '20px',
    fontWeight: tokens.fontWeightSemibold,
    color: tokens.colorNeutralForeground1,
    display: '-webkit-box',
    WebkitLineClamp: 2,
    WebkitBoxOrient: 'vertical',
    overflow: 'hidden',
    overflowWrap: 'anywhere',
  },
  cardMetaRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: '6px 10px',
    color: tokens.colorNeutralForeground2,
    fontSize: '12.5px',
  },
  platformPill: {
    display: 'inline-flex',
    alignItems: 'center',
    padding: '1px 8px',
    borderRadius: tokens.borderRadiusSmall,
    backgroundColor: 'var(--reemuSurface2)',
    color: tokens.colorNeutralForeground1,
    fontSize: '12px',
    fontWeight: tokens.fontWeightSemibold,
    whiteSpace: 'nowrap',
  },
  metaInline: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '4px',
    whiteSpace: 'nowrap',
    fontVariantNumeric: 'tabular-nums',
  },
  progressWrap: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    marginTop: '2px',
  },
  progressStatsRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '8px',
    fontSize: '12px',
    color: tokens.colorNeutralForeground2,
    fontVariantNumeric: 'tabular-nums',
  },
  cardTrailing: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    flexShrink: 0,
    color: tokens.colorNeutralForeground3,
    fontSize: '18px',
  },
  masteredTrailing: {
    color: 'var(--reemuBrandAccent)',
    fontSize: '20px',
  },
  paginationRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
    paddingTop: tokens.spacingVerticalS,
  },
  pageLabel: {
    padding: '6px 14px',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    color: tokens.colorNeutralForeground1,
    fontSize: '13px',
    fontVariantNumeric: 'tabular-nums',
  },
  achRow: {
    display: 'flex',
    alignItems: 'flex-start',
    gap: tokens.spacingHorizontalM,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  achIcon: {
    width: '52px',
    height: '52px',
    borderRadius: tokens.borderRadiusSmall,
    objectFit: 'cover',
    flexShrink: 0,
    backgroundColor: 'var(--reemuSurface2)',
  },
  achFallback: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    width: '52px',
    height: '52px',
    borderRadius: tokens.borderRadiusSmall,
    backgroundColor: 'var(--reemuSurface2)',
    color: 'var(--reemuBrandAccent)',
    fontSize: '22px',
    flexShrink: 0,
  },
  achInfo: {
    display: 'flex',
    flexDirection: 'column',
    minWidth: 0,
    flexGrow: 1,
    gap: '4px',
  },
  achTopLine: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalS,
  },
  achDesc: {
    color: tokens.colorNeutralForeground2,
    display: '-webkit-box',
    WebkitLineClamp: 2,
    WebkitBoxOrient: 'vertical',
    overflow: 'hidden',
  },
  dim: {
    color: tokens.colorNeutralForeground2,
  },
  subtle: {
    color: tokens.colorNeutralForeground3,
  },
})

function sourceLabel(src: string, gasLabel: string): string {
  switch (src.toLowerCase()) {
    case 'steam':
      return 'Steam'
    case 'psn':
    case 'playstation':
      return 'PlayStation'
    case 'xbox':
      return 'Xbox'
    case 'retroachievements':
      return 'RetroAchievements'
    case 'gas':
      return gasLabel
    default:
      return src
  }
}

function toCachedProgress(view: RaGameView | undefined): CachedAchievementProgress | undefined {
  if (!view || view.status !== 'loaded' || view.totalAchievements <= 0) return undefined
  return {
    unlocked: view.unlockedAchievements,
    total: view.totalAchievements,
    unlockedPoints: view.unlockedPoints,
    totalPoints: view.totalPoints,
    badgeUrl: view.badgeUrl,
  }
}

function AchievementGameCard({
  rom,
  progress,
  spotlight = false,
  locale,
  onSelect,
}: {
  rom: GroupedRomEntry
  progress?: CachedAchievementProgress
  spotlight?: boolean
  locale: string
  onSelect: (rom: GroupedRomEntry, trigger: HTMLButtonElement) => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const [brokenImg, setBrokenImg] = useState<string | null>(null)

  const artSrc = useMemo(() => {
    const candidates = [rom.boxart, progress?.badgeUrl].filter(
      (u): u is string => Boolean(u && u !== brokenImg),
    )
    return candidates[0] ?? null
  }, [rom.boxart, progress?.badgeUrl, brokenImg])

  const platform = platformLabel(rom.systemId)
  const groupBadge = formatCardGroupBadge(rom, t)
  const fraction = progress && progress.total > 0 ? progress.unlocked / progress.total : 0
  const mastered = Boolean(progress && progress.total > 0 && progress.unlocked >= progress.total)
  const percentText = progress
    ? new Intl.NumberFormat(locale, { style: 'percent' }).format(Math.min(1, Math.max(0, fraction)))
    : null

  return (
    <button
      type="button"
      className={s.gameCard}
      data-testid={`achievement-game-card-${rom.id}`}
      aria-label={t('achievementsHub.cardAriaLabel', { title: rom.title, platform })}
      onClick={(e) => onSelect(rom, e.currentTarget)}
    >
      <span className={mergeClasses(s.coverWrap, spotlight && s.coverWrapSpotlight)} aria-hidden>
        <GamesRegular />
        {artSrc && (
          <img
            key={artSrc}
            className={s.coverImg}
            src={artSrc}
            alt=""
            loading="lazy"
            onError={() => setBrokenImg(artSrc)}
          />
        )}
        {rom.isFavorite && (
          <span className={s.favDot}>
            <HeartFilled />
          </span>
        )}
      </span>

      <span className={s.cardBody}>
        <span className={s.cardTitle}>{rom.title}</span>
        <span className={s.cardMetaRow}>
          <span className={s.platformPill}>{platform}</span>
          {groupBadge && <span>{groupBadge}</span>}
          {rom.playTimeSecs > 0 && (
            <span className={s.metaInline}>
              <ClockRegular aria-hidden />
              {formatPlayTime(rom.playTimeSecs)}
            </span>
          )}
          {mastered && (
            <Badge appearance="filled" color="warning" size="small">
              {t('achievementsHub.masteredBadge')}
            </Badge>
          )}
        </span>

        {progress && (
          <span className={s.progressWrap}>
            <ProgressBar
              value={Math.min(1, Math.max(0, fraction))}
              color={mastered ? 'success' : 'brand'}
            />
            <span className={s.progressStatsRow}>
              <span className={s.metaInline}>
                <TrophyRegular aria-hidden />
                {t('achievementsHub.progressCount', {
                  unlocked: progress.unlocked,
                  total: progress.total,
                })}
                {progress.totalPoints > 0 &&
                  ` · ${t('achievements.pointsShort', { points: progress.unlockedPoints })}`}
              </span>
              {percentText && <span>{percentText}</span>}
            </span>
          </span>
        )}
      </span>

      <span className={mergeClasses(s.cardTrailing, mastered && s.masteredTrailing)} aria-hidden>
        {mastered ? <TrophyFilled /> : <ChevronRightRegular />}
      </span>
    </button>
  )
}

/** Conquistas do jogador (`/conquistas`): RetroAchievements local + visão multiplataforma do Alvanista (D170). */
export function Achievements() {
  const { t, i18n } = useTranslation()
  const panel = usePagePanelStyles()
  const s = useStyles()
  const b = useBrowseStyles()
  const tb = useTabStyles()
  const navigate = useNavigate()
  const qc = useQueryClient()
  const hasPlayer = usePodcastPlayerStore((st) => st.track !== null)
  const panelId = useId()

  const [tab, setTab] = useState<'ra' | 'alvanista'>('ra')
  const [localQuery, setLocalQuery] = useState('')
  const [platform, setPlatform] = useState('all')
  const [scope, setScope] = useState<AchievementScopeFilter>('all')
  const [sort, setSort] = useState<AchievementSortMode>('activity')
  const [pageState, setPageState] = useState<{ filterKey: string; page: number }>({
    filterKey: '',
    page: 1,
  })
  const [selectedRomId, setSelectedRomId] = useState<string | null>(null)
  const [alvaPlatformFilter, setAlvaPlatformFilter] = useState<string>('all')
  const [alvaSearch, setAlvaSearch] = useState('')
  const lastTriggerRef = useRef<HTMLButtonElement | null>(null)

  const globalQuery = useSearchStore((st) => st.query)
  const setGlobalQuery = useSearchStore((st) => st.setQuery)

  const status = useQuery({
    queryKey: RA_STATUS_KEY,
    queryFn: raStatus,
    retry: false,
  })
  const alva = useQuery({
    queryKey: ALVANISTA_CACHED_KEY,
    queryFn: alvanistaCachedStatus,
    retry: false,
  })
  const alvaConnected = Boolean(alva.data?.connected && !alva.data?.ended)
  const hasAlvaScope = Boolean(alva.data?.scopes?.includes('achievements:read'))

  const { connect, cancel, connecting } = useAlvanistaConnect({
    scopes: ['achievements:read'],
  })

  const alvaAch = useAlvanistaAchievements(
    alvaConnected && hasAlvaScope && tab === 'alvanista',
  )
  const alvaErr = alvaAch.isError ? socialErrorCode(alvaAch.error) : null
  const alvaNeedsConsent = !hasAlvaScope || alvaErr === 'needs_consent'

  const roms = useQuery({
    queryKey: ['roms'],
    queryFn: listRoms,
    enabled: Boolean(status.data?.connected) && tab === 'ra',
    retry: false,
  })

  const locale = i18n.resolvedLanguage ?? i18n.language
  const formatNumber = useMemo(() => new Intl.NumberFormat(locale), [locale])

  const curatedGames = useMemo(
    () => curateAchievementLibrary(roms.data ?? [], locale),
    [roms.data, locale],
  )

  const playedGames = useMemo(
    () =>
      curatedGames
        .filter((r) => r.lastPlayedAt != null || r.playTimeSecs > 0)
        .sort((x, y) => {
          const lp = (y.lastPlayedAt ?? 0) - (x.lastPlayedAt ?? 0)
          if (lp !== 0) return lp
          return y.playTimeSecs - x.playTimeSecs
        }),
    [curatedGames],
  )

  const spotlightTargets = useMemo(
    () => playedGames.slice(0, SPOTLIGHT_QUERY_LIMIT),
    [playedGames],
  )

  const spotlightQueries = useQueries({
    queries:
      status.data?.connected && tab === 'ra'
        ? spotlightTargets.map((rom) => ({
            queryKey: raGameKey(rom.id),
            queryFn: () => raGameAchievements(rom.id),
            staleTime: GAME_ACHIEVEMENTS_STALE_MS,
            refetchOnWindowFocus: false,
            retry: false,
          }))
        : [],
  })

  // Mapa reativo de progresso combinando as queries dos jogos jogados + cache do QueryClient.
  const progressByRomId = new Map<string, CachedAchievementProgress>()
  spotlightTargets.forEach((rom, idx) => {
    const p = toCachedProgress(spotlightQueries[idx]?.data)
    if (p) progressByRomId.set(rom.id, p)
  })
  if (selectedRomId && !progressByRomId.has(selectedRomId)) {
    const p = toCachedProgress(qc.getQueryData<RaGameView>(raGameKey(selectedRomId)))
    if (p) progressByRomId.set(selectedRomId, p)
  }
  for (const rom of curatedGames) {
    if (progressByRomId.has(rom.id)) continue
    const cached = qc.getQueryData<RaGameView>(raGameKey(rom.id))
    const p = toCachedProgress(cached)
    if (p) progressByRomId.set(rom.id, p)
  }

  const platformCounts = useMemo(() => {
    const counts = new Map<string, number>()
    for (const r of curatedGames) {
      counts.set(r.systemId, (counts.get(r.systemId) ?? 0) + 1)
    }
    return [...counts.entries()].sort(([a], [b]) =>
      platformLabel(a).localeCompare(platformLabel(b), locale),
    )
  }, [curatedGames, locale])

  const effectiveSearch = (localQuery.trim() || globalQuery.trim()).toLowerCase()
  const filterKey = `${effectiveSearch}|${platform}|${scope}|${sort}`
  const hasActiveFilters =
    effectiveSearch.length > 0 || platform !== 'all' || scope !== 'all'

  const filteredGames = sortAchievementGames(
    curatedGames.filter((rom) => {
      if (platform !== 'all' && rom.systemId !== platform) return false
      if (scope === 'played' && rom.lastPlayedAt == null && rom.playTimeSecs <= 0) return false
      if (scope === 'favorites' && !rom.isFavorite) return false
      if (effectiveSearch) {
        const hay = `${rom.title} ${platformLabel(rom.systemId)}`.toLowerCase()
        if (!hay.includes(effectiveSearch)) return false
      }
      return true
    }),
    sort,
    locale,
    progressByRomId,
  )

  const totalPages = Math.max(1, Math.ceil(filteredGames.length / PAGE_SIZE))
  const rawPage = pageState.filterKey === filterKey ? pageState.page : 1
  const safePage = Math.min(rawPage, totalPages)
  const setPage = (next: number) => {
    setPageState({ filterKey, page: next })
  }
  const startIdx = (safePage - 1) * PAGE_SIZE
  const pagedGames = filteredGames.slice(startIdx, startIdx + PAGE_SIZE)

  const spotlightGames = sortAchievementGames(
    spotlightTargets,
    'activity',
    locale,
    progressByRomId,
  ).slice(0, SPOTLIGHT_DISPLAY_LIMIT)

  const selectedRom = useMemo(() => {
    if (!selectedRomId) return null
    const inCurated = curatedGames.find((r) => r.id === selectedRomId)
    if (inCurated) return inCurated
    const inRaw = (roms.data ?? []).find((r) => r.id === selectedRomId)
    if (!inRaw) return null
    return {
      ...inRaw,
      variants: [inRaw],
      regionBadges: [],
    } satisfies GroupedRomEntry
  }, [curatedGames, roms.data, selectedRomId])

  const openGameInspector = (rom: GroupedRomEntry, trigger: HTMLButtonElement) => {
    lastTriggerRef.current = trigger
    setSelectedRomId(rom.id)
  }

  const closeGameInspector = () => {
    setSelectedRomId(null)
    requestAnimationFrame(() => {
      lastTriggerRef.current?.focus({ preventScroll: true })
    })
  }

  const resetAllFilters = () => {
    setLocalQuery('')
    if (globalQuery) setGlobalQuery('')
    setPlatform('all')
    setScope('all')
    setSort('activity')
    setPage(1)
  }

  const renderRetroAchievements = () => {
    if (status.isLoading) return <LoadingState />

    if (!status.data?.connected) {
      return (
        <EmptyState
          onCard
          size="large"
          className={s.empty}
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
          artAccent
          title={t('achievements.notConnectedTitle')}
          action={
            <Button appearance="primary" onClick={() => navigate('/settings/conquistas')}>
              {t('achievements.openSettings')}
            </Button>
          }
        >
          {t('achievements.profileEmptyHint')}
        </EmptyState>
      )
    }

    const st = status.data
    const modeText = !st.enabled
      ? t('achievementsHub.modePaused')
      : st.hardcore
        ? t('achievementsHub.modeActiveHardcore')
        : t('achievementsHub.modeActiveSoftcore')

    return (
      <>
        <section className={s.heroCard} data-testid="ra-hero-card">
          <div className={s.heroHeader}>
            <div className={s.identity}>
              {st.avatarUrl ? (
                <img className={s.avatar} src={st.avatarUrl} alt="" />
              ) : (
                <span className={s.avatarFallback} aria-hidden>
                  <TrophyRegular />
                </span>
              )}
              <div className={s.meta}>
                <div className={s.titleLine}>
                  <Title2>{st.displayName ?? st.username}</Title2>
                  <span
                    className={mergeClasses(
                      s.modePill,
                      st.enabled && st.hardcore && s.modePillHardcore,
                    )}
                  >
                    <TrophyFilled aria-hidden />
                    {modeText}
                  </span>
                </div>
                {st.username && st.displayName && st.displayName !== st.username && (
                  <Caption1 className={s.dim}>@{st.username}</Caption1>
                )}
              </div>
            </div>

            <Button
              appearance="secondary"
              icon={<SettingsRegular />}
              onClick={() => navigate('/settings/conquistas')}
            >
              {t('settings.tabs.achievements')}
            </Button>
          </div>

          <div className={s.statsGrid}>
            <div className={s.statItem}>
              <div className={s.statValueRow}>
                <TrophyFilled className={s.statAccentIcon} aria-hidden />
                <span>{formatNumber.format(st.score)}</span>
              </div>
              <span className={s.statLabel}>{t('achievementsHub.statHardcore')}</span>
            </div>
            <div className={s.statItem}>
              <div className={s.statValueRow}>
                <span>{formatNumber.format(st.scoreSoftcore)}</span>
              </div>
              <span className={s.statLabel}>{t('achievementsHub.statSoftcore')}</span>
            </div>
            <div className={s.statItem}>
              <div className={s.statValueRow}>
                <span>{formatNumber.format(playedGames.length)}</span>
              </div>
              <span className={s.statLabel}>{t('achievementsHub.statPlayedGames')}</span>
            </div>
            <div className={s.statItem}>
              <div className={s.statValueRow}>
                <span>{formatNumber.format(curatedGames.length)}</span>
              </div>
              <span className={s.statLabel}>{t('achievementsHub.statCompatibleGames')}</span>
            </div>
          </div>
        </section>

        {roms.isLoading ? (
          <LoadingState />
        ) : curatedGames.length === 0 ? (
          <EmptyState
            onCard
            size="medium"
            art={<GamesRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
            artAccent
            title={t('achievementsHub.noCompatibleGamesTitle')}
            action={
              <Button appearance="primary" onClick={() => navigate('/library')}>
                {t('achievementsHub.openLibrary')}
              </Button>
            }
          >
            {t('achievementsHub.noCompatibleGamesHint')}
          </EmptyState>
        ) : (
          <>
            {!hasActiveFilters && spotlightGames.length > 0 && (
              <section className={s.section} data-testid="ra-continue-section">
                <SectionHeader
                  onCard
                  title={t('achievementsHub.continueTitle')}
                  subtitle={t('achievementsHub.continueSubtitle')}
                />
                <div className={s.spotlightGrid}>
                  {spotlightGames.map((rom) => (
                    <AchievementGameCard
                      key={`spot-${rom.id}`}
                      rom={rom}
                      progress={progressByRomId.get(rom.id)}
                      spotlight
                      locale={locale}
                      onSelect={openGameInspector}
                    />
                  ))}
                </div>
              </section>
            )}

            <section className={s.section} data-testid="ra-library-section">
              <SectionHeader
                onCard
                title={t('achievementsHub.libraryTitle')}
                right={
                  <span className={b.shelfCount}>
                    {t('achievementsHub.libraryCount', { count: filteredGames.length })}
                  </span>
                }
              />

              <div className={s.toolbar} role="region" aria-label={t('achievementsHub.libraryTitle')}>
                <SearchBox
                  appearance="filled-darker"
                  className={mergeClasses('reemu-list-search', s.searchBox)}
                  value={localQuery}
                  placeholder={t('achievementsHub.searchPlaceholder')}
                  onChange={(_, d) => setLocalQuery(d.value)}
                />
                <SearchChip />

                {platformCounts.length > 1 && (
                  <Menu
                    checkedValues={{ platform: [platform] }}
                    onCheckedValueChange={(_, data) => {
                      const next = data.checkedItems[0]
                      if (next) setPlatform(next)
                    }}
                  >
                    <MenuTrigger disableButtonEnhancement>
                      <MenuButton appearance="secondary" icon={<FilterRegular />}>
                        {platform === 'all'
                          ? t('achievementsHub.platformFilterAll')
                          : t('achievementsHub.platformFilterLabel', {
                              platform: platformLabel(platform),
                            })}
                      </MenuButton>
                    </MenuTrigger>
                    <MenuPopover className={s.menuPopover}>
                      <MenuList className={s.radioMenuList}>
                        <MenuItemRadio name="platform" value="all">
                          {`${t('achievementsHub.platformFilterAll')} (${curatedGames.length})`}
                        </MenuItemRadio>
                        {platformCounts.map(([sys, count]) => (
                          <MenuItemRadio key={sys} name="platform" value={sys}>
                            {`${platformLabel(sys)} (${count})`}
                          </MenuItemRadio>
                        ))}
                      </MenuList>
                    </MenuPopover>
                  </Menu>
                )}

                <div className={s.scopeGroup}>
                  {(
                    [
                      { id: 'all', label: t('achievementsHub.scopeAll') },
                      { id: 'played', label: t('achievementsHub.scopePlayed') },
                      { id: 'favorites', label: t('achievementsHub.scopeFavorites') },
                    ] as const
                  ).map((item) => (
                    <Button
                      key={item.id}
                      size="small"
                      appearance={scope === item.id ? 'primary' : 'secondary'}
                      onClick={() => setScope(item.id)}
                    >
                      {item.label}
                    </Button>
                  ))}
                </div>

                <Menu
                  checkedValues={{ sort: [sort] }}
                  onCheckedValueChange={(_, data) => {
                    const next = data.checkedItems[0] as AchievementSortMode | undefined
                    if (next) setSort(next)
                  }}
                >
                  <MenuTrigger disableButtonEnhancement>
                    <MenuButton appearance="secondary" icon={<ArrowSortRegular />}>
                      {t('achievementsHub.sortLabel', {
                        sort: t(`achievementsHub.sort.${sort}`),
                      })}
                    </MenuButton>
                  </MenuTrigger>
                  <MenuPopover className={s.menuPopover}>
                    <MenuList className={s.radioMenuList}>
                      {SORT_KEYS.map((key) => (
                        <MenuItemRadio key={key} name="sort" value={key}>
                          {t(`achievementsHub.sort.${key}`)}
                        </MenuItemRadio>
                      ))}
                    </MenuList>
                  </MenuPopover>
                </Menu>

                {hasActiveFilters && (
                  <Button
                    size="small"
                    appearance="secondary"
                    icon={<DismissRegular />}
                    onClick={resetAllFilters}
                  >
                    {t('achievementsHub.clearFilters')}
                  </Button>
                )}
              </div>

              {filteredGames.length === 0 ? (
                <EmptyState
                  onCard
                  size="medium"
                  art={<GamesRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
                  artAccent
                  title={t('achievementsHub.noMatchesTitle')}
                  action={
                    <Button appearance="secondary" onClick={resetAllFilters}>
                      {t('achievementsHub.clearFilters')}
                    </Button>
                  }
                >
                  {t('achievementsHub.noMatchesHint')}
                </EmptyState>
              ) : (
                <>
                  <div className={s.grid}>
                    {pagedGames.map((rom) => (
                      <AchievementGameCard
                        key={rom.id}
                        rom={rom}
                        progress={progressByRomId.get(rom.id)}
                        locale={locale}
                        onSelect={openGameInspector}
                      />
                    ))}
                  </div>

                  {totalPages > 1 && (
                    <div className={s.paginationRow} data-testid="ra-pagination">
                      <Button
                        appearance="secondary"
                        className={s.solidBtn}
                        icon={<ChevronLeftRegular />}
                        disabled={safePage <= 1}
                        onClick={() => setPage(Math.max(1, safePage - 1))}
                      >
                        {t('achievementsHub.prevPage')}
                      </Button>
                      <span className={s.pageLabel}>
                        {t('achievementsHub.pageIndicator', {
                          page: safePage,
                          total: totalPages,
                        })}
                      </span>
                      <Button
                        appearance="secondary"
                        className={s.solidBtn}
                        icon={<ChevronRightRegular />}
                        iconPosition="after"
                        disabled={safePage >= totalPages}
                        onClick={() => setPage(Math.min(totalPages, safePage + 1))}
                      >
                        {t('achievementsHub.nextPage')}
                      </Button>
                    </div>
                  )}
                </>
              )}
            </section>
          </>
        )}
      </>
    )
  }

  const renderAlvanistaAchievements = () => {
    if (alva.isLoading) return <LoadingState />

    if (!alvaConnected) {
      return (
        <EmptyState
          onCard
          size="large"
          className={s.empty}
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
          artAccent
          title={t('achievements.alvanistaTab')}
          action={
            <Button appearance="primary" onClick={() => navigate('/settings/perfil')}>
              {t('network.openProfileSettings')}
            </Button>
          }
        >
          {t('achievements.alvanistaNotConnectedHint')}
        </EmptyState>
      )
    }

    if (alvaNeedsConsent) {
      return (
        <EmptyState
          onCard
          size="large"
          className={s.empty}
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
          artAccent
          title={t('achievements.alvanistaTab')}
          action={
            connecting ? (
              <Button appearance="secondary" onClick={cancel}>
                {t('network.cancelConnect')}
              </Button>
            ) : (
              <Button appearance="primary" onClick={connect}>
                {t('achievements.alvanistaConnectButton')}
              </Button>
            )
          }
        >
          {connecting ? t('network.connecting') : t('achievements.alvanistaConsentHint')}
        </EmptyState>
      )
    }

    if (alvaAch.isLoading) return <LoadingState />

    if (alvaErr === 'offline') {
      return (
        <EmptyState
          onCard
          size="large"
          className={s.empty}
          art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
          artAccent
          title={t('achievements.alvanistaTab')}
          action={
            <Button appearance="secondary" onClick={() => void alvaAch.refetch()}>
              {t('network.retry')}
            </Button>
          }
        >
          {t('achievements.alvanistaOfflineHint')}
        </EmptyState>
      )
    }

    const data = alvaAch.data
    if (!data) return null

    const badgesLabel = t('achievements.alvanistaBadgesLabel')
    const completionPct =
      data.stats.total > 0
        ? new Intl.NumberFormat(locale, { style: 'percent' }).format(
            Math.min(1, Math.max(0, data.stats.unlocked / data.stats.total)),
          )
        : '0%'

    const effectiveAlvaQuery = (alvaSearch.trim() || globalQuery.trim()).toLowerCase()
    const filteredRecent = data.recent.filter((item) => {
      if (
        alvaPlatformFilter !== 'all' &&
        item.source.toLowerCase() !== alvaPlatformFilter.toLowerCase()
      ) {
        return false
      }
      if (!effectiveAlvaQuery) return true
      const localizedName = pickText(item.names, i18n.language) ?? item.name
      const localizedDesc = pickText(item.descriptions, i18n.language) ?? item.description ?? ''
      const hay = `${localizedName} ${localizedDesc} ${item.gameOrApp ?? ''} ${sourceLabel(item.source, badgesLabel)}`.toLowerCase()
      return hay.includes(effectiveAlvaQuery)
    })

    return (
      <>
        <section className={s.heroCard} data-testid="alva-hero-card">
          <div className={s.heroHeader}>
            <div className={s.meta}>
              <Title2>{alva.data?.username ?? t('achievements.alvanistaTab')}</Title2>
              <Caption1 className={s.dim}>
                {t('achievements.alvanistaUnlockedSummary', {
                  unlocked: data.stats.unlocked,
                  total: data.stats.total,
                })}
              </Caption1>
            </div>
            <Button
              appearance="secondary"
              icon={<ArrowClockwiseRegular />}
              disabled={alvaAch.isFetching}
              onClick={() => void alvaAch.refetch()}
            >
              {t('network.refresh')}
            </Button>
          </div>

          <div className={s.statsGrid}>
            <div className={s.statItem}>
              <div className={s.statValueRow}>
                <TrophyFilled className={s.statAccentIcon} aria-hidden />
                <span>{`${formatNumber.format(data.stats.unlocked)}/${formatNumber.format(data.stats.total)}`}</span>
              </div>
              <span className={s.statLabel}>{t('achievementsHub.alvaStatUnlocked')}</span>
            </div>
            <div className={s.statItem}>
              <div className={s.statValueRow}>
                <span>{completionPct}</span>
              </div>
              <span className={s.statLabel}>{t('achievementsHub.alvaStatCompletion')}</span>
            </div>
            <div className={s.statItem}>
              <div className={s.statValueRow}>
                <span>{formatNumber.format(data.stats.totalPoints)}</span>
              </div>
              <span className={s.statLabel}>{t('achievementsHub.alvaStatPoints')}</span>
            </div>
            <div className={s.statItem}>
              <div className={s.statValueRow}>
                <span>{formatNumber.format(data.stats.byPlatform.length)}</span>
              </div>
              <span className={s.statLabel}>{t('achievementsHub.alvaStatPlatforms')}</span>
            </div>
          </div>
        </section>

        {data.recent.length === 0 ? (
          <EmptyState
            onCard
            size="medium"
            art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
            artAccent
            title={t('achievements.alvanistaRecentTitle')}
          >
            {t('achievements.alvanistaEmptyHint')}
          </EmptyState>
        ) : (
          <section className={s.section}>
            <SectionHeader onCard title={t('achievements.alvanistaRecentTitle')} />

            {(data.stats.byPlatform.length > 1 || data.recent.length >= 6) && (
              <div className={s.toolbar}>
                <SearchBox
                  appearance="filled-darker"
                  className={mergeClasses('reemu-list-search', s.searchBox)}
                  value={alvaSearch}
                  placeholder={t('achievementsHub.alvaSearchPlaceholder')}
                  onChange={(_, d) => setAlvaSearch(d.value)}
                />
                <SearchChip />
                {data.stats.byPlatform.length > 1 && (
                  <div className={s.scopeGroup}>
                    <Button
                      size="small"
                      appearance={alvaPlatformFilter === 'all' ? 'primary' : 'secondary'}
                      onClick={() => setAlvaPlatformFilter('all')}
                    >
                      {t('achievementsHub.alvaFilterAllPlatforms', { count: data.recent.length })}
                    </Button>
                    {data.stats.byPlatform.map((plat) => (
                      <Button
                        key={plat.platform}
                        size="small"
                        appearance={
                          alvaPlatformFilter.toLowerCase() === plat.platform.toLowerCase()
                            ? 'primary'
                            : 'secondary'
                        }
                        onClick={() => setAlvaPlatformFilter(plat.platform)}
                      >
                        {`${sourceLabel(plat.platform, badgesLabel)} (${plat.unlocked}/${plat.total})`}
                      </Button>
                    ))}
                  </div>
                )}
              </div>
            )}

            {filteredRecent.length === 0 ? (
              <EmptyState
                onCard
                size="medium"
                art={<TrophyRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
                artAccent
                title={t('achievementsHub.noMatchesTitle')}
                action={
                  <Button
                    appearance="secondary"
                    onClick={() => {
                      setAlvaSearch('')
                      if (globalQuery) setGlobalQuery('')
                      setAlvaPlatformFilter('all')
                    }}
                  >
                    {t('achievementsHub.clearFilters')}
                  </Button>
                }
              >
                {t('achievementsHub.noMatchesHint')}
              </EmptyState>
            ) : (
              <div className={s.grid}>
                {filteredRecent.map((item, idx) => {
                  const localizedName =
                    pickText(item.names, i18n.language) ?? item.name
                  const localizedDesc =
                    pickText(item.descriptions, i18n.language) ?? item.description
                  const sub = [
                    sourceLabel(item.source, badgesLabel),
                    item.gameOrApp,
                  ]
                    .filter(Boolean)
                    .join(' · ')

                  return (
                    <div key={`${item.source}-${item.name}-${idx}`} className={s.achRow}>
                      {item.iconUrl ? (
                        <img className={s.achIcon} src={item.iconUrl} alt="" loading="lazy" />
                      ) : (
                        <span className={s.achFallback} aria-hidden>
                          <TrophyRegular />
                        </span>
                      )}
                      <div className={s.achInfo}>
                        <div className={s.achTopLine}>
                          <Text weight="semibold" truncate wrap={false}>
                            {localizedName}
                          </Text>
                          {item.points > 0 && (
                            <Badge appearance="tint" color="warning">
                              {t('achievements.pointsShort', { points: item.points })}
                            </Badge>
                          )}
                        </div>
                        <Caption1 className={s.subtle} truncate wrap={false}>
                          {sub}
                        </Caption1>
                        {localizedDesc && (
                          <Caption1 className={s.achDesc}>{localizedDesc}</Caption1>
                        )}
                      </div>
                    </div>
                  )
                })}
              </div>
            )}
          </section>
        )}
      </>
    )
  }

  return (
    <div className={panel.root}>
      <div className={panel.page}>
        <h1 className={mergeClasses(panel.title, 'reemu-on-wallpaper')}>{t('nav.achievements')}</h1>
        <div className={mergeClasses(panel.card, s.panel)}>
          <header className={s.header}>
            <TabList
              aria-label={t('nav.achievements')}
              className={mergeClasses(tb.tabs, s.tabsAligned)}
              selectedValue={tab}
              onTabSelect={(_, d) => setTab(d.value as 'ra' | 'alvanista')}
            >
              <Tab value="ra" id={`${panelId}-ra`} aria-controls={panelId}>RetroAchievements</Tab>
              <Tab value="alvanista" id={`${panelId}-alvanista`} aria-controls={panelId}>
                {t('achievements.alvanistaTab')}
              </Tab>
            </TabList>
          </header>
          <div
            key={tab}
            id={panelId}
            role="tabpanel"
            aria-labelledby={`${panelId}-${tab}`}
            className={mergeClasses(panel.pane, s.pane, hasPlayer && panel.paneWithPlayer)}
          >
            <div className={s.content}>
              {tab === 'ra' ? renderRetroAchievements() : renderAlvanistaAchievements()}
            </div>
          </div>
        </div>
      </div>

      <FullscreenDialog
        open={Boolean(selectedRom)}
        onClose={closeGameInspector}
        title={
          selectedRom
            ? `${selectedRom.title} · ${platformLabel(selectedRom.systemId)}`
            : t('nav.achievements')
        }
        actions={
          selectedRom ? (
            <Button
              appearance="primary"
              icon={<GamesRegular />}
              onClick={() => navigate(`/rom/${selectedRom.id}`)}
            >
              {t('achievementsHub.openGamePage')}
            </Button>
          ) : undefined
        }
      >
        {selectedRom && (
          <GameAchievementsPanel
            romId={selectedRom.id}
            systemId={selectedRom.systemId}
            onNavigateSettings={() => navigate('/settings/conquistas')}
            onNavigateAlvanistaSettings={() => navigate('/settings/perfil')}
            onSelectRom={(nextId) => {
              if (nextId) setSelectedRomId(nextId)
            }}
          />
        )}
      </FullscreenDialog>
    </div>
  )
}

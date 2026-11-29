import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'
import {
  alvanistaCachedStatus,
  alvanistaGameRankings,
  alvanistaRankings,
  alvanistaRankingsEnabled,
  alvanistaSetRankingsEnabled,
  onAlvanistaRankingsPrefs,
  raGameLeaderboardEntries,
  type AlvanistaRankingPlatform,
  type AlvanistaRankingScope,
  type AlvanistaRankingWindow,
  type AlvanistaStatus,
} from '../lib/tauri'
import { ALVANISTA_STATUS_KEY } from './useAlvanistaStatusSync'
import { ALVANISTA_CACHED_KEY } from './useEffectiveProfile'

export const ALVANISTA_RANKINGS_ENABLED_KEY = ['alvanista-rankings-enabled'] as const
export const ALVANISTA_RANKINGS_KEY = 'alvanista-rankings'
export const ALVANISTA_GAME_RANKINGS_KEY = 'alvanista-game-rankings'
export const RA_LEADERBOARD_ENTRIES_KEY = 'ra-leaderboard-entries'

export const RANKING_PLATFORMS: readonly AlvanistaRankingPlatform[] = [
  'retroachievements',
  'steam',
  'psn',
  'xbox',
  'gog',
  'epic',
] as const

export function isKnownRankingPlatform(raw: string | null | undefined): raw is AlvanistaRankingPlatform {
  if (!raw) return false
  return (RANKING_PLATFORMS as readonly string[]).includes(raw)
}

/**
 * Avalia se a Competitividade está ativa na conta Alvanista e se a chave
 * opcional "Mostrar rankings no ReEmu" está ligada neste aparelho.
 */
export function useCompetitiveStatus(overrideStatus?: AlvanistaStatus | null) {
  const qc = useQueryClient()
  const cached = useQuery({
    queryKey: ALVANISTA_CACHED_KEY,
    queryFn: alvanistaCachedStatus,
    retry: false,
  })
  const live = useQuery({
    queryKey: ALVANISTA_STATUS_KEY,
    queryFn: alvanistaCachedStatus,
    enabled: false,
    retry: false,
  })
  const prefs = useQuery({
    queryKey: ALVANISTA_RANKINGS_ENABLED_KEY,
    queryFn: alvanistaRankingsEnabled,
    retry: false,
  })

  useEffect(() => {
    let unlisten: (() => void) | undefined
    let disposed = false
    void onAlvanistaRankingsPrefs((enabled) => {
      if (!disposed) {
        qc.setQueryData(ALVANISTA_RANKINGS_ENABLED_KEY, enabled)
      }
    }).then((fn) => {
      if (disposed) fn()
      else unlisten = fn
    })
    return () => {
      disposed = true
      unlisten?.()
    }
  }, [qc])

  const setRankingsEnabled = useMutation({
    mutationFn: (enabled: boolean) => alvanistaSetRankingsEnabled(enabled),
    onMutate: async (enabled) => {
      await qc.cancelQueries({ queryKey: ALVANISTA_RANKINGS_ENABLED_KEY })
      const previous = qc.getQueryData<boolean>(ALVANISTA_RANKINGS_ENABLED_KEY)
      qc.setQueryData(ALVANISTA_RANKINGS_ENABLED_KEY, enabled)
      return { previous }
    },
    onError: (_err, _enabled, ctx) => {
      if (ctx?.previous !== undefined) {
        qc.setQueryData(ALVANISTA_RANKINGS_ENABLED_KEY, ctx.previous)
      }
    },
    onSuccess: (next) => {
      qc.setQueryData(ALVANISTA_RANKINGS_ENABLED_KEY, next)
    },
  })

  const status = overrideStatus ?? live.data ?? cached.data
  const connected = Boolean(status?.connected && !status.ended)
  const competitive = connected ? status?.card?.competitive : undefined

  // Regra canônica do Alvanista: somente `false` explícito desativa.
  const alvaParticipatesRankings = competitive?.participate_rankings !== false
  const alvaShowAchievements = competitive?.show_achievements !== false
  const reemuRankingsEnabled = prefs.data ?? true

  const canShowAlvanistaRankings =
    connected && alvaParticipatesRankings && reemuRankingsEnabled
  const canShowGameRankings =
    reemuRankingsEnabled && (!connected || alvaParticipatesRankings)

  return {
    status,
    connected,
    alvaParticipatesRankings,
    alvaShowAchievements,
    reemuRankingsEnabled,
    canShowAlvanistaRankings,
    canShowGameRankings,
    prefsLoading: prefs.isLoading,
    setRankingsEnabled,
  }
}

export function useAlvanistaRankings(params: {
  scope: AlvanistaRankingScope
  window: AlvanistaRankingWindow
  platform?: AlvanistaRankingPlatform | string | null
  page?: number
  perPage?: number
  enabled?: boolean
}) {
  const { scope, window, platform = null, page = 1, perPage = 50, enabled = true } = params
  const effectivePlatform = scope === 'platform' ? platform : null
  return useQuery({
    queryKey: [ALVANISTA_RANKINGS_KEY, scope, window, effectivePlatform ?? '', page, perPage],
    queryFn: () =>
      alvanistaRankings({
        scope,
        window,
        platform: effectivePlatform,
        page,
        perPage,
      }),
    enabled: enabled && (scope !== 'platform' || Boolean(effectivePlatform)),
    staleTime: 60_000,
    retry: false,
  })
}

export function useAlvanistaGameRankings(params: {
  gameId: string | null | undefined
  scope: 'global' | 'friends'
  platform?: AlvanistaRankingPlatform | string | null
  limit?: number
  enabled?: boolean
}) {
  const { gameId, scope, platform = null, limit = 50, enabled = true } = params
  return useQuery({
    queryKey: [ALVANISTA_GAME_RANKINGS_KEY, gameId ?? '', scope, platform ?? '', limit],
    queryFn: () =>
      alvanistaGameRankings({
        gameId: gameId!,
        scope,
        platform,
        limit,
      }),
    enabled: enabled && Boolean(gameId),
    staleTime: 60_000,
    retry: false,
  })
}

export function useRaLeaderboardEntries(params: {
  leaderboardId: number | null | undefined
  scope: 'global' | 'around_user'
  count?: number
  enabled?: boolean
}) {
  const { leaderboardId, scope, count = 50, enabled = true } = params
  return useQuery({
    queryKey: [RA_LEADERBOARD_ENTRIES_KEY, leaderboardId ?? 0, scope, count],
    queryFn: () => raGameLeaderboardEntries(leaderboardId!, scope, count),
    enabled: enabled && Boolean(leaderboardId && leaderboardId > 0),
    staleTime: 45_000,
    retry: false,
  })
}

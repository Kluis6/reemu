import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useMemo } from 'react'
import {
  externalGamesState,
  onExternalGamesChanged,
  type ExternalGamesStateDto,
  type ExternalInstalledGameDto,
} from '../lib/tauri'

export const EXTERNAL_GAMES_QUERY_KEY = ['external-games-state'] as const

export function useExternalGamesState() {
  const qc = useQueryClient()

  useEffect(() => {
    return onExternalGamesChanged((next: ExternalGamesStateDto) => {
      qc.setQueryData(EXTERNAL_GAMES_QUERY_KEY, next)
    })
  }, [qc])

  return useQuery({
    queryKey: EXTERNAL_GAMES_QUERY_KEY,
    queryFn: externalGamesState,
    retry: false,
    staleTime: 15_000,
  })
}

export function pcGameDisplayTitle(game: Pick<ExternalInstalledGameDto, 'title' | 'alvanistaTitle'>): string {
  return game.alvanistaTitle?.trim() || game.title
}

export function useLibraryPcGames() {
  const query = useExternalGamesState()
  const games = useMemo<ExternalInstalledGameDto[]>(() => {
    const data = query.data
    if (!data) return []
    const show = data.prefs.enabled && (data.prefs.showInLibrary ?? true)
    if (!show) return []
    return data.games.filter((g) => !g.ignored)
  }, [query.data])

  return {
    ...query,
    pcGames: games,
  }
}

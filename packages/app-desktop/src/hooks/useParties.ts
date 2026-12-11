import { useQuery } from '@tanstack/react-query'
import { partyList, type PartyDto, type PartyListDto } from '../lib/tauri'
import { useAlvanistaCachedStatus } from './useCreatorRadar'
import { isNetplayAuthorized } from './useNetplayConsent'

export const PARTIES_QUERY_KEY = ['parties'] as const

const REFRESH_MS = 5 * 60_000

/**
 * As partidas marcadas, em cinco grupos. Usa o `staleTime` padrão do app
 * (5 min): quem precisa de dado fresco (aba aberta) chama `refetch()`;
 * reconexão do stream e eventos `party-*` invalidam.
 */
export function useParties(enabled: boolean) {
  return useQuery({
    queryKey: PARTIES_QUERY_KEY,
    queryFn: partyList,
    enabled,
    refetchInterval: REFRESH_MS,
  })
}

/** A partida `id` em qualquer um dos cinco grupos da lista. */
export function findParty(list: PartyListDto | undefined, id: string): PartyDto | undefined {
  if (!list) return undefined
  for (const group of [list.hosting, list.member, list.invites, list.requests, list.closed]) {
    const found = group.find((p) => p.id === id)
    if (found) return found
  }
  return undefined
}

/** Conta conectada com os escopos de partida online. */
export function usePartiesEnabled(): boolean {
  const status = useAlvanistaCachedStatus()
  return isNetplayAuthorized(status.data)
}

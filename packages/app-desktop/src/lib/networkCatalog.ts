import type { PartnerFriend } from './tauri'

export type NetworkScopeFilter = 'all' | 'online' | 'playing'
export type NetworkSortMode = 'activity' | 'username'

export interface NetworkSummary {
  total: number
  online: number
  playing: number
  platforms: number
}

function normalizeSearchText(raw: string): string {
  return raw
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .trim()
}

/** `true` quando a pessoa está online (respeitando `showOnline`) e exibe jogo ou status ativo. */
export function isFriendPlaying(friend: PartnerFriend, showOnline: boolean): boolean {
  if (!showOnline || !friend.online || !friend.playingNow) return false
  const title = friend.playingNow.title?.trim() ?? ''
  const custom = friend.playingNow.customMessage?.trim() ?? ''
  return title.length > 0 || custom.length > 0
}

/** Formata a linha curta de atividade atual (`Jogo · Plataforma` ou mensagem customizada). */
export function formatFriendActivity(friend: PartnerFriend, showOnline: boolean): string | null {
  if (!showOnline || !friend.online || !friend.playingNow) return null
  const title = friend.playingNow.title?.trim() ?? ''
  const platform = friend.playingNow.platform?.trim() ?? ''
  const custom = friend.playingNow.customMessage?.trim() ?? ''
  if (title) {
    return platform ? `${title} · ${platform}` : title
  }
  return custom || null
}

/** Calcula os quatro indicadores de topo do painel Minha Rede. */
export function computeNetworkSummary(
  friends: readonly PartnerFriend[],
  showOnline: boolean,
): NetworkSummary {
  if (!showOnline) {
    return {
      total: friends.length,
      online: 0,
      playing: 0,
      platforms: 0,
    }
  }
  let online = 0
  let playing = 0
  const activePlatforms = new Set<string>()
  for (const f of friends) {
    if (!f.online) continue
    online += 1
    if (isFriendPlaying(f, true)) {
      playing += 1
      const plat = f.playingNow?.platform?.trim()
      if (plat) activePlatforms.add(plat.toLowerCase())
    }
  }
  return {
    total: friends.length,
    online,
    playing,
    platforms: activePlatforms.size,
  }
}

function activityRank(friend: PartnerFriend, showOnline: boolean): number {
  if (!showOnline || !friend.online) return 0
  if (friend.playingNow?.title?.trim()) return 3
  if (friend.playingNow?.customMessage?.trim()) return 2
  return 1
}

function compareByUsername(a: PartnerFriend, b: PartnerFriend): number {
  return a.username.localeCompare(b.username, undefined, { sensitivity: 'base' })
}

/**
 * Seleciona até `limit` Gamers atualmente online para a faixa de destaque
 * ("Em atividade agora"). Quando toda a lista já cabe somente nos online
 * (ex.: 2 amigos e os 2 estão online), devolve vazio para não duplicar cartões.
 */
export function curateSpotlightFriends(
  friends: readonly PartnerFriend[],
  showOnline: boolean,
  limit = 6,
): PartnerFriend[] {
  if (!showOnline || friends.length === 0 || limit <= 0) return []
  const onlineList = friends.filter((f) => f.online)
  if (onlineList.length === 0 || onlineList.length === friends.length) return []
  return [...onlineList]
    .sort((a, b) => {
      const diff = activityRank(b, true) - activityRank(a, true)
      return diff !== 0 ? diff : compareByUsername(a, b)
    })
    .slice(0, limit)
}

export function filterAndSortFriends(
  friends: readonly PartnerFriend[],
  opts: {
    query: string
    scope: NetworkScopeFilter
    sort: NetworkSortMode
    showOnline: boolean
  },
): PartnerFriend[] {
  const { showOnline, sort } = opts
  const effectiveScope: NetworkScopeFilter = showOnline ? opts.scope : 'all'
  const needle = normalizeSearchText(opts.query)

  const filtered = friends.filter((f) => {
    if (effectiveScope === 'online' && !f.online) return false
    if (effectiveScope === 'playing' && !isFriendPlaying(f, showOnline)) return false
    if (!needle) return true

    const userNorm = normalizeSearchText(f.username)
    if (userNorm.includes(needle)) return true

    if (showOnline && f.online && f.playingNow) {
      const titleNorm = normalizeSearchText(f.playingNow.title ?? '')
      const platNorm = normalizeSearchText(f.playingNow.platform ?? '')
      const msgNorm = normalizeSearchText(f.playingNow.customMessage ?? '')
      if (titleNorm.includes(needle) || platNorm.includes(needle) || msgNorm.includes(needle)) {
        return true
      }
    }
    return false
  })

  return filtered.sort((a, b) => {
    if (sort === 'activity' && showOnline) {
      const rankDiff = activityRank(b, true) - activityRank(a, true)
      if (rankDiff !== 0) return rankDiff
    }
    return compareByUsername(a, b)
  })
}

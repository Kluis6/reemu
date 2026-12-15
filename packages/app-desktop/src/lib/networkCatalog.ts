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

/** O que a pessoa está jogando agora: só com ela online e com jogo ou status. */
export interface FriendActivity {
  title: string | null
  platform: string | null
  message: string | null
}

export function friendActivity(friend: PartnerFriend): FriendActivity | null {
  if (!friend.online || !friend.playingNow) return null
  const title = friend.playingNow.title?.trim() || null
  const platform = friend.playingNow.platform?.trim() || null
  const message = friend.playingNow.customMessage?.trim() || null
  if (!title && !message) return null
  return { title, platform: title ? platform : null, message }
}

/** `true` quando a pessoa está online e exibe jogo ou status ativo. */
export function isFriendPlaying(friend: PartnerFriend): boolean {
  return friendActivity(friend) !== null
}

/** Formata a linha curta de atividade atual (`Jogo · Plataforma` ou mensagem customizada). */
export function formatFriendActivity(friend: PartnerFriend): string | null {
  const a = friendActivity(friend)
  if (!a) return null
  if (a.title) return a.platform ? `${a.title} · ${a.platform}` : a.title
  return a.message
}

/** Calcula os quatro indicadores de topo do painel Minha Rede. */
export function computeNetworkSummary(friends: readonly PartnerFriend[]): NetworkSummary {
  let online = 0
  let playing = 0
  const activePlatforms = new Set<string>()
  for (const f of friends) {
    if (!f.online) continue
    online += 1
    if (isFriendPlaying(f)) {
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

function activityRank(friend: PartnerFriend): number {
  if (!friend.online) return 0
  if (friend.playingNow?.title?.trim()) return 3
  if (friend.playingNow?.customMessage?.trim()) return 2
  return 1
}

function compareByUsername(a: PartnerFriend, b: PartnerFriend): number {
  return a.username.localeCompare(b.username, undefined, { sensitivity: 'base' })
}

export function filterAndSortFriends(
  friends: readonly PartnerFriend[],
  opts: {
    query: string
    scope: NetworkScopeFilter
    sort: NetworkSortMode
  },
): PartnerFriend[] {
  const { scope, sort } = opts
  const needle = normalizeSearchText(opts.query)

  const filtered = friends.filter((f) => {
    if (scope === 'online' && !f.online) return false
    if (scope === 'playing' && !isFriendPlaying(f)) return false
    if (!needle) return true

    const userNorm = normalizeSearchText(f.username)
    if (userNorm.includes(needle)) return true

    if (f.online && f.playingNow) {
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
    if (sort === 'activity') {
      const rankDiff = activityRank(b) - activityRank(a)
      if (rankDiff !== 0) return rankDiff
    }
    return compareByUsername(a, b)
  })
}

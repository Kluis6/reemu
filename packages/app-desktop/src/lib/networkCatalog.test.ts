import { describe, expect, it } from 'vitest'
import {
  computeNetworkSummary,
  curateSpotlightFriends,
  filterAndSortFriends,
  formatFriendActivity,
} from './networkCatalog'
import type { PartnerFriend } from './tauri'

function makeFriend(
  username: string,
  opts: {
    online?: boolean
    title?: string | null
    platform?: string | null
    customMessage?: string | null
  } = {},
): PartnerFriend {
  const hasPlaying = Boolean(opts.title || opts.customMessage || opts.platform)
  return {
    id: `alva_${username}`,
    username,
    avatarUrl: null,
    profileUrl: `https://www.alvanista.com/users/${username}`,
    online: opts.online ?? false,
    playingNow: hasPlaying
      ? {
          gameId: null,
          title: opts.title ?? null,
          platform: opts.platform ?? null,
          customMessage: opts.customMessage ?? null,
        }
      : null,
  }
}

describe('networkCatalog', () => {
  const sample: PartnerFriend[] = [
    makeFriend('zeta'),
    makeFriend('kluis', { online: true, title: 'Chrono Trigger', platform: 'SNES' }),
    makeFriend('ana', { online: true }),
    makeFriend('bruno', { online: true, customMessage: 'Organizando a colecao' }),
    makeFriend('mario', { online: true, title: 'Super Metroid', platform: 'snes' }),
  ]

  it('computes summary metrics respecting showOnline privacy toggle', () => {
    expect(computeNetworkSummary(sample, false)).toEqual({
      total: 5,
      online: 0,
      playing: 0,
      platforms: 0,
    })

    expect(computeNetworkSummary(sample, true)).toEqual({
      total: 5,
      online: 4,
      playing: 3,
      platforms: 1,
    })
  })

  it('formats friend activity and curates online spotlight sorted by game rank', () => {
    expect(formatFriendActivity(sample[1], true)).toBe('Chrono Trigger · SNES')
    expect(formatFriendActivity(sample[1], false)).toBeNull()

    const spot = curateSpotlightFriends(sample, true, 3)
    expect(spot.map((f) => f.username)).toEqual(['kluis', 'mario', 'bruno'])
    expect(curateSpotlightFriends(sample, false, 3)).toEqual([])
  })

  it('filters by username, game title, platform and scope, and sorts deterministically', () => {
    const byGame = filterAndSortFriends(sample, {
      query: 'metroid',
      scope: 'all',
      sort: 'activity',
      showOnline: true,
    })
    expect(byGame.map((f) => f.username)).toEqual(['mario'])

    // When showOnline is false, game title must not leak through search
    const hiddenGameSearch = filterAndSortFriends(sample, {
      query: 'metroid',
      scope: 'all',
      sort: 'activity',
      showOnline: false,
    })
    expect(hiddenGameSearch).toEqual([])

    const playingOnly = filterAndSortFriends(sample, {
      query: '',
      scope: 'playing',
      sort: 'activity',
      showOnline: true,
    })
    expect(playingOnly.map((f) => f.username)).toEqual(['kluis', 'mario', 'bruno'])

    const alpha = filterAndSortFriends(sample, {
      query: '',
      scope: 'all',
      sort: 'username',
      showOnline: true,
    })
    expect(alpha.map((f) => f.username)).toEqual(['ana', 'bruno', 'kluis', 'mario', 'zeta'])
  })
})

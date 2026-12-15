import { describe, expect, it } from 'vitest'
import {
  computeNetworkSummary,
  filterAndSortFriends,
  formatFriendActivity,
  friendActivity,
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

  it('computes summary metrics from presence', () => {
    expect(computeNetworkSummary(sample)).toEqual({
      total: 5,
      online: 4,
      playing: 3,
      platforms: 1,
    })
  })

  it('formats friend activity only while online', () => {
    expect(formatFriendActivity(sample[1])).toBe('Chrono Trigger · SNES')
    expect(formatFriendActivity(sample[3])).toBe('Organizando a colecao')
    expect(formatFriendActivity(makeFriend('off', { title: 'Doom' }))).toBeNull()
    expect(friendActivity(sample[1])).toEqual({ title: 'Chrono Trigger', platform: 'SNES', message: null })
  })

  it('filters by username, game title, platform and scope, and sorts deterministically', () => {
    const byGame = filterAndSortFriends(sample, {
      query: 'metroid',
      scope: 'all',
      sort: 'activity',
    })
    expect(byGame.map((f) => f.username)).toEqual(['mario'])

    const playingOnly = filterAndSortFriends(sample, {
      query: '',
      scope: 'playing',
      sort: 'activity',
    })
    expect(playingOnly.map((f) => f.username)).toEqual(['kluis', 'mario', 'bruno'])

    const active = filterAndSortFriends(sample, {
      query: '',
      scope: 'online',
      sort: 'activity',
    })
    expect(active.map((f) => f.username)).toEqual(['kluis', 'mario', 'bruno', 'ana'])

    const alpha = filterAndSortFriends(sample, {
      query: '',
      scope: 'all',
      sort: 'username',
    })
    expect(alpha.map((f) => f.username)).toEqual(['ana', 'bruno', 'kluis', 'mario', 'zeta'])
  })
})

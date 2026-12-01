import { describe, expect, it } from 'vitest'
import {
  extractTwitchChannel,
  extractYouTubeVideoId,
  filterRadarItems,
  formatMediaDuration,
  pickLiveSpotlight,
  radarItemArtwork,
  resolveVideoEmbed,
  summarizeRadarFeed,
} from './creatorRadarCatalog'
import type { RadarItem } from './tauri'

function sampleItem(overrides: Partial<RadarItem>): RadarItem {
  return {
    id: 'item-1',
    kind: 'podcast_episode',
    title: 'Episodio padrao',
    community: {
      id: 'comm-1',
      slug: 'retro-club',
      name: 'Retro Club',
      url: 'https://www.alvanista.com/communities/retro-club',
      iconUrl: null,
    },
    publisher: {
      id: 'alva_1',
      handle: 'toymaker',
      avatarUrl: null,
      creatorFlairs: [],
    },
    publishedAt: '2026-11-29T12:00:00Z',
    unseen: false,
    media: {
      platform: null,
      channelOrVideoId: null,
      externalUrl: null,
      startedAt: null,
      expiresAt: null,
      audioUrl: null,
      artworkUrl: null,
      videoUrl: null,
      thumbnailUrl: null,
      postUrl: null,
      durationS: null,
      resumePositionS: null,
      completed: false,
    },
    ...overrides,
  }
}

describe('creatorRadarCatalog', () => {
  it('parses YouTube video IDs and Twitch channels into safe embed targets', () => {
    expect(extractYouTubeVideoId('dQw4w9WgXcQ')).toBe('dQw4w9WgXcQ')
    expect(extractYouTubeVideoId('https://www.youtube.com/watch?v=dQw4w9WgXcQ')).toBe(
      'dQw4w9WgXcQ',
    )
    expect(extractYouTubeVideoId('https://youtu.be/dQw4w9WgXcQ?t=42')).toBe('dQw4w9WgXcQ')
    expect(extractYouTubeVideoId('https://www.youtube.com/live/dQw4w9WgXcQ')).toBe('dQw4w9WgXcQ')
    expect(extractTwitchChannel('https://www.twitch.tv/RetroSpeedrun')).toBe('retrospeedrun')

    const ytEmbed = resolveVideoEmbed(
      sampleItem({
        kind: 'live_stream',
        media: {
          ...sampleItem({}).media,
          platform: 'youtube',
          channelOrVideoId: 'dQw4w9WgXcQ',
        },
      }),
    )
    expect(ytEmbed.mode).toBe('youtube')
    expect(ytEmbed.src).toContain('https://www.youtube-nocookie.com/embed/dQw4w9WgXcQ')

    const twitchEmbed = resolveVideoEmbed(
      sampleItem({
        kind: 'live_stream',
        media: {
          ...sampleItem({}).media,
          platform: 'twitch',
          externalUrl: 'https://www.twitch.tv/RetroRunner',
        },
      }),
      'tauri.localhost',
    )
    expect(twitchEmbed.mode).toBe('twitch')
    expect(twitchEmbed.src).toContain('channel=retrorunner')
    expect(twitchEmbed.src).toContain('parent=tauri.localhost')
  })

  it('summarizes counts, picks live spotlight, and filters accent-insensitively', () => {
    const items: RadarItem[] = [
      sampleItem({
        id: 'pod-1',
        kind: 'podcast_episode',
        title: 'Especial Chronô Trigger',
        publishedAt: '2026-11-28T10:00:00Z',
        unseen: true,
      }),
      sampleItem({
        id: 'live-1',
        kind: 'live_stream',
        title: 'Speedrun Super Metroid',
        publishedAt: '2026-11-29T13:00:00Z',
        unseen: true,
      }),
      sampleItem({
        id: 'vid-1',
        kind: 'video',
        title: 'Análise Mega Drive',
        publishedAt: '2026-11-29T09:00:00Z',
        unseen: false,
      }),
    ]

    const summary = summarizeRadarFeed(items)
    expect(summary.liveCount).toBe(1)
    expect(summary.podcastCount).toBe(1)
    expect(summary.videoCount).toBe(1)
    expect(summary.unseenCount).toBe(2)

    expect(pickLiveSpotlight(items)).toHaveLength(1)
    expect(pickLiveSpotlight(items)[0].id).toBe('live-1')

    const bySearch = filterRadarItems(items, {
      query: 'chrono',
      scope: 'all',
      communityId: 'all',
      onlyUnseen: false,
    })
    expect(bySearch.map((i) => i.id)).toEqual(['pod-1'])

    expect(formatMediaDuration(860)).toBe('14:20')
    expect(formatMediaDuration(3665)).toBe('1:01:05')
  })
})

describe('radarItemArtwork', () => {
  it('uma live sem arte sai com o logo da comunidade, nunca com o avatar de quem publicou', () => {
    const live = sampleItem({
      kind: 'live_stream',
      community: {
        id: 'comm-1',
        slug: 'retro-club',
        name: 'Retro Club',
        url: null,
        iconUrl: 'https://cdn.alvanista.com/communities/retro-club.png',
      },
      publisher: {
        id: 'alva_1',
        handle: 'toymaker',
        avatarUrl: 'https://cdn.alvanista.com/avatars/toymaker.png',
        creatorFlairs: [],
      },
    })
    expect(radarItemArtwork(live)).toBe('https://cdn.alvanista.com/communities/retro-club.png')

    const noLogo = sampleItem({
      kind: 'live_stream',
      publisher: {
        id: 'alva_1',
        handle: 'toymaker',
        avatarUrl: 'https://cdn.alvanista.com/avatars/toymaker.png',
        creatorFlairs: [],
      },
    })
    expect(radarItemArtwork(noLogo)).toBeNull()
  })

  it('episódio e vídeo preferem a própria arte ao logo da comunidade', () => {
    const base = sampleItem({})
    const episode = sampleItem({
      community: { ...base.community, iconUrl: 'https://cdn.alvanista.com/communities/retro-club.png' },
      media: { ...base.media, artworkUrl: 'https://cdn.alvanista.com/podcasts/ep1.jpg' },
    })
    expect(radarItemArtwork(episode)).toBe('https://cdn.alvanista.com/podcasts/ep1.jpg')

    const video = sampleItem({
      kind: 'video',
      community: { ...base.community, iconUrl: 'https://cdn.alvanista.com/communities/retro-club.png' },
      media: { ...base.media, thumbnailUrl: 'https://i.ytimg.com/vi/abc/hqdefault.jpg' },
    })
    expect(radarItemArtwork(video)).toBe('https://i.ytimg.com/vi/abc/hqdefault.jpg')
  })
})

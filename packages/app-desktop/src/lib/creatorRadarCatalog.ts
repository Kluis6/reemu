import type { RadarItem } from './tauri'

export type RadarScope = 'all' | 'live_stream' | 'podcast_episode' | 'video'

export interface RadarSummary {
  total: number
  liveCount: number
  podcastCount: number
  videoCount: number
  unseenCount: number
  communities: { id: string; slug: string; name: string; count: number }[]
}

export interface VideoEmbedTarget {
  mode: 'youtube' | 'twitch' | 'native' | 'external'
  src: string
  externalUrl: string | null
}

function foldSearch(raw: string): string {
  return raw
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .toLowerCase()
    .trim()
}

export function isPodcastKind(kind: string): boolean {
  return kind === 'podcast_episode'
}

export function isLiveKind(kind: string): boolean {
  return kind === 'live_stream'
}

export function isVideoKind(kind: string): boolean {
  return kind === 'video' || kind === 'youtube_video'
}

export function formatMediaDuration(seconds: number | null | undefined): string {
  if (seconds == null || !Number.isFinite(seconds) || seconds <= 0) return '0:00'
  const total = Math.max(0, Math.floor(seconds))
  const h = Math.floor(total / 3600)
  const m = Math.floor((total % 3600) / 60)
  const s = total % 60
  if (h > 0) {
    return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
  }
  return `${m}:${String(s).padStart(2, '0')}`
}

const YT_ID_RE = /^[A-Za-z0-9_-]{11}$/

export function extractYouTubeVideoId(raw: string | null | undefined): string | null {
  if (!raw) return null
  const trimmed = raw.trim()
  if (YT_ID_RE.test(trimmed)) return trimmed
  try {
    const u = new URL(trimmed)
    const host = u.hostname.replace(/^www\./, '').replace(/^m\./, '')
    if (host === 'youtu.be') {
      const seg = u.pathname.split('/').filter(Boolean)[0] ?? ''
      return YT_ID_RE.test(seg) ? seg : null
    }
    if (host === 'youtube.com' || host === 'youtube-nocookie.com') {
      const v = u.searchParams.get('v')
      if (v && YT_ID_RE.test(v)) return v
      const parts = u.pathname.split('/').filter(Boolean)
      if (parts.length >= 2 && ['live', 'embed', 'shorts', 'v'].includes(parts[0])) {
        return YT_ID_RE.test(parts[1]) ? parts[1] : null
      }
    }
  } catch {
    return null
  }
  return null
}

const TWITCH_LOGIN_RE = /^[A-Za-z0-9_]{2,30}$/

export function extractTwitchChannel(raw: string | null | undefined): string | null {
  if (!raw) return null
  const trimmed = raw.trim()
  if (TWITCH_LOGIN_RE.test(trimmed)) return trimmed.toLowerCase()
  try {
    const u = new URL(trimmed)
    const host = u.hostname.replace(/^www\./, '')
    if (host === 'twitch.tv') {
      const seg = u.pathname.split('/').filter(Boolean)[0] ?? ''
      if (seg && seg !== 'videos' && TWITCH_LOGIN_RE.test(seg)) {
        return seg.toLowerCase()
      }
    }
    if (host === 'player.twitch.tv') {
      const ch = u.searchParams.get('channel')
      if (ch && TWITCH_LOGIN_RE.test(ch)) return ch.toLowerCase()
    }
  } catch {
    return null
  }
  return null
}

export function resolveVideoEmbed(item: RadarItem, parentHost?: string): VideoEmbedTarget {
  const externalUrl = item.media.externalUrl ?? item.media.postUrl ?? null
  if (item.media.videoUrl && item.media.videoUrl.startsWith('https://')) {
    return { mode: 'native', src: item.media.videoUrl, externalUrl }
  }

  const platform = (item.media.platform ?? '').toLowerCase()
  const ytId =
    extractYouTubeVideoId(item.media.channelOrVideoId) ??
    extractYouTubeVideoId(item.media.externalUrl)
  if (ytId && (platform === '' || platform === 'youtube')) {
    return {
      mode: 'youtube',
      src: `https://www.youtube-nocookie.com/embed/${encodeURIComponent(ytId)}?autoplay=1&rel=0`,
      externalUrl: externalUrl ?? `https://www.youtube.com/watch?v=${encodeURIComponent(ytId)}`,
    }
  }

  const twitchChannel =
    (platform === 'twitch' ? extractTwitchChannel(item.media.channelOrVideoId) : null) ??
    extractTwitchChannel(item.media.externalUrl)
  if (twitchChannel) {
    const host =
      (parentHost ?? (typeof window !== 'undefined' ? window.location.hostname : '')).trim() ||
      'localhost'
    return {
      mode: 'twitch',
      src: `https://player.twitch.tv/?channel=${encodeURIComponent(twitchChannel)}&parent=${encodeURIComponent(host)}&autoplay=true`,
      externalUrl: externalUrl ?? `https://www.twitch.tv/${encodeURIComponent(twitchChannel)}`,
    }
  }

  return { mode: 'external', src: '', externalUrl }
}

export function summarizeRadarFeed(items: RadarItem[]): RadarSummary {
  let liveCount = 0
  let podcastCount = 0
  let videoCount = 0
  let unseenCount = 0
  const commMap = new Map<string, { id: string; slug: string; name: string; count: number }>()

  for (const item of items) {
    if (isLiveKind(item.kind)) liveCount++
    else if (isPodcastKind(item.kind)) podcastCount++
    else if (isVideoKind(item.kind)) videoCount++
    if (item.unseen) unseenCount++

    const cid = item.community.id || item.community.slug
    if (cid) {
      const prev = commMap.get(cid)
      if (prev) {
        prev.count++
      } else {
        commMap.set(cid, {
          id: cid,
          slug: item.community.slug,
          name: item.community.name || item.community.slug,
          count: 1,
        })
      }
    }
  }

  const communities = Array.from(commMap.values()).sort((a, b) =>
    a.name.localeCompare(b.name, undefined, { sensitivity: 'base' }),
  )

  return {
    total: items.length,
    liveCount,
    podcastCount,
    videoCount,
    unseenCount,
    communities,
  }
}

/**
 * A imagem de um item do Radar: a arte do episódio, a miniatura do vídeo ou,
 * sem as duas (toda live), o logo da comunidade. O avatar de quem publicou
 * nunca entra: o item é da comunidade, não do admin que ligou o canal.
 */
export function radarItemArtwork(item: RadarItem): string | null {
  return item.media.artworkUrl ?? item.media.thumbnailUrl ?? item.community.iconUrl ?? null
}

export function pickLiveSpotlight(items: RadarItem[], limit = 4): RadarItem[] {
  return items
    .filter((it) => isLiveKind(it.kind))
    .slice(0, limit)
}

export function filterRadarItems(
  items: RadarItem[],
  opts: {
    query: string
    scope: RadarScope
    communityId: string
    onlyUnseen: boolean
  },
): RadarItem[] {
  const q = foldSearch(opts.query)
  const filtered = items.filter((item) => {
    if (opts.scope === 'live_stream' && !isLiveKind(item.kind)) return false
    if (opts.scope === 'podcast_episode' && !isPodcastKind(item.kind)) return false
    if (opts.scope === 'video' && !isVideoKind(item.kind)) return false
    if (opts.onlyUnseen && !item.unseen) return false
    if (opts.communityId && opts.communityId !== 'all') {
      const cid = item.community.id || item.community.slug
      if (cid !== opts.communityId) return false
    }
    if (q) {
      const hay = foldSearch(
        `${item.title} ${item.community.name} ${item.community.slug} ${item.publisher.handle}`,
      )
      if (!hay.includes(q)) return false
    }
    return true
  })

  return filtered.sort((a, b) => {
    const aLive = isLiveKind(a.kind) ? 1 : 0
    const bLive = isLiveKind(b.kind) ? 1 : 0
    if (aLive !== bLive) return bLive - aLive
    return b.publishedAt.localeCompare(a.publishedAt)
  })
}

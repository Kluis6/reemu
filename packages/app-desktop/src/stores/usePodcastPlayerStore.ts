import { create } from 'zustand'

export interface PodcastTrack {
  /** Identificador unico da faixa na interface (post_id quando conhecido ou episode_id). */
  id: string
  /** UUID do post no Alvanista usado em `/roster/progress` e `/roster/listen`. */
  postId: string | null
  title: string
  communityId: string
  communityName: string
  communitySlug: string
  publisherHandle: string
  audioUrl: string
  artworkUrl: string | null
  postUrl: string | null
  durationS: number
  initialResumeS: number
}

interface StoredResumeEntry {
  positionS: number
  durationS: number
  completed: boolean
  updatedAt: number
}

const RESUME_STORAGE_KEY = 'reemu.podcast.resume.v1'
const MAX_STORED_ENTRIES = 150

function readStoredMap(): Record<string, StoredResumeEntry> {
  try {
    const raw = localStorage.getItem(RESUME_STORAGE_KEY)
    if (!raw) return {}
    const parsed = JSON.parse(raw) as unknown
    if (!parsed || typeof parsed !== 'object') return {}
    return parsed as Record<string, StoredResumeEntry>
  } catch {
    return {}
  }
}

function writeStoredMap(map: Record<string, StoredResumeEntry>): void {
  try {
    const keys = Object.keys(map)
    if (keys.length > MAX_STORED_ENTRIES) {
      keys
        .sort((a, b) => (map[a]?.updatedAt ?? 0) - (map[b]?.updatedAt ?? 0))
        .slice(0, keys.length - MAX_STORED_ENTRIES)
        .forEach((k) => {
          delete map[k]
        })
    }
    localStorage.setItem(RESUME_STORAGE_KEY, JSON.stringify(map))
  } catch {
    // Armazenamento indisponivel (modo restrito): segue em memoria.
  }
}

export function readLocalPodcastResume(key: string): StoredResumeEntry | null {
  if (!key) return null
  const map = readStoredMap()
  return map[key] ?? null
}

export function saveLocalPodcastResume(
  key: string,
  positionS: number,
  durationS: number,
  completed: boolean,
): void {
  if (!key) return
  const map = readStoredMap()
  map[key] = {
    positionS: completed ? 0 : Math.max(0, Math.floor(positionS)),
    durationS: Math.max(0, Math.floor(durationS)),
    completed,
    updatedAt: Date.now(),
  }
  writeStoredMap(map)
}

export function resolveEffectiveResumeS(
  trackId: string,
  postId: string | null,
  serverResumeS: number | null | undefined,
  serverCompleted: boolean | undefined,
  durationS: number,
): number {
  const local =
    (postId ? readLocalPodcastResume(postId) : null) ?? readLocalPodcastResume(trackId)
  if (local) {
    if (local.completed && local.positionS <= 0) return 0
    if (local.positionS > 0) {
      if (durationS > 0 && local.positionS >= durationS * 0.98) return 0
      return local.positionS
    }
  }
  if (serverCompleted && (!serverResumeS || serverResumeS <= 0)) {
    return 0
  }
  const srv = serverResumeS ?? 0
  if (srv > 0) {
    if (durationS > 0 && srv >= durationS * 0.98) return 0
    return Math.floor(srv)
  }
  return 0
}

export type PodcastCommand =
  | { type: 'play' }
  | { type: 'pause' }
  | { type: 'toggle' }
  | { type: 'seekTo'; seconds: number }
  | { type: 'seekBy'; deltaSeconds: number }
  | { type: 'stop' }

export const PLAYBACK_RATES = [1, 1.25, 1.5, 2] as const
export type PlaybackRate = (typeof PLAYBACK_RATES)[number]

interface PodcastPlayerState {
  track: PodcastTrack | null
  playing: boolean
  positionS: number
  durationS: number
  playbackRate: PlaybackRate
  muted: boolean
  volume: number
  error: string | null
  commandSeq: number
  lastCommand: PodcastCommand | null
  playTrack: (track: PodcastTrack) => void
  updateTrackPostId: (trackId: string, postId: string) => void
  togglePlay: () => void
  pause: () => void
  resume: () => void
  seekTo: (seconds: number) => void
  seekBy: (deltaSeconds: number) => void
  cyclePlaybackRate: () => void
  toggleMute: () => void
  setVolume: (volume: number) => void
  stop: () => void
  syncAudioSnapshot: (patch: {
    playing?: boolean
    positionS?: number
    durationS?: number
    error?: string | null
  }) => void
  reset: () => void
}

const INITIAL_PLAYER = {
  track: null as PodcastTrack | null,
  playing: false,
  positionS: 0,
  durationS: 0,
  playbackRate: 1 as PlaybackRate,
  muted: false,
  volume: 1,
  error: null as string | null,
  commandSeq: 0,
  lastCommand: null as PodcastCommand | null,
}

export const usePodcastPlayerStore = create<PodcastPlayerState>((set, get) => ({
  ...INITIAL_PLAYER,
  playTrack: (next) => {
    const cur = get().track
    if (cur && cur.id === next.id && cur.audioUrl === next.audioUrl) {
      set((s) => ({
        playing: true,
        error: null,
        commandSeq: s.commandSeq + 1,
        lastCommand: { type: 'play' },
      }))
      return
    }
    const resumeS = resolveEffectiveResumeS(
      next.id,
      next.postId,
      next.initialResumeS,
      false,
      next.durationS,
    )
    set((s) => ({
      track: { ...next, initialResumeS: resumeS },
      playing: true,
      positionS: resumeS,
      durationS: Math.max(0, next.durationS || 0),
      error: null,
      commandSeq: s.commandSeq + 1,
      lastCommand: { type: 'play' },
    }))
  },
  updateTrackPostId: (trackId, postId) =>
    set((s) => {
      if (!s.track || s.track.id !== trackId) return s
      return { track: { ...s.track, postId } }
    }),
  togglePlay: () =>
    set((s) => {
      if (!s.track) return s
      return {
        commandSeq: s.commandSeq + 1,
        lastCommand: { type: 'toggle' },
      }
    }),
  pause: () =>
    set((s) => {
      if (!s.track) return s
      return {
        playing: false,
        commandSeq: s.commandSeq + 1,
        lastCommand: { type: 'pause' },
      }
    }),
  resume: () =>
    set((s) => {
      if (!s.track) return s
      return {
        playing: true,
        commandSeq: s.commandSeq + 1,
        lastCommand: { type: 'play' },
      }
    }),
  seekTo: (seconds) =>
    set((s) => {
      if (!s.track) return s
      const clamped = Math.max(0, s.durationS > 0 ? Math.min(s.durationS, seconds) : seconds)
      return {
        positionS: clamped,
        commandSeq: s.commandSeq + 1,
        lastCommand: { type: 'seekTo', seconds: clamped },
      }
    }),
  seekBy: (deltaSeconds) =>
    set((s) => {
      if (!s.track) return s
      return {
        commandSeq: s.commandSeq + 1,
        lastCommand: { type: 'seekBy', deltaSeconds },
      }
    }),
  cyclePlaybackRate: () =>
    set((s) => {
      const idx = PLAYBACK_RATES.indexOf(s.playbackRate)
      const nextRate = PLAYBACK_RATES[(idx + 1) % PLAYBACK_RATES.length]
      return { playbackRate: nextRate }
    }),
  toggleMute: () => set((s) => ({ muted: !s.muted })),
  setVolume: (volume) => set({ volume: Math.max(0, Math.min(1, volume)), muted: volume <= 0 }),
  stop: () =>
    set((s) => ({
      commandSeq: s.commandSeq + 1,
      lastCommand: { type: 'stop' },
    })),
  syncAudioSnapshot: (patch) =>
    set((s) => ({
      playing: patch.playing ?? s.playing,
      positionS: patch.positionS ?? s.positionS,
      durationS: patch.durationS ?? s.durationS,
      error: patch.error !== undefined ? patch.error : s.error,
    })),
  reset: () => set(INITIAL_PLAYER),
}))

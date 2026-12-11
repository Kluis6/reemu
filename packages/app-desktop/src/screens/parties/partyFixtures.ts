import type { PartyDto, PartyMemberDto, RomEntry } from '../../lib/tauri'

export function member(alvaId: string, role = 'guest', status = 'confirmed'): PartyMemberDto {
  return { alvaId, username: alvaId, avatarUrl: null, role, status, presentAt: null }
}

export function party(over: Partial<PartyDto> = {}): PartyDto {
  return {
    id: 'p1',
    postId: 'post1',
    status: 'open',
    startsAt: new Date(Date.now() + 3_600_000).toISOString(),
    startedAt: null,
    closedAt: null,
    note: null,
    hostAlvaId: 'alva_me',
    maxPlayers: 2,
    confirmedCount: 2,
    pendingRequests: 0,
    venue: 'reemu',
    viewerRole: 'host',
    viewerStatus: 'confirmed',
    canPlay: true,
    rateUntil: null,
    game: {
      gameId: 'g1',
      title: 'Super Game',
      coverUrl: null,
      system: 'snes',
      platformId: 3,
      romMd5: null,
      raGameId: null,
    },
    members: [member('alva_me', 'host'), member('alva_you')],
    romId: null,
    ...over,
  }
}

export function emptyList(over: Partial<import('../../lib/tauri').PartyListDto> = {}) {
  return { hosting: [], member: [], invites: [], requests: [], closed: [], ...over }
}

export function romEntry(id: string, over: Partial<RomEntry> = {}): RomEntry {
  return {
    id,
    title: `Jogo ${id}`,
    systemId: 'snes',
    filePath: `C:/jogos/${id}.sfc`,
    boxart: null,
    lastPlayedAt: null,
    addedAt: 1_700_000_000,
    isFavorite: false,
    playTimeSecs: 0,
    ...over,
  }
}

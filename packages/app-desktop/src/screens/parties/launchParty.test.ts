import { beforeEach, describe, expect, it, vi } from 'vitest'

const api = vi.hoisted(() => ({ partyArmLaunch: vi.fn() }))
vi.mock('../../lib/tauri', async (orig) => ({ ...(await orig<typeof import('../../lib/tauri')>()), ...api }))

import '../../i18n'
import { platformLabel } from '../../lib/platform'
import { launchPartyAsHost } from './launchParty'
import { member, party, romEntry } from './partyFixtures'

const ROMS = [romEntry('r1', { title: 'Super Game (USA)', boxart: 'cover://r1' }), romEntry('r2')]

function deps() {
  return {
    navigate: vi.fn(),
    roms: ROMS,
    chosenCoreFor: vi.fn(async () => 'snes9x_libretro' as string | null),
    openWhichRom: vi.fn(),
  }
}

beforeEach(() => vi.clearAllMocks())

describe('launchPartyAsHost', () => {
  it('without_rom_id_opens_which_rom_and_does_not_navigate', async () => {
    const d = deps()
    const p = party({ romId: null })
    await launchPartyAsHost(p, 'alva_me', d)
    expect(d.openWhichRom).toHaveBeenCalledWith(p)
    expect(d.navigate).not.toHaveBeenCalled()
    expect(api.partyArmLaunch).not.toHaveBeenCalled()
  })

  it('a_saved_rom_gone_from_the_library_opens_which_rom', async () => {
    const d = deps()
    const p = party({ romId: 'r_apagada' })
    await launchPartyAsHost(p, 'alva_me', d)
    expect(d.openWhichRom).toHaveBeenCalledWith(p)
    expect(d.navigate).not.toHaveBeenCalled()
  })

  it('with_rom_navigates_with_the_party_intent', async () => {
    const d = deps()
    const p = party({
      romId: 'r1',
      members: [member('alva_me', 'host'), member('alva_req', 'guest', 'requested'), member('alva_you', 'guest', 'invited')],
    })
    await launchPartyAsHost(p, 'alva_me', d)
    expect(d.openWhichRom).not.toHaveBeenCalled()
    expect(api.partyArmLaunch).not.toHaveBeenCalled()
    expect(d.chosenCoreFor).toHaveBeenCalledWith(ROMS[0])
    expect(d.navigate).toHaveBeenCalledTimes(1)
    const [to, opts] = d.navigate.mock.calls[0]
    expect(to).toBe('/play/r1?core=snes9x_libretro')
    expect(opts.state).toEqual({
      coreId: 'snes9x_libretro',
      romPath: 'C:/jogos/r1.sfc',
      title: 'Super Game',
      boxart: 'cover://r1',
      system: platformLabel('snes'),
      netplay: { kind: 'host', partyId: 'p1', inviteAlvaId: 'alva_you' },
    })
  })

  it('without_a_core_opens_the_rom_page_instead_of_playing', async () => {
    const d = deps()
    d.chosenCoreFor.mockResolvedValue(null)
    await launchPartyAsHost(party({ romId: 'r1' }), 'alva_me', d)
    expect(d.navigate).toHaveBeenCalledWith('/rom/r1')
  })
})

import type { NavigateOptions } from 'react-router-dom'
import { platformLabel } from '../../lib/platform'
import type { PartyDto, RomEntry } from '../../lib/tauri'
import type { NetplayLaunchIntent } from '../play/useLaunchInfo'
import { otherMember } from './partyTime'

export interface LaunchPartyDeps {
  navigate: (to: string, options?: NavigateOptions) => void
  /** A biblioteca: a ROM guardada da partida só vale se ainda estiver aqui. */
  roms: readonly RomEntry[]
  /** O core verificado para jogar online que abre a ROM (`usePartyPlay`), ou
   *  nada quando nenhum instalado serve. */
  chosenCoreFor: (rom: RomEntry) => Promise<string | null>
  /** Abre "Qual ROM?" para a partida. */
  openWhichRom: (p: PartyDto) => void
}

/**
 * "Jogar com": o host abre a ROM da partida com a intenção de partida. Sem
 * ROM guardada, ou com uma que saiu da biblioteca, pergunta qual ROM usar.
 * Não arma: a tela de jogo arma antes de cada load (`useGameSession`).
 */
export async function launchPartyAsHost(
  p: PartyDto,
  myAlvaId: string | null,
  deps: LaunchPartyDeps,
): Promise<void> {
  const rom = p.romId ? deps.roms.find((r) => r.id === p.romId) : undefined
  if (!rom) {
    deps.openWhichRom(p)
    return
  }
  const core = await deps.chosenCoreFor(rom)
  if (!core) {
    // Sem core verificado para netplay que abra a ROM: a página do jogo diz
    // que o core não foi verificado e leva aos cores. Abrir com outro faria o
    // lobby falhar (`unverified_core`) depois de o jogo já ter carregado.
    deps.navigate(`/rom/${rom.id}`)
    return
  }
  const other = otherMember(p, myAlvaId)
  const netplay: NetplayLaunchIntent = {
    kind: 'host',
    partyId: p.id,
    ...(other ? { inviteAlvaId: other.alvaId } : {}),
  }
  deps.navigate(`/play/${rom.id}?${new URLSearchParams({ core })}`, {
    state: {
      coreId: core,
      romPath: rom.filePath,
      title: rom.userTitle || p.game.title || rom.title,
      boxart: rom.boxart ?? p.game.coverUrl,
      system: platformLabel(rom.systemId),
      netplay,
    },
  })
}

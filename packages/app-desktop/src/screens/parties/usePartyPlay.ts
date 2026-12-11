import { useQueryClient } from '@tanstack/react-query'
import { useNavigate } from 'react-router-dom'
import { netplayCoreCandidates } from '../../lib/coreChoice'
import {
  listInstalledCores,
  listRoms,
  listSystemCores,
  netplayCoreVerified,
  type PartyDto,
  type RomEntry,
} from '../../lib/tauri'
import { errorToast } from '../../lib/toast'
import { useRealtimeStore } from '../../stores/useRealtimeStore'
import { useToastStore } from '../../stores/useToastStore'
import { launchPartyAsHost } from './launchParty'

/**
 * "Jogar com" do host: relê a biblioteca, garante os cores e abre a ROM da
 * partida (`launchPartyAsHost`) com o primeiro core verificado para netplay
 * entre o padrão do sistema e a lista ranqueada; sem nenhum, leva à página
 * da ROM. Sem a ROM, entrega a partida a `openWhichRom` (a aba Partidas abre
 * "Qual ROM?"; a Início leva à aba). Falha vira toast de erro de partida.
 */
export function usePartyPlay(openWhichRom: (p: PartyDto) => void): (p: PartyDto) => void {
  const qc = useQueryClient()
  const navigate = useNavigate()
  const push = useToastStore((st) => st.push)
  const myAlvaId = useRealtimeStore((st) => st.selfId)

  return (p: PartyDto) => {
    void (async () => {
      try {
        // A biblioteca sempre relida: uma ROM apagada não vira um id morto.
        const [roms, cores, sysDefaults] = await Promise.all([
          qc.fetchQuery({ queryKey: ['roms'], queryFn: listRoms, staleTime: 0 }),
          qc.ensureQueryData({ queryKey: ['installed-cores'], queryFn: listInstalledCores }),
          qc.ensureQueryData({ queryKey: ['system-cores'], queryFn: listSystemCores }),
        ])
        const chosenCoreFor = async (rom: RomEntry) => {
          const ids = netplayCoreCandidates(rom, cores, sysDefaults)
          const verified = await Promise.all(ids.map((id) => netplayCoreVerified(id, rom.id)))
          return ids.find((_, i) => verified[i] != null) ?? null
        }
        await launchPartyAsHost(p, myAlvaId, { navigate, roms, chosenCoreFor, openWhichRom })
      } catch (e) {
        push(errorToast(e, 'party'))
      }
    })()
  }
}

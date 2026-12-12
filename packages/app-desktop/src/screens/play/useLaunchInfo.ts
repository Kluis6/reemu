import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { useLocation, useSearchParams } from "react-router-dom";
import { listRoms } from "../../lib/tauri";

/** `partyId`/`inviteAlvaId`: o host abre uma partida marcada; a sessão
 *  online nasce ligada a ela e o convite vai para quem tem a vaga. */
export type NetplayLaunchIntent =
  | { kind: "host"; partyId?: string; inviteAlvaId?: string | null }
  | { kind: "accept"; sessionId: string };

/** O que a tela de jogo precisa para abrir um jogo. */
export interface LaunchInfo {
  coreId: string;
  romPath: string;
  title: string;
  boxart?: string | null;
  system?: string;
  netplay?: NetplayLaunchIntent;
}

/**
 * Core e arquivo do jogo a abrir: vêm do `navigate(state)` ou, num reload/URL
 * direta, da lista de ROMs + query param `?core=`. `loading` = ainda buscando
 * a lista para resolver.
 */
export function useLaunchInfo(romId: string): { launch: LaunchInfo | null; loading: boolean } {
  const [params] = useSearchParams();
  const locState = (useLocation().state ?? {}) as Partial<LaunchInfo>;
  const stateCore = locState.coreId;
  const statePath = locState.romPath;
  const stateTitle = locState.title;
  const stateBoxart = locState.boxart;
  const stateSystem = locState.system;
  const stateNetplayKind = locState.netplay?.kind;
  const stateNetplaySession =
    locState.netplay?.kind === "accept"
      ? locState.netplay.sessionId
      : undefined;
  const stateNetplayPartyId =
    locState.netplay?.kind === "host" ? locState.netplay.partyId || undefined : undefined;
  const stateNetplayInviteAlvaId =
    locState.netplay?.kind === "host" ? locState.netplay.inviteAlvaId || undefined : undefined;

  const roms = useQuery({
    queryKey: ["roms"],
    queryFn: listRoms,
    retry: false,
    enabled: !statePath,
  });
  const rom = roms.data?.find((r) => r.id === romId);
  const coreParam = params.get("core");
  // Memoizado por primitivos: senão o objeto muda toda render e o efeito de
  // load/unload entra em loop.
  const launch: LaunchInfo | null = useMemo(() => {
    const netplay: NetplayLaunchIntent | undefined =
      stateNetplayKind === "host"
        ? {
            kind: "host",
            ...(stateNetplayPartyId ? { partyId: stateNetplayPartyId } : {}),
            ...(stateNetplayInviteAlvaId ? { inviteAlvaId: stateNetplayInviteAlvaId } : {}),
          }
        : stateNetplayKind === "accept" && stateNetplaySession
          ? { kind: "accept", sessionId: stateNetplaySession }
          : undefined;
    if (stateCore && statePath) {
      return {
        coreId: stateCore,
        romPath: statePath,
        title: stateTitle ?? romId,
        boxart: stateBoxart,
        system: stateSystem,
        netplay,
      };
    }
    if (rom && coreParam) {
      return {
        coreId: coreParam,
        romPath: rom.filePath,
        title: rom.title,
        boxart: rom.boxart,
        system: rom.systemId,
        netplay,
      };
    }
    return null;
  }, [
    stateCore,
    statePath,
    stateTitle,
    stateBoxart,
    stateSystem,
    stateNetplayKind,
    stateNetplaySession,
    stateNetplayPartyId,
    stateNetplayInviteAlvaId,
    rom,
    coreParam,
    romId,
  ]);

  return { launch, loading: roms.isLoading };
}

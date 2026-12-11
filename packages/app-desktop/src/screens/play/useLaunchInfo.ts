import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { useLocation, useSearchParams } from "react-router-dom";
import { listRoms } from "../../lib/tauri";

export const EPHEMERAL_NETPLAY_ROM_ID = "__netplay_ephemeral__";

/** `partyId`/`inviteAlvaId`: o host abre uma partida marcada; a sessão
 *  online nasce ligada a ela e o convite vai para quem tem a vaga. */
export type NetplayLaunchIntent =
  | { kind: "host"; partyId?: string; inviteAlvaId?: string | null }
  | { kind: "accept"; sessionId: string }
  | { kind: "ephemeral"; sessionId: string };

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
    locState.netplay?.kind === "accept" || locState.netplay?.kind === "ephemeral"
      ? locState.netplay.sessionId
      : undefined;
  const stateNetplayPartyId =
    locState.netplay?.kind === "host" ? locState.netplay.partyId || undefined : undefined;
  const stateNetplayInviteAlvaId =
    locState.netplay?.kind === "host" ? locState.netplay.inviteAlvaId || undefined : undefined;
  const isEphemeral = romId === EPHEMERAL_NETPLAY_ROM_ID;

  const roms = useQuery({
    queryKey: ["roms"],
    queryFn: listRoms,
    retry: false,
    enabled: !statePath && !isEphemeral,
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
          : isEphemeral || stateNetplayKind === "ephemeral"
            ? { kind: "ephemeral", sessionId: stateNetplaySession ?? "" }
            : undefined;
    if (isEphemeral) {
      const resolvedCore = stateCore ?? coreParam;
      if (!resolvedCore) return null;
      return {
        coreId: resolvedCore,
        romPath: EPHEMERAL_NETPLAY_ROM_ID,
        title: stateTitle ?? "Netplay",
        boxart: stateBoxart,
        system: stateSystem,
        netplay: { kind: "ephemeral", sessionId: stateNetplaySession ?? "" },
      };
    }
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
    isEphemeral,
  ]);

  return { launch, loading: !isEphemeral && roms.isLoading };
}

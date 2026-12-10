import type { AlvanistaStatus } from '../lib/tauri'
import { useAlvanistaConnect } from './useAlvanistaConnect'

/** Escopos pedidos juntos para jogar online e listar Gamers no lobby. */
export const NETPLAY_SCOPES = ['netplay', 'friends:read']

export function isNetplayAuthorized(
  status: AlvanistaStatus | null | undefined,
): boolean {
  if (!status?.connected || status.ended) return false
  const scopes = status.scopes ?? []
  return scopes.includes('netplay') && scopes.includes('friends:read')
}

export function useNetplayConsent() {
  return useAlvanistaConnect({ scopes: NETPLAY_SCOPES })
}

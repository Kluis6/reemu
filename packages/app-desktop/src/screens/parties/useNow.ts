import { useEffect, useState } from 'react'

/**
 * Agora (ms), relido a cada `stepMs` enquanto `active`: os rótulos "começa
 * em" das partidas andam sozinhos. Ao ativar, relê logo em seguida.
 */
export function useNow(stepMs = 30_000, active = true): number {
  const [now, setNow] = useState(() => Date.now())
  useEffect(() => {
    if (!active) return
    const tick = () => setNow(Date.now())
    const immediate = window.setTimeout(tick, 0)
    const id = window.setInterval(tick, stepMs)
    return () => {
      window.clearTimeout(immediate)
      window.clearInterval(id)
    }
  }, [stepMs, active])
  return now
}

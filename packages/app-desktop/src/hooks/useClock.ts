import { useEffect, useState } from 'react'
import { useBackgroundStore } from './useBackgroundRuntime'

/**
 * Hora atual `HH:MM`, atualizada a cada 30s na topbar. Quando o ReEmu está
 * suspenso no System Tray (`webviewSuspended`), desliga o timer para evitar
 * wakeups desnecessários da WebView e atualiza imediatamente ao restaurar.
 */
export function useClock(): string {
  const suspended = useBackgroundStore((s) => s.webviewSuspended)
  const [now, setNow] = useState(() => new Date())
  useEffect(() => {
    if (suspended) return
    const tick = () => setNow(new Date())
    const immediate = window.setTimeout(tick, 0)
    const id = window.setInterval(tick, 30_000)
    return () => {
      window.clearTimeout(immediate)
      window.clearInterval(id)
    }
  }, [suspended])
  return now.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
}

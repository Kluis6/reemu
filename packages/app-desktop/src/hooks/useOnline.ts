import { useSyncExternalStore } from 'react'

function subscribe(onChange: () => void) {
  window.addEventListener('online', onChange)
  window.addEventListener('offline', onChange)
  return () => {
    window.removeEventListener('online', onChange)
    window.removeEventListener('offline', onChange)
  }
}

/**
 * Se o sistema tem rede, de `navigator.onLine` e dos eventos `online` /
 * `offline`, sem consultar servidor nenhum. Pelo MDN ("Navigator: onLine
 * property"), no Chromium (WebView2) é falso só sem rede local ou roteador:
 * uma rede sem saída para a internet ainda conta como conectada. É o mesmo
 * sinal do ícone de rede da topbar (`NetworkStatus`).
 */
export function useOnline(): boolean {
  return useSyncExternalStore(subscribe, () => navigator.onLine)
}

import type { QueryClient } from '@tanstack/react-query'
import type { TFunction } from 'i18next'
import { useToastStore } from '../stores/useToastStore'
import { downloadCore } from './tauri'
import { errorToast } from './toast'

/**
 * Baixa os núcleos escolhidos um depois do outro, com um aviso de progresso.
 * Roda solto do componente (o onboarding segue enquanto baixa, e a tela pode
 * fechar antes do fim): usa o `QueryClient` e a store de avisos direto.
 */
export async function installCoresInBackground(ids: string[], qc: QueryClient, t: TFunction) {
  if (ids.length === 0) return
  const { push, update } = useToastStore.getState()
  const toastId = crypto.randomUUID()
  push({
    id: toastId,
    message: t('onboarding.coresDownloading', { current: 1, total: ids.length }),
    variant: 'Info',
    durationMs: 0,
    source: 'System',
    progress: 0,
  })
  let ok = 0
  for (const [i, id] of ids.entries()) {
    update(toastId, {
      message: t('onboarding.coresDownloading', { current: i + 1, total: ids.length }),
      progress: i / ids.length,
    })
    try {
      await downloadCore(id)
      ok++
    } catch (e) {
      push(errorToast(e, 'downloadCore'))
    }
  }
  update(toastId, {
    message: t('onboarding.coresInstalled', { count: ok }),
    variant: ok === ids.length ? 'Success' : 'Warning',
    durationMs: 5000,
    progress: undefined,
  })
  void qc.invalidateQueries({ queryKey: ['core-catalog'] })
  void qc.invalidateQueries({ queryKey: ['installed-cores'] })
}

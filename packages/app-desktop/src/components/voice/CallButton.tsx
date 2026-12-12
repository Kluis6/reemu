import { Button, Spinner, Tooltip } from '@fluentui/react-components'
import { CallRegular } from '@fluentui/react-icons'
import { useQuery } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'
import { useHasVoiceScope, useVoiceConsent } from '../../hooks/useVoice'
import { voiceCanCall } from '../../lib/tauri'
import { sysToast } from '../../lib/toast'
import { TOOLTIP_POSITION } from '../../lib/tooltip'
import { voiceErrorKey } from '../../lib/voiceErrors'
import { useToastStore } from '../../stores/useToastStore'
import { useVoiceStore } from '../../stores/useVoiceStore'

/**
 * "Ligar" no cabeçalho da conversa. Some quando a voz está desligada ou a
 * outra pessoa não pode ser chamada. Sem o escopo `voice`, o clique pede o
 * consentimento e liga em seguida (D381): é a única porta para ele aqui.
 */
export function CallButton({
  alvaId,
  label,
  appearance = 'secondary',
}: {
  alvaId: string
  /** Texto do botão; sem ele, só o ícone (com rótulo acessível). */
  label?: string
  appearance?: 'secondary' | 'primary' | 'subtle' | 'transparent'
}) {
  const { t } = useTranslation()
  const push = useToastStore((s) => s.push)
  const phase = useVoiceStore((s) => s.status.phase)
  const hasScope = useHasVoiceScope()
  const consent = useVoiceConsent()

  const can = useQuery({
    queryKey: ['voice-can-call', alvaId, hasScope],
    // Sem o escopo o servidor não responde: o botão fica e leva ao consentimento.
    queryFn: () => (hasScope ? voiceCanCall(alvaId) : Promise.resolve(true)),
    enabled: phase !== 'disabled' && Boolean(alvaId),
    retry: false,
  })

  if (phase === 'disabled' || can.data !== true) return null

  const busy = phase !== 'idle' && phase !== 'ended'

  const onClick = async () => {
    if (!hasScope) {
      const ok = await consent.ask()
      if (!ok) return
    }
    const err = await useVoiceStore.getState().start(alvaId)
    if (err) push(sysToast(t(voiceErrorKey(err)), 'Error'))
  }

  const text = label ?? t('voice.call')
  return (
    <Tooltip positioning={TOOLTIP_POSITION} content={text} relationship="label">
      <Button
        appearance={appearance}
        aria-label={text}
        data-testid="voice-call-button"
        icon={consent.connecting ? <Spinner size="tiny" /> : <CallRegular />}
        disabledFocusable={busy || consent.connecting}
        onClick={() => void onClick()}
      >
        {label}
      </Button>
    </Tooltip>
  )
}

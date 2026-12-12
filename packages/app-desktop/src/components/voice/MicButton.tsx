import { Button, Tooltip } from '@fluentui/react-components'
import { MicOffRegular, MicRegular } from '@fluentui/react-icons'
import { useTranslation } from 'react-i18next'
import { sysToast } from '../../lib/toast'
import { TOOLTIP_POSITION } from '../../lib/tooltip'
import { voiceErrorKey } from '../../lib/voiceErrors'
import { useToastStore } from '../../stores/useToastStore'
import { useVoiceStore } from '../../stores/useVoiceStore'

/**
 * Abre e fecha o microfone da ligação. É o caminho de quem está com outra
 * janela em foco: o atalho de teclado só vale com o ReEmu em foco.
 */
export function MicButton({
  appearance = 'subtle',
  className,
}: {
  appearance?: 'subtle' | 'secondary' | 'transparent'
  className?: string
}) {
  const { t } = useTranslation()
  const micOn = useVoiceStore((s) => s.status.micOn)
  const push = useToastStore((s) => s.push)
  const label = micOn ? t('voice.micOn') : t('voice.micOff')
  return (
    <Tooltip positioning={TOOLTIP_POSITION} content={label} relationship="label">
      <Button
        appearance={appearance}
        className={className}
        aria-label={label}
        aria-pressed={micOn}
        data-testid="voice-mic-button"
        icon={micOn ? <MicRegular /> : <MicOffRegular />}
        onClick={() => {
          void useVoiceStore
            .getState()
            .setMic(!micOn)
            .then((err) => {
              if (err) push(sysToast(t(voiceErrorKey(err)), 'Error'))
            })
        }}
      />
    </Tooltip>
  )
}

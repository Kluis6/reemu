import { Button, Caption1 } from '@fluentui/react-components'
import { CallEndRegular, CallRegular } from '@fluentui/react-icons'
import type { JSX } from 'react'
import { useTranslation } from 'react-i18next'
import { useAnswerCall, useOtherPerson } from '../../hooks/useVoice'
import { sysToast } from '../../lib/toast'
import { voiceErrorKey } from '../../lib/voiceErrors'
import { useToastStore } from '../../stores/useToastStore'
import { selectInCall, selectRingingIn, useVoiceStore } from '../../stores/useVoiceStore'
import { usePauseStyles } from '../../styles/xbox'
import { CallButton } from './CallButton'
import { MicButton } from './MicButton'

/**
 * A voz dentro do menu de pausa: durante a partida nada aparece por cima do
 * jogo, então é aqui que se atende e se recusa. Com ligação ativa, microfone
 * e Desligar; sem ligação, "Ligar para @parceiro".
 */
export function PauseVoiceSection({
  partner,
}: {
  partner: { alvaId: string; username: string } | null
}): JSX.Element | null {
  const { t } = useTranslation()
  const pause = usePauseStyles()
  const phase = useVoiceStore((s) => s.status.phase)
  const ringing = useVoiceStore(selectRingingIn)
  const inCall = useVoiceStore(selectInCall)
  const other = useOtherPerson()
  const answer = useAnswerCall()
  const push = useToastStore((s) => s.push)

  if (phase === 'disabled') return null

  if (ringing && other) {
    return (
      <div data-testid="pause-voice-ringing">
        <Caption1>{t('voice.incoming', { name: other.username })}</Caption1>
        <Button
          size="large"
          appearance="subtle"
          className={pause.item}
          icon={<CallRegular />}
          disabled={answer.connecting}
          data-testid="pause-voice-accept"
          onClick={() => void answer.accept()}
        >
          {answer.hasScope ? t('voice.accept') : t('voice.enableToAnswer')}
        </Button>
        <Button
          size="large"
          appearance="subtle"
          className={pause.item}
          icon={<CallEndRegular />}
          data-testid="pause-voice-decline"
          onClick={() => void answer.decline()}
        >
          {t('voice.decline')}
        </Button>
      </div>
    )
  }

  if (answer.ended) {
    return (
      <Caption1 data-testid="pause-voice-ended" onClick={answer.dismissEnded}>
        {t('voice.callEndedMeanwhile')}
      </Caption1>
    )
  }

  if (inCall && other) {
    return (
      <div data-testid="pause-voice-active">
        <Caption1>{t('voice.inCallWith', { name: other.username })}</Caption1>
        <MicButton appearance="secondary" />
        <Button
          size="large"
          appearance="subtle"
          className={pause.item}
          icon={<CallEndRegular />}
          data-testid="pause-voice-hangup"
          onClick={() => {
            void useVoiceStore
              .getState()
              .hangup()
              .then((err) => {
                if (err) push(sysToast(t(voiceErrorKey(err)), 'Error'))
              })
          }}
        >
          {t('voice.hangup')}
        </Button>
      </div>
    )
  }

  if (partner) {
    return (
      <div data-testid="pause-voice-call">
        <CallButton
          alvaId={partner.alvaId}
          appearance="subtle"
          label={t('voice.callPartner', { name: partner.username })}
        />
      </div>
    )
  }
  return null
}

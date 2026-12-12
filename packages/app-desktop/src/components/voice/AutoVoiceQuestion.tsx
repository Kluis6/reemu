import { Button, MessageBar, MessageBarActions, MessageBarBody } from '@fluentui/react-components'
import { useState, type JSX } from 'react'
import { useTranslation } from 'react-i18next'
import { useHasVoiceScope, useVoiceConsent } from '../../hooks/useVoice'
import { sysToast } from '../../lib/toast'
import { voiceErrorKey } from '../../lib/voiceErrors'
import { autoNetplayAsked, markAutoNetplayAsked } from '../../lib/voicePrefs'
import { useToastStore } from '../../stores/useToastStore'
import { useVoiceStore } from '../../stores/useVoiceStore'

/**
 * A pergunta única do lobby (D387): "Conectar a voz sozinha com @parceiro
 * quando a partida começar?". Sim pede `voice` se faltar e depois grava a
 * preferência; Agora não só fecha. Nos dois casos não volta a perguntar.
 */
export function AutoVoiceQuestion({ partner }: { partner: string }): JSX.Element | null {
  const { t } = useTranslation()
  const phase = useVoiceStore((s) => s.status.phase)
  const autoNetplay = useVoiceStore((s) => s.autoNetplay)
  const hasScope = useHasVoiceScope()
  const consent = useVoiceConsent()
  const push = useToastStore((s) => s.push)
  const [asked, setAsked] = useState(autoNetplayAsked)

  if (asked || autoNetplay || phase === 'disabled') return null

  const finish = () => {
    markAutoNetplayAsked()
    setAsked(true)
  }

  const yes = async () => {
    if (!hasScope) {
      const ok = await consent.ask()
      if (!ok) return
    }
    const err = await useVoiceStore.getState().setAutoNetplay(true)
    if (err) {
      push(sysToast(t(voiceErrorKey(err)), 'Error'))
      return
    }
    finish()
  }

  return (
    <MessageBar intent="info" data-testid="auto-voice-question">
      <MessageBarBody>{t('voice.autoNetplayAsk', { name: partner })}</MessageBarBody>
      <MessageBarActions>
        <Button
          appearance="primary"
          data-testid="auto-voice-yes"
          disabled={consent.connecting}
          onClick={() => void yes()}
        >
          {t('voice.yes')}
        </Button>
        <Button appearance="secondary" data-testid="auto-voice-no" onClick={finish}>
          {t('voice.notNow')}
        </Button>
      </MessageBarActions>
    </MessageBar>
  )
}

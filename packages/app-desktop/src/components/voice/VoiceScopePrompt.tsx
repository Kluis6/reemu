import { Button, MessageBar, MessageBarActions, MessageBarBody } from '@fluentui/react-components'
import { useState, type JSX } from 'react'
import { useTranslation } from 'react-i18next'
import { useAlvanistaCachedStatus } from '../../hooks/useCreatorRadar'
import { useHasVoiceScope, useVoiceConsent } from '../../hooks/useVoice'
import { markScopePromptShown, scopePromptShown } from '../../lib/voicePrefs'
import { useVoiceStore } from '../../stores/useVoiceStore'

/**
 * "Ative a voz para ligar e receber ligações", uma vez (D384), na conversa e
 * no lobby, para quem está conectado sem `voice`. Só o clique em Ativar abre
 * o consentimento; `needsScope` sozinho apenas decide se o aviso aparece.
 */
export function VoiceScopePrompt(): JSX.Element | null {
  const { t } = useTranslation()
  const alva = useAlvanistaCachedStatus().data
  const phase = useVoiceStore((s) => s.status.phase)
  const hasScope = useHasVoiceScope()
  const consent = useVoiceConsent()
  const [hidden, setHidden] = useState(false)
  // Lido uma vez ao montar: marcar como visto não pode apagar o aviso na hora.
  const [alreadyShown] = useState(scopePromptShown)
  const [marked, setMarked] = useState(false)

  const connected = Boolean(alva?.connected && !alva.ended)
  const visible = connected && !hasScope && phase !== 'disabled' && !alreadyShown && !hidden
  if (visible && !marked) {
    markScopePromptShown()
    setMarked(true)
  }
  if (!visible) return null

  return (
    <MessageBar intent="info" data-testid="voice-scope-prompt">
      <MessageBarBody>{t('voice.scopePrompt')}</MessageBarBody>
      <MessageBarActions>
        <Button
          appearance="primary"
          disabled={consent.connecting}
          onClick={() => {
            void consent.ask().then((ok) => ok && setHidden(true))
          }}
        >
          {t('voice.enable')}
        </Button>
        <Button appearance="secondary" onClick={() => setHidden(true)}>
          {t('voice.notNow')}
        </Button>
      </MessageBarActions>
    </MessageBar>
  )
}

import { Avatar, Caption1, makeStyles, tokens } from '@fluentui/react-components'
import { useQuery } from '@tanstack/react-query'
import type { JSX } from 'react'
import { useTranslation } from 'react-i18next'
import { useOtherPerson } from '../../hooks/useVoice'
import { getNetplaySettings } from '../../lib/tauri'
import { selectInMatch, useNetplayStore } from '../../stores/useNetplayStore'
import { selectInCall, useVoiceStore } from '../../stores/useVoiceStore'
import { CallButton } from './CallButton'
import { MicButton } from './MicButton'

const useStyles = makeStyles({
  pill: {
    position: 'fixed',
    top: `calc(${tokens.spacingVerticalL} + 40px)`,
    left: tokens.spacingHorizontalL,
    zIndex: 90,
    display: 'inline-flex',
    alignItems: 'center',
    columnGap: tokens.spacingHorizontalS,
    padding: `${tokens.spacingVerticalXXS} ${tokens.spacingHorizontalS}`,
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'rgba(0, 0, 0, 0.72)',
    color: '#fff',
    boxShadow: tokens.shadow8,
  },
  speaking: {
    boxShadow: `0 0 0 2px ${tokens.colorPaletteGreenBorderActive}`,
    borderRadius: tokens.borderRadiusCircular,
  },
})

/**
 * Voz na barra do netplay: com ligação, quem fala e o botão do microfone;
 * sem ligação, "Ligar para @parceiro". Não bloqueia nada: o toque durante a
 * partida só aparece no menu de pausa.
 */
export function NetplayVoiceHud(): JSX.Element | null {
  const { t } = useTranslation()
  const s = useStyles()
  const inMatch = useNetplayStore(selectInMatch)
  const peer = useNetplayStore((st) => st.status.peer)
  const phase = useVoiceStore((st) => st.status.phase)
  const micOn = useVoiceStore((st) => st.status.micOn)
  const speaking = useVoiceStore((st) => st.status.speaking)
  const inCall = useVoiceStore(selectInCall)
  const other = useOtherPerson()
  // Segue a barra do netplay: com ela escondida, F7 e o menu de pausa mandam.
  const settings = useQuery({
    queryKey: ['netplay-settings'],
    queryFn: getNetplaySettings,
    retry: false,
  })

  if (!inMatch || phase === 'disabled') return null
  if (settings.isLoading || (settings.data && !settings.data.showHud)) return null

  if (inCall && other) {
    const otherSpeaking = speaking.includes(other.alvaId)
    return (
      <div className={s.pill} data-testid="netplay-voice-hud" data-mic={micOn ? 'on' : 'off'}>
        <span className={otherSpeaking ? s.speaking : undefined} data-speaking={otherSpeaking}>
          <Avatar
            name={other.username}
            image={other.avatarUrl ? { src: other.avatarUrl } : undefined}
            size={24}
          />
        </span>
        <Caption1 data-testid="netplay-voice-who">
          {otherSpeaking
            ? t('voice.speaking', { name: other.username })
            : t('voice.inCallWith', { name: other.username })}
        </Caption1>
        <MicButton appearance="transparent" />
      </div>
    )
  }

  if ((phase === 'idle' || phase === 'ended') && peer) {
    return (
      <div className={s.pill} data-testid="netplay-voice-hud">
        <CallButton
          alvaId={peer.alvaId}
          appearance="transparent"
          label={t('voice.callPartner', { name: peer.username })}
        />
      </div>
    )
  }
  return null
}

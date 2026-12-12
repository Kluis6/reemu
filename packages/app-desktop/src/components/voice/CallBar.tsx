import { Avatar, Button, Caption1, Tooltip, makeStyles, tokens } from '@fluentui/react-components'
import { CallEndRegular, DismissRegular, FlagRegular } from '@fluentui/react-icons'
import { useEffect, type JSX } from 'react'
import { useTranslation } from 'react-i18next'
import { useInPlay, useOtherPerson } from '../../hooks/useVoice'
import { sysToast } from '../../lib/toast'
import { TOOLTIP_POSITION } from '../../lib/tooltip'
import { voiceErrorKey } from '../../lib/voiceErrors'
import { selectInCall, useVoiceStore } from '../../stores/useVoiceStore'
import { useToastStore } from '../../stores/useToastStore'
import { CallReportHost } from './CallReportDialog'
import { MicButton } from './MicButton'

export const CALL_ENDED_DISMISS_MS = 6_000

const useStyles = makeStyles({
  bar: {
    position: 'fixed',
    top: tokens.spacingVerticalM,
    left: '50%',
    transform: 'translateX(-50%)',
    // Acima do lobby do netplay (tela cheia) e abaixo dos avisos.
    zIndex: 1000000,
    display: 'inline-flex',
    alignItems: 'center',
    columnGap: tokens.spacingHorizontalM,
    padding: `${tokens.spacingVerticalXS} ${tokens.spacingHorizontalM}`,
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: `${tokens.shadow16}, inset 0 0 0 1px var(--reemuCardStroke)`,
  },
  speaking: {
    boxShadow: `0 0 0 2px ${tokens.colorPaletteGreenBorderActive}`,
    borderRadius: tokens.borderRadiusCircular,
  },
  name: { display: 'flex', flexDirection: 'column' },
})

/**
 * A barra da ligação fora da partida: quem está do outro lado, quem fala,
 * microfone, Denunciar e Desligar. No lobby do netplay (que fica fora do
 * jogo) é ela que mostra "Em ligação com @fulano" depois da partida.
 */
export function CallBar(): JSX.Element | null {
  const { t } = useTranslation()
  const s = useStyles()
  const inPlay = useInPlay()
  const inCall = useVoiceStore(selectInCall)
  const status = useVoiceStore((st) => st.status)
  const other = useOtherPerson()
  const push = useToastStore((st) => st.push)
  const lastOther = useVoiceStore((st) => st.lastOther)
  const endedDismissed = useVoiceStore((st) => st.endedDismissed)
  const endedCallId = status.call?.id ?? null

  useEffect(() => {
    if (inCall && other) useVoiceStore.getState().setLastOther(other)
  }, [inCall, other])

  useEffect(() => {
    if (status.phase !== 'ended' || endedDismissed) return undefined
    const timer = window.setTimeout(() => {
      useVoiceStore.getState().dismissEnded()
    }, CALL_ENDED_DISMISS_MS)
    return () => window.clearTimeout(timer)
  }, [status.phase, endedCallId, endedDismissed])

  if (inPlay) return null
  if (!inCall || !other) {
    // Acabou a ligação: Denunciar segue ao alcance por alguns segundos ou até fechar.
    return (
      <>
        {status.phase === 'ended' && !endedDismissed && lastOther && (
          <div className={s.bar} role="status" data-testid="call-ended-bar">
            <span>
              {t('voice.ended')} @{lastOther.username}
            </span>
            <Button
              appearance="subtle"
              icon={<FlagRegular />}
              data-testid="call-ended-report"
              onClick={() => useVoiceStore.getState().openReport(lastOther.username)}
            >
              {t('voice.report')}
            </Button>
            <Tooltip positioning={TOOLTIP_POSITION} content={t('voice.close')} relationship="label">
              <Button
                appearance="subtle"
                aria-label={t('voice.close')}
                icon={<DismissRegular />}
                data-testid="call-ended-close"
                onClick={() => useVoiceStore.getState().dismissEnded()}
              />
            </Tooltip>
          </div>
        )}
        <CallReportHost />
      </>
    )
  }
  const calling = status.phase === 'outgoing' || status.phase === 'connecting'
  const otherSpeaking = status.speaking.includes(other.alvaId)

  return (
    <>
      <div className={s.bar} role="status" data-testid="call-bar">
        <span className={otherSpeaking ? s.speaking : undefined} data-speaking={otherSpeaking}>
          <Avatar
            name={other.username}
            image={other.avatarUrl ? { src: other.avatarUrl } : undefined}
            size={32}
          />
        </span>
        <span className={s.name}>
          <span>
            {calling
              ? t('voice.calling', { name: other.username })
              : t('voice.inCallWith', { name: other.username })}
          </span>
          {otherSpeaking && <Caption1>{t('voice.speaking', { name: other.username })}</Caption1>}
        </span>
        <MicButton />
        <Tooltip positioning={TOOLTIP_POSITION} content={t('voice.report')} relationship="label">
          <Button
            appearance="subtle"
            aria-label={t('voice.report')}
            data-testid="call-bar-report"
            icon={<FlagRegular />}
            onClick={() => useVoiceStore.getState().openReport(other.username)}
          />
        </Tooltip>
        <Button
          appearance="primary"
          data-testid="call-bar-hangup"
          icon={<CallEndRegular />}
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
      <CallReportHost />
    </>
  )
}

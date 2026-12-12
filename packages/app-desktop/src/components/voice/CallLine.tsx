import { Caption1, makeStyles, tokens } from '@fluentui/react-components'
import { CallRegular } from '@fluentui/react-icons'
import { useTranslation } from 'react-i18next'
import { callMinutes, type VoiceCallOutcome } from '../../lib/voiceCallLine'

const useStyles = makeStyles({
  line: {
    display: 'inline-flex',
    alignItems: 'center',
    columnGap: tokens.spacingHorizontalS,
  },
})

/** A linha da ligação na conversa: atendida (com minutos), perdida ou recusada. */
export function CallLine({
  outcome,
  durationS,
}: {
  outcome: VoiceCallOutcome
  durationS: number
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const text =
    outcome === 'missed'
      ? t('voice.lineMissed')
      : outcome === 'declined'
        ? t('voice.lineDeclined')
        : t('voice.lineAnswered', { minutes: callMinutes(durationS) })
  return (
    <Caption1 className={s.line} data-testid="call-line" data-outcome={outcome}>
      <CallRegular aria-hidden />
      {text}
    </Caption1>
  )
}

import {
  Avatar,
  Body1,
  Button,
  Caption1,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Spinner,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import type { JSX } from 'react'
import { useTranslation } from 'react-i18next'
import { useAnswerCall, useInPlay, useOtherPerson } from '../../hooks/useVoice'
import { DIALOG_FADE_ONLY } from '../../lib/motion'
import { useModalButtonStyles } from '../../styles/buttons'
import { selectRingingIn, useVoiceStore } from '../../stores/useVoiceStore'

const useStyles = makeStyles({
  surface: { maxWidth: '420px', width: 'calc(100vw - 32px)' },
  content: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalM },
  who: { display: 'flex', alignItems: 'center', columnGap: tokens.spacingHorizontalM },
  actions: { flexWrap: 'wrap', justifyContent: 'flex-end' },
})

/**
 * Aviso de ligação recebida, no molde do `LiveSeatDeepLinkDialog`. Só fora
 * da partida: durante o jogo nada aparece por cima (o toque soa e Atender e
 * Recusar ficam no menu de pausa).
 */
export function IncomingCallDialog(): JSX.Element | null {
  const { t } = useTranslation()
  const s = useStyles()
  const btn = useModalButtonStyles()
  const inPlay = useInPlay()
  const ringing = useVoiceStore(selectRingingIn)
  const other = useOtherPerson()
  const answer = useAnswerCall()

  const open = !inPlay && (ringing || answer.ended)
  if (!open) return null

  return (
    <Dialog
      open
      modalType="non-modal"
      onOpenChange={(_, d) => {
        // Esc não recusa: recusar é o botão. Só o aviso de "acabou" fecha.
        if (!d.open && !ringing) answer.dismissEnded()
      }}
      surfaceMotion={DIALOG_FADE_ONLY}
    >
      <DialogSurface className={s.surface} data-testid="incoming-call-dialog">
        <DialogBody>
          <DialogTitle>
            {ringing && other ? t('voice.incoming', { name: other.username }) : t('voice.ended')}
          </DialogTitle>
          <DialogContent className={s.content}>
            {ringing && other && (
              <div className={s.who}>
                <Avatar
                  name={other.username}
                  image={other.avatarUrl ? { src: other.avatarUrl } : undefined}
                  size={48}
                />
                <Body1>@{other.username}</Body1>
              </div>
            )}
            {!ringing && answer.ended && (
              <Body1 data-testid="call-ended-note">{t('voice.callEndedMeanwhile')}</Body1>
            )}
            {answer.connecting && (
              <Caption1>
                <Spinner size="tiny" /> {t('alvanista.waiting')}
              </Caption1>
            )}
          </DialogContent>
          <DialogActions fluid className={s.actions}>
            {ringing ? (
              <>
                <Button className={btn.secondary} onClick={() => void answer.decline()}>
                  {t('voice.decline')}
                </Button>
                <Button
                  appearance="primary"
                  disabled={answer.connecting}
                  onClick={() => void answer.accept()}
                >
                  {answer.hasScope ? t('voice.accept') : t('voice.enableToAnswer')}
                </Button>
              </>
            ) : (
              <Button className={btn.secondary} onClick={answer.dismissEnded}>
                {t('voice.close')}
              </Button>
            )}
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  )
}

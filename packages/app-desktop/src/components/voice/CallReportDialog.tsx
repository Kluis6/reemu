import {
  Button,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  Select,
  Textarea,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { useState } from 'react'
import { useTranslation } from 'react-i18next'
import { alvanistaOpenUser, voiceReport } from '../../lib/tauri'
import { sysToast } from '../../lib/toast'
import { voiceReportErrorKey } from '../../lib/voiceErrors'
import { useModalButtonStyles } from '../../styles/buttons'
import { useToastStore } from '../../stores/useToastStore'
import { useVoiceStore } from '../../stores/useVoiceStore'

const REASONS = ['harassment', 'inappropriate', 'spam', 'other'] as const

const useStyles = makeStyles({
  content: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalM },
})

/**
 * Denúncia da ligação (motivo e descrição). Enviada, oferece "Bloquear
 * @fulano também": o app não tem bloqueio próprio, então leva ao perfil no
 * site, onde o bloqueio mora.
 */
/** A denúncia, aberta pelo estado do store: vive além da ligação. */
export function CallReportHost() {
  const report = useVoiceStore((s) => s.report)
  return (
    <CallReportDialog
      open={report.open}
      username={report.username}
      onClose={() => useVoiceStore.getState().closeReport()}
    />
  )
}

export function CallReportDialog({
  open,
  username,
  onClose,
}: {
  open: boolean
  username: string
  onClose: () => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const btn = useModalButtonStyles()
  const push = useToastStore((st) => st.push)
  const [reason, setReason] = useState<(typeof REASONS)[number]>('harassment')
  const [description, setDescription] = useState('')
  const [sending, setSending] = useState(false)
  const [done, setDone] = useState(false)

  const close = () => {
    setDone(false)
    setDescription('')
    onClose()
  }

  const send = async () => {
    setSending(true)
    try {
      await voiceReport(reason, description.trim())
      setDone(true)
    } catch (e) {
      push(sysToast(t(voiceReportErrorKey(e)), 'Error'))
    } finally {
      setSending(false)
    }
  }

  return (
    <Dialog open={open} onOpenChange={(_, d) => !d.open && close()}>
      <DialogSurface data-testid="voice-report-dialog">
        <DialogBody>
          <DialogTitle>{t('voice.reportTitle', { name: username })}</DialogTitle>
          <DialogContent className={s.content}>
            {done ? (
              <span data-testid="voice-report-done">{t('voice.reportDone')}</span>
            ) : (
              <>
                <Field label={t('voice.reportReason')}>
                  <Select
                    value={reason}
                    onChange={(_, d) => setReason(d.value as (typeof REASONS)[number])}
                  >
                    {REASONS.map((r) => (
                      <option key={r} value={r}>
                        {t(`voice.reasons.${r}`)}
                      </option>
                    ))}
                  </Select>
                </Field>
                <Field
                  label={t('voice.reportDescription')}
                  validationMessage={
                    reason === 'other' && description.trim() === ''
                      ? t('voice.errors.reportDescriptionRequired')
                      : undefined
                  }
                >
                  <Textarea
                    value={description}
                    maxLength={1000}
                    onChange={(_, d) => setDescription(d.value)}
                  />
                </Field>
              </>
            )}
          </DialogContent>
          <DialogActions>
            {done ? (
              <>
                <Button
                  className={btn.secondary}
                  data-testid="voice-also-block"
                  onClick={() => {
                    void alvanistaOpenUser(username).catch(() => {})
                    close()
                  }}
                >
                  {t('voice.alsoBlock', { name: username })}
                </Button>
                <Button appearance="primary" onClick={close}>
                  {t('voice.close')}
                </Button>
              </>
            ) : (
              <>
                <Button className={btn.secondary} onClick={close}>
                  {t('voice.close')}
                </Button>
                <Button
                  appearance="primary"
                  data-testid="voice-report-send"
                  disabled={sending || (reason === 'other' && description.trim() === '')}
                  onClick={() => void send()}
                >
                  {t('voice.reportSend')}
                </Button>
              </>
            )}
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  )
}

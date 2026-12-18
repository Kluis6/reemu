import {
  Button,
  Dialog,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import { ArrowReplyRegular, CopyRegular, DeleteRegular } from '@fluentui/react-icons'
import type { ReactElement } from 'react'
import { useTranslation } from 'react-i18next'
import { DIALOG_FADE_ONLY } from '../lib/motion'
import { useModalButtonStyles } from '../styles/buttons'

const useStyles = makeStyles({
  surface: { maxWidth: '360px' },
  list: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalS },
  item: {
    justifyContent: 'flex-start',
    columnGap: tokens.spacingHorizontalM,
    paddingTop: tokens.spacingVerticalM,
    paddingBottom: tokens.spacingVerticalM,
  },
})

/**
 * Menu de uma mensagem (botão Menu do controle e tecla Menu do teclado; o botão
 * direito do mouse é bloqueado pelo app todo): o mesmo `Dialog` do
 * menu do cartão de jogo. Cada ação é opcional: a que vem `undefined` não
 * aparece. Quem abre decide para onde o foco volta (`onClose`).
 */
export function ChatMessageMenu({
  open,
  onClose,
  onDismiss,
  onReply,
  onCopy,
  onDelete,
}: {
  open: boolean
  /** Uma ação foi escolhida: o menu fecha e a ação decide o foco. */
  onClose: () => void
  /** Esc ou clique fora: fecha sem ação. */
  onDismiss: () => void
  onReply?: () => void
  onCopy?: () => void
  onDelete?: () => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const btn = useModalButtonStyles()
  const item = (label: string, icon: ReactElement, action: () => void, key: string) => (
    <Button
      key={key}
      data-testid={`chat-menu-${key}`}
      className={mergeClasses(s.item, btn.secondary)}
      icon={icon}
      onClick={() => {
        onClose()
        action()
      }}
    >
      {label}
    </Button>
  )
  return (
    <Dialog open={open} onOpenChange={(_, d) => !d.open && onDismiss()} surfaceMotion={DIALOG_FADE_ONLY}>
      <DialogSurface className={s.surface}>
        <DialogBody>
          <DialogTitle>{t('chat.messageOptions')}</DialogTitle>
          <DialogContent className={s.list}>
            {onReply && item(t('chat.reply'), <ArrowReplyRegular />, onReply, 'reply')}
            {onCopy && item(t('chat.copyText'), <CopyRegular />, onCopy, 'copy')}
            {onDelete && item(t('chat.deleteAction'), <DeleteRegular />, onDelete, 'delete')}
          </DialogContent>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  )
}

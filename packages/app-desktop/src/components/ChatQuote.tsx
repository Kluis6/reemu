import { makeStyles, tokens } from '@fluentui/react-components'
import { useTranslation } from 'react-i18next'
import { quotePreview } from '../lib/chatQuote'
import type { PartnerMessageQuote } from '../lib/tauri'

const useStyles = makeStyles({
  quote: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
    minWidth: 0,
    maxWidth: '100%',
    boxSizing: 'border-box',
    padding: `${tokens.spacingVerticalXS} ${tokens.spacingHorizontalS}`,
    border: 'none',
    borderInlineStartWidth: '3px',
    borderInlineStartStyle: 'solid',
    borderInlineStartColor: 'currentColor',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'color-mix(in srgb, currentColor 14%, transparent)',
    color: 'inherit',
    font: 'inherit',
    textAlign: 'start',
  },
  quoteButton: {
    cursor: 'pointer',
    ':hover': { backgroundColor: 'color-mix(in srgb, currentColor 22%, transparent)' },
    ':focus-visible': { outline: `2px solid ${tokens.colorStrokeFocus2}`, outlineOffset: '2px' },
  },
  author: {
    fontSize: tokens.fontSizeBase200,
    lineHeight: tokens.lineHeightBase200,
    fontWeight: tokens.fontWeightSemibold,
  },
  text: {
    fontSize: tokens.fontSizeBase300,
    lineHeight: tokens.lineHeightBase300,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
    opacity: 0.9,
  },
  deleted: { fontStyle: 'italic' },
  busy: { opacity: 0.6 },
})

/**
 * A mensagem que uma resposta cita, dentro da bolha. Com `onOpen` é um botão
 * (leva à original); sem ele, só texto (a original foi apagada). `authorName`
 * vazio não mostra autor: o dela foi removido.
 */
export function ChatQuote({
  quote,
  authorName,
  onOpen,
  busy = false,
}: {
  quote: PartnerMessageQuote
  authorName: string
  onOpen?: () => void
  busy?: boolean
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const text = quotePreview(quote, { image: t('chat.imagePreview'), deleted: t('chat.deleted') })
  const cls = [s.quote, onOpen ? s.quoteButton : '', busy ? s.busy : ''].filter(Boolean).join(' ')
  const content = (
    <>
      {authorName && <span className={s.author}>{authorName}</span>}
      <span className={quote.deleted ? `${s.text} ${s.deleted}` : s.text}>{text}</span>
    </>
  )
  if (!onOpen) {
    return (
      <div className={cls} data-testid="chat-quote">
        {content}
      </div>
    )
  }
  return (
    <button
      type="button"
      className={cls}
      data-testid="chat-quote"
      title={t('chat.openOriginal')}
      aria-label={`${t('chat.openOriginal')}: ${authorName ? `${authorName}: ` : ''}${text}`}
      aria-busy={busy ? true : undefined}
      onClick={onOpen}
    >
      {content}
    </button>
  )
}

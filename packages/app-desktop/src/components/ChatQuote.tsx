import { makeStyles, mergeClasses, tokens } from '@fluentui/react-components'
import { useId } from 'react'
import { useTranslation } from 'react-i18next'
import { quotePreview } from '../lib/chatQuote'
import type { PartnerMessageQuote } from '../lib/tauri'

const useStyles = makeStyles({
  quote: {
    position: 'relative',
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
  // Na minha bolha o texto é branco sobre a cor da marca, já perto do limite
  // de contraste: a citação não tem fundo nem opacidade próprios (a razão é a
  // do corpo da bolha) e só a borda de 3px a marca.
  quoteOwn: { backgroundColor: 'transparent' },
  quoteButton: {
    cursor: 'pointer',
    ':hover': { backgroundColor: 'color-mix(in srgb, currentColor 22%, transparent)' },
    ':focus-visible': { outline: `2px solid ${tokens.colorStrokeFocus2}`, outlineOffset: '2px' },
  },
  quoteButtonOwn: {
    ':hover': { backgroundColor: 'transparent', textDecorationLine: 'underline' },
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
  textOwn: { opacity: 1 },
  deleted: { fontStyle: 'italic' },
  busy: { opacity: 0.6 },
  hidden: {
    position: 'absolute',
    width: '1px',
    height: '1px',
    overflow: 'hidden',
    clipPath: 'inset(50%)',
    whiteSpace: 'nowrap',
  },
})

/**
 * A mensagem que uma resposta cita, dentro da bolha. Com `onOpen` é um botão
 * (leva à original); sem ele, só texto (a original foi apagada). `authorName`
 * vazio não mostra autor: o dela foi removido. `own`: dentro da minha bolha.
 */
export function ChatQuote({
  quote,
  authorName,
  own = false,
  onOpen,
  busy = false,
}: {
  quote: PartnerMessageQuote
  authorName: string
  own?: boolean
  onOpen?: () => void
  busy?: boolean
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const uid = useId()
  const actionId = `${uid}-a`
  const authorId = `${uid}-w`
  const textId = `${uid}-t`
  const text = quotePreview(quote, { image: t('chat.imagePreview'), deleted: t('chat.deleted') })
  const cls = mergeClasses(
    s.quote,
    own && s.quoteOwn,
    onOpen && s.quoteButton,
    onOpen && own && s.quoteButtonOwn,
    busy && s.busy,
  )
  const content = (
    <>
      {authorName && (
        <span id={authorId} className={s.author}>
          {authorName}
        </span>
      )}
      <span id={textId} className={mergeClasses(s.text, own && s.textOwn, quote.deleted && s.deleted)}>
        {text}
      </span>
    </>
  )
  if (!onOpen) {
    return (
      <div className={cls} data-testid="chat-quote">
        {content}
      </div>
    )
  }
  // O nome do botão é a ação mais o que ele mostra, lidos dos próprios trechos.
  const labelledBy = [actionId, authorName ? authorId : null, textId].filter(Boolean).join(' ')
  return (
    <button
      type="button"
      className={cls}
      data-testid="chat-quote"
      aria-labelledby={labelledBy}
      aria-busy={busy ? true : undefined}
      onClick={onOpen}
    >
      <span id={actionId} className={s.hidden}>
        {t('chat.openOriginal')}
      </span>
      {content}
    </button>
  )
}

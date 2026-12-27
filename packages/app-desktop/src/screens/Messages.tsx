import {
  Body1,
  Button,
  Caption1,
  CounterBadge,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  MessageBar,
  MessageBarBody,
  Spinner,
  Textarea,
  Tooltip,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowClockwiseRegular,
  ArrowReplyRegular,
  ArrowUpRegular,
  AttachRegular,
  ChatRegular,
  ChevronLeftRegular,
  ChevronRightRegular,
  DeleteRegular,
  DismissRegular,
  ImageRegular,
  OpenRegular,
  SendRegular,
} from '@fluentui/react-icons'
import { keepPreviousData, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { EmptyState, LoadingState } from '../components/EmptyState'
import { ChatMessageMenu } from '../components/ChatMessageMenu'
import { ChatPattern } from '../components/ChatPattern'
import { ChatQuote } from '../components/ChatQuote'
import {
  messagesRouteFor,
  refreshUnreadMessages,
  useRealtimeAccess,
  useRealtimeConsent,
} from '../hooks/useAlvanistaRealtime'
import { useAlvanistaConnect } from '../hooks/useAlvanistaConnect'
import { useAlvanistaFriends } from '../hooks/useSocial'
import {
  composeMessageBody,
  fileNameOf,
  isChatImagePath,
  parseMessageBody,
} from '../lib/chatImages'
import { copyableText, quoteOfMessage, quotePreview } from '../lib/chatQuote'
import {
  CHAT_MAX_CHARS,
  CONVERSATIONS_KEY,
  CONVERSATIONS_PAGE_SIZE,
  THREAD_PAGE_SIZE,
  appendPending,
  charCount,
  conversationsKey,
  deleteInCache,
  failPending,
  hasOlderMessages,
  isAlvaId,
  isMessageGone,
  markReadFrom,
  maxConfirmedId,
  mergeThreadPage,
  messagePreview,
  realtimeErrorCode,
  realtimeErrorKey,
  removePending,
  resolvePending,
  shouldSendTyping,
  threadKey,
  type ThreadCache,
  type ThreadMessage,
} from '../lib/realtimeChat'
import { sysToast } from '../lib/toast'
import { TOOLTIP_POSITION } from '../lib/tooltip'
import {
  alvanistaChatConversations,
  alvanistaChatDeleteMessage,
  alvanistaChatMarkRead,
  alvanistaChatSend,
  alvanistaChatThread,
  alvanistaChatTyping,
  alvanistaChatUploadImage,
  alvanistaOpenChatImage,
  alvanistaOpenSite,
  alvanistaStageChatImage,
  onWindowFileDrop,
  pickChatImage,
  type PartnerConversation,
  type PartnerMessageQuote,
} from '../lib/tauri'
import { CallButton } from '../components/voice/CallButton'
import { CallLine } from '../components/voice/CallLine'
import { voiceCallMeta } from '../lib/voiceCallLine'
import { VoiceScopePrompt } from '../components/voice/VoiceScopePrompt'
import { DIALOG_FADE_ONLY } from '../lib/motion'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore } from '../stores/useToastStore'
import { useConsoleHubStyles } from '../styles/consoleHub'
import { usePagePanelStyles } from '../styles/pagePanel'

const EMPTY_MESSAGES: ThreadMessage[] = []
const COMPACT = '@media (max-width: 860px)'
const COMPOSER_CONTROL_SIZE = '40px'
/** Páginas que a busca da mensagem original carrega, no máximo. */
const JUMP_MAX_PAGES = 10
/** A que distância do fim a conversa conta como "embaixo" (seguir as novas). */
const STICK_PX = 80
const FLASH_MS = 1500

/**
 * Espaço que a imagem ocupa no texto (`![Imagem](https://cdn…/…-rs.webp)`,
 * uns 110 caracteres): com anexo, o texto tem esse tanto a menos de limite.
 */
const IMAGE_MD_RESERVE = 200

function bytesToBase64(bytes: Uint8Array): string {
  let binary = ''
  const chunk = 0x8000
  for (let i = 0; i < bytes.length; i += chunk) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunk))
  }
  return btoa(binary)
}

type ViewedImage = { url: string; alt: string }

const useStyles = makeStyles({
  columns: {
    display: 'grid',
    gridTemplateColumns: 'minmax(260px, 32%) minmax(0, 1fr)',
    [COMPACT]: { gridTemplateColumns: 'minmax(0, 1fr)', gridTemplateRows: 'minmax(0, 3fr) minmax(0, 2fr)' },
  },
  columnsActive: {
    [COMPACT]: { gridTemplateRows: 'minmax(0, 1fr) minmax(0, 2fr)' },
  },
  contacts: {
    display: 'flex',
    flexDirection: 'column',
    overflow: 'hidden',
    minWidth: 0,
    borderInlineEndWidth: '1px',
    borderInlineEndStyle: 'solid',
    borderInlineEndColor: tokens.colorNeutralStroke2,
    [COMPACT]: { borderInlineEndWidth: 0, borderBottom: `1px solid ${tokens.colorNeutralStroke2}` },
  },
  paneHeader: {
    display: 'flex',
    alignItems: 'center',
    flexShrink: 0,
    boxSizing: 'border-box',
    minHeight: '56px',
    gap: tokens.spacingHorizontalM,
    paddingBlock: tokens.spacingVerticalS,
    paddingInline: tokens.spacingHorizontalL,
    '--reemuControlFill': 'var(--reemuSurface2)',
    '--reemuControlFillHover': 'var(--reemuSurface2Hover)',
    '--reemuControlFillPressed': 'var(--reemuSurface2Pressed)',
  },
  contactsHead: {
    justifyContent: 'space-between',
  },
  contactsTitle: {
    margin: 0,
    fontSize: tokens.fontSizeBase500,
    lineHeight: tokens.lineHeightBase500,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  contactsList: {
    flex: 1,
    overflowY: 'auto',
    padding: tokens.spacingHorizontalM,
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
  },
  groupTitle: {
    margin: '8px 4px 0',
    color: tokens.colorNeutralForeground2,
    fontSize: tokens.fontSizeBase300,
    fontWeight: tokens.fontWeightSemibold,
  },
  selectedContact: { backgroundColor: 'var(--reemuSurface2Selected) !important' },
  info: { margin: 0, color: tokens.colorNeutralForeground2 },
  chatPane: {
    minWidth: 0,
    minHeight: 0,
    display: 'flex',
    flexDirection: 'column',
    backgroundColor: tokens.colorNeutralBackground2,
  },
  centeredState: {
    margin: 'auto',
    paddingBlock: tokens.spacingVerticalM,
    overflowY: 'auto',
    '& h2': { margin: 0 },
  },
  threadActions: { display: 'flex', gap: tokens.spacingHorizontalS, alignItems: 'center', marginInlineStart: 'auto' },
  avatarWrap: { position: 'relative', width: '40px', height: '40px', flexShrink: 0, fontSize: tokens.fontSizeBase400 },
  avatarWrapSm: { width: '32px', height: '32px', fontSize: tokens.fontSizeBase300 },
  avatar: {
    width: '100%',
    height: '100%',
    borderRadius: tokens.borderRadiusCircular,
    objectFit: 'cover',
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: `0 0 0 1px ${tokens.colorNeutralStroke2}`,
  },
  avatarInitial: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    width: '100%',
    height: '100%',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface2)',
    color: 'var(--reemuBrandAccent)',
    fontWeight: tokens.fontWeightSemibold,
    boxShadow: `0 0 0 1px ${tokens.colorNeutralStroke2}`,
  },
  onlineRing: { boxShadow: `0 0 0 2px ${tokens.colorPaletteGreenForeground1}` },
  onlineDot: {
    position: 'absolute',
    right: 0,
    bottom: 0,
    width: '10px',
    height: '10px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: tokens.colorPaletteGreenForeground1,
    boxShadow: '0 0 0 2px var(--reemuSurface1)',
  },
  onlineDotSm: { width: '9px', height: '9px' },
  cardBody: { display: 'flex', flexDirection: 'column', gap: '2px', minWidth: 0, flexGrow: 1 },
  username: {
    fontSize: tokens.fontSizeBase300,
    lineHeight: tokens.lineHeightBase300,
    fontWeight: tokens.fontWeightSemibold,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  previewLine: {
    color: tokens.colorNeutralForeground2,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  previewUnread: { color: tokens.colorNeutralForeground1, fontWeight: tokens.fontWeightSemibold },
  typingLine: { color: 'var(--reemuBrandText)', fontStyle: 'italic' },
  trailing: {
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'flex-end',
    alignSelf: 'flex-start',
    gap: '6px',
    flexShrink: 0,
    color: tokens.colorNeutralForeground2,
  },
  threadPage: {
    position: 'relative',
    display: 'flex',
    flexDirection: 'column',
    flex: 1,
    minHeight: 0,
  },
  threadHead: {
    backgroundColor: 'var(--reemuSurface1)',
  },
  threadHeadText: { display: 'flex', flexDirection: 'column', gap: '2px', minWidth: 0 },
  threadName: {
    margin: 0,
    fontSize: tokens.fontSizeBase400,
    lineHeight: tokens.lineHeightBase400,
    fontWeight: tokens.fontWeightSemibold,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  threadStatus: { color: tokens.colorNeutralForeground2, minHeight: '16px' },
  panelWrap: {
    position: 'relative',
    display: 'flex',
    flexDirection: 'column',
    flexGrow: 1,
    minHeight: 0,
  },
  panel: {
    position: 'relative',
    flexGrow: 1,
    minHeight: 0,
    overflowY: 'auto',
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    padding: tokens.spacingHorizontalM,
    // o rolar do gamepad (scrollIntoView) desliza
    scrollBehavior: 'smooth',
  },
  olderRow: { display: 'flex', justifyContent: 'center', paddingBottom: tokens.spacingVerticalS },
  emptyThread: {
    margin: 'auto',
    color: tokens.colorNeutralForeground2,
    textAlign: 'center',
  },
  row: { display: 'flex', alignItems: 'flex-end', gap: tokens.spacingHorizontalS, maxWidth: '100%' },
  rowOwn: { flexDirection: 'row-reverse', alignSelf: 'flex-end' },
  rowOther: { alignSelf: 'flex-start' },
  bubble: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    minWidth: 0,
    maxWidth: 'min(640px, 100%)',
    padding: `${tokens.spacingVerticalS} ${tokens.spacingHorizontalM}`,
    borderRadius: tokens.borderRadiusLarge,
    overflowWrap: 'anywhere',
    '&[data-flash]': { boxShadow: `0 0 0 3px ${tokens.colorBrandStroke1}` },
  },
  bubbleOther: { backgroundColor: 'var(--reemuSurface1)', color: tokens.colorNeutralForeground1 },
  bubbleOwn: {
    backgroundColor: tokens.colorBrandBackground,
    color: tokens.colorNeutralForegroundOnBrand,
  },
  bubblePending: { opacity: 0.7 },
  bubbleFailed: { boxShadow: `inset 0 0 0 2px ${tokens.colorPaletteRedBorder2}` },
  bubbleMuted: {
    backgroundColor: 'var(--reemuSurface3)',
    color: tokens.colorNeutralForeground2,
    fontStyle: 'italic',
  },
  body: {
    whiteSpace: 'pre-wrap',
    fontSize: tokens.fontSizeBase400,
    lineHeight: tokens.lineHeightBase400,
  },
  meta: {
    fontSize: tokens.fontSizeBase200,
    lineHeight: tokens.lineHeightBase200,
    alignSelf: 'flex-end',
  },
  metaOther: { color: tokens.colorNeutralForeground2 },
  imageBtn: {
    display: 'block',
    alignSelf: 'flex-start',
    maxWidth: 'min(360px, 100%)',
    padding: 0,
    border: 'none',
    background: 'none',
    cursor: 'zoom-in',
    borderRadius: tokens.borderRadiusMedium,
    ':focus-visible': { outline: `2px solid ${tokens.colorStrokeFocus2}`, outlineOffset: '2px' },
  },
  image: {
    display: 'block',
    maxWidth: '100%',
    maxHeight: '280px',
    borderRadius: tokens.borderRadiusMedium,
    objectFit: 'contain',
    backgroundColor: 'var(--reemuSurface3)',
  },
  imageMissing: { fontStyle: 'italic', opacity: 0.8 },
  viewerSurface: { maxWidth: 'min(1200px, 94vw)', width: 'auto' },
  viewerImage: {
    display: 'block',
    maxWidth: '100%',
    maxHeight: '72vh',
    margin: '0 auto',
    borderRadius: tokens.borderRadiusMedium,
    objectFit: 'contain',
  },
  attachChip: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalXS,
    alignSelf: 'flex-start',
    maxWidth: '100%',
    padding: `2px 2px 2px ${tokens.spacingHorizontalS}`,
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  attachName: { overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap', minWidth: 0 },
  dropOverlay: {
    position: 'absolute',
    inset: 0,
    zIndex: 5,
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    gap: tokens.spacingHorizontalS,
    borderRadius: tokens.borderRadiusLarge,
    border: '2px dashed var(--reemuBrandAccent)',
    backgroundColor: 'rgba(0, 0, 0, 0.6)',
    color: '#fff',
    fontSize: tokens.fontSizeBase400,
    fontWeight: tokens.fontWeightSemibold,
    pointerEvents: 'none',
  },
  systemOpen: { alignSelf: 'flex-start', fontStyle: 'normal' },
  rowActions: { display: 'inline-flex', flexWrap: 'wrap', gap: '4px' },
  rowTools: { display: 'inline-flex', alignItems: 'center', gap: tokens.spacingHorizontalS },
  replyStrip: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    minWidth: 0,
    padding: `${tokens.spacingVerticalXS} ${tokens.spacingHorizontalS}`,
    borderRadius: tokens.borderRadiusMedium,
    borderInlineStartWidth: '3px',
    borderInlineStartStyle: 'solid',
    borderInlineStartColor: tokens.colorBrandStroke1,
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  replyStripText: { display: 'flex', flexDirection: 'column', minWidth: 0, flexGrow: 1 },
  replyStripWho: { fontWeight: tokens.fontWeightSemibold },
  replyStripExcerpt: {
    color: tokens.colorNeutralForeground2,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  deleteBtn: {
    color: tokens.colorNeutralForeground3,
    opacity: 0.7,
    ':hover, :focus-visible': { opacity: 1 },
  },
  composer: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXS,
    padding: tokens.spacingHorizontalM,
    backgroundColor: 'var(--reemuSurface1)',
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  composerBar: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalXS,
    padding: '4px 6px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    '&:has(textarea:focus)': {
      outline: `3px solid ${tokens.colorBrandStroke1}`,
      outlineOffset: '3px',
    },
  },
  composerButton: {
    boxSizing: 'border-box',
    flexShrink: 0,
    width: COMPOSER_CONTROL_SIZE,
    height: COMPOSER_CONTROL_SIZE,
    borderRadius: tokens.borderRadiusCircular,
    '--reemuFocusRadius': tokens.borderRadiusCircular,
  },
  sendIcon: { position: 'relative', insetInlineStart: '1.5px' },
  textarea: {
    flex: '1 1 0',
    minWidth: 0,
    height: COMPOSER_CONTROL_SIZE,
    padding: 0,
    border: 0,
    backgroundColor: 'transparent',
    '&::after': { display: 'none' },
    '& textarea': { minWidth: 0, minHeight: 0, paddingBlock: '10px' },
  },
  composerMeta: {
    display: 'flex',
    justifyContent: 'space-between',
    // Mantenha o contador junto da instrução, fora do canto ocupado pelo controle.
    ':global(.reemu-app:has(.reemu-hints))': { justifyContent: 'flex-start' },
    gap: tokens.spacingHorizontalM,
    paddingInline: tokens.spacingHorizontalS,
    color: tokens.colorNeutralForeground3,
  },
  overLimit: { color: tokens.colorPaletteRedForeground1 },
  center: { display: 'flex', justifyContent: 'center', padding: tokens.spacingVerticalXXL },
})

const msgKey = (m: ThreadMessage) => m.tempId ?? `m${m.id}`

let tempSeq = 0

/** Hora de hoje, ou dia e hora de outro dia. */
function formatWhen(iso: string, lang: string): string {
  const at = new Date(iso)
  if (Number.isNaN(at.getTime())) return ''
  const now = new Date()
  const time = at.toLocaleTimeString(lang, { hour: '2-digit', minute: '2-digit' })
  if (at.toDateString() === now.toDateString()) return time
  return `${at.toLocaleDateString(lang, { day: '2-digit', month: '2-digit' })} ${time}`
}

function ChatAvatar({
  username,
  url,
  online,
  small = false,
}: {
  username: string
  url: string | null
  online: boolean
  small?: boolean
}) {
  const s = useStyles()
  const initial = (username.trim()[0] ?? '?').toUpperCase()
  return (
    <span className={mergeClasses(s.avatarWrap, small && s.avatarWrapSm)} aria-hidden>
      {url ? (
        <img className={mergeClasses(s.avatar, online && s.onlineRing)} src={url} alt="" loading="lazy" />
      ) : (
        <span className={mergeClasses(s.avatarInitial, online && s.onlineRing)}>{initial}</span>
      )}
      {online && <span className={mergeClasses(s.onlineDot, small && s.onlineDotSm)} />}
    </span>
  )
}

function ThreadHeader({ name, avatar, online = false, typing = false, otherId }: {
  name?: string
  otherId?: string
  avatar?: string | null
  online?: boolean
  typing?: boolean
}) {
  const { t } = useTranslation()
  const s = useStyles()
  return (
    <header className={mergeClasses(s.paneHeader, s.threadHead)}>
      {name && (
        <>
          <ChatAvatar username={name} url={avatar ?? null} online={online} small />
          <div className={s.threadHeadText}>
            <h2 className={s.threadName}>{name}</h2>
            <Caption1 className={s.threadStatus} aria-live="polite">
              {typing ? t('chat.typing') : online ? t('chat.onlineBadge') : ''}
            </Caption1>
          </div>
        </>
      )}
      <div className={s.threadActions}>
        {otherId && <CallButton alvaId={otherId} />}
        <Tooltip positioning={TOOLTIP_POSITION} content={t('chat.openOnAlvanista')} relationship="label">
          <Button
            appearance="secondary"
            icon={<OpenRegular />}
            onClick={() => void alvanistaOpenSite('chat').catch(() => {})}
          />
        </Tooltip>
      </div>
    </header>
  )
}

/** Sem conta (entrar já pede os escopos) ou sem o escopo `chat`. */
function AccessGate({ connected }: { connected: boolean }) {
  const { t } = useTranslation()
  const s = useStyles()
  const { connect, connecting } = useRealtimeConsent()
  return (
    <EmptyState
      className={s.centeredState}
      art={<ChatRegular />}
      onCard
      title={connected ? t('chat.consentTitle') : t('chat.notConnectedTitle')}
      action={
        <Button appearance="primary" disabledFocusable={connecting} onClick={connect}>
          {connecting
            ? t('realtime.connecting')
            : connected
              ? t('realtime.consentAction')
              : t('chat.connectAction')}
        </Button>
      }
    >
      {connected ? t('chat.consentDesc') : t('chat.notConnectedDesc')}
    </EmptyState>
  )
}

/** Uma imagem do chat; selecionar abre maior. Se não carregar, vira texto. */
function ChatImage({
  url,
  alt,
  onOpen,
  onLoad,
}: {
  url: string
  alt: string
  onOpen: () => void
  onLoad: () => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const [broken, setBroken] = useState(false)
  if (broken) return <span className={s.imageMissing}>{t('chat.imageUnavailable')}</span>
  return (
    <button
      type="button"
      className={s.imageBtn}
      aria-label={t('chat.openImage')}
      title={t('chat.openImage')}
      onClick={onOpen}
    >
      <img
        className={s.image}
        src={url}
        alt={alt}
        loading="lazy"
        onLoad={onLoad}
        onError={() => setBroken(true)}
      />
    </button>
  )
}

/** O texto de uma mensagem, com as imagens (`![alt](url)` do CDN) no lugar. */
function MessageBody({
  body,
  onOpenImage,
  onImageLoad,
}: {
  body: string
  onOpenImage: (img: ViewedImage) => void
  onImageLoad: () => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const parts = useMemo(() => parseMessageBody(body), [body])
  if (parts.length === 0) return <span className={s.body}>{body}</span>
  return (
    <>
      {parts.map((part, i) => {
        if (part.type === 'text') {
          return (
            <span key={i} className={s.body}>
              {part.value}
            </span>
          )
        }
        const alt = part.alt || t('chat.imageAlt')
        return (
          <ChatImage
            key={i}
            url={part.url}
            alt={alt}
            onOpen={() => onOpenImage({ url: part.url, alt })}
            onLoad={onImageLoad}
          />
        )
      })}
    </>
  )
}

function ConversationCard({ conv, selected }: { conv: PartnerConversation; selected: boolean }) {
  const { t, i18n } = useTranslation()
  const c = useConsoleHubStyles()
  const s = useStyles()
  const navigate = useNavigate()
  const online = useRealtimeStore((st) =>
    st.streamConnected ? st.onlineFriendIds.includes(conv.otherId) : conv.online || st.onlineFriendIds.includes(conv.otherId),
  )
  const typing = useRealtimeStore((st) => Boolean(st.typing[conv.otherId]))
  const last = conv.lastMessage
  const unread = conv.unreadCount
  const line = typing
    ? t('chat.typing')
    : !last
      ? t('chat.noMessages')
      : last.deleted
        ? t('chat.deleted')
        : last.isSystem
          ? t('chat.systemPreview')
          : last.senderId !== conv.otherId
            ? t('chat.youPrefix', { text: messagePreview(last.body, t('chat.imagePreview'), 80) })
            : messagePreview(last.body, t('chat.imagePreview'), 80)
  return (
    <button
      type="button"
      className={mergeClasses(c.interactiveCard, selected && s.selectedContact)}
      aria-current={selected ? 'true' : undefined}
      data-testid={`conversation-${conv.otherId}`}
      aria-label={
        unread > 0
          ? t('chat.cardAriaUnread', { user: conv.otherUsername, count: unread })
          : t('chat.cardAria', { user: conv.otherUsername })
      }
      onClick={() => void navigate(messagesRouteFor(conv.otherId))}
    >
      <ChatAvatar username={conv.otherUsername} url={conv.otherAvatarUrl} online={online} />
      <span className={s.cardBody}>
        <span className={s.username}>{conv.otherUsername}</span>
        <Caption1
          className={mergeClasses(s.previewLine, unread > 0 && s.previewUnread, typing && s.typingLine)}
        >
          {line}
        </Caption1>
      </span>
      <span className={s.trailing} aria-hidden>
        {last && <Caption1>{formatWhen(last.createdAt, i18n.language)}</Caption1>}
        {unread > 0 && <CounterBadge count={unread} overflowCount={99} size="small" color="brand" />}
      </span>
    </button>
  )
}

function ConversationList({
  access,
  selected,
}: {
  access: ReturnType<typeof useRealtimeAccess>
  selected: string | null
}) {
  const { t } = useTranslation()
  const c = useConsoleHubStyles()
  const s = useStyles()
  const [page, setPage] = useState(1)
  const { connect, connecting } = useAlvanistaConnect({ scopes: ['friends:read'] })
  const friends = useAlvanistaFriends(access.friends, access.username, access.connectedAt)
  const query = useQuery({
    queryKey: conversationsKey(access.account, page),
    queryFn: () => alvanistaChatConversations({ page, pageSize: CONVERSATIONS_PAGE_SIZE }),
    retry: false,
    staleTime: 0,
    placeholderData: keepPreviousData,
  })

  const data = query.data
  const totalPages =
    data && data.pageSize > 0 ? Math.max(1, Math.ceil(data.total / data.pageSize)) : 1
  const conversations = data?.items ?? []
  const conversationIds = new Set(conversations.map((conv) => conv.otherId))
  const otherFriends = (friends.data ?? []).filter((friend) => isAlvaId(friend.id) && !conversationIds.has(friend.id))
  const needsFriendsConsent = !access.friends || realtimeErrorCode(friends.error) === 'needs_consent'

  return (
    <aside className={s.contacts} aria-label={t('chat.contacts')}>
      <header className={mergeClasses(s.paneHeader, s.contactsHead)}>
        <h2 className={s.contactsTitle}>{t('chat.contacts')}</h2>
        <Tooltip positioning={TOOLTIP_POSITION} content={t('chat.refresh')} relationship="label">
          <Button
            appearance="secondary"
            icon={<ArrowClockwiseRegular />}
            disabledFocusable={query.isFetching || friends.isFetching}
            onClick={() => {
              void query.refetch()
              if (access.friends) void friends.refetch()
            }}
          />
        </Tooltip>
      </header>
      <div className={s.contactsList}>
        {query.isLoading ? (
          <Spinner size="small" label={t('chat.loading')} />
        ) : query.isError ? (
          realtimeErrorCode(query.error) === 'needs_consent' ? (
            <AccessGate connected />
          ) : (
            <Body1 as="p" className={s.info}>{t('chat.errorTitle')}</Body1>
          )
        ) : (
          <>
            <h3 className={s.groupTitle}>{t('chat.statConversations')}</h3>
            {conversations.length === 0 && <Body1 as="p" className={s.info}>{t('chat.emptyTitle')}</Body1>}
            {conversations.map((conv) => (
              <ConversationCard key={conv.otherId} conv={conv} selected={selected === conv.otherId} />
            ))}
            {totalPages > 1 && (
              <div className={c.paginationRow}>
                <Button
                  appearance="subtle"
                  icon={<ChevronLeftRegular />}
                  aria-label={t('chat.prevPage')}
                  disabled={page <= 1 || query.isPlaceholderData}
                  onClick={() => setPage(page - 1)}
                />
                <Caption1>{t('chat.pageIndicator', { page, total: totalPages })}</Caption1>
                <Button
                  appearance="subtle"
                  icon={<ChevronRightRegular />}
                  aria-label={t('chat.nextPage')}
                  disabled={page >= totalPages || query.isPlaceholderData}
                  onClick={() => setPage(page + 1)}
                />
              </div>
            )}
          </>
        )}

        <h3 className={s.groupTitle}>{t('chat.gamers')}</h3>
        {needsFriendsConsent ? (
          <Button appearance="secondary" disabledFocusable={connecting} onClick={connect}>
            {t(connecting ? 'realtime.connecting' : 'chat.allowContacts')}
          </Button>
        ) : friends.isLoading ? (
          <Spinner size="small" label={t('chat.loadingContacts')} />
        ) : friends.isError ? (
          <Body1 as="p" className={s.info}>{t('chat.contactsError')}</Body1>
        ) : otherFriends.length === 0 ? (
          <Body1 as="p" className={s.info}>{t('chat.noMoreContacts')}</Body1>
        ) : (
          otherFriends.map((friend) => (
            <ConversationCard
              key={friend.id}
              selected={selected === friend.id}
              conv={{
                otherId: friend.id,
                otherUsername: friend.username,
                otherAvatarUrl: friend.avatarUrl,
                online: friend.online,
                unreadCount: 0,
                lastMessage: null,
              }}
            />
          ))
        )}
      </div>
    </aside>
  )
}

function ChatThread({ account, otherId }: { account: string | null; otherId: string }) {
  const { t, i18n } = useTranslation()
  const s = useStyles()
  const qc = useQueryClient()
  const push = useToastStore((st) => st.push)
  const selfId = useRealtimeStore((st) => st.selfId)
  const typing = useRealtimeStore((st) => st.typing[otherId])
  const liveOnline = useRealtimeStore((st) => st.onlineFriendIds.includes(otherId))
  const streamConnected = useRealtimeStore((st) => st.streamConnected)
  const [draft, setDraft] = useState('')
  const [loadingOlder, setLoadingOlder] = useState(false)
  const [sendNeedsConsent, setSendNeedsConsent] = useState(false)
  const [toDelete, setToDelete] = useState<ThreadMessage | null>(null)
  const [deleting, setDeleting] = useState(false)
  // Responder: a mensagem citada (faixa sobre o campo de texto), o menu da
  // mensagem, a busca da original e a bolha que acabou de ser alcançada.
  const [replyTarget, setReplyTarget] = useState<PartnerMessageQuote | null>(null)
  // O menu guarda só a chave da mensagem: o que ele mostra e faz vem da lista viva.
  const [menuKey, setMenuKey] = useState<string | null>(null)
  const [searchingFrom, setSearchingFrom] = useState<number | null>(null)
  // Cada pedido de salto é um objeto novo: o efeito não precisa de reset.
  const [jump, setJump] = useState<{ id: number } | null>(null)
  const flashRef = useRef<{ el: Element; timer: ReturnType<typeof setTimeout> } | null>(null)
  const replyRef = useRef<PartnerMessageQuote | null>(null)
  const stripId = useId()
  // Imagem: o caminho escolhido (clipe ou arrastar), o envio em curso, o
  // arrastar por cima da janela e a imagem aberta em tamanho maior.
  const [attached, setAttached] = useState<string | null>(null)
  const [uploading, setUploading] = useState(false)
  const [dragOver, setDragOver] = useState(false)
  const [viewer, setViewer] = useState<ViewedImage | null>(null)
  const listRef = useRef<HTMLDivElement>(null)
  const stickRef = useRef(true)
  const anchorRef = useRef<{ fromBottom: number; firstKey: string } | null>(null)
  const markedOnce = useRef(false)
  const composerRef = useRef<HTMLTextAreaElement>(null)
  const handledJumpRef = useRef<{ id: number } | null>(null)
  // Para onde o foco volta quando o menu da mensagem ou a confirmação fecham.
  const focusBackRef = useRef<HTMLElement | null>(null)
  const aliveRef = useRef(true)
  const searchRef = useRef<object | null>(null)
  useEffect(() => {
    aliveRef.current = true
    return () => {
      aliveRef.current = false
    }
  }, [])

  const query = useQuery({
    queryKey: threadKey(account, otherId),
    queryFn: async () => {
      const page = await alvanistaChatThread(otherId, { page: 1, pageSize: THREAD_PAGE_SIZE })
      // Lido depois da rede: o que o stream e os envios puseram no meio fica.
      return mergeThreadPage(qc.getQueryData<ThreadCache>(threadKey(account, otherId)), page, 1)
    },
    retry: false,
    staleTime: 0,
  })
  const cache = query.data
  const messages = cache?.messages ?? EMPTY_MESSAGES

  // Esta conversa está na tela: o aviso dela não aparece.
  useEffect(() => {
    useRealtimeStore.getState().setOpenConversation(otherId)
    return () => useRealtimeStore.getState().clearOpenConversation(otherId)
  }, [otherId])

  // Marca como lida ao abrir e a cada mensagem nova da outra pessoa.
  const lastIncomingUnreadId = useMemo(() => {
    for (let i = messages.length - 1; i >= 0; i--) {
      const m = messages[i]
      if (!m.tempId && m.senderId === otherId && !m.isRead) return m.id
    }
    return null
  }, [messages, otherId])
  const ready = query.isSuccess
  useEffect(() => {
    if (!ready) return
    if (lastIncomingUnreadId === null && markedOnce.current) return
    markedOnce.current = true
    const upTo = lastIncomingUnreadId ?? Number.POSITIVE_INFINITY
    void alvanistaChatMarkRead(otherId)
      .then(() => {
        qc.setQueryData<ThreadCache>(threadKey(account, otherId), (old) =>
          old ? { ...old, messages: markReadFrom(old.messages, otherId, upTo) } : old,
        )
        // O Rust não sabe quantas eram: a lista de conversas acerta o contador.
        refreshUnreadMessages(qc, account)
      })
      .catch(() => {})
  }, [ready, lastIncomingUnreadId, account, otherId, qc])

  // Rolagem: embaixo quando chega mensagem (se já estava embaixo ou se fui
  // eu que mandei); no mesmo lugar quando entram as anteriores em cima.
  const firstKey = messages.length ? msgKey(messages[0]) : ''
  const lastKey = messages.length ? msgKey(messages[messages.length - 1]) : ''
  useLayoutEffect(() => {
    const el = listRef.current
    if (!el) return
    const anchor = anchorRef.current
    if (anchor && anchor.firstKey !== firstKey) {
      el.scrollTop = el.scrollHeight - anchor.fromBottom
      anchorRef.current = null
      return
    }
    if (stickRef.current) el.scrollTop = el.scrollHeight
  }, [firstKey, lastKey])

  // Imagem carrega depois do texto: se a conversa estava embaixo, continua.
  const keepBottom = () => {
    const el = listRef.current
    if (el && stickRef.current) el.scrollTop = el.scrollHeight
  }

  const updateMessages = (fn: (list: ThreadMessage[], cache: ThreadCache) => ThreadMessage[]) =>
    qc.setQueryData<ThreadCache>(threadKey(account, otherId), (old) =>
      old ? { ...old, messages: fn(old.messages, old) } : old,
    )

  const loadOlder = async () => {
    if (!cache || loadingOlder) return
    const el = listRef.current
    anchorRef.current = el ? { fromBottom: el.scrollHeight - el.scrollTop, firstKey } : null
    setLoadingOlder(true)
    try {
      const next = cache.loadedPages + 1
      const page = await alvanistaChatThread(otherId, { page: next, pageSize: cache.pageSize })
      qc.setQueryData<ThreadCache>(threadKey(account, otherId), (old) => mergeThreadPage(old, page, next))
    } catch (e) {
      anchorRef.current = null
      push(sysToast(t(realtimeErrorKey(e)), 'Error'))
    } finally {
      setLoadingOlder(false)
    }
  }

  const sendBody = (body: string, wanted: PartnerMessageQuote | null = null) => {
    // O que vale é o que é verdade na hora de enviar: original apagada, sem citação.
    const quote = wanted && !isMessageGone(readCache(), wanted.id) ? wanted : null
    const tempId = `tmp-${++tempSeq}`
    const pending: ThreadMessage = {
      id: -tempSeq,
      messageId: tempId,
      tempId,
      afterId: maxConfirmedId(messages),
      senderId: selfId ?? '',
      senderUsername: null,
      senderAvatarUrl: null,
      recipientId: otherId,
      body,
      isRead: false,
      isSystem: false,
      deleted: false,
      createdAt: new Date().toISOString(),
      failed: null,
      replyTo: quote,
    }
    stickRef.current = true
    updateMessages((list, c) => appendPending(list, pending, c.deletedIds))
    // Sem resposta, a chamada leva só os dois argumentos de sempre.
    const sending = quote
      ? alvanistaChatSend(otherId, body, quote.id)
      : alvanistaChatSend(otherId, body)
    sending
      .then((sent) => {
        updateMessages((list, cache) => resolvePending(list, tempId, sent, otherId, cache.deletedIds))
        void qc.invalidateQueries({ queryKey: CONVERSATIONS_KEY })
      })
      .catch((err: unknown) => {
        const code = realtimeErrorCode(err)
        qc.setQueryData<ThreadCache>(threadKey(account, otherId), (old) =>
          old
            ? {
                ...old,
                isFriend: code === 'not_friends' ? false : old.isFriend,
                messages: failPending(old.messages, tempId, code),
              }
            : old,
        )
        if (code === 'needs_consent') setSendNeedsConsent(true)
        // A original sumiu: a faixa (se ainda é dela) sai; o texto fica no
        // balão que falhou, com "Tentar de novo" sem a citação.
        if (code === 'reply_not_found' && quote) {
          setReplyTarget((cur) => (cur?.id === quote.id ? null : cur))
        }
      })
  }

  const trimmed = draft.trim()
  const count = charCount(trimmed)
  const maxChars = attached ? CHAT_MAX_CHARS - IMAGE_MD_RESERVE : CHAT_MAX_CHARS
  const tooLong = count > maxChars
  const canWrite = Boolean(cache?.isFriend)
  const canSend = canWrite && !uploading && !tooLong && (count > 0 || attached !== null)

  // A imagem sobe primeiro; a mensagem sai com o texto e o `![alt](url)`.
  const sendWithImage = async (path: string, text: string) => {
    setUploading(true)
    try {
      const { url } = await alvanistaChatUploadImage(path)
      setAttached(null)
      setDraft('')
      // A faixa é lida de novo: cancelada ou com a original apagada durante o
      // envio da imagem, a mensagem sai sem citação.
      const quote = replyRef.current
      setReplyTarget(null)
      sendBody(composeMessageBody(text, { url, alt: t('chat.imageAlt') }), quote)
    } catch (err) {
      if (realtimeErrorCode(err) === 'needs_consent') {
        setSendNeedsConsent(true)
        return
      }
      push({ ...sysToast(t('chat.imageUploadFailed'), 'Error'), detail: t(realtimeErrorKey(err)) })
    } finally {
      setUploading(false)
    }
  }

  const submit = () => {
    if (!canSend) return
    if (attached) {
      void sendWithImage(attached, trimmed)
      return
    }
    setDraft('')
    setReplyTarget(null)
    sendBody(trimmed, activeReply)
  }

  const attachPath = (path: string) => {
    if (!isChatImagePath(path)) {
      push(sysToast(t('chat.dropNotImage'), 'Warning'))
      return
    }
    setAttached(path)
  }

  const chooseImage = async () => {
    const path = await pickChatImage(t('chat.pickImageTitle'), t('chat.imageFilter'))
    if (path) attachPath(path)
  }

  const handlePaste = (e: React.ClipboardEvent) => {
    if (!canWrite || uploading) return
    const items = Array.from(e.clipboardData?.items ?? [])
    const imageItem = items.find((item) => item.kind === 'file' && item.type.startsWith('image/'))
    const file =
      imageItem?.getAsFile() ??
      Array.from(e.clipboardData?.files ?? []).find((f) => f.type.startsWith('image/')) ??
      null
    if (!file) return
    e.preventDefault()
    void file
      .arrayBuffer()
      .then((buf) => alvanistaStageChatImage(bytesToBase64(new Uint8Array(buf))))
      .then((stagedPath) => setAttached(stagedPath))
      .catch((err: unknown) => {
        push(sysToast(t(realtimeErrorKey(err)), 'Warning'))
      })
  }

  // Arrastar um arquivo para a janela com a conversa aberta anexa a imagem
  // (não envia: dá para escrever junto antes). O Tauri entrega o caminho.
  const dropReadyRef = useRef(false)
  useEffect(() => {
    dropReadyRef.current = canWrite && !uploading
  }, [canWrite, uploading])
  useEffect(() => {
    let alive = true
    let unlisten: (() => void) | null = null
    void onWindowFileDrop((ev) => {
      if (!dropReadyRef.current) {
        setDragOver(false)
        return
      }
      if (ev.type === 'enter') setDragOver(ev.paths.some(isChatImagePath))
      else if (ev.type === 'leave') setDragOver(false)
      else if (ev.type === 'drop') {
        setDragOver(false)
        const image = ev.paths.find(isChatImagePath)
        if (image) setAttached(image)
        else if (ev.paths.length > 0) push(sysToast(t('chat.dropNotImage'), 'Warning'))
      }
    }).then((stop) => {
      if (alive) unlisten = stop
      else stop()
    })
    return () => {
      alive = false
      unlisten?.()
    }
  }, [push, t])

  const onDraftChange = (value: string) => {
    setDraft(value)
    if (value.trim() && shouldSendTyping(otherId)) {
      void alvanistaChatTyping(otherId).catch(() => {})
    }
  }

  const confirmDelete = async () => {
    const target = toDelete
    if (!target) return
    setDeleting(true)
    try {
      await alvanistaChatDeleteMessage(target.id)
      qc.setQueryData<ThreadCache>(threadKey(account, otherId), (old) =>
        old ? deleteInCache(old, target.id) : old,
      )
      void qc.invalidateQueries({ queryKey: CONVERSATIONS_KEY })
      // Os botões da linha somem na próxima renderização: o foco vai direto à
      // conversa, sem depender de quem chega primeiro, o quadro ou a renderização.
      focusBackRef.current = listRef.current
    } catch (e) {
      push({ ...sysToast(t('chat.deleteFailed'), 'Error'), detail: t(realtimeErrorKey(e)) })
    } finally {
      setDeleting(false)
      closeDelete()
    }
  }

  // --- Responder ---------------------------------------------------------

  // A original foi apagada com a faixa aberta: a faixa sai, o rascunho fica.
  const activeReply = replyTarget && canWrite && !isMessageGone(cache, replyTarget.id) ? replyTarget : null
  useLayoutEffect(() => {
    replyRef.current = activeReply
  })

  // Uma função por pergunta, para a linha e o menu não discordarem.
  const canCopyMessage = (m: ThreadMessage) => !m.deleted && !m.isSystem && copyableText(m.body) !== ''
  const canDeleteMessage = (m: ThreadMessage) =>
    m.senderId !== otherId && !m.tempId && !m.deleted && !m.isSystem

  const canReplyTo = (m: ThreadMessage) =>
    canWrite && !m.tempId && m.id > 0 && !m.deleted && !m.isSystem

  const startReply = (m: ThreadMessage) => {
    if (!canReplyTo(m)) return
    setReplyTarget(quoteOfMessage(m))
    composerRef.current?.focus()
  }

  // O foco volta ao que estava (o botão da bolha, ou a conversa) depois que o
  // menu fecha; o do controle não conta para a restauração do `Dialog`.
  // A confirmação de apagar fecha (cancelar, Esc ou apagado): o foco volta ao
  // que abriu o menu ou o botão; se o botão sumiu com a mensagem, à conversa.
  const closeDelete = () => {
    setToDelete(null)
    focusBack()
  }

  const focusBack = () => {
    const target = focusBackRef.current
    requestAnimationFrame(() => {
      if (target?.isConnected) target.focus({ preventScroll: true })
      else listRef.current?.focus({ preventScroll: true })
    })
  }

  const openMenu = (m: ThreadMessage, row: HTMLElement) => {
    const active = document.activeElement
    focusBackRef.current =
      active instanceof HTMLElement &&
      active !== document.body &&
      active !== row &&
      listRef.current?.contains(active)
        ? active
        : (row.querySelector<HTMLElement>('[data-reply-btn], [data-delete-btn]') ?? listRef.current)
    setMenuKey(msgKey(m))
  }

  const copyMessage = (m: ThreadMessage) => {
    const text = copyableText(m.body)
    if (!text) return
    const done = navigator.clipboard
      ? navigator.clipboard.writeText(text)
      : Promise.reject(new Error('clipboard'))
    done.then(
      () => push(sysToast(t('chat.copied'), 'Info')),
      () => push(sysToast(t('chat.copyFailed'), 'Error')),
    )
  }

  // Alcança a bolha do salto depois que ela existe na tela: sem animação
  // (a rolagem suave do painel atrasaria a leitura da posição) e, no fim,
  // "embaixo" vem da posição real, para uma mensagem que chegue depois não
  // puxar a pessoa de volta ao fim, nem deixar de acompanhar se o alvo for o fim.
  // O foco vai a um botão da bolha (o que a navegação por controle alcança),
  // ou à conversa se a bolha não tem nenhum.
  useLayoutEffect(() => {
    if (!jump || handledJumpRef.current === jump) return
    handledJumpRef.current = jump
    const box = listRef.current
    const row = box?.querySelector<HTMLElement>(`[data-message-id="${jump.id}"]`)
    if (!box || !row) {
      push(sysToast(t('chat.originalNotFound'), 'Warning'))
      return
    }
    const active = document.activeElement
    if (!active || active === document.body || box.contains(active)) {
      const target =
        row.querySelector<HTMLElement>('[data-reply-btn]') ??
        row.querySelector<HTMLElement>('[data-delete-btn]') ??
        row.querySelector<HTMLElement>('button[data-testid="chat-quote"]') ??
        box
      target.focus({ preventScroll: true })
    }
    row.scrollIntoView({ block: 'center', behavior: 'instant' })
    stickRef.current = box.scrollHeight - box.scrollTop - box.clientHeight < STICK_PX
    // O anel da bolha alcançada some sozinho.
    const bubble = row.querySelector('[data-bubble]')
    if (flashRef.current) {
      clearTimeout(flashRef.current.timer)
      flashRef.current.el.removeAttribute('data-flash')
    }
    if (bubble) {
      bubble.setAttribute('data-flash', '')
      flashRef.current = {
        el: bubble,
        timer: setTimeout(() => {
          bubble.removeAttribute('data-flash')
          flashRef.current = null
        }, FLASH_MS),
      }
    }
  }, [jump, push, t])
  useEffect(
    () => () => {
      if (flashRef.current) clearTimeout(flashRef.current.timer)
    },
    [],
  )

  const menuMsg = menuKey === null ? undefined : messages.find((m) => msgKey(m) === menuKey)
  const menuReply = menuMsg !== undefined && canReplyTo(menuMsg)
  const menuCopy = menuMsg !== undefined && canCopyMessage(menuMsg)
  const menuDelete = menuMsg !== undefined && canDeleteMessage(menuMsg)
  const menuOpen = menuMsg !== undefined && (menuReply || menuCopy || menuDelete)

  // Se a mensagem do menu some ou perde todas as ações por baixo (confirmou,
  // foi apagada, a amizade acabou), o menu fecha como se tivesse sido dispensado:
  // sem isso a chave ficava guardada (o menu reabria sozinho) e o foco ia ao body.
  const dismissMenu = () => {
    setMenuKey(null)
    focusBack()
  }
  const dismissMenuRef = useRef(dismissMenu)
  useLayoutEffect(() => {
    dismissMenuRef.current = dismissMenu
  })
  useEffect(() => {
    if (menuKey !== null && !menuOpen) dismissMenuRef.current()
  }, [menuKey, menuOpen])

  const readCache = () => qc.getQueryData<ThreadCache>(threadKey(account, otherId))

  // Clique na citação: carrega as páginas anteriores até achar a original (no
  // máximo JUMP_MAX_PAGES) e vai até ela. `stickRef` zera antes de carregar,
  // para a lista não voltar ao fim quando as páginas entram.
  const openQuoted = async (hostId: number, targetId: number) => {
    if (searchRef.current) return
    const had = (c: ThreadCache | undefined) => Boolean(c?.messages.some((m) => m.id === targetId))
    const wasStuck = stickRef.current
    stickRef.current = false
    if (had(readCache())) {
      setJump({ id: targetId })
      return
    }
    const mine = {}
    searchRef.current = mine
    setSearchingFrom(hostId)
    let found = false
    let failure: unknown = null
    try {
      for (let n = 0; n < JUMP_MAX_PAGES; n++) {
        const cur = readCache()
        if (!cur || !hasOlderMessages(cur)) break
        // A pessoa fica onde estava enquanto as páginas entram em cima
        // (o WebKitGTK não ancora a rolagem sozinho).
        const el = listRef.current
        anchorRef.current = el
          ? {
              fromBottom: el.scrollHeight - el.scrollTop,
              firstKey: cur.messages.length ? msgKey(cur.messages[0]) : '',
            }
          : null
        const next = cur.loadedPages + 1
        const page = await alvanistaChatThread(otherId, { page: next, pageSize: cur.pageSize })
        if (!aliveRef.current) return
        qc.setQueryData<ThreadCache>(threadKey(account, otherId), (old) => mergeThreadPage(old, page, next))
        // Deixa a página ser desenhada (e a rolagem ancorada) antes de medir a próxima.
        await new Promise((r) => setTimeout(r, 0))
        if (!aliveRef.current) return
        if (had(readCache())) {
          found = true
          break
        }
      }
    } catch (e) {
      found = false
      failure = e
    } finally {
      // `anchorRef` fica: a rolagem só se ajusta quando a última página é desenhada.
      if (searchRef.current === mine) searchRef.current = null
      if (aliveRef.current) setSearchingFrom(null)
    }
    if (!aliveRef.current) return
    if (found) {
      setJump({ id: targetId })
    } else {
      stickRef.current = wasStuck
      push({
        ...sysToast(t('chat.originalNotFound'), 'Warning'),
        ...(failure ? { detail: t(realtimeErrorKey(failure)) } : {}),
      })
    }
  }

  const quoteAuthor = (q: PartnerMessageQuote) =>
    q.senderId === '' ? '' : q.senderId === otherId ? (cache?.otherUsername ?? '') : t('chat.you')

  if (sendNeedsConsent || (query.isError && realtimeErrorCode(query.error) === 'needs_consent')) {
    return (
      <>
        <ThreadHeader />
        <AccessGate connected />
      </>
    )
  }

  if (query.isLoading) {
    return (
      <>
        <ThreadHeader />
        <LoadingState label={t('chat.loadingThread')} />
      </>
    )
  }

  if (query.isError || !cache) {
    return (
      <>
        <ThreadHeader />
        <EmptyState
          className={s.centeredState}
          onCard
          icon={<ChatRegular />}
          title={t('chat.threadErrorTitle')}
          action={
            <Button appearance="primary" onClick={() => void query.refetch()}>
              {t('realtime.retry')}
            </Button>
          }
        >
          {t(realtimeErrorKey(query.error))}
        </EmptyState>
      </>
    )
  }

  // Com o stream de pé, a presença dele vale (o `online` da leitura envelhece).
  const online = streamConnected ? liveOnline : liveOnline || cache.online
  const name = cache.otherUsername

  return (
    <div className={s.threadPage} onPaste={handlePaste}>
      {dragOver && (
        <div className={s.dropOverlay} data-testid="chat-drop-overlay">
          <ImageRegular aria-hidden />
          {t('chat.dropImage')}
        </div>
      )}
      <ThreadHeader name={name} avatar={cache.otherAvatarUrl} online={online} typing={Boolean(typing)} otherId={otherId} />
      <VoiceScopePrompt />

      {/* Fundo com o padrão de ícones parado; só as mensagens rolam por cima. */}
      <div className={s.panelWrap}>
        <ChatPattern />
        {/* Focável: com o foco aqui, o stick direito (e as setas) rolam a conversa. */}
        <div
          ref={listRef}
          className={s.panel}
          role="log"
          tabIndex={0}
          aria-label={t('chat.title')}
          onScroll={(e) => {
            const el = e.currentTarget
            stickRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80
          }}
        >
          {hasOlderMessages(cache) && (
            <div className={s.olderRow}>
              <Button
                appearance="secondary"
                icon={loadingOlder ? <Spinner size="tiny" /> : <ArrowUpRegular />}
                disabledFocusable={loadingOlder}
                onClick={() => void loadOlder()}
              >
                {loadingOlder ? t('chat.loadingOlder') : t('chat.loadOlder')}
              </Button>
            </div>
          )}
          {messages.length === 0 && <Body1 className={s.emptyThread}>{t('chat.threadEmpty')}</Body1>}
          {messages.map((m) => {
            const own = m.senderId !== otherId
            const muted = m.deleted || m.isSystem
            const canDelete = canDeleteMessage(m)
            const hasMenu = canReplyTo(m) || canCopyMessage(m) || canDelete
            const quote = m.deleted ? null : (m.replyTo ?? null)
            return (
              <div
                key={msgKey(m)}
                className={mergeClasses(s.row, own ? s.rowOwn : s.rowOther)}
                data-testid="chat-message"
                data-message-id={m.tempId ? undefined : m.id}
                data-nav-menu={hasMenu ? '' : undefined}
                data-own={own ? '' : undefined}
                onContextMenu={
                  hasMenu
                    ? (e) => {
                        e.preventDefault()
                        openMenu(m, e.currentTarget)
                      }
                    : undefined
                }
              >
                <div
                  data-bubble=""
                  className={mergeClasses(
                    s.bubble,
                    own ? s.bubbleOwn : s.bubbleOther,
                    muted && s.bubbleMuted,
                    Boolean(m.tempId) && !m.failed && s.bubblePending,
                    Boolean(m.failed) && s.bubbleFailed,
                  )}
                >
                  {quote && (
                    <ChatQuote
                      quote={quote}
                      authorName={quoteAuthor(quote)}
                      own={own}
                      onOpen={quote.deleted ? undefined : () => void openQuoted(m.id, quote.id)}
                      busy={searchingFrom === m.id}
                    />
                  )}
                  {m.deleted ? (
                    <span>{t('chat.deleted')}</span>
                  ) : m.isSystem && voiceCallMeta(m.metadata) ? (
                    <CallLine
                      outcome={voiceCallMeta(m.metadata)!.outcome}
                      durationS={voiceCallMeta(m.metadata)!.durationS}
                    />
                  ) : m.isSystem ? (
                    <>
                      <span>{t('chat.systemMessage')}</span>
                      <Button
                        size="small"
                        appearance="secondary"
                        className={s.systemOpen}
                        icon={<OpenRegular />}
                        onClick={() => void alvanistaOpenSite('chat').catch(() => {})}
                      >
                        {t('chat.openOnAlvanista')}
                      </Button>
                    </>
                  ) : (
                    <MessageBody body={m.body} onOpenImage={setViewer} onImageLoad={keepBottom} />
                  )}
                  <span className={mergeClasses(s.meta, !own && s.metaOther)}>
                    {m.tempId
                      ? m.failed
                        ? t('chat.sendFailed', { reason: t(realtimeErrorKey(m.failed)) })
                        : t('chat.sending')
                      : formatWhen(m.createdAt, i18n.language)}
                  </span>
                </div>
                {(canReplyTo(m) || canDelete) && (
                  <span className={s.rowTools}>
                    {canReplyTo(m) && (
                      <Button
                        size="small"
                        appearance="subtle"
                        className={s.deleteBtn}
                        data-reply-btn=""
                        icon={<ArrowReplyRegular />}
                        aria-label={t('chat.reply')}
                        title={t('chat.reply')}
                        onClick={() => startReply(m)}
                      />
                    )}
                    {canDelete && (
                      <Button
                        size="small"
                        appearance="subtle"
                        className={s.deleteBtn}
                        data-delete-btn=""
                        icon={<DeleteRegular />}
                        aria-label={t('chat.deleteAction')}
                        title={t('chat.deleteAction')}
                        onClick={(e) => {
                          focusBackRef.current = e.currentTarget
                          setToDelete(m)
                        }}
                      />
                    )}
                  </span>
                )}
                {m.tempId && m.failed && (
                  <span className={s.rowActions}>
                    {m.failed !== 'not_friends' && (
                      <Button
                        size="small"
                        appearance="secondary"
                        onClick={() => {
                          updateMessages((list) => removePending(list, m.tempId!))
                          sendBody(m.body, m.replyTo ?? null)
                        }}
                      >
                        {t('chat.retrySend')}
                      </Button>
                    )}
                    <Button
                      size="small"
                      appearance="subtle"
                      onClick={() => updateMessages((list) => removePending(list, m.tempId!))}
                    >
                      {t('chat.discard')}
                    </Button>
                  </span>
                )}
              </div>
            )
          })}
        </div>
      </div>

      {!canWrite && (
        <MessageBar intent="warning">
          <MessageBarBody>{t('realtime.errors.notFriends')}</MessageBarBody>
        </MessageBar>
      )}

      <div className={s.composer}>
        {activeReply && (
          <div className={s.replyStrip} data-testid="chat-reply-strip">
            <ArrowReplyRegular aria-hidden />
            <span className={s.replyStripText} id={stripId}>
              <Caption1 className={s.replyStripWho}>
                {activeReply.senderId === otherId
                  ? t('chat.replyingTo', { user: name })
                  : t('chat.replyingToSelf')}
              </Caption1>
              <Caption1 className={s.replyStripExcerpt}>
                {quotePreview(activeReply, {
                  image: t('chat.imagePreview'),
                  deleted: t('chat.deleted'),
                })}
              </Caption1>
            </span>
            <Button
              size="small"
              appearance="subtle"
              icon={<DismissRegular />}
              aria-label={t('chat.cancelReply')}
              title={t('chat.cancelReply')}
              onClick={() => {
                setReplyTarget(null)
                const field = composerRef.current
                // Durante o envio de imagem o campo está desabilitado e não
                // aceita foco: a conversa recebe, nunca o body.
                if (field && !field.disabled) field.focus()
                else listRef.current?.focus({ preventScroll: true })
              }}
            />
          </div>
        )}
        {attached && (
          <span className={s.attachChip} data-testid="chat-attachment">
            <ImageRegular aria-hidden />
            <Caption1 className={s.attachName}>
              {t('chat.attachedImage', { name: fileNameOf(attached) })}
            </Caption1>
            <Button
              size="small"
              appearance="subtle"
              icon={<DismissRegular />}
              aria-label={t('chat.removeImage')}
              title={t('chat.removeImage')}
              disabled={uploading}
              onClick={() => setAttached(null)}
            />
          </span>
        )}
        <div className={s.composerBar}>
          <Tooltip positioning={TOOLTIP_POSITION} content={t('chat.attachImage')} relationship="label">
            <Button
              className={mergeClasses(s.composerButton, 'reemu-chat-attach')}
              appearance="subtle"
              size="large"
              icon={<AttachRegular />}
              disabled={!canWrite || uploading}
              onClick={() => void chooseImage()}
            />
          </Tooltip>
          <Textarea
            className={mergeClasses(s.textarea, 'reemu-no-ring')}
            appearance="filled-darker"
            resize="none"
            rows={1}
            value={draft}
            disabled={!canWrite || uploading}
            placeholder={t('chat.composerPlaceholder')}
            aria-label={t('chat.composerLabel', { user: name })}
            aria-describedby={activeReply ? stripId : undefined}
            ref={composerRef}
            onChange={(_, d) => onDraftChange(d.value)}
            onKeyDown={(e) => {
              // Esc com a faixa de resposta aberta só cancela a resposta.
              if (e.key === 'Escape' && activeReply && !e.nativeEvent.isComposing) {
                e.preventDefault()
                setReplyTarget(null)
                return
              }
              if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault()
                submit()
              }
            }}
          />
          <Tooltip positioning={TOOLTIP_POSITION} content={t('chat.send')} relationship="label">
            <Button
              className={s.composerButton}
              appearance="primary"
              size="large"
              icon={uploading ? <Spinner size="tiny" /> : <SendRegular className={s.sendIcon} />}
              disabled={!canSend}
              onClick={submit}
            />
          </Tooltip>
        </div>
        <span className={s.composerMeta}>
          <Caption1>{uploading ? t('chat.uploadingImage') : t('chat.composerHint')}</Caption1>
          <Caption1 className={mergeClasses(tooLong && s.overLimit)}>
            {t('chat.charCount', { count, max: maxChars })}
          </Caption1>
        </span>
      </div>

      <Dialog
        open={viewer !== null}
        onOpenChange={(_, d) => {
          if (!d.open) setViewer(null)
        }}
        surfaceMotion={DIALOG_FADE_ONLY}
      >
        <DialogSurface className={s.viewerSurface}>
          <DialogBody>
            <DialogTitle>{t('chat.imageViewerTitle')}</DialogTitle>
            <DialogContent>
              {viewer && <img className={s.viewerImage} src={viewer.url} alt={viewer.alt} />}
            </DialogContent>
            <DialogActions>
              <Button
                appearance="secondary"
                icon={<OpenRegular />}
                onClick={() => {
                  if (viewer) void alvanistaOpenChatImage(viewer.url).catch(() => {})
                }}
              >
                {t('chat.imageOpenBrowser')}
              </Button>
              <Button appearance="primary" onClick={() => setViewer(null)}>
                {t('chat.close')}
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>

      <ChatMessageMenu
        open={menuOpen}
        onClose={() => setMenuKey(null)}
        onDismiss={() => {
          setMenuKey(null)
          focusBack()
        }}
        onReply={menuMsg && menuReply ? () => startReply(menuMsg) : undefined}
        onCopy={
          menuMsg && menuCopy
            ? () => {
                copyMessage(menuMsg)
                focusBack()
              }
            : undefined
        }
        onDelete={menuMsg && menuDelete ? () => setToDelete(menuMsg) : undefined}
      />

      <Dialog
        open={toDelete !== null}
        onOpenChange={(_, d) => {
          if (!d.open && !deleting) closeDelete()
        }}
        surfaceMotion={DIALOG_FADE_ONLY}
      >
        <DialogSurface>
          <DialogBody>
            <DialogTitle>{t('chat.deleteTitle')}</DialogTitle>
            <DialogContent>{t('chat.deleteBody')}</DialogContent>
            <DialogActions>
              <Button
                appearance="primary"
                disabledFocusable={deleting}
                icon={deleting ? <Spinner size="tiny" /> : <DeleteRegular />}
                onClick={() => void confirmDelete()}
              >
                {t('chat.deleteConfirm')}
              </Button>
              <Button appearance="secondary" disabled={deleting} onClick={closeDelete}>
                {t('common.cancel')}
              </Button>
            </DialogActions>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </div>
  )
}

/**
 * Mensagens: o chat direto do Alvanista (escopo `chat`). `/mensagens` lista
 * as conversas; `/mensagens?c=<AlvaID>` abre uma. Tudo chega pelo stream do
 * `useAlvanistaRealtimeEvents` (montado na raiz), que atualiza estes caches.
 */
export function Messages() {
  const { t } = useTranslation()
  const [params] = useSearchParams()
  const access = useRealtimeAccess()
  const panel = usePagePanelStyles()
  const s = useStyles()
  const other = params.get('c')
  const selected = isAlvaId(other) ? other : null

  return (
    <div className={panel.root} data-messages-panel="">
      <div className={panel.page}>
        {!access.ready || !access.chat ? (
          <div className={panel.card}>
            {access.ready ? <AccessGate connected={access.connected} /> : <LoadingState />}
          </div>
        ) : (
          <div className={mergeClasses(panel.card, s.columns, !!selected && s.columnsActive)}>
            <ConversationList key={access.account} access={access} selected={selected} />
            <section className={s.chatPane} aria-label={t('chat.conversationPanel')}>
              {selected ? (
                <ChatThread key={JSON.stringify([access.account, selected])} account={access.account} otherId={selected} />
              ) : (
                <EmptyState
                  className={s.centeredState}
                  art={<ChatRegular />}
                  onCard
                  title={t('chat.selectContact')}
                >
                  {t('chat.subtitle')}
                </EmptyState>
              )}
            </section>
          </div>
        )}
      </div>
    </div>
  )
}

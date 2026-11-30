import {
  Badge,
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
  Title2,
  Title3,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowClockwiseRegular,
  ArrowUpRegular,
  AttachRegular,
  ChatRegular,
  ChevronLeftRegular,
  ChevronRightRegular,
  DeleteRegular,
  DismissRegular,
  ImageRegular,
  OpenRegular,
  PeopleRegular,
  SendRegular,
} from '@fluentui/react-icons'
import { keepPreviousData, useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { EmptyState, LoadingState } from '../components/EmptyState'
import {
  messagesRouteFor,
  refreshUnreadMessages,
  useRealtimeAccess,
  useRealtimeConsent,
} from '../hooks/useAlvanistaRealtime'
import {
  composeMessageBody,
  fileNameOf,
  isChatImagePath,
  parseMessageBody,
} from '../lib/chatImages'
import { navigateBack } from '../lib/focusNav'
import {
  CHAT_MAX_CHARS,
  CONVERSATIONS_KEY,
  CONVERSATIONS_PAGE_SIZE,
  THREAD_PAGE_SIZE,
  charCount,
  conversationsKey,
  failPending,
  hasOlderMessages,
  isAlvaId,
  markDeleted,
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
  onWindowFileDrop,
  pickChatImage,
  type PartnerConversation,
} from '../lib/tauri'
import { DIALOG_FADE_ONLY } from '../lib/motion'
import { useRealtimeStore } from '../stores/useRealtimeStore'
import { useToastStore } from '../stores/useToastStore'
import { useConsoleHubStyles } from '../styles/consoleHub'
import { PAGE_PAD_B, PAGE_TOP } from '../styles/metrics'

const EMPTY_MESSAGES: ThreadMessage[] = []
/**
 * Espaço que a imagem ocupa no texto (`![Imagem](https://cdn…/…-rs.webp)`,
 * uns 110 caracteres): com anexo, o texto tem esse tanto a menos de limite.
 */
const IMAGE_MD_RESERVE = 200

type ViewedImage = { url: string; alt: string }

const useStyles = makeStyles({
  avatarWrap: { position: 'relative', width: '52px', height: '52px', flexShrink: 0 },
  avatarWrapSm: { width: '44px', height: '44px' },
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
    fontSize: '19px',
    boxShadow: `0 0 0 1px ${tokens.colorNeutralStroke2}`,
  },
  onlineRing: { boxShadow: `0 0 0 2px ${tokens.colorPaletteGreenForeground1}` },
  onlineDot: {
    position: 'absolute',
    right: 0,
    bottom: 0,
    width: '13px',
    height: '13px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: tokens.colorPaletteGreenForeground1,
    boxShadow: '0 0 0 2px var(--reemuSurface1)',
  },
  cardBody: { display: 'flex', flexDirection: 'column', gap: '4px', minWidth: 0, flexGrow: 1 },
  nameLine: { display: 'flex', alignItems: 'center', gap: tokens.spacingHorizontalXS, minWidth: 0 },
  username: {
    fontSize: '15px',
    lineHeight: '20px',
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
    gap: '6px',
    flexShrink: 0,
    color: tokens.colorNeutralForeground3,
  },
  // Conversa aberta: cabeçalho, mensagens que rolam e o campo fixo embaixo,
  // na altura útil da página (o `.scroll` da casca já tem as margens).
  threadPage: {
    position: 'relative',
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalM,
    height: `calc(100vh - var(--reemuPageTop, ${PAGE_TOP}px) - var(--reemuScrollPadB, ${PAGE_PAD_B}px) - var(--reemuInsetY, 0px))`,
    minHeight: '420px',
  },
  threadHead: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  threadHeadText: { display: 'flex', flexDirection: 'column', gap: '2px', minWidth: 0 },
  threadName: { margin: 0, overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' },
  threadStatus: { color: tokens.colorNeutralForeground2, minHeight: '16px' },
  panel: {
    flexGrow: 1,
    minHeight: 0,
    overflowY: 'auto',
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    // o rolar do gamepad (scrollIntoView) desliza
    scrollBehavior: 'smooth',
  },
  olderRow: { display: 'flex', justifyContent: 'center', paddingBottom: tokens.spacingVerticalS },
  emptyThread: {
    margin: 'auto',
    color: tokens.colorNeutralForeground2,
    textAlign: 'center',
  },
  row: { display: 'flex', alignItems: 'flex-end', gap: tokens.spacingHorizontalXS, maxWidth: '100%' },
  rowOwn: { flexDirection: 'row-reverse', alignSelf: 'flex-end' },
  rowOther: { alignSelf: 'flex-start' },
  bubble: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    maxWidth: 'min(640px, 72vw)',
    padding: `${tokens.spacingVerticalS} ${tokens.spacingHorizontalM}`,
    borderRadius: tokens.borderRadiusLarge,
    overflowWrap: 'anywhere',
  },
  bubbleOther: { backgroundColor: 'var(--reemuSurface2)', color: tokens.colorNeutralForeground1 },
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
  body: { whiteSpace: 'pre-wrap' },
  imageBtn: {
    display: 'block',
    padding: 0,
    border: 'none',
    background: 'none',
    cursor: 'zoom-in',
    borderRadius: tokens.borderRadiusMedium,
    ':focus-visible': { outline: `2px solid ${tokens.colorStrokeFocus2}`, outlineOffset: '2px' },
  },
  image: {
    display: 'block',
    maxWidth: 'min(360px, 60vw)',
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
    color: tokens.colorNeutralForeground1,
    fontSize: tokens.fontSizeBase400,
    fontWeight: tokens.fontWeightSemibold,
    pointerEvents: 'none',
  },
  meta: { fontSize: tokens.fontSizeBase100, opacity: 0.8, alignSelf: 'flex-end' },
  systemOpen: { alignSelf: 'flex-start', fontStyle: 'normal' },
  rowActions: { display: 'inline-flex', flexWrap: 'wrap', gap: '4px' },
  deleteBtn: {
    color: tokens.colorNeutralForeground3,
    opacity: 0.7,
    ':hover, :focus-visible': { opacity: 1 },
  },
  composer: {
    display: 'flex',
    alignItems: 'flex-end',
    gap: tokens.spacingHorizontalS,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    ['--colorNeutralBackground2' as string]: 'var(--reemuSurface2)',
    ['--colorNeutralBackground3' as string]: 'var(--reemuSurface3)',
  },
  composerField: { display: 'flex', flexDirection: 'column', gap: '4px', flexGrow: 1, minWidth: 0 },
  textarea: { width: '100%', '& textarea': { maxHeight: '160px' } },
  composerMeta: {
    display: 'flex',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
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
      {online && <span className={s.onlineDot} />}
    </span>
  )
}

function BackButton() {
  const { t } = useTranslation()
  const c = useConsoleHubStyles()
  const navigate = useNavigate()
  return (
    <Button
      appearance="secondary"
      className={c.solidBtn}
      icon={<ChevronLeftRegular />}
      onClick={() => navigateBack(navigate)}
    >
      {t('hints.back')}
    </Button>
  )
}

function OpenSiteButton() {
  const { t } = useTranslation()
  const c = useConsoleHubStyles()
  return (
    <Button
      appearance="secondary"
      className={c.solidBtn}
      icon={<OpenRegular />}
      onClick={() => void alvanistaOpenSite('chat').catch(() => {})}
    >
      {t('chat.openOnAlvanista')}
    </Button>
  )
}

/** Sem conta (entrar já pede os escopos) ou sem o escopo `chat`. */
function AccessGate({ connected }: { connected: boolean }) {
  const { t } = useTranslation()
  const c = useConsoleHubStyles()
  const { connect, connecting } = useRealtimeConsent()
  return (
    <div className={c.page}>
      <div className={c.topRow}>
        <BackButton />
      </div>
      <div className={c.empty}>
        <EmptyState
          icon={<ChatRegular />}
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
      </div>
    </div>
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

function ConversationCard({ conv }: { conv: PartnerConversation }) {
  const { t, i18n } = useTranslation()
  const c = useConsoleHubStyles()
  const s = useStyles()
  const navigate = useNavigate()
  const online = useRealtimeStore((st) => st.onlineFriendIds.includes(conv.otherId))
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
      className={c.interactiveCard}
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
        <span className={s.nameLine}>
          <span className={s.username}>{conv.otherUsername}</span>
          {online && (
            <Badge size="small" appearance="tint" color="success">
              {t('chat.onlineBadge')}
            </Badge>
          )}
        </span>
        <Caption1
          className={mergeClasses(s.previewLine, unread > 0 && s.previewUnread, typing && s.typingLine)}
        >
          {line}
        </Caption1>
      </span>
      <span className={s.trailing} aria-hidden>
        {last && <Caption1>{formatWhen(last.createdAt, i18n.language)}</Caption1>}
        {unread > 0 ? (
          <CounterBadge count={unread} overflowCount={99} size="small" color="brand" />
        ) : (
          <ChevronRightRegular />
        )}
      </span>
    </button>
  )
}

function ConversationList({ account }: { account: string | null }) {
  const { t } = useTranslation()
  const c = useConsoleHubStyles()
  const s = useStyles()
  const [page, setPage] = useState(1)
  const streamConnected = useRealtimeStore((st) => st.streamConnected)
  const onlineCount = useRealtimeStore((st) => st.onlineFriendIds.length)
  const query = useQuery({
    queryKey: conversationsKey(account, page),
    queryFn: () => alvanistaChatConversations({ page, pageSize: CONVERSATIONS_PAGE_SIZE }),
    retry: false,
    staleTime: 0,
    placeholderData: keepPreviousData,
  })

  if (query.isError && realtimeErrorCode(query.error) === 'needs_consent') {
    return <AccessGate connected />
  }

  const data = query.data
  const totalPages =
    data && data.pageSize > 0 ? Math.max(1, Math.ceil(data.total / data.pageSize)) : 1

  return (
    <div className={c.page}>
      <div className={c.topRow}>
        <BackButton />
        <div className={c.topActions}>
          <OpenSiteButton />
          <Button
            appearance="secondary"
            className={c.solidBtn}
            icon={<ArrowClockwiseRegular />}
            disabled={query.isFetching}
            onClick={() => void query.refetch()}
          >
            {t('chat.refresh')}
          </Button>
        </div>
      </div>

      <section className={c.heroCard} aria-label={t('chat.title')}>
        <div className={c.heroHeader}>
          <div className={c.heroIdentity}>
            <span className={c.heroIconBadge} aria-hidden>
              <ChatRegular />
            </span>
            <div className={c.heroMeta}>
              <div className={c.heroTitleLine}>
                <Title2 as="h1">{t('chat.title')}</Title2>
                <span className={c.heroPill}>
                  {streamConnected ? t('chat.liveBadge') : t('chat.reconnectingBadge')}
                </span>
              </div>
              <Body1>{t('chat.subtitle')}</Body1>
            </div>
          </div>
        </div>
        <div className={c.statsGrid}>
          <div className={c.statItem}>
            <span className={c.statValueRow}>
              <ChatRegular className={c.statAccentIcon} aria-hidden />
              {data?.total ?? 0}
            </span>
            <Caption1 className={c.statLabel}>{t('chat.statConversations')}</Caption1>
          </div>
          <div className={c.statItem}>
            <span className={c.statValueRow}>
              <ChatRegular className={c.statAccentIcon} aria-hidden />
              {data?.unreadTotal ?? 0}
            </span>
            <Caption1 className={c.statLabel}>{t('chat.statUnread')}</Caption1>
          </div>
          <div className={c.statItem}>
            <span className={c.statValueRow}>
              <PeopleRegular className={c.statAccentIcon} aria-hidden />
              {onlineCount}
            </span>
            <Caption1 className={c.statLabel}>{t('chat.statOnline')}</Caption1>
          </div>
        </div>
      </section>

      {query.isLoading ? (
        <div className={s.center}>
          <Spinner label={t('chat.loading')} />
        </div>
      ) : query.isError || !data ? (
        <div className={c.empty}>
          <EmptyState
            icon={<ChatRegular />}
            title={t('chat.errorTitle')}
            action={
              <Button appearance="primary" onClick={() => void query.refetch()}>
                {t('realtime.retry')}
              </Button>
            }
          >
            {t(realtimeErrorKey(query.error))}
          </EmptyState>
        </div>
      ) : data.items.length === 0 ? (
        <div className={c.empty}>
          <EmptyState icon={<ChatRegular />} title={t('chat.emptyTitle')}>
            {t('chat.emptyDesc')}
          </EmptyState>
        </div>
      ) : (
        <section className={c.section} aria-label={t('chat.title')}>
          <div className={c.grid}>
            {data.items.map((conv) => (
              <ConversationCard key={conv.otherId} conv={conv} />
            ))}
          </div>
          {totalPages > 1 && (
            <div className={c.paginationRow}>
              <Button
                appearance="secondary"
                disabled={page <= 1}
                onClick={() => setPage((p) => Math.max(1, p - 1))}
              >
                {t('chat.prevPage')}
              </Button>
              <Caption1>{t('chat.pageIndicator', { page, total: totalPages })}</Caption1>
              <Button
                appearance="secondary"
                disabled={page >= totalPages}
                onClick={() => setPage((p) => Math.min(totalPages, p + 1))}
              >
                {t('chat.nextPage')}
              </Button>
            </div>
          )}
        </section>
      )}
    </div>
  )
}

function ChatThread({ account, otherId }: { account: string | null; otherId: string }) {
  const { t, i18n } = useTranslation()
  const c = useConsoleHubStyles()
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

  const updateMessages = (fn: (list: ThreadMessage[]) => ThreadMessage[]) =>
    qc.setQueryData<ThreadCache>(threadKey(account, otherId), (old) =>
      old ? { ...old, messages: fn(old.messages) } : old,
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

  const sendBody = (body: string) => {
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
    }
    stickRef.current = true
    updateMessages((list) => [...list, pending])
    alvanistaChatSend(otherId, body)
      .then((sent) => {
        updateMessages((list) => resolvePending(list, tempId, sent, otherId))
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
      sendBody(composeMessageBody(text, { url, alt: t('chat.imageAlt') }))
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
    sendBody(trimmed)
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
      updateMessages((list) => markDeleted(list, target.id))
      void qc.invalidateQueries({ queryKey: CONVERSATIONS_KEY })
    } catch (e) {
      push({ ...sysToast(t('chat.deleteFailed'), 'Error'), detail: t(realtimeErrorKey(e)) })
    } finally {
      setDeleting(false)
      setToDelete(null)
    }
  }

  if (sendNeedsConsent || (query.isError && realtimeErrorCode(query.error) === 'needs_consent')) {
    return <AccessGate connected />
  }

  if (query.isLoading) {
    return (
      <div className={c.page}>
        <div className={c.topRow}>
          <BackButton />
        </div>
        <LoadingState label={t('chat.loadingThread')} />
      </div>
    )
  }

  if (query.isError || !cache) {
    return (
      <div className={c.page}>
        <div className={c.topRow}>
          <BackButton />
          <div className={c.topActions}>
            <OpenSiteButton />
          </div>
        </div>
        <div className={c.empty}>
          <EmptyState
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
        </div>
      </div>
    )
  }

  // Com o stream de pé, a presença dele vale (o `online` da leitura envelhece).
  const online = streamConnected ? liveOnline : liveOnline || cache.online
  const name = cache.otherUsername

  return (
    <div className={s.threadPage}>
      {dragOver && (
        <div className={s.dropOverlay} data-testid="chat-drop-overlay">
          <ImageRegular aria-hidden />
          {t('chat.dropImage')}
        </div>
      )}
      <div className={c.topRow}>
        <BackButton />
        <div className={c.topActions}>
          <OpenSiteButton />
        </div>
      </div>

      <section className={s.threadHead} aria-label={name}>
        <ChatAvatar username={name} url={cache.otherAvatarUrl} online={online} small />
        <div className={s.threadHeadText}>
          <Title3 as="h1" className={s.threadName}>
            {name}
          </Title3>
          <Caption1 className={s.threadStatus} aria-live="polite">
            {typing ? t('chat.typing') : online ? t('chat.onlineBadge') : ''}
          </Caption1>
        </div>
      </section>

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
          return (
            <div
              key={msgKey(m)}
              className={mergeClasses(s.row, own ? s.rowOwn : s.rowOther)}
              data-testid="chat-message"
              data-own={own ? '' : undefined}
            >
              <div
                className={mergeClasses(
                  s.bubble,
                  own ? s.bubbleOwn : s.bubbleOther,
                  muted && s.bubbleMuted,
                  Boolean(m.tempId) && !m.failed && s.bubblePending,
                  Boolean(m.failed) && s.bubbleFailed,
                )}
              >
                {m.deleted ? (
                  <span>{t('chat.deleted')}</span>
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
                <span className={s.meta}>
                  {m.tempId
                    ? m.failed
                      ? t('chat.sendFailed', { reason: t(realtimeErrorKey(m.failed)) })
                      : t('chat.sending')
                    : formatWhen(m.createdAt, i18n.language)}
                </span>
              </div>
              {own && !m.tempId && !muted && (
                <Button
                  size="small"
                  appearance="subtle"
                  className={s.deleteBtn}
                  icon={<DeleteRegular />}
                  aria-label={t('chat.deleteAction')}
                  title={t('chat.deleteAction')}
                  onClick={() => setToDelete(m)}
                />
              )}
              {m.tempId && m.failed && (
                <span className={s.rowActions}>
                  {m.failed !== 'not_friends' && (
                    <Button
                      size="small"
                      appearance="secondary"
                      onClick={() => {
                        updateMessages((list) => removePending(list, m.tempId!))
                        sendBody(m.body)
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

      {!canWrite && (
        <MessageBar intent="warning">
          <MessageBarBody>{t('realtime.errors.notFriends')}</MessageBarBody>
        </MessageBar>
      )}

      <div className={s.composer}>
        <Button
          appearance="secondary"
          size="large"
          icon={<AttachRegular />}
          aria-label={t('chat.attachImage')}
          title={t('chat.attachImage')}
          disabled={!canWrite || uploading}
          onClick={() => void chooseImage()}
        />
        <div className={s.composerField}>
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
          <Textarea
            className={s.textarea}
            appearance="filled-darker"
            resize="none"
            rows={2}
            value={draft}
            disabled={!canWrite || uploading}
            placeholder={t('chat.composerPlaceholder')}
            aria-label={t('chat.composerLabel', { user: name })}
            onChange={(_, d) => onDraftChange(d.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault()
                submit()
              }
            }}
          />
          <span className={s.composerMeta}>
            <Caption1>{uploading ? t('chat.uploadingImage') : t('chat.composerHint')}</Caption1>
            <Caption1 className={mergeClasses(tooLong && s.overLimit)}>
              {t('chat.charCount', { count, max: maxChars })}
            </Caption1>
          </span>
        </div>
        <Button
          appearance="primary"
          size="large"
          icon={uploading ? <Spinner size="tiny" /> : <SendRegular />}
          disabled={!canSend}
          onClick={submit}
        >
          {t('chat.send')}
        </Button>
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

      <Dialog
        open={toDelete !== null}
        onOpenChange={(_, d) => {
          if (!d.open && !deleting) setToDelete(null)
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
              <Button appearance="secondary" disabled={deleting} onClick={() => setToDelete(null)}>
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
  const [params] = useSearchParams()
  const access = useRealtimeAccess()
  const other = params.get('c')

  if (!access.ready) return <LoadingState />
  if (!access.chat) return <AccessGate connected={access.connected} />
  if (isAlvaId(other)) return <ChatThread key={JSON.stringify([access.account, other])} account={access.account} otherId={other} />
  return <ConversationList key={access.account} account={access.account} />
}

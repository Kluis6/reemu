import {
  Avatar,
  Badge,
  Body1,
  Button,
  Caption1,
  Menu,
  MenuItem,
  MenuList,
  MenuPopover,
  MenuTrigger,
  Text,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import { MoreHorizontalRegular } from '@fluentui/react-icons'
import { useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { initials } from '../../lib/initials'
import { platformLabel } from '../../lib/platform'
import type { PartyDto, PartyMemberDto } from '../../lib/tauri'
import { effectiveStatus, usePartiesStore } from '../../stores/usePartiesStore'
import { otherMember, partyStartsLabel } from './partyTime'
import { useNow } from './useNow'

const useStyles = makeStyles({
  card: {
    display: 'flex',
    gap: tokens.spacingHorizontalL,
    padding: tokens.spacingHorizontalL,
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: 'var(--reemuSurface2)',
    minWidth: 0,
  },
  cover: {
    width: '72px',
    height: '96px',
    flexShrink: 0,
    borderRadius: tokens.borderRadiusMedium,
    objectFit: 'cover',
    backgroundColor: 'var(--reemuSurface3)',
  },
  coverInitials: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    color: 'var(--reemuBrandText)',
    fontWeight: tokens.fontWeightSemibold,
    fontSize: '20px',
  },
  body: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalXS,
    minWidth: 0,
    flexGrow: 1,
  },
  titleRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
    minWidth: 0,
  },
  title: {
    fontSize: tokens.fontSizeBase400,
    lineHeight: tokens.lineHeightBase400,
    fontWeight: tokens.fontWeightSemibold,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  meta: { color: tokens.colorNeutralForeground2 },
  pair: { display: 'flex', alignItems: 'center', gap: tokens.spacingHorizontalXS },
  seatOpen: {
    width: '28px',
    height: '28px',
    boxSizing: 'border-box',
    borderRadius: tokens.borderRadiusCircular,
    border: `2px dashed ${tokens.colorNeutralStroke1}`,
  },
  actions: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
    marginTop: tokens.spacingVerticalS,
  },
  requests: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalXS,
    marginTop: tokens.spacingVerticalXS,
  },
  requestRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  requestName: { flexGrow: 1, minWidth: 0 },
})

type PartyAction = (p: PartyDto) => void
type RequestAction = (p: PartyDto, alvaId: string) => void

export interface PartyCardProps {
  party: PartyDto
  myAlvaId: string | null
  /** Uma ação desta partida em curso: os botões esperam. */
  busy?: boolean
  /** Agora (ms), para o rótulo do horário; padrão: o relógio. */
  nowMs?: number
  onPlay: PartyAction
  onViewRequests?: PartyAction
  onReschedule: PartyAction
  onCancel: PartyAction
  onOpenInAlvanista: PartyAction
  onWhichRom?: PartyAction
  onAccept: PartyAction
  onDecline: PartyAction
  onLeave: PartyAction
  onAcceptRequest: RequestAction
  onDeclineRequest: RequestAction
  onJoin: PartyAction
}

const nameOf = (m: PartyMemberDto) => m.username ?? m.alvaId

/**
 * Cartão de uma partida marcada. O status mostrado é o da store
 * (`effectiveStatus`): um refetch atrasado não volta uma partida encerrada
 * para "ao vivo". As ações dependem do papel de quem vê: host, convidado,
 * confirmado ou alguém da rede (quadro); encerrada é só leitura.
 */
export function PartyCard({
  party,
  myAlvaId,
  busy = false,
  nowMs,
  onPlay,
  onViewRequests,
  onReschedule,
  onCancel,
  onOpenInAlvanista,
  onWhichRom,
  onAccept,
  onDecline,
  onLeave,
  onAcceptRequest,
  onDeclineRequest,
  onJoin,
}: PartyCardProps) {
  const { t } = useTranslation()
  const s = useStyles()
  const statusById = usePartiesStore((st) => st.statusById)
  const [showRequests, setShowRequests] = useState(false)
  const ownNow = useNow(30_000, nowMs === undefined)

  const status = effectiveStatus(party, statusById)
  const shown: PartyDto = { ...party, status }
  const live = status === 'live'
  const finished = status === 'closed' || status === 'cancelled'
  const isHost =
    party.viewerRole === 'host' || (myAlvaId !== null && myAlvaId === party.hostAlvaId)
  const viewerStatus = party.viewerStatus
  const hostMember = party.members.find((m) => m.alvaId === party.hostAlvaId) ?? null
  // a vaga da dupla: convidado ou confirmado (quem só pediu não ocupa)
  const seat =
    party.members.find((m) => m.alvaId !== party.hostAlvaId && m.status !== 'requested') ?? null
  const other = otherMember(party, myAlvaId)
  const requesters = party.members.filter((m) => m.status === 'requested')

  const translate = t as unknown as (k: string, o?: Record<string, unknown>) => string
  const when = partyStartsLabel(shown, nowMs ?? ownNow, translate)
  let chip: { text: string; color: 'danger' | 'informative' | 'success' | 'warning' } | null = null
  if (live) chip = { text: t('parties.chip.live'), color: 'danger' }
  else if (!finished && seat?.status === 'invited' && viewerStatus !== 'invited')
    chip = { text: t('parties.chip.waiting', { user: nameOf(seat) }), color: 'warning' }
  else if (!finished && party.pendingRequests > 0)
    chip = { text: t('parties.chip.openRequests', { count: party.pendingRequests }), color: 'informative' }
  else if (!finished && seat?.status === 'confirmed')
    chip = { text: t('parties.chip.confirmed'), color: 'success' }

  const cover = party.game.coverUrl
  const avatar = (m: PartyMemberDto) => (
    <Avatar
      key={m.alvaId}
      name={nameOf(m)}
      image={m.avatarUrl ? { src: m.avatarUrl } : undefined}
      size={28}
      title={nameOf(m)}
    />
  )

  const moreMenu = (items: Array<{ key: string; label: string; onClick: () => void }>) => (
    <Menu>
      <MenuTrigger disableButtonEnhancement>
        <Button
          appearance="subtle"
          icon={<MoreHorizontalRegular />}
          aria-label={t('parties.actions.more')}
          title={t('parties.actions.more')}
          disabled={busy}
        />
      </MenuTrigger>
      <MenuPopover>
        <MenuList>
          {items.map((it) => (
            <MenuItem key={it.key} onClick={it.onClick}>
              {it.label}
            </MenuItem>
          ))}
        </MenuList>
      </MenuPopover>
    </Menu>
  )

  let actions: ReactNode = null
  if (finished) {
    actions = null
  } else if (isHost) {
    const items = [
      ...(status === 'open'
        ? [{ key: 'reschedule', label: t('parties.actions.reschedule'), onClick: () => onReschedule(party) }]
        : []),
      ...(onWhichRom
        ? [{ key: 'whichRom', label: t('parties.actions.whichRom'), onClick: () => onWhichRom(party) }]
        : []),
      { key: 'cancel', label: t('parties.actions.cancel'), onClick: () => onCancel(party) },
      { key: 'open', label: t('parties.actions.openInAlvanista'), onClick: () => onOpenInAlvanista(party) },
    ]
    actions = (
      <>
        {other && (
          <Button appearance="primary" disabled={!party.canPlay || busy} onClick={() => onPlay(party)}>
            {t('parties.actions.play', { user: nameOf(other) })}
          </Button>
        )}
        {party.pendingRequests > 0 && (
          <Button
            appearance="secondary"
            aria-expanded={showRequests}
            onClick={() => {
              if (!showRequests) onViewRequests?.(party)
              setShowRequests((v) => !v)
            }}
          >
            {t('parties.actions.viewRequests')}
          </Button>
        )}
        {moreMenu(items)}
      </>
    )
  } else if (viewerStatus === 'invited') {
    actions = (
      <>
        <Button appearance="primary" disabled={busy} onClick={() => onAccept(party)}>
          {t('parties.actions.accept')}
        </Button>
        <Button appearance="secondary" disabled={busy} onClick={() => onDecline(party)}>
          {t('parties.actions.decline')}
        </Button>
      </>
    )
  } else if (viewerStatus === 'confirmed') {
    actions = (
      <>
        <Button appearance="secondary" disabled={busy} onClick={() => onLeave(party)}>
          {t('parties.actions.leave')}
        </Button>
        {moreMenu([
          { key: 'open', label: t('parties.actions.openInAlvanista'), onClick: () => onOpenInAlvanista(party) },
        ])}
      </>
    )
  } else {
    actions = (
      <Button
        appearance="secondary"
        disabled={busy || viewerStatus === 'requested'}
        onClick={() => onJoin(party)}
      >
        {t('parties.actions.join')}
      </Button>
    )
  }

  return (
    <article className={s.card} data-testid={`party-card-${party.id}`} data-status={status}>
      {cover ? (
        <img className={s.cover} src={cover} alt="" loading="lazy" />
      ) : (
        <span className={mergeClasses(s.cover, s.coverInitials)} aria-hidden>
          {initials(party.game.title)}
        </span>
      )}
      <div className={s.body}>
        <div className={s.titleRow}>
          <Text className={s.title}>{party.game.title}</Text>
          {chip && (
            <Badge appearance="tint" color={chip.color}>
              {chip.text}
            </Badge>
          )}
        </div>
        <Caption1 className={s.meta}>
          {live ? platformLabel(party.game.system) : `${platformLabel(party.game.system)} · ${when}`}
        </Caption1>
        <div className={s.pair}>
          {hostMember && avatar(hostMember)}
          {seat ? avatar(seat) : <span className={s.seatOpen} role="img" aria-label={t('parties.seatOpen')} />}
        </div>
        {party.note && <Body1>{party.note}</Body1>}
        {actions && <div className={s.actions}>{actions}</div>}
        {isHost && !finished && showRequests && requesters.length > 0 && (
          <div className={s.requests}>
            {requesters.map((m) => (
              <div key={m.alvaId} className={s.requestRow}>
                {avatar(m)}
                <Body1 className={s.requestName}>{nameOf(m)}</Body1>
                <Button
                  appearance="primary"
                  size="small"
                  disabled={busy}
                  onClick={() => onAcceptRequest(party, m.alvaId)}
                >
                  {t('parties.actions.acceptRequest')}
                </Button>
                <Button
                  appearance="secondary"
                  size="small"
                  disabled={busy}
                  onClick={() => onDeclineRequest(party, m.alvaId)}
                >
                  {t('parties.actions.declineRequest')}
                </Button>
              </div>
            ))}
          </div>
        )}
      </div>
    </article>
  )
}

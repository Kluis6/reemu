import {
  Avatar,
  Badge,
  Body1,
  Button,
  Caption1,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  MessageBar,
  MessageBarBody,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { useQueryClient } from '@tanstack/react-query'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { findParty, PARTIES_QUERY_KEY, useParties } from '../../hooks/useParties'
import { DIALOG_FADE_ONLY } from '../../lib/motion'
import { platformLabel } from '../../lib/platform'
import {
  partyAcceptInvite,
  partyDeclineInvite,
  type PartyDto,
  type PartyInviteEventDto,
} from '../../lib/tauri'
import { errorToast, sysToast } from '../../lib/toast'
import { effectiveStatus, usePartiesStore } from '../../stores/usePartiesStore'
import { useToastStore } from '../../stores/useToastStore'
import { useModalButtonStyles } from '../../styles/buttons'
import { partyStartsLabel } from './partyTime'
import { useNow } from './useNow'

const useStyles = makeStyles({
  // Três botões de 160 px (o mínimo dos botões de diálogo, index.css) mais os
  // espaços pedem 496 px de conteúdo: 560 de superfície (24 de padding de
  // cada lado) cabe numa linha.
  surface: { maxWidth: '560px', width: 'calc(100vw - 32px)' },
  // `fluid` dá às ações a largura toda do corpo (sem ele, só a metade da
  // direita, e "Depois" vazava pela esquerda); em janela estreita quebram linha.
  actions: { flexWrap: 'wrap', justifyContent: 'flex-end' },
  content: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalM },
  hostRow: { display: 'flex', alignItems: 'center', gap: tokens.spacingHorizontalM },
  gameRow: { display: 'flex', flexDirection: 'column', rowGap: '2px' },
  meta: { color: tokens.colorNeutralForeground2 },
})

/** O mínimo de uma partida que o rótulo do horário e o status precisam. */
function partyFromInvite(i: PartyInviteEventDto): PartyDto {
  return {
    id: i.partyId,
    postId: '',
    status: 'open',
    startsAt: i.startsAt,
    startedAt: null,
    closedAt: null,
    note: null,
    hostAlvaId: i.host.alvaId,
    maxPlayers: 2,
    confirmedCount: 1,
    pendingRequests: 0,
    venue: 'reemu',
    viewerRole: 'guest',
    viewerStatus: 'invited',
    canPlay: false,
    rateUntil: null,
    game: i.game,
    members: [],
    romId: i.romId,
  }
}

/**
 * Convite de partida marcada que acabou de chegar (`party-invite`). Não modal
 * e independente do netplay: aparece também com um jogo aberto, online ou
 * não. "Depois" só fecha; o convite continua na aba Partidas. Respondido em
 * outro lugar (aba Partidas, site), fecha sozinho quando a lista mostra.
 */
export function PartyInviteDialog() {
  const invite = usePartiesStore((st) => st.pendingInvite)
  const setPendingInvite = usePartiesStore((st) => st.setPendingInvite)
  const statusById = usePartiesStore((st) => st.statusById)

  const party = invite ? partyFromInvite(invite) : null
  const status = party ? effectiveStatus(party, statusById) : null
  const gone = status === 'closed' || status === 'cancelled'

  // Cancelada ou encerrada antes da resposta: o convite não vale mais.
  useEffect(() => {
    if (gone) setPendingInvite(null)
  }, [gone, setPendingInvite])

  if (!invite || !party || !status || gone) return null
  return <InviteDialog key={invite.partyId} invite={invite} party={{ ...party, status }} />
}

function InviteDialog({ invite, party }: { invite: PartyInviteEventDto; party: PartyDto }) {
  const { t } = useTranslation()
  const s = useStyles()
  const btn = useModalButtonStyles()
  const qc = useQueryClient()
  const setPendingInvite = usePartiesStore((st) => st.setPendingInvite)
  const push = useToastStore((st) => st.push)
  const [busy, setBusy] = useState(false)
  const nowMs = useNow()
  // Só lê a lista guardada; quem busca é o `useParties` do RootLayout, que o
  // próprio `party-invite` invalidou.
  const parties = useParties(false)
  const [openedAt] = useState(() => Date.now())

  // Uma lista buscada depois do convite que não o mostra mais como convite:
  // foi respondido na aba Partidas ou no site. Lista mais velha não conta.
  const answeredElsewhere =
    parties.data !== undefined &&
    parties.dataUpdatedAt > openedAt &&
    !parties.data.invites.some((p) => p.id === invite.partyId)
  useEffect(() => {
    if (answeredElsewhere && usePartiesStore.getState().pendingInvite?.partyId === invite.partyId) {
      setPendingInvite(null)
    }
  }, [answeredElsewhere, invite.partyId, setPendingInvite])

  // Remarcada depois do convite: vale o horário da lista.
  const cached = findParty(parties.data, invite.partyId)
  const shown = cached ? { ...party, startsAt: cached.startsAt } : party
  const translate = t as unknown as (k: string, o?: Record<string, unknown>) => string
  const when = Number.isNaN(Date.parse(shown.startsAt))
    ? null
    : partyStartsLabel(shown, nowMs, translate)
  const system = platformLabel(invite.game.system)
  const haveRom = invite.hasContent && invite.romId !== null

  const close = () => setPendingInvite(null)
  const answer = (action: (id: string) => Promise<void>, onDone?: () => void) => {
    if (busy) return
    setBusy(true)
    const id = invite.partyId
    void action(id)
      .then(() => {
        if (usePartiesStore.getState().pendingInvite?.partyId === id) setPendingInvite(null)
        onDone?.()
        void qc.invalidateQueries({ queryKey: PARTIES_QUERY_KEY })
      })
      .catch((e: unknown) => push(errorToast(e, 'party')))
      .finally(() => setBusy(false))
  }

  return (
    <Dialog
      open
      modalType="non-modal"
      onOpenChange={(_, d) => !d.open && close()}
      surfaceMotion={DIALOG_FADE_ONLY}
    >
      <DialogSurface className={s.surface}>
        <DialogBody>
          <DialogTitle>{t('parties.inviteDialog.title', { user: invite.host.username })}</DialogTitle>
          <DialogContent className={s.content}>
            <div className={s.hostRow}>
              <Avatar
                name={invite.host.username}
                image={invite.host.avatarUrl ? { src: invite.host.avatarUrl } : undefined}
                size={40}
              />
              <div className={s.gameRow}>
                <Body1>{invite.game.title}</Body1>
                <Caption1 className={s.meta}>{when ? `${system} · ${when}` : system}</Caption1>
              </div>
            </div>
            {haveRom ? (
              <Badge appearance="tint" color="success">
                {t('parties.inviteDialog.haveRom')}
              </Badge>
            ) : (
              <MessageBar intent="warning">
                <MessageBarBody>
                  {t('parties.inviteDialog.needRom', { game: invite.game.title, system })}
                </MessageBarBody>
              </MessageBar>
            )}
          </DialogContent>
          <DialogActions fluid className={s.actions}>
            <Button className={btn.secondary} disabled={busy} onClick={close}>
              {t('parties.inviteDialog.later')}
            </Button>
            <Button className={btn.secondary} disabled={busy} onClick={() => answer(partyDeclineInvite)}>
              {t('parties.inviteDialog.decline')}
            </Button>
            <Button
              appearance="primary"
              disabled={busy}
              onClick={() =>
                answer(partyAcceptInvite, () => push(sysToast(t('parties.toast.accepted'), 'Success')))
              }
            >
              {t('parties.inviteDialog.accept')}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  )
}

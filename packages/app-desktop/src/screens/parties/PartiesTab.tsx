import {
  Button,
  CounterBadge,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  Input,
  Tab,
  TabList,
  Textarea,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import { CalendarLtrRegular } from '@fluentui/react-icons'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router-dom'
import { EmptyState, LoadingState } from '../../components/EmptyState'
import { useAlvanistaCachedStatus } from '../../hooks/useCreatorRadar'
import { isNetplayAuthorized, NETPLAY_SCOPES } from '../../hooks/useNetplayConsent'
import { PARTIES_QUERY_KEY, useParties } from '../../hooks/useParties'
import { DIALOG_FADE_ONLY } from '../../lib/motion'
import {
  partyAcceptInvite,
  partyAcceptRequest,
  partyBoard,
  partyCancel,
  partyDeclineInvite,
  partyDeclineRequest,
  partyJoin,
  partyLeave,
  partyOpenPost,
  partyReschedule,
  type PartyDto,
} from '../../lib/tauri'
import { errorToast, sysToast } from '../../lib/toast'
import { effectiveStatus, usePartiesStore } from '../../stores/usePartiesStore'
import { useRealtimeStore } from '../../stores/useRealtimeStore'
import { useToastStore } from '../../stores/useToastStore'
import { useModalButtonStyles } from '../../styles/buttons'
import { useTabStyles } from '../../styles/xbox'
import { ConnectPrompt } from '../network/ConnectPrompt'
import { PartyCard } from './PartyCard'
import { toLocalInput } from './partyTime'
import { useNow } from './useNow'
import { usePartyPlay } from './usePartyPlay'
import { WhichRomDialog } from './WhichRomDialog'

const BOARD_KEY = [...PARTIES_QUERY_KEY, 'board'] as const
const BOARD_LIMIT = 20
const MINUTE_MS = 60_000
/** Remarcar: de agora + 5 min até agora + 30 dias. */
const RESCHEDULE_MIN_MS = 5 * MINUTE_MS
const RESCHEDULE_MAX_MS = 30 * 24 * 60 * MINUTE_MS
const NOTE_MAX = 280

type SubTab = 'upcoming' | 'invites' | 'past'

const useStyles = makeStyles({
  pane: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalL },
  tabContent: { display: 'inline-flex', alignItems: 'center', gap: tokens.spacingHorizontalS },
  list: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalM },
  section: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalM },
  sectionTitle: {
    margin: 0,
    fontSize: tokens.fontSizeBase400,
    lineHeight: tokens.lineHeightBase400,
    fontWeight: tokens.fontWeightSemibold,
  },
  empty: { paddingBlock: tokens.spacingVerticalXL },
  // Abas Próximas/Convites/Passadas no centro do card (pedido do usuário,
  // 2026-12-14): sem o recuo que alinha a 1ª aba ao conteúdo.
  subTabs: { marginLeft: 0, flexGrow: 0, alignSelf: 'center', justifyContent: 'center' },
  // Agenda dos estados vazios maior que o ícone padrão do EmptyState.
  emptyArt: { fontSize: '64px', '& svg': { display: 'block' } },
  surface: { maxWidth: '520px', width: 'calc(100vw - 32px)' },
  form: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalM },
})

/** Live primeiro, depois a de menor horário. */
function byLiveThenStart(statusById: Record<string, string>) {
  return (a: PartyDto, b: PartyDto) => {
    const al = effectiveStatus(a, statusById) === 'live'
    const bl = effectiveStatus(b, statusById) === 'live'
    if (al !== bl) return al ? -1 : 1
    return Date.parse(a.startsAt) - Date.parse(b.startsAt)
  }
}

/**
 * Aba Partidas de Minha rede (`/rede?aba=partidas`): as partidas marcadas de
 * quem vê (Próximas, Convites, Passadas) e, abaixo das próximas, as abertas
 * da rede. Pede os escopos de jogar online, não só a leitura da rede.
 */
export function PartiesTab({ pane }: { pane: string }) {
  const { t } = useTranslation()
  const s = useStyles()
  const tb = useTabStyles()
  const navigate = useNavigate()
  const qc = useQueryClient()
  const push = useToastStore((st) => st.push)
  const alva = useAlvanistaCachedStatus()
  const enabled = isNetplayAuthorized(alva.data)
  const connected = Boolean(alva.data?.connected && !alva.data?.ended)
  const list = useParties(enabled)
  const board = useQuery({
    queryKey: BOARD_KEY,
    queryFn: () => partyBoard(BOARD_LIMIT),
    enabled,
  })
  const myAlvaId = useRealtimeStore((st) => st.selfId)
  const statusById = usePartiesStore((st) => st.statusById)
  const nowMs = useNow()
  const [sub, setSub] = useState<SubTab>('upcoming')
  const [whichRom, setWhichRom] = useState<{ party: PartyDto; launch: boolean } | null>(null)
  const [rescheduling, setRescheduling] = useState<PartyDto | null>(null)
  const [busyId, setBusyId] = useState<string | null>(null)

  // Aba aberta: dado fresco (a consulta tem o `staleTime` padrão).
  const refetchList = list.refetch
  useEffect(() => {
    if (enabled) void refetchList({ cancelRefetch: false })
  }, [enabled, refetchList])

  const data = list.data
  const upcoming = useMemo(() => {
    const seen = new Set<string>()
    return [...(data?.hosting ?? []), ...(data?.member ?? [])]
      .filter((p) => (seen.has(p.id) ? false : (seen.add(p.id), true)))
      .sort(byLiveThenStart(statusById))
  }, [data, statusById])
  const invites = data?.invites ?? []
  const past = data?.closed ?? []
  const boardItems = useMemo(() => {
    const mine = new Set(
      [...(data?.hosting ?? []), ...(data?.member ?? []), ...(data?.invites ?? []), ...(data?.closed ?? [])].map(
        (p) => p.id,
      ),
    )
    return (board.data ?? []).filter((p) => !mine.has(p.id) && p.hostAlvaId !== myAlvaId)
  }, [board.data, data, myAlvaId])

  const fail = (e: unknown) => push(errorToast(e, 'party'))
  const invalidate = () => qc.invalidateQueries({ queryKey: PARTIES_QUERY_KEY })
  /** Uma ação por vez em cada partida; sucesso recarrega a lista. */
  const run = (p: PartyDto, action: () => Promise<unknown>, onDone?: () => void) => {
    if (busyId) return
    setBusyId(p.id)
    void action()
      .then(() => {
        onDone?.()
        void invalidate()
      })
      .catch(fail)
      .finally(() => setBusyId(null))
  }
  const clearPendingInvite = (partyId: string) => {
    const st = usePartiesStore.getState()
    if (st.pendingInvite?.partyId === partyId) st.setPendingInvite(null)
  }

  const play = usePartyPlay((party) => setWhichRom({ party, launch: true }))

  const cardHandlers = {
    onPlay: play,
    onViewRequests: () => void refetchList({ cancelRefetch: false }),
    onReschedule: (p: PartyDto) => setRescheduling(p),
    onCancel: (p: PartyDto) => {
      if (!window.confirm(t('parties.confirmCancel'))) return
      run(p, () => partyCancel(p.id))
    },
    onOpenInAlvanista: (p: PartyDto) => void partyOpenPost(p.postId).catch(fail),
    onWhichRom: (p: PartyDto) => setWhichRom({ party: p, launch: false }),
    onAccept: (p: PartyDto) =>
      run(p, () => partyAcceptInvite(p.id), () => {
        clearPendingInvite(p.id)
        push(sysToast(t('parties.toast.accepted'), 'Success'))
      }),
    onDecline: (p: PartyDto) => run(p, () => partyDeclineInvite(p.id), () => clearPendingInvite(p.id)),
    onLeave: (p: PartyDto) => run(p, () => partyLeave(p.id)),
    onAcceptRequest: (p: PartyDto, alvaId: string) => run(p, () => partyAcceptRequest(p.id, alvaId)),
    onDeclineRequest: (p: PartyDto, alvaId: string) => run(p, () => partyDeclineRequest(p.id, alvaId)),
    onJoin: (p: PartyDto) => run(p, () => partyJoin(p.id, null)),
  }
  const card = (p: PartyDto) => (
    <PartyCard
      key={p.id}
      party={p}
      myAlvaId={myAlvaId}
      busy={busyId === p.id}
      nowMs={nowMs}
      {...cardHandlers}
    />
  )

  if (alva.isLoading) return <LoadingState />

  if (!enabled) {
    return (
      <ConnectPrompt
        pane={pane}
        connected={connected}
        scopes={NETPLAY_SCOPES}
        title={t('network.tabs.parties')}
        notConnectedHint={t('parties.connect.notConnectedHint')}
        consentHint={t('parties.connect.consentHint')}
        connectLabel={t('parties.connect.connectButton')}
      />
    )
  }

  let content
  if (list.isPending) {
    content = <LoadingState />
  } else if (list.isError) {
    content = (
      <EmptyState
        className={s.empty}
        onCard
        size="medium"
        art={<CalendarLtrRegular className={s.emptyArt} />}
        title={t('network.tabs.parties')}
        action={
          <Button appearance="secondary" onClick={() => void refetchList()}>
            {t('network.retry')}
          </Button>
        }
      >
        {t('parties.loadError')}
      </EmptyState>
    )
  } else if (sub === 'upcoming') {
    content = (
      <>
        {upcoming.length === 0 ? (
          <EmptyState
            className={s.empty}
            onCard
            size="medium"
            art={<CalendarLtrRegular className={s.emptyArt} />}
            title={t('parties.empty')}
            action={
              <Button appearance="primary" onClick={() => navigate('/')}>
                {t('parties.goToLibrary')}
              </Button>
            }
          >
            {t('parties.emptyHint')}
          </EmptyState>
        ) : (
          <div className={s.list}>{upcoming.map(card)}</div>
        )}
        {boardItems.length > 0 && (
          <section className={s.section}>
            <h2 className={s.sectionTitle}>{t('parties.sections.board')}</h2>
            <div className={s.list}>{boardItems.map(card)}</div>
          </section>
        )}
      </>
    )
  } else {
    const items = sub === 'invites' ? invites : past
    content =
      items.length === 0 ? (
        <EmptyState
          className={s.empty}
          onCard
          size="medium"
          art={<CalendarLtrRegular className={s.emptyArt} />}
          title={sub === 'invites' ? t('parties.emptyInvites') : t('parties.emptyPast')}
        />
      ) : (
        <div className={s.list}>{items.map(card)}</div>
      )
  }

  return (
    <div className={mergeClasses(pane, s.pane)}>
      <TabList
        size="small"
        className={mergeClasses(tb.tabs, s.subTabs)}
        selectedValue={sub}
        onTabSelect={(_, d) => setSub(d.value as SubTab)}
      >
        <Tab value="upcoming">{t('parties.sub.upcoming')}</Tab>
        <Tab
          value="invites"
          aria-label={
            invites.length > 0
              ? t('parties.invitesLabel', { label: t('parties.sub.invites'), count: invites.length })
              : undefined
          }
        >
          <span className={s.tabContent}>
            {t('parties.sub.invites')}
            {invites.length > 0 && (
              <CounterBadge aria-hidden count={invites.length} size="small" color="brand" />
            )}
          </span>
        </Tab>
        <Tab value="past">{t('parties.sub.past')}</Tab>
      </TabList>
      {content}
      <WhichRomDialog
        open={whichRom !== null}
        party={whichRom?.party ?? null}
        onClose={() => setWhichRom(null)}
        onChosen={(romId) => {
          const pick = whichRom
          setWhichRom(null)
          void invalidate()
          if (pick?.launch) play({ ...pick.party, romId })
        }}
      />
      {rescheduling && (
        <RescheduleDialog
          party={rescheduling}
          onClose={() => setRescheduling(null)}
          onSaved={() => {
            setRescheduling(null)
            void invalidate()
          }}
        />
      )}
    </div>
  )
}

/** Mudar o horário (só enquanto marcada) e o recado da partida. */
function RescheduleDialog({
  party,
  onClose,
  onSaved,
}: {
  party: PartyDto
  onClose: () => void
  onSaved: () => void
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const btn = useModalButtonStyles()
  const push = useToastStore((st) => st.push)
  const [openedAt] = useState(() => Date.now())
  const minMs = openedAt + RESCHEDULE_MIN_MS
  const maxMs = openedAt + RESCHEDULE_MAX_MS
  const currentMs = Date.parse(party.startsAt)
  const [when, setWhen] = useState(() =>
    toLocalInput(Number.isNaN(currentMs) ? minMs : Math.min(Math.max(currentMs, minMs), maxMs)),
  )
  // Só o horário que a pessoa mexeu vai: mudar só o recado não remarca.
  const [whenTouched, setWhenTouched] = useState(false)
  const [note, setNote] = useState(party.note ?? '')
  const [saving, setSaving] = useState(false)

  const pickedMs = Date.parse(when)
  const timeValid = !Number.isNaN(pickedMs) && pickedMs >= minMs - MINUTE_MS && pickedMs <= maxMs
  const timeInvalid = whenTouched && !timeValid
  const timeChanged = whenTouched && timeValid && Math.abs(pickedMs - currentMs) >= MINUTE_MS
  const noteChanged = note.trim() !== (party.note ?? '').trim()
  const canSave = !saving && !timeInvalid && (timeChanged || noteChanged)

  const save = () => {
    if (!canSave) return
    setSaving(true)
    void partyReschedule(
      party.id,
      timeChanged ? new Date(pickedMs).toISOString() : null,
      noteChanged ? note.trim() : null,
    )
      .then(onSaved)
      .catch((e: unknown) => push(errorToast(e, 'party')))
      .finally(() => setSaving(false))
  }

  return (
    <Dialog open onOpenChange={(_, d) => !d.open && onClose()} surfaceMotion={DIALOG_FADE_ONLY}>
      <DialogSurface className={s.surface}>
        <DialogBody>
          <DialogTitle>{t('parties.reschedule.title')}</DialogTitle>
          <DialogContent className={s.form}>
            <Field label={t('parties.reschedule.when')} validationState={timeInvalid ? 'error' : 'none'}>
              <Input
                type="datetime-local"
                value={when}
                min={toLocalInput(minMs)}
                max={toLocalInput(maxMs)}
                onChange={(_, d) => {
                  setWhenTouched(true)
                  setWhen(d.value)
                }}
              />
            </Field>
            <Field label={t('parties.reschedule.note')}>
              <Textarea
                value={note}
                maxLength={NOTE_MAX}
                resize="vertical"
                onChange={(_, d) => setNote(d.value)}
              />
            </Field>
          </DialogContent>
          <DialogActions>
            <Button className={btn.secondary} onClick={onClose}>
              {t('common.cancel')}
            </Button>
            <Button appearance="primary" disabled={!canSave} onClick={save}>
              {t('common.save')}
            </Button>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  )
}

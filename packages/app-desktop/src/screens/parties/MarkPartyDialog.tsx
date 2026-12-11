import {
  Avatar,
  Badge,
  Body1,
  Button,
  Caption1,
  Field,
  Input,
  MessageBar,
  MessageBarBody,
  MessageBarTitle,
  Spinner,
  Textarea,
  ToggleButton,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useId, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router-dom'
import { FullscreenDialog } from '../../components/FullscreenDialog'
import { PARTIES_QUERY_KEY } from '../../hooks/useParties'
import { ALVANISTA_FRIENDS_KEY } from '../../hooks/useSocial'
import { describeError } from '../../lib/errors'
import { platformLabel } from '../../lib/platform'
import {
  alvanistaFriends,
  partyCreate,
  type NetplayVerifiedDto,
  type PartnerFriend,
} from '../../lib/tauri'
import { sysToast } from '../../lib/toast'
import { useToastStore } from '../../stores/useToastStore'
import { NetplayGameCard } from '../netplay/NetplayGameCard'
import type { NetplayLaunchIntent } from '../play/useLaunchInfo'
import { toLocalInput } from './partyTime'
import { useNow } from './useNow'

const NOTE_MAX = 280
const MINUTE_MS = 60_000
/** O servidor aceita marcar até 30 dias à frente. */
const MAX_AHEAD_MS = 30 * 24 * 60 * MINUTE_MS
/** Atalhos de horário para hoje e amanhã. */
const SLOTS = ['19:00', '20:00', '21:00', '22:00'] as const

type Who = 'invite' | 'open'
type When = 'now' | 'today' | 'tomorrow' | 'pick'

const useStyles = makeStyles({
  layout: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalL },
  game: { display: 'flex', alignItems: 'center', gap: tokens.spacingHorizontalM },
  cover: {
    width: '64px',
    height: '64px',
    objectFit: 'cover',
    borderRadius: tokens.borderRadiusMedium,
    flexShrink: 0,
  },
  gameMeta: { display: 'flex', flexDirection: 'column', rowGap: '2px', minWidth: 0 },
  section: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalS },
  label: {
    fontSize: tokens.fontSizeBase400,
    lineHeight: tokens.lineHeightBase400,
    fontWeight: tokens.fontWeightSemibold,
  },
  segment: { display: 'flex', flexWrap: 'wrap', gap: tokens.spacingHorizontalS },
  friends: { display: 'flex', flexDirection: 'column', rowGap: tokens.spacingVerticalXS },
  friend: { justifyContent: 'flex-start', gap: tokens.spacingHorizontalM, minHeight: '48px' },
  muted: { color: tokens.colorNeutralForeground3 },
  narrow: { maxWidth: '320px' },
})

/** `HH:mm` no dia de `nowMs` mais `dayOffset`, no fuso local. */
function atTime(nowMs: number, dayOffset: number, hhmm: string): number {
  const m = /^(\d{1,2}):(\d{2})$/.exec(hhmm)
  if (!m) return Number.NaN
  const d = new Date(nowMs)
  d.setDate(d.getDate() + dayOffset)
  d.setHours(Number(m[1]), Number(m[2]), 0, 0)
  return d.getTime()
}

export interface MarkPartyRom {
  id: string
  title: string
  systemId: string
  coreId: string
  filePath: string
  boxart: string | null
}

/**
 * "Marcar partida" na página do jogo: com quem (um Gamer, ou aberta à rede) e
 * quando. "Agora" cria a partida e abre o jogo pelo `onPlay` da página (que
 * pergunta o conflito de save e avisa do BIOS); a tela de jogo arma a partida
 * antes do load. Uma data futura cria e leva à aba Partidas.
 */
export function MarkPartyDialog({
  open,
  onClose,
  rom,
  coreVerified,
  coreVersion = null,
  onPlay,
}: {
  open: boolean
  onClose: () => void
  rom: MarkPartyRom
  coreVerified: NetplayVerifiedDto | null
  coreVersion?: string | null
  onPlay: (intent: NetplayLaunchIntent) => void
}) {
  const { t, i18n } = useTranslation()
  const s = useStyles()
  const qc = useQueryClient()
  const navigate = useNavigate()
  const push = useToastStore((st) => st.push)
  const nowMs = useNow(30_000, open)
  const whoId = useId()
  const whenId = useId()

  const [who, setWho] = useState<Who>('invite')
  const [invitee, setInvitee] = useState<string | null>(null)
  const [search, setSearch] = useState('')
  const [when, setWhen] = useState<When | null>(null)
  const [slot, setSlot] = useState<string | null>(null)
  const [otherTime, setOtherTime] = useState('')
  const [pickValue, setPickValue] = useState('')
  const [note, setNote] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<unknown>(null)

  const friends = useQuery({
    queryKey: ALVANISTA_FRIENDS_KEY,
    queryFn: alvanistaFriends,
    enabled: open,
    retry: false,
  })
  const sortedFriends = useMemo(() => {
    const q = search.trim().toLowerCase()
    const list: PartnerFriend[] = (friends.data ?? []).filter((f) =>
      q ? f.username.toLowerCase().includes(q) : true,
    )
    return [...list].sort((a, b) => {
      if (a.online !== b.online) return a.online ? -1 : 1
      return a.username.localeCompare(b.username)
    })
  }, [friends.data, search])

  const inviteeId = who === 'invite' ? invitee : null
  // "Agora" aberta à rede não faz sentido: ninguém a vê a tempo.
  const canNow = inviteeId !== null

  /** Início escolhido em ms; `null` = agora; `undefined` = ainda incompleto ou fora do prazo. */
  const startFor = (now: number): number | null | undefined => {
    if (when === 'now') return null
    if (when === 'today' || when === 'tomorrow') {
      const time = slot === 'other' ? otherTime : slot
      if (!time) return undefined
      const ms = atTime(now, when === 'tomorrow' ? 1 : 0, time)
      return ms > now ? ms : undefined
    }
    if (when === 'pick') {
      const ms = Date.parse(pickValue)
      return !Number.isNaN(ms) && ms > now && ms <= now + MAX_AHEAD_MS ? ms : undefined
    }
    return undefined
  }
  const start = startFor(nowMs)
  const canSubmit =
    !busy &&
    start !== undefined &&
    (who === 'open' || inviteeId !== null) &&
    (start !== null || canNow)

  const chooseWho = (next: Who) => {
    setWho(next)
    if (next === 'open' && when === 'now') setWhen(null)
  }
  const chooseWhen = (next: When) => {
    setWhen(next)
    // Um atalho de hoje que já passou não fica escolhido.
    if (next === 'today' && slot && slot !== 'other' && atTime(Date.now(), 0, slot) <= Date.now()) {
      setSlot(null)
    }
  }

  const submit = () => {
    const now = Date.now()
    const startMs = startFor(now)
    if (!canSubmit || startMs === undefined) return
    const invited = inviteeId
    setBusy(true)
    setError(null)
    void partyCreate(
      rom.id,
      startMs === null ? null : new Date(startMs).toISOString(),
      invited,
      note.trim() || null,
    )
      .then((party) => {
        void qc.invalidateQueries({ queryKey: PARTIES_QUERY_KEY })
        onClose()
        if (startMs === null) {
          onPlay({ kind: 'host', partyId: party.id, ...(invited ? { inviteAlvaId: invited } : {}) })
          return
        }
        const serverMs = Date.parse(party.startsAt)
        const whenText = new Date(Number.isNaN(serverMs) ? startMs : serverMs).toLocaleString(
          i18n.language,
          { dateStyle: 'short', timeStyle: 'short' },
        )
        push(sysToast(t('parties.mark.created', { when: whenText }), 'Success'))
        navigate('/rede?aba=partidas')
      })
      .catch((e: unknown) => setError(e))
      .finally(() => setBusy(false))
  }

  // `game_unresolved` cai na regra comum: escolher o jogo no catálogo.
  const errorView = error === null ? null : describeError(error, 'party')

  return (
    <FullscreenDialog
      open={open}
      onClose={() => {
        if (!busy) onClose()
      }}
      title={t('parties.mark.title', { game: rom.title })}
      actions={
        <>
          <Button appearance="secondary" disabled={busy} onClick={onClose}>
            {t('parties.mark.back')}
          </Button>
          <Button
            appearance="primary"
            disabled={!canSubmit}
            icon={busy ? <Spinner size="tiny" /> : undefined}
            onClick={submit}
          >
            {t('parties.mark.submit')}
          </Button>
        </>
      }
    >
      <div className={s.layout}>
        <div className={s.game}>
          {rom.boxart && <img className={s.cover} src={rom.boxart} alt="" />}
          <div className={s.gameMeta}>
            <Body1>{rom.title}</Body1>
            <Caption1 className={s.muted}>{platformLabel(rom.systemId)}</Caption1>
          </div>
        </div>
        <NetplayGameCard
          coreId={rom.coreId}
          coreVersion={coreVersion}
          verified={coreVerified}
          gameIdKnown={null}
        />

        {errorView && (
          <MessageBar intent="error">
            <MessageBarBody>
              {errorView.hint ? <MessageBarTitle>{errorView.title}</MessageBarTitle> : errorView.title}
              {errorView.hint}
            </MessageBarBody>
          </MessageBar>
        )}

        <section className={s.section} aria-labelledby={whoId}>
          <span id={whoId} className={s.label}>
            {t('parties.mark.who.label')}
          </span>
          <div className={s.segment} role="group" aria-labelledby={whoId}>
            <ToggleButton checked={who === 'invite'} onClick={() => chooseWho('invite')}>
              {t('parties.mark.who.invite')}
            </ToggleButton>
            <ToggleButton checked={who === 'open'} onClick={() => chooseWho('open')}>
              {t('parties.mark.who.open')}
            </ToggleButton>
          </div>
          {who === 'invite' && (
            <>
              <Input
                className={s.narrow}
                value={search}
                onChange={(_, d) => setSearch(d.value)}
                placeholder={t('parties.mark.who.search')}
                aria-label={t('parties.mark.who.search')}
              />
              {friends.isError ? (
                <Caption1 className={s.muted}>{describeError(friends.error, 'party').title}</Caption1>
              ) : friends.isSuccess && friends.data.length === 0 ? (
                <Caption1 className={s.muted}>{t('netplay.lobby.noFriends')}</Caption1>
              ) : (
                <div className={s.friends}>
                  {sortedFriends.map((f) => (
                    <ToggleButton
                      key={f.id}
                      className={s.friend}
                      appearance="subtle"
                      checked={invitee === f.id}
                      onClick={() => setInvitee((cur) => (cur === f.id ? null : f.id))}
                    >
                      <Avatar
                        name={f.username}
                        image={f.avatarUrl ? { src: f.avatarUrl } : undefined}
                        size={32}
                      />
                      <Body1>{f.username}</Body1>
                      <Badge appearance="tint" color={f.online ? 'success' : 'subtle'}>
                        {f.online ? t('netplay.lobby.online') : t('netplay.lobby.offline')}
                      </Badge>
                    </ToggleButton>
                  ))}
                </div>
              )}
            </>
          )}
        </section>

        <section className={s.section} aria-labelledby={whenId}>
          <span id={whenId} className={s.label}>
            {t('parties.mark.when.label')}
          </span>
          <div className={s.segment} role="group" aria-labelledby={whenId}>
            <ToggleButton
              checked={when === 'now'}
              disabled={!canNow}
              title={canNow ? undefined : t('parties.mark.when.nowNeedsInvitee')}
              onClick={() => chooseWhen('now')}
            >
              {t('parties.mark.when.now')}
            </ToggleButton>
            <ToggleButton checked={when === 'today'} onClick={() => chooseWhen('today')}>
              {t('parties.mark.when.today')}
            </ToggleButton>
            <ToggleButton checked={when === 'tomorrow'} onClick={() => chooseWhen('tomorrow')}>
              {t('parties.mark.when.tomorrow')}
            </ToggleButton>
            <ToggleButton checked={when === 'pick'} onClick={() => chooseWhen('pick')}>
              {t('parties.mark.when.pick')}
            </ToggleButton>
          </div>
          {(when === 'today' || when === 'tomorrow') && (
            <>
              <div className={s.segment} role="group" aria-label={t('parties.mark.when.hours')}>
                {SLOTS.map((h) => (
                  <ToggleButton
                    key={h}
                    checked={slot === h}
                    disabled={when === 'today' && atTime(nowMs, 0, h) <= nowMs}
                    onClick={() => setSlot(h)}
                  >
                    {h}
                  </ToggleButton>
                ))}
                <ToggleButton checked={slot === 'other'} onClick={() => setSlot('other')}>
                  {t('parties.mark.when.other')}
                </ToggleButton>
              </div>
              {slot === 'other' && (
                <Field className={s.narrow} label={t('parties.mark.when.hours')}>
                  <Input type="time" value={otherTime} onChange={(_, d) => setOtherTime(d.value)} />
                </Field>
              )}
            </>
          )}
          {when === 'pick' && (
            <Field className={s.narrow} label={t('parties.mark.when.day')}>
              <Input
                type="datetime-local"
                value={pickValue}
                min={toLocalInput(nowMs)}
                max={toLocalInput(nowMs + MAX_AHEAD_MS)}
                onChange={(_, d) => setPickValue(d.value)}
              />
            </Field>
          )}
        </section>

        <Field label={t('parties.mark.note')}>
          <Textarea
            value={note}
            maxLength={NOTE_MAX}
            resize="vertical"
            onChange={(_, d) => setNote(d.value)}
          />
        </Field>

        <Caption1 className={s.muted}>{t('parties.mark.fixedLine')}</Caption1>
      </div>
    </FullscreenDialog>
  )
}

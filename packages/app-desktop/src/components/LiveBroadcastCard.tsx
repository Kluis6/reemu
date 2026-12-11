import { Body1, Button, Caption1, makeStyles, Subtitle2, tokens } from '@fluentui/react-components'
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type JSX,
  type ReactNode,
} from 'react'
import { useTranslation } from 'react-i18next'
import { useAlvanistaConnect } from '../hooks/useAlvanistaConnect'
import {
  alvanistaOpenSite,
  liveEnd,
  liveOpenPage,
  liveSeatsHostState,
  liveStart,
  liveState,
  onLiveSeatsHostChanged,
  onLiveStateChanged,
  type HostSeatEntryDto,
  type LiveState,
} from '../lib/tauri'

const useStyles = makeStyles({
  card: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground2,
    border: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  cardLive: {
    border: `1px solid ${tokens.colorPaletteRedBorder2}`,
    backgroundColor: tokens.colorPaletteRedBackground1,
  },
  row: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  muted: { color: tokens.colorNeutralForeground3 },
  dot: { color: tokens.colorPaletteRedForeground1 },
  // A linha de fase fica no DOM mesmo vazia (no ar ela não tem texto), para o leitor de tela
  // ouvir cada troca na mesma região. Vazia, desconta o espaçamento do cartão: nada muda na tela.
  status: {
    ':empty': { marginTop: `calc(-1 * ${tokens.spacingVerticalS})` },
  },
})

/**
 * Depois de um toque, os botões do cartão ficam sem efeito por pelo menos este tempo. A troca
 * de fase põe no lugar do botão tocado o contrário dele ("Transmitir" vira "Encerrar") e o foco
 * vai para ele: um segundo toque logo em seguida não pode desfazer o primeiro.
 */
const SECOND_PRESS_GUARD_MS = 600

/** Relógio de uma contagem em segundos, nunca negativo: "mm:ss" abaixo de uma hora, "h:mm:ss" dela em diante. */
export function formatClock(totalSeconds: number): string {
  const total = Math.max(0, Math.floor(Number.isFinite(totalSeconds) ? totalSeconds : 0))
  const two = (n: number) => String(n).padStart(2, '0')
  const h = Math.floor(total / 3600)
  const mm = Math.floor((total % 3600) / 60)
  const ss = total % 60
  return h > 0 ? `${h}:${two(mm)}:${two(ss)}` : `${two(mm)}:${two(ss)}`
}

function parseTime(value: string | null): number | null {
  if (!value) return null
  const ms = Date.parse(value)
  return Number.isNaN(ms) ? null : ms
}

/**
 * O cartão da transmissão ao vivo no Meu Log. Só segue o `LiveState` que o
 * Rust publica: nada começa sozinho e nenhum endereço de transmissão passa
 * por aqui. `onFocusAutoCheckin` leva o foco ao controle do check-in
 * automático do painel e `onFocusVisibility` ao seletor de visibilidade; sem a
 * função, o bloqueio mostra só o texto.
 */
export function LiveBroadcastCard({
  onFocusAutoCheckin,
  onFocusVisibility,
}: {
  onFocusAutoCheckin?: () => void
  onFocusVisibility?: () => void
} = {}): JSX.Element | null {
  const s = useStyles()
  const { t, i18n } = useTranslation()
  const { connect, connecting } = useAlvanistaConnect({ scopes: ['live', 'gamelog'] })
  const [state, setState] = useState<LiveState | null>(null)
  const [seats, setSeats] = useState<HostSeatEntryDto[]>([])
  const [now, setNow] = useState(() => Date.now())
  const [busy, setBusy] = useState(false)
  const busyRef = useRef(false)
  const busyTimer = useRef<ReturnType<typeof setTimeout> | null>(null)
  const cardRef = useRef<HTMLDivElement | null>(null)
  // O foco estava no cartão quando chegou um estado novo.
  const focusWasInCard = useRef(false)

  // Antes de trocar o estado, anota se o foco está no cartão: a troca pode tirar do DOM o botão
  // focado, e aí o foco cai no `body`.
  const accept = useCallback((next: LiveState) => {
    const card = cardRef.current
    if (card && card.contains(document.activeElement)) focusWasInCard.current = true
    setNow(Date.now())
    setState(next)
  }, [])

  useEffect(() => {
    let alive = true
    // Um evento que chega antes da primeira resposta é mais novo que ela.
    let gotEvent = false
    let unlisten: (() => void) | null = null
    void (async () => {
      try {
        const un = await onLiveStateChanged((next) => {
          if (!alive) return
          gotEvent = true
          accept(next)
        })
        if (alive) unlisten = un
        else un()
      } catch {
        // Sem o evento o cartão ainda mostra a leitura da montagem.
      }
      if (!alive) return
      try {
        const first = await liveState(true)
        if (alive && !gotEvent) accept(first)
      } catch {
        // Sem o serviço (por exemplo, sem banco local) o cartão não aparece.
      }
    })()
    return () => {
      alive = false
      unlisten?.()
    }
  }, [accept])

  // Se o foco estava no cartão e caiu no `body` com a troca, volta ao primeiro botão do cartão.
  // Com o foco em outro lugar (ou em lugar nenhum antes da troca), o cartão não mexe nele.
  useLayoutEffect(() => {
    if (!focusWasInCard.current) return
    focusWasInCard.current = false
    const active = document.activeElement
    if (active && active !== document.body) return
    cardRef.current?.querySelector<HTMLButtonElement>('button:not([disabled])')?.focus()
  }, [state])

  useEffect(
    () => () => {
      if (busyTimer.current) clearTimeout(busyTimer.current)
    },
    [],
  )

  const phase = state?.phase
  useEffect(() => {
    if (phase !== 'live') return
    let alive = true
    const off = onLiveSeatsHostChanged((next) => {
      if (alive) setSeats(next.seats)
    })
    void liveSeatsHostState(false)
      .then((snap) => {
        if (alive) setSeats(snap.seats)
      })
      .catch(() => {})
    const id = setInterval(() => setNow(Date.now()), 1000)
    return () => {
      alive = false
      off()
      clearInterval(id)
    }
  }, [phase])

  // Um comando por vez: o segundo toque antes de o primeiro voltar, ou antes de
  // `SECOND_PRESS_GUARD_MS`, não faz nada. Os botões ficam desabilitados mas focáveis, para o
  // foco não sair deles enquanto isso.
  const run = useCallback((fn: () => Promise<unknown>) => {
    if (busyRef.current) return
    busyRef.current = true
    setBusy(true)
    const pressedAt = Date.now()
    let pending: Promise<unknown>
    try {
      pending = fn()
    } catch (err) {
      pending = Promise.reject(err)
    }
    void pending
      .catch(() => {
        // Continua mostrando o estado que tem; o evento traz o seguinte.
      })
      .finally(() => {
        const release = () => {
          busyTimer.current = null
          busyRef.current = false
          setBusy(false)
        }
        const rest = SECOND_PRESS_GUARD_MS - (Date.now() - pressedAt)
        if (rest > 0) busyTimer.current = setTimeout(release, rest)
        else release()
      })
  }, [])

  if (!state || state.phase === 'unavailable') return null

  const lang = i18n.language
  const minutes = (sec: number) => t('live.minutes', { count: Math.max(1, Math.floor(sec / 60)) })

  let line: string | null = null
  const buttons: ReactNode[] = []
  let hint: string | null = null

  const startButton = (key: string, label: string) => (
    <Button
      key={key}
      appearance="primary"
      size="small"
      disabledFocusable={busy}
      onClick={() => run(liveStart)}
    >
      {label}
    </Button>
  )
  const stopButton = (
    <Button
      key="stop"
      appearance="secondary"
      size="small"
      disabledFocusable={busy}
      onClick={() => run(liveEnd)}
    >
      {t('live.stop')}
    </Button>
  )

  switch (state.phase) {
    case 'blocked': {
      const block = state.block
      if (block === 'dailyLimit') {
        const at = parseTime(state.resetsAt)
        line =
          at === null
            ? t('live.block.dailyLimitNoTime')
            : t('live.block.dailyLimit', {
                time: new Intl.DateTimeFormat(lang, {
                  hour: '2-digit',
                  minute: '2-digit',
                }).format(new Date(at)),
              })
      } else if (block === 'budget') {
        const at = parseTime(state.resetsAt)
        line =
          at === null
            ? t('live.block.budgetNoDate')
            : t('live.block.budget', {
                date: new Intl.DateTimeFormat(lang, {
                  day: '2-digit',
                  month: '2-digit',
                }).format(new Date(at)),
              })
      } else if (block) {
        line = t(`live.block.${block}`)
      }
      if (block === 'needsAuth') {
        buttons.push(
          <Button
            key="authorize"
            appearance="primary"
            size="small"
            disabledFocusable={connecting}
            onClick={connect}
          >
            {t('live.authorize')}
          </Button>,
        )
      } else if (block === 'tier') {
        buttons.push(
          <Button
            key="plans"
            appearance="primary"
            size="small"
            onClick={() => void alvanistaOpenSite('plans').catch(() => {})}
          >
            {t('live.seePlans')}
          </Button>,
        )
      } else if (block === 'noSession' || block === 'capacity' || block === 'unreachable') {
        buttons.push(startButton('retry', t('live.retry')))
      } else if (block === 'noFfmpeg') {
        hint = t('gamelog.ffmpegMissingHint')
      } else if (block === 'autoCheckinOff' && onFocusAutoCheckin) {
        buttons.push(
          <Button key="fix" appearance="primary" size="small" onClick={onFocusAutoCheckin}>
            {t('live.fixAutoCheckin')}
          </Button>,
        )
      } else if (block === 'visibilityPrivate' && onFocusVisibility) {
        buttons.push(
          <Button key="fixVisibility" appearance="primary" size="small" onClick={onFocusVisibility}>
            {t('live.fixVisibility')}
          </Button>,
        )
      }
      break
    }
    case 'ready': {
      if (state.unlimited || state.maxSeconds === null) {
        line = t('live.readyUnlimited')
      } else {
        line = t('live.readyLimited', {
          perLive: minutes(state.maxSeconds),
          left: minutes(state.dailySecondsLeft ?? state.maxSeconds),
        })
      }
      buttons.push(startButton('start', t('live.start')))
      break
    }
    case 'starting':
      line = t('live.starting')
      buttons.push(stopButton)
      break
    case 'awaitingVideo':
      line = t('live.awaitingVideo')
      buttons.push(stopButton)
      break
    case 'reconnecting':
      line = t('live.reconnecting')
      buttons.push(stopButton)
      break
    case 'live':
      buttons.push(stopButton)
      if (state.canOpenPage) {
        buttons.push(
          <Button
            key="page"
            appearance="subtle"
            size="small"
            disabledFocusable={busy}
            onClick={() => run(liveOpenPage)}
          >
            {t('live.openPage')}
          </Button>,
        )
      }
      break
    case 'ended':
      line = t(`live.end.${state.end ?? 'other'}`)
      // Depois de um fim sem falha (o botão, o prazo da bandeja) um toque basta: o botão é o de
      // começar.
      buttons.push(
        state.end === 'host' || state.end === 'backgroundTimeout'
          ? startButton('start', t('live.start'))
          : startButton('retry', t('live.retry')),
      )
      break
  }

  let onAir: ReactNode = null
  if (state.phase === 'live') {
    const endsAt = parseTime(state.endsAt)
    const startedAt = parseTime(state.startedAt)
    let clockText: string | null = null
    if (endsAt !== null) {
      clockText = t('live.remaining', { clock: formatClock(Math.ceil((endsAt - now) / 1000)) })
    } else if (startedAt !== null) {
      clockText = t('live.elapsed', { clock: formatClock(Math.floor((now - startedAt) / 1000)) })
    }
    onAir = (
      <div className={s.row}>
        <Body1>
          <span aria-hidden className={s.dot}>
            ●{' '}
          </span>
          {t('live.onAir')}
        </Body1>
        {clockText && <Body1>{clockText}</Body1>}
        <Caption1 className={s.muted}>{t('live.viewers', { count: state.viewers })}</Caption1>
        {seats.map((seat) => (
          <Caption1 key={`${seat.port}-${seat.alvaId}`} className={s.muted}>
            {`P${seat.port + 1} @${seat.username || t('live.seats.unknownGamer')}`}
          </Caption1>
        ))}
      </div>
    )
  }

  return (
    <div
      ref={cardRef}
      className={state.phase === 'live' ? `${s.card} ${s.cardLive}` : s.card}
      data-testid="live-broadcast-card"
    >
      <Subtitle2>{t('live.title')}</Subtitle2>
      {onAir}
      {/* Só a linha de fase é anunciada: o relógio e os espectadores mudam a cada segundo. */}
      <Body1 role="status" className={s.status}>
        {line}
      </Body1>
      {hint && <Caption1 className={s.muted}>{hint}</Caption1>}
      {buttons.length > 0 && <div className={s.row}>{buttons}</div>}
    </div>
  )
}

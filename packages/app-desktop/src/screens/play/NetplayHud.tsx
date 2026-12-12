import { makeStyles, mergeClasses, tokens } from '@fluentui/react-components'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import {
  getNetplaySettings,
  onNetplaySettingsChanged,
  type NetplaySettings,
} from '../../lib/tauri'
import { NetplayVoiceHud } from '../../components/voice/NetplayVoiceHud'
import { useNetplayStore } from '../../stores/useNetplayStore'

const useStyles = makeStyles({
  pill: {
    position: 'fixed',
    top: tokens.spacingVerticalL,
    left: tokens.spacingHorizontalL,
    zIndex: 90,
    pointerEvents: 'none',
    display: 'inline-flex',
    alignItems: 'center',
    columnGap: tokens.spacingHorizontalS,
    padding: `${tokens.spacingVerticalXS} ${tokens.spacingHorizontalM}`,
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'rgba(0, 0, 0, 0.72)',
    color: '#fff',
    fontSize: tokens.fontSizeBase200,
    fontWeight: tokens.fontWeightSemibold,
    boxShadow: tokens.shadow8,
  },
  amber: {
    backgroundColor: 'rgba(180, 110, 0, 0.88)',
  },
  red: {
    backgroundColor: 'rgba(180, 30, 30, 0.9)',
  },
  dot: {
    opacity: 0.65,
  },
})

function NetplayStatsPill() {
  const { t } = useTranslation()
  const s = useStyles()
  const qc = useQueryClient()
  const status = useNetplayStore((st) => st.status)

  const settingsQuery = useQuery({
    queryKey: ['netplay-settings'],
    queryFn: getNetplaySettings,
    retry: false,
  })

  useEffect(() => {
    return onNetplaySettingsChanged((next: NetplaySettings) => {
      qc.setQueryData(['netplay-settings'], next)
    })
  }, [qc])

  const [recentResync, setRecentResync] = useState(false)
  const prevResyncsRef = useRef<number | null>(null)

  useEffect(() => {
    const cur = status.resyncs
    const prev = prevResyncsRef.current
    prevResyncsRef.current = cur
    if (prev !== null && cur !== null && cur > prev) {
      const start = window.setTimeout(() => setRecentResync(true), 0)
      const end = window.setTimeout(() => setRecentResync(false), 5000)
      return () => {
        window.clearTimeout(start)
        window.clearTimeout(end)
      }
    }
    return undefined
  }, [status.resyncs, status.sessionId])

  const active = status.phase === 'connecting' || status.phase === 'running'
  if (!active) return null
  if (settingsQuery.isLoading) return null
  if (settingsQuery.data && !settingsQuery.data.showHud) return null

  const tone: 'normal' | 'amber' | 'red' = status.stalled
    ? 'amber'
    : (status.rttMs ?? 0) > 200 || recentResync
      ? 'red'
      : 'normal'

  const transfer = status.transfer
  const transferPct =
    transfer && transfer.total > 0
      ? Math.min(100, Math.round((transfer.received / transfer.total) * 100))
      : null

  const rollbackFrames = Number((status.rollbackAvg ?? 0).toFixed(1))

  return (
    <div
      data-testid="netplay-hud"
      data-tone={tone}
      className={mergeClasses(
        s.pill,
        tone === 'amber' && s.amber,
        tone === 'red' && s.red,
      )}
      role="status"
      aria-live="polite"
    >
      {transferPct !== null ? (
        <span>{t('netplay.hud.transfer', { pct: transferPct })}</span>
      ) : (
        <>
          {status.localPort !== null && (
            <>
              <span>{t('netplay.hud.port', { port: status.localPort + 1 })}</span>
              <span className={s.dot} aria-hidden>
                ·
              </span>
            </>
          )}
          <span>{t('netplay.hud.rtt', { ms: status.rttMs ?? 0 })}</span>
          <span className={s.dot} aria-hidden>
            ·
          </span>
          <span>{t('netplay.hud.rollback', { frames: rollbackFrames })}</span>
        </>
      )}
    </div>
  )
}

/**
 * A barra do netplay: números da conexão e, ao lado, a voz com o parceiro
 * (quem fala, microfone, "Ligar para @parceiro"). A voz não depende da
 * opção de mostrar a barra: o microfone precisa de um botão mesmo com ela
 * escondida, porque o atalho só vale com o ReEmu em foco.
 */
export function NetplayHud() {
  return (
    <>
      <NetplayStatsPill />
      <NetplayVoiceHud />
    </>
  )
}

import type { RadarListenReportInput } from './tauri'

export const LISTEN_BUCKETS = 100
export const PLAY_THRESHOLD_MS = 5_000
export const FLUSH_INTERVAL_MS = 30_000
export const SEEK_JUMP_MS = 2_000

function makeSessionId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID()
  }
  return `sess-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`
}

function clampBucket(positionMs: number, durationMs: number): number | null {
  if (!Number.isFinite(positionMs) || !Number.isFinite(durationMs) || durationMs <= 0) {
    return null
  }
  const raw = Math.floor((Math.max(0, positionMs) * LISTEN_BUCKETS) / durationMs)
  return Math.max(0, Math.min(LISTEN_BUCKETS - 1, raw))
}

/**
 * Rastreador estatistico de reproducao compativel 1:1 com o `ListenTracker` do
 * Alvanista (`internal/mediastats`). Contabiliza tempo real ouvido/assistido
 * (ignorando saltos de seek > 2s), preenche os 100 buckets de retencao (`0..99`)
 * e so emite batidas apos o piso de 5 segundos (`PLAY_THRESHOLD_MS`).
 */
export class ListenTracker {
  private postId: string
  private surface: string
  private sessionId: string
  private lastPositionMs: number | null = null
  private durationMs = 0
  private totalPlayedMs = 0
  private pendingPlayedMs = 0
  private pendingBuckets = new Set<number>()

  constructor(postId: string, surface = 'roster') {
    this.postId = postId.trim()
    this.surface = surface
    this.sessionId = makeSessionId()
  }

  get currentPostId(): string {
    return this.postId
  }

  get currentSessionId(): string {
    return this.sessionId
  }

  get playedMs(): number {
    return this.totalPlayedMs
  }

  reset(postId: string, surface = 'roster'): void {
    this.postId = postId.trim()
    this.surface = surface
    this.sessionId = makeSessionId()
    this.lastPositionMs = null
    this.durationMs = 0
    this.totalPlayedMs = 0
    this.pendingPlayedMs = 0
    this.pendingBuckets.clear()
  }

  /** Registra o inicio ou retomada na posicao atual sem somar o salto anterior. */
  anchor(positionMs: number, durationMs?: number): void {
    if (Number.isFinite(positionMs) && positionMs >= 0) {
      this.lastPositionMs = Math.round(positionMs)
    }
    if (durationMs !== undefined && Number.isFinite(durationMs) && durationMs > 0) {
      this.durationMs = Math.round(durationMs)
    }
  }

  /**
   * Alimenta o progresso continuo (`timeupdate`) e devolve um relatorio quando
   * atinge a janela periodica de 30s (respeitando o piso inicial de 5s).
   */
  tick(positionMs: number, durationMs: number): RadarListenReportInput | null {
    if (!this.postId || !Number.isFinite(positionMs) || !Number.isFinite(durationMs) || durationMs <= 0) {
      return null
    }
    const pos = Math.max(0, Math.round(positionMs))
    const dur = Math.max(1, Math.round(durationMs))
    this.durationMs = dur

    if (this.lastPositionMs !== null) {
      const delta = pos - this.lastPositionMs
      if (delta > 0 && delta <= SEEK_JUMP_MS) {
        this.totalPlayedMs += delta
        this.pendingPlayedMs += delta
        const b = clampBucket(pos, dur)
        if (b !== null) {
          this.pendingBuckets.add(b)
        }
      }
    } else {
      const b = clampBucket(pos, dur)
      if (b !== null) {
        this.pendingBuckets.add(b)
      }
    }

    this.lastPositionMs = pos

    if (this.totalPlayedMs >= PLAY_THRESHOLD_MS && this.pendingPlayedMs >= FLUSH_INTERVAL_MS) {
      return this.buildReport(pos)
    }
    return null
  }

  /**
   * Descarrega o saldo pendente ao pausar, encerrar ou trocar de faixa,
   * desde que a sessao ja tenha ultrapassado o piso de 5 segundos.
   */
  flush(positionMs?: number, durationMs?: number): RadarListenReportInput | null {
    if (positionMs !== undefined && durationMs !== undefined && durationMs > 0) {
      // Incorpora eventual ultimo delta curto antes de pausar/terminar.
      const pos = Math.max(0, Math.round(positionMs))
      const dur = Math.max(1, Math.round(durationMs))
      this.durationMs = dur
      if (this.lastPositionMs !== null) {
        const delta = pos - this.lastPositionMs
        if (delta > 0 && delta <= SEEK_JUMP_MS) {
          this.totalPlayedMs += delta
          this.pendingPlayedMs += delta
          const b = clampBucket(pos, dur)
          if (b !== null) {
            this.pendingBuckets.add(b)
          }
        }
      }
      this.lastPositionMs = pos
    }

    if (
      !this.postId ||
      this.durationMs <= 0 ||
      this.totalPlayedMs < PLAY_THRESHOLD_MS ||
      (this.pendingPlayedMs <= 0 && this.pendingBuckets.size === 0)
    ) {
      return null
    }

    return this.buildReport(this.lastPositionMs ?? 0)
  }

  private buildReport(positionMs: number): RadarListenReportInput {
    const buckets = Array.from(this.pendingBuckets).sort((a, b) => a - b)
    const report: RadarListenReportInput = {
      postId: this.postId,
      surface: this.surface,
      sessionId: this.sessionId,
      durationMs: this.durationMs,
      positionMs: Math.max(0, Math.round(positionMs)),
      msPlayed: Math.max(1, Math.round(this.pendingPlayedMs)),
      buckets,
    }
    this.pendingPlayedMs = 0
    this.pendingBuckets.clear()
    return report
  }
}

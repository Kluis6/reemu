import { describe, expect, it } from 'vitest'
import { ListenTracker } from './listenTracker'

describe('ListenTracker', () => {
  it('ignores sessions shorter than the 5s listener threshold', () => {
    const tracker = new ListenTracker('11111111-2222-3333-4444-555555555555')
    tracker.anchor(0, 600_000)
    expect(tracker.tick(1_000, 600_000)).toBeNull()
    expect(tracker.tick(2_500, 600_000)).toBeNull()
    expect(tracker.tick(4_200, 600_000)).toBeNull()
    expect(tracker.flush()).toBeNull()
  })

  it('ignores seek jumps > 2s and flushes periodic 30s reports with heatmap buckets', () => {
    const tracker = new ListenTracker('11111111-2222-3333-4444-555555555555')
    const duration = 100_000 // 100s -> cada segundo equivale a 1 bucket
    tracker.anchor(0, duration)

    // Avanca 29 segundos em passos de 1s: ainda nao bateu 30s
    for (let t = 1_000; t <= 29_000; t += 1_000) {
      expect(tracker.tick(t, duration)).toBeNull()
    }

    // Salto de seek para 60s (> 2s): nao conta como tempo reproduzido
    expect(tracker.tick(60_000, duration)).toBeNull()
    expect(tracker.playedMs).toBe(29_000)

    // Mais 1s de reproducao real em 61s -> atinge 30s acumulados e faz flush automatico!
    const periodic = tracker.tick(61_000, duration)
    expect(periodic).not.toBeNull()
    expect(periodic?.msPlayed).toBe(30_000)
    expect(periodic?.positionMs).toBe(61_000)
    expect(periodic?.surface).toBe('roster')
    expect(periodic?.buckets).toContain(1)
    expect(periodic?.buckets).toContain(29)
    expect(periodic?.buckets).toContain(61)
    expect(periodic?.buckets).not.toContain(45)

    // Mais 2s antes de pausar: flush de pausa entrega apenas o delta residual (2s)
    expect(tracker.tick(62_000, duration)).toBeNull()
    const onPause = tracker.flush(63_000, duration)
    expect(onPause).not.toBeNull()
    expect(onPause?.msPlayed).toBe(2_000)
    expect(onPause?.positionMs).toBe(63_000)
    expect(tracker.flush()).toBeNull()
  })
})

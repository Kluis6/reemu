// Preferências de retorno da interface, guardadas neste aparelho.
const SOUNDS_KEY = 'reemu.uiSounds'
const MOTION_KEY = 'reemu.reduceMotion'

function read(key: string): string | null {
  try {
    return localStorage.getItem(key)
  } catch {
    return null
  }
}

function write(key: string, on: boolean) {
  try {
    localStorage.setItem(key, on ? '1' : '0')
  } catch {
    // sem armazenamento, a escolha vale até fechar o app
  }
}

/** Sons de navegação: ligados por padrão, como no console. */
export const getUiSounds = () => read(SOUNDS_KEY) !== '0'
export const setUiSounds = (on: boolean) => write(SOUNDS_KEY, on)

export const getReduceMotion = () => read(MOTION_KEY) === '1'

/** Marca o `<html>`; o `index.css` tira animações e transições. Quem pede isso no
 *  sistema já é atendido pelas regras `prefers-reduced-motion` de cada componente. */
export function applyReduceMotion(on = getReduceMotion()) {
  document.documentElement.toggleAttribute('data-reduce-motion', on)
}

export function setReduceMotion(on: boolean) {
  write(MOTION_KEY, on)
  applyReduceMotion(on)
}

export type UiSound =
  | 'move'
  | 'confirm'
  | 'back'
  | 'liveStart'
  | 'liveEnding'
  | 'liveEnd'
  | 'liveSeatRequest'

// Tons curtos e baixos, gerados na hora: sem arquivo de áudio para distribuir.
const TONES: Record<UiSound, { freq: number; ms: number; gain?: number; secondFreq?: number }> = {
  move: { freq: 660, ms: 25 },
  confirm: { freq: 880, ms: 45 },
  back: { freq: 440, ms: 45 },
  liveStart: { freq: 880, ms: 120 },
  liveEnding: { freq: 660, ms: 200 },
  liveEnd: { freq: 440, ms: 200 },
  liveSeatRequest: { freq: 784, secondFreq: 1046.5, ms: 130, gain: 0.16 },
}

let audio: AudioContext | null = null

export function playUiSound(sound: UiSound) {
  if (!getUiSounds() || typeof AudioContext === 'undefined') return
  audio ??= new AudioContext()
  if (audio.state === 'suspended') void audio.resume()
  const { freq, secondFreq, ms, gain: peak = 0.03 } = TONES[sound]
  const now = audio.currentTime
  const dur = ms / 1000
  const scheduleTone = (toneFreq: number, startAt: number, duration: number) => {
    if (!audio) return
    const osc = audio.createOscillator()
    const g = audio.createGain()
    osc.frequency.value = toneFreq
    g.gain.setValueAtTime(peak, startAt)
    g.gain.exponentialRampToValueAtTime(0.001, startAt + duration)
    osc.connect(g).connect(audio.destination)
    osc.start(startAt)
    osc.stop(startAt + duration)
  }
  scheduleTone(freq, now, dur)
  if (secondFreq) {
    scheduleTone(secondFreq, now + dur * 0.85, dur * 1.15)
  }
}

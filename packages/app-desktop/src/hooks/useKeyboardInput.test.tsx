// @vitest-environment happy-dom
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { useKeyboardInput } from './useKeyboardInput'

const { inputKey } = vi.hoisted(() => ({
  inputKey: vi.fn(() => Promise.resolve()),
}))
vi.mock('../lib/tauri', () => ({ inputKey }))

function press(code: string, type: 'keydown' | 'keyup' = 'keydown') {
  const ev = new KeyboardEvent(type, { code, cancelable: true, bubbles: true })
  window.dispatchEvent(ev)
  return ev
}

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

function Probe() {
  useKeyboardInput()
  return null
}

function mount() {
  const root = createRoot(document.createElement('div'))
  act(() => root.render(<Probe />))
  return () => act(() => root.unmount())
}

describe('useKeyboardInput', () => {
  beforeEach(() => inputKey.mockClear())

  it('F7 keydown is forwarded and its browser default (caret browsing) is cancelled', () => {
    const unmount = mount()
    const ev = press('F7')
    // `key`, modificadores e repetição vão junto (teclado do core, #131).
    expect(inputKey).toHaveBeenCalledWith('F7', true, expect.any(String), expect.any(Number), false)
    expect(ev.defaultPrevented).toBe(true)
    unmount()
  })

  it('other keys keep their default and are still forwarded', () => {
    const unmount = mount()
    const ev = press('KeyA')
    // `key`, modificadores e repetição vão junto (teclado do core, #131).
    expect(inputKey).toHaveBeenCalledWith('KeyA', true, expect.any(String), expect.any(Number), false)
    expect(ev.defaultPrevented).toBe(false)
    unmount()
  })
})

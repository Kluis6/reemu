import { describe, expect, it } from 'vitest'
import main from '../../../../apps/desktop/src-tauri/capabilities/default.json'
import handlers from '../../../../apps/desktop/src-tauri/src/ipc_commands.rs?raw'
import wrappers from './tauri.ts?raw'

/** Último segmento dos caminhos passados ao generate_handler! e ao AppManifest. */
const registered = [...handlers.matchAll(/^\s*(?:\w+::)+(\w+),\s*$/gm)].map((m) => m[1])

/** Os comandos chamados em `tauri.ts`; os de plugin (`plugin:x|y`) ficam de fora. */
function invoked(ts: string): string[] {
  return [...ts.matchAll(/\binvoke(?:<[\s\S]*?>)?\(\s*'([a-z0-9_]+)'/g)].map((m) => m[1])
}

describe('comandos do backend', () => {
  it('todo comando chamado pelo frontend está registrado no Rust', () => {
    const known = new Set(registered)
    const calls = invoked(wrappers)
    expect(calls.length).toBeGreaterThan(50)
    expect(calls.filter((c) => !known.has(c))).toEqual([])
  })

  it('a janela principal autoriza explicitamente cada comando registrado, sem duplicatas ou sobras', () => {
    const permissions = main.permissions.filter((id) => !id.includes(':'))
    const expected = registered.map((name) => 'allow-' + name.replaceAll('_', '-'))
    expect(new Set(registered).size).toBe(registered.length)
    expect(permissions.sort()).toEqual(expected.sort())
  })
})

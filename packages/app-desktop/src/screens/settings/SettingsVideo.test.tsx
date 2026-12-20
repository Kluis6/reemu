// @vitest-environment happy-dom
import { FluentProvider, webDarkTheme } from '@fluentui/react-components'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act } from 'react'
import { createRoot } from 'react-dom/client'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import '../../i18n'
import type {
  AspectSettings,
  BezelCatalogItem,
  RomEntry,
  ShaderAssignments,
  ShaderInfo,
  ShaderParam,
  SystemSettings,
} from '../../lib/tauri'
import { SettingsSystem } from './SettingsSystem'
import { SettingsVideo } from './SettingsVideo'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(Element.prototype as { animate?: unknown }).animate = undefined

const mocks = vi.hoisted(() => ({
  getAspectSettings: vi.fn<() => Promise<AspectSettings>>(),
  getSystemSettings: vi.fn<() => Promise<SystemSettings>>(),
  setAspect: vi.fn<(...args: unknown[]) => Promise<void>>(),
  getShaderInfo: vi.fn<() => Promise<ShaderInfo>>(),
  getShaderAssignments: vi.fn<() => Promise<ShaderAssignments>>(),
  setShader: vi.fn<(...args: unknown[]) => Promise<null>>(),
  getShaderParams: vi.fn<(...args: unknown[]) => Promise<ShaderParam[]>>(),
  setShaderParam: vi.fn<(...args: unknown[]) => Promise<void>>(),
  resetShaderParams: vi.fn<(...args: unknown[]) => Promise<void>>(),
  shaderPreviewSource: vi.fn<() => Promise<ArrayBuffer>>(),
  renderShaderPreview: vi.fn<() => Promise<ArrayBuffer>>(),
  listRoms: vi.fn<() => Promise<RomEntry[]>>(),
  listPendingMatches: vi.fn<() => Promise<never[]>>(),
  bezelCatalog: vi.fn<() => Promise<BezelCatalogItem[]>>(),
  bezelUpdates: vi.fn<() => Promise<string[]>>(),
  downloadBezelPack: vi.fn<(...args: unknown[]) => Promise<number>>(),
}))

vi.mock('../../lib/tauri', async (importOriginal) => {
  const actual = await importOriginal<typeof import('../../lib/tauri')>()
  return {
    ...actual,
    ...mocks,
  }
})

let host: HTMLDivElement
let unmount: () => Promise<void>

async function settle() {
  for (let i = 0; i < 6; i++) {
    await act(async () => {
      await new Promise((r) => setTimeout(r, 10))
    })
  }
}

async function mount(section?: 'opcoes' | 'shaders' | 'molduras') {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  host = document.createElement('div')
  document.body.appendChild(host)
  const root = createRoot(host)
  await act(async () => {
    root.render(
      <FluentProvider theme={webDarkTheme}>
        <QueryClientProvider client={qc}>
          <MemoryRouter initialEntries={[section === 'opcoes' ? '/settings/sistema/opcoes' : '/settings/video']}>
            <Routes>
              <Route path="/settings/video" element={<SettingsVideo section={section === 'opcoes' ? undefined : section} />} />
              <Route path="/settings/sistema/opcoes" element={<SettingsSystem section="opcoes" />} />
            </Routes>
          </MemoryRouter>
        </QueryClientProvider>
      </FluentProvider>,
    )
  })
  await settle()
  unmount = async () => {
    await act(async () => root.unmount())
    host.remove()
    document.body.innerHTML = ''
  }
}

beforeEach(() => {
  Object.values(mocks).forEach((fn) => fn.mockReset())
  mocks.getSystemSettings.mockResolvedValue({ autostart: false, startFullscreen: false, minimizeToTray: false, closeToTray: false, startInTray: false })
  mocks.listPendingMatches.mockResolvedValue([])
  mocks.listRoms.mockResolvedValue([])
  mocks.bezelUpdates.mockResolvedValue([])
  mocks.downloadBezelPack.mockResolvedValue(0)
  mocks.setAspect.mockResolvedValue(undefined)
  mocks.setShader.mockResolvedValue(null)
  mocks.setShaderParam.mockResolvedValue(undefined)
  mocks.resetShaderParams.mockResolvedValue(undefined)
  mocks.shaderPreviewSource.mockResolvedValue(new ArrayBuffer(0))
  mocks.renderShaderPreview.mockResolvedValue(new ArrayBuffer(0))
  mocks.getShaderParams.mockResolvedValue([])
  mocks.getShaderInfo.mockResolvedValue({
    active: 'plain',
    available: ['plain', 'crt', 'lcd'],
    curated: [],
    gpu: false,
  })
})

afterEach(async () => {
  if (unmount) await unmount()
})

describe('SettingsVideo', () => {
  it('lists downloadable bezels even when the library has no ROMs', async () => {
    mocks.bezelCatalog.mockResolvedValue([
      { systemId: 'wii', label: 'Wii', installed: false },
      { systemId: 'gamecube', label: 'GameCube', installed: false },
    ])

    await mount('molduras')

    const rows = [...host.querySelectorAll('strong')].filter(
      (row) => row.textContent === 'GameCube' || row.textContent === 'Wii',
    )
    expect(rows.map((row) => row.textContent)).toEqual(['GameCube', 'Wii'])
    const buttons = host.querySelectorAll<HTMLButtonElement>('button[aria-label="Baixar"]')
    expect(buttons).toHaveLength(2)
    await act(async () => buttons[1]!.click())
    await settle()
    expect(mocks.downloadBezelPack).toHaveBeenCalledWith('wii', expect.any(Function))
  })

  it('filters bezels by status and search and updates every outdated installed pack', async () => {
    const packs = [
      { systemId: 'wii', label: 'Wii', installed: false },
      { systemId: 'gamecube', label: 'GameCube', installed: true },
      { systemId: 'snes', label: 'Super Nintendo', installed: true },
      { systemId: 'n64', label: 'Nintendo 64', installed: true },
    ]
    let outdated = ['gamecube', 'snes', 'wii']
    mocks.bezelCatalog.mockResolvedValue(packs)
    mocks.bezelUpdates.mockImplementation(async () => outdated)
    mocks.downloadBezelPack.mockImplementation(async (id) => {
      outdated = outdated.filter((entry) => entry !== id)
      return 0
    })
    await mount('molduras')

    const panel = host.querySelector<HTMLElement>('[role="tabpanel"]')!
    const tabs = host.querySelectorAll<HTMLButtonElement>('[role="tab"]')
    const names = () => [...panel.querySelectorAll('strong')].map((row) => row.textContent)
    expect(names()).toEqual(['GameCube', 'Nintendo 64', 'Super Nintendo', 'Wii'])
    panel.scrollTop = 100
    await act(async () => tabs[1]!.click())
    expect(tabs[1]!.textContent).toBe('Baixadas')
    expect(names()).toEqual(['GameCube', 'Nintendo 64', 'Super Nintendo'])
    expect(panel.scrollTop).toBe(0)
    expect(host.textContent).toContain('3 de 4 molduras')
    await act(async () => tabs[2]!.click())
    expect(names()).toEqual(['GameCube', 'Super Nintendo'])

    const search = host.querySelector<HTMLInputElement>('input[aria-label="Buscar molduras por plataforma"]')!
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!.call(search, 'snes')
      search.dispatchEvent(new Event('input', { bubbles: true }))
    })
    expect(names()).toEqual(['Super Nintendo'])

    const updateAll = [...host.querySelectorAll('button')].find((button) => button.textContent === 'Atualizar 2 molduras')!
    await act(async () => updateAll.click())
    await settle()
    expect(mocks.downloadBezelPack.mock.calls.map(([id]) => id)).toEqual(['gamecube', 'snes'])
    expect(names()).toEqual([])
  })

  it('renders the Shaders and Molduras cards in Decorações', async () => {
    await mount()
    const links = [...host.querySelectorAll('a')].map((a) => a.getAttribute('href'))
    expect(links).toEqual([
      '/settings/video/shaders',
      '/settings/video/molduras',
    ])
    expect(host.textContent).toContain('Shaders')
    expect(host.textContent).toContain('Molduras')
  })

  it('edits global aspect ratio and resets per-platform overrides with one click', async () => {
    mocks.getAspectSettings.mockResolvedValue({
      atDefault: '4:3',
      systems: { snes: '16:9', gba: 'core' },
    })
    await mount('opcoes')

    const aspectSection = host.querySelector('section[aria-label="Proporção da imagem"]')
    expect(aspectSection?.textContent).toContain('Super Nintendo')
    expect(host.textContent).toContain('Game Boy Advance')
    expect(host.textContent).toContain('16:9')

    // Reset SNES override with 1-click button
    const resetSnes = host.querySelector<HTMLButtonElement>(
      'button[aria-label="Voltar Super Nintendo para o padrão geral"]',
    )
    expect(resetSnes).not.toBeNull()
    await act(async () => {
      resetSnes!.click()
    })
    expect(mocks.setAspect).toHaveBeenCalledWith('system', '', null, 'snes')

    // Change global default aspect via SelectBlock menu
    const globalTrigger = [...host.querySelectorAll<HTMLButtonElement>('button')].find((b) =>
      b.getAttribute('aria-label')?.startsWith('Todos os jogos:'),
    )
    expect(globalTrigger).not.toBeNull()
    await act(async () => {
      globalTrigger!.click()
    })
    await settle()
    const option169 = [...document.body.querySelectorAll<HTMLElement>('[role="menuitemradio"]')].find(
      (el) => el.textContent === '16:9',
    )
    expect(option169).not.toBeNull()
    await act(async () => {
      option169!.click()
    })
    expect(mocks.setAspect).toHaveBeenCalledWith('default', '', '16:9')
  })

  it('hides the default shader hint, moves the scope selectors to the Aplicar modal and shows the active shader badge', async () => {
    mocks.getShaderInfo.mockResolvedValue({
      active: 'crt',
      available: ['plain', 'crt', 'lcd'],
      curated: [],
      gpu: true,
    })
    await mount('shaders')

    expect(host.textContent).not.toContain('Shader padrão pra todos os jogos')
    expect(
      [...host.querySelectorAll('button')].some((b) =>
        b.getAttribute('aria-label')?.startsWith('Aplicar em:'),
      ),
    ).toBe(false)
    expect(host.querySelector('[data-testid="shader-preview-active"]')?.textContent).toBe('CRT')
    expect(mocks.getShaderParams).toHaveBeenCalledWith('default')

    // "Aplicar" abre o modal com "Aplicar em" e a plataforma desabilitada.
    await openScopeDialog()
    expect(document.body.textContent).toContain('Onde aplicar o shader')
    expect(scopeButton()).toBeDefined()
    const platformBtn = [...document.body.querySelectorAll<HTMLButtonElement>('button')].find((b) =>
      b.getAttribute('aria-label')?.startsWith('Plataformas:'),
    )
    expect(platformBtn?.disabled).toBe(true)
  })

  /** Abre o modal do botão "Aplicar" (abaixo da prévia). */
  const openScopeDialog = async () => {
    const applyBtn = [...host.querySelectorAll<HTMLButtonElement>('button')].find(
      (b) => b.textContent === 'Aplicar',
    )
    expect(applyBtn).toBeDefined()
    await act(async () => applyBtn!.click())
    await settle()
  }
  /** "Aplicar em" dentro do modal (portal no `document.body`). */
  const scopeButton = () =>
    [...document.body.querySelectorAll<HTMLButtonElement>('button')].find((b) =>
      b.getAttribute('aria-label')?.startsWith('Aplicar em:'),
    )

  it('switches shader scope to a specific platform and sets or inherits shader', async () => {
    mocks.getShaderInfo.mockResolvedValue({
      active: 'crt',
      available: ['plain', 'crt', 'lcd'],
      curated: [],
      gpu: true,
    })
    mocks.getShaderAssignments.mockResolvedValue({
      atDefault: 'crt',
      systems: { snes: 'lcd' },
    })
    await mount('shaders')

    // Initially in 'default' scope, 'CRT' is selected
    expect(mocks.getShaderParams).toHaveBeenCalledWith('default')

    // Switch scope to 'Plataforma específica' (no modal do "Aplicar")
    await openScopeDialog()
    expect(document.body.textContent).toContain('Todos os jogos (padrão)')
    const scopeBtn = scopeButton()
    expect(scopeBtn).toBeDefined()
    await act(async () => {
      scopeBtn!.click()
    })
    await settle()
    const platformScopeItem = [
      ...document.body.querySelectorAll<HTMLElement>('[role="menuitemradio"]'),
    ].find((el) => el.textContent === 'Plataforma específica')
    expect(platformScopeItem).not.toBeNull()
    await act(async () => {
      platformScopeItem!.click()
    })
    await settle()

    // 'snes' is auto-selected because it has an override ('lcd')
    expect(document.body.textContent).toContain('Super Nintendo')
    expect(host.textContent).toContain('Padrão')
    expect(mocks.getShaderParams).toHaveBeenCalledWith('system', undefined, 'snes')

    // O modal não tem mais o botão 'Usar o padrão' (pedido do dono do projeto)
    expect(
      [...document.body.querySelectorAll<HTMLButtonElement>('[role="dialog"] button')].some(
        (b) => b.textContent === 'Usar o padrão',
      ),
    ).toBe(false)

    // Volta ao padrão pelo cartão 'Padrão' da lista de shaders
    const defaultCard = [...host.querySelectorAll<HTMLElement>('.fui-Card')].find((c) =>
      c.textContent?.startsWith('Padrão'),
    )
    expect(defaultCard).toBeDefined()
    await act(async () => {
      defaultCard!.click()
    })
    await settle()
    expect(mocks.setShader).toHaveBeenCalledWith('', 'system', undefined, 'snes')
  })

  it('applies the picked shader to every platform checked in the Aplicar modal', async () => {
    mocks.getShaderInfo.mockResolvedValue({
      active: 'crt',
      available: ['plain', 'crt', 'lcd'],
      curated: [],
      gpu: true,
    })
    mocks.getShaderAssignments.mockResolvedValue({ atDefault: 'crt', systems: { snes: 'lcd' } })
    await mount('shaders')

    await openScopeDialog()
    await act(async () => scopeButton()!.click())
    await settle()
    const platformScopeItem = [
      ...document.body.querySelectorAll<HTMLElement>('[role="menuitemradio"]'),
    ].find((el) => el.textContent === 'Plataforma específica')!
    await act(async () => platformScopeItem.click())
    await settle()

    // Marca uma 2ª plataforma além do Super Nintendo
    const platformsBtn = [...document.body.querySelectorAll<HTMLButtonElement>('button')].find((b) =>
      b.getAttribute('aria-label')?.startsWith('Plataformas:'),
    )!
    expect(platformsBtn.disabled).toBe(false)
    await act(async () => platformsBtn.click())
    await settle()
    // abre o card em grade da Biblioteca, sem contagem
    const rowSel = '[role="dialog"][aria-label="Plataformas"] button[aria-pressed]'
    const items = [...document.body.querySelectorAll<HTMLButtonElement>(rowSel)]
    expect(items.length).toBeGreaterThan(1)
    const on = items.filter((el) => el.getAttribute('aria-pressed') === 'true')
    expect(on).toHaveLength(1)
    // a única marcada não desmarca (sempre fica pelo menos uma)
    await act(async () => on[0].click())
    await settle()
    expect(on[0].getAttribute('aria-pressed')).toBe('true')
    const other = items.find((el) => el.getAttribute('aria-pressed') === 'false')!
    await act(async () => other.click())
    await settle()
    const checked = [...document.body.querySelectorAll<HTMLElement>(rowSel)]
      .filter((el) => el.getAttribute('aria-pressed') === 'true')
    // o card continua aberto e as duas ficam marcadas
    expect(checked).toHaveLength(2)

    // Escolhe o CRT na lista: vale para as duas plataformas
    mocks.setShader.mockClear()
    const crtCard = [...host.querySelectorAll<HTMLElement>('.fui-Card')].find((c) =>
      c.textContent?.startsWith('CRT'),
    )!
    await act(async () => crtCard.click())
    await settle()
    expect(mocks.setShader).toHaveBeenCalledTimes(2)
    expect(mocks.setShader).toHaveBeenCalledWith('crt', 'system', undefined, 'snes')
  })

  it('opens and resets shader parameters for a platform scope', async () => {
    mocks.getShaderInfo.mockResolvedValue({
      active: 'curated:crt_guest',
      available: ['plain', 'crt', 'lcd'],
      curated: [{ id: 'curated:crt_guest', label: 'CRT Guest', desc: 'CRT', available: true }],
      gpu: true,
    })
    mocks.getShaderAssignments.mockResolvedValue({
      atDefault: 'plain',
      systems: { snes: 'curated:crt_guest' },
    })
    mocks.getShaderParams.mockResolvedValue([
      {
        name: 'scanline',
        label: 'Scanline',
        value: 0.6,
        default: 0.5,
        min: 0,
        max: 1,
        step: 0.1,
      },
    ])
    await mount('shaders')

    // Switch scope to platform (no modal do "Aplicar")
    await openScopeDialog()
    const scopeBtn = scopeButton()!
    await act(async () => scopeBtn.click())
    await settle()
    const platformScopeItem = [
      ...document.body.querySelectorAll<HTMLElement>('[role="menuitemradio"]'),
    ].find((el) => el.textContent === 'Plataforma específica')!
    await act(async () => platformScopeItem.click())
    await settle()
    const closeBtn = [...document.body.querySelectorAll<HTMLButtonElement>('button')].find(
      (b) => b.textContent === 'Fechar',
    )!
    await act(async () => closeBtn.click())
    await settle()

    // Open shader settings drawer from the active platform shader card
    const gearBtn = host.querySelector<HTMLButtonElement>(
      'button[aria-label="Configurações do shader"]',
    )
    expect(gearBtn).not.toBeNull()
    await act(async () => gearBtn!.click())
    await settle()

    expect(host.textContent).toContain('Scanline')
    const resetParamsBtn = [...host.querySelectorAll<HTMLButtonElement>('button')].find(
      (b) => b.textContent === 'Restaurar padrões',
    )
    expect(resetParamsBtn).toBeDefined()
    await act(async () => resetParamsBtn!.click())
    await settle()
    expect(mocks.resetShaderParams).toHaveBeenCalledWith('system', undefined, 'snes')
  })
})

import { createKeyborg, disposeKeyborg, type Keyborg } from 'keyborg'

export type NavDir = 'up' | 'down' | 'left' | 'right'

const FOCUSABLE =
  'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])'

/** Camadas que tomam o controle: enquanto uma está aberta, o foco não sai dela. */
const OVERLAY = '[role="menu"], .fui-PopoverSurface, .fui-DialogSurface, .fui-OverlayDrawer'

/** Área de conteúdo do `AppShell`, onde o foco entra quando ainda não há foco. */
export const NAV_CONTENT = '[data-nav-content]'

/** Avisa quem mostra as dicas de botão que o estado da navegação mudou. */
export const NAV_STATE_EVENT = 'reemu-nav-state'

/** Elementos que a navegação por controle deve pular (ex.: o campo de busca —
 *  focá-lo dispara `onFocus` → abre a busca / troca de rota). */
function navSkipped(el: HTMLElement): boolean {
  if (el.closest('[data-nav-skip]')) return true
  // Guardas de foco do Fluent (Tabster): invisíveis, o foco sumia ao parar nelas.
  if (el.hasAttribute('data-tabster-dummy')) return true
  // `<button tabindex="-1">` continua batendo em `button:not([disabled])`.
  const ti = el.getAttribute('tabindex')
  return ti === '-1'
}

/** O modo de navegação controla o cursor e a restauração de foco entre telas. */
export const NAV_FOCUS_ATTR = 'data-nav-focus'
let keyborg: Keyborg | undefined
let lastPointerAt: { x: number; y: number } | null = null

export function markNavFocus(source?: 'gamepad' | 'keyboard') {
  // O pulso do controle chega sem keydown. Avisar o Keyborg antes de focar
  // permite ao Tabster do Fluent desenhar o mesmo anel, inclusive nos portais.
  keyborg?.setVal(true)
  // A restauração de foco e os movimentos internos preservam a origem.
  if (source || !inNavMode()) document.documentElement.setAttribute(NAV_FOCUS_ATTR, source ?? 'keyboard')
  lastPointerAt = null
}

export function bindNavFocus() {
  const instance = createKeyborg(window)
  keyborg = instance
  if (inNavMode()) instance.setVal(true)
  const listeners = new AbortController()
  const options = { capture: true, passive: true, signal: listeners.signal }
  const leave = () => {
    if (!inNavMode()) return
    instance.setVal(false)
    document.documentElement.removeAttribute(NAV_FOCUS_ATTR)
    notifyNavState()
  }
  window.addEventListener('pointerdown', leave, options)
  window.addEventListener('mousedown', leave, options)
  window.addEventListener('touchstart', leave, options)
  window.addEventListener('wheel', leave, options)
  window.addEventListener('keydown', (e) => {
    // O próprio controle envia um Escape sintético para fechar menus.
    if (e.isTrusted && inNavMode()) markNavFocus('keyboard')
  }, options)
  // O sistema pode mandar um primeiro movimento sintético ao exibir a janela.
  window.addEventListener('pointermove', (e) => {
    if (lastPointerAt && (lastPointerAt.x !== e.clientX || lastPointerAt.y !== e.clientY)) leave()
    lastPointerAt = { x: e.clientX, y: e.clientY }
  }, options)

  return () => {
    listeners.abort()
    keyborg = undefined
    disposeKeyborg(instance)
  }
}

/** O foco está vindo do controle ou das setas? */
export function inNavMode(): boolean {
  return document.documentElement.hasAttribute(NAV_FOCUS_ATTR)
}

function notifyNavState() {
  window.dispatchEvent(new Event(NAV_STATE_EVENT))
}

function visibleElements(selector: string, scope: ParentNode = document): HTMLElement[] {
  return Array.from(scope.querySelectorAll<HTMLElement>(selector)).filter((el) => {
    const r = el.getBoundingClientRect()
    return r.width > 0 && r.height > 0 && getComputedStyle(el).visibility !== 'hidden'
  })
}

/** A camada aberta mais ao topo (menu, popover, dialog ou drawer), ou `null`. */
export function topmostOverlay(): HTMLElement | null {
  const open = visibleElements(OVERLAY)
  return open[open.length - 1] ?? null
}

/** A superfície modal mais ao topo (`.fui-DialogSurface` ou `.fui-OverlayDrawer`), para portais como o teclado na tela. */
export function topmostModalSurface(): HTMLElement | null {
  const open = visibleElements('.fui-DialogSurface, .fui-OverlayDrawer')
  return open[open.length - 1] ?? null
}

/**
 * Fecha a camada aberta mais ao topo (como Esc ou o B do controle).
 * Quando `ignorePauseDrawer` é `true`, ignora o próprio `PauseMenu`
 * (`[data-pause-drawer]`) para o fluxo `/play/` alternar o foco pelo backend,
 * mas continua fechando menus, popovers ou diálogos abertos por cima dele.
 */
export function closeTopmostOverlay(ignorePauseDrawer = false): boolean {
  const overlay = topmostOverlay()
  if (!overlay) return false
  if (ignorePauseDrawer && overlay.hasAttribute('data-pause-drawer')) return false

  if (!overlay.matches('[role="menu"], .fui-PopoverSurface')) {
    const closeBtn = Array.from(
      overlay.querySelectorAll<HTMLButtonElement>('button[data-overlay-close]:not([disabled])'),
    ).find((btn) => btn.closest(OVERLAY) === overlay)
    if (closeBtn) {
      closeBtn.click()
      return true
    }
  }

  const target =
    document.activeElement instanceof HTMLElement && overlay.contains(document.activeElement)
      ? document.activeElement
      : overlay
  target.dispatchEvent(
    new KeyboardEvent('keydown', {
      key: 'Escape',
      code: 'Escape',
      bubbles: true,
      cancelable: true,
    }),
  )
  return true
}

export interface BackNavigator {
  (delta: number): unknown
  (to: string, opts?: { replace?: boolean }): unknown
}

/** Volta para a tela anterior ou, sem histórico na sessão, para a tela inicial. */
export function navigateBack(navigate: BackNavigator) {
  const idx = (window.history.state as { idx?: number } | null)?.idx ?? 0
  if (idx > 0) navigate(-1)
  else navigate('/', { replace: true })
}

/** A camada aberta por cima de tudo, ou o documento. Os portais do Fluent entram
 *  na ordem em que abrem, então a última é a de cima. */
export function navScope(): ParentNode {
  return topmostOverlay() ?? document
}

/** O que o controle alcança dentro de `scope`. */
export function navCandidates(scope: ParentNode = navScope()): HTMLElement[] {
  // Nada de `offsetParent` aqui: no WebKitGTK ele volta `null` pra elementos
  // dentro de um container `position: fixed` (o overlay de pausa), o que
  // zerava a lista e a navegação do menu de pausa não funcionava.
  return Array.from(scope.querySelectorAll<HTMLElement>(FOCUSABLE)).filter((el) => {
    const r = el.getBoundingClientRect()
    return (
      r.width > 0 &&
      r.height > 0 &&
      !navSkipped(el) &&
      getComputedStyle(el).visibility !== 'hidden'
    )
  })
}

/** Move o foco do DOM geometricamente na direção dada (bom pra grades). */
/**
 * Onde um item está para a navegação. Num bloco de opção (`label.reemu-block`:
 * texto à esquerda, interruptor na ponta direita) vale a caixa do bloco, que é
 * o que se vê focado (o anel fica nele): medido pelo interruptor, um bloco da
 * linha de baixo parecia "à direita" e ganhava do vizinho do lado. O `label`
 * tem um controle só, então dois itens nunca dividem a mesma caixa.
 */
function navRect(el: HTMLElement): DOMRect {
  return (el.closest<HTMLElement>('label.reemu-block') ?? el).getBoundingClientRect()
}

export function moveFocus(dir: NavDir) {
  markNavFocus()
  const els = navCandidates()
  if (els.length === 0) return
  const cur = document.activeElement as HTMLElement | null
  if (!cur || !els.includes(cur)) {
    focusAndReveal(els.find((el) => el.closest(NAV_CONTENT)) ?? els[0])
    return
  }
  // Guarda o item de onde o foco sai, venha ele do controle, do mouse ou do
  // teclado: é para ele que a fileira volta (`rememberedIn`).
  rememberFocus(cur)
  const c = navRect(cur)
  const cx = c.left + c.width / 2
  const cy = c.top + c.height / 2
  const vertical = dir === 'up' || dir === 'down'
  const inRail = !!cur.closest('[data-nav-rail]')
  const pick = (list: HTMLElement[]) => {
    let best: HTMLElement | null = null
    let bestAligned = false
    let bestScore = Infinity
    for (const el of list) {
      if (el === cur) continue
      // Só se entra e sai da barra lateral na horizontal: no fim do conteúdo, descer
      // pararia no sino, lá embaixo na barra.
      if (vertical && !!el.closest('[data-nav-rail]') !== inRail) continue
      const r = navRect(el)
      const dx = r.left + r.width / 2 - cx
      const dy = r.top + r.height / 2 - cy
      const forward = dir === 'up' ? -dy : dir === 'down' ? dy : dir === 'left' ? -dx : dx
      if (forward <= 2) continue
      // Projete o retângulo na direção do movimento. Basta uma parte na
      // mesma fileira/coluna. Só encostar na borda ainda é uma diagonal.
      const aligned = vertical
        ? r.left < c.right && r.right > c.left
        : r.top < c.bottom && r.bottom > c.top
      if (bestAligned && !aligned) continue
      const cross = vertical ? Math.abs(dx) : Math.abs(dy)
      const score = forward + cross * 2.5
      if ((aligned && !bestAligned) || score < bestScore) {
        bestAligned = aligned
        bestScore = score
        best = el
      }
    }
    return best
  }
  // Um grupo (`data-nav-group`, ex.: o corpo rolável do menu de pausa) anda
  // primeiro por dentro: um item rolado para fora da vista fica longe demais
  // e perderia para um botão fixo do rodapé. Sem alvo no grupo, vale a tela.
  const group = cur.closest<HTMLElement>('[data-nav-group]')
  const inGroup = group ? pick(els.filter((el) => group.contains(el))) : null
  if (inGroup) {
    focusAndReveal(inGroup)
    return
  }
  // Lista linear no fim: volta ao começo (e vice-versa), XAG 112.
  const looped = loopTarget(cur, dir, els)
  if (looped) {
    focusAndReveal(looped)
    return
  }
  const best = pick(els)
  if (best) focusAndReveal(rememberedIn(best, cur, els) ?? best)
}

/**
 * Memória de foco por fileira: o último item focado em cada `data-nav-group`
 * (uma prateleira, uma grade, uma barra de filtros). Ao entrar de novo num
 * grupo vindo de fora, o foco volta a ele, como no Xbox: o XY do WinUI considera
 * "o elemento focado antes" e o teclado volta ao "último valor conhecido" de um
 * controle (Microsoft Learn, "Programmatic focus navigation" e "Keyboard
 * interactions"). Fora da tela (a página rolou), vale a geometria.
 */
const groupMemory = new WeakMap<HTMLElement, HTMLElement>()

function rememberFocus(el: HTMLElement) {
  const group = el.closest<HTMLElement>('[data-nav-group]')
  if (group) groupMemory.set(group, el)
}

function onScreen(el: HTMLElement): boolean {
  const r = el.getBoundingClientRect()
  return r.bottom > 0 && r.right > 0 && r.top < window.innerHeight && r.left < window.innerWidth
}

/** O item lembrado do grupo de `target`, se o foco está entrando nele agora. */
function rememberedIn(target: HTMLElement, cur: HTMLElement, els: HTMLElement[]) {
  const group = target.closest<HTMLElement>('[data-nav-group]')
  if (!group || group.contains(cur)) return null
  const saved = groupMemory.get(group)
  if (!saved || saved === target || !saved.isConnected || !els.includes(saved)) return null
  return onScreen(saved) ? saved : null
}

/** Preferência da volta ao início nas listas lineares (XAG 112 pede que dê para
 *  desligar). Ligada por padrão; `'off'` desliga. Interruptor em
 *  Configurações › Acessibilidade. */
export const NAV_LOOP_KEY = 'reemu.navLoop'

export function getNavLoop(): boolean {
  try {
    return localStorage.getItem(NAV_LOOP_KEY) !== 'off'
  } catch {
    return true
  }
}

export function setNavLoop(on: boolean) {
  try {
    if (on) localStorage.removeItem(NAV_LOOP_KEY)
    else localStorage.setItem(NAV_LOOP_KEY, 'off')
  } catch {
    // sem armazenamento, vale o padrão (ligado)
  }
}

const loopEnabled = getNavLoop

/** Listas lineares: menus, `listbox` e grupos com `data-nav-loop`
 *  (`vertical`, o padrão, ou `horizontal`). Grades não dão a volta (XAG 112). */
const LOOP = '[data-nav-loop], [role="menu"], [role="listbox"]'

/**
 * Na ponta de uma lista linear, o item da outra ponta. Só no eixo da lista
 * e só quando não há mais nada naquela direção dentro dela.
 */
function loopTarget(cur: HTMLElement, dir: NavDir, els: HTMLElement[]): HTMLElement | null {
  if (!loopEnabled()) return null
  const list = cur.closest<HTMLElement>(LOOP)
  if (!list) return null
  const axis = list.getAttribute('data-nav-loop') === 'horizontal' ? 'horizontal' : 'vertical'
  const along = axis === 'vertical' ? dir === 'up' || dir === 'down' : dir === 'left' || dir === 'right'
  if (!along) return null
  const items = els.filter((el) => el !== cur && list.contains(el))
  if (items.length === 0) return null
  const pos = (el: HTMLElement) => {
    const r = navRect(el)
    return axis === 'vertical' ? r.top + r.height / 2 : r.left + r.width / 2
  }
  const here = pos(cur)
  const forward = dir === 'down' || dir === 'right'
  // Ainda há item à frente: não é a ponta (o `pick` só não o achou pela regra
  // de distância). Não dá a volta.
  if (items.some((el) => (forward ? pos(el) - here : here - pos(el)) > 2)) return null
  return items.reduce((a, b) => (forward ? (pos(b) < pos(a) ? b : a) : pos(b) > pos(a) ? b : a))
}

/** LT/RT: pula cerca de uma tela, para o item mais próximo daquela altura. */
export function pageFocus(step: -1 | 1) {
  markNavFocus()
  const els = navCandidates()
  const cur = document.activeElement as HTMLElement | null
  if (!cur || !els.includes(cur)) {
    moveFocus(step < 0 ? 'up' : 'down')
    return
  }
  const c = navRect(cur)
  const cx = c.left + c.width / 2
  const targetY = c.top + c.height / 2 + step * window.innerHeight * 0.8
  let best: HTMLElement | null = null
  let bestScore = Infinity
  for (const el of els) {
    // o salto vale só para o conteúdo: a barra lateral fica fora da rolagem
    if (el === cur || !el.closest(NAV_CONTENT)) continue
    const r = navRect(el)
    const dy = (r.top + r.height / 2 - (c.top + c.height / 2)) * step
    if (dy <= 2) continue
    const score =
      Math.abs(r.top + r.height / 2 - targetY) + Math.abs(r.left + r.width / 2 - cx) * 0.25
    if (score < bestScore) {
      bestScore = score
      best = el
    }
  }
  if (best) focusAndReveal(best)
}

let beforeRail: HTMLElement | null = null

/** View: leva o foco à barra lateral; de lá, volta para onde estava. */
export function toggleRailFocus() {
  markNavFocus()
  const cur = document.activeElement as HTMLElement | null
  const rail = document.querySelector<HTMLElement>('[data-nav-rail]')
  if (!rail || navScope() !== document) return
  if (cur && rail.contains(cur)) {
    if (beforeRail?.isConnected) focusAndReveal(beforeRail)
    else moveFocus('right')
    return
  }
  beforeRail = cur
  const target =
    rail.querySelector<HTMLElement>('[aria-current="page"]') ?? navCandidates(rail)[0]
  if (target) focusFromNav(target)
}

/** Abas que LB/RB podem alternar na lista em foco ou na primeira lista visível. */
export function switchableTabs(scope: ParentNode = navScope()): HTMLElement[] {
  const lists = visibleElements('[role="tablist"]', scope)
    .filter((list) => !list.closest('.fui-Carousel, [aria-hidden="true"], [inert]'))
    .map((list) => ({
      list,
      tabs: visibleElements('[role="tab"]', list).filter(
        (tab) =>
          tab.closest('[role="tablist"]') === list &&
          !tab.matches('[disabled], [aria-disabled="true"], [aria-hidden="true"]'),
      ),
    }))
    .filter(({ tabs }) => tabs.length > 1)
  const focused = document.activeElement
  return (lists.find(({ list }) => list.contains(focused)) ?? lists[0])?.tabs ?? []
}

/** LB/RB: troca a aba selecionada da lista de abas da camada aberta. */
export function cycleTab(step: -1 | 1): boolean {
  const tabs = switchableTabs()
  if (tabs.length === 0) return false
  const cur = tabs.findIndex((t) => t.getAttribute('aria-selected') === 'true')
  const next = tabs[(cur + step + tabs.length) % tabs.length]
  markNavFocus()
  next.click()
  focusAndReveal(next)
  return true
}

/** Seletor e slider: com o controle, A entra no ajuste e B sai. Sem isso, as setas
 *  não sairiam mais do controle (Microsoft, "focus engagement"). */
export function isAdjustable(el: Element | null): el is HTMLSelectElement | HTMLInputElement {
  return (
    el instanceof HTMLSelectElement || (el instanceof HTMLInputElement && el.type === 'range')
  )
}

const ENGAGED_ATTR = 'data-nav-engaged'
const SLIDER_PRESSES = 50
let engaged: HTMLSelectElement | HTMLInputElement | null = null

export function engagedControl() {
  return engaged
}

export function disengage() {
  if (!engaged) return
  engaged.removeAttribute(ENGAGED_ATTR)
  engaged.removeEventListener('blur', disengage)
  engaged = null
  notifyNavState()
}

export function engage(el: HTMLSelectElement | HTMLInputElement) {
  disengage()
  engaged = el
  el.setAttribute(ENGAGED_ATTR, '')
  el.addEventListener('blur', disengage)
  notifyNavState()
}

/** Muda o valor do controle em ajuste, como o usuário faria. */
export function adjustEngaged(step: -1 | 1) {
  const el = engaged
  if (!el) return
  if (el instanceof HTMLSelectElement) {
    const next = el.selectedIndex + step
    if (next < 0 || next >= el.options.length) return
    el.selectedIndex = next
    el.dispatchEvent(new Event('change', { bubbles: true }))
    return
  }
  const before = el.value
  // Cerca de 50 toques de ponta a ponta, mesmo em slider de passo fino.
  const unit = Number(el.step) || 1
  const count = Math.max(1, Math.ceil((Number(el.max) - Number(el.min)) / unit / SLIDER_PRESSES))
  if (step > 0) el.stepUp(count)
  else el.stepDown(count)
  if (el.value !== before) el.dispatchEvent(new Event('input', { bubbles: true }))
}

/** Foca `el` como se viesse do controle/teclado (com o anel de foco). */
export function focusFromNav(el: HTMLElement) {
  markNavFocus()
  focusAndReveal(el)
}

/**
 * Foca sem a rolagem automática do navegador e rola só a página: o
 * `.focus()`/`scrollIntoView` padrão rola TODOS os ancestrais, inclusive
 * caixas com `overflow: hidden` — no carrossel da Início (Fluent `Carousel`)
 * isso deslocava o slide pro lado e a página pra cima, e o destaque ficava
 * cortado pela metade embaixo da topbar (print do usuário, controle). Dentro
 * do carrossel quem aparece na tela é o carrossel inteiro; nas prateleiras
 * o card centraliza na horizontal (faixa rolável estilo Xbox).
 */
function focusAndReveal(el: HTMLElement) {
  el.focus({ preventScroll: true })
  rememberFocus(el)
  const carousel = el.closest<HTMLElement>('.fui-Carousel')
  // O foco de um card selecionável ou de um `<label>` fica num `input` por dentro:
  // revelar só ele deixava o resto do card cortado.
  const target = carousel ?? el.closest<HTMLElement>('.fui-Card, label') ?? el
  target.scrollIntoView({
    block: 'nearest',
    inline: carousel ? 'nearest' : 'center',
    behavior: 'smooth',
  })
}

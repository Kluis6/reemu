// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  adjustEngaged,
  closeTopmostOverlay,
  cycleTab,
  disengage,
  engage,
  engagedControl,
  isAdjustable,
  moveFocus,
  NAV_LOOP_KEY,
  navCandidates,
  navigateBack,
  navScope,
  switchableTabs,
  topmostModalSurface,
  topmostOverlay,
} from './focusNav'

/** jsdom não faz layout: cada elemento recebe uma caixa em `data-box`
 *  (x,y e, opcional, largura,altura; sem elas, 10×10). */
function withBoxes() {
  vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
    const [x, y, w = 10, h = 10] = (this.getAttribute('data-box') ?? '0,0').split(',').map(Number)
    return { left: x, top: y, right: x + w, bottom: y + h, width: w, height: h, x, y, toJSON() {} }
  })
  Element.prototype.scrollIntoView = () => {}
}

beforeEach(withBoxes)
afterEach(() => {
  disengage()
  vi.restoreAllMocks()
  document.body.innerHTML = ''
})

describe('projeção do direcional', () => {
  it.each([
    ['down', '0,0,120,32', '120,40,10,10', '100,160,160,30'],
    ['up', '0,160,120,32', '120,140,10,10', '100,0,160,30'],
    ['right', '0,0,32,120', '40,120,10,10', '160,100,30,160'],
    ['left', '160,0,32,120', '140,120,10,10', '0,100,30,160'],
  ] as const)('%s prefere o alinhado mesmo com o centro mais longe', (dir, current, diagonal, aligned) => {
    document.body.innerHTML = `
      <button id="origem" data-box="${current}"></button>
      <button id="diagonal" data-box="${diagonal}"></button>
      <button id="alinhado" data-box="${aligned}"></button>`
    document.getElementById('origem')!.focus()
    moveFocus(dir)
    expect(document.activeElement?.id).toBe('alinhado')
  })

  it('desempata pela distância e só usa a diagonal quando termina a coluna', () => {
    document.body.innerHTML = `
      <button id="origem" data-box="0,0"></button>
      <button id="longe" data-box="0,90"></button>
      <button id="perto" data-box="0,40"></button>
      <button id="diagonal" data-box="50,120"></button>`
    document.getElementById('origem')!.focus()
    for (const id of ['perto', 'longe', 'diagonal']) {
      moveFocus('down')
      expect(document.activeElement?.id).toBe(id)
    }
  })
})

describe('camada aberta', () => {
  it('o foco não sai do modal para os itens atrás dele', () => {
    document.body.innerHTML = `
      <button id="fora" data-box="0,100">fora</button>
      <div class="fui-DialogSurface" data-box="0,0">
        <button id="dentro" data-box="0,0">dentro</button>
      </div>`
    document.getElementById('dentro')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('dentro')
    expect(navCandidates().map((e) => e.id)).toEqual(['dentro'])
  })

  it('a última camada aberta é a de cima', () => {
    document.body.innerHTML = `
      <div class="fui-OverlayDrawer" id="drawer" data-box="0,0"><button data-box="0,0"></button></div>
      <div role="menu" id="menu" data-box="0,0"><button data-box="0,0"></button></div>`
    expect((navScope() as HTMLElement).id).toBe('menu')
  })

  it('sem camada, vale a tela toda', () => {
    document.body.innerHTML = '<button data-box="0,0"></button>'
    expect(navScope()).toBe(document)
  })
})

describe('grupo de navegação', () => {
  it('anda por dentro do grupo antes de sair dele, mesmo com o rodapé mais perto', () => {
    document.body.innerHTML = `
      <div data-nav-group>
        <button id="a" data-box="0,0">a</button>
        <button id="b" data-box="80,900">b</button>
      </div>
      <button id="rodape" data-box="0,400">rodape</button>`
    document.getElementById('a')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('b')
    // sem mais nada no grupo, a navegação sai para a tela
    moveFocus('up')
    expect(document.activeElement?.id).toBe('a')
    document.getElementById('b')!.focus()
    moveFocus('up')
    expect(document.activeElement?.id).toBe('a')
  })

  it('sem grupo nada muda: o mais perto ganha', () => {
    document.body.innerHTML = `
      <button id="a" data-box="0,0">a</button>
      <button id="b" data-box="80,900">b</button>
      <button id="rodape" data-box="0,400">rodape</button>`
    document.getElementById('a')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('rodape')
  })

  it('bloco de opção conta pela caixa dele, não pelo interruptor da ponta', () => {
    // medidas do passo de Acessibilidade do onboarding em 1280×720: pelo
    // interruptor, o bloco de baixo ganhava do vizinho da direita (514 × 527)
    document.body.innerHTML = `
      <button id="tamanho" data-box="76,230,365,82">tamanho</button>
      <label class="reemu-block" data-box="453,230,365,82">
        <input id="contraste" type="checkbox" role="switch" data-box="763,262,40,20" />
      </label>
      <label class="reemu-block" data-box="76,368,365,100">
        <input id="volta" type="checkbox" role="switch" data-box="385,408,40,20" />
      </label>`
    document.getElementById('tamanho')!.focus()
    moveFocus('right')
    expect(document.activeElement?.id).toBe('contraste')
    document.getElementById('tamanho')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('volta')
  })

  it('o fim do grupo cai no botão de fora', () => {
    document.body.innerHTML = `
      <div data-nav-group><button id="a" data-box="0,0">a</button></div>
      <button id="rodape" data-box="0,400">rodape</button>`
    document.getElementById('a')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('rodape')
  })
})

describe('ajuste com o controle', () => {
  it('seletor muda de opção e avisa, sem passar do fim', () => {
    document.body.innerHTML = '<select id="s"><option>a</option><option>b</option></select>'
    const s = document.getElementById('s') as HTMLSelectElement
    const changed = vi.fn()
    s.addEventListener('change', changed)
    expect(isAdjustable(s)).toBe(true)
    engage(s)
    adjustEngaged(1)
    adjustEngaged(1)
    expect(s.value).toBe('b')
    expect(changed).toHaveBeenCalledTimes(1)
  })

  it('perder o foco encerra o ajuste', () => {
    document.body.innerHTML = '<select id="s"><option>a</option></select>'
    const s = document.getElementById('s') as HTMLSelectElement
    s.focus()
    engage(s)
    s.blur()
    expect(engagedControl()).toBeNull()
    expect(s.hasAttribute('data-nav-engaged')).toBe(false)
  })
})

describe('guardas de foco do Fluent', () => {
  it('no fim da lista o foco fica no último item, sem cair na guarda invisível', () => {
    document.body.innerHTML = `
      <div class="fui-DialogSurface" data-box="0,0">
        <button id="ultimo" data-box="0,100">último</button>
        <i tabindex="0" data-tabster-dummy="" data-box="0,110"></i>
      </div>`
    document.getElementById('ultimo')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('ultimo')
  })
})

describe('rolagem do foco', () => {
  it('revela o card inteiro quando o foco está no input dele', () => {
    document.body.innerHTML = `
      <button id="a" data-box="0,0">a</button>
      <div class="fui-Card" id="card"><input id="b" data-box="0,100" /></div>`
    const revealed: string[] = []
    Element.prototype.scrollIntoView = function (this: Element) {
      revealed.push(this.id)
    }
    document.getElementById('a')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('b')
    expect(revealed).toEqual(['card'])
  })
})

describe('barra lateral', () => {
  it('descer no fim do conteúdo não salta para a barra', () => {
    document.body.innerHTML = `
      <nav data-nav-rail><button id="sino" data-box="0,500"></button></nav>
      <div data-nav-content><button id="card" data-box="100,100"></button></div>`
    document.getElementById('card')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('card')
    moveFocus('left')
    expect(document.activeElement?.id).toBe('sino')
  })
})

describe('LB/RB', () => {
  it('troca de aba, dá a volta e pula a desativada', () => {
    document.body.innerHTML = `
      <div role="tablist">
        <button role="tab" id="a" aria-selected="false" data-box="0,0"></button>
        <button role="tab" id="b" aria-selected="false" aria-disabled="true" data-box="0,0"></button>
        <button role="tab" id="c" aria-selected="true" data-box="0,0"></button>
      </div>`
    const clicked: string[] = []
    document.body.addEventListener('click', (e) => clicked.push((e.target as HTMLElement).id))
    expect(cycleTab(1)).toBe(true)
    expect(clicked).toEqual(['a'])
    expect(document.activeElement?.id).toBe('a')
  })

  it('sem abas, não faz nada', () => {
    document.body.innerHTML = '<button data-box="0,0"></button>'
    expect(cycleTab(1)).toBe(false)
  })

  it('ignora abas do carrossel, abas ocultas e listas com só uma opção habilitada', () => {
    document.body.innerHTML = `
      <div class="fui-Carousel">
        <div role="tablist"><button role="tab"></button><button role="tab"></button></div>
      </div>
      <div aria-hidden="true">
        <div role="tablist"><button role="tab"></button><button role="tab"></button></div>
      </div>
      <div role="tablist"><button role="tab"></button><button role="tab" disabled></button></div>`
    expect(switchableTabs()).toEqual([])
    expect(cycleTab(1)).toBe(false)
  })
})

describe('fechamento de camadas e retorno de rota', () => {
  it('topmostModalSurface retorna a superfície modal do topo e ignora menus leves', () => {
    document.body.innerHTML = `
      <div class="fui-OverlayDrawer" id="drawer" data-box="0,0"></div>
      <div class="fui-DialogSurface" id="dialog" data-box="0,0"></div>
      <div role="menu" id="menu" data-box="0,0"></div>`
    expect(topmostOverlay()?.id).toBe('menu')
    expect(topmostModalSurface()?.id).toBe('dialog')
  })

  it('closeTopmostOverlay clica o botão de fechar da camada do topo sem fechar a de baixo', () => {
    document.body.innerHTML = `
      <div class="fui-OverlayDrawer" id="drawer" data-box="0,0">
        <button id="fechar-drawer" data-overlay-close="" data-box="0,0"></button>
      </div>
      <div class="fui-DialogSurface" id="dialog" data-box="0,0">
        <button id="fechar-dialog" data-overlay-close="" data-box="0,0"></button>
      </div>`
    const clicked: string[] = []
    document.body.addEventListener('click', (e) => clicked.push((e.target as HTMLElement).id))
    expect(closeTopmostOverlay()).toBe(true)
    expect(clicked).toEqual(['fechar-dialog'])
  })

  it('closeTopmostOverlay(true) ignora o drawer de pausa, mas fecha diálogo aberto por cima dele', () => {
    document.body.innerHTML = `
      <div class="fui-OverlayDrawer" id="pausa" data-pause-drawer="" data-box="0,0">
        <button id="fechar-pausa" data-overlay-close="" data-box="0,0"></button>
      </div>`
    expect(closeTopmostOverlay(true)).toBe(false)

    const dlg = document.createElement('div')
    dlg.className = 'fui-DialogSurface'
    dlg.setAttribute('data-box', '0,0')
    dlg.innerHTML = '<button id="fechar-modal" data-overlay-close="" data-box="0,0"></button>'
    document.body.appendChild(dlg)

    const clicked: string[] = []
    document.body.addEventListener('click', (e) => clicked.push((e.target as HTMLElement).id))
    expect(closeTopmostOverlay(true)).toBe(true)
    expect(clicked).toEqual(['fechar-modal'])
  })

  it('navigateBack volta no histórico quando idx > 0 e vai para a tela inicial quando idx === 0', () => {
    const nav = vi.fn()
    window.history.replaceState({ idx: 2 }, '')
    navigateBack(nav)
    expect(nav).toHaveBeenCalledWith(-1)

    nav.mockClear()
    window.history.replaceState({ idx: 0 }, '')
    navigateBack(nav)
    expect(nav).toHaveBeenCalledWith('/', { replace: true })
  })
})

describe('memória de foco por fileira', () => {
  // Duas prateleiras: a de cima com o card a5 à direita, a de baixo só com b1.
  const shelves = (a5x: number) => `
    <div data-nav-group>
      <button id="a1" data-box="0,0">a1</button>
      <button id="a5" data-box="${a5x},0">a5</button>
    </div>
    <div data-nav-group>
      <button id="b1" data-box="0,100">b1</button>
    </div>`

  it('ao voltar para a prateleira, o foco cai no card de onde saiu', () => {
    document.body.innerHTML = shelves(400)
    document.getElementById('a1')!.focus()
    moveFocus('right')
    expect(document.activeElement?.id).toBe('a5')
    moveFocus('down')
    expect(document.activeElement?.id).toBe('b1')
    // pela geometria seria o a1 (mesma coluna do b1)
    moveFocus('up')
    expect(document.activeElement?.id).toBe('a5')
  })

  it('lembra também o card focado pelo mouse ou pelo teclado', () => {
    document.body.innerHTML = shelves(400)
    // focado direto (clique ou Tab), sem passar pelo controle
    document.getElementById('a5')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('b1')
    moveFocus('up')
    expect(document.activeElement?.id).toBe('a5')
  })

  it('card lembrado fora da tela não conta: vale a geometria', () => {
    document.body.innerHTML = shelves(5000)
    document.getElementById('a1')!.focus()
    moveFocus('right')
    expect(document.activeElement?.id).toBe('a5')
    moveFocus('down')
    moveFocus('up')
    expect(document.activeElement?.id).toBe('a1')
  })
})

describe('volta ao início nas listas lineares (XAG 112)', () => {
  const menu = `
    <div role="menu">
      <button id="m1" data-box="0,0">m1</button>
      <button id="m2" data-box="0,40">m2</button>
      <button id="m3" data-box="0,80">m3</button>
    </div>`

  afterEach(() => localStorage.removeItem(NAV_LOOP_KEY))

  it('no fim do menu, descer volta ao primeiro; no começo, subir vai ao último', () => {
    document.body.innerHTML = menu
    document.getElementById('m3')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('m1')
    moveFocus('up')
    expect(document.activeElement?.id).toBe('m3')
  })

  it('não dá a volta no eixo que não é o da lista', () => {
    document.body.innerHTML = menu
    document.getElementById('m3')!.focus()
    moveFocus('right')
    expect(document.activeElement?.id).toBe('m3')
  })

  it('com a preferência desligada, para na ponta', () => {
    localStorage.setItem(NAV_LOOP_KEY, 'off')
    document.body.innerHTML = menu
    document.getElementById('m3')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('m3')
  })

  it('lista horizontal marcada com data-nav-loop dá a volta na horizontal', () => {
    document.body.innerHTML = `
      <div data-nav-loop="horizontal">
        <button id="h1" data-box="0,0">h1</button>
        <button id="h2" data-box="40,0">h2</button>
      </div>`
    document.getElementById('h2')!.focus()
    moveFocus('right')
    expect(document.activeElement?.id).toBe('h1')
  })

  it('grade não dá a volta', () => {
    document.body.innerHTML = `
      <div data-nav-group>
        <button id="g1" data-box="0,0">g1</button>
        <button id="g2" data-box="40,0">g2</button>
        <button id="g3" data-box="0,40">g3</button>
        <button id="g4" data-box="40,40">g4</button>
      </div>`
    document.getElementById('g4')!.focus()
    moveFocus('down')
    expect(document.activeElement?.id).toBe('g4')
  })
})

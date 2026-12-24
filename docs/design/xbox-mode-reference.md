# Referência de design — "Modo Xbox" (Windows 11 / Xbox full-screen)

O frontend do ReEmu (`packages/app-desktop`) segue a linguagem visual do **modo
Xbox** do app Xbox no Windows 11 e do dashboard do Xbox Series X. Os
screenshots de referência ficam em [`screenshots/`](screenshots/) (coloque os
`.png` lá — não são versionados por serem capturas de tela de terceiros; este
documento descreve o que cada padrão deve ser).

> **Marca:** usamos só o *layout* e as *interações*. Nada de logos, ícones ou
> tipografia da Microsoft/Xbox. O verde (`--xb-accent`) é usado com parcimônia.
>
> **Base de design:** a linguagem visual concreta (tokens, tipografia,
> elevação, Griffel) vem do **Fluent 2** — ver
> [`fluent2.md`](fluent2.md) e <https://fluent2.microsoft.design/>. Os estilos
> ficam em `packages/app-desktop/src/styles/xbox.ts` (Griffel `makeStyles` +
> `tokens`); o antigo `xbox.css` foi removido.

## Estrutura de telas (rotas)

- `/` → **Início** (`screens/Home`): hero + faixas curadas ("Continuar
  jogando", "Adicionados recentemente", …). É a home tipo modo Xbox — **não**
  é a biblioteca. Novas seções entram aqui.
- `/library` → **Meus jogos** (`screens/Library`): biblioteca completa, grade
  vertical por sistema, busca (Y), adicionar/remover ROMs e remover uma
  biblioteca inteira (`list_rom_sources`/`remove_rom_source`/`clear_library`).
- Telas secundárias e hubs (`Minha Rede`, `Conquistas`, `Radar de Criadores`,
  etc.) seguem o template canônico em [`console-hub-ux.md`](console-hub-ux.md)
  e `packages/app-desktop/src/styles/consoleHub.ts`.

---

## Escala (proporções do Xbox)

Fonte: capturas do app Xbox do Windows em 1366×768 (Início, Game Pass e menu
do perfil, 2026-10-02), mais as regras de Microsoft, [Designing for Xbox and TV](https://learn.microsoft.com/windows/apps/design/devices/designing-for-tv)
que continuam valendo (alvo ≥ 32 epx, 6 cards por fileira).

- A interface é desenhada em pixels efetivos (epx) numa tela lógica de
  **1280×720** (`BASE_W` × `BASE_H` em `lib/uiScale.ts`) e escala por igual
  com o zoom nativo do webview:
  `zoom = max(1, min(largura / 1280, altura / 720))` → zoom 1,5 em 1080p, 3
  em 4K; janela menor que a base não encolhe, reorganiza. Telas mais largas
  (21:9) ou mais altas (16:10, 4:3) só ganham espaço na outra dimensão.
  **Nada de `vw`/`clamp()` pra tamanho de componente.**
- De 2026-10-02 a 2026-10-30 a base era **1366×768**, a resolução das
  primeiras capturas abaixo; as capturas em 4K de 2026-10-30 mostraram que o
  app Xbox bate com 1280×720, com diferença de até 3%
  (`docs/ai-context/18-experiencia-console-tv.md`).
- Até 2026-10-01 a referência era 960×540 (console, 1080p a 200%): em
  1366×768 tudo saía 1,42× maior que no app Xbox.
- Métricas em `styles/metrics.ts`, medidas nas capturas:
  - rail de 68 epx; item ativo 50×46 (cantos de 6), itens a cada 56; ícones
    de 24; avatar de 32 centrado em y = 31;
  - topbar: controles de 32 a partir de y = 32; "voltar" 17 epx depois da
    rail; busca de 500 centralizada; à direita termina a 36 da borda;
  - conteúdo com 47 epx de margem dos dois lados (área de 1204 epx a
    1366×768; na base atual de 1280×720 a área é de 1118 epx);
  - cards de 184 com 20 entre eles (6 por fileira a 1366×768). O `CARD_W`
    ainda sai da conta com 1366: na base de 1280×720 cabem 5 cards de
    ~208 epx por fileira (ver `docs/design/levantamento-2026-12.md`);
  - título de seção 24 semibold, 20 até os cards;
  - texto do corpo 14 (padrão do Fluent), o menor 12.
- Preferência do usuário (Aparência › Tamanho da interface) multiplica o
  zoom: Compacto 80%, Padrão 100%, Grande 115%, Maior 130%.
- Configurações seguem o Xbox: categorias numa lista vertical à esquerda.

## 1. Estrutura da tela

```
┌────┬──────────────────────────────────────────────────────────┐
│    │  ‹   [ 🔎  Pesquisar jogos…                    ]   ⏻  02:47 │  topbar
│ ▎🏠 ├──────────────────────────────────────────────────────────┤
│  📚 │                                                          │
│  ☁ │   ╔══════════════════ HERO ══════════════════╗            │
│  🎮 │   ║  imagem grande, 16:6, cantos 16px         ║           │
│  ⚙ │   ║  título + subtítulo embaixo-esquerda      ║           │
│    │   ╚══════════════════════════════════════════╝  • • • ○   │
│ ── │                                                          │
│  🔔 │   Continuar jogando  ›                                    │  shelf
│  ⏻ │   ┌──┐ ┌──┐ ┌──┐ ┌──┐ ┌──┐  ›                              │
│    │   └──┘ └──┘ └──┘ └──┘ └──┘                                 │
│    │                                                          │
│    │   SNES  ›                                                 │
│    │   subtítulo em cinza                                      │
│    │   ┌──┐ ┌──┐ ┌──┐ …                                        │
└────┴──────────────────────────────────────────────────────────┘
```

- **Rail** (`.xb-rail`, 68 epx, itens de 50×46): só ícones. Ativo = **barra vertical fina**
  (3 px) na borda esquerda do ícone + ícone branco; inativo = ícone cinza.
  Divisória (`border-top`) separando a navegação principal dos utilitários
  (notificações, sair). Ícone de marca (círculo "R") no topo.
- **Topbar** (controles de 32 epx a partir de y = 32): chevron *voltar*,
  campo de busca centralizado (500 epx), à direita utilitários + relógio
  `tabular-nums`.
- **Conteúdo**: rolagem vertical só aqui. Padding de 47 epx dos dois lados,
  e embaixo a folga da barra de dicas.

## 2. Cores e tokens

| token | valor | uso |
|---|---|---|
| `--xb-bg` | `#0b0b0d` | fundo |
| `--xb-bg-elev` | `#17171b` | hover / superfícies |
| `--xb-bg-elev-2` | `#1f1f24` | placeholder de arte |
| `--xb-stroke` | `#2c2c33` | bordas 1 px |
| `--xb-text` | `#f3f3f4` | texto primário |
| `--xb-text-2` | `#a9a9b2` | texto secundário / ícones inativos |
| `--xb-accent` | `#6cc04a` | só realces pontuais |
| `--xb-focus` | `#ffffff` | anel de foco |

Fundo com **gradiente vertical** sutil no topo (`#121218 → #0b0b0d`) + um glow
radial fraco no canto sup-esquerdo. **Nada de `backdrop-filter`** nem
`radial-gradient` multicamada em elemento `position: fixed` (quebra o
WebKitGTC — ver `main.rs`).

## 3. Componentes

### Hero (`.xb-hero`)
Card grande, `aspect-ratio: 16/6` (ou altura fixa ~260 px), raio 16 px, imagem
`object-fit: cover`. Overlay `linear-gradient(90deg, rgba(0,0,0,.75), transparent 60%)`
pra legibilidade. Título (`clamp(20px, 2.4vw, 30px)`, peso 700) + subtítulo
cinza embaixo-esquerda. Se houver mais de um, **dots** centralizados abaixo.
No ReEmu o hero mostra o **último jogo jogado** ("Continuar") ou uma capa de
boas-vindas quando a biblioteca está vazia.

### Cabeçalho de seção (`.xb-section`)
`<h2>` + chevron `›` (o conjunto é clicável se a seção tiver uma tela própria) +
uma linha de **subtítulo em cinza** logo abaixo. Margem-topo ~28 px.

### Prateleira horizontal (`.xb-shelf`)
`display: flex; overflow-x: auto; scroll-snap-type: x`. Cartões com
`scroll-snap-align: start`. Um **chevron `›`** flutuante na borda direita
(gradiente de fade) que rola +1 página no clique. Sem barra de rolagem visível.
Cai pra **grade** (`.xb-grid`) quando a intenção é "ver tudo" (rota da seção).

### Cartão de jogo (`.xb-card`)
- Arte **retrato 3:4**, raio 12 px, `object-fit: cover`. Sem capa → iniciais
  grandes sobre `--xb-bg-elev-2`.
- Badge do sistema/plataforma: pílula pequena no canto inf-esq da arte
  (`rgba(0,0,0,.6)`).
- Abaixo: título (branco, 2 linhas máx) + subtítulo/estado em cinza
  (ex.: "Instalado", nome do core).
- Hover: `translateY(-3px)` na arte.

### Chips de filtro (`.xb-chip`)
Pílula (`--xb-stroke` 1 px, fundo `rgba(255,255,255,.04)`), texto + `▾`.
Linha de chips + contagem à direita (`N jogos`) + botão `+` (adicionar ROMs).

### Anel de foco
`outline: 3px solid #fff; outline-offset: 2px; border-radius: herda`. Tem que
aparecer forte em navegação por teclado/controle (`:focus-visible`).

### Barra de dicas de botão (`.xb-hints`)
Pílula flutuante no canto inf-direito: glifos A/B/X/Y coloridos (verde/vermelho/
azul/amarelo) + rótulo. `pointer-events: none`.

## 4. Estado vazio

Ícone/ilustração simples centralizada + título + 1 linha + um botão primário
("Adicionar ROMs…"). Nada de formulário grande jogado na cara.

## 5. Interação por controle

Toda a navegação funciona com d-pad/analógico + A (selecionar) + B (voltar) —
ver `hooks/useMenuNav.ts`. O foco é **sempre visível**. As prateleiras rolam
junto quando o foco chega na borda.

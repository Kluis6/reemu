import {
  Button,
  Carousel,
  CarouselCard,
  CarouselNav,
  CarouselNavButton,
  CarouselNavContainer,
  CarouselSlider,
  CarouselViewport,
  makeStyles,
  mergeClasses,
  tokens,
  useCarouselContext_unstable as useCarouselContext,
} from '@fluentui/react-components'
import { useEffect, useId, useState } from 'react'
import symbol from '../assets/alvanista-symbol.svg'
import { initials } from '../lib/initials'
import { platformLabel } from '../lib/platform'
import type {
  AlvanistaCard,
  AlvanistaHomeItem,
  AlvanistaStatus,
  PartyDto,
  RomEntry,
} from '../lib/tauri'
import { useTranslation } from 'react-i18next'
import { pickText } from '../screens/profile/profileData'
import { AchievementSeal } from './AchievementSeal'

const ADVANCE_MS = 7000
const MAX_NEWS_SLIDES = 2
const PLAYING_NOW_STALE_AFTER = 30 * 60

function cardComputedAt(card: AlvanistaCard): number | null {
  if (!card.computed_at) return null
  const ms = Date.parse(card.computed_at)
  return Number.isFinite(ms) && ms > 0 ? Math.floor(ms / 1000) : null
}

const useStyles = makeStyles({
  wrap: {
    position: 'relative',
    width: '100%',
    minWidth: 0,
    // Altura dos destaques do app Xbox ("Em destaque", 324 epx) menos um
    // pouco: o destaque e a 1ª fileira de jogos aparecem juntos na tela de
    // referência (768 epx).
    height: '288px',
    // janela baixa: os jogos continuam aparecendo sem rolar
    '@media (max-height: 700px)': { height: '220px' },
    borderRadius: tokens.borderRadiusLarge,
    '--reemuFocusRadius': tokens.borderRadiusLarge,
    backgroundImage: 'linear-gradient(135deg, #1a1a1f 0%, #101014 100%)',
    // viewport/slider/card do `Carousel` ocupam a altura toda. O recorte
    // (cantos e o que passa da borda) fica no viewport, não na raiz: o
    // brilho do foco (`::before` da raiz, index.css) vai por fora dela.
    '& .fui-CarouselViewport, & .fui-CarouselSlider': { height: '100%' },
    '& .fui-CarouselViewport': {
      overflow: 'hidden',
      borderRadius: 'inherit',
    },
  },
  card: { height: '100%' },
  // Slide da partida: o texto e o botão de ação ficam por cima do botão do
  // slide, como irmãos dele (botão dentro de botão não vale).
  partyCard: { position: 'relative' },
  slide: {
    position: 'relative',
    display: 'block',
    width: '100%',
    height: '100%',
    border: 'none',
    padding: 0,
    textAlign: 'left',
    color: 'inherit',
    cursor: 'pointer',
    backgroundColor: 'transparent',
  },
  img: {
    position: 'absolute',
    inset: 0,
    width: '100%',
    height: '100%',
    objectFit: 'cover',
  },
  alvaBackdrop: {
    position: 'absolute',
    inset: 0,
    backgroundImage:
      'radial-gradient(circle at 82% 42%, rgba(99, 102, 241, 0.28) 0%, transparent 55%), linear-gradient(135deg, #171826 0%, #0e0f17 100%)',
  },
  alvaMark: {
    position: 'absolute',
    right: '68px',
    top: '50%',
    transform: 'translateY(-50%)',
    width: '88px',
    height: '88px',
    opacity: 0.26,
    pointerEvents: 'none',
  },
  badgeArt: {
    position: 'absolute',
    right: '68px',
    top: '50%',
    transform: 'translateY(-50%)',
    width: '100px',
    '--badge-ring-width': '5px',
    '--badge-ring-gap': '2px',
    zIndex: 1,
    pointerEvents: 'none',
  },
  fallback: {
    position: 'absolute',
    inset: 0,
    display: 'grid',
    placeItems: 'center',
    fontSize: '72px',
    fontWeight: tokens.fontWeightBold,
    color: 'rgba(255,255,255,0.12)',
  },
  scrim: {
    position: 'absolute',
    inset: 0,
    backgroundImage:
      'linear-gradient(90deg, rgba(0,0,0,0.82) 0%, rgba(0,0,0,0.2) 55%, transparent 78%), linear-gradient(0deg, rgba(0,0,0,0.6), transparent 42%)',
  },
  body: {
    position: 'absolute',
    left: '24px',
    bottom: '24px',
    maxWidth: '62%',
    zIndex: 1,
    // kicker / título / sistema são <span> (dentro de <button>) — em coluna,
    // senão saíam colados na mesma linha ("ContinuarJogo 2Super Nintendo").
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'flex-start',
    textAlign: 'left',
    // Sempre sobre a arte + véu escuro (`scrim`), em qualquer tema — texto
    // claro fixo. Herdando a cor do tema, nos temas claros o título saía
    // quase preto sobre o escuro.
    color: '#ffffff',
  },
  // fluent2.microsoft.design/typography: "use sentence case, nunca all
  // caps" — tracking largo (0.08em) era calibrado pra maiúsculas, reduzido
  // junto (senão "Continuar"/"Destaque" minúsculo ficava esparramado).
  kicker: {
    fontSize: tokens.fontSizeBase200,
    fontWeight: tokens.fontWeightRegular,
    letterSpacing: '0.02em',
    // Mesma cor do nome do jogo (o branco do `body`, sobre o véu escuro da
    // arte), em qualquer tema — pedido do usuário; antes era a cor de marca.
    color: 'inherit',
  },
  title: {
    // "Title" da rampa tipográfica do Windows (28 epx).
    fontSize: '28px',
    fontFamily: 'var(--reemuFontDisplay)',
    fontWeight: tokens.fontWeightRegular,
    lineHeight: 1.12,
    margin: '4px 0 2px',
    // no máximo 2 linhas (com "…"): nome muito comprido subia até a seta da
    // esquerda, que fica no meio da altura
    display: '-webkit-box',
    WebkitBoxOrient: 'vertical',
    WebkitLineClamp: 2,
    overflow: 'hidden',
  },
  // O texto da partida no mesmo lugar do texto dos jogos (abaixo das setas).
  // O clique no texto atravessa para o botão do slide; só a ação recebe o seu.
  partyText: { pointerEvents: 'none' },
  // Horário e "Jogar com" na mesma linha: o bloco não sobe para a seta.
  partyRow: {
    display: 'flex',
    alignItems: 'center',
    columnGap: tokens.spacingHorizontalM,
    maxWidth: '100%',
  },
  partySub: { minWidth: 0 },
  partyAction: { pointerEvents: 'auto', flexShrink: 0 },
  sub: {
    fontSize: tokens.fontSizeBase300,
    color: 'rgba(255, 255, 255, 0.82)',
    display: '-webkit-box',
    WebkitBoxOrient: 'vertical',
    WebkitLineClamp: 2,
    overflow: 'hidden',
  },
  // Pontos no canto de baixo à DIREITA (pedido do usuário; o Fluent centraliza
  // com `justify-content: center`): o texto do jogo fica embaixo à esquerda e
  // nome comprido não encosta nos controles. 24 da borda, como o texto.
  navContainer: {
    justifyContent: 'flex-end !important',
    paddingRight: '24px',
    boxSizing: 'border-box',
  },
  nav: { marginLeft: 'auto !important', marginRight: '0 !important' },
  // Setas do `CarouselNavContainer` (layout "overlay-expanded": nas laterais,
  // no meio da altura). 40 epx com ícone de 24: a seta das prateleiras do app
  // Xbox tem 45 epx e um chevron de ~23 epx; com 32/16 ficava pequena.
  // O botão de navegação usa os mesmos cantos dos cards.
  arrow: {
    borderRadius: `${tokens.borderRadiusLarge} !important`,
    '--reemuFocusRadius': tokens.borderRadiusLarge,
    backgroundColor: 'rgba(0,0,0,0.45) !important',
    color: '#ffffff !important',
    width: '40px !important',
    height: '40px !important',
    minWidth: '0 !important',
    maxWidth: '40px !important',
    fontSize: '24px !important',
    '& .fui-Button__icon': { fontSize: '1em', width: '1em', height: '1em' },
    ':hover': { backgroundColor: 'rgba(0,0,0,0.72) !important' },
  },
})

/**
 * Carrossel de destaque da Início (modelo modo XBOX) com o `Carousel` do
 * Fluent 2: 1 slide por vez em fade (`motion="fade"`), setas nas laterais e
 * pontos embaixo (`layout="overlay-expanded"`), avanço automático a cada 7 s
 * e o anúncio do slide pra leitor de tela. Cada slide abre o jogo.
 *
 * Sem o botão de pausar/retomar (pedido do usuário: "o carousel deve ser
 * automático") — o Fluent 2 recomenda ter um ("the user must always have the
 * option of pausing the auto-play feature"). O avanço liga por
 * `enableAutoplay` do contexto do Carousel (`AutoAdvance`), o mesmo que o
 * botão chama; o Fluent pausa sozinho com o mouse ou o foco no carrossel.
 */
function AutoAdvance() {
  const enableAutoplay = useCarouselContext((ctx) => ctx.enableAutoplay)
  useEffect(() => {
    enableAutoplay(true)
    return () => enableAutoplay(false)
  }, [enableAutoplay])
  return null
}

export interface HeroAlvanistaProps {
  enabled: boolean
  status?: AlvanistaStatus | null
  news?: readonly AlvanistaHomeItem[]
  nowSecs?: number
  onConnectClick?: () => void
  onProfileClick?: () => void
  onOpenNews?: (id: string) => void
}

/**
 * Regra de 30 minutos para "Jogando agora" no hero: exige título válido e
 * carimbo recente (`nowSecs - fetchedAt <= 1800` e/ou `computed_at` nos
 * últimos 30 minutos).
 */
export function isHeroPlayingNowFresh(
  card: AlvanistaCard | null | undefined,
  fetchedAt: number | null | undefined,
  nowSecs: number,
): boolean {
  const title = card?.playing_now?.title?.trim()
  if (!title || !card) return false
  const computedAt = cardComputedAt(card)
  if (computedAt == null && fetchedAt == null) return false
  if (computedAt != null && nowSecs - computedAt > PLAYING_NOW_STALE_AFTER) return false
  if (fetchedAt != null && nowSecs - fetchedAt > PLAYING_NOW_STALE_AFTER) return false
  if (computedAt != null && fetchedAt != null && fetchedAt - computedAt > PLAYING_NOW_STALE_AFTER) {
    return false
  }
  return true
}

function AlvaSlideMedia({
  imageUrl,
  badgeIconUrl,
}: {
  imageUrl: string | null
  badgeIconUrl?: string | null
}) {
  const s = useStyles()
  const [imgBroken, setImgBroken] = useState(false)
  const showImg = Boolean(imageUrl && !imgBroken)
  const fallback = showImg ? null : (
    <img className={s.alvaMark} src={symbol} alt="" aria-hidden draggable={false} />
  )

  return (
    <>
      <span className={s.alvaBackdrop} aria-hidden />
      {showImg && (
        <img
          className={s.img}
          src={imageUrl!}
          alt=""
          onError={() => setImgBroken(true)}
        />
      )}
      {badgeIconUrl ? (
        <AchievementSeal
          className={s.badgeArt}
          src={badgeIconUrl}
          fallback={fallback}
        />
      ) : fallback}
    </>
  )
}

type SlideEntry =
  | {
      key: string
      kind: 'game'
      imageUrl: string | null
      fallbackText: string
      kicker: string
      title: string
      sub: string
      onClick: () => void
    }
  | {
      key: string
      kind: 'alvanista'
      imageUrl: string | null
      badgeIconUrl?: string | null
      kicker: string
      title: string
      sub: string
      onClick: () => void
    }
  | {
      key: string
      kind: 'party'
      imageUrl: string | null
      kicker: string
      title: string
      sub: string
      onClick: () => void
      action?: { label: string; onClick: () => void }
    }

/** A próxima partida marcada, primeiro slide do carrossel quando existe. */
export interface HeroPartyProps {
  next: PartyDto | null
  /** Quando e com quem, já pronto. */
  sub: string
  /** O slide leva à aba Partidas. */
  onOpen: () => void
  /** "Jogar com", quando quem vê é o host e pode jogar. */
  play?: { label: string; onClick: () => void }
}

type PartySlideEntry = Extract<SlideEntry, { kind: 'party' }>

/**
 * Slide da próxima partida. O botão do slide cobre o cartão (capa, véu) e
 * leva à aba Partidas; o texto vem por cima, no lugar do texto dos jogos, e
 * dá o nome do botão por `aria-labelledby`. "Jogar com" fica na linha do
 * horário, irmão do botão do slide.
 */
function PartySlide({
  slide,
  idBase,
  label,
}: {
  slide: PartySlideEntry
  idBase: string
  label: string
}) {
  const s = useStyles()
  const ids = {
    kicker: `${idBase}-kicker`,
    title: `${idBase}-title`,
    sub: `${idBase}-sub`,
  }
  const labelledBy = [ids.kicker, ids.title, ...(slide.sub ? [ids.sub] : [])].join(' ')
  return (
    <CarouselCard className={mergeClasses(s.card, s.partyCard)} aria-label={label}>
      <button
        type="button"
        className={s.slide}
        data-slide-kind={slide.kind}
        aria-labelledby={labelledBy}
        onClick={slide.onClick}
      >
        <AlvaSlideMedia imageUrl={slide.imageUrl} />
        <span className={s.scrim} />
      </button>
      <div className={mergeClasses(s.body, s.partyText)}>
        <span id={ids.kicker} className={s.kicker} aria-hidden>
          {slide.kicker}
        </span>
        <span id={ids.title} className={s.title} aria-hidden>
          {slide.title}
        </span>
        <div className={s.partyRow}>
          {slide.sub && (
            <span id={ids.sub} className={mergeClasses(s.sub, s.partySub)} aria-hidden>
              {slide.sub}
            </span>
          )}
          {slide.action && (
            <Button
              appearance="primary"
              className={s.partyAction}
              onClick={slide.action.onClick}
            >
              {slide.action.label}
            </Button>
          )}
        </div>
      </div>
    </CarouselCard>
  )
}

/** Carrossel de destaque da Início (ver `AutoAdvance`). */
export function HeroCarousel({
  items,
  onOpen,
  alvanista,
  party,
}: {
  items: readonly RomEntry[]
  onOpen: (id: string) => void
  alvanista?: HeroAlvanistaProps
  party?: HeroPartyProps
}) {
  const { t, i18n } = useTranslation()
  const s = useStyles()
  const uid = useId()
  const [mountedNowSecs] = useState(() => Math.floor(Date.now() / 1000))
  const nowSecs = alvanista?.nowSecs ?? mountedNowSecs
  const lang = i18n.resolvedLanguage ?? i18n.language

  const slides: SlideEntry[] = []
  if (party?.next) {
    const next = party.next
    slides.push({
      key: `party:${next.id}`,
      kind: 'party',
      imageUrl: next.game.coverUrl,
      kicker: t('parties.home.kicker'),
      title: next.game.title,
      sub: party.sub,
      onClick: party.onOpen,
      action: party.play,
    })
  }
  for (const r of items) {
    slides.push({
      key: `game:${r.id}`,
      kind: 'game',
      imageUrl: r.boxart ?? null,
      fallbackText: initials(r.title),
      kicker: r.lastPlayedAt ? t('shell2.continue') : t('shell2.featured'),
      title: r.title,
      sub: platformLabel(r.systemId),
      onClick: () => onOpen(r.id),
    })
  }

  if (alvanista?.enabled) {
    const st = alvanista.status
    if (st) {
      if (!st.connected) {
        slides.push({
          key: 'alva:invite',
          kind: 'alvanista',
          imageUrl: null,
          kicker: t('home.alvanista.kicker'),
          title: t('alvanista.signIn'),
          sub: t('home.alvanista.inviteSub'),
          onClick: () => alvanista.onConnectClick?.(),
        })
      } else {
        const card = st.card
        const playing = card?.playing_now
        if (playing && isHeroPlayingNowFresh(card, st.fetched_at, nowSecs)) {
          const legacyCover = (playing as { cover?: string }).cover
          slides.push({
            key: 'alva:playing-now',
            kind: 'alvanista',
            imageUrl: playing.cover_url ?? legacyCover ?? st.hero_url ?? null,
            kicker: t('home.alvanista.playingNowKicker'),
            title: playing.title,
            sub: t('home.alvanista.openProfileSub'),
            onClick: () => alvanista.onProfileClick?.(),
          })
        } else if ((card?.badges?.recent?.length ?? 0) > 0) {
          const badge = card!.badges!.recent[0]
          const badgeTitle = pickText(badge.names, lang) ?? badge.name
          const badgeCount = card!.badges!.count ?? 0
          slides.push({
            key: `alva:badge:${badge.name}`,
            kind: 'alvanista',
            imageUrl: st.hero_url ?? null,
            badgeIconUrl: badge.icon_url || null,
            kicker: t('home.alvanista.recentBadgeKicker'),
            title: badgeTitle,
            sub:
              badgeCount > 1
                ? t('profilePage.recentBadgesHint', { count: badgeCount })
                : t('home.alvanista.openProfileSub'),
            onClick: () => alvanista.onProfileClick?.(),
          })
        }
      }
    }

    const curated = (alvanista.news ?? [])
      .filter((item) => item.kind === 'article' || item.kind === 'review')
      .slice(0, MAX_NEWS_SLIDES)
    for (const item of curated) {
      slides.push({
        key: `alva:news:${item.id}`,
        kind: 'alvanista',
        imageUrl: item.imageUrl ?? null,
        kicker:
          item.kind === 'review'
            ? t('home.alvanista.reviewKicker')
            : t('home.alvanista.articleKicker'),
        title: item.title,
        sub: item.summary,
        onClick: () => alvanista.onOpenNews?.(item.id),
      })
    }
  }

  const n = slides.length
  if (n === 0) return null

  return (
    <Carousel
      // O autoplay do Embla guarda os tempos de cada slide no init; iniciado
      // com 1 slide ele não os tem, e ligar o avanço quando chega o 2º slide
      // estourava ("reading '0'" em `setTimer`) antes do reInit. Passar de 1
      // para mais (ou voltar) monta o carrossel de novo, já com os slides.
      key={n > 1 ? 'multi' : 'single'}
      className={s.wrap}
      groupSize={1}
      circular
      motion="fade"
      autoplayInterval={ADVANCE_MS}
      aria-roledescription={t('shell2.carousel')}
      announcement={(index, total) => t('shell2.slideOf', { n: index + 1, total })}
    >
      {n > 1 && <AutoAdvance />}
      <CarouselViewport>
        <CarouselSlider>
          {slides.map((slide, i) =>
            slide.kind === 'party' ? (
              <PartySlide
                key={slide.key}
                slide={slide}
                idBase={`${uid}-${i}`}
                label={t('shell2.slideOf', { n: i + 1, total: n })}
              />
            ) : (
              <CarouselCard
                key={slide.key}
                className={s.card}
                aria-label={t('shell2.slideOf', { n: i + 1, total: n })}
              >
                <button
                  type="button"
                  className={s.slide}
                  data-slide-kind={slide.kind}
                  onClick={slide.onClick}
                >
                  {slide.kind === 'game' ? (
                    slide.imageUrl ? (
                      <img className={s.img} src={slide.imageUrl} alt="" />
                    ) : (
                      <span className={s.fallback}>{slide.fallbackText}</span>
                    )
                  ) : (
                    <AlvaSlideMedia
                      imageUrl={slide.imageUrl}
                      badgeIconUrl={slide.badgeIconUrl}
                    />
                  )}
                  <span className={s.scrim} />
                  <span className={s.body}>
                    <span className={s.kicker}>{slide.kicker}</span>
                    <span className={s.title}>{slide.title}</span>
                    {slide.sub && <span className={s.sub}>{slide.sub}</span>}
                  </span>
                </button>
              </CarouselCard>
            ),
          )}
        </CarouselSlider>
      </CarouselViewport>
      {n > 1 && (
        <CarouselNavContainer
          className={s.navContainer}
          layout="overlay-expanded"
          next={{ className: s.arrow, 'aria-label': t('shell2.next') }}
          prev={{ className: s.arrow, 'aria-label': t('shell2.previous') }}
        >
          <CarouselNav className={s.nav}>
            {(index) => (
              <CarouselNavButton aria-label={t('shell2.goToSlide', { n: index + 1 })} />
            )}
          </CarouselNav>
        </CarouselNavContainer>
      )}
    </Carousel>
  )
}

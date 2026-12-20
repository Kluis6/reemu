import {
  Badge,
  Button,
  Caption1,
  SearchBox,
  Spinner,
  Text,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowClockwiseRegular,
  ChevronLeftRegular,
  ChevronRightRegular,
  NewsRegular,
  OpenRegular,
  SparkleRegular,
} from '@fluentui/react-icons'
import { useQuery } from '@tanstack/react-query'
import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { EmptyState } from '../components/EmptyState'
import {
  alvanistaArticlesList,
  alvanistaOpenHomeSection,
  type AlvanistaArticleDto,
  type AlvanistaArticleScope,
} from '../lib/tauri'
import { sysToast } from '../lib/toast'
import { wallpaperPosterUrl } from '../lib/wallpapers'
import { usePodcastPlayerStore } from '../stores/usePodcastPlayerStore'
import { useToastStore } from '../stores/useToastStore'
import { useConsoleHubStyles } from '../styles/consoleHub'
import { CARD_GAP } from '../styles/metrics'
import { usePagePanelStyles } from '../styles/pagePanel'
import { useSettingsCatalogStyles } from '../styles/settingsList'

const SCOPES: readonly AlvanistaArticleScope[] = ['all', 'featured', 'reemu'] as const

function parseScope(raw: string | null): AlvanistaArticleScope {
  if (raw === 'featured' || raw === 'reemu') return raw
  return 'all'
}

function formatPublishedDate(iso: string | null | undefined, lang: string): string | null {
  if (!iso) return null
  const ms = Date.parse(iso)
  if (!Number.isFinite(ms)) return null
  try {
    return new Intl.DateTimeFormat(lang, {
      day: '2-digit',
      month: 'short',
      year: 'numeric',
    }).format(new Date(ms))
  } catch {
    return null
  }
}

const useLocalStyles = makeStyles({
  // O card e a rolagem seguem BIOS e Núcleos (`paneFixed` e
  // `useSettingsCatalogStyles`, pedido do dono do projeto, 2026-12-20): 24 px
  // nos quatro lados, contador e filtros parados e só a lista rolando.
  panel: { flexDirection: 'column' },
  // Total de publicações na parte de baixo do card, sem ícone, no lugar do
  // texto informativo de BIOS e Núcleos (pedido do dono do projeto,
  // 2026-12-20; antes ficava no canto de cima, como os indicadores da Minha
  // rede).
  footer: {
    flexShrink: 0,
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  // Busca à esquerda e os botões alinhados a ela, na mesma linha (Minha
  // rede e Radar de Criadores).
  filters: { display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: tokens.spacingHorizontalM },
  search: { flex: '1 1 0', minWidth: 'min(220px, 100%)', maxWidth: 'none' },
  // Duas colunas; em janela estreita, uma. Entre os cartões, o mesmo espaço
  // dos cards da biblioteca de jogos (`CARD_GAP`, pedido do dono do
  // projeto, 2026-12-20).
  list: {
    gap: `${CARD_GAP}px`,
    gridTemplateColumns: 'repeat(2, minmax(0, 1fr))',
    '@media (max-width: 1100px)': { gridTemplateColumns: 'minmax(0, 1fr)' },
  },
  muted: { color: tokens.colorNeutralForeground2 },
  // Sobre `hub.interactiveCard` (foco, hover e alvo do sistema): capa em
  // cima e texto embaixo, no Surface2 por estar dentro do card geral.
  card: {
    flexDirection: 'column',
    alignItems: 'stretch',
    gap: 0,
    padding: 0,
    overflow: 'hidden',
    backgroundColor: 'var(--reemuSurface2)',
  },
  artWrap: {
    position: 'relative',
    width: '100%',
    // 30% mais baixa que 16:9 (pedido do dono do projeto, 2026-12-17); a
    // capa é recortada pelo `objectFit: cover`, sem distorcer.
    aspectRatio: '16 / 6.3',
    backgroundColor: 'var(--reemuSurface3)',
    overflow: 'hidden',
    // No foco e no hover o `index.css` abre o `overflow` do botão (para o
    // brilho do anel aparecer) e o card deixa de recortar a capa: os cantos
    // de cima ficavam retos. A própria capa arredonda com o raio do card
    // (`hub.interactiveCard`).
    borderTopLeftRadius: tokens.borderRadiusLarge,
    borderTopRightRadius: tokens.borderRadiusLarge,
  },
  art: {
    width: '100%',
    height: '100%',
    objectFit: 'cover',
    display: 'block',
  },
  topBadges: {
    position: 'absolute',
    top: '10px',
    left: '12px',
    right: '12px',
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: '8px',
    pointerEvents: 'none',
  },
  kindPill: {
    display: 'inline-flex',
    alignItems: 'center',
    padding: '2px 10px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'rgb(12 14 20 / 84%)',
    boxShadow: 'inset 0 0 0 1px rgb(255 255 255 / 16%)',
    color: '#f2f4f8',
    fontSize: tokens.fontSizeBase200,
    fontWeight: tokens.fontWeightSemibold,
  },
  featuredPill: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '4px',
    padding: '2px 10px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: tokens.colorBrandBackground,
    color: tokens.colorNeutralForegroundOnBrand,
    fontSize: tokens.fontSizeBase200,
    fontWeight: tokens.fontWeightSemibold,
  },
  cardBody: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXS,
    padding: tokens.spacingHorizontalL,
    flexGrow: 1,
  },
  cardTitle: {
    fontWeight: tokens.fontWeightSemibold,
    fontSize: tokens.fontSizeBase400,
    lineHeight: tokens.lineHeightBase400,
    display: '-webkit-box',
    WebkitLineClamp: 2,
    WebkitBoxOrient: 'vertical',
    overflow: 'hidden',
  },
  cardSummary: {
    color: tokens.colorNeutralForeground2,
    fontSize: tokens.fontSizeBase200,
    lineHeight: tokens.lineHeightBase200,
    display: '-webkit-box',
    WebkitLineClamp: 3,
    WebkitBoxOrient: 'vertical',
    overflow: 'hidden',
    flexGrow: 1,
  },
  tagsRow: {
    display: 'flex',
    flexWrap: 'wrap',
    gap: '6px',
    marginTop: '4px',
  },
  footerRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalS,
    marginTop: tokens.spacingVerticalXS,
    paddingTop: tokens.spacingVerticalXS,
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  metaText: {
    color: tokens.colorNeutralForeground2,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  readHint: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '4px',
    color: 'var(--reemuBrandText)',
    fontWeight: tokens.fontWeightSemibold,
    flexShrink: 0,
  },
  pager: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    gap: tokens.spacingHorizontalM,
    marginTop: tokens.spacingVerticalL,
  },
  emptyWrap: {
    minHeight: '100%',
    display: 'flex',
    flexDirection: 'column',
    justifyContent: 'center',
    alignItems: 'center',
    gap: tokens.spacingVerticalM,
  },
})

export function Articles() {
  const { t, i18n } = useTranslation()
  const panel = usePagePanelStyles()
  const hub = useConsoleHubStyles()
  const l = useLocalStyles()
  const catalog = useSettingsCatalogStyles()
  const hasPlayer = usePodcastPlayerStore((st) => st.track !== null)
  const push = useToastStore((st) => st.push)
  const [params, setParams] = useSearchParams()

  const scope = parseScope(params.get('scope'))
  const [page, setPage] = useState(1)
  const [queryText, setQueryText] = useState('')
  const [debouncedQuery, setDebouncedQuery] = useState('')
  const [refreshNonce, setRefreshNonce] = useState(0)
  const [brokenImages, setBrokenImages] = useState<Record<string, boolean>>({})

  const uiLang = i18n.resolvedLanguage ?? i18n.language
  const fallbackArt = wallpaperPosterUrl('1')

  useEffect(() => {
    const timer = window.setTimeout(() => {
      setDebouncedQuery(queryText.trim())
      setPage(1)
    }, 220)
    return () => window.clearTimeout(timer)
  }, [queryText])

  const changeScope = (next: AlvanistaArticleScope) => {
    setPage(1)
    setParams(next === 'all' ? {} : { scope: next }, { replace: true })
  }

  const articlesQuery = useQuery({
    queryKey: ['alvanista-articles', scope, page, debouncedQuery, uiLang, refreshNonce],
    queryFn: () =>
      alvanistaArticlesList({
        scope,
        page,
        query: debouncedQuery || undefined,
        lang: uiLang,
        forceRefresh: refreshNonce > 0,
      }),
    retry: false,
    staleTime: 60_000,
  })

  const items = useMemo<AlvanistaArticleDto[]>(
    () => articlesQuery.data?.items ?? [],
    [articlesQuery.data?.items],
  )

  const navigate = useNavigate()
  const handleOpenArticle = (id: string) => navigate(`/artigos/${encodeURIComponent(id)}`)

  const handleOpenSiteArticles = async () => {
    try {
      await alvanistaOpenHomeSection('articles')
    } catch {
      push(sysToast(t('articles.errorTitle'), 'Error'))
    }
  }

  return (
    <div className={panel.root}>
      <div className={panel.page}>
        <div className={mergeClasses(panel.card, l.panel)}>
          <div className={mergeClasses(panel.pane, panel.paneFixed)}>
            <div className={catalog.root}>
              <header className={catalog.header}>
                <div className={l.filters} role="search" data-nav-group>
                  <SearchBox
                    data-local-search=""
                    className={mergeClasses('reemu-no-ring reemu-list-search', l.search)}
                    appearance="filled-darker"
                    size="medium"
                    value={queryText}
                    placeholder={t('articles.searchPlaceholder')}
                    aria-label={t('articles.searchPlaceholder')}
                    onChange={(_, data) => setQueryText(data.value)}
                  />
                  <div className={hub.scopeGroup} role="group" aria-label={t('articles.title')}>
                    {SCOPES.map((sc) => {
                      const selected = scope === sc
                      return (
                        <Button
                          key={sc}
                          size="medium"
                          aria-pressed={selected}
                          appearance={selected ? 'primary' : 'secondary'}
                          onClick={() => changeScope(sc)}
                        >
                          {t(`articles.scopes.${sc}`)}
                        </Button>
                      )
                    })}
                  </div>
                  <Button
                    size="medium"
                    appearance="secondary"
                    className={hub.solidBtn}
                    icon={articlesQuery.isFetching ? <Spinner size="extra-tiny" /> : <ArrowClockwiseRegular />}
                    disabled={articlesQuery.isFetching}
                    onClick={() => setRefreshNonce((n) => n + 1)}
                  >
                    {t('articles.refreshAction')}
                  </Button>
                  <Button
                    size="medium"
                    appearance="secondary"
                    className={hub.solidBtn}
                    icon={<OpenRegular />}
                    onClick={() => void handleOpenSiteArticles()}
                  >
                    {t('articles.openPortalAction')}
                  </Button>
                </div>
              </header>

              <div className={mergeClasses(catalog.list, catalog.listFocusRoom, hasPlayer && catalog.listWithPlayer)}>
                {articlesQuery.isLoading ? (
                  <div className={l.emptyWrap}>
                    <Spinner size="medium" label={t('common.loading')} />
                  </div>
                ) : articlesQuery.isError ? (
                  <div className={l.emptyWrap}>
                    <EmptyState
                      onCard
                      icon={<NewsRegular />}
                      title={t('articles.errorTitle')}
                      action={
                        <Button appearance="primary" onClick={() => setRefreshNonce((n) => n + 1)}>
                          {t('common.retry')}
                        </Button>
                      }
                    >
                      {t('articles.errorDesc')}
                    </EmptyState>
                  </div>
                ) : items.length === 0 ? (
                  <div className={l.emptyWrap}>
                    <EmptyState
                      onCard
                      icon={<NewsRegular />}
                      title={
                        scope === 'reemu'
                          ? t('articles.emptyReemuTitle')
                          : debouncedQuery
                            ? t('articles.emptySearchTitle')
                            : t('articles.emptyTitle')
                      }
                      action={
                        scope === 'reemu' ? (
                          <Button appearance="primary" onClick={() => changeScope('all')}>
                            {t('articles.scopes.all')}
                          </Button>
                        ) : (
                          <Button appearance="secondary" icon={<OpenRegular />} onClick={() => void handleOpenSiteArticles()}>
                            {t('articles.openPortalAction')}
                          </Button>
                        )
                      }
                    >
                      {scope === 'reemu'
                        ? t('articles.emptyReemuDesc')
                        : debouncedQuery
                          ? t('articles.emptySearchDesc')
                          : t('articles.emptyDesc')}
                    </EmptyState>
                  </div>
                ) : (
                  <>
                    <div className={mergeClasses(hub.grid, l.list)} data-nav-group>
                      {items.map((item) => {
                        const rawImg = item.imageUrl || fallbackArt
                        const imgSrc = brokenImages[rawImg] ? fallbackArt : rawImg
                        const kindLabel =
                          item.kind === 'review' ? t('articles.reviewBadge') : t('articles.articleBadge')
                        const dateLabel = formatPublishedDate(item.publishedAt, uiLang)
                        const authorLabel = item.authorUsername ? `@${item.authorUsername}` : null
                        const meta = [authorLabel, dateLabel].filter(Boolean).join(' · ')

                        return (
                          <button
                            key={item.id}
                            type="button"
                            data-testid={`article-card-${item.id}`}
                            className={mergeClasses(hub.interactiveCard, l.card)}
                            aria-label={`${kindLabel}: ${item.title}`}
                            onClick={() => handleOpenArticle(item.id)}
                          >
                            <div className={l.artWrap}>
                              <img
                                src={imgSrc}
                                alt=""
                                className={l.art}
                                loading="lazy"
                                onError={() => {
                                  if (imgSrc !== fallbackArt) {
                                    setBrokenImages((prev) => ({ ...prev, [rawImg]: true }))
                                  }
                                }}
                              />
                              <div className={l.topBadges}>
                                <span className={l.kindPill}>{kindLabel}</span>
                                {item.featured && (
                                  <span className={l.featuredPill}>
                                    <SparkleRegular />
                                    {t('articles.featuredBadge')}
                                  </span>
                                )}
                              </div>
                            </div>

                            <div className={l.cardBody}>
                              <Text className={l.cardTitle}>{item.title}</Text>
                              {item.summary && <Text className={l.cardSummary}>{item.summary}</Text>}

                              {item.tags.length > 0 && (
                                <div className={l.tagsRow}>
                                  {item.tags.slice(0, 4).map((tag) => (
                                    <Badge key={tag} appearance="tint" color="informative" size="small">
                                      {tag}
                                    </Badge>
                                  ))}
                                </div>
                              )}

                              <div className={l.footerRow}>
                                <Caption1 className={l.metaText}>{meta || t('articles.alvanistaAuthorFallback')}</Caption1>
                                <Caption1 className={l.readHint}>
                                  {t('articles.readAction')}
                                  <ChevronRightRegular />
                                </Caption1>
                              </div>
                            </div>
                          </button>
                        )
                      })}
                    </div>

                    {(page > 1 || articlesQuery.data?.hasMore) && (
                      <div className={l.pager} data-nav-group>
                        <Button
                          appearance="secondary"
                          icon={<ChevronLeftRegular />}
                          disabled={page <= 1 || articlesQuery.isFetching}
                          onClick={() => setPage((p) => Math.max(1, p - 1))}
                        >
                          {t('articles.prevPage')}
                        </Button>
                        <Caption1 className={l.muted}>{t('articles.pageLabel', { page })}</Caption1>
                        <Button
                          appearance="secondary"
                          icon={<ChevronRightRegular />}
                          iconPosition="after"
                          disabled={!articlesQuery.data?.hasMore || articlesQuery.isFetching}
                          onClick={() => setPage((p) => p + 1)}
                        >
                          {t('articles.nextPage')}
                        </Button>
                      </div>
                    )}
                  </>
                )}
              </div>
              {articlesQuery.data && (
                <div className={l.footer}>
                  <Caption1 data-testid="articles-total">
                    {t('articles.statTotal')} <strong>{articlesQuery.data.total}</strong>
                  </Caption1>
                  {articlesQuery.data.offline && (
                    <Badge appearance="tint" color="warning">
                      {t('articles.offlineBadge')}
                    </Badge>
                  )}
                </div>
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  )
}

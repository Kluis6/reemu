import {
  Badge,
  Body1,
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
import { useSearchParams } from 'react-router-dom'
import { EmptyState } from '../components/EmptyState'
import {
  alvanistaArticlesList,
  alvanistaOpenArticle,
  alvanistaOpenHomeSection,
  type AlvanistaArticleDto,
  type AlvanistaArticleScope,
} from '../lib/tauri'
import { sysToast } from '../lib/toast'
import { wallpaperPosterUrl } from '../lib/wallpapers'
import { usePodcastPlayerStore } from '../stores/usePodcastPlayerStore'
import { useToastStore } from '../stores/useToastStore'
import { usePagePanelStyles } from '../styles/pagePanel'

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
  panel: { flexDirection: 'column' },
  pane: { minHeight: 0 },
  header: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalM,
    flexShrink: 0,
    boxSizing: 'border-box',
    padding: `${tokens.spacingHorizontalXXL} ${tokens.spacingHorizontalXXL} ${tokens.spacingVerticalXS}`,
    backgroundColor: 'var(--reemuSurface1)',
  },
  headerRow: {
    display: 'flex',
    flexWrap: 'wrap',
    justifyContent: 'space-between',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
  },
  headerActions: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  filters: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  scopeBar: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalXS,
  },
  search: { flex: '1 1 240px', minWidth: 'min(220px, 100%)', maxWidth: 'none' },
  muted: { color: tokens.colorNeutralForeground2 },
  grid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fill, minmax(300px, 1fr))',
    gap: tokens.spacingHorizontalL,
  },
  card: {
    display: 'flex',
    flexDirection: 'column',
    textAlign: 'left',
    padding: 0,
    border: 'none',
    cursor: 'pointer',
    fontFamily: 'inherit',
    color: tokens.colorNeutralForeground1,
    backgroundColor: 'var(--reemuSurface2)',
    borderRadius: tokens.borderRadiusLarge,
    overflow: 'hidden',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    transitionProperty: 'transform, box-shadow',
    transitionDuration: tokens.durationFaster,
    transitionTimingFunction: tokens.curveEasyEase,
    '&:hover': {
      boxShadow: `inset 0 0 0 1px ${tokens.colorNeutralStroke1Hover}`,
    },
    '&:active': {
      transform: 'scale(0.994)',
    },
    '&:focus': { outlineStyle: 'none' },
    '&:focus-visible': {
      outlineStyle: 'none',
      boxShadow: `0 0 0 3px ${tokens.colorBrandStroke1}`,
    },
  },
  artWrap: {
    position: 'relative',
    width: '100%',
    aspectRatio: '16 / 9',
    backgroundColor: 'var(--reemuSurface3)',
    overflow: 'hidden',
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
  const l = useLocalStyles()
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

  const handleOpenArticle = async (id: string) => {
    try {
      await alvanistaOpenArticle(id)
    } catch {
      push(sysToast(t('articles.errorTitle'), 'Error'))
    }
  }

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
      <div className={l.header}>
        <div className={l.headerRow}>
          <div className={l.headerActions}>
            <Body1 className={l.muted}>
              {articlesQuery.isLoading
                ? t('common.loading')
                : t('articles.countSummary', { count: articlesQuery.data?.total ?? items.length })}
            </Body1>
            {articlesQuery.data?.offline && (
              <Badge appearance="tint" color="warning">
                {t('articles.offlineBadge')}
              </Badge>
            )}
          </div>
          <div className={l.headerActions}>
            <Button
              appearance="secondary"
              size="small"
              icon={articlesQuery.isFetching ? <Spinner size="extra-tiny" /> : <ArrowClockwiseRegular />}
              disabled={articlesQuery.isFetching}
              onClick={() => setRefreshNonce((n) => n + 1)}
            >
              {t('articles.refreshAction')}
            </Button>
            <Button
              appearance="secondary"
              size="small"
              icon={<OpenRegular />}
              onClick={() => void handleOpenSiteArticles()}
            >
              {t('articles.openPortalAction')}
            </Button>
          </div>
        </div>

        <div className={l.filters} data-nav-group>
          <div className={l.scopeBar} role="tablist" aria-label={t('articles.title')}>
            {SCOPES.map((sc) => {
              const selected = scope === sc
              return (
                <Button
                  key={sc}
                  role="tab"
                  aria-selected={selected}
                  appearance={selected ? 'primary' : 'secondary'}
                  size="medium"
                  onClick={() => changeScope(sc)}
                >
                  {t(`articles.scopes.${sc}`)}
                </Button>
              )
            })}
          </div>
          <SearchBox
            data-local-search
            className={l.search}
            value={queryText}
            placeholder={t('articles.searchPlaceholder')}
            aria-label={t('articles.searchPlaceholder')}
            onChange={(_, data) => setQueryText(data.value)}
          />
        </div>
      </div>

      <div className={mergeClasses(panel.pane, l.pane, hasPlayer && panel.paneWithPlayer)}>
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
            <div className={l.grid} data-nav-group>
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
                    className={l.card}
                    aria-label={`${kindLabel}: ${item.title}`}
                    onClick={() => void handleOpenArticle(item.id)}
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
                          {t('articles.readOnAlvanista')}
                          <OpenRegular />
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
        </div>
      </div>
    </div>
  )
}

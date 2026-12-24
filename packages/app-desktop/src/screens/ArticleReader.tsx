import {
  Badge,
  Button,
  MessageBar,
  MessageBarBody,
  MessageBarTitle,
  Spinner,
  Subtitle2,
  Text,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { NewsRegular, OpenRegular, SparkleRegular } from '@fluentui/react-icons'
import { useQuery } from '@tanstack/react-query'
import { Fragment, useMemo, useState, type ReactNode } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useParams } from 'react-router-dom'
import { EmptyState } from '../components/EmptyState'
import { parseArticleHtml, type ArticleNode } from '../lib/articleContent'
import { EMBED_SANDBOX } from '../lib/embed'
import { navigateBack } from '../lib/focusNav'
import {
  alvanistaArticleDetail,
  alvanistaOpenArticle,
  alvanistaOpenArticleLink,
} from '../lib/tauri'
import { sysToast } from '../lib/toast'
import { wallpaperPosterUrl } from '../lib/wallpapers'
import { useToastStore } from '../stores/useToastStore'
import { CARD_SHADOW } from '../styles/elevation'
import { CARD_GAP } from '../styles/metrics'

function formatPublishedDate(iso: string | null | undefined, lang: string): string | null {
  if (!iso) return null
  const ms = Date.parse(iso)
  if (!Number.isFinite(ms)) return null
  try {
    return new Intl.DateTimeFormat(lang, { day: '2-digit', month: 'long', year: 'numeric' }).format(
      new Date(ms),
    )
  } catch {
    return null
  }
}

// Sem card geral: um destaque (hero) como o da página inicial e cards
// soltos abaixo, como a página do artigo no próprio Alvanista. O `<` da barra
// do topo volta para a página anterior (`navigateBack`).
//
// Tipografia da escala do Fluent 2 (https://fluent2.microsoft.design/typography):
// título do destaque no "Title" do Windows (28 px), como no destaque da
// página inicial. O corpo usa o "Body large" (18 px), com entrelinha maior
// para leitura longa; por isso as seções sobem um degrau para não ficarem
// menores que o texto: Title 3 (24/32) no `h2` e Subtitle 1 (20/28) no `h3`.
const useStyles = makeStyles({
  page: {
    display: 'flex',
    flexDirection: 'column',
    gap: `${CARD_GAP}px`,
    minWidth: 0,
  },
  // Mesmas medidas, véu e texto do destaque da página inicial (`HeroCarousel`).
  hero: {
    position: 'relative',
    height: '288px',
    '@media (max-height: 700px)': { height: '220px' },
    borderRadius: tokens.borderRadiusLarge,
    overflow: 'hidden',
    backgroundColor: 'var(--reemuSurface3)',
    boxShadow: CARD_SHADOW,
  },
  heroImg: {
    position: 'absolute',
    inset: 0,
    width: '100%',
    height: '100%',
    objectFit: 'cover',
    display: 'block',
  },
  scrim: {
    position: 'absolute',
    inset: 0,
    backgroundImage:
      'linear-gradient(90deg, rgba(0,0,0,0.82) 0%, rgba(0,0,0,0.2) 55%, transparent 78%), linear-gradient(0deg, rgba(0,0,0,0.6), transparent 42%)',
  },
  heroBody: {
    position: 'absolute',
    left: '24px',
    right: '24px',
    bottom: '24px',
    maxWidth: '70%',
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'flex-start',
    gap: '6px',
    // Sempre sobre a arte e o véu escuro: texto claro fixo em qualquer tema.
    color: '#ffffff',
  },
  heroBadges: { display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: tokens.spacingHorizontalS },
  heroTitle: {
    margin: 0,
    fontSize: '28px',
    fontFamily: 'var(--reemuFontDisplay)',
    fontWeight: tokens.fontWeightRegular,
    lineHeight: 1.12,
    display: '-webkit-box',
    WebkitBoxOrient: 'vertical',
    WebkitLineClamp: 2,
    overflow: 'hidden',
  },
  heroMeta: { fontSize: tokens.fontSizeBase300, color: 'rgba(255, 255, 255, 0.82)' },
  // Texto à esquerda e a coluna de informações à direita; em janela
  // estreita, a coluna desce para baixo do texto.
  columns: {
    display: 'grid',
    // Proporção da página do artigo no Alvanista (texto ~2,4 vezes a coluna).
    gridTemplateColumns: 'minmax(0, 2.4fr) minmax(320px, 1fr)',
    alignItems: 'start',
    gap: `${CARD_GAP}px`,
    '@media (max-width: 1100px)': { gridTemplateColumns: 'minmax(0, 1fr)' },
  },
  // Cards soltos sobre o papel de parede: Surface1 opaco e a sombra dos
  // cards gerais (`docs/design/console-hub-ux.md`, seção 1).
  card: {
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: CARD_SHADOW,
    borderRadius: tokens.borderRadiusLarge,
    padding: tokens.spacingHorizontalXXL,
    minWidth: 0,
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalL,
  },
  aside: { display: 'flex', flexDirection: 'column', gap: `${CARD_GAP}px`, minWidth: 0 },
  infoList: { display: 'flex', flexDirection: 'column', margin: 0 },
  infoRow: {
    display: 'flex',
    justifyContent: 'space-between',
    alignItems: 'baseline',
    gap: tokens.spacingHorizontalM,
    padding: `${tokens.spacingVerticalS} 0`,
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
    ':first-child': { borderTop: 'none', paddingTop: 0 },
  },
  infoLabel: { color: tokens.colorNeutralForeground2, margin: 0 },
  infoValue: { margin: 0, textAlign: 'right', fontWeight: tokens.fontWeightSemibold, minWidth: 0, overflowWrap: 'anywhere' },
  tags: { display: 'flex', flexWrap: 'wrap', gap: '6px' },
  muted: { color: tokens.colorNeutralForeground2 },
  cardTitle: { margin: 0 },
  // Pílulas sobre a capa, iguais às dos cards da lista (`Articles.tsx`):
  // fundo escuro fixo para ler sobre qualquer arte.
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
  body: {
    color: tokens.colorNeutralForeground1,
    fontSize: '18px',
    lineHeight: '28px',
    overflowWrap: 'anywhere',
    '& p': { margin: `0 0 ${tokens.spacingVerticalL}` },
    '& h2': {
      fontSize: tokens.fontSizeBase600,
      lineHeight: tokens.lineHeightBase600,
      fontWeight: tokens.fontWeightSemibold,
      margin: `${tokens.spacingVerticalXXL} 0 ${tokens.spacingVerticalM}`,
    },
    '& h3': {
      fontSize: tokens.fontSizeBase500,
      lineHeight: tokens.lineHeightBase500,
      fontWeight: tokens.fontWeightSemibold,
      margin: `${tokens.spacingVerticalXL} 0 ${tokens.spacingVerticalS}`,
    },
    '& ul, & ol': { margin: `0 0 ${tokens.spacingVerticalL}`, paddingLeft: '28px' },
    '& li': { marginBottom: tokens.spacingVerticalXS },
    '& blockquote': {
      margin: `0 0 ${tokens.spacingVerticalL}`,
      padding: `${tokens.spacingVerticalS} ${tokens.spacingHorizontalL}`,
      borderLeft: `3px solid var(--reemuBrandAccent)`,
      backgroundColor: 'var(--reemuSurface2)',
      borderRadius: tokens.borderRadiusMedium,
      '& p:last-child': { marginBottom: 0 },
    },
    '& figure': { margin: `0 0 ${tokens.spacingVerticalL}` },
    '& figcaption': {
      marginTop: tokens.spacingVerticalXS,
      fontSize: tokens.fontSizeBase200,
      lineHeight: tokens.lineHeightBase200,
      color: tokens.colorNeutralForeground2,
    },
    '& pre': {
      margin: `0 0 ${tokens.spacingVerticalL}`,
      padding: tokens.spacingHorizontalM,
      backgroundColor: 'var(--reemuSurface2)',
      borderRadius: tokens.borderRadiusMedium,
      overflowX: 'auto',
      fontSize: tokens.fontSizeBase300,
      lineHeight: tokens.lineHeightBase300,
    },
    '& em': { fontStyle: 'italic' },
    '& strong': { fontWeight: tokens.fontWeightSemibold },
    '& code': { fontFamily: tokens.fontFamilyMonospace },
    '& hr': { border: 'none', borderTop: `1px solid ${tokens.colorNeutralStroke2}`, margin: `${tokens.spacingVerticalXL} 0` },
  },
  link: {
    color: 'var(--reemuBrandText)',
    textDecoration: 'underline',
    textUnderlineOffset: '3px',
    borderRadius: tokens.borderRadiusSmall,
    cursor: 'pointer',
    ':hover': { textDecorationThickness: '2px' },
  },
  image: {
    display: 'block',
    maxWidth: '100%',
    height: 'auto',
    marginInline: 'auto',
    borderRadius: tokens.borderRadiusMedium,
  },
  video: {
    display: 'block',
    width: '100%',
    aspectRatio: '16 / 9',
    border: 'none',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: '#000',
    margin: `0 0 ${tokens.spacingVerticalL}`,
  },
  footer: {
    display: 'flex',
    justifyContent: 'center',
    paddingTop: tokens.spacingVerticalL,
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
  },
  center: {
    minHeight: '60vh',
    display: 'flex',
    flexDirection: 'column',
    justifyContent: 'center',
    alignItems: 'center',
  },
})

const BLOCK_TAGS = new Set(['p', 'h2', 'h3', 'ul', 'ol', 'li', 'blockquote', 'figure', 'figcaption', 'pre'])

function isBlock(node: ArticleNode): boolean {
  return (
    node.kind === 'youtube' ||
    node.kind === 'image' ||
    node.kind === 'rule' ||
    (node.kind === 'element' && BLOCK_TAGS.has(node.tag))
  )
}

type Renderer = {
  link: (href: string, children: ReactNode, key: string) => ReactNode
  image: (src: string, alt: string, key: string) => ReactNode
  video: (videoId: string, title: string, key: string) => ReactNode
}

function renderNode(node: ArticleNode, key: string, r: Renderer): ReactNode {
  switch (node.kind) {
    case 'text':
      return node.text
    case 'break':
      return <br key={key} />
    case 'rule':
      return <hr key={key} />
    case 'image':
      return r.image(node.src, node.alt, key)
    case 'youtube':
      return r.video(node.videoId, node.title, key)
    case 'link':
      return r.link(node.href, renderInline(node.children, key, r), key)
    case 'element': {
      const Tag = node.tag
      const inner =
        node.tag === 'ul' || node.tag === 'ol' || node.tag === 'blockquote' || node.tag === 'figure'
          ? renderBlocks(node.children, key, r)
          : renderInline(node.children, key, r)
      return <Tag key={key}>{inner}</Tag>
    }
  }
}

function renderInline(nodes: ArticleNode[], prefix: string, r: Renderer): ReactNode[] {
  return nodes.map((n, i) => (
    <Fragment key={`${prefix}.${i}`}>{renderNode(n, `${prefix}.${i}`, r)}</Fragment>
  ))
}

/** Texto solto entre blocos (de um `div` desembrulhado) vira parágrafo. */
function renderBlocks(nodes: ArticleNode[], prefix: string, r: Renderer): ReactNode[] {
  const out: ReactNode[] = []
  let run: ArticleNode[] = []
  const flush = () => {
    const visible = run.some((n) => (n.kind === 'text' ? n.text.trim() : n.kind !== 'break'))
    if (visible) {
      const key = `${prefix}.p${out.length}`
      out.push(<p key={key}>{renderInline(run, key, r)}</p>)
    }
    run = []
  }
  nodes.forEach((n, i) => {
    if (isBlock(n)) {
      flush()
      out.push(<Fragment key={`${prefix}.${i}`}>{renderNode(n, `${prefix}.${i}`, r)}</Fragment>)
    } else {
      run.push(n)
    }
  })
  flush()
  return out
}

export function ArticleReader() {
  const { t, i18n } = useTranslation()
  const s = useStyles()
  const navigate = useNavigate()
  const { articleId = '' } = useParams()
  const push = useToastStore((st) => st.push)
  const [brokenImages, setBrokenImages] = useState<Record<string, boolean>>({})
  const uiLang = i18n.resolvedLanguage ?? i18n.language

  const detail = useQuery({
    queryKey: ['alvanista-article', articleId],
    queryFn: () => alvanistaArticleDetail(articleId),
    enabled: articleId.length > 0,
    retry: false,
    staleTime: 60_000,
  })
  const data = detail.data
  const nodes = useMemo(() => parseArticleHtml(data?.contentHtml ?? ''), [data?.contentHtml])
  const notFound = (detail.error as { code?: string } | null)?.code === 'notFound'

  const openOnAlvanista = async () => {
    try {
      await alvanistaOpenArticle(articleId)
    } catch {
      push(sysToast(t('articles.reader.openError'), 'Error'))
    }
  }

  const renderer: Renderer = {
    link: (href, children, key) => (
      <a
        key={key}
        href={href}
        className={s.link}
        onClick={(e) => {
          // O webview nunca navega para fora: o backend abre no navegador
          // só links que estão no texto guardado deste artigo.
          e.preventDefault()
          void alvanistaOpenArticleLink(articleId, href).catch(() =>
            push(sysToast(t('articles.reader.linkError'), 'Error')),
          )
        }}
      >
        {children}
      </a>
    ),
    image: (src, alt, key) =>
      brokenImages[src] ? null : (
        <img
          key={key}
          src={src}
          alt={alt}
          className={s.image}
          loading="lazy"
          referrerPolicy="no-referrer"
          onError={() => setBrokenImages((prev) => ({ ...prev, [src]: true }))}
        />
      ),
    video: (videoId, title, key) => (
      <iframe
        key={key}
        className={s.video}
        src={`https://www.youtube-nocookie.com/embed/${encodeURIComponent(videoId)}?rel=0`}
        title={title || t('articles.reader.videoTitle')}
        loading="lazy"
        allow="encrypted-media; fullscreen; picture-in-picture"
        allowFullScreen
        referrerPolicy="origin"
        sandbox={EMBED_SANDBOX}
      />
    ),
  }

  if (detail.isLoading) {
    return (
      <div className={s.center} data-testid="article-reader">
        <Spinner size="medium" label={t('common.loading')} />
      </div>
    )
  }

  const article = data?.article
  if (detail.isError || !data || !article) {
    return (
      <div className={s.center} data-testid="article-reader">
        <EmptyState
          icon={<NewsRegular />}
          title={notFound ? t('articles.reader.notFoundTitle') : t('articles.reader.errorTitle')}
          action={
            notFound ? (
              <Button appearance="primary" onClick={() => navigateBack(navigate)}>
                {t('common.back')}
              </Button>
            ) : (
              <Button appearance="primary" onClick={() => void detail.refetch()}>
                {t('common.retry')}
              </Button>
            )
          }
        >
          {notFound ? t('articles.reader.notFoundDesc') : t('articles.reader.errorDesc')}
        </EmptyState>
      </div>
    )
  }

  const kindLabel = article.kind === 'review' ? t('articles.reviewBadge') : t('articles.articleBadge')
  const dateLabel = formatPublishedDate(article.publishedAt, uiLang)
  const author = article.authorUsername ? `@${article.authorUsername}` : t('articles.alvanistaAuthorFallback')
  const fallbackCover = wallpaperPosterUrl('1')
  const coverSrc =
    article.imageUrl && !brokenImages[article.imageUrl] ? article.imageUrl : fallbackCover

  return (
    <div className={s.page} data-testid="article-reader">
      <section className={s.hero} aria-labelledby="article-title">
        <img
          src={coverSrc}
          alt=""
          className={s.heroImg}
          referrerPolicy="no-referrer"
          onError={() => {
            if (article.imageUrl) setBrokenImages((prev) => ({ ...prev, [article.imageUrl!]: true }))
          }}
        />
        <div className={s.scrim} />
        <div className={s.heroBody}>
          <div className={s.heroBadges}>
            <span className={s.kindPill}>{kindLabel}</span>
            {article.featured && (
              <span className={s.featuredPill}>
                <SparkleRegular />
                {t('articles.featuredBadge')}
              </span>
            )}
            {data.offline && (
              <Badge appearance="filled" color="warning">
                {t('articles.offlineBadge')}
              </Badge>
            )}
          </div>
          <h1 id="article-title" className={s.heroTitle}>
            {article.title}
          </h1>
          <span className={s.heroMeta}>{[author, dateLabel].filter(Boolean).join(' · ')}</span>
        </div>
      </section>

      <div className={s.columns}>
        <article className={s.card} lang={uiLang}>
          {data.spoiler && (
            <MessageBar intent="warning">
              <MessageBarBody>
                <MessageBarTitle>{t('articles.reader.spoilerTitle')}</MessageBarTitle>
                {t('articles.reader.spoilerDesc')}
              </MessageBarBody>
            </MessageBar>
          )}
          <div className={s.body} data-testid="article-body">
            {nodes.length > 0 ? (
              renderBlocks(nodes, 'n', renderer)
            ) : (
              <p>{article.summary || t('articles.reader.emptyBody')}</p>
            )}
          </div>
          <div className={s.footer} data-nav-group>
            <Button appearance="primary" icon={<OpenRegular />} onClick={() => void openOnAlvanista()}>
              {t('articles.reader.openOnAlvanista')}
            </Button>
          </div>
        </article>

        <aside className={s.aside}>
          <section className={s.card} aria-labelledby="article-about">
            <Subtitle2 as="h2" id="article-about" className={s.cardTitle}>
              {t('articles.reader.aboutTitle')}
            </Subtitle2>
            <dl className={s.infoList}>
              <div className={s.infoRow}>
                <dt className={s.infoLabel}>{t('articles.reader.typeLabel')}</dt>
                <dd className={s.infoValue}>{kindLabel}</dd>
              </div>
              <div className={s.infoRow}>
                <dt className={s.infoLabel}>{t('articles.reader.authorLabel')}</dt>
                <dd className={s.infoValue}>{author}</dd>
              </div>
              {dateLabel && (
                <div className={s.infoRow}>
                  <dt className={s.infoLabel}>{t('articles.reader.publishedLabel')}</dt>
                  <dd className={s.infoValue}>{dateLabel}</dd>
                </div>
              )}
            </dl>
            {article.tags.length > 0 && (
              <div className={s.tags}>
                {article.tags.slice(0, 8).map((tag) => (
                  <Badge key={tag} appearance="tint" color="informative">
                    {tag}
                  </Badge>
                ))}
              </div>
            )}
          </section>

          <section className={s.card} aria-labelledby="article-community" data-nav-group>
            <Subtitle2 as="h2" id="article-community" className={s.cardTitle}>
              {t('articles.reader.communityTitle')}
            </Subtitle2>
            <Text className={s.muted}>{t('articles.reader.communityDesc')}</Text>
            <Button appearance="secondary" icon={<OpenRegular />} onClick={() => void openOnAlvanista()}>
              {t('articles.reader.openOnAlvanista')}
            </Button>
          </section>
        </aside>
      </div>
    </div>
  )
}

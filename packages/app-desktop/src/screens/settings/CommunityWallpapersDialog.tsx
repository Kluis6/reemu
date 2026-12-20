import {
  Body1,
  Button,
  Caption1,
  SearchBox,
  Spinner,
  Subtitle1,
  Text,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowCircleUpRegular,
  ArrowDownloadRegular,
  ArrowLeftRegular,
  ArrowSyncRegular,
  CheckmarkCircleFilled,
  DeleteRegular,
  DismissRegular,
  ImageRegular,
  MoviesAndTvRegular,
  OpenRegular,
  SparkleRegular,
} from '@fluentui/react-icons'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { EmptyState, LoadingState } from '../../components/EmptyState'
import { FullscreenDialog } from '../../components/FullscreenDialog'
import {
  pickCommunityText,
  useCommunityPreviewBlobUrl,
} from '../../hooks/useCommunityWallpaperBlobs'
import {
  communityWallpaperApply,
  communityWallpaperDownload,
  communityWallpaperOpenAuthor,
  communityWallpaperRemove,
  communityWallpapersList,
  type CommunityWallpaper,
} from '../../lib/tauri'
import { errorToast, sysToast } from '../../lib/toast'
import { useToastStore } from '../../stores/useToastStore'
import { useConsoleHubStyles } from '../../styles/consoleHub'

type MediaFilter = 'all' | 'image' | 'video'
const EMPTY_ITEMS: CommunityWallpaper[] = []

function formatBytes(bytes: number, locale: string): string {
  const mb = bytes / (1024 * 1024)
  if (mb >= 1) {
    return `${mb.toLocaleString(locale, { minimumFractionDigits: 1, maximumFractionDigits: 1 })} MB`
  }
  const kb = Math.max(1, Math.round(bytes / 1024))
  return `${kb.toLocaleString(locale)} KB`
}

const useStyles = makeStyles({
  shell: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalL,
    paddingBottom: tokens.spacingVerticalXL,
  },
  headerCard: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    padding: tokens.spacingHorizontalL,
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  detailPanel: {
    display: 'grid',
    gridTemplateColumns: 'minmax(240px, 340px) minmax(0, 1fr)',
    gap: tokens.spacingHorizontalXL,
    alignItems: 'center',
    padding: tokens.spacingHorizontalL,
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    ['--colorNeutralBackground2' as string]: 'var(--reemuSurface2)',
    ['--colorNeutralBackground3' as string]: 'var(--reemuSurface3)',
    '@media (max-width: 860px)': {
      gridTemplateColumns: 'minmax(0, 1fr)',
    },
  },
  detailThumb: {
    position: 'relative',
    width: '100%',
    aspectRatio: '16 / 9',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface2)',
    overflow: 'hidden',
    display: 'grid',
    placeItems: 'center',
    color: tokens.colorNeutralForeground3,
    fontSize: '32px',
  },
  detailMeta: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    minWidth: 0,
  },
  detailTitleRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  description: {
    color: tokens.colorNeutralForeground2,
  },
  pillRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: '6px',
  },
  brandPill: {
    backgroundColor: 'color-mix(in srgb, var(--reemuSurface3), var(--reemuBrandAccent) 24%)',
  },
  removedNotice: {
    padding: `${tokens.spacingVerticalXS} ${tokens.spacingHorizontalM}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface2)',
    color: tokens.colorNeutralForeground2,
  },
  actionsRow: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
    marginTop: tokens.spacingVerticalXS,
  },
  grid: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fill, minmax(min(280px, 100%), 1fr))',
    gap: tokens.spacingHorizontalM,
  },
  card: {
    flexDirection: 'column',
    alignItems: 'stretch',
    gap: tokens.spacingVerticalS,
    padding: tokens.spacingHorizontalM,
  },
  cardSelected: {
    boxShadow: `inset 0 0 0 2px ${tokens.colorBrandStroke1}`,
    backgroundColor: 'var(--reemuSurface2)',
  },
  thumbWrap: {
    position: 'relative',
    width: '100%',
    aspectRatio: '16 / 9',
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface2)',
    overflow: 'hidden',
    display: 'grid',
    placeItems: 'center',
    color: tokens.colorNeutralForeground3,
    fontSize: '28px',
  },
  thumbImg: {
    width: '100%',
    height: '100%',
    objectFit: 'cover',
    display: 'block',
  },
  cardTitleLine: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalXS,
    minWidth: 0,
  },
  cardTitleText: {
    fontWeight: tokens.fontWeightSemibold,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  activeIcon: {
    color: 'var(--reemuBrandAccent)',
    fontSize: '18px',
    flexShrink: 0,
  },
  authorText: {
    color: tokens.colorNeutralForeground2,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  emptyWrap: {
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
})

function CommunityThumb({
  item,
  imgClassName,
}: {
  item: CommunityWallpaper
  imgClassName: string
}) {
  const localBlob = useCommunityPreviewBlobUrl(
    item.installedVersion != null ? item.id : null,
    item.installedVersion,
    item.previewMime,
  )
  const src = localBlob ?? item.previewUrl
  if (src) {
    return <img src={src} alt="" className={imgClassName} loading="lazy" draggable={false} />
  }
  return item.mediaType === 'video' ? <MoviesAndTvRegular /> : <ImageRegular />
}

export function CommunityWallpapersDialog({
  open,
  onClose,
}: {
  open: boolean
  onClose: () => void
}) {
  const { t, i18n } = useTranslation()
  const hub = useConsoleHubStyles()
  const s = useStyles()
  const qc = useQueryClient()
  const push = useToastStore((st) => st.push)

  const [typeFilter, setTypeFilter] = useState<MediaFilter>('all')
  const [search, setSearch] = useState('')
  const [selectedId, setSelectedId] = useState<string | null>(null)
  const [downloadingId, setDownloadingId] = useState<string | null>(null)

  const catalog = useQuery({
    queryKey: ['community-wallpapers'],
    queryFn: () => communityWallpapersList(false),
    enabled: open,
    retry: false,
  })

  const invalidateWallpaperState = async () => {
    await Promise.all([
      qc.invalidateQueries({ queryKey: ['community-wallpapers'] }),
      qc.invalidateQueries({ queryKey: ['community-wallpaper-updates'] }),
      qc.invalidateQueries({ queryKey: ['wallpaper-community'] }),
      qc.invalidateQueries({ queryKey: ['wallpaper-preset'] }),
      qc.invalidateQueries({ queryKey: ['wallpaper'] }),
    ])
  }

  const refreshMutation = useMutation({
    mutationFn: () => communityWallpapersList(true),
    onSuccess: (data) => {
      qc.setQueryData(['community-wallpapers'], data)
      void qc.invalidateQueries({ queryKey: ['community-wallpaper-updates'] })
      void qc.invalidateQueries({ queryKey: ['wallpaper-community'] })
    },
    onError: (e) => push(errorToast(e, 'downloadCommunityWallpaper')),
  })

  const downloadMutation = useMutation({
    mutationFn: async (item: CommunityWallpaper) => {
      setDownloadingId(item.id)
      const wasInstalled = item.installedVersion != null
      const updated = await communityWallpaperDownload(item.id)
      return { updated, wasInstalled }
    },
    onSuccess: async ({ updated, wasInstalled }) => {
      const title = pickCommunityText(updated.name, i18n.language)
      push(
        sysToast(
          t(
            wasInstalled
              ? 'appearance.wallpaper.community.toastUpdated'
              : 'appearance.wallpaper.community.toastDownloaded',
            { name: title },
          ),
          'Success',
        ),
      )
      await invalidateWallpaperState()
    },
    onError: (e) => push(errorToast(e, 'downloadCommunityWallpaper')),
    onSettled: () => setDownloadingId(null),
  })

  const applyMutation = useMutation({
    mutationFn: async (item: CommunityWallpaper) => {
      await communityWallpaperApply(item.id)
      return item
    },
    onSuccess: async (item) => {
      const title = pickCommunityText(item.name, i18n.language)
      push(sysToast(t('appearance.wallpaper.community.toastApplied', { name: title }), 'Success'))
      await invalidateWallpaperState()
    },
    onError: (e) => push(errorToast(e, 'applyCommunityWallpaper')),
  })

  const removeMutation = useMutation({
    mutationFn: async (item: CommunityWallpaper) => {
      await communityWallpaperRemove(item.id)
      return item
    },
    onSuccess: async (item) => {
      const title = pickCommunityText(item.name, i18n.language)
      push(sysToast(t('appearance.wallpaper.community.toastRemoved', { name: title }), 'Info'))
      await invalidateWallpaperState()
    },
    onError: (e) => push(errorToast(e, 'removeCommunityWallpaper')),
  })

  const openAuthorMutation = useMutation({
    mutationFn: (id: string) => communityWallpaperOpenAuthor(id),
    onError: (e) => push(errorToast(e, 'openAuthorPage')),
  })

  const allItems = catalog.data?.items ?? EMPTY_ITEMS
  const counts = useMemo(() => {
    let images = 0
    let videos = 0
    for (const item of allItems) {
      if (item.mediaType === 'video') videos += 1
      else images += 1
    }
    return { all: allItems.length, images, videos }
  }, [allItems])

  const normalizedQuery = search.trim().toLocaleLowerCase()
  const filtered = useMemo(() => {
    return allItems.filter((item) => {
      if (typeFilter !== 'all' && item.mediaType !== typeFilter) return false
      if (!normalizedQuery) return true
      const title = pickCommunityText(item.name, i18n.language)
      const desc = pickCommunityText(item.description, i18n.language)
      const haystack = `${title} ${desc} ${item.authorName} ${item.id}`.toLocaleLowerCase()
      return haystack.includes(normalizedQuery)
    })
  }, [allItems, typeFilter, normalizedQuery, i18n.language])

  const selected = useMemo(() => {
    if (filtered.length === 0) return null
    if (selectedId) {
      const match = filtered.find((i) => i.id === selectedId)
      if (match) return match
    }
    return filtered.find((i) => i.active) ?? filtered[0]
  }, [filtered, selectedId])

  const hasActiveFilter = typeFilter !== 'all' || normalizedQuery.length > 0
  const clearFilters = () => {
    setTypeFilter('all')
    setSearch('')
  }

  const licenseLabel = (lic: string) =>
    lic === 'CC0-1.0'
      ? t('appearance.wallpaper.community.licenseCc0')
      : t('appearance.wallpaper.community.licenseCcBy')

  const typeLabel = (mediaType: string) =>
    mediaType === 'video'
      ? t('appearance.wallpaper.community.typeVideo')
      : t('appearance.wallpaper.community.typeImage')

  const busy =
    downloadMutation.isPending || applyMutation.isPending || removeMutation.isPending

  return (
    <FullscreenDialog
      open={open}
      onClose={onClose}
      title={t('appearance.wallpaper.community.title')}
    >
      <div className={s.shell}>
        <div className={hub.topRow}>
          <Button
            appearance="secondary"
            className={hub.solidBtn}
            icon={<ArrowLeftRegular />}
            onClick={onClose}
          >
            {t('appearance.wallpaper.community.back')}
          </Button>
          <div className={hub.topActions}>
            <Button
              appearance="secondary"
              className={hub.solidBtn}
              icon={refreshMutation.isPending ? <Spinner size="tiny" /> : <ArrowSyncRegular />}
              disabled={refreshMutation.isPending || catalog.isLoading}
              onClick={() => refreshMutation.mutate()}
            >
              {refreshMutation.isPending
                ? t('appearance.wallpaper.community.refreshing')
                : t('appearance.wallpaper.community.refresh')}
            </Button>
          </div>
        </div>

        <div className={s.headerCard}>
          <Body1>{t('appearance.wallpaper.community.subtitle')}</Body1>
        </div>

        <div className={hub.toolbar}>
          <SearchBox
            data-local-search=""
            className={mergeClasses('reemu-no-ring reemu-list-search', hub.searchBox)}
            appearance="filled-darker"
            value={search}
            placeholder={t('appearance.wallpaper.community.searchPlaceholder')}
            aria-label={t('appearance.wallpaper.community.searchPlaceholder')}
            onChange={(_, d) => setSearch(d.value)}
          />
          <div
            className={hub.scopeGroup}
            role="group"
            aria-label={t('appearance.wallpaper.community.filterTypeLabel')}
          >
            <Button
              appearance={typeFilter === 'all' ? 'primary' : 'secondary'}
              aria-pressed={typeFilter === 'all'}
              onClick={() => setTypeFilter('all')}
            >
              {t('appearance.wallpaper.community.filterAll', { count: counts.all })}
            </Button>
            <Button
              appearance={typeFilter === 'image' ? 'primary' : 'secondary'}
              aria-pressed={typeFilter === 'image'}
              onClick={() => setTypeFilter('image')}
            >
              {t('appearance.wallpaper.community.filterImages', { count: counts.images })}
            </Button>
            <Button
              appearance={typeFilter === 'video' ? 'primary' : 'secondary'}
              aria-pressed={typeFilter === 'video'}
              onClick={() => setTypeFilter('video')}
            >
              {t('appearance.wallpaper.community.filterVideos', { count: counts.videos })}
            </Button>
          </div>
          {hasActiveFilter && (
            <Button appearance="subtle" icon={<DismissRegular />} onClick={clearFilters}>
              {t('appearance.wallpaper.community.clearFilters')}
            </Button>
          )}
        </div>

        {catalog.isLoading ? (
          <div className={s.emptyWrap}>
            <LoadingState label={t('appearance.wallpaper.community.loading')} />
          </div>
        ) : catalog.isError ? (
          <div className={s.emptyWrap}>
            <EmptyState
              onCard
              icon={<ImageRegular />}
              title={t('appearance.wallpaper.community.errorTitle')}
              action={
                <Button appearance="primary" onClick={() => refreshMutation.mutate()}>
                  {t('appearance.wallpaper.community.refresh')}
                </Button>
              }
            >
              {t('appearance.wallpaper.community.errorBody')}
            </EmptyState>
          </div>
        ) : !catalog.data?.repoReady && allItems.length === 0 ? (
          <div className={s.emptyWrap}>
            <EmptyState
              onCard
              icon={<SparkleRegular />}
              title={t('appearance.wallpaper.community.preparingTitle')}
              action={
                <Button
                  appearance="secondary"
                  disabled={refreshMutation.isPending}
                  onClick={() => refreshMutation.mutate()}
                >
                  {t('appearance.wallpaper.community.refresh')}
                </Button>
              }
            >
              {t('appearance.wallpaper.community.preparingBody')}
            </EmptyState>
          </div>
        ) : filtered.length === 0 ? (
          <div className={s.emptyWrap}>
            <EmptyState
              onCard
              icon={<ImageRegular />}
              title={t('appearance.wallpaper.community.emptySearchTitle')}
              action={
                hasActiveFilter ? (
                  <Button appearance="secondary" onClick={clearFilters}>
                    {t('appearance.wallpaper.community.clearFilters')}
                  </Button>
                ) : undefined
              }
            >
              {t('appearance.wallpaper.community.emptySearchBody')}
            </EmptyState>
          </div>
        ) : (
          <>
            {selected && (
              <section
                className={s.detailPanel}
                data-testid="community-detail-panel"
                aria-label={pickCommunityText(selected.name, i18n.language)}
              >
                <div className={s.detailThumb} aria-hidden>
                  <CommunityThumb item={selected} imgClassName={s.thumbImg} />
                </div>
                <div className={s.detailMeta}>
                  <div className={s.detailTitleRow}>
                    <Subtitle1>{pickCommunityText(selected.name, i18n.language)}</Subtitle1>
                    {selected.active && (
                      <span className={mergeClasses(hub.surfacePill, s.brandPill)}>
                        <CheckmarkCircleFilled aria-hidden />
                        {t('appearance.wallpaper.community.inUse')}
                      </span>
                    )}
                    {selected.updateAvailable && (
                      <span className={mergeClasses(hub.surfacePill, s.brandPill)}>
                        <ArrowCircleUpRegular aria-hidden />
                        {t('appearance.wallpaper.community.updateBadge')}
                      </span>
                    )}
                    {selected.removedFromIndex && (
                      <span className={hub.surfacePill}>
                        {t('appearance.wallpaper.community.removedBadge')}
                      </span>
                    )}
                  </div>

                  {pickCommunityText(selected.description, i18n.language) && (
                    <Body1 className={s.description}>
                      {pickCommunityText(selected.description, i18n.language)}
                    </Body1>
                  )}

                  <div className={s.pillRow}>
                    <span className={hub.surfacePill}>{typeLabel(selected.mediaType)}</span>
                    <span className={hub.surfacePill}>{licenseLabel(selected.license)}</span>
                    <span className={hub.surfacePill}>
                      {formatBytes(selected.sizeBytes, i18n.language)}
                    </span>
                    {selected.width && selected.height && (
                      <span className={hub.surfacePill}>
                        {t('appearance.wallpaper.community.dimensions', {
                          width: selected.width,
                          height: selected.height,
                        })}
                      </span>
                    )}
                    {selected.durationSecs && (
                      <span className={hub.surfacePill}>
                        {t('appearance.wallpaper.community.durationSecs', {
                          seconds: selected.durationSecs,
                        })}
                      </span>
                    )}
                    <span className={hub.surfacePill}>
                      {t('appearance.wallpaper.community.versionTag', {
                        version: selected.version,
                      })}
                    </span>
                    <Caption1 className={s.authorText}>
                      {t('appearance.wallpaper.community.byAuthor', {
                        author: selected.authorName,
                      })}
                    </Caption1>
                  </div>

                  {selected.removedFromIndex && (
                    <Caption1 className={s.removedNotice}>
                      {t('appearance.wallpaper.community.removedHint')}
                    </Caption1>
                  )}

                  <div className={s.actionsRow}>
                    {selected.installedVersion == null && (
                      <Button
                        appearance="primary"
                        icon={
                          downloadingId === selected.id ? (
                            <Spinner size="tiny" />
                          ) : (
                            <ArrowDownloadRegular />
                          )
                        }
                        disabled={busy}
                        onClick={() => downloadMutation.mutate(selected)}
                      >
                        {downloadingId === selected.id
                          ? t('appearance.wallpaper.community.downloading')
                          : t('appearance.wallpaper.community.download')}
                      </Button>
                    )}

                    {selected.installedVersion != null && selected.updateAvailable && (
                      <Button
                        appearance="primary"
                        icon={
                          downloadingId === selected.id ? (
                            <Spinner size="tiny" />
                          ) : (
                            <ArrowCircleUpRegular />
                          )
                        }
                        disabled={busy}
                        onClick={() => downloadMutation.mutate(selected)}
                      >
                        {downloadingId === selected.id
                          ? t('appearance.wallpaper.community.updating')
                          : t('appearance.wallpaper.community.update')}
                      </Button>
                    )}

                    {selected.installedVersion != null && !selected.active && (
                      <Button
                        appearance={selected.updateAvailable ? 'secondary' : 'primary'}
                        disabled={busy}
                        onClick={() => applyMutation.mutate(selected)}
                      >
                        {t('appearance.wallpaper.community.apply')}
                      </Button>
                    )}

                    {selected.installedVersion != null && selected.active && (
                      <Button
                        appearance="secondary"
                        icon={<CheckmarkCircleFilled />}
                        disabled
                        data-testid="community-in-use"
                      >
                        {t('appearance.wallpaper.community.inUse')}
                      </Button>
                    )}

                    {selected.installedVersion != null && (
                      <Button
                        appearance="secondary"
                        icon={<DeleteRegular />}
                        disabled={busy}
                        onClick={() => removeMutation.mutate(selected)}
                      >
                        {t('appearance.wallpaper.community.remove')}
                      </Button>
                    )}

                    {selected.authorUrl && (
                      <Button
                        appearance="subtle"
                        icon={<OpenRegular />}
                        disabled={openAuthorMutation.isPending}
                        onClick={() => openAuthorMutation.mutate(selected.id)}
                      >
                        {t('appearance.wallpaper.community.openAuthor')}
                      </Button>
                    )}
                  </div>
                </div>
              </section>
            )}

            <div className={s.grid}>
              {filtered.map((item) => {
                const title = pickCommunityText(item.name, i18n.language)
                const typeText = typeLabel(item.mediaType)
                const licenseText = licenseLabel(item.license)
                const authorText = t('appearance.wallpaper.community.byAuthor', {
                  author: item.authorName,
                })
                const isSelected = selected?.id === item.id
                return (
                  <button
                    key={item.id}
                    type="button"
                    data-testid={`community-card-${item.id}`}
                    className={mergeClasses(
                      hub.interactiveCard,
                      s.card,
                      isSelected && s.cardSelected,
                    )}
                    aria-pressed={isSelected}
                    aria-label={t('appearance.wallpaper.community.cardAria', {
                      name: title,
                      type: typeText,
                      author: authorText,
                      license: licenseText,
                    })}
                    onClick={() => setSelectedId(item.id)}
                  >
                    <span className={s.thumbWrap} aria-hidden>
                      <CommunityThumb item={item} imgClassName={s.thumbImg} />
                    </span>
                    <span className={s.cardTitleLine}>
                      <Text className={s.cardTitleText}>{title}</Text>
                      {item.active && (
                        <CheckmarkCircleFilled className={s.activeIcon} aria-hidden />
                      )}
                    </span>
                    <Caption1 className={s.authorText}>{authorText}</Caption1>
                    <span className={s.pillRow}>
                      <span className={hub.surfacePill}>{typeText}</span>
                      <span className={hub.surfacePill}>{licenseText}</span>
                      <span className={hub.surfacePill}>
                        {formatBytes(item.sizeBytes, i18n.language)}
                      </span>
                      {item.updateAvailable ? (
                        <span className={mergeClasses(hub.surfacePill, s.brandPill)}>
                          {t('appearance.wallpaper.community.updateBadge')}
                        </span>
                      ) : item.installedVersion != null ? (
                        <span className={hub.surfacePill}>
                          {t(
                            item.active
                              ? 'appearance.wallpaper.community.inUse'
                              : 'appearance.wallpaper.community.downloadedBadge',
                          )}
                        </span>
                      ) : null}
                    </span>
                  </button>
                )
              })}
            </div>
          </>
        )}
      </div>
    </FullscreenDialog>
  )
}

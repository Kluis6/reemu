import {
  Badge,
  Body1,
  Body1Strong,
  Button,
  Caption1,
  Input,
  MessageBar,
  MessageBarBody,
  SearchBox,
  Spinner,
  makeStyles,
  tokens,
  mergeClasses,
} from '@fluentui/react-components'
import {
  AddRegular,
  ArrowClockwiseRegular,
  ArrowUploadRegular,
  DeleteRegular,
  EyeOffRegular,
  EyeRegular,
  FolderAddRegular,
  LinkDismissRegular,
  LinkRegular,
  PlayRegular,
  SearchRegular,
} from '@fluentui/react-icons'
import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { LoadingState } from '../../components/EmptyState'
import { BlockGroup, SelectBlock, ToggleBlock } from '../../components/SettingBlock'
import {
  type ExternalCatalogHitDto,
  type ExternalGamesStateDto,
  type ExternalInstalledGameDto,
  externalGamesAddCustom,
  externalGamesAddGameDir,
  externalGamesAddScreenshotDir,
  externalGamesLaunch,
  externalGamesRemoveCustom,
  externalGamesRemoveGameDir,
  externalGamesRemoveScreenshotDir,
  externalGamesRescan,
  externalGamesSearchCatalog,
  externalGamesSetIgnored,
  externalGamesSetLink,
  externalGamesSetPrefs,
  externalGamesSetScreenshotPrefs,
  externalGamesState,
  externalGamesUploadScreenshot,
  onExternalGamesChanged,
  pickFolder,
  pickPcExecutable,
} from '../../lib/tauri'
import { errorToast, sysToast } from '../../lib/toast'
import { useToastStore } from '../../stores/useToastStore'
import { PcCloudSavesSection } from './PcCloudSavesSection'
import { RetroArchSyncSection } from './RetroArchSyncSection'

const MIN_STABLE_CHOICES = [15, 30, 60, 120] as const

const useStyles = makeStyles({
  root: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalL,
  },
  statusCard: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXS,
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    border: '1px solid var(--reemuControlBorder)',
  },
  statusHeader: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    flexWrap: 'wrap',
  },
  toolbar: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    flexWrap: 'wrap',
  },
  search: {
    flex: '1 1 240px',
    minWidth: '200px',
  },
  list: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
  },
  gameCard: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    border: '1px solid var(--reemuControlBorder)',
  },
  gameRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    flexWrap: 'wrap',
  },
  gameMeta: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
    minWidth: 0,
    flex: '1 1 240px',
  },
  badges: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalXS,
    flexWrap: 'wrap',
  },
  actions: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalXS,
    flexWrap: 'wrap',
  },
  muted: {
    color: tokens.colorNeutralForeground2,
  },
  linkPanel: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface2)',
    border: '1px solid var(--reemuControlBorder)',
  },
  linkSearchRow: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    flexWrap: 'wrap',
  },
  linkInput: {
    flex: '1 1 220px',
  },
  hitRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    padding: `${tokens.spacingVerticalXS} ${tokens.spacingHorizontalS}`,
    borderRadius: tokens.borderRadiusSmall,
    backgroundColor: 'var(--reemuSurface3)',
  },
})

export function SettingsPcGames() {
  const { t } = useTranslation()
  const s = useStyles()
  const push = useToastStore((st) => st.push)

  const [state, setState] = useState<ExternalGamesStateDto | null>(null)
  const [loading, setLoading] = useState(true)
  const [busyPrefs, setBusyPrefs] = useState(false)
  const [uploadingShot, setUploadingShot] = useState<string | null>(null)
  const [rescanning, setRescanning] = useState(false)
  const [filter, setFilter] = useState('')

  // Estado do painel inline de vínculo com o catálogo do Alvanista.
  const [linkingKey, setLinkingKey] = useState<string | null>(null)
  const [catalogQuery, setCatalogQuery] = useState('')
  const [catalogHits, setCatalogHits] = useState<ExternalCatalogHitDto[]>([])
  const [searchingCatalog, setSearchingCatalog] = useState(false)
  const [catalogError, setCatalogError] = useState<string | null>(null)
  const [hasSearched, setHasSearched] = useState(false)

  useEffect(() => {
    let active = true
    externalGamesState()
      .then((dto) => {
        if (active) setState(dto)
      })
      .catch((err) => {
        if (active) push(errorToast(err, 'saveChanges'))
      })
      .finally(() => {
        if (active) setLoading(false)
      })

    const unlisten = onExternalGamesChanged((dto) => {
      if (active) setState(dto)
    })
    return () => {
      active = false
      unlisten()
    }
  }, [push])

  const filteredGames = useMemo(() => {
    const games = state?.games ?? []
    const needle = filter.trim().toLowerCase()
    if (!needle) return games
    return games.filter(
      (g) =>
        g.title.toLowerCase().includes(needle) ||
        (g.alvanistaTitle?.toLowerCase().includes(needle) ?? false) ||
        g.store.toLowerCase().includes(needle),
    )
  }, [state?.games, filter])

  if (loading || !state) return <LoadingState />

  const { prefs, running, pendingTitle, games, recentScreenshots } = state

  const updateScreenshotPrefs = async (next: {
    watchScreenshots?: boolean
    autoUploadScreenshots?: boolean
  }) => {
    setBusyPrefs(true)
    try {
      const dto = await externalGamesSetScreenshotPrefs(
        next.watchScreenshots ?? prefs.watchScreenshots,
        next.autoUploadScreenshots ?? prefs.autoUploadScreenshots,
      )
      setState(dto)
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    } finally {
      setBusyPrefs(false)
    }
  }

  const handleAddScreenshotDir = async () => {
    try {
      const dir = await pickFolder(t('pcGames.pickScreenshotDirTitle'))
      if (!dir) return
      const dto = await externalGamesAddScreenshotDir(dir)
      setState(dto)
      push(sysToast(t('pcGames.screenshotDirAdded')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleRemoveScreenshotDir = async (dir: string) => {
    try {
      const dto = await externalGamesRemoveScreenshotDir(dir)
      setState(dto)
      push(sysToast(t('pcGames.screenshotDirRemoved')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleUploadScreenshot = async (path: string) => {
    setUploadingShot(path)
    try {
      const dto = await externalGamesUploadScreenshot(path)
      setState(dto)
      push(sysToast(t('pcGames.screenshotUploadedToast')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    } finally {
      setUploadingShot(null)
    }
  }

  const updatePrefs = async (next: {
    enabled?: boolean
    autoCheckin?: boolean
    minStableSecs?: number
    showInLibrary?: boolean
    sharePresence?: boolean
    autoLinkCatalog?: boolean
  }) => {
    setBusyPrefs(true)
    try {
      const dto = await externalGamesSetPrefs(
        next.enabled ?? prefs.enabled,
        next.autoCheckin ?? prefs.autoCheckin,
        next.minStableSecs ?? prefs.minStableSecs,
        next.showInLibrary ?? prefs.showInLibrary,
        next.sharePresence ?? prefs.sharePresence,
        next.autoLinkCatalog ?? prefs.autoLinkCatalog,
      )
      setState(dto)
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    } finally {
      setBusyPrefs(false)
    }
  }

  const handleLaunch = async (game: ExternalInstalledGameDto) => {
    try {
      await externalGamesLaunch(game.key)
      push(sysToast(t('pcGames.launchingToast', { title: game.alvanistaTitle ?? game.title })))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleRescan = async () => {
    setRescanning(true)
    try {
      const dto = await externalGamesRescan()
      setState(dto)
      push(sysToast(t('pcGames.rescanDone')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    } finally {
      setRescanning(false)
    }
  }

  const handleAddCustom = async () => {
    try {
      const path = await pickPcExecutable()
      if (!path) return
      const dto = await externalGamesAddCustom(path)
      setState(dto)
      push(sysToast(t('pcGames.customAdded')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleAddGameDir = async () => {
    try {
      const dir = await pickFolder(t('pcGames.pickGameDirTitle'))
      if (!dir) return
      const dto = await externalGamesAddGameDir(dir)
      setState(dto)
      push(sysToast(t('pcGames.gameDirAdded')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleRemoveGameDir = async (dir: string) => {
    try {
      const dto = await externalGamesRemoveGameDir(dir)
      setState(dto)
      push(sysToast(t('pcGames.gameDirRemoved')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleRemoveCustom = async (key: string) => {
    try {
      const dto = await externalGamesRemoveCustom(key)
      setState(dto)
      push(sysToast(t('pcGames.customRemoved')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleToggleIgnore = async (game: ExternalInstalledGameDto) => {
    try {
      const dto = await externalGamesSetIgnored(game.key, !game.ignored)
      setState(dto)
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const openLinkPanel = (game: ExternalInstalledGameDto) => {
    setLinkingKey(game.key)
    setCatalogQuery(game.title)
    setCatalogHits([])
    setCatalogError(null)
    setHasSearched(false)
  }

  const runCatalogSearch = async (queryOverride?: string) => {
    const q = (queryOverride ?? catalogQuery).trim()
    if (!q) return
    setSearchingCatalog(true)
    setCatalogError(null)
    setHasSearched(true)
    try {
      const hits = await externalGamesSearchCatalog(q)
      setCatalogHits(hits)
    } catch {
      setCatalogHits([])
      setCatalogError(t('pcGames.linkSearchError'))
    } finally {
      setSearchingCatalog(false)
    }
  }

  const handleChooseHit = async (key: string, hit: ExternalCatalogHitDto) => {
    try {
      const dto = await externalGamesSetLink(key, hit.gameId, hit.title, hit.cover)
      setState(dto)
      setLinkingKey(null)
      push(sysToast(t('pcGames.linkSaved')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleUnlink = async (key: string) => {
    try {
      const dto = await externalGamesSetLink(key, null, null, null)
      setState(dto)
      push(sysToast(t('pcGames.linkCleared')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const minStableOptions = MIN_STABLE_CHOICES.map((sec) => ({
    value: String(sec),
    label: t('pcGames.minStableSeconds', { seconds: sec }),
  }))

  return (
    <div className={s.root}>
      <BlockGroup title={t('pcGames.statusTitle')}>
        <div className={s.statusCard}>
          <div className={s.statusHeader}>
            {!prefs.enabled ? (
              <Body1 className={s.muted}>{t('pcGames.statusDisabled')}</Body1>
            ) : running ? (
              <>
                <Body1Strong>{t('pcGames.statusPlaying', { title: running.title })}</Body1Strong>
                <div className={s.badges}>
                  <Badge appearance="filled" color="success">
                    {t('pcGames.runningBadge')}
                  </Badge>
                  <Badge appearance="tint" color="informative">
                    {t(`pcGames.store.${running.store}`)}
                  </Badge>
                  {running.gameId && (
                    <Badge appearance="outline" color="brand">
                      {t('pcGames.statusLinkedBadge', {
                        title: running.alvanistaTitle ?? running.title,
                      })}
                    </Badge>
                  )}
                </div>
              </>
            ) : pendingTitle ? (
              <Body1>{t('pcGames.statusPending', { title: pendingTitle })}</Body1>
            ) : (
              <Body1 className={s.muted}>{t('pcGames.statusIdle')}</Body1>
            )}
          </div>
          {prefs.enabled && running && !running.gameId && (
            <Caption1 className={s.muted}>{t('pcGames.statusUnlinkedHint')}</Caption1>
          )}
        </div>
      </BlockGroup>

      <BlockGroup title={t('pcGames.groupTitle')}>
        <ToggleBlock
          label={t('pcGames.enableLabel')}
          description={t('pcGames.enableDesc')}
          checked={prefs.enabled}
          busy={busyPrefs}
          onChange={(enabled) => updatePrefs({ enabled })}
        />
        <ToggleBlock
          label={t('pcGames.showInLibraryLabel')}
          description={t('pcGames.showInLibraryDesc')}
          checked={prefs.showInLibrary ?? true}
          disabled={!prefs.enabled}
          busy={busyPrefs}
          onChange={(showInLibrary) => updatePrefs({ showInLibrary })}
        />
        <ToggleBlock
          label={t('pcGames.sharePresenceLabel')}
          description={t('pcGames.sharePresenceDesc')}
          checked={prefs.sharePresence}
          disabled={!prefs.enabled}
          busy={busyPrefs}
          onChange={(sharePresence) => updatePrefs({ sharePresence })}
        />
        <ToggleBlock
          label={t('pcGames.autoLinkCatalogLabel')}
          description={t('pcGames.autoLinkCatalogDesc')}
          checked={prefs.autoLinkCatalog}
          disabled={!prefs.enabled}
          busy={busyPrefs}
          onChange={(autoLinkCatalog) => updatePrefs({ autoLinkCatalog })}
        />
        <ToggleBlock
          label={t('pcGames.autoCheckinLabel')}
          description={t('pcGames.autoCheckinDesc')}
          checked={prefs.autoCheckin}
          disabled={!prefs.enabled}
          busy={busyPrefs}
          onChange={(autoCheckin) => updatePrefs({ autoCheckin })}
        />
        <SelectBlock
          label={t('pcGames.minStableLabel')}
          description={t('pcGames.minStableDesc')}
          value={String(prefs.minStableSecs)}
          options={minStableOptions}
          disabled={!prefs.enabled || busyPrefs}
          onChange={(v) => updatePrefs({ minStableSecs: Number(v) })}
        />
      </BlockGroup>

      <BlockGroup title={t('pcGames.screenshotsGroupTitle')}>
        <ToggleBlock
          label={t('pcGames.watchScreenshotsLabel')}
          description={t('pcGames.watchScreenshotsDesc')}
          checked={prefs.watchScreenshots}
          disabled={!prefs.enabled}
          busy={busyPrefs}
          onChange={(watchScreenshots) => updateScreenshotPrefs({ watchScreenshots })}
        />
        <ToggleBlock
          label={t('pcGames.autoUploadScreenshotsLabel')}
          description={t('pcGames.autoUploadScreenshotsDesc')}
          checked={prefs.autoUploadScreenshots}
          disabled={!prefs.enabled || !prefs.watchScreenshots}
          busy={busyPrefs}
          onChange={(autoUploadScreenshots) => updateScreenshotPrefs({ autoUploadScreenshots })}
        />

        <div className={s.statusCard}>
          <div className={s.statusHeader}>
            <div className={s.gameMeta}>
              <Body1Strong>{t('pcGames.extraDirsTitle')}</Body1Strong>
              <Caption1 className={s.muted}>{t('pcGames.extraDirsHint')}</Caption1>
            </div>
            <Button
              size="small"
              icon={<FolderAddRegular />}
              disabled={!prefs.enabled || !prefs.watchScreenshots}
              onClick={handleAddScreenshotDir}
            >
              {t('pcGames.addScreenshotDir')}
            </Button>
          </div>
          {prefs.extraScreenshotDirs.length > 0 && (
            <div className={s.list}>
              {prefs.extraScreenshotDirs.map((dir) => (
                <div key={dir} className={s.hitRow}>
                  <Caption1>{dir}</Caption1>
                  <Button
                    size="small"
                    appearance="subtle"
                    icon={<DeleteRegular />}
                    onClick={() => handleRemoveScreenshotDir(dir)}
                  >
                    {t('pcGames.removeCustomAction')}
                  </Button>
                </div>
              ))}
            </div>
          )}
        </div>

        {recentScreenshots.length > 0 && (
          <div className={s.statusCard}>
            <Body1Strong>
              {t('pcGames.recentScreenshotsTitle', { count: recentScreenshots.length })}
            </Body1Strong>
            <div className={s.list}>
              {recentScreenshots.map((shot) => {
                const statusColor =
                  shot.status === 'uploaded'
                    ? 'success'
                    : shot.status === 'error'
                      ? 'danger'
                      : shot.status === 'unlinked'
                        ? 'warning'
                        : 'informative'
                const statusKey =
                  shot.status === 'uploaded' ||
                  shot.status === 'detected' ||
                  shot.status === 'unlinked' ||
                  shot.status === 'error'
                    ? shot.status
                    : 'detected'
                return (
                  <div key={shot.path} className={s.hitRow}>
                    <div className={s.gameMeta}>
                      <div className={s.badges}>
                        <Body1Strong>{shot.fileName}</Body1Strong>
                        <Badge appearance="tint" color="informative">
                          {t(`pcGames.screenshotSource.${shot.source}`)}
                        </Badge>
                        <Badge appearance="outline" color={statusColor}>
                          {t(`pcGames.screenshotStatus.${statusKey}`)}
                        </Badge>
                      </div>
                      <Caption1 className={s.muted}>{shot.gameTitle}</Caption1>
                    </div>
                    {shot.status !== 'uploaded' && (
                      <Button
                        size="small"
                        appearance="primary"
                        icon={<ArrowUploadRegular />}
                        disabled={uploadingShot === shot.path}
                        onClick={() => void handleUploadScreenshot(shot.path)}
                      >
                        {t('pcGames.screenshotUploadAction')}
                      </Button>
                    )}
                  </div>
                )
              })}
            </div>
          </div>
        )}
      </BlockGroup>

      <PcCloudSavesSection />

      <RetroArchSyncSection />

      <BlockGroup title={t('pcGames.gamesGroupTitle', { count: games.length })}>
        <div className={s.toolbar}>
          <SearchBox
            className={mergeClasses('reemu-no-ring reemu-list-search', s.search)}
            data-local-search=""
            placeholder={t('pcGames.searchPlaceholder')}
            value={filter}
            onChange={(_, d) => setFilter(d.value)}
          />
          <Button
            icon={<ArrowClockwiseRegular />}
            disabled={rescanning}
            onClick={handleRescan}
          >
            {t('pcGames.rescan')}
          </Button>
          <Button icon={<FolderAddRegular />} onClick={handleAddGameDir}>
            {t('pcGames.addGameDir')}
          </Button>
          <Button appearance="primary" icon={<AddRegular />} onClick={handleAddCustom}>
            {t('pcGames.addCustom')}
          </Button>
        </div>

        {(prefs.extraGameDirs?.length ?? 0) > 0 && (
          <div className={s.statusCard}>
            <div className={s.gameMeta}>
              <Body1Strong>{t('pcGames.localGameDirsTitle')}</Body1Strong>
              <Caption1 className={s.muted}>{t('pcGames.localGameDirsHint')}</Caption1>
            </div>
            <div className={s.list}>
              {prefs.extraGameDirs.map((dir) => (
                <div key={dir} className={s.hitRow}>
                  <Caption1>{dir}</Caption1>
                  <Button
                    size="small"
                    appearance="subtle"
                    icon={<DeleteRegular />}
                    onClick={() => void handleRemoveGameDir(dir)}
                  >
                    {t('pcGames.removeCustomAction')}
                  </Button>
                </div>
              ))}
            </div>
          </div>
        )}

        {games.length === 0 ? (
          <Body1 className={s.muted}>{t('pcGames.empty')}</Body1>
        ) : filteredGames.length === 0 ? (
          <Body1 className={s.muted}>{t('pcGames.emptyFiltered')}</Body1>
        ) : (
          <div className={s.list}>
            {filteredGames.map((game) => {
              const isLinking = linkingKey === game.key
              return (
                <div key={game.key} className={s.gameCard}>
                  <div className={s.gameRow}>
                    <div className={s.gameMeta}>
                      <div className={s.badges}>
                        <Body1Strong>{game.title}</Body1Strong>
                        <Badge appearance="tint" color="informative">
                          {t(`pcGames.store.${game.store}`)}
                        </Badge>
                        {game.running && (
                          <Badge appearance="filled" color="success">
                            {t('pcGames.runningBadge')}
                          </Badge>
                        )}
                        {game.ignored && (
                          <Badge appearance="outline" color="subtle">
                            {t('pcGames.ignoredBadge')}
                          </Badge>
                        )}
                      </div>
                      <Caption1 className={s.muted}>
                        {game.gameId
                          ? t(game.autoMatched ? 'pcGames.linkedAuto' : 'pcGames.linkedManual', {
                              title: game.alvanistaTitle ?? game.title,
                            })
                          : t('pcGames.unlinked')}
                      </Caption1>
                    </div>

                    <div className={s.actions}>
                      {game.launchable && !game.running && (
                        <Button
                          size="small"
                          appearance="primary"
                          icon={<PlayRegular />}
                          onClick={() => void handleLaunch(game)}
                        >
                          {t('pcGames.launchAction')}
                        </Button>
                      )}
                      <Button
                        size="small"
                        icon={<LinkRegular />}
                        onClick={() => openLinkPanel(game)}
                      >
                        {game.gameId ? t('pcGames.changeLinkAction') : t('pcGames.linkAction')}
                      </Button>
                      {game.gameId && (
                        <Button
                          size="small"
                          appearance="subtle"
                          icon={<LinkDismissRegular />}
                          onClick={() => handleUnlink(game.key)}
                        >
                          {t('pcGames.unlinkAction')}
                        </Button>
                      )}
                      <Button
                        size="small"
                        appearance="subtle"
                        icon={game.ignored ? <EyeRegular /> : <EyeOffRegular />}
                        onClick={() => handleToggleIgnore(game)}
                      >
                        {game.ignored ? t('pcGames.unignoreAction') : t('pcGames.ignoreAction')}
                      </Button>
                      {game.isCustom && (
                        <Button
                          size="small"
                          appearance="subtle"
                          icon={<DeleteRegular />}
                          onClick={() => handleRemoveCustom(game.key)}
                        >
                          {t('pcGames.removeCustomAction')}
                        </Button>
                      )}
                    </div>
                  </div>

                  {isLinking && (
                    <div className={s.linkPanel}>
                      <Body1Strong>
                        {t('pcGames.linkPanelTitle', { title: game.title })}
                      </Body1Strong>
                      <div className={s.linkSearchRow}>
                        <Input
                          className={s.linkInput}
                          placeholder={t('pcGames.linkSearchPlaceholder')}
                          value={catalogQuery}
                          onChange={(_, d) => setCatalogQuery(d.value)}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter') {
                              e.preventDefault()
                              void runCatalogSearch()
                            }
                          }}
                        />
                        <Button
                          appearance="primary"
                          icon={<SearchRegular />}
                          disabled={searchingCatalog}
                          onClick={() => void runCatalogSearch()}
                        >
                          {t('pcGames.linkSearchAction')}
                        </Button>
                        <Button appearance="subtle" onClick={() => setLinkingKey(null)}>
                          {t('pcGames.linkCancel')}
                        </Button>
                      </div>

                      {searchingCatalog && <Spinner size="tiny" label={t('pcGames.linkSearching')} />}
                      {catalogError && (
                        <MessageBar intent="warning">
                          <MessageBarBody>{catalogError}</MessageBarBody>
                        </MessageBar>
                      )}
                      {!searchingCatalog && !catalogError && hasSearched && catalogHits.length === 0 && (
                        <Caption1 className={s.muted}>{t('pcGames.linkNoResults')}</Caption1>
                      )}
                      {catalogHits.map((hit) => (
                        <div key={hit.gameId} className={s.hitRow}>
                          <div className={s.gameMeta}>
                            <Body1Strong>{hit.title}</Body1Strong>
                            {hit.releaseDate && (
                              <Caption1 className={s.muted}>{hit.releaseDate}</Caption1>
                            )}
                          </div>
                          <Button
                            size="small"
                            appearance="primary"
                            onClick={() => void handleChooseHit(game.key, hit)}
                          >
                            {t('pcGames.linkChoose')}
                          </Button>
                        </div>
                      ))}
                    </div>
                  )}
                </div>
              )
            })}
          </div>
        )}
      </BlockGroup>
    </div>
  )
}

import {
  Badge,
  Body1,
  Body1Strong,
  Button,
  Caption1,
  Checkbox,
  Input,
  MessageBar,
  MessageBarBody,
  Spinner,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowClockwiseRegular,
  ArrowSyncRegular,
  HistoryRegular,
  SearchRegular,
} from '@fluentui/react-icons'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { BlockGroup, ToggleBlock } from '../../components/SettingBlock'
import {
  type PcSaveGameView,
  type PcSaveSnapshotRow,
  type PcSavesStatusDto,
  onPcSavesEvent,
  pcSavesList,
  pcSavesPickManifest,
  pcSavesRescan,
  pcSavesResolveConflict,
  pcSavesRestore,
  pcSavesSearchManifest,
  pcSavesSetEnabled,
  pcSavesSetIncludeConfig,
  pcSavesSnapshots,
  pcSavesStart,
  pcSavesStatus,
  pcSavesStop,
  pcSavesSyncNow,
} from '../../lib/tauri'
import { errorToast, sysToast } from '../../lib/toast'
import { useToastStore } from '../../stores/useToastStore'
import { formatBytes } from './syncFormat'

const useStyles = makeStyles({
  stack: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
  },
  toolbar: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    flexWrap: 'wrap',
  },
  card: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    border: '1px solid var(--reemuControlBorder)',
  },
  row: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    flexWrap: 'wrap',
  },
  meta: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
    minWidth: 0,
    flex: '1 1 220px',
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
  subPanel: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXS,
    padding: tokens.spacingHorizontalM,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface2)',
    border: '1px solid var(--reemuControlBorder)',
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

function statusColor(kind: PcSaveGameView['status']['kind']) {
  switch (kind) {
    case 'up_to_date':
      return 'success' as const
    case 'conflict':
    case 'behind':
    case 'too_large':
      return 'danger' as const
    case 'waiting':
    case 'no_match':
      return 'warning' as const
    case 'uploading':
    case 'downloading':
      return 'brand' as const
    default:
      return 'subtle' as const
  }
}

export function PcCloudSavesSection() {
  const { t, i18n } = useTranslation()
  const s = useStyles()
  const push = useToastStore((st) => st.push)

  const [status, setStatus] = useState<PcSavesStatusDto | null>(null)
  const [games, setGames] = useState<PcSaveGameView[]>([])
  const [busyToggle, setBusyToggle] = useState(false)
  const [busyAction, setBusyAction] = useState(false)

  // Painel de versões / restauração por jogo.
  const [versionsKey, setVersionsKey] = useState<string | null>(null)
  const [versions, setVersions] = useState<PcSaveSnapshotRow[]>([])
  const [loadingVersions, setLoadingVersions] = useState(false)

  // Painel de busca no manifesto Ludusavi para jogos `no_match`.
  const [manifestKey, setManifestKey] = useState<string | null>(null)
  const [manifestQuery, setManifestQuery] = useState('')
  const [manifestHits, setManifestHits] = useState<string[]>([])

  useEffect(() => {
    let active = true
    pcSavesStatus()
      .then(async (st) => {
        if (!active) return
        setStatus(st)
        if (st.running) {
          const list = await pcSavesList()
          if (active) setGames(list)
        }
      })
      .catch(() => {
        // Silencioso se o comando não estiver disponível em testes isolados.
      })

    const unlisten = onPcSavesEvent((ev) => {
      if (!active) return
      if (ev.type === 'games') {
        setGames(ev.games)
      }
    })
    return () => {
      active = false
      unlisten()
    }
  }, [])

  if (!status) return null

  const handleToggle = async (on: boolean) => {
    setBusyToggle(true)
    try {
      const next = on ? await pcSavesStart() : await pcSavesStop()
      setStatus(next)
      if (next.running) {
        const list = await pcSavesList()
        setGames(list)
      } else {
        setGames([])
      }
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    } finally {
      setBusyToggle(false)
    }
  }

  const handleSyncNow = async () => {
    setBusyAction(true)
    try {
      await pcSavesSyncNow()
      push(sysToast(t('pcGames.cloudSaves.syncStarted')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    } finally {
      setBusyAction(false)
    }
  }

  const handleRescan = async () => {
    setBusyAction(true)
    try {
      const list = await pcSavesRescan()
      setGames(list)
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    } finally {
      setBusyAction(false)
    }
  }

  const handleResolveConflict = async (key: string, keepCloud: boolean) => {
    try {
      await pcSavesResolveConflict(key, keepCloud)
      push(sysToast(t('pcGames.cloudSaves.conflictResolved')))
      setGames(await pcSavesList())
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const openVersions = async (key: string) => {
    setVersionsKey(key)
    setLoadingVersions(true)
    try {
      setVersions(await pcSavesSnapshots(key))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
      setVersions([])
    } finally {
      setLoadingVersions(false)
    }
  }

  const handleRestore = async (key: string, versionId: string) => {
    try {
      await pcSavesRestore(key, versionId)
      push(sysToast(t('pcGames.cloudSaves.restoredToast')))
      setVersionsKey(null)
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const runManifestSearch = async () => {
    const q = manifestQuery.trim()
    if (!q) return
    try {
      setManifestHits(await pcSavesSearchManifest(q))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handlePickManifest = async (game: PcSaveGameView, name: string) => {
    try {
      await pcSavesPickManifest(game.store, game.store_id, name)
      push(sysToast(t('pcGames.cloudSaves.manifestSaved')))
      setManifestKey(null)
      setGames(await pcSavesRescan())
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  return (
    <BlockGroup title={t('pcGames.cloudSaves.groupTitle')}>
      {status.companionRunning && (
        <MessageBar intent="warning">
          <MessageBarBody>{t('pcGames.cloudSaves.companionWarning')}</MessageBarBody>
        </MessageBar>
      )}
      {!status.hasSyncToken && (
        <MessageBar intent="info">
          <MessageBarBody>{t('pcGames.cloudSaves.needsSyncHint')}</MessageBarBody>
        </MessageBar>
      )}
      {status.paused && (
        <MessageBar intent="warning">
          <MessageBarBody>
            {t('pcGames.cloudSaves.pausedBanner', { reason: status.paused })}
          </MessageBarBody>
        </MessageBar>
      )}

      <ToggleBlock
        label={t('pcGames.cloudSaves.enableLabel')}
        description={t('pcGames.cloudSaves.enableDesc')}
        checked={status.running}
        disabled={!status.hasSyncToken && !status.running}
        busy={busyToggle}
        onChange={handleToggle}
      />

      {status.running && (
        <div className={s.stack}>
          <div className={s.toolbar}>
            <Button
              appearance="primary"
              icon={<ArrowSyncRegular />}
              disabled={busyAction}
              onClick={handleSyncNow}
            >
              {t('pcGames.cloudSaves.syncNow')}
            </Button>
            <Button
              icon={<ArrowClockwiseRegular />}
              disabled={busyAction}
              onClick={handleRescan}
            >
              {t('pcGames.cloudSaves.rescan')}
            </Button>
          </div>

          {games.length === 0 ? (
            <Body1 className={s.muted}>{t('pcGames.cloudSaves.empty')}</Body1>
          ) : (
            games.map((game) => (
              <div key={game.key} className={s.card}>
                <div className={s.row}>
                  <div className={s.meta}>
                    <div className={s.badges}>
                      <Body1Strong>{game.title}</Body1Strong>
                      <Badge appearance="tint" color="informative">
                        {game.store.toUpperCase()}
                      </Badge>
                      <Badge appearance="outline" color={statusColor(game.status.kind)}>
                        {t(`pcGames.cloudSaves.status.${game.status.kind}`)}
                      </Badge>
                    </div>
                    <Caption1 className={s.muted}>
                      {formatBytes(game.total_bytes, i18n.language)} ·{' '}
                      {t('pcGames.cloudSaves.snapshotsCount', { count: game.snapshot_count })}
                    </Caption1>
                  </div>

                  <div className={s.actions}>
                    <Checkbox
                      label={t('pcGames.cloudSaves.gameEnabled')}
                      checked={game.enabled}
                      onChange={async (_, d) => {
                        try {
                          await pcSavesSetEnabled(game.key, Boolean(d.checked))
                          setGames(await pcSavesList())
                        } catch (err) {
                          push(errorToast(err, 'saveChanges'))
                        }
                      }}
                    />
                    <Checkbox
                      label={t('pcGames.cloudSaves.includeConfig')}
                      checked={game.include_config}
                      disabled={!game.enabled}
                      onChange={async (_, d) => {
                        try {
                          await pcSavesSetIncludeConfig(game.key, Boolean(d.checked))
                          setGames(await pcSavesList())
                        } catch (err) {
                          push(errorToast(err, 'saveChanges'))
                        }
                      }}
                    />
                    {game.status.kind === 'conflict' && (
                      <>
                        <Button
                          size="small"
                          onClick={() => void handleResolveConflict(game.key, false)}
                        >
                          {t('pcGames.cloudSaves.keepLocal')}
                        </Button>
                        <Button
                          size="small"
                          appearance="primary"
                          onClick={() => void handleResolveConflict(game.key, true)}
                        >
                          {t('pcGames.cloudSaves.useCloud')}
                        </Button>
                      </>
                    )}
                    {game.status.kind === 'no_match' && (
                      <Button
                        size="small"
                        icon={<SearchRegular />}
                        onClick={() => {
                          setManifestKey(game.key)
                          setManifestQuery(game.title)
                          setManifestHits([])
                        }}
                      >
                        {t('pcGames.cloudSaves.pickManifestAction')}
                      </Button>
                    )}
                    {game.snapshot_count > 0 && (
                      <Button
                        size="small"
                        appearance="subtle"
                        icon={<HistoryRegular />}
                        onClick={() => void openVersions(game.key)}
                      >
                        {t('pcGames.cloudSaves.versionsAction')}
                      </Button>
                    )}
                  </div>
                </div>

                {manifestKey === game.key && (
                  <div className={s.subPanel}>
                    <div className={s.toolbar}>
                      <Input
                        placeholder={t('pcGames.cloudSaves.manifestSearchPlaceholder')}
                        value={manifestQuery}
                        onChange={(_, d) => setManifestQuery(d.value)}
                      />
                      <Button appearance="primary" onClick={() => void runManifestSearch()}>
                        {t('pcGames.linkSearchAction')}
                      </Button>
                      <Button appearance="subtle" onClick={() => setManifestKey(null)}>
                        {t('pcGames.linkCancel')}
                      </Button>
                    </div>
                    {manifestHits.map((name) => (
                      <div key={name} className={s.hitRow}>
                        <Caption1>{name}</Caption1>
                        <Button
                          size="small"
                          appearance="primary"
                          onClick={() => void handlePickManifest(game, name)}
                        >
                          {t('pcGames.linkChoose')}
                        </Button>
                      </div>
                    ))}
                  </div>
                )}

                {versionsKey === game.key && (
                  <div className={s.subPanel}>
                    <div className={s.row}>
                      <Body1Strong>{t('pcGames.cloudSaves.versionsTitle')}</Body1Strong>
                      <Button size="small" appearance="subtle" onClick={() => setVersionsKey(null)}>
                        {t('pcGames.linkCancel')}
                      </Button>
                    </div>
                    {loadingVersions ? (
                      <Spinner size="tiny" />
                    ) : versions.length === 0 ? (
                      <Caption1 className={s.muted}>{t('pcGames.cloudSaves.versionsEmpty')}</Caption1>
                    ) : (
                      versions.map((v) => (
                        <div key={v.versionId} className={s.hitRow}>
                          <Caption1>
                            {v.uploadedAt} · {formatBytes(v.sizeBytes, i18n.language)}
                            {v.deviceLabel ? ` · ${v.deviceLabel}` : ''}
                          </Caption1>
                          <Button
                            size="small"
                            appearance="primary"
                            onClick={() => void handleRestore(game.key, v.versionId)}
                          >
                            {t('pcGames.cloudSaves.restoreAction')}
                          </Button>
                        </div>
                      ))
                    )}
                  </div>
                )}
              </div>
            ))
          )}
        </div>
      )}
    </BlockGroup>
  )
}

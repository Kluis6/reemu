import {
  Badge,
  Body1,
  Button,
  Caption1,
  Input,
  Text,
  Spinner,
  Tab,
  TabList,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowCircleUpRegular,
  ArrowSyncRegular,
  CheckmarkCircleFilled,
  CloudArrowDownRegular,
  FrameRegular,
} from '@fluentui/react-icons'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { type ReactNode, useRef, useState } from 'react'
import {
  bezelCatalog,
  bezelUpdates,
  downloadBezelPack,
  type BezelCatalogItem,
  type BezelProgress,
} from '../lib/tauri'
import { useToastStore } from '../stores/useToastStore'
import { errorPatch } from '../lib/toast'
import { LIST_ICON_ACTION_WIDTH, ListIconAction } from './ListIconAction'
import { LoadingState } from './EmptyState'
import { SETTINGS_LIST_STATUS_WIDTH, useSettingsCatalogStyles, useSettingsListStyles } from '../styles/settingsList'
import { useTranslation } from 'react-i18next'

const useStyles = makeStyles({
  // Texto informativo abaixo da lista, como em Núcleos e BIOS (pedido do
  // dono do projeto, 2026-12-20; antes ficava acima da busca).
  introBelow: { flexShrink: 0 },
  // Como em Núcleos: "Atualizar todas" junto das abas e o contador no fim
  // da linha, à direita (pedido do dono do projeto, 2026-12-20).
  updateAll: { flexShrink: 0 },
  count: { marginLeft: 'auto', flexShrink: 0, color: tokens.colorNeutralForeground3 },
  row: {
    gridTemplateColumns: `minmax(0, 1fr) ${SETTINGS_LIST_STATUS_WIDTH} ${LIST_ICON_ACTION_WIDTH}`,
    '@media (max-width: 900px)': { gridTemplateColumns: `minmax(0, 1fr) ${LIST_ICON_ACTION_WIDTH}` },
  },
  meta: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
    minWidth: 0,
    overflowWrap: 'anywhere',
  },
  status: { '@media (max-width: 900px)': { display: 'none' } },
  narrowStatus: {
    display: 'none',
    color: tokens.colorNeutralForeground3,
    '@media (max-width: 900px)': { display: 'inline' },
  },
})

const STATUS_FILTERS = [
  ['all', 'bezels.filterAll'],
  ['installed', 'bezels.filterInstalled'],
  ['updates', 'cores.filterUpdates'],
] as const
type StatusFilter = (typeof STATUS_FILTERS)[number][0]

const mb = (n: number) => (n / 1048576).toFixed(0)

/** Catálogo do The Bezel Project com download sob demanda por plataforma. */
export function BezelLibrary({ tools }: { tools?: ReactNode }) {
  const { t } = useTranslation()
  const s = useStyles()
  const shell = useSettingsCatalogStyles()
  const items = useSettingsListStyles()
  const qc = useQueryClient()
  const push = useToastStore((st) => st.push)
  const updateToast = useToastStore((st) => st.update)
  const listRef = useRef<HTMLDivElement>(null)
  const [filter, setFilter] = useState('')
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('all')
  const [activeId, setActiveId] = useState<string | null>(null)
  const resetListScroll = () => {
    if (listRef.current) listRef.current.scrollTop = 0
  }

  const cat = useQuery({ queryKey: ['bezel-catalog'], queryFn: bezelCatalog, retry: false })
  // Versão nova no repositório do The Bezel Project. Falha (sem rede, limite
  // da API) não mostra nada: o "Reinstalar" continua lá.
  const updates = useQuery({
    queryKey: ['bezel-updates'],
    queryFn: () => bezelUpdates(),
    retry: false,
    staleTime: 60 * 60 * 1000,
  })
  const outdated = new Set(updates.data ?? [])

  const download = async ({ systemId, label }: BezelCatalogItem) => {
    const id = crypto.randomUUID()
    setActiveId(systemId)
    push({
      id,
      message: t('bezels.downloading', { label }),
      variant: 'Info',
      durationMs: 0,
      source: 'System',
      progress: null,
    })
    try {
      await downloadBezelPack(systemId, (p: BezelProgress) => {
        const pct = p.total ? p.received / p.total : null
        updateToast(id, {
          message:
            p.phase === 'download'
              ? t('bezels.downloadingMb', { label, received: mb(p.received), total: p.total ? `/${mb(p.total)}` : '' })
              : p.phase === 'extract'
                ? t('bezels.extracting', { label })
                : t('bezels.matching'),
          progress: p.phase === 'download' ? pct : null,
        })
      })
      updateToast(id, {
        message: t('bezels.ready', { label }),
        variant: 'Success',
        durationMs: 4000,
        progress: undefined,
      })
      qc.setQueryData<string[]>(['bezel-updates'], (ids) => ids?.filter((entry) => entry !== systemId))
      qc.setQueryData<BezelCatalogItem[]>(['bezel-catalog'], (entries) =>
        entries?.map((entry) => entry.systemId === systemId ? { ...entry, installed: true } : entry),
      )
    } catch (e) {
      updateToast(id, errorPatch(e, 'downloadBezels'))
    }
  }

  const dl = useMutation({
    mutationFn: async ({ packs }: { packs: BezelCatalogItem[]; bulk?: boolean }) => {
      for (const pack of packs) await download(pack)
    },
    onSettled: async () => {
      setActiveId(null)
      await Promise.all([
        qc.invalidateQueries({ queryKey: ['bezel-catalog'] }),
        qc.invalidateQueries({ queryKey: ['bezel-updates'] }),
      ])
    },
  })

  if (cat.isLoading) return <LoadingState label={t('cores.loadingCatalog')} />
  if (cat.isError || !cat.data) return <Body1>{t('bezels.unavailable')}</Body1>

  const search = filter.trim().toLocaleLowerCase()
  const packsWithUpdates = cat.data.filter((pack) => pack.installed && outdated.has(pack.systemId))
  const rows = cat.data
    .filter((pack) => statusFilter === 'all'
      || (pack.installed && (statusFilter === 'installed' || outdated.has(pack.systemId))))
    .filter((pack) => `${pack.label} ${pack.systemId}`.toLocaleLowerCase().includes(search))
    .sort((a, b) => a.label.localeCompare(b.label))

  return (
    <div className={shell.root}>
      <div className={shell.header}>
        <div className={shell.filterRow}>
          <Input
            className={mergeClasses(shell.search, 'reemu-no-ring reemu-list-search')}
            appearance="filled-darker"
            aria-label={t('bezels.searchLabel')}
            placeholder={t('bezels.filter')}
            value={filter}
            onChange={(_, { value }) => {
              resetListScroll()
              setFilter(value)
            }}
          />
          <TabList
            className={shell.filters}
            appearance="filled-circular"
            aria-label={t('bezels.statusFilter')}
            selectedValue={statusFilter}
            onTabSelect={(_, { value }) => {
              resetListScroll()
              setStatusFilter(value as StatusFilter)
            }}
          >
            {STATUS_FILTERS.map(([value, label]) => (
              <Tab key={value} id={`bezel-filter-${value}`} value={value} aria-controls="bezel-catalog-results">
                {t(label)}
              </Tab>
            ))}
          </TabList>
          {packsWithUpdates.length > 0 && (
            <Button
              className={s.updateAll}
              appearance="primary"
              disabled={dl.isPending}
              onClick={() => dl.mutate({ packs: packsWithUpdates, bulk: true })}
            >
              {dl.isPending && dl.variables?.bulk
                ? t('cores.updating')
                : t('bezels.updateAll', { count: packsWithUpdates.length })}
            </Button>
          )}
          <Caption1 aria-live="polite" className={s.count}>
            {t('bezels.count', { shown: rows.length, total: cat.data.length })}
          </Caption1>
        </div>
        {tools}
      </div>
      <div
        id="bezel-catalog-results"
        ref={listRef}
        role="tabpanel"
        aria-labelledby={`bezel-filter-${statusFilter}`}
        tabIndex={0}
        className={shell.list}
      >
        {rows.length === 0 && (
          statusFilter === 'updates' && updates.isPending ? <LoadingState label={t('cores.checkingUpdates')} />
            : <Caption1>{t(statusFilter === 'updates' && updates.isError ? 'cores.updatesUnavailable' : 'bezels.noneFound')}</Caption1>
        )}
        {rows.map((c) => {
          const needsUpdate = c.installed && outdated.has(c.systemId)
          const downloading = activeId === c.systemId
          const name = c.label
          const ActionIcon = needsUpdate ? ArrowCircleUpRegular : c.installed ? ArrowSyncRegular : CloudArrowDownRegular
          const actionLabel = needsUpdate ? 'bezels.update' : c.installed ? 'bezels.reinstall' : 'bezels.download'
          return (
            <div key={c.systemId} className={mergeClasses(items.row, s.row)}>
              <span className={items.lead}>
                <span className={items.tile} aria-hidden>
                  <FrameRegular />
                </span>
                <span className={s.meta}>
                  <Body1 className={items.titleLine}>
                    <span className={items.titleName}>
                      <Text as="strong" weight="semibold">{name}</Text>
                      {c.installed && <CheckmarkCircleFilled className={items.installedCheck} aria-hidden />}
                    </span>
                  </Body1>
                  {c.installed && (
                    <Caption1 className={s.narrowStatus}>
                      {t(needsUpdate ? 'cores.updateBadge' : 'bezels.downloaded')}
                    </Caption1>
                  )}
                </span>
              </span>
              <span className={s.status}>
                {needsUpdate ? (
                  <Badge appearance="tint" color="brand" icon={<ArrowCircleUpRegular />}>
                    {t('cores.updateBadge')}
                  </Badge>
                ) : c.installed ? (
                  <Body1>{t('bezels.downloaded')}</Body1>
                ) : null}
              </span>
              <ListIconAction
                primary={needsUpdate || !c.installed}
                label={downloading ? t('bezels.downloading', { label: name }) : t(actionLabel)}
                icon={downloading ? <Spinner size="tiny" /> : <ActionIcon />}
                disabled={dl.isPending}
                onClick={() => dl.mutate({ packs: [c] })}
              />
            </div>
          )
        })}
      </div>
      <Caption1 className={s.introBelow}>{t('video.bezelsHint')}</Caption1>
    </div>
  )
}

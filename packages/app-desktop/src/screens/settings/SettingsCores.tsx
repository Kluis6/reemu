import {
  Badge,
  Body1,
  Button,
  Caption1,
  Input,
  Spinner,
  Tab,
  TabList,
  Text,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowCircleUpRegular,
  CheckmarkCircleFilled,
  CloudArrowDownRegular,
  DeleteRegular,
  DeveloperBoardRegular,
  HistoryRegular,
  InfoRegular,
  SettingsRegular,
} from '@fluentui/react-icons'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useRef, useState } from 'react'
import { LIST_ICON_ACTION_WIDTH, ListIconAction } from '../../components/ListIconAction'
import { LoadingState } from '../../components/EmptyState'
import { CORE_UPDATES_KEY, CORE_UPDATES_STALE_MS } from '../../hooks/useCoreUpdates'
import { errorToast, sysToast } from '../../lib/toast'
import {
  checkCoreUpdates,
  downloadCore,
  listCoreCatalog,
  removeCore,
  restorePreviousCore,
  type CatalogCore,
} from '../../lib/tauri'
import { useToastStore } from '../../stores/useToastStore'
import { useSettingsCatalogStyles, useSettingsListStyles } from '../../styles/settingsList'
import { Trans, useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router-dom'
import { CoreInfoDialog } from './CoreInfo'

// Até quatro ações por linha, incluindo Atualizar ou Versão anterior.
const ACTIONS_W = `calc(4 * ${LIST_ICON_ACTION_WIDTH} + 3 * ${tokens.spacingHorizontalS})`
const STATUS_FILTERS = [
  ['all', 'cores.filterAll'],
  ['installed', 'cores.filterInstalled'],
  ['updates', 'cores.filterUpdates'],
] as const
type StatusFilter = (typeof STATUS_FILTERS)[number][0]

const useStyles = makeStyles({
  // "Atualizar todos" junto das abas; o contador fica no fim da linha.
  updateAll: { flexShrink: 0 },
  // Texto informativo abaixo da lista (teste a pedido do dono do projeto,
  // 2026-12-20; antes ficava acima da busca).
  introBelow: { flexShrink: 0 },
  count: { marginLeft: 'auto', flexShrink: 0, color: tokens.colorNeutralForeground3 },
  // ícone + nome | sistemas | botões
  row: {
    // Nome numa linha só, até o mais longo do catálogo ("nSide (Super
    // Famicom Balanced)") e os três selos; botões só com a largura que usam,
    // à direita; os sistemas ficam com o resto, para a lista mais longa
    // (Mesen 2) caber em duas linhas. Sem coluna de situação: o check ao lado
    // do nome diz que está instalado e o botão Atualizar, que há atualização
    // (pedido do usuário, 2026-12-14). Cada linha é uma grade própria: o nome
    // em % da largura mantém os sistemas alinhados entre as linhas.
    gridTemplateColumns: `max(310px, 26%) minmax(0, 1fr) auto`,
    // janela estreita / interface grande: os sistemas vão pra
    // baixo do nome
    '@media (max-width: 900px)': { gridTemplateColumns: `minmax(0, 1fr) ${ACTIONS_W}` },
  },
  // `minWidth: 0` deixa o texto quebrar dentro da coluna
  meta: {
    display: 'flex',
    flexDirection: 'column',
    gap: '2px',
    minWidth: 0,
    overflowWrap: 'anywhere',
  },
  sub: { color: tokens.colorNeutralForeground3 },
  // colunas do meio: some na janela estreita (o nome mostra os sistemas)
  col: {
    minWidth: 0,
    overflowWrap: 'anywhere',
    '@media (max-width: 900px)': { display: 'none' },
  },
  // Sistemas: folga antes da coluna de situação e quebra só entre um sistema
  // e outro (pedido do usuário, 2026-12-14), nunca no meio do nome.
  systems: { paddingInlineEnd: tokens.spacingHorizontalXXL },
  system: { whiteSpace: 'nowrap' },
  narrowOnly: { display: 'none', '@media (max-width: 900px)': { display: 'inline' } },
  // Selo da API de vídeo do core, preenchido (pedido do usuário, 2026-11-06):
  // Vulkan em vermelho (`danger` do Fluent), DirectX em verde (`success`),
  // OpenGL em azul. O azul é fixo da
  // paleta do Fluent, não a cor de destaque, que muda com o tema; com o texto
  // branco passa de 4.5:1.
  hwOpenGl: {
    backgroundColor: tokens.colorPaletteBlueBorderActive,
    color: tokens.colorNeutralForegroundOnBrand,
  },
  // Core só por software: selo preto "CPU" (pedido do usuário, 2026-12-14),
  // com a borda transparente padrão do Badge, como os outros selos da lista.
  cpu: {
    backgroundColor: '#000000',
    color: '#ffffff',
  },
  actions: {
    display: 'flex',
    justifyContent: 'flex-end',
    columnGap: tokens.spacingHorizontalS,
  },
})

export function SettingsCores() {
  const styles = useSettingsCatalogStyles()
  return (
    <div className={styles.root}>
      <Catalog />
    </div>
  )
}

function Catalog() {
  const { t } = useTranslation()
  const styles = useStyles()
  const shell = useSettingsCatalogStyles()
  const itemStyles = useSettingsListStyles()
  const qc = useQueryClient()
  const push = useToastStore((s) => s.push)
  const navigate = useNavigate()
  const catalog = useQuery({ queryKey: ['core-catalog'], queryFn: listCoreCatalog, retry: false })
  const updates = useQuery({
    queryKey: CORE_UPDATES_KEY,
    queryFn: checkCoreUpdates,
    staleTime: CORE_UPDATES_STALE_MS,
    retry: false,
  })
  const outdated = updates.data ?? []
  const [filter, setFilter] = useState('')
  const [statusFilter, setStatusFilter] = useState<StatusFilter>('all')
  const [infoCoreId, setInfoCoreId] = useState<string | null>(null)
  const listRef = useRef<HTMLDivElement>(null)
  const infoTrigger = useRef<HTMLButtonElement>(null)
  const resetListScroll = () => {
    if (listRef.current) listRef.current.scrollTop = 0
  }
  const closeInfo = () => {
    const trigger = infoTrigger.current
    setInfoCoreId(null)
    requestAnimationFrame(() => {
      const target = trigger?.isConnected ? trigger : listRef.current
      target?.focus({ preventScroll: true })
    })
  }

  // Atualizou: sai da lista sem consultar tudo de novo. A DLL nova é tão nova
  // quanto a última compilação, e o backend diria o mesmo.
  const updated = (coreId: string) => {
    qc.setQueryData<string[]>(CORE_UPDATES_KEY, (ids) => ids?.filter((id) => id !== coreId))
    qc.invalidateQueries({ queryKey: ['core-catalog'] })
    qc.invalidateQueries({ queryKey: ['installed-cores'] })
  }
  const update = useMutation({
    mutationFn: (coreId: string) => downloadCore(coreId),
    onSuccess: (_d, coreId) => {
      updated(coreId)
      push(sysToast(t('cores.updatedToast', { id: coreId }), 'Success'))
    },
    onError: (e) => push(errorToast(e, 'downloadCore')),
  })
  const updateAll = useMutation({
    mutationFn: async (ids: string[]) => {
      // um por vez: cada um é um download de dezenas de MB
      for (const id of ids) {
        await downloadCore(id)
        updated(id)
      }
    },
    onSuccess: (_d, ids) =>
      push(sysToast(t('cores.updatedAllToast', { count: ids.length }), 'Success')),
    onError: (e) => push(errorToast(e, 'downloadCore')),
  })
  const restore = useMutation({
    mutationFn: (coreId: string) => restorePreviousCore(coreId),
    onSuccess: (_d, coreId) => {
      qc.invalidateQueries({ queryKey: ['core-catalog'] })
      qc.invalidateQueries({ queryKey: ['installed-cores'] })
      // a versão de volta é antiga: o aviso de atualização pode voltar
      qc.invalidateQueries({ queryKey: CORE_UPDATES_KEY })
      push(sysToast(t('cores.restoredToast', { id: coreId }), 'Success'))
    },
    onError: (e) => push(errorToast(e, 'restoreCore')),
  })

  const install = useMutation({
    mutationFn: (coreId: string) => downloadCore(coreId),
    onSuccess: (_d, coreId) => {
      qc.invalidateQueries({ queryKey: ['core-catalog'] })
      qc.invalidateQueries({ queryKey: ['installed-cores'] })
      push(sysToast(t('cores.installedToast', { id: coreId }), 'Success'))
    },
    onError: (e) => push(errorToast(e, 'downloadCore')),
  })
  const uninstall = useMutation({
    mutationFn: (coreId: string) => removeCore(coreId),
    onSuccess: (_result, coreId) => updated(coreId),
    onError: (e) => push(errorToast(e, 'removeCore')),
  })

  if (catalog.isLoading) return <LoadingState label={t('cores.loadingCatalog')} />
  if (catalog.isError) return <Body1>{t('cores.catalogUnavailable')}</Body1>

  const busy = (id: string) =>
    (install.isPending && install.variables === id) ||
    (uninstall.isPending && uninstall.variables === id) ||
    (update.isPending && update.variables === id) ||
    (restore.isPending && restore.variables === id) ||
    updateAll.isPending

  const f = filter.trim().toLowerCase()
  const outdatedIds = new Set(outdated)
  const infoCore = catalog.data?.find((c) => c.coreId === infoCoreId)
  const sorted = [...(catalog.data ?? [])]
    .filter((c) => statusFilter === 'all'
      || (c.installed && (statusFilter === 'installed' || outdatedIds.has(c.coreId))))
    .filter((c) => !f || `${c.name} ${c.systems}`.toLowerCase().includes(f))
    .sort((a, b) => a.name.localeCompare(b.name))

  return (
    <>
      <div className={shell.header}>
        <div className={shell.filterRow}>
          <Input
            // sem o anel de foco (pedido do usuário; ver `reemu-no-ring` no
            // index.css) e com fundo/borda visíveis em qualquer tema
            className={mergeClasses(shell.search, 'reemu-no-ring reemu-list-search')}
            appearance="filled-darker"
            aria-label={t('cores.searchLabel')}
            placeholder={t('cores.filter')}
            value={filter}
            onChange={(_, d) => {
              resetListScroll()
              setFilter(d.value)
            }}
          />
          <TabList
            className={shell.filters}
            appearance="filled-circular"
            aria-label={t('cores.statusFilter')}
            selectedValue={statusFilter}
            onTabSelect={(_, { value }) => {
              resetListScroll()
              setStatusFilter(value as StatusFilter)
            }}
          >
            {STATUS_FILTERS.map(([value, label]) => (
              <Tab key={value} id={`core-filter-${value}`} value={value} aria-controls="core-catalog-results">
                {t(label)}
              </Tab>
            ))}
          </TabList>
          {outdated.length > 0 && (
            <Button
              className={styles.updateAll}
              appearance="primary"
              disabled={updateAll.isPending || update.isPending}
              onClick={() => updateAll.mutate(outdated)}
            >
              {updateAll.isPending ? t('cores.updating') : t('cores.updateAll', { count: outdated.length })}
            </Button>
          )}
          {/* Contador sempre encostado na direita, como na tela de BIOS. */}
          <Caption1 aria-live="polite" className={styles.count}>
            {t('cores.count', { shown: sorted.length, total: catalog.data?.length ?? 0 })}
          </Caption1>
        </div>
      </div>
      <div
        id="core-catalog-results"
        ref={listRef}
        role="tabpanel"
        aria-labelledby={`core-filter-${statusFilter}`}
        tabIndex={0}
        className={shell.list}
      >
        {sorted.length === 0 && (
          statusFilter === 'updates' && updates.isPending ? <LoadingState label={t('cores.checkingUpdates')} />
            : <Caption1>{t(statusFilter === 'updates' && updates.isError ? 'cores.updatesUnavailable' : 'cores.noneFound')}</Caption1>
        )}
        {sorted.map((c: CatalogCore) => (
          <div key={c.coreId} className={mergeClasses(itemStyles.row, styles.row)}>
            <span className={itemStyles.lead}>
              <span className={itemStyles.tile} aria-hidden>
                <DeveloperBoardRegular />
              </span>
              <span className={styles.meta}>
                <Body1 className={itemStyles.titleLine}>
                  <span className={itemStyles.titleName}>
                    <Text as="strong" weight="semibold">{c.name}</Text>
                    {c.installed && <CheckmarkCircleFilled className={itemStyles.installedCheck} aria-hidden />}
                  </span>
                </Body1>
                {/* A licença fica só no diálogo de informações (pedido do
                    usuário, 2026-12-14); aqui, abaixo do nome, vão os selos
                    da API de vídeo. */}
                <Caption1 className={mergeClasses(itemStyles.titleLine, styles.sub)}>
                  <span className={styles.narrowOnly}>{c.systems}</span>
                  {c.renderers.map((r) =>
                    r === 'opengl' ? (
                      <Badge key={r} appearance="filled" className={styles.hwOpenGl}>
                        OpenGL
                      </Badge>
                    ) : r === 'vulkan' ? (
                      <Badge key={r} appearance="filled" color="danger">
                        Vulkan
                      </Badge>
                    ) : (
                      <Badge key={r} appearance="filled" color="success">
                        DirectX
                      </Badge>
                    ),
                  )}
                  {c.renderers.length === 0 && (
                    <Badge appearance="filled" className={styles.cpu}>
                      {t('cores.cpuBadge')}
                    </Badge>
                  )}
                </Caption1>
              </span>
            </span>
            <Body1 className={mergeClasses(styles.col, styles.systems)}>
              {c.systems.split(' / ').map((name, i, all) => (
                <span key={i} className={styles.system}>
                  {name}
                  {i < all.length - 1 && ' /'}
                </span>
              )).flatMap((el, i) => (i === 0 ? [el] : [' ', el]))}
            </Body1>
            <span className={styles.actions}>
              {c.installed && outdatedIds.has(c.coreId) ? (
                <ListIconAction
                  primary
                  label={busy(c.coreId) ? t('cores.updating') : t('cores.update')}
                  icon={busy(c.coreId) ? <Spinner size="tiny" /> : <ArrowCircleUpRegular />}
                  disabled={busy(c.coreId)}
                  onClick={() => update.mutate(c.coreId)}
                />
              ) : (
                c.installed &&
                c.hasPrevious && (
                  <ListIconAction
                    label={t('cores.restorePrevious')}
                    icon={<HistoryRegular />}
                    disabled={busy(c.coreId)}
                    onClick={() => restore.mutate(c.coreId)}
                  />
                )
              )}
              <ListIconAction
                label={t('cores.detail.information', { name: c.name })}
                icon={<InfoRegular />}
                aria-haspopup="dialog"
                onClick={(event) => {
                  infoTrigger.current = event.currentTarget
                  setInfoCoreId(c.coreId)
                }}
              />
              {c.installed && (
                <ListIconAction
                  label={t('settings.title')}
                  icon={<SettingsRegular />}
                  onClick={() => navigate(`/settings/emuladores/nucleos/${c.coreId}`)}
                />
              )}
              {c.installed ? (
                <ListIconAction
                  label={t('common.remove')}
                  icon={<DeleteRegular />}
                  disabled={busy(c.coreId)}
                  onClick={() => uninstall.mutate(c.coreId)}
                />
              ) : (
                <ListIconAction
                  primary
                  label={busy(c.coreId) ? t('cores.downloading') : t('cores.install')}
                  icon={busy(c.coreId) ? <Spinner size="tiny" /> : <CloudArrowDownRegular />}
                  disabled={busy(c.coreId)}
                  onClick={() => install.mutate(c.coreId)}
                />
              )}
            </span>
          </div>
        ))}
      </div>
      <Caption1 className={styles.introBelow}>
        <Trans i18nKey="cores.intro" components={{ b: <Text as="strong" weight="semibold" /> }} />
      </Caption1>
      {infoCore && (
        <CoreInfoDialog
          entry={infoCore}
          updateAvailable={outdatedIds.has(infoCore.coreId)}
          onClose={closeInfo}
        />
      )}
    </>
  )
}

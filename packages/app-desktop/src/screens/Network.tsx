import {
  Badge,
  Button,
  Caption1,
  CounterBadge,
  Menu,
  MenuButton,
  MenuItemRadio,
  MenuList,
  MenuPopover,
  MenuTrigger,
  SearchBox,
  Tab,
  TabList,
  Text,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowSortRegular,
  ChatRegular,
  ChevronLeftRegular,
  ChevronRightRegular,
  DismissRegular,
  GamesRegular,
  PeopleRegular,
  PersonAvailableRegular,
  XboxConsoleRegular,
} from '@fluentui/react-icons'
import { useQuery } from '@tanstack/react-query'
import { useLayoutEffect, useMemo, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useSearchParams } from 'react-router-dom'
import { EmptyState, LoadingState } from '../components/EmptyState'
import { messagesRouteFor } from '../hooks/useAlvanistaRealtime'
import { ALVANISTA_CACHED_KEY } from '../hooks/useEffectiveProfile'
import { useParties, usePartiesEnabled } from '../hooks/useParties'
import {
  socialErrorCode,
  useAlvanistaFriends,
} from '../hooks/useSocial'
import {
  computeNetworkSummary,
  filterAndSortFriends,
  formatFriendActivity,
  friendActivity,
  type NetworkScopeFilter,
  type NetworkSortMode,
} from '../lib/networkCatalog'
import { platformBrand } from '../lib/platformBrand'
import { isAlvaId } from '../lib/realtimeChat'
import { alvanistaCachedStatus, type PartnerFriend } from '../lib/tauri'
import { usePodcastPlayerStore } from '../stores/usePodcastPlayerStore'
import { useConsoleHubStyles } from '../styles/consoleHub'
import { usePagePanelStyles } from '../styles/pagePanel'
import { useSettingsCatalogStyles } from '../styles/settingsList'
import { useTabStyles } from '../styles/xbox'
import { ConnectPrompt } from './network/ConnectPrompt'
import { PartiesTab } from './parties/PartiesTab'

const PAGE_SIZE = 36
/** A lista de Gamers só lê a rede. */
const DIRECTORY_SCOPES = ['friends:read']
const SORT_KEYS: readonly NetworkSortMode[] = ['activity', 'username']

const useStyles = makeStyles({
  panel: { flexDirection: 'column' },
  // As abas dentro do card geral, como em Conquistas; à direita, na mesma
  // linha, o resumo dos gamers, visível nas duas abas (pedido do usuário,
  // 2026-12-14). O card e a rolagem seguem BIOS e Núcleos (`paneFixed` e
  // `useSettingsCatalogStyles`, pedido do dono do projeto, 2026-12-20): 24 px
  // nos quatro lados, abas e filtros parados e só a lista rolando.
  tabsHeader: {
    flexDirection: 'row',
    alignItems: 'center',
    justifyContent: 'space-between',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
  tabs: { marginLeft: 0, flexWrap: 'wrap', flexGrow: 0 },
  tabContent: { display: 'inline-flex', alignItems: 'center', gap: tokens.spacingHorizontalS },
  filters: { display: 'flex', alignItems: 'center', flexWrap: 'wrap', gap: tokens.spacingHorizontalM },
  search: { flex: '1 1 0', minWidth: 'min(220px, 100%)', maxWidth: 'none' },
  // Uma coluna (pedido do usuário, 2026-12-14); 8 px entre os cartões, como
  // entre as linhas de BIOS e Núcleos.
  contactGrid: { gridTemplateColumns: 'minmax(0, 1fr)', gap: tokens.spacingVerticalS },
  empty: { minHeight: '100%', paddingBlock: tokens.spacingVerticalXL, boxSizing: 'border-box' },
  // 8 px entre o cartão e o botão de mensagem, como entre um cartão e o de
  // baixo: o anel de foco fica 6 px para fora (`index.css`) e, com 4 px, o
  // anel de um passava por baixo do outro.
  contactRow: {
    display: 'flex',
    alignItems: 'stretch',
    gap: tokens.spacingHorizontalS,
    minWidth: 0,
  },
  contactCard: {
    backgroundColor: 'var(--reemuSurface2)',
    flex: '1 1 0',
    minWidth: 0,
  },
  // Mesma altura do cartão ao lado e largura igual à altura (quadrado), com
  // o fundo do cartão (pedido do usuário, 2026-12-20). `alignSelf: stretch`
  // dá a altura; `aspect-ratio` tira a largura dela.
  messageBtn: {
    alignSelf: 'stretch',
    flexShrink: 0,
    height: 'auto',
    aspectRatio: '1 / 1',
    minWidth: 0,
    maxWidth: 'none',
    padding: 0,
    borderRadius: tokens.borderRadiusLarge,
    '--reemuFocusRadius': tokens.borderRadiusLarge,
    backgroundColor: 'var(--reemuSurface2)',
    ':hover': { backgroundColor: 'var(--reemuSurface2Hover)' },
    ':hover:active': { backgroundColor: 'var(--reemuSurface2Pressed)' },
    '& .fui-Button__icon': { fontSize: '24px', width: '24px', height: '24px' },
  },
  avatarWrap: {
    position: 'relative',
    width: '52px',
    height: '52px',
    flexShrink: 0,
  },
  avatar: {
    width: '100%',
    height: '100%',
    borderRadius: tokens.borderRadiusCircular,
    objectFit: 'cover',
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: `0 0 0 1px ${tokens.colorNeutralStroke2}`,
  },
  avatarOnlineRing: {
    boxShadow: `0 0 0 2px ${tokens.colorPaletteGreenForeground1}`,
  },
  avatarInitial: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    width: '100%',
    height: '100%',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface2)',
    color: 'var(--reemuBrandAccent)',
    fontWeight: tokens.fontWeightSemibold,
    fontSize: '19px',
    boxShadow: `0 0 0 1px ${tokens.colorNeutralStroke2}`,
  },
  onlineDot: {
    position: 'absolute',
    right: '0',
    bottom: '0',
    width: '13px',
    height: '13px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: tokens.colorPaletteGreenForeground1,
    boxShadow: '0 0 0 2px var(--reemuSurface1)',
  },
  cardBody: {
    display: 'flex',
    flexDirection: 'column',
    gap: '4px',
    minWidth: 0,
    flexGrow: 1,
  },
  nameLine: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalXS,
    minWidth: 0,
  },
  username: {
    fontSize: '15px',
    lineHeight: '20px',
    fontWeight: tokens.fontWeightSemibold,
    color: tokens.colorNeutralForeground1,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  // Texto "Online" ao lado do nome: verde do anel do avatar, sem selo.
  onlineText: {
    color: tokens.colorPaletteGreenForeground1,
    fontSize: tokens.fontSizeBase200,
    lineHeight: tokens.lineHeightBase200,
    fontWeight: tokens.fontWeightSemibold,
  },
  activityPill: { lineHeight: '16px' },
  // `display: block` tira o svg da linha de base do texto: o ícone fica
  // centrado pela caixa (alignItems do pill), não pela fonte.
  activityPillIcon: {
    display: 'block',
    color: 'var(--reemuBrandAccent)',
    fontSize: '14px',
    flexShrink: 0,
  },
  platformBadgeOutlined: {
    boxShadow: `inset 0 0 0 1px ${tokens.colorNeutralStroke1}`,
  },
  activityLine: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
    minWidth: 0,
  },
  activityText: {
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  dim: {
    color: tokens.colorNeutralForeground2,
  },
})

function GamerCard({
  friend,
  onSelect,
  onMessage,
}: {
  friend: PartnerFriend
  onSelect: (friend: PartnerFriend) => void
  onMessage: (friend: PartnerFriend) => void
}) {
  const { t } = useTranslation()
  const hub = useConsoleHubStyles()
  const s = useStyles()

  const initial = (friend.username.trim()[0] ?? '?').toUpperCase()
  const visibleOnline = friend.online
  const activity = friendActivity(friend)
  const activityLine = formatFriendActivity(friend)
  const canMessage = isAlvaId(friend.id)
  const ariaLabel = activityLine
    ? t('network.cardAriaPlaying', { user: friend.username, game: activityLine })
    : visibleOnline
      ? t('network.cardAriaOnline', { user: friend.username })
      : t('network.cardAriaOffline', { user: friend.username })

  return (
    <div className={s.contactRow}>
      <button
        type="button"
        className={mergeClasses(hub.interactiveCard, s.contactCard)}
        data-testid={`gamer-card-${friend.username}`}
        aria-label={ariaLabel}
        onClick={() => onSelect(friend)}
      >
        <span className={s.avatarWrap}>
          {friend.avatarUrl ? (
            <img
              className={mergeClasses(s.avatar, visibleOnline && s.avatarOnlineRing)}
              src={friend.avatarUrl}
              alt=""
              loading="lazy"
            />
          ) : (
            <span
              className={mergeClasses(s.avatarInitial, visibleOnline && s.avatarOnlineRing)}
              aria-hidden
            >
              {initial}
            </span>
          )}
          {visibleOnline && <span className={s.onlineDot} aria-hidden />}
        </span>

        <span className={s.cardBody}>
          <span className={s.nameLine}>
            <span className={s.username}>{friend.username}</span>
            {visibleOnline && <span className={s.onlineText}>{t('network.onlineBadge')}</span>}
          </span>

          <Caption1 className={s.dim}>@{friend.username}</Caption1>
          {/* Jogando agora: o jogo, a plataforma e o status da pessoa no
              Alvanista, no próprio cartão (pedido do usuário, 2026-12-14). */}
          {activity && (
            <span className={s.activityLine}>
              {activity.title && (
                <span className={mergeClasses(hub.surfacePill, s.activityPill)}>
                  <GamesRegular className={s.activityPillIcon} aria-hidden />
                  <span className={s.activityText}>
                    {t('network.playingNow', { game: activity.title })}
                  </span>
                </span>
              )}
              {activity.platform && <PlatformBadge platform={activity.platform} />}
              {activity.message && (
                <Caption1 className={mergeClasses(s.dim, s.activityText)}>{activity.message}</Caption1>
              )}
            </span>
          )}
        </span>

        <span className={hub.cardTrailing} aria-hidden>
          <ChevronRightRegular />
        </span>
      </button>
      {canMessage && (
        <Button
          appearance="subtle"
          className={s.messageBtn}
          icon={<ChatRegular />}
          data-testid={`gamer-message-${friend.username}`}
          aria-label={t('network.messageAria', { user: friend.username })}
          title={t('network.sendMessage')}
          onClick={() => onMessage(friend)}
        />
      )}
    </div>
  )
}

type NetworkTab = 'gamers' | 'partidas'

/**
 * Tela Minha rede (`/rede`): a aba Gamers (conectados no Alvanista, somente
 * leitura, D166, D169) e a aba Partidas (`?aba=partidas`, as partidas marcadas).
 */
export function Network() {
  const { t } = useTranslation()
  const panel = usePagePanelStyles()
  const tb = useTabStyles()
  const s = useStyles()
  const catalog = useSettingsCatalogStyles()
  const hasPlayer = usePodcastPlayerStore((st) => st.track !== null)
  const [params, setParams] = useSearchParams()
  const tab: NetworkTab = params.get('aba') === 'partidas' ? 'partidas' : 'gamers'
  const partyInvites = useParties(usePartiesEnabled()).data?.invites.length ?? 0
  const partiesLabel = t('network.tabs.parties')
  // A área que rola, abaixo das abas (e dos filtros, na aba Gamers).
  const pane = mergeClasses(catalog.list, catalog.listFocusRoom, hasPlayer && catalog.listWithPlayer)

  return (
    <div className={panel.root} data-testid="network-screen">
      <div className={panel.page}>
        <div className={mergeClasses(panel.card, s.panel)}>
          <div className={mergeClasses(panel.pane, panel.paneFixed)}>
            <div className={catalog.root}>
              <header className={mergeClasses(catalog.header, s.tabsHeader)}>
                <TabList
                  aria-label={t('nav.network')}
                  className={mergeClasses(tb.tabs, s.tabs)}
                  selectedValue={tab}
                  onTabSelect={(_, d) => setParams(d.value === 'partidas' ? { aba: 'partidas' } : {}, { replace: true })}
                >
                  <Tab value="gamers">{t('network.tabs.gamers')}</Tab>
                  <Tab
                    value="partidas"
                    aria-label={
                      partyInvites > 0
                        ? t('parties.invitesLabel', { label: partiesLabel, count: partyInvites })
                        : undefined
                    }
                  >
                    <span className={s.tabContent}>
                      {partiesLabel}
                      {partyInvites > 0 && (
                        <CounterBadge aria-hidden count={partyInvites} size="small" color="brand" />
                      )}
                    </span>
                  </Tab>
                </TabList>
                <NetworkStats />
              </header>
              {tab === 'partidas' ? (
                <PartiesTab pane={pane} />
              ) : (
                <NetworkDirectory pane={pane} />
              )}
            </div>
          </div>
        </div>
      </div>
    </div>
  )
}

/**
 * Gamers conectados no Alvanista. A aba Gamers e o resumo do cabeçalho usam a
 * mesma consulta (o React Query compartilha a chave), então o resumo segue
 * visível na aba Partidas sem uma segunda requisição.
 */
function useNetworkFriends() {
  const alva = useQuery({
    queryKey: ALVANISTA_CACHED_KEY,
    queryFn: alvanistaCachedStatus,
    retry: false,
  })
  const connected = Boolean(alva.data?.connected && !alva.data?.ended)
  const hasScope = Boolean(alva.data?.scopes?.includes('friends:read'))
  const friends = useAlvanistaFriends(
    connected && hasScope,
    alva.data?.username,
    alva.data?.connected_at,
    true,
  )
  return { alva, connected, hasScope, friends }
}

/** Indicadores do topo do card, iguais aos do Radar de Criadores (`hub.stat`). */
function NetworkStats() {
  const { t } = useTranslation()
  const hub = useConsoleHubStyles()
  const { friends } = useNetworkFriends()
  const list = friends.data
  const summary = useMemo(() => computeNetworkSummary(list ?? []), [list])
  if (!list) return null
  const stats = [
    { key: 'total', icon: <PeopleRegular />, value: summary.total, label: t('network.statConnected') },
    { key: 'online', icon: <PersonAvailableRegular />, value: summary.online, label: t('network.statOnline') },
    { key: 'playing', icon: <GamesRegular />, value: summary.playing, label: t('network.statPlaying') },
    { key: 'platforms', icon: <XboxConsoleRegular />, value: summary.platforms, label: t('network.statPlatforms') },
  ]
  return (
    <div className={hub.statRow} data-testid="network-stats">
      {stats.map((st) => (
        <span key={st.key} className={mergeClasses(hub.stat, hub.statCompact)}>
          <span className={mergeClasses(hub.statIcon, hub.statIconCompact)} aria-hidden>
            {st.icon}
          </span>
          {st.label} <strong>{st.value}</strong>
        </span>
      ))}
    </div>
  )
}

/** Selo da plataforma na cor da marca (`platformBrand`); sem marca
 *  conhecida, o selo neutro de antes. */
function PlatformBadge({ platform }: { platform: string }) {
  const s = useStyles()
  const brand = platformBrand(platform)
  if (!brand) {
    return (
      <Badge size="small" appearance="tint" color="informative">
        {platform}
      </Badge>
    )
  }
  return (
    <Badge
      size="small"
      appearance="filled"
      className={brand.outlined ? s.platformBadgeOutlined : undefined}
      style={{ backgroundColor: brand.background, color: brand.foreground }}
      data-testid="platform-badge"
    >
      {platform}
    </Badge>
  )
}

function NetworkDirectory({ pane }: { pane: string }) {
  const { t } = useTranslation()
  const hub = useConsoleHubStyles()
  const s = useStyles()
  const catalog = useSettingsCatalogStyles()
  const navigate = useNavigate()
  const openContact = (friend: PartnerFriend) => {
    navigate(`/rede/${encodeURIComponent(friend.id)}`)
  }
  const messageContact = (friend: PartnerFriend) => {
    navigate(messagesRouteFor(friend.id))
  }
  const [query, setQuery] = useState('')
  const [scope, setScope] = useState<NetworkScopeFilter>('all')
  const [sort, setSort] = useState<NetworkSortMode>('activity')
  const contactsPane = useRef<HTMLDivElement>(null)
  const [pageState, setPageState] = useState<{ filterKey: string; page: number }>({
    filterKey: '',
    page: 1,
  })

  const { alva, connected, hasScope, friends } = useNetworkFriends()
  const errCode = friends.isError ? socialErrorCode(friends.error) : null
  const needsConsent = !hasScope || errCode === 'needs_consent'

  const rawList = friends.data
  const effectiveScope: NetworkScopeFilter = scope

  const filtered = useMemo(
    () =>
      filterAndSortFriends(rawList ?? [], {
        query,
        scope: effectiveScope,
        sort,
      }),
    [effectiveScope, query, rawList, sort],
  )

  const filterKey = `${query.trim().toLowerCase()}|${effectiveScope}|${sort}`
  const totalPages = Math.max(1, Math.ceil(filtered.length / PAGE_SIZE))
  const currentPage = Math.min(
    pageState.filterKey === filterKey ? pageState.page : 1,
    totalPages,
  )
  const pageItems = filtered.slice((currentPage - 1) * PAGE_SIZE, currentPage * PAGE_SIZE)
  const hasActiveFilter = query.trim().length > 0 || effectiveScope !== 'all'

  useLayoutEffect(() => {
    if (contactsPane.current) contactsPane.current.scrollTop = 0
  }, [filterKey, currentPage])

  const clearFilters = () => {
    setQuery('')
    setScope('all')
    setPageState({ filterKey: '', page: 1 })
  }

  if (alva.isLoading) return <LoadingState />

  if (!connected || needsConsent) {
    return (
      <ConnectPrompt
        pane={pane}
        connected={connected}
        scopes={DIRECTORY_SCOPES}
        title={t('nav.network')}
        notConnectedHint={t('network.notConnectedHint')}
        consentHint={t('network.consentHint')}
        connectLabel={t('network.connectButton')}
      />
    )
  }

  if (friends.isLoading) return <LoadingState />

  if (errCode) {
    return (
      <div className={pane}>
        <EmptyState
          className={s.empty}
          onCard
          size="large"
          art={<PeopleRegular />}
          artAccent
          title={t('nav.network')}
          action={
            <Button appearance="secondary" onClick={() => void friends.refetch()}>
              {t('network.retry')}
            </Button>
          }
        >
          {t('network.offlineHint')}
        </EmptyState>
      </div>
    )
  }

  return (
    <>
      <header className={catalog.header}>
        <div className={s.filters}>
          <SearchBox
            className={mergeClasses('reemu-no-ring reemu-list-search', s.search)}
            appearance="filled-darker"
            size="medium"
            data-local-search=""
            value={query}
            placeholder={t('network.searchPlaceholder')}
            aria-label={t('network.searchPlaceholder')}
            onChange={(_, d) => setQuery(d.value)}
          />

          <div className={hub.scopeGroup}>
            <Button
              size="medium"
              appearance={effectiveScope === 'all' ? 'primary' : 'secondary'}
              aria-pressed={effectiveScope === 'all'}
              onClick={() => setScope('all')}
            >
              {t('network.scopeAll')}
            </Button>
            <Button
              size="medium"
              appearance={effectiveScope === 'online' ? 'primary' : 'secondary'}
              aria-pressed={effectiveScope === 'online'}
              onClick={() => setScope('online')}
            >
              {t('network.scopeOnline')}
            </Button>
            <Button
              size="medium"
              appearance={effectiveScope === 'playing' ? 'primary' : 'secondary'}
              aria-pressed={effectiveScope === 'playing'}
              onClick={() => setScope('playing')}
            >
              {t('network.scopePlaying')}
            </Button>
          </div>

          <Menu
            checkedValues={{ sort: [sort] }}
            onCheckedValueChange={(_, data) => {
              const picked = data.checkedItems[0] as NetworkSortMode | undefined
              if (picked) setSort(picked)
            }}
          >
            <MenuTrigger disableButtonEnhancement>
              <MenuButton size="medium" appearance="secondary" icon={<ArrowSortRegular />}>
                {t('network.sortLabel', { sort: t(`network.sort.${sort}`) })}
              </MenuButton>
            </MenuTrigger>
            <MenuPopover className={hub.menuPopover}>
              <MenuList className={hub.radioMenuList}>
                {SORT_KEYS.map((key) => (
                  <MenuItemRadio key={key} name="sort" value={key}>
                    {t(`network.sort.${key}`)}
                  </MenuItemRadio>
                ))}
              </MenuList>
            </MenuPopover>
          </Menu>

          {hasActiveFilter && (
            <Button
              size="medium"
              appearance="subtle"
              icon={<DismissRegular />}
              onClick={clearFilters}
            >
              {t('network.clearFilters')}
            </Button>
          )}
          <Button
            size="medium"
            appearance="secondary"
            className={hub.solidBtn}
            disabled={friends.isFetching}
            onClick={() => void friends.refetch()}
          >
            {t('network.refresh')}
          </Button>
        </div>
      </header>

      <div ref={contactsPane} className={pane}>
        {!rawList?.length ? (
          <Text>{t('network.emptyHint')}</Text>
        ) : pageItems.length === 0 ? (
          <EmptyState
            size="medium"
            onCard
            art={<PeopleRegular />}
            title={t('network.noMatchesTitle')}
            action={
              <Button appearance="secondary" onClick={clearFilters}>
                {t('network.clearFilters')}
              </Button>
            }
          >
            {t('network.noMatchesHint')}
          </EmptyState>
        ) : (
          <div className={mergeClasses(hub.grid, s.contactGrid)}>
            {pageItems.map((friend) => (
              <GamerCard
                key={friend.id}
                friend={friend}
                onSelect={openContact}
                onMessage={messageContact}
              />
            ))}
          </div>
        )}

        {totalPages > 1 && (
          <div className={hub.paginationRow} data-testid="network-pagination">
            <Button
              size="small"
              appearance="secondary"
              icon={<ChevronLeftRegular />}
              disabled={currentPage <= 1}
              onClick={() =>
                setPageState({
                  filterKey,
                  page: Math.max(1, currentPage - 1),
                })
              }
            >
              {t('network.prevPage')}
            </Button>
            <Text weight="semibold">
              {t('network.pageIndicator', { page: currentPage, total: totalPages })}
            </Text>
            <Button
              size="small"
              appearance="secondary"
              icon={<ChevronRightRegular />}
              iconPosition="after"
              disabled={currentPage >= totalPages}
              onClick={() =>
                setPageState({
                  filterKey,
                  page: Math.min(totalPages, currentPage + 1),
                })
              }
            >
              {t('network.nextPage')}
            </Button>
          </div>
        )}
      </div>
    </>
  )
}

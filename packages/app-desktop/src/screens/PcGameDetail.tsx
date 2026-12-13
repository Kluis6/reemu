import {
  Badge,
  Body1,
  Body1Strong,
  Button,
  Caption1,
  Input,
  MessageBar,
  MessageBarBody,
  Spinner,
  Tab,
  TabList,
  Text,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import {
  EyeOffRegular,
  FolderOpenRegular,
  LinkDismissRegular,
  LinkRegular,
  PlayRegular,
  SearchRegular,
  SettingsRegular,
} from '@fluentui/react-icons'
import { useQueryClient } from '@tanstack/react-query'
import { useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useParams } from 'react-router-dom'
import { AlvanistaCollectionBar, AlvanistaCollectionConnectPrompt } from '../components/catalog/AlvanistaCollectionBar'
import { SearchArt } from '../components/EmptyArt'
import { EmptyState, LoadingState } from '../components/EmptyState'
import { FullscreenDialog } from '../components/FullscreenDialog'
import { GameAchievementsPanel } from '../components/GameAchievementsPanel'
import { GameLogPanel } from '../components/GameLogPanel'
import { GameRankingsPanel } from '../components/GameRankingsPanel'
import { BlockGroup } from '../components/SettingBlock'
import { useAlvanistaCachedStatus } from '../hooks/useCreatorRadar'
import {
  EXTERNAL_GAMES_QUERY_KEY,
  pcGameDisplayTitle,
  useExternalGamesState,
} from '../hooks/useExternalGames'
import { useCompetitiveStatus } from '../hooks/useRankings'
import { initials } from '../lib/initials'
import {
  externalGamesLaunch,
  externalGamesSearchCatalog,
  externalGamesSetIgnored,
  externalGamesSetLink,
  type ExternalCatalogHitDto,
} from '../lib/tauri'
import { errorToast, sysToast } from '../lib/toast'
import { useToastStore } from '../stores/useToastStore'
import { useTabStyles } from '../styles/xbox'

type DetailTab = 'overview' | 'gamelog' | 'achievements' | 'rankings'

const useStyles = makeStyles({
  heroCard: {
    display: 'grid',
    gridTemplateColumns: '180px minmax(0, 1fr)',
    gap: tokens.spacingHorizontalXL,
    alignItems: 'center',
    padding: tokens.spacingHorizontalXL,
    borderRadius: tokens.borderRadiusXLarge,
    backgroundImage: 'linear-gradient(160deg, var(--reemuCardTop), var(--reemuCardBottom))',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
    marginBottom: tokens.spacingVerticalXL,
    '@media (max-width: 720px)': {
      gridTemplateColumns: '1fr',
    },
  },
  coverBox: {
    width: '180px',
    height: '240px',
    borderRadius: tokens.borderRadiusLarge,
    overflow: 'hidden',
    display: 'grid',
    placeItems: 'center',
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  coverImg: {
    width: '100%',
    height: '100%',
    objectFit: 'cover',
  },
  coverInitials: {
    fontSize: tokens.fontSizeHero800,
    fontWeight: tokens.fontWeightBold,
    color: tokens.colorNeutralForeground2,
  },
  heroInfo: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalM,
    minWidth: 0,
  },
  badges: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalXS,
  },
  title: {
    fontSize: tokens.fontSizeHero800,
    lineHeight: tokens.lineHeightHero800,
    fontWeight: tokens.fontWeightBold,
    color: tokens.colorNeutralForeground1,
  },
  actions: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalS,
  },
  panel: {
    marginTop: tokens.spacingVerticalL,
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalL,
  },
  factCard: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXS,
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  muted: {
    color: tokens.colorNeutralForeground2,
  },
  pickerBody: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalM,
  },
  pickerSearch: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    flexWrap: 'wrap',
  },
  pickerInput: {
    flex: '1 1 240px',
  },
  hitList: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXS,
  },
  hitRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    padding: `${tokens.spacingVerticalS} ${tokens.spacingHorizontalM}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
})

export function PcGameDetail() {
  const { t } = useTranslation()
  const tb = useTabStyles()
  const s = useStyles()
  const navigate = useNavigate()
  const qc = useQueryClient()
  const push = useToastStore((st) => st.push)
  const { gameKey = '' } = useParams()
  const decodedKey = useMemo(() => {
    try {
      return decodeURIComponent(gameKey)
    } catch {
      return gameKey
    }
  }, [gameKey])

  const extState = useExternalGamesState()
  const alvaStatus = useAlvanistaCachedStatus()
  const { canShowGameRankings } = useCompetitiveStatus()
  const alvaConnected = Boolean(alvaStatus.data?.connected && !alvaStatus.data?.ended)
  const hasCollectionScope = Boolean(alvaStatus.data?.scopes?.includes('collection'))

  const [tab, setTab] = useState<DetailTab>('overview')
  const [launching, setLaunching] = useState(false)
  const [pickerOpen, setPickerOpen] = useState(false)
  const [catalogQuery, setCatalogQuery] = useState('')
  const [catalogHits, setCatalogHits] = useState<ExternalCatalogHitDto[]>([])
  const [searching, setSearching] = useState(false)
  const [searchError, setSearchError] = useState<string | null>(null)
  const [hasSearched, setHasSearched] = useState(false)

  const game = useMemo(
    () => extState.data?.games.find((g) => g.key === decodedKey) ?? null,
    [extState.data?.games, decodedKey],
  )

  if (extState.isLoading) return <LoadingState />

  if (!game) {
    return (
      <EmptyState art={<SearchArt />} title={t('library.nothing')}>
        <Button appearance="secondary" onClick={() => navigate('/library')}>
          {t('home.seeLibrary')}
        </Button>
      </EmptyState>
    )
  }

  const displayTitle = pcGameDisplayTitle(game)

  const openPicker = () => {
    setCatalogQuery(game.title)
    setCatalogHits([])
    setSearchError(null)
    setHasSearched(false)
    setPickerOpen(true)
  }

  const runSearch = async () => {
    const q = catalogQuery.trim()
    if (!q) return
    setSearching(true)
    setSearchError(null)
    setHasSearched(true)
    try {
      const hits = await externalGamesSearchCatalog(q)
      setCatalogHits(hits)
    } catch {
      setCatalogHits([])
      setSearchError(t('pcGames.linkSearchError'))
    } finally {
      setSearching(false)
    }
  }

  const handleChooseHit = async (hit: ExternalCatalogHitDto) => {
    try {
      const next = await externalGamesSetLink(game.key, hit.gameId, hit.title, hit.cover)
      qc.setQueryData(EXTERNAL_GAMES_QUERY_KEY, next)
      setPickerOpen(false)
      push(sysToast(t('pcGames.linkSaved'), 'Success'))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleUnlink = async () => {
    try {
      const next = await externalGamesSetLink(game.key, null, null, null)
      qc.setQueryData(EXTERNAL_GAMES_QUERY_KEY, next)
      push(sysToast(t('pcGames.linkCleared')))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleLaunch = async () => {
    setLaunching(true)
    try {
      await externalGamesLaunch(game.key)
      push(sysToast(t('pcGames.launchingToast', { title: displayTitle })))
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    } finally {
      setLaunching(false)
    }
  }

  const handleIgnore = async () => {
    try {
      const next = await externalGamesSetIgnored(game.key, true)
      qc.setQueryData(EXTERNAL_GAMES_QUERY_KEY, next)
      navigate('/library')
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  return (
    <div>
      <div className={s.heroCard}>
        <div className={s.coverBox}>
          {game.cover ? (
            <img src={game.cover} alt="" className={s.coverImg} />
          ) : (
            <span className={s.coverInitials}>{initials(displayTitle)}</span>
          )}
        </div>

        <div className={s.heroInfo}>
          <div className={s.badges}>
            <Badge appearance="filled" color="brand">
              PC
            </Badge>
            <Badge appearance="tint" color="informative">
              {t(`pcGames.store.${game.store}`)}
            </Badge>
            {game.running && (
              <Badge appearance="filled" color="success">
                {t('pcGames.runningBadge')}
              </Badge>
            )}
            {game.gameId ? (
              <Badge appearance="outline" color="brand">
                {t('pcGames.statusLinkedBadge', { title: game.alvanistaTitle ?? game.title })}
              </Badge>
            ) : (
              <Badge appearance="outline" color="warning">
                {t('pcGames.unlinked')}
              </Badge>
            )}
          </div>

          <Text as="h1" className={s.title}>
            {displayTitle}
          </Text>

          {game.installDir && (
            <Caption1 className={s.muted}>
              <FolderOpenRegular /> {game.installDir}
            </Caption1>
          )}

          <div className={s.actions}>
            {game.launchable && (
              <Button
                appearance="primary"
                size="large"
                icon={<PlayRegular />}
                disabled={launching || game.running}
                onClick={() => void handleLaunch()}
              >
                {game.running ? t('pcGames.runningBadge') : t('pcGames.launchAction')}
              </Button>
            )}
            <Button
              appearance="secondary"
              icon={<LinkRegular />}
              onClick={openPicker}
            >
              {game.gameId ? t('pcGames.changeLinkAction') : t('pcGames.linkAction')}
            </Button>
            {game.gameId && (
              <Button
                appearance="subtle"
                icon={<LinkDismissRegular />}
                onClick={() => void handleUnlink()}
              >
                {t('pcGames.unlinkAction')}
              </Button>
            )}
            <Button
              appearance="subtle"
              icon={<EyeOffRegular />}
              onClick={() => void handleIgnore()}
            >
              {t('pcGames.ignoreAction')}
            </Button>
            <Button
              appearance="subtle"
              icon={<SettingsRegular />}
              onClick={() => navigate('/settings/jogos-pc')}
            >
              {t('pcGames.openSettingsAction')}
            </Button>
          </div>
        </div>
      </div>

      <TabList
        className={mergeClasses(tb.tabs, 'reemu-on-wallpaper')}
        selectedValue={tab}
        onTabSelect={(_, d) => setTab(d.value as DetailTab)}
      >
        <Tab value="overview">{t('pcGames.detailOverviewTab')}</Tab>
        <Tab value="gamelog">{t('pcGames.detailLogTab')}</Tab>
        <Tab value="achievements">{t('pcGames.detailAchievementsTab')}</Tab>
        {canShowGameRankings && (
          <Tab value="rankings">{t('pcGames.detailRankingsTab')}</Tab>
        )}
      </TabList>

      <div className={s.panel}>
        {tab === 'overview' && (
          <>
            {game.gameId ? (
              alvaConnected && hasCollectionScope ? (
                <AlvanistaCollectionBar
                  gameUuid={game.gameId}
                  systemId="pc"
                  playTimeSeconds={0}
                />
              ) : (
                <AlvanistaCollectionConnectPrompt connected={alvaConnected} />
              )
            ) : (
              <MessageBar intent="info">
                <MessageBarBody>{t('pcGames.statusUnlinkedHint')}</MessageBarBody>
              </MessageBar>
            )}

            <BlockGroup title={t('pcGames.detailFactsTitle')}>
              <div className={s.factCard}>
                <Body1Strong>{t(`pcGames.store.${game.store}`)}</Body1Strong>
                {game.installDir && (
                  <Body1 className={s.muted}>
                    {t('pcGames.detailInstallDir')}: {game.installDir}
                  </Body1>
                )}
                {game.storeId && game.store !== 'local' && game.store !== 'custom' && (
                  <Caption1 className={s.muted}>
                    {t('pcGames.detailStoreId')}: {game.storeId}
                  </Caption1>
                )}
              </div>
            </BlockGroup>
          </>
        )}

        {tab === 'gamelog' && (
          <GameLogPanel
            romId=""
            gameUuid={game.gameId ?? null}
            inGame={game.running}
            onPickCatalogGame={openPicker}
          />
        )}

        {tab === 'achievements' && (
          <GameAchievementsPanel
            romId=""
            gameUuid={game.gameId ?? null}
            systemId={game.store === 'xbox' ? 'xbox' : 'pc'}
            onPickCatalogGame={openPicker}
            onNavigateSettings={() => navigate('/settings/conquistas')}
            onNavigateAlvanistaSettings={() => navigate('/settings/perfil')}
          />
        )}

        {tab === 'rankings' && canShowGameRankings && (
          <GameRankingsPanel
            romId=""
            gameUuid={game.gameId ?? null}
            onPickCatalogGame={openPicker}
            onNavigateSettings={() => navigate('/settings/perfil')}
          />
        )}
      </div>

      <FullscreenDialog
        open={pickerOpen}
        onClose={() => setPickerOpen(false)}
        title={t('pcGames.linkPanelTitle', { title: game.title })}
      >
        <div className={s.pickerBody}>
          <div className={s.pickerSearch}>
            <Input
              className={s.pickerInput}
              value={catalogQuery}
              placeholder={t('pcGames.linkSearchPlaceholder')}
              onChange={(_, d) => setCatalogQuery(d.value)}
              onKeyDown={(e) => {
                if (e.key === 'Enter') void runSearch()
              }}
            />
            <Button
              appearance="primary"
              icon={searching ? <Spinner size="tiny" /> : <SearchRegular />}
              disabled={searching || !catalogQuery.trim()}
              onClick={() => void runSearch()}
            >
              {searching ? t('pcGames.linkSearching') : t('pcGames.linkSearchAction')}
            </Button>
          </div>

          {searchError && (
            <MessageBar intent="warning">
              <MessageBarBody>{searchError}</MessageBarBody>
            </MessageBar>
          )}

          {hasSearched && !searching && !searchError && catalogHits.length === 0 && (
            <Caption1 className={s.muted}>{t('pcGames.linkNoResults')}</Caption1>
          )}

          {catalogHits.length > 0 && (
            <div className={s.hitList}>
              {catalogHits.map((hit) => (
                <div key={hit.gameId} className={s.hitRow}>
                  <div>
                    <Body1Strong>{hit.title}</Body1Strong>
                    {hit.releaseDate && (
                      <div>
                        <Caption1 className={s.muted}>{hit.releaseDate}</Caption1>
                      </div>
                    )}
                  </div>
                  <Button
                    size="small"
                    appearance="primary"
                    onClick={() => void handleChooseHit(hit)}
                  >
                    {t('pcGames.linkChoose')}
                  </Button>
                </div>
              ))}
            </div>
          )}
        </div>
      </FullscreenDialog>
    </div>
  )
}

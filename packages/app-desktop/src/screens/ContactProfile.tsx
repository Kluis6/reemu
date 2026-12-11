import { Badge, Body1, Button, Caption1, makeStyles, tokens } from '@fluentui/react-components'
import { PeopleRegular } from '@fluentui/react-icons'
import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { useNavigate, useParams } from 'react-router-dom'
import { AchievementSeal } from '../components/AchievementSeal'
import { EmptyState, LoadingState } from '../components/EmptyState'
import { GameCard } from '../components/GameCard'
import { SectionHeader } from '../components/SectionHeader'
import { ALVANISTA_CACHED_KEY } from '../hooks/useEffectiveProfile'
import { socialErrorCode, useAlvanistaFriends, useNetworkShowOnline } from '../hooks/useSocial'
import { formatFriendActivity } from '../lib/networkCatalog'
import { platformLabel } from '../lib/platform'
import {
  alvanistaCachedStatus,
  alvanistaContactCheckins,
  alvanistaContactProfile,
  alvanistaOpenGame,
  alvanistaOpenUser,
  listRoms,
  type RomEntry,
} from '../lib/tauri'
import { ProfileGallery } from './profile/ProfileGallery'
import { ProfileLayout } from './profile/ProfileLayout'
import { pickText } from './profile/profileData'

const GAME_UUID = /^[\da-f]{8}-[\da-f]{4}-[\da-f]{4}-[\da-f]{4}-[\da-f]{12}$/i

const useStyles = makeStyles({
  stats: {
    display: 'grid',
    gridTemplateColumns: 'repeat(4, minmax(0, 1fr))',
    gap: '10px',
    marginTop: '12px',
    '@media (max-width: 860px)': { gridTemplateColumns: 'repeat(2, minmax(0, 1fr))' },
  },
  stat: {
    minWidth: 0,
    borderTop: `1px solid ${tokens.colorNeutralStroke2}`,
    paddingTop: '10px',
  },
  statValue: { fontSize: '26px', fontFamily: 'var(--reemuFontDisplay)', lineHeight: 1.2 },
  statLabel: { color: tokens.colorNeutralForeground2, fontSize: tokens.fontSizeBase200, marginTop: '2px' },
  platforms: {
    display: 'flex',
    flexWrap: 'wrap',
    gap: '8px',
    marginTop: '12px',
  },
  platformChip: {
    display: 'inline-flex',
    alignItems: 'center',
    gap: '6px',
    padding: '4px 10px',
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: 'var(--reemuSurface2)',
    fontSize: tokens.fontSizeBase200,
  },
  muted: { color: tokens.colorNeutralForeground2 },
  seal: { width: '82%', justifySelf: 'center', alignSelf: 'start' },
  galleryActions: { display: 'flex', flexWrap: 'wrap', alignItems: 'center', gap: '8px' },
})

export function ContactProfile() {
  const { t, i18n } = useTranslation()
  const s = useStyles()
  const { contactId } = useParams()
  const navigate = useNavigate()
  const [showOnline] = useNetworkShowOnline()
  const [openGallery, setOpenGallery] = useState<'finished' | 'checkins' | null>(null)

  const status = useQuery({
    queryKey: ALVANISTA_CACHED_KEY,
    queryFn: alvanistaCachedStatus,
    retry: false,
  })
  const account = status.data
  const connected = Boolean(account?.connected && !account.ended)
  const canRead = connected && Boolean(account?.scopes?.includes('friends:read'))
  const friends = useAlvanistaFriends(canRead, account?.username, account?.connected_at, showOnline)
  const error = friends.isError ? socialErrorCode(friends.error) : null

  const accountMissing = !connected || error === 'no_account'
  const permissionMissing = !canRead || error === 'needs_consent'
  const contact =
    !accountMissing && !permissionMissing
      ? friends.data?.find((friend) => friend.id === contactId)
      : undefined

  const publicCard = useQuery({
    queryKey: ['alvanista-contact-profile', account?.username, account?.connected_at, contact?.id, contact?.username],
    queryFn: () => alvanistaContactProfile(contact!.username),
    enabled: Boolean(contact?.username) && canRead,
    staleTime: 2 * 60 * 1000,
    refetchOnWindowFocus: false,
    retry: false,
  })

  const checkins = useInfiniteQuery({
    queryKey: ['alvanista-contact-checkins', account?.username, account?.connected_at, contact?.id],
    queryFn: ({ pageParam }) => alvanistaContactCheckins(contact!.id, pageParam),
    enabled: Boolean(contact?.id) && canRead,
    initialPageParam: 1,
    getNextPageParam: (page) => page.nextPage ?? undefined,
    staleTime: 2 * 60 * 1000,
    refetchOnWindowFocus: false,
    retry: false,
  })

  const romsQuery = useQuery({
    queryKey: ['roms'],
    queryFn: listRoms,
    enabled: Boolean(contact) && canRead,
    retry: false,
  })

  const {
    fetchNextPage: nextCheckins,
    hasNextPage: hasMoreCheckins,
    isFetching: fetchingCheckins,
    isError: checkinsFailed,
  } = checkins

  useEffect(() => {
    if (
      (openGallery === 'checkins' || openGallery === 'finished') &&
      hasMoreCheckins &&
      !fetchingCheckins &&
      !checkinsFailed
    ) {
      void nextCheckins({ cancelRefetch: false })
    }
  }, [openGallery, hasMoreCheckins, fetchingCheckins, checkinsFailed, nextCheckins])

  const localByUuid = useMemo(() => {
    const map = new Map<string, RomEntry>()
    for (const rom of romsQuery.data ?? []) {
      const id = rom.gameUuid?.toLowerCase()
      if (id && GAME_UUID.test(id) && !map.has(id)) {
        map.set(id, rom)
      }
    }
    return map
  }, [romsQuery.data])

  if (status.isPending || (canRead && friends.isPending)) return <LoadingState />

  if (!contact) {
    let message = t('network.contactUnavailable')
    let action = <Button onClick={() => navigate('/rede')}>{t('nav.network')}</Button>
    if (status.isError || (!accountMissing && !permissionMissing && friends.isError)) {
      message = t('network.offlineHint')
      const retry = status.isError ? status.refetch : friends.refetch
      action = <Button onClick={() => void retry()}>{t('network.retry')}</Button>
    } else if (accountMissing) {
      message = t('network.notConnectedHint')
    } else if (permissionMissing) {
      message = t('network.consentHint')
    }

    return (
      <EmptyState art={<PeopleRegular />} title={t('network.contactTitle')} action={action} size="large">
        {message}
      </EmptyState>
    )
  }

  const card = publicCard.data ?? null
  const restricted = card?.state === 'restricted'
  const activity = formatFriendActivity(contact, showOnline)
  const checkinRows = [
    ...new Map(
      (checkins.data?.pages ?? [])
        .flatMap((page) => page.items)
        .map((entry) => [entry.id, entry]),
    ).values(),
  ]

  const finished = new Map<string, { title: string; cover: string | null }>()
  const commonGames: RomEntry[] = []
  const seenCommon = new Set<string>()
  for (const entry of checkinRows) {
    const id = entry.gameId?.toLowerCase() ?? ''
    if (!id) continue
    const localRom = localByUuid.get(id)
    if (localRom && !seenCommon.has(id)) {
      seenCommon.add(id)
      commonGames.push(localRom)
    }
    if (
      (entry.status === 'finished' || entry.status === 'completed') &&
      (localRom?.title || entry.title) &&
      !finished.has(id)
    ) {
      finished.set(id, {
        title: localRom?.title ?? entry.title!,
        cover: localRom?.boxart ?? entry.coverUrl,
      })
    }
  }

  const openGameOrContact = (gameId: string | null) => {
    const clean = gameId?.toLowerCase() ?? ''
    const localRom = clean ? localByUuid.get(clean) : undefined
    if (localRom) {
      navigate(`/rom/${localRom.id}`)
    } else if (clean && GAME_UUID.test(clean)) {
      void alvanistaOpenGame(clean).catch(() => {})
    } else {
      void alvanistaOpenUser(contact.username).catch(() => {})
    }
  }

  const statsItems = [
    card?.proofs?.collection?.games != null
      ? { key: 'collection', label: t('network.contactStatCollection'), value: card.proofs.collection.games }
      : null,
    card?.ledger?.finished != null
      ? { key: 'finished', label: t('network.contactStatFinished'), value: card.ledger.finished }
      : null,
    card?.proofs?.trophies?.count != null
      ? { key: 'trophies', label: t('network.contactStatTrophies'), value: card.proofs.trophies.count }
      : null,
    card?.ledger?.hours != null
      ? { key: 'hours', label: t('network.contactStatHours'), value: card.ledger.hours }
      : null,
  ].filter((x): x is { key: string; label: string; value: number } => x !== null)

  const badges = card?.badges
  const platforms = card?.platforms ?? []

  const checkinsState = checkinsFailed ? (
    <Button
      onClick={() => void (checkins.isFetchNextPageError ? nextCheckins() : checkins.refetch())}
    >
      {t('common.retry')}
    </Button>
  ) : hasMoreCheckins || fetchingCheckins ? (
    <span role="status">{t('common.loading')}</span>
  ) : undefined

  const noPublicEntries = <Caption1 className={s.muted}>{t('network.contactNoPublicEntries')}</Caption1>

  const sidebar = (
    <>
      {badges?.recent?.length ? (
        <ProfileGallery
          title={t('profilePage.badgesTitle')}
          testId="contact-alvanista-badges"
          description={
            badges.count > badges.recent.length
              ? t('profilePage.recentBadgesHint', { count: badges.count })
              : undefined
          }
          items={badges.recent.map((badge, idx) => (
            <AchievementSeal
              key={`${badge.name}-${idx}`}
              src={badge.icon_url}
              name={pickText(badge.names, i18n.language) ?? badge.name}
              className={s.seal}
            />
          ))}
        />
      ) : null}

      {commonGames.length > 0 && (
        <ProfileGallery
          title={t('network.contactCommonGamesTitle')}
          testId="contact-common-games"
          description={t('network.contactCommonGamesHint')}
          items={commonGames.map((rom) => (
            <GameCard
              key={rom.id}
              title={rom.title}
              badge={platformLabel(rom.systemId)}
              boxart={rom.boxart}
              onClick={() => navigate(`/rom/${rom.id}`)}
            />
          ))}
        />
      )}

      <ProfileGallery
        title={t('profilePage.finishedTitle')}
        testId="contact-alvanista-finished"
        description={t('network.contactFinishedHint')}
        footer={
          <div className={s.galleryActions}>
            {checkinsState ?? (!finished.size && noPublicEntries)}
          </div>
        }
        onOpenChange={(active) => setOpenGallery(active ? 'finished' : null)}
        items={[...finished].map(([id, game]) => (
          <GameCard
            key={id}
            title={game.title}
            boxart={game.cover}
            onClick={() => openGameOrContact(id)}
          />
        ))}
      />

      <ProfileGallery
        title={t('profilePage.checkinsTitle')}
        testId="contact-alvanista-checkins"
        description={t('network.contactCheckinsHint')}
        footer={
          <div className={s.galleryActions}>
            {checkinsState ?? (!checkinRows.length && noPublicEntries)}
          </div>
        }
        onOpenChange={(active) => setOpenGallery(active ? 'checkins' : null)}
        items={checkinRows.map((entry) => {
          const time = Date.parse(entry.createdAt ?? '')
          const localRom = entry.gameId ? localByUuid.get(entry.gameId.toLowerCase()) : undefined
          return (
            <GameCard
              key={entry.id}
              title={localRom?.title ?? entry.title ?? t('profilePage.checkin')}
              badge={Number.isFinite(time) ? new Date(time).toLocaleDateString(i18n.language) : undefined}
              boxart={localRom?.boxart ?? entry.coverUrl}
              onClick={() => openGameOrContact(entry.gameId)}
            />
          )
        })}
      />
    </>
  )

  return (
    <ProfileLayout
      key={contact.id}
      hero={{
        contactUsername: contact.username,
        contactId: contact.id,
        card,
        profile: {
          name: contact.username,
          avatar: 'preset:1',
          avatarUrl: card?.identity?.avatar_url ?? contact.avatarUrl,
          bio: card?.identity?.bio ?? null,
          bannerUrl: card?.identity?.hero_url ?? null,
          source: 'alvanista',
          tierColors: card?.identity?.tier?.colors ?? null,
        },
      }}
      sidebar={sidebar}
    >
      {showOnline && contact.online && (
        <section>
          <SectionHeader
            title={t('network.contactActivityTitle')}
            subtitle={activity ?? undefined}
            right={<Badge color="success">{t('network.onlineBadge')}</Badge>}
            onCard
          />
        </section>
      )}

      {restricted && (
        <section data-testid="contact-restricted">
          <SectionHeader title={t('network.contactOverviewTitle')} onCard />
          <Body1 className={s.muted}>{t('network.contactRestrictedHint')}</Body1>
        </section>
      )}

      {statsItems.length > 0 && (
        <section data-testid="contact-alvanista-stats">
          <SectionHeader title={t('network.contactOverviewTitle')} onCard />
          <div className={s.stats}>
            {statsItems.map((item) => (
              <div key={item.key} className={s.stat}>
                <div className={s.statValue}>{item.value.toLocaleString(i18n.language)}</div>
                <div className={s.statLabel}>{item.label}</div>
              </div>
            ))}
          </div>
        </section>
      )}

      {platforms.length > 0 && (
        <section data-testid="contact-alvanista-platforms">
          <SectionHeader title={t('network.contactPlatformsTitle')} onCard />
          <div className={s.platforms}>
            {platforms.map((p) => (
              <span key={p.label} className={s.platformChip}>
                <strong>{p.label}</strong>
                <Caption1 className={s.muted}>{p.count}</Caption1>
              </span>
            ))}
          </div>
        </section>
      )}
    </ProfileLayout>
  )
}

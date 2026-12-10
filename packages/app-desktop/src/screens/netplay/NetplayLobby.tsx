import {
  Avatar,
  Badge,
  Body1,
  Button,
  Caption1,
  Input,
  MessageBar,
  MessageBarBody,
  Spinner,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { useQuery } from '@tanstack/react-query'
import { useEffect, useMemo, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { AlvanistaButton } from '../../components/AlvanistaButton'
import { FullscreenDialog } from '../../components/FullscreenDialog'
import { SelectBlock, ToggleBlock } from '../../components/SettingBlock'
import { useAlvanistaCachedStatus } from '../../hooks/useCreatorRadar'
import {
  isNetplayAuthorized,
  useNetplayConsent,
} from '../../hooks/useNetplayConsent'
import { errorText } from '../../lib/errors'
import {
  alvanistaFriends,
  getNetplaySettings,
  netplayCancel,
  netplayCoreVerified,
  netplayInvite,
  netplaySetInputDelay,
  type PartnerFriend,
} from '../../lib/tauri'
import { useNetplayStore } from '../../stores/useNetplayStore'
import { NetplayGameCard } from './NetplayGameCard'

const useStyles = makeStyles({
  layout: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalL,
  },
  controls: {
    display: 'grid',
    gridTemplateColumns: 'repeat(auto-fit, minmax(min(280px, 100%), 1fr))',
    gap: tokens.spacingHorizontalM,
    alignItems: 'center',
  },
  waitingBox: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    flexWrap: 'wrap',
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground2,
  },
  waitingInfo: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    flexWrap: 'wrap',
  },
  friendsList: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalS,
  },
  friendRow: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    padding: `${tokens.spacingVerticalS} ${tokens.spacingHorizontalM}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground2,
    flexWrap: 'wrap',
  },
  friendLeft: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalM,
    minWidth: 0,
  },
  friendMeta: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: '2px',
    minWidth: 0,
  },
  friendTitleRow: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    flexWrap: 'wrap',
  },
  muted: {
    color: tokens.colorNeutralForeground3,
  },
  consentBox: {
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'flex-start',
    rowGap: tokens.spacingVerticalM,
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground2,
  },
  consentWaiting: {
    display: 'flex',
    alignItems: 'center',
    flexWrap: 'wrap',
    gap: tokens.spacingHorizontalM,
  },
})

function friendlyNetplayError(
  raw: unknown,
  translate: (key: string) => string,
): string {
  const code = errorText(raw)
    .replace(/^Error:\s*/i, '')
    .trim()
  const key = `netplay.errors.${code}`
  const localized = translate(key)
  if (localized && localized !== key) return localized
  return translate('netplay.errors.failed')
}

function friendsQueryErrorIsConsent(msg: string | null): boolean {
  return Boolean(msg && msg.includes('jogar online'))
}

export function NetplayLobby({
  open,
  onClose,
  romId,
  coreId,
  coreVersion,
}: {
  open: boolean
  onClose: () => void
  romId: string
  coreId: string
  coreVersion: string | null
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const status = useNetplayStore((st) => st.status)

  const [search, setSearch] = useState('')
  const [delayOverride, setDelayOverride] = useState<number | null>(null)
  const [romOfferOverride, setRomOfferOverride] = useState<boolean | null>(null)
  const [invitingId, setInvitingId] = useState<string | null>(null)
  const [errorMsg, setErrorMsg] = useState<string | null>(null)
  const [nowMs, setNowMs] = useState(() => Date.now())

  const alvaStatus = useAlvanistaCachedStatus()
  const consent = useNetplayConsent()
  const alvaLoaded = alvaStatus.isSuccess && alvaStatus.data !== undefined
  const alvaConnected = Boolean(
    alvaStatus.data?.connected && !alvaStatus.data?.ended,
  )
  const needsAuthInLobby =
    (alvaLoaded && !isNetplayAuthorized(alvaStatus.data)) ||
    (friendsQueryErrorIsConsent(errorMsg) && !isNetplayAuthorized(alvaStatus.data))

  const friendsQuery = useQuery({
    queryKey: ['alvanista-friends', 'netplay-lobby'],
    queryFn: alvanistaFriends,
    enabled: open && (!alvaLoaded || isNetplayAuthorized(alvaStatus.data)),
    retry: false,
  })

  const verifiedQuery = useQuery({
    queryKey: ['netplay-core-verified', coreId, romId],
    queryFn: () => netplayCoreVerified(coreId, romId),
    enabled: open && Boolean(coreId),
    staleTime: Infinity,
    retry: false,
  })

  const settingsQuery = useQuery({
    queryKey: ['netplay-settings'],
    queryFn: getNetplaySettings,
    enabled: open,
    retry: false,
  })

  const isHosting = status.phase === 'hosting'

  useEffect(() => {
    if (!open || !isHosting) return
    const timer = window.setInterval(() => {
      setNowMs(Date.now())
    }, 1000)
    return () => window.clearInterval(timer)
  }, [open, isHosting])

  const selectedDelay = delayOverride ?? settingsQuery.data?.inputDelay ?? 0
  const romOffer =
    romOfferOverride ?? settingsQuery.data?.romOfferDefault ?? false

  const delayOptions = useMemo(
    () => [
      { value: '0', label: t('netplay.lobby.inputDelayAuto') },
      { value: '1', label: t('netplay.lobby.inputDelayFrames', { n: 1 }) },
      { value: '2', label: t('netplay.lobby.inputDelayFrames', { n: 2 }) },
      { value: '3', label: t('netplay.lobby.inputDelayFrames', { n: 3 }) },
      { value: '4', label: t('netplay.lobby.inputDelayFrames', { n: 4 }) },
    ],
    [t],
  )

  const sortedFriends = useMemo(() => {
    const q = search.trim().toLowerCase()
    const list: PartnerFriend[] = (friendsQuery.data ?? []).filter((f) =>
      q ? f.username.toLowerCase().includes(q) : true,
    )
    return [...list].sort((a, b) => {
      if (a.online !== b.online) return a.online ? -1 : 1
      return a.username.localeCompare(b.username)
    })
  }, [friendsQuery.data, search])

  const handleDelayChange = (val: string) => {
    const frames = Number(val)
    if (Number.isNaN(frames) || frames < 0 || frames > 4) return
    setDelayOverride(frames)
    void netplaySetInputDelay(frames).catch(() => {})
  }

  const handleInvite = (friend: PartnerFriend) => {
    setErrorMsg(null)
    setInvitingId(friend.id)
    setNowMs(Date.now())
    void netplayInvite(friend.id, romId, romOffer)
      .catch((err: unknown) => {
        const translate = t as unknown as (k: string) => string
        setErrorMsg(friendlyNetplayError(err, translate))
      })
      .finally(() => {
        setInvitingId(null)
      })
  }

  const handleCancel = () => {
    setErrorMsg(null)
    void netplayCancel().catch((err: unknown) => {
      const translate = t as unknown as (k: string) => string
      setErrorMsg(friendlyNetplayError(err, translate))
    })
  }

  const peerName = useMemo(() => {
    const peer = status.peer
    if (!peer) return ''
    const matched = (friendsQuery.data ?? []).find((f) => f.id === peer.alvaId)
    return matched?.username ?? peer.username
  }, [friendsQuery.data, status.peer])

  const secondsLeft = useMemo(() => {
    if (!status.expiresAt) return 0
    const parsed = Date.parse(status.expiresAt)
    if (Number.isNaN(parsed)) return 0
    return Math.max(0, Math.round((parsed - nowMs) / 1000))
  }, [status.expiresAt, nowMs])

  return (
    <FullscreenDialog open={open} onClose={onClose} title={t('netplay.lobby.title')}>
      <div className={s.layout}>
        <NetplayGameCard
          coreId={coreId}
          coreVersion={coreVersion}
          verified={verifiedQuery.data ?? null}
          gameIdKnown={status.gameIdKnown}
        />

        {errorMsg && (
          <MessageBar intent="error">
            <MessageBarBody>{errorMsg}</MessageBarBody>
          </MessageBar>
        )}

        {isHosting ? (
          <div className={s.waitingBox}>
            <div className={s.waitingInfo}>
              <Body1>{t('netplay.lobby.waiting', { name: peerName })}</Body1>
              <Badge appearance="tint" color="informative">
                {t('netplay.lobby.waitingLeft', { s: secondsLeft })}
              </Badge>
            </div>
            <Button appearance="secondary" onClick={handleCancel}>
              {t('netplay.lobby.cancel')}
            </Button>
          </div>
        ) : needsAuthInLobby ||
          errorText(friendsQuery.error).includes('needs_consent') ||
          errorText(friendsQuery.error).includes('no_account') ? (
          <div className={s.consentBox}>
            <Body1>
              {alvaConnected
                ? t('netplay.settings.needsScopeDesc')
                : t('netplay.settings.needsAccountDesc')}
            </Body1>
            {consent.connecting ? (
              <div className={s.consentWaiting}>
                <Spinner size="tiny" />
                <Body1>{t('alvanista.waiting')}</Body1>
                <Button appearance="secondary" onClick={consent.cancel}>
                  {t('alvanista.cancel')}
                </Button>
              </div>
            ) : alvaConnected ? (
              <Button appearance="primary" onClick={consent.connect}>
                {t('netplay.authorizeAction')}
              </Button>
            ) : (
              <AlvanistaButton onClick={consent.connect} />
            )}
            {consent.outcome && (
              <MessageBar intent="warning">
                <MessageBarBody>
                  {t(`alvanista.${consent.outcome}`)}
                </MessageBarBody>
              </MessageBar>
            )}
          </div>
        ) : (
          <>
            <div className={s.controls}>
              <Input
                value={search}
                onChange={(_, d) => setSearch(d.value)}
                placeholder={t('netplay.lobby.searchFriends')}
                aria-label={t('netplay.lobby.searchFriends')}
              />
              <SelectBlock
                compact
                label={t('netplay.lobby.inputDelay')}
                value={String(selectedDelay)}
                options={delayOptions}
                onChange={handleDelayChange}
              />
            </div>

            <ToggleBlock
              label={t('netplay.lobby.romOfferLabel')}
              checked={romOffer}
              busy={invitingId !== null}
              onChange={setRomOfferOverride}
            />

            {romOffer && (
              <MessageBar intent="info">
                <MessageBarBody>
                  {t('netplay.lobby.romOfferNotice')}
                </MessageBarBody>
              </MessageBar>
            )}

            {friendsQuery.isSuccess && (friendsQuery.data?.length ?? 0) === 0 ? (
              <Caption1 className={s.muted}>{t('netplay.lobby.noFriends')}</Caption1>
            ) : (
              <div className={s.friendsList}>
                {sortedFriends.map((friend) => (
                  <div key={friend.id} className={s.friendRow}>
                    <div className={s.friendLeft}>
                      <Avatar
                        name={friend.username}
                        image={friend.avatarUrl ? { src: friend.avatarUrl } : undefined}
                        size={36}
                      />
                      <div className={s.friendMeta}>
                        <div className={s.friendTitleRow}>
                          <Body1>{friend.username}</Body1>
                          <Badge
                            appearance="tint"
                            color={friend.online ? 'success' : 'subtle'}
                          >
                            {friend.online
                              ? t('netplay.lobby.online')
                              : t('netplay.lobby.offline')}
                          </Badge>
                        </div>
                        {friend.playingNow && (
                          <Caption1 className={s.muted}>
                            {friend.playingNow.title
                              ? `${t('netplay.lobby.playingNow')}: ${friend.playingNow.title}`
                              : t('netplay.lobby.playingNow')}
                          </Caption1>
                        )}
                      </div>
                    </div>
                    <Button
                      appearance="primary"
                      disabled={invitingId !== null}
                      onClick={() => handleInvite(friend)}
                    >
                      {t('netplay.lobby.invite')}
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </>
        )}
      </div>
    </FullscreenDialog>
  )
}

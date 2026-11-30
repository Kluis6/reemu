import { Badge, Button } from '@fluentui/react-components'
import { PeopleRegular } from '@fluentui/react-icons'
import { useQuery } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'
import { useNavigate, useParams } from 'react-router-dom'
import { EmptyState, LoadingState } from '../components/EmptyState'
import { SectionHeader } from '../components/SectionHeader'
import { ALVANISTA_CACHED_KEY } from '../hooks/useEffectiveProfile'
import { socialErrorCode, useAlvanistaFriends, useNetworkShowOnline } from '../hooks/useSocial'
import { formatFriendActivity } from '../lib/networkCatalog'
import { alvanistaCachedStatus } from '../lib/tauri'
import { ProfileLayout } from './profile/ProfileLayout'

export function ContactProfile() {
  const { t } = useTranslation()
  const { contactId } = useParams()
  const navigate = useNavigate()
  const [showOnline] = useNetworkShowOnline()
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

  if (status.isPending || (canRead && friends.isPending)) return <LoadingState />

  const accountMissing = !connected || error === 'no_account'
  const permissionMissing = !canRead || error === 'needs_consent'
  const contact = !accountMissing && !permissionMissing
    ? friends.data?.find((friend) => friend.id === contactId)
    : undefined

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

  const activity = formatFriendActivity(contact, showOnline)
  return (
    <ProfileLayout
      key={contact.id}
      hero={{
        contactUsername: contact.username,
        profile: {
          name: contact.username,
          avatar: 'preset:1',
          avatarUrl: contact.avatarUrl,
          bio: null,
          bannerUrl: null,
          source: 'alvanista',
          tierColors: null,
        },
      }}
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
    </ProfileLayout>
  )
}

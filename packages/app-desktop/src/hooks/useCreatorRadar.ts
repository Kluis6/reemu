import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'
import { useTranslation } from 'react-i18next'
import { useLocation, useNavigate } from 'react-router-dom'
import { isLiveKind, isPodcastKind } from '../lib/creatorRadarCatalog'
import {
  alvanistaCachedStatus,
  alvanistaRadarFeed,
  onCreatorRadarFeed,
  onCreatorRadarNotification,
  type RadarFeed,
  type RadarNotification,
} from '../lib/tauri'
import { useNotificationStore } from '../stores/useNotificationStore'
import { useToastStore } from '../stores/useToastStore'
import { ALVANISTA_CACHED_KEY } from './useEffectiveProfile'

export const RADAR_FEED_KEY = ['alvanista-radar', 'feed'] as const

export function useAlvanistaCachedStatus() {
  return useQuery({
    queryKey: ALVANISTA_CACHED_KEY,
    queryFn: alvanistaCachedStatus,
    retry: false,
  })
}

export function useCreatorRadarFeed(enabled = true) {
  const alva = useAlvanistaCachedStatus()
  const hasScope = Boolean(
    alva.data?.connected && !alva.data?.ended && alva.data?.scopes?.includes('roster'),
  )

  return useQuery<RadarFeed>({
    queryKey: RADAR_FEED_KEY,
    queryFn: alvanistaRadarFeed,
    enabled: enabled && hasScope,
    retry: false,
    staleTime: 60_000,
  })
}

/**
 * Escuta atualizacoes em segundo plano do Radar de Criadores vindas do poller
 * Rust (`creator-radar-feed` e `creator-radar-notification`), alimentando o
 * cache do React Query, o sino lateral (`NotificationBell`) e toasts discretos
 * fora de partidas ativas.
 */
export function useCreatorRadarEvents() {
  const { t } = useTranslation()
  const qc = useQueryClient()
  const navigate = useNavigate()
  const { pathname } = useLocation()
  const upsertNotification = useNotificationStore((s) => s.upsert)
  const pushToast = useToastStore((s) => s.push)

  useEffect(() => {
    let cancelled = false
    let unlistenFeed: (() => void) | null = null
    let unlistenNotif: (() => void) | null = null

    void onCreatorRadarFeed((feed) => {
      if (cancelled) return
      qc.setQueryData(RADAR_FEED_KEY, feed)
    }).then((fn) => {
      if (cancelled) fn()
      else unlistenFeed = fn
    })

    void onCreatorRadarNotification((notif: RadarNotification) => {
      if (cancelled) return
      const route = `/radar?focus=${encodeURIComponent(notif.id)}`
      const parsedAt = Date.parse(notif.publishedAt)
      const at = Number.isFinite(parsedAt) ? parsedAt : Date.now()
      const communityLabel = notif.communityName || notif.communitySlug
      const handleLabel = notif.publisherHandle ? `@${notif.publisherHandle}` : communityLabel

      const notifTitle = isLiveKind(notif.kind)
        ? t('creatorRadar.notifLiveTitle', { community: communityLabel })
        : isPodcastKind(notif.kind)
          ? t('creatorRadar.notifPodcastTitle', { community: communityLabel })
          : t('creatorRadar.notifVideoTitle', { community: communityLabel })

      const summary = `${notif.title} · ${handleLabel}`

      upsertNotification({
        id: `creator-radar:${notif.id}`,
        kind: 'creatorRadar',
        title: notifTitle,
        summary,
        at,
        read: false,
        radar: notif,
        route,
      })

      // Evita interromper partida ativa em `/play/:romId`
      if (!window.location.hash.startsWith('#/play/')) {
        pushToast({
          id: `creator-radar-toast:${notif.id}`,
          source: 'System',
          variant: isLiveKind(notif.kind) ? 'Warning' : 'Info',
          title: notifTitle,
          message: notif.title,
          detail: handleLabel,
          durationMs: 7000,
          action: {
            label: isPodcastKind(notif.kind)
              ? t('creatorRadar.listenNow')
              : t('creatorRadar.watchNow'),
            onClick: () => {
              void navigate(route)
            },
          },
        })
      }
    }).then((fn) => {
      if (cancelled) fn()
      else unlistenNotif = fn
    })

    return () => {
      cancelled = true
      unlistenFeed?.()
      unlistenNotif?.()
    }
  }, [navigate, pathname, pushToast, qc, t, upsertNotification])
}

export { ALVANISTA_CACHED_KEY }

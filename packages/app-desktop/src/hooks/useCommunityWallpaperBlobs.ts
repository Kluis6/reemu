import { useEffect, useState } from 'react'
import {
  readCommunityWallpaperMedia,
  readCommunityWallpaperPreview,
  type ActiveCommunityWallpaper,
  type CommunityLocalizedText,
} from '../lib/tauri'

/**
 * "Reduzir movimento" do app (`data-reduce-motion` no `<html>`, `lib/uiPrefs.ts`)
 * ou do sistema; acompanha a troca sem recarregar.
 */
export function useReducedMotion(): boolean {
  const read = () =>
    document.documentElement.hasAttribute('data-reduce-motion') ||
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  const [reduced, setReduced] = useState(read)
  useEffect(() => {
    const update = () => setReduced(read())
    const mo = new MutationObserver(update)
    mo.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-reduce-motion'],
    })
    const mq = window.matchMedia('(prefers-reduced-motion: reduce)')
    mq.addEventListener('change', update)
    return () => {
      mo.disconnect()
      mq.removeEventListener('change', update)
    }
  }, [])
  return reduced
}

/** Escolhe o texto localizado (`pt-BR`, `en` ou `es`) com fallback para `pt-BR`. */
export function pickCommunityText(text: CommunityLocalizedText, language: string): string {
  const tag = language.toLowerCase()
  if (tag.startsWith('en')) return text.en || text['pt-BR'] || text.es
  if (tag.startsWith('es')) return text.es || text['pt-BR'] || text.en
  return text['pt-BR'] || text.en || text.es
}

/**
 * Carrega a miniatura/pôster local de um item instalado via IPC binário e
 * revoga automaticamente a `blob:` URL anterior ao trocar de item/versão ou desmontar.
 */
export function useCommunityPreviewBlobUrl(
  id: string | null | undefined,
  version: number | null | undefined,
  mime: string | null | undefined,
): string | null {
  const [state, setState] = useState<{ key: string; url: string } | null>(null)
  const key = id && version != null ? `${id}@${version}:${mime ?? ''}` : null

  useEffect(() => {
    if (!id || version == null || !key) return
    let cancelled = false
    let createdUrl: string | null = null

    void readCommunityWallpaperPreview(id)
      .then((buf) => {
        if (cancelled || buf.byteLength === 0) return
        createdUrl = URL.createObjectURL(new Blob([buf], { type: mime || 'image/webp' }))
        setState({ key, url: createdUrl })
      })
      .catch(() => {})

    return () => {
      cancelled = true
      if (createdUrl) URL.revokeObjectURL(createdUrl)
    }
  }, [id, version, mime, key])

  return key && state?.key === key ? state.url : null
}

export interface ActiveCommunityMediaUrls {
  imageUrl: string | null
  posterUrl: string | null
  videoUrl: string | null
}

/**
 * Carrega a mídia principal (e o pôster, no caso de vídeo) do item da comunidade
 * atualmente ativo e revoga todas as `blob:` URLs criadas na limpeza.
 */
export function useActiveCommunityMediaUrls(
  active: ActiveCommunityWallpaper | null | undefined,
  wantVideoStream: boolean,
): ActiveCommunityMediaUrls {
  const [state, setState] = useState<{ key: string; urls: ActiveCommunityMediaUrls } | null>(null)
  const id = active?.id ?? null
  const version = active?.version ?? null
  const mediaType = active?.mediaType ?? null
  const mediaMime = active?.mediaMime ?? null
  const previewMime = active?.previewMime ?? null
  const loadVideo = mediaType === 'video' && wantVideoStream
  const key = id && version != null ? `${id}@${version}:${mediaType}:${loadVideo ? '1' : '0'}` : null

  useEffect(() => {
    if (!id || version == null || !mediaType || !key) return
    let cancelled = false
    const allocated: string[] = []
    const track = (buf: ArrayBuffer, mime: string): string | null => {
      if (buf.byteLength === 0) return null
      const url = URL.createObjectURL(new Blob([buf], { type: mime }))
      allocated.push(url)
      return url
    }

    if (mediaType === 'image') {
      void readCommunityWallpaperMedia(id)
        .then((buf) => {
          if (cancelled) return
          const imageUrl = track(buf, mediaMime || 'image/webp')
          if (imageUrl) {
            setState({ key, urls: { imageUrl, posterUrl: null, videoUrl: null } })
          }
        })
        .catch(() => {})
    } else {
      void Promise.all([
        readCommunityWallpaperPreview(id),
        loadVideo ? readCommunityWallpaperMedia(id) : Promise.resolve(new ArrayBuffer(0)),
      ])
        .then(([posterBuf, videoBuf]) => {
          if (cancelled) return
          const posterUrl = track(posterBuf, previewMime || 'image/webp')
          const videoUrl = loadVideo ? track(videoBuf, mediaMime || 'video/webm') : null
          setState({ key, urls: { imageUrl: null, posterUrl, videoUrl } })
        })
        .catch(() => {})
    }

    return () => {
      cancelled = true
      for (const u of allocated) URL.revokeObjectURL(u)
    }
  }, [id, version, mediaType, mediaMime, previewMime, loadVideo, key])

  if (!key || state?.key !== key) {
    return { imageUrl: null, posterUrl: null, videoUrl: null }
  }
  return state.urls
}

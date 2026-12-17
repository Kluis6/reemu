import { useEffect, useRef, useState } from 'react'
import { useReducedMotion } from '../hooks/useCommunityWallpaperBlobs'
import { CAN_ANIMATE_WALLPAPER, wallpaperPosterUrl, wallpaperVideoUrl, type WallpaperId } from '../lib/wallpapers'

/** Reprodutor comum para fundos animados embutidos e da comunidade (`blob:`). */
export function WallpaperVideoSource({
  videoSrc,
  posterSrc,
  idle = false,
  className,
}: {
  videoSrc: string | null
  posterSrc: string
  idle?: boolean
  className: string
}) {
  const ref = useRef<HTMLVideoElement>(null)
  const reduced = useReducedMotion()
  const [failedSrc, setFailedSrc] = useState<string | null>(null)
  const failed = Boolean(videoSrc && failedSrc === videoSrc)
  const plays = CAN_ANIMATE_WALLPAPER && !reduced && !failed && Boolean(videoSrc)
  useEffect(() => {
    const video = ref.current
    if (!video || !plays) return
    if (idle) {
      video.pause()
      return
    }
    let current = true
    void video.play().catch(() => {
      if (current && videoSrc) setFailedSrc(videoSrc)
    })
    return () => { current = false }
  }, [idle, plays, videoSrc])

  if (!plays || !videoSrc) return <img src={posterSrc} alt="" className={className} draggable={false} />
  return (
    <video
      ref={ref}
      className={className}
      src={videoSrc}
      poster={posterSrc}
      muted
      loop
      playsInline
      disablePictureInPicture
      preload="none"
      aria-hidden
      onError={() => setFailedSrc(videoSrc)}
    />
  )
}

/** O vídeo é decorativo e usa o pôster caso o sistema ou o usuário desative o movimento. */
export function WallpaperVideo({ id, idle = false, className }: {
  id: WallpaperId
  idle?: boolean
  className: string
}) {
  return (
    <WallpaperVideoSource
      videoSrc={wallpaperVideoUrl(id)}
      posterSrc={wallpaperPosterUrl(id)}
      idle={idle}
      className={className}
    />
  )
}

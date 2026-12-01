import { Tooltip, makeStyles, mergeClasses, tokens } from '@fluentui/react-components'
import { useState, type CSSProperties, type ReactNode } from 'react'
import { TOOLTIP_POSITION } from '../lib/tooltip'

const useStyles = makeStyles({
  frame: {
    position: 'relative',
    display: 'block',
    flexShrink: 0,
    width: '54px',
    aspectRatio: '1',
    borderRadius: tokens.borderRadiusCircular,
    '--reemuFocusRadius': tokens.borderRadiusCircular,
    '--badge-ring-width': '3px',
    '--badge-ring-gap': '0px',
    overflow: 'hidden',
    // A própria arte fornece as cores do anel, inclusive para imagens de CDN.
    '::before': {
      content: '""',
      position: 'absolute',
      inset: 0,
      backgroundImage: 'var(--badge-art)',
      backgroundSize: 'cover',
      backgroundPosition: 'center',
      filter: 'blur(7px)',
      maskImage: 'radial-gradient(closest-side, transparent calc(100% - var(--badge-ring-width)), black calc(100% - var(--badge-ring-width) + 1px))',
      pointerEvents: 'none',
    },
  },
  image: {
    position: 'absolute',
    '--badge-image-inset': 'calc(var(--badge-ring-width) + var(--badge-ring-gap))',
    inset: 'var(--badge-image-inset)',
    width: 'calc(100% - 2 * var(--badge-image-inset))',
    height: 'calc(100% - 2 * var(--badge-image-inset))',
    borderRadius: tokens.borderRadiusCircular,
    objectFit: 'cover',
  },
})

export function AchievementSeal({
  src,
  name,
  className,
  fallback = null,
}: {
  src: string
  name?: string
  className?: string
  fallback?: ReactNode
}) {
  const s = useStyles()
  const [brokenSrc, setBrokenSrc] = useState<string | null>(null)
  if (!src || brokenSrc === src) return fallback

  const frame = (
    <span
      className={mergeClasses(s.frame, className)}
      tabIndex={name ? 0 : undefined}
      aria-hidden={!name || undefined}
      style={{ '--badge-art': `url(${JSON.stringify(src)})` } as CSSProperties}
    >
      <img className={s.image} src={src} alt={name ?? ''} loading="lazy" onError={() => setBrokenSrc(src)} />
    </span>
  )
  return name ? (
    <Tooltip content={name} relationship="description" positioning={TOOLTIP_POSITION}>{frame}</Tooltip>
  ) : frame
}

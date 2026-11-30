import { Body1, Caption1, makeStyles, mergeClasses, tokens } from '@fluentui/react-components'
import { useEffect, useState, type RefObject } from 'react'
import { createPortal } from 'react-dom'
import { useTranslation } from 'react-i18next'
import { useOutletContext } from 'react-router-dom'
import { ProfileAvatar } from '../../components/ProfileAvatar'
import type { EffectiveProfile } from '../../hooks/useEffectiveProfile'
import type { AppShellOutletContext } from '../../layouts/AppShell'
import { PAGE_PAD_L, PAGE_PAD_R, PAGE_TOP } from '../../styles/metrics'

const AVATAR_SIZE = 52

const useStyles = makeStyles({
  header: {
    position: 'absolute',
    insetInline: 0,
    top: 0,
    zIndex: 1,
    display: 'flex',
    alignItems: 'center',
    columnGap: tokens.spacingHorizontalL,
    boxSizing: 'border-box',
    minHeight: `var(--reemuPageTop, ${PAGE_TOP}px)`,
    paddingBlock: tokens.spacingVerticalM,
    paddingInline: `${PAGE_PAD_L}px ${PAGE_PAD_R}px`,
    backgroundColor: 'var(--reemuPage)',
    color: tokens.colorNeutralForeground1,
    boxShadow: tokens.shadow8,
    visibility: 'hidden',
    pointerEvents: 'none',
    transform: 'translateY(-100%)',
    transitionProperty: 'transform, visibility',
    transitionDuration: `${tokens.durationNormal}, 0s`,
    transitionTimingFunction: tokens.curveEasyEase,
    transitionDelay: `0s, ${tokens.durationNormal}`,
    '@media (prefers-reduced-motion: reduce)': { transition: 'none' },
  },
  visible: {
    visibility: 'visible',
    pointerEvents: 'auto',
    transform: 'translateY(0)',
    transitionDelay: '0s',
  },
  avatar: { flexShrink: 0 },
  text: { display: 'grid', rowGap: '2px', minWidth: 0 },
  name: {
    fontWeight: tokens.fontWeightSemibold,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
  summary: {
    color: tokens.colorNeutralForeground2,
    overflow: 'hidden',
    textOverflow: 'ellipsis',
    whiteSpace: 'nowrap',
  },
})

export function CompactProfileHeader({
  heroRef,
  profile,
}: {
  heroRef: RefObject<HTMLElement | null>
  profile: EffectiveProfile
}) {
  const { t } = useTranslation()
  const styles = useStyles()
  const shell = useOutletContext<AppShellOutletContext | null>()
  const scrollRef = shell?.scrollRef
  const topbarRef = shell?.topbarRef
  const topbarControlsRef = shell?.topbarControlsRef
  const [topbar, setTopbar] = useState<HTMLDivElement | null>(null)
  const [visible, setVisible] = useState(false)

  useEffect(() => {
    const scroll = scrollRef?.current
    const host = topbarRef?.current
    const hero = heroRef.current
    if (!scroll || !host || !hero) return

    setTopbar(host)
    const observer = new IntersectionObserver(([entry]) => {
      if (entry?.rootBounds) {
        setVisible(entry.boundingClientRect.bottom <= entry.rootBounds.top)
      }
    }, {
      root: scroll,
      rootMargin: `-${host.offsetHeight}px 0px 0px`,
    })
    observer.observe(hero)
    return () => observer.disconnect()
  }, [heroRef, scrollRef, topbarRef])

  useEffect(() => {
    const controls = topbarControlsRef?.current
    if (!visible || !controls) return
    controls.inert = true
    controls.setAttribute('data-nav-skip', '')
    return () => {
      controls.inert = false
      controls.removeAttribute('data-nav-skip')
    }
  }, [topbarControlsRef, visible])

  if (!topbar) return null
  const summary = profile.bio?.trim() || t(profile.source === 'alvanista' ? 'profilePage.chipAlvanista' : 'profilePage.localMeta')
  return createPortal(
    <header
      className={mergeClasses(styles.header, visible && styles.visible)}
      aria-hidden={!visible}
      data-testid="profile-compact-header"
    >
      <span aria-hidden className={styles.avatar}>
        <ProfileAvatar profile={profile} size={AVATAR_SIZE} tier={profile.tierColors} />
      </span>
      <div className={styles.text}>
        <Body1 as="span" className={styles.name}>{profile.name}</Body1>
        <Caption1 className={styles.summary}>{summary}</Caption1>
      </div>
    </header>,
    topbar,
  )
}

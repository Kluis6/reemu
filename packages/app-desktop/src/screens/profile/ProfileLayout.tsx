import { makeStyles, mergeClasses } from '@fluentui/react-components'
import { useRef, type ComponentProps, type ReactNode } from 'react'
import { PAGE_PAD_B, PAGE_PAD_L, PAGE_TOP } from '../../styles/metrics'
import { CompactProfileHeader } from './CompactProfileHeader'
import { ProfileHero } from './ProfileHero'

const useStyles = makeStyles({
  page: {
    position: 'relative',
    isolation: 'isolate',
    width: '100%',
    minHeight: `calc(100vh - var(--reemuPageTop, ${PAGE_TOP}px) - var(--reemuScrollPadB, ${PAGE_PAD_B}px) - var(--reemuInsetY, 0px))`,
    '& .fui-Button': {
      '--reemuControlFill': 'var(--reemuSurface2)',
      '--reemuControlFillHover': 'var(--reemuSurface2Hover)',
      '--reemuControlFillPressed': 'var(--reemuSurface2Pressed)',
    },
    '&::before': {
      content: '""',
      position: 'absolute',
      inset: `calc(-1 * var(--reemuPageTop, ${PAGE_TOP}px)) calc(-1 * var(--reemuScrollPadR, ${PAGE_PAD_L}px) - var(--reemuInsetX, 0px)) 0 -${PAGE_PAD_L}px`,
      zIndex: -2,
      pointerEvents: 'none',
      backgroundImage: 'linear-gradient(var(--reemuPage), var(--reemuPage) 78%, transparent)',
    },
  },
  cols: {
    display: 'grid',
    gridTemplateColumns: 'minmax(0, 1fr) minmax(220px, 28%)',
    columnGap: 'clamp(28px, 5vw, 82px)',
    rowGap: '32px',
    marginTop: 'clamp(28px, 5vw, 72px)',
    '@media (max-width: 840px)': { gridTemplateColumns: 'minmax(0, 1fr)' },
  },
  single: { gridTemplateColumns: 'minmax(0, 1fr)' },
  column: {
    minWidth: 0,
    display: 'flex',
    flexDirection: 'column',
    gap: '32px',
  },
})

export function ProfileLayout({
  hero,
  children,
  sidebar,
  footer,
}: {
  hero: Omit<ComponentProps<typeof ProfileHero>, 'heroRef'>
  children?: ReactNode
  sidebar?: ReactNode
  footer?: ReactNode
}) {
  const styles = useStyles()
  const heroRef = useRef<HTMLElement>(null)

  return (
    <div className={styles.page}>
      <ProfileHero {...hero} heroRef={heroRef} />
      <CompactProfileHeader heroRef={heroRef} profile={hero.profile} />
      {(children || sidebar) && (
        <div className={mergeClasses(styles.cols, !sidebar && styles.single)}>
          <div className={styles.column}>{children}</div>
          {sidebar && <div className={styles.column} data-testid="profile-sidebar">{sidebar}</div>}
        </div>
      )}
      {footer}
    </div>
  )
}

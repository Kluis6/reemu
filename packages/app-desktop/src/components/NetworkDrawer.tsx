import {
  Button,
  DrawerBody,
  DrawerHeader,
  DrawerHeaderTitle,
  OverlayDrawer,
  SearchBox,
  Tooltip,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { PeopleFilled, PeopleRegular } from '@fluentui/react-icons'
import { Suspense, lazy, useRef, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { TOOLTIP_POSITION } from '../lib/tooltip'
import { RAIL_ICON } from '../styles/metrics'
import { floatingDrawer } from '../styles/xbox'
import { CloseButton } from './CloseButton'
import { LoadingState } from './EmptyState'

const Network = lazy(() => import('../screens/Network').then((module) => ({ default: module.Network })))

const useStyles = makeStyles({
  triggerIcon: {
    // O desenho de People ocupa menos altura dentro do SVG.
    fontSize: `${RAIL_ICON + 4}px`,
    width: '1em',
    height: '1em',
  },
  drawer: {
    '--fui-Drawer--size': 'min(420px, calc(100vw - 48px))',
    ...floatingDrawer('left'),
    color: tokens.colorNeutralForeground1,
  },
  header: {
    display: 'grid',
    rowGap: tokens.spacingVerticalM,
    paddingInline: tokens.spacingHorizontalL,
    '& .fui-DrawerHeaderTitle__action': { marginRight: 0 },
  },
  search: { width: '100%', maxWidth: 'none' },
  body: {
    paddingInline: tokens.spacingHorizontalL,
    paddingBlockEnd: tokens.spacingVerticalL,
    scrollbarGutter: 'stable',
  },
})

export function NetworkDrawer({ className }: { className?: string }) {
  const { t } = useTranslation()
  const styles = useStyles()
  const trigger = useRef<HTMLButtonElement>(null)
  const [open, setOpen] = useState(false)
  const [search, setSearch] = useState('')
  const label = t('nav.network')
  const close = (restoreFocus = true) => {
    setOpen(false)
    setSearch('')
    if (restoreFocus) requestAnimationFrame(() => trigger.current?.focus({ preventScroll: true }))
  }

  return (
    <>
      <Tooltip positioning={TOOLTIP_POSITION} content={label} relationship="label">
        <Button
          ref={trigger}
          className={className}
          appearance="subtle"
          icon={{ className: styles.triggerIcon, children: open ? <PeopleFilled /> : <PeopleRegular /> }}
          aria-label={label}
          aria-haspopup="dialog"
          aria-expanded={open}
          onClick={() => setOpen(true)}
        />
      </Tooltip>
      <OverlayDrawer
        open={open}
        onOpenChange={(_, data) => { if (!data.open) close() }}
        position="start"
        className={styles.drawer}
        aria-label={label}
      >
        <DrawerHeader className={styles.header}>
          <DrawerHeaderTitle action={<CloseButton onClick={() => close()} />}>{label}</DrawerHeaderTitle>
          <SearchBox
            className={styles.search}
            appearance="filled-darker"
            aria-label={t('network.searchContacts')}
            placeholder={t('network.searchContacts')}
            value={search}
            onChange={(_, data) => setSearch(data.value)}
          />
        </DrawerHeader>
        <DrawerBody className={styles.body}>
          {open && (
            <Suspense fallback={<LoadingState />}>
              <Network drawer={{ search, onClose: close }} />
            </Suspense>
          )}
        </DrawerBody>
      </OverlayDrawer>
    </>
  )
}

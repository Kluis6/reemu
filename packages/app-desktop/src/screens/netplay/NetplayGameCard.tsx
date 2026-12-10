import {
  Badge,
  Body1,
  Caption1,
  Card,
  MessageBar,
  MessageBarBody,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import { useTranslation } from 'react-i18next'
import type { NetplayVerifiedDto } from '../../lib/tauri'

const useStyles = makeStyles({
  card: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalS,
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    backgroundColor: tokens.colorNeutralBackground2,
  },
  header: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    flexWrap: 'wrap',
  },
  notes: {
    display: 'flex',
    flexDirection: 'column',
    rowGap: tokens.spacingVerticalXS,
    color: tokens.colorNeutralForeground3,
  },
})

export function NetplayGameCard({
  coreId,
  coreVersion,
  verified,
  gameIdKnown,
}: {
  coreId: string
  coreVersion: string | null
  verified: NetplayVerifiedDto | null
  gameIdKnown: boolean | null
}) {
  const { t } = useTranslation()
  const s = useStyles()

  const hasMismatch =
    verified !== null &&
    coreVersion !== null &&
    coreVersion.trim() !== '' &&
    coreVersion.trim() !== verified.libraryVersion.trim()

  return (
    <Card appearance="subtle" className={s.card}>
      <div className={s.header}>
        <Body1>
          {t('netplay.card.core', {
            core: coreId,
            version: coreVersion ?? '',
          }).trim()}
        </Body1>
        {verified && (
          <Badge appearance="tint" color="success">
            {t('netplay.card.verified', {
              version: verified.libraryVersion,
              date: verified.testedOn,
            })}
          </Badge>
        )}
      </div>

      {hasMismatch && verified && coreVersion && (
        <MessageBar intent="warning">
          <MessageBarBody>
            {t('netplay.card.versionMismatch', {
              have: coreVersion,
              want: verified.libraryVersion,
            })}
          </MessageBarBody>
        </MessageBar>
      )}

      {gameIdKnown === false && (
        <MessageBar intent="info">
          <MessageBarBody>{t('netplay.card.noGameId')}</MessageBarBody>
        </MessageBar>
      )}

      {(verified?.singlePort || verified?.hasRtc || Boolean(verified?.notes)) && (
        <div className={s.notes}>
          {verified?.singlePort ? <Caption1>{t('netplay.card.singlePort')}</Caption1> : null}
          {verified?.hasRtc ? <Caption1>{t('netplay.card.rtcNote')}</Caption1> : null}
          {verified?.notes ? <Caption1>{verified.notes}</Caption1> : null}
        </div>
      )}
    </Card>
  )
}

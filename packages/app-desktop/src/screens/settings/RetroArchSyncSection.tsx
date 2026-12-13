import {
  Badge,
  Body1,
  Button,
  Caption1,
  Input,
  MessageBar,
  MessageBarBody,
  makeStyles,
  tokens,
} from '@fluentui/react-components'
import {
  ArrowClockwiseRegular,
  CloudSyncRegular,
  FolderOpenRegular,
  KeyRegular,
} from '@fluentui/react-icons'
import { useEffect, useState } from 'react'
import { useTranslation } from 'react-i18next'
import { BlockGroup } from '../../components/SettingBlock'
import {
  type RetroArchStatusDto,
  pickRetroArchCfg,
  retroarchApplyReemuToken,
  retroarchPairWithCode,
  retroarchPickConfig,
  retroarchStatus,
} from '../../lib/tauri'
import { errorToast, sysToast } from '../../lib/toast'
import { useToastStore } from '../../stores/useToastStore'

const useStyles = makeStyles({
  card: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
    padding: `${tokens.spacingVerticalM} ${tokens.spacingHorizontalL}`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: 'var(--reemuSurface1)',
    border: '1px solid var(--reemuControlBorder)',
  },
  row: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalM,
    flexWrap: 'wrap',
  },
  toolbar: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
    flexWrap: 'wrap',
  },
  muted: {
    color: tokens.colorNeutralForeground2,
  },
  codeInput: {
    flex: '1 1 200px',
  },
})

export function RetroArchSyncSection() {
  const { t } = useTranslation()
  const s = useStyles()
  const push = useToastStore((st) => st.push)

  const [status, setStatus] = useState<RetroArchStatusDto | null>(null)
  const [selectedCfg, setSelectedCfg] = useState<string>('')
  const [pairCode, setPairCode] = useState('')
  const [busy, setBusy] = useState(false)

  const refresh = async () => {
    try {
      const st = await retroarchStatus()
      setStatus(st)
      if (st.configs.length > 0 && !selectedCfg) {
        setSelectedCfg(st.configs[0])
      }
    } catch {
      // Silencioso quando o comando não está mockado em testes isolados.
    }
  }

  useEffect(() => {
    void refresh()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [])

  if (!status) return null

  const activeCfg = selectedCfg || status.configs[0] || ''

  const handlePick = async () => {
    try {
      const path = await pickRetroArchCfg()
      if (!path) return
      const st = await retroarchPickConfig(path)
      setStatus(st)
      setSelectedCfg(path)
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    }
  }

  const handleApplyToken = async () => {
    if (!activeCfg) return
    setBusy(true)
    try {
      await retroarchApplyReemuToken(activeCfg)
      push(sysToast(t('pcGames.retroarch.appliedToast')))
      await refresh()
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    } finally {
      setBusy(false)
    }
  }

  const handleApplyCode = async () => {
    if (!activeCfg || !pairCode.trim()) return
    setBusy(true)
    try {
      await retroarchPairWithCode(pairCode.trim(), activeCfg)
      setPairCode('')
      push(sysToast(t('pcGames.retroarch.appliedToast')))
      await refresh()
    } catch (err) {
      push(errorToast(err, 'saveChanges'))
    } finally {
      setBusy(false)
    }
  }

  return (
    <BlockGroup title={t('pcGames.retroarch.groupTitle')}>
      <div className={s.card}>
        <div className={s.row}>
          <Body1 className={s.muted}>{t('pcGames.retroarch.description')}</Body1>
          {status.connected && (
            <Badge appearance="filled" color="success">
              {t('pcGames.retroarch.connectedBadge')}
            </Badge>
          )}
        </div>

        {status.running && (
          <MessageBar intent="warning">
            <MessageBarBody>{t('pcGames.retroarch.runningWarning')}</MessageBarBody>
          </MessageBar>
        )}

        {activeCfg ? (
          <Caption1 className={s.muted}>{activeCfg}</Caption1>
        ) : (
          <Caption1 className={s.muted}>{t('pcGames.retroarch.notFound')}</Caption1>
        )}

        <div className={s.toolbar}>
          <Button icon={<FolderOpenRegular />} onClick={handlePick}>
            {t('pcGames.retroarch.pickCfgAction')}
          </Button>
          <Button icon={<ArrowClockwiseRegular />} onClick={() => void refresh()}>
            {t('pcGames.retroarch.refreshAction')}
          </Button>
          {status.hasSyncToken && (
            <Button
              appearance="primary"
              icon={<CloudSyncRegular />}
              disabled={busy || !activeCfg || status.running}
              onClick={handleApplyToken}
            >
              {t('pcGames.retroarch.applyTokenAction')}
            </Button>
          )}
        </div>

        {activeCfg && (
          <div className={s.toolbar}>
            <Input
              className={s.codeInput}
              placeholder={t('pcGames.retroarch.codePlaceholder')}
              value={pairCode}
              onChange={(_, d) => setPairCode(d.value)}
            />
            <Button
              icon={<KeyRegular />}
              disabled={busy || !pairCode.trim() || status.running}
              onClick={handleApplyCode}
            >
              {t('pcGames.retroarch.pairCodeAction')}
            </Button>
          </div>
        )}
      </div>
    </BlockGroup>
  )
}

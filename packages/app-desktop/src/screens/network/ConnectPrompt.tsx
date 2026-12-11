import { Button, makeStyles, tokens } from '@fluentui/react-components'
import { PeopleRegular } from '@fluentui/react-icons'
import { useTranslation } from 'react-i18next'
import { useNavigate } from 'react-router-dom'
import { EmptyState } from '../../components/EmptyState'
import { useAlvanistaConnect } from '../../hooks/useAlvanistaConnect'

const useStyles = makeStyles({
  empty: { minHeight: '100%', paddingBlock: tokens.spacingVerticalXL, boxSizing: 'border-box' },
})

/**
 * Sem conta Alvanista, leva às Configurações do perfil; com a conta mas sem
 * os escopos (`scopes`), pede o consentimento. Cada aba de Minha rede passa
 * os seus escopos e textos.
 */
export function ConnectPrompt({
  pane,
  connected,
  scopes,
  title,
  notConnectedHint,
  consentHint,
  connectLabel,
}: {
  pane: string
  connected: boolean
  scopes: string[]
  title: string
  notConnectedHint: string
  consentHint: string
  connectLabel: string
}) {
  const { t } = useTranslation()
  const s = useStyles()
  const navigate = useNavigate()
  const { connect, cancel, connecting } = useAlvanistaConnect({ scopes })

  if (!connected) {
    return (
      <div className={pane}>
        <EmptyState
          className={s.empty}
          onCard
          size="large"
          art={<PeopleRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
          artAccent
          title={title}
          action={
            <Button appearance="primary" onClick={() => navigate('/settings/perfil')}>
              {t('network.openProfileSettings')}
            </Button>
          }
        >
          {notConnectedHint}
        </EmptyState>
      </div>
    )
  }

  return (
    <div className={pane}>
      <EmptyState
        className={s.empty}
        onCard
        size="large"
        art={<PeopleRegular style={{ color: 'var(--reemuBrandAccent)' }} />}
        artAccent
        title={title}
        action={
          connecting ? (
            <Button appearance="secondary" onClick={cancel}>
              {t('network.cancelConnect')}
            </Button>
          ) : (
            <Button appearance="primary" onClick={connect}>
              {connectLabel}
            </Button>
          )
        }
      >
        {connecting ? t('network.connecting') : consentHint}
      </EmptyState>
    </div>
  )
}

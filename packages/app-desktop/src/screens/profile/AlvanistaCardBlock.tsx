import { Button, MessageBar, MessageBarBody, Spinner, makeStyles, tokens } from '@fluentui/react-components'
import { useTranslation } from 'react-i18next'
import symbol from '../../assets/alvanista-symbol.svg'
import { AlvanistaButton } from '../../components/AlvanistaButton'
import { useAlvanistaConnect } from '../../hooks/useAlvanistaConnect'
import { CARD_SHADOW } from '../../styles/elevation'

const useStyles = makeStyles({
  card: {
    backgroundColor: tokens.colorNeutralBackground2,
    borderRadius: tokens.borderRadiusMedium,
    boxShadow: CARD_SHADOW,
    padding: '16px 18px',
    minWidth: 0,
  },
  promo: { display: 'flex', alignItems: 'center', columnGap: '16px' },
  promoSymbol: { width: '40px', height: '40px', flexShrink: 0 },
  promoText: { margin: '0 0 10px', color: tokens.colorNeutralForeground2, lineHeight: 1.45 },
  waiting: { display: 'flex', alignItems: 'center', columnGap: '12px', flexWrap: 'wrap' },
  warn: { marginTop: '10px' },
})

/** Sem conexão: o convite. O botão só inicia o fluxo; nada roda antes do clique. */
export function AlvanistaInvite() {
  const { t } = useTranslation()
  const s = useStyles()
  const { connect, cancel, connecting, outcome } = useAlvanistaConnect()
  return (
    <div className={s.card} data-testid="profile-alvanista-invite">
      <div className={s.promo}>
        <img className={s.promoSymbol} src={symbol} alt="" aria-hidden draggable={false} />
        <div>
          <p className={s.promoText}>{t('profilePage.alvaInvite')}</p>
          {connecting ? (
            <div className={s.waiting}>
              <Spinner size="tiny" />
              <span>{t('alvanista.waiting')}</span>
              <Button appearance="secondary" onClick={cancel}>
                {t('alvanista.cancel')}
              </Button>
            </div>
          ) : (
            <AlvanistaButton onClick={connect} />
          )}
        </div>
      </div>
      {outcome && (
        <MessageBar intent="warning" className={s.warn}>
          <MessageBarBody>{t(`alvanista.${outcome}`)}</MessageBarBody>
        </MessageBar>
      )}
    </div>
  )
}

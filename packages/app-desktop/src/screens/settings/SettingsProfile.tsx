import {
  Badge,
  Body1,
  Body1Strong,
  Button,
  Caption1,
  MessageBar,
  MessageBarBody,
  Spinner,
  Title3,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { useTranslation } from 'react-i18next'
import { AlvanistaButton } from '../../components/AlvanistaButton'
import { LoadingState } from '../../components/EmptyState'
import { ProfileAvatar } from '../../components/ProfileAvatar'
import { ProfileForm } from '../../components/ProfileForm'
import { BlockGroup, ToggleBlock } from '../../components/SettingBlock'
import { useAlvanistaHome, useSetAlvanistaHomeEnabled } from '../../hooks/useAlvanistaHome'
import { ALVANISTA_CACHED_KEY } from '../../hooks/useEffectiveProfile'
import { useCompetitiveStatus } from '../../hooks/useRankings'
import {
  ALVANISTA_STATUS_KEY,
  DISCONNECTED,
  useAlvanistaStatusSync,
} from '../../hooks/useAlvanistaStatusSync'
import { errorToast, sysToast } from '../../lib/toast'
import {
  useAlvanistaConnect,
  useAlvanistaDisconnect,
} from '../../hooks/useAlvanistaConnect'
import {
  isNetplayAuthorized,
  useNetplayConsent,
} from '../../hooks/useNetplayConsent'
import {
  alvanistaCachedStatus,
  alvanistaOpenSite,
  alvanistaStatus,
  getProfile,
} from '../../lib/tauri'
import { useToastStore } from '../../stores/useToastStore'
import { AlvanistaRealtimeSettings } from './AlvanistaRealtimeSettings'

const useStyles = makeStyles({
  root: { display: 'flex', flexDirection: 'column', gap: tokens.spacingVerticalM },
  block: {
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'flex-start',
    gap: tokens.spacingVerticalS,
  },
  waiting: { display: 'flex', alignItems: 'center', gap: tokens.spacingHorizontalM },
  banner: {
    position: 'relative',
    height: '180px',
    borderRadius: tokens.borderRadiusMedium,
    overflow: 'hidden',
    backgroundImage: `linear-gradient(160deg, var(--reemuBrandAccent) 0%, ${tokens.colorBrandBackground} 100%)`,
    backgroundSize: 'cover',
    backgroundPosition: 'center',
  },
  bannerShade: {
    position: 'absolute',
    inset: 0,
    backgroundImage: 'linear-gradient(180deg, transparent 45%, rgba(0, 0, 0, 0.55) 100%)',
  },
  // O avatar sobe metade sobre a capa.
  identity: {
    position: 'relative',
    display: 'flex',
    alignItems: 'flex-end',
    gap: tokens.spacingHorizontalL,
    marginTop: '-76px',
    paddingLeft: tokens.spacingHorizontalXL,
  },
  avatar: {
    flexShrink: 0,
    borderRadius: tokens.borderRadiusCircular,
    boxShadow: `0 0 0 4px ${tokens.colorNeutralBackground1}`,
  },
  name: { margin: 0, overflowWrap: 'anywhere' },
  bio: { color: tokens.colorNeutralForeground2, overflowWrap: 'anywhere' },
  accountControls: { containerType: 'inline-size' },
  accountRow: {
    display: 'grid',
    gap: tokens.spacingHorizontalM,
    '@container (min-width: 924px)': {
      gridTemplateColumns: 'repeat(3, minmax(0, 1fr))',
    },
  },
  highlights: {
    display: 'grid',
    '@container (min-width: 924px)': { gridColumn: 'span 2' },
  },
  actions: {
    display: 'grid',
    gridTemplateColumns: 'repeat(2, minmax(0, 1fr))',
    gap: tokens.spacingHorizontalS,
  },
  actionColumn: { '@container (min-width: 924px)': { gridColumn: 3 } },
  actionButton: { minWidth: 0, whiteSpace: 'normal', overflowWrap: 'anywhere' },
})

/**
 * Configurações › Perfil. Sem conexão, edita o perfil local (o mesmo do
 * onboarding) e oferece "Entrar com Alvanista". Conectado, mostra nome e
 * avatar do Alvanista, só leitura; o perfil local não é tocado e volta ao
 * desconectar.
 */
export function SettingsProfile() {
  const { t, i18n } = useTranslation()
  const s = useStyles()
  const qc = useQueryClient()
  const push = useToastStore((st) => st.push)
  const uiLang = i18n.resolvedLanguage ?? i18n.language
  const profile = useQuery({ queryKey: ['profile'], queryFn: getProfile, retry: false })
  // Primeiro o que está no aparelho (instantâneo); o status completo fala
  // com o Alvanista (até ~15 s) e substitui a tela quando chega.
  const cached = useQuery({
    queryKey: ALVANISTA_CACHED_KEY,
    queryFn: alvanistaCachedStatus,
    retry: false,
  })
  const alva = useQuery({ queryKey: ALVANISTA_STATUS_KEY, queryFn: alvanistaStatus, retry: false })
  const homeHighlights = useAlvanistaHome(uiLang)
  const setHomeHighlights = useSetAlvanistaHomeEnabled()
  const { connect, cancel, connecting, outcome } = useAlvanistaConnect()
  const netplayConsent = useNetplayConsent()
  const { disconnect, disconnecting } = useAlvanistaDisconnect()

  const status = alva.data ?? cached.data ?? DISCONNECTED
  const {
    alvaParticipatesRankings,
    reemuRankingsEnabled,
    setRankingsEnabled,
  } = useCompetitiveStatus(status)

  useAlvanistaStatusSync(status, alva.data, cached.data)

  if (profile.isLoading || (cached.isLoading && alva.isLoading)) return <LoadingState />

  const rankingsDisabledByAlva = status.connected && !alvaParticipatesRankings
  const competitiveToggle = (
    <BlockGroup title={t('rankings.settingsGroupTitle')}>
      <ToggleBlock
        label={t('rankings.showInReemuToggle')}
        description={
          rankingsDisabledByAlva
            ? t('rankings.disabledOnAlvanistaHint')
            : t('rankings.showInReemuHint')
        }
        checked={rankingsDisabledByAlva ? false : reemuRankingsEnabled}
        disabled={rankingsDisabledByAlva}
        busy={setRankingsEnabled.isPending}
        onChange={(on) =>
          setRankingsEnabled.mutate(on, {
            onError: (e) => push(errorToast(e, 'saveChanges')),
          })
        }
      />
    </BlockGroup>
  )

  const homeToggle = homeHighlights.data ? (
    <ToggleBlock
      label={t('alvanista.homeHighlightsToggle')}
      description={t('alvanista.homeHighlightsHint')}
      checked={homeHighlights.data.enabled}
      busy={setHomeHighlights.isPending}
      onChange={(on) =>
        setHomeHighlights.mutate(on, {
          onError: (e) => push(errorToast(e, 'saveChanges')),
        })
      }
    />
  ) : null

  if (status.connected) {
    return (
      <div className={s.root}>
        {/* Capa do Alvanista; sem ela, as cores do tema, como no drawer de perfil. */}
        <div
          className={s.banner}
          style={status.hero_url ? { backgroundImage: `url(${JSON.stringify(status.hero_url)})` } : undefined}
          aria-hidden
        >
          <div className={s.bannerShade} />
        </div>
        <div className={s.identity}>
          <ProfileAvatar
            profile={{ name: status.username ?? t('alvanista.unknownUser'), avatar: 'preset:1', avatarUrl: status.avatar_url }}
            size={128}
            className={s.avatar}
            tier={status.card?.identity?.tier?.colors}
          />
          <div className={s.block}>
            <Title3 as="h2" className={s.name}>
              {status.username ?? t('alvanista.unknownUser')}
            </Title3>
            {status.bio && <Body1 className={s.bio}>{status.bio}</Body1>}
            {status.offline && (
              <Badge appearance="tint" color="warning">
                {t('alvanista.offlineBadge')}
              </Badge>
            )}
          </div>
        </div>
        <Caption1>{t('alvanista.connectedHint')}</Caption1>
        <div className={s.accountControls}>
          <div className={s.accountRow}>
            {homeToggle && <div className={s.highlights}>{homeToggle}</div>}
            <div className={mergeClasses(s.actions, s.actionColumn)}>
              {/* O editor do perfil no site, como no "Editar no Alvanista" de /perfil. */}
              <Button className={s.actionButton} appearance="secondary" onClick={() => void alvanistaOpenSite('edit').catch(() => {})}>
                {t('alvanista.editOnAlvanista')}
              </Button>
              <Button
                className={s.actionButton}
                appearance="outline"
                onClick={() => void disconnect()}
                // `disabledFocusable`: o foco (do controle, inclusive) fica no
                // botão enquanto desconecta.
                disabledFocusable={disconnecting}
                icon={disconnecting ? <Spinner size="tiny" /> : undefined}
              >
                {t('alvanista.disconnect')}
              </Button>
            </div>
            {rankingsDisabledByAlva && (
              <Button
                className={mergeClasses(s.actionButton, s.actionColumn)}
                appearance="secondary"
                onClick={() => void alvanistaOpenSite('privacy').catch(() => {})}
              >
                {t('rankings.manageOnAlvanista')}
              </Button>
            )}
          </div>
        </div>
        <AlvanistaRealtimeSettings status={status} />
        {!isNetplayAuthorized(status) && (
          <BlockGroup title={t('netplay.settings.title')}>
            <div className={s.block}>
              <Caption1>{t('netplay.settings.needsScopeDesc')}</Caption1>
              {netplayConsent.connecting ? (
                <div className={s.waiting}>
                  <Spinner size="tiny" />
                  <Body1Strong>{t('alvanista.waiting')}</Body1Strong>
                  <Button appearance="secondary" onClick={netplayConsent.cancel}>
                    {t('alvanista.cancel')}
                  </Button>
                </div>
              ) : (
                <Button appearance="primary" onClick={netplayConsent.connect}>
                  {t('netplay.authorizeAction')}
                </Button>
              )}
              {netplayConsent.outcome && (
                <MessageBar intent="warning">
                  <MessageBarBody>
                    {t(`alvanista.${netplayConsent.outcome}`)}
                  </MessageBarBody>
                </MessageBar>
              )}
            </div>
          </BlockGroup>
        )}
        {competitiveToggle}
      </div>
    )
  }

  // Sem banco o Alvanista não tem onde guardar a sessão (o estado falha):
  // só o perfil local.
  const available = !cached.isError

  return (
    <div className={s.root}>
      <Caption1>{t('profile.intro')}</Caption1>
      {available && (
        <div className={s.block}>
          {connecting ? (
            <>
              <div className={s.waiting}>
                <Spinner size="tiny" />
                <Body1Strong>{t('alvanista.waiting')}</Body1Strong>
                <Button appearance="secondary" onClick={cancel}>
                  {t('alvanista.cancel')}
                </Button>
              </div>
              <Caption1>{t('alvanista.waitingHint')}</Caption1>
            </>
          ) : (
            <>
              <AlvanistaButton onClick={connect} />
              <Caption1>{t('alvanista.explain')}</Caption1>
            </>
          )}
          {outcome && (
            <MessageBar intent="warning">
              <MessageBarBody>{t(`alvanista.${outcome}`)}</MessageBarBody>
            </MessageBar>
          )}
        </div>
      )}
      <ProfileForm
        initial={{
          name: profile.data?.name ?? '',
          bio: profile.data?.bio ?? null,
          avatar: profile.data?.avatar ?? 'preset:1',
        }}
        submitLabel={t('common.save')}
        // campos de um lado, avatares do outro (pedido do usuário)
        layout="columns"
        onDone={() => {
          qc.invalidateQueries({ queryKey: ['profile'] })
          push(sysToast(t('profile.updated'), 'Success'))
        }}
      />
      {available && homeToggle && <BlockGroup>{homeToggle}</BlockGroup>}
    </div>
  )
}

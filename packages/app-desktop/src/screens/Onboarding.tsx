import {
  Badge,
  Body1,
  Body1Strong,
  Button,
  Caption1,
  Dialog,
  DialogActions,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Input,
  Portal,
  Subtitle2,
  Switch,
  Tab,
  TabList,
  makeStyles,
  mergeClasses,
  tokens,
} from '@fluentui/react-components'
import { DesktopRegular, TrophyRegular } from '@fluentui/react-icons'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useCallback, useEffect, useRef, useState, type FormEvent } from 'react'
import { Navigate, useNavigate } from 'react-router-dom'
import { useTranslation } from 'react-i18next'
import alvanistaArt from '../assets/alvanista-mascote.webp'
import alvanistaSymbol from '../assets/alvanista-symbol.svg'
import { AlvanistaButton } from '../components/AlvanistaButton'
import { AnimatedBackground } from '../components/AnimatedBackground'
import { ButtonHints, type Hint } from '../components/ButtonHints'
import { useAlvanistaConnect } from '../hooks/useAlvanistaConnect'
import { ALVANISTA_CACHED_KEY } from '../hooks/useEffectiveProfile'
import { REEMU_ONBOARDING_BACK } from '../hooks/useMenuNav'
import { useOnline } from '../hooks/useOnline'
import { RA_STATUS_KEY } from '../hooks/useRetroAchievements'
import { useSearchStore } from '../stores/useSearchStore'
import { useModalButtonStyles } from '../styles/buttons'
import { useTabStyles } from '../styles/xbox'
import { LoadingState } from '../components/EmptyState'
import { ProfileAvatar } from '../components/ProfileAvatar'
import { ProfileForm } from '../components/ProfileForm'
import { AccessibilityOptions } from './settings/SettingsAccessibility'
import { OnboardingCores } from './onboarding/OnboardingCores'
import { OnboardingLibrary } from './onboarding/OnboardingLibrary'
import {
  getLanguagePreference,
  LANGUAGES,
  setLanguagePreference,
  type LanguagePreference,
} from '../i18n'
import {
  alvanistaCachedStatus,
  externalGamesSetPrefs,
  externalGamesState,
  getProfile,
  raLogin,
  raStatus,
  setProfile,
  type Profile,
} from '../lib/tauri'
import { errorToast, sysToast } from '../lib/toast'
import { useToastStore } from '../stores/useToastStore'

/** Tempo entre fechar um passo e abrir o próximo (a saída do Dialog). */
const SWAP_MS = 320

/** "Bem-vindo" em vários idiomas, na ordem em que aparecem. */
const WELCOMES = [
  'Bem-vindo',
  'Welcome',
  'Bienvenido',
  'Bienvenue',
  'Willkommen',
  'Benvenuto',
  'ようこそ',
  'Добро пожаловать',
  '환영합니다',
  '欢迎',
  'Welkom',
  'Witamy',
  'Välkommen',
  'Hoş geldiniz',
  'Καλώς ήρθατε',
  'Tervetuloa',
]

const wordIn = {
  from: { opacity: 0, transform: 'translateY(10px)' },
  to: { opacity: 1, transform: 'none' },
}
const bgIn = { from: { opacity: 0 }, to: { opacity: 1 } }
const noMotion = { '@media (prefers-reduced-motion: reduce)': { animationName: 'none' } }

const useStyles = makeStyles({
  bg: {
    position: 'fixed',
    inset: 0,
    animationName: bgIn,
    animationDuration: '1100ms',
    animationTimingFunction: tokens.curveEasyEase,
    animationFillMode: 'backwards',
    ...noMotion,
  },
  // Fundo do tema visível atrás do modal (sem escurecer).
  backdrop: { backgroundColor: 'transparent' },
  // Modal grande, quase a tela toda — o mesmo tamanho nos três passos.
  surface: {
    width: 'min(1200px, 92vw)',
    maxWidth: 'none',
    // A barra de dicas do controle fica no canto inferior direito, como no
    // resto do app (pedido do usuário): 25px da borda + 42px de altura. O
    // modal é centralizado, então a altura deixa 79px livres embaixo
    // (25 + 42 + 12 de folga) dos dois lados: 100vh - 2 × 79.
    height: 'min(760px, calc(100vh - 158px))',
    '@media (max-height: 500px)': {
      height: 'calc(100vh - 24px)',
      maxHeight: 'none',
      padding: tokens.spacingHorizontalM,
      ':global(body:has(.reemu-hints))': {
        height: 'calc(100vh - 76px)',
        bottom: '52px',
      },
    },
    boxSizing: 'border-box',
    display: 'flex',
  },
  body: {
    flexGrow: 1,
    minWidth: 0,
    gridTemplateRows: 'auto minmax(0, 1fr) auto',
    // O Fluent muda a grade e empilha as ações abaixo de 480 px.
    // Mantenha o conteúdo entre o título e os botões ao mudar o zoom.
    '@media (max-height: 500px), (max-width: 720px)': {
      minHeight: 0,
      gridTemplateColumns: 'minmax(0, 1fr)',
      gridTemplateAreas: '"title" "content" "actions"',
      rowGap: tokens.spacingVerticalS,
      '& > .fui-DialogTitle': { gridArea: 'title' },
      '& > .fui-DialogContent': {
        gridArea: 'content',
        minHeight: 0,
        overflowY: 'auto',
        '& > *': { flexShrink: 0 },
      },
      '& > .fui-DialogActions': {
        gridArea: 'actions',
        flexDirection: 'row',
        flexWrap: 'wrap',
        justifyContent: 'flex-end',
        '& > button': { minWidth: '0 !important', width: 'auto' },
      },
    },
  },
  content: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalXL,
    overflowY: 'auto',
  },
  // Boas-vindas em duas colunas (pedido do usuário): idiomas à esquerda,
  // logo + nuvem de "bem-vindo" à direita (mais larga, pras palavras).
  welcome: {
    display: 'grid',
    gridTemplateColumns: 'minmax(240px, 2fr) 3fr',
    '@media (max-width: 720px), (max-height: 500px)': {
      gridTemplateColumns: 'minmax(0, 1fr)',
      '& > :last-child': { display: 'none' },
    },
    // o dobro do maior token (XXXL = 32): as colunas respiram (pedido do
    // usuário)
    columnGap: `calc(${tokens.spacingHorizontalXXXL} * 2)`,
    flexGrow: 1,
    minHeight: 0,
  },
  langs: {
    display: 'flex',
    flexDirection: 'column',
    justifyContent: 'safe center',
    rowGap: tokens.spacingVerticalM,
  },
  // "Escolha o idioma" mais afastado dos botões que da lista entre si
  langTitle: { marginBottom: tokens.spacingVerticalL },
  // botões grandes na largura da coluna, texto à esquerda como numa lista
  langBtn: { width: '100%', justifyContent: 'flex-start' },
  // "Bem-vindo" no idioma escolhido, em destaque no lugar do logo; entra de
  // novo (fade) a cada troca de idioma
  helloWord: {
    fontFamily: 'var(--reemuFontDisplay)',
    fontSize: tokens.fontSizeHero1000,
    lineHeight: tokens.lineHeightHero1000,
    fontWeight: tokens.fontWeightSemibold,
    color: tokens.colorBrandForeground1,
    textAlign: 'center',
    animationName: wordIn,
    animationDuration: '500ms',
    animationTimingFunction: tokens.curveDecelerateMid,
    ...noMotion,
  },
  hello: {
    display: 'flex',
    flexDirection: 'column',
    justifyContent: 'center',
    alignItems: 'center',
    rowGap: tokens.spacingVerticalL,
  },
  // nuvem de "bem-vindo": cada palavra entra com fade, uma depois da outra
  words: {
    display: 'flex',
    flexWrap: 'wrap',
    justifyContent: 'center',
    alignItems: 'baseline',
    columnGap: tokens.spacingHorizontalXXL,
    rowGap: tokens.spacingVerticalM,
    padding: `${tokens.spacingVerticalL} 0`,
  },
  word: {
    fontWeight: tokens.fontWeightSemibold,
    color: tokens.colorNeutralForeground1,
    lineHeight: 1.2,
    animationName: wordIn,
    animationDuration: '700ms',
    animationTimingFunction: tokens.curveDecelerateMid,
    animationFillMode: 'backwards',
    ...noMotion,
  },
  // Final, no modal: o avatar escolhido cresce e aparece, depois "Bem-vindo,
  // fulano!" grande e a frase de baixo, uma depois da outra; o botão
  // "Tudo pronto para começar" fica no centro, embaixo (pedido do usuário).
  done: {
    display: 'flex',
    flexDirection: 'column',
    alignItems: 'center',
    justifyContent: 'center',
    rowGap: tokens.spacingVerticalXXL,
    flexGrow: 1,
    textAlign: 'center',
  },
  // o `DialogActions` se alinha ao fim da grade do `DialogBody`
  // (`justify-self`): aqui ocupa a linha toda e centraliza o botão
  doneActions: { gridColumn: '1 / -1', justifySelf: 'center' },
  // o título do Dialog (nome acessível) fica só pro leitor de tela: o
  // "Bem-vindo, fulano!" visível é o grande do meio
  srOnly: {
    position: 'absolute',
    width: '1px',
    height: '1px',
    overflow: 'hidden',
    clipPath: 'inset(50%)',
    whiteSpace: 'nowrap',
  },
  // anel da cor primária com o brilho do foco do app em volta do avatar
  doneAvatar: {
    width: '220px !important',
    height: '220px !important',
    boxShadow: `0 0 0 4px ${tokens.colorBrandStroke1}, 0 0 48px color-mix(in srgb, ${tokens.colorBrandStroke1} 55%, transparent)`,
    '& img': { width: '100%', height: '100%' },
    animationName: {
      from: { opacity: 0, transform: 'scale(0.6)' },
      to: { opacity: 1, transform: 'none' },
    },
    animationDuration: '800ms',
    animationTimingFunction: tokens.curveDecelerateMax,
    animationFillMode: 'backwards',
    ...noMotion,
  },
  doneTitle: {
    fontFamily: 'var(--reemuFontDisplay)',
    fontSize: tokens.fontSizeHero1000,
    lineHeight: tokens.lineHeightHero1000,
    fontWeight: tokens.fontWeightSemibold,
    color: tokens.colorBrandForeground1,
    overflowWrap: 'anywhere',
    animationName: wordIn,
    animationDuration: '700ms',
    animationDelay: '450ms',
    animationTimingFunction: tokens.curveDecelerateMid,
    animationFillMode: 'backwards',
    ...noMotion,
  },
  doneText: {
    color: tokens.colorNeutralForeground2,
    fontSize: tokens.fontSizeBase500,
    lineHeight: tokens.lineHeightBase500,
    animationName: wordIn,
    animationDuration: '700ms',
    animationDelay: '850ms',
    animationTimingFunction: tokens.curveDecelerateMid,
    animationFillMode: 'backwards',
    ...noMotion,
  },
  muted: { color: tokens.colorNeutralForeground3, maxWidth: '520px' },
  hintsLayer: { zIndex: '1000001 !important' },
  // Perfil: o formulário ocupa a altura livre; o nome fica à esquerda, no
  // topo, e a coluna dos avatares à direita, no meio da altura (a linha do
  // grid estica até a altura) — pedidos do usuário.
  profileForm: {
    flexGrow: 1,
    '& > :last-child': { alignSelf: 'center' },
  },
  // Contas em abas (pedido do usuário): as abas no meio, acima do conteúdo.
  // O `useTabStyles` recua a lista 15px para alinhar o texto à esquerda;
  // centralizada, o recuo sai.
  accountTabs: {
    alignSelf: 'center',
    marginLeft: 0,
  },
  tabSymbol: { width: '20px', height: '20px', display: 'block' },
  accountPanel: {
    display: 'flex',
    flexDirection: 'column',
    flexGrow: 1,
    minHeight: 0,
  },
  // Alvanista: a arte do site à esquerda, o cartão com o login à direita.
  alvaPane: {
    display: 'grid',
    gridTemplateColumns: 'minmax(0, 3fr) minmax(0, 2fr)',
    gap: tokens.spacingHorizontalXL,
    flexGrow: 1,
    minHeight: 0,
    '@media (max-width: 860px)': { gridTemplateColumns: 'minmax(0, 1fr)' },
  },
  alvaArt: {
    display: 'block',
    width: '100%',
    height: '100%',
    minHeight: 0,
    objectFit: 'cover',
    borderRadius: tokens.borderRadiusLarge,
    '@media (max-width: 860px)': { display: 'none' },
  },
  // RetroAchievements e lojas do PC: um cartão só, no meio da largura.
  singleCard: {
    alignSelf: 'center',
    width: 'min(560px, 100%)',
    boxSizing: 'border-box',
    justifyContent: 'flex-start',
  },
  accountText: { display: 'flex', flexDirection: 'column', gap: tokens.spacingVerticalS },
  accountCard: {
    display: 'flex',
    flexDirection: 'column',
    justifyContent: 'space-between',
    gap: tokens.spacingVerticalM,
    padding: tokens.spacingHorizontalL,
    borderRadius: tokens.borderRadiusLarge,
    backgroundColor: 'var(--reemuSurface2)',
    boxShadow: 'inset 0 0 0 1px var(--reemuCardStroke)',
  },
  accountHeader: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalS,
    flexWrap: 'wrap',
  },
  accountTitleRow: {
    display: 'flex',
    alignItems: 'center',
    gap: tokens.spacingHorizontalS,
  },
  accountIcon: {
    fontSize: '22px',
    color: tokens.colorBrandForeground1,
    flexShrink: 0,
  },
  accountDesc: {
    color: tokens.colorNeutralForeground2,
  },
  raForm: {
    display: 'flex',
    flexDirection: 'column',
    gap: tokens.spacingVerticalS,
  },
  accountActions: {
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'space-between',
    gap: tokens.spacingHorizontalS,
    flexWrap: 'wrap',
  },
})

/** Abas do passo de contas: uma conta ou loja por aba (pedido do usuário). */
type AccountTab = 'alvanista' | 'ra' | 'pc'
type Step = 'welcome' | 'accessibility' | 'profile' | 'library' | 'cores' | 'accounts' | 'done'
type Draft = Pick<Profile, 'name' | 'bio' | 'avatar'>

/**
 * Primeira execução, em modais do mesmo tamanho sobre o fundo do tema:
 * boas-vindas (várias línguas + escolha do idioma), acessibilidade (logo
 * depois do idioma, antes de tudo o mais: XAG 112, "prompting players to
 * configure accessibility settings as the first screen"), nome e avatar,
 * contas, e a
 * animação de boas-vindas com o avatar e o nome, com o botão "Tudo pronto
 * para começar". Seguindo o Dialog do Fluent 2: título em cada passo, ações
 * no rodapé, um modal fecha antes do próximo abrir (sem aninhar) e `alert`
 * (não fecha com Esc nem clique fora — é um fluxo obrigatório). O perfil é
 * salvo ao continuar no passo do nome (marca `onboarded`); o cache só é
 * atualizado no botão final — antes disso o `RootLayout` já tiraria do
 * onboarding.
 */
export function Onboarding() {
  const { t } = useTranslation()
  const s = useStyles()
  const btn = useModalButtonStyles()
  const tb = useTabStyles()
  const qc = useQueryClient()
  const navigate = useNavigate()
  const push = useToastStore((st) => st.push)
  const profile = useQuery({ queryKey: ['profile'], queryFn: getProfile, retry: false })

  const [step, setStep] = useState<Step>('welcome')
  const [open, setOpen] = useState(true)
  const [lang, setLang] = useState<LanguagePreference>(getLanguagePreference)
  const [draft, setDraft] = useState<Draft | null>(null)
  const [accountTab, setAccountTab] = useState<AccountTab>('alvanista')
  // pastas escolhidas no passo da biblioteca (sobrevivem ao Voltar)
  const [libraryDirs, setLibraryDirs] = useState<string[]>([])
  // Contas (Alvanista, RetroAchievements, lojas do PC) só com rede: sem ela o
  // passo é pulado (pedido do usuário). Se a rede cair com o passo aberto, ele
  // mostra o aviso no lugar das abas.
  const online = useOnline()
  const onDraft = useCallback((v: Draft) => setDraft(v), [])

  // Fecha o passo atual e abre o próximo depois da animação de saída.
  const go = (next: Step) => {
    setOpen(false)
    window.setTimeout(() => {
      setStep(next)
      setOpen(true)
    }, SWAP_MS)
  }

  // B do controle (`useMenuNav`): volta um passo — o mesmo que o botão Voltar.
  const goRef = useRef(go)
  const stepRef = useRef(step)
  useEffect(() => {
    goRef.current = go
    stepRef.current = step
  })
  useEffect(() => {
    const back = () => {
      const prev: Record<Step, Step | null> = {
        welcome: null,
        accessibility: 'welcome',
        profile: 'accessibility',
        library: 'profile',
        cores: 'library',
        accounts: 'cores',
        done: null,
      }
      const to = prev[stepRef.current]
      if (to) goRef.current(to)
    }
    window.addEventListener(REEMU_ONBOARDING_BACK, back)
    return () => window.removeEventListener(REEMU_ONBOARDING_BACK, back)
  }, [])

  // Dicas do controle: A em todos os passos, B onde dá pra voltar. Somem com
  // o teclado na tela aberto (ele mostra os glifos dele).
  const keyboard = useSearchStore((st) => st.keyboard)
  const hints: Hint[] = [
    { glyph: 'A', label: t('hints.select') },
    ...(step !== 'welcome' && step !== 'done'
      ? [{ glyph: 'B' as const, label: t('hints.back') }]
      : []),
  ]

  const finish = useMutation({
    mutationFn: (d: Draft) => setProfile(d.name, d.bio, d.avatar),
    onSuccess: () => go('library'),
    onError: (e) => push(errorToast(e, 'saveProfile')),
  })

  const alvaCached = useQuery({
    queryKey: ALVANISTA_CACHED_KEY,
    queryFn: alvanistaCachedStatus,
    enabled: step === 'accounts',
    retry: false,
  })
  const { connect: connectAlvanista, cancel: cancelAlvanista, connecting: connectingAlva } =
    useAlvanistaConnect()

  const raQuery = useQuery({
    queryKey: RA_STATUS_KEY,
    queryFn: raStatus,
    enabled: step === 'accounts',
    retry: false,
  })
  const [raUser, setRaUser] = useState('')
  const [raPass, setRaPass] = useState('')
  const raSignIn = useMutation({
    mutationFn: ({ u, p }: { u: string; p: string }) => raLogin(u, p),
    onSuccess: (next) => {
      setRaPass('')
      qc.setQueryData(RA_STATUS_KEY, next)
      push(
        sysToast(
          t('achievements.signedInToast', {
            user: next.displayName ?? next.username ?? raUser,
          }),
          'Success',
        ),
      )
    },
    onError: (e) => {
      setRaPass('')
      push(errorToast(e, 'raLogin'))
    },
  })

  const pcGamesQuery = useQuery({
    queryKey: ['external-games-state'],
    queryFn: externalGamesState,
    enabled: step === 'accounts',
    retry: false,
  })
  const togglePcGames = useMutation({
    mutationFn: async (enabled: boolean) => {
      const cur = pcGamesQuery.data?.prefs
      return externalGamesSetPrefs(
        enabled,
        cur?.autoCheckin ?? false,
        cur?.minStableSecs ?? 30,
        cur?.showInLibrary ?? true,
        cur?.sharePresence ?? false,
        cur?.autoLinkCatalog ?? false,
      )
    },
    onSuccess: (dto) => {
      qc.setQueryData(['external-games-state'], dto)
    },
    onError: (e) => push(errorToast(e, 'saveChanges')),
  })

  const onRaSubmit = (e: FormEvent) => {
    e.preventDefault()
    const u = raUser.trim()
    if (!u || !raPass || raSignIn.isPending) return
    raSignIn.mutate({ u, p: raPass })
  }

  const anyAccountConnected = Boolean(alvaCached.data?.connected || raQuery.data?.connected)

  if (profile.isLoading) return <LoadingState />
  // já passou pelo onboarding, ou sem backend pra persistir → manda pra Home
  if (profile.data?.onboarded || profile.isError) return <Navigate to="/" replace />

  const initial: Draft = draft ?? {
    name: profile.data?.name ?? '',
    bio: profile.data?.bio ?? null,
    avatar: profile.data?.avatar ?? 'preset:1',
  }
  const nameOk = (draft?.name ?? initial.name).trim().length > 0

  // "Tudo pronto para começar": fecha o modal e abre a página inicial.
  const start = () => {
    const d = draft ?? initial
    setOpen(false)
    window.setTimeout(() => {
      qc.setQueryData(['profile'], { ...d, onboarded: true })
      qc.invalidateQueries({ queryKey: ['profile'] })
      navigate('/', { replace: true })
    }, SWAP_MS)
  }

  return (
    <>
      <div className={s.bg}>
        <AnimatedBackground />
      </div>
      <Dialog open={open} modalType="alert">
        <DialogSurface className={s.surface} backdrop={{ className: s.backdrop }}>
          <DialogBody className={s.body}>
            {step === 'welcome' && (
              <>
                <DialogTitle>{t('onboarding.welcomeTitle')}</DialogTitle>
                <DialogContent className={mergeClasses(s.content, s.welcome)}>
                  <div className={s.langs}>
                    <Subtitle2 id="onboarding-lang" className={s.langTitle}>
                      {t('onboarding.chooseLanguage')}
                    </Subtitle2>
                    {/* Escolha única em botões grandes: o grupo é um
                        `radiogroup` e cada botão um `radio` (leitor de tela);
                        o escolhido fica em destaque, sem ícone de check
                        (pedido do usuário). */}
                    <div
                      role="radiogroup"
                      aria-labelledby="onboarding-lang"
                      style={{ display: 'contents' }}
                    >
                      {(['auto', ...LANGUAGES] as LanguagePreference[]).map((l) => (
                        <Button
                          key={l}
                          size="large"
                          role="radio"
                          aria-checked={lang === l}
                          appearance={lang === l ? 'primary' : 'secondary'}
                          // não escolhido: o secundário preenchido dos modais
                          className={mergeClasses(s.langBtn, lang !== l && btn.secondary)}
                          onClick={() => {
                            setLang(l)
                            void setLanguagePreference(l)
                          }}
                        >
                          {/* cada idioma no próprio nome (quem não lê o atual acha o seu) */}
                          {t(l === 'auto' ? 'language.auto' : `language.${l}`)}
                        </Button>
                      ))}
                    </div>
                  </div>
                  <div className={s.hello}>
                    <div key={lang} className={s.helloWord}>
                      {t('onboarding.hello')}
                    </div>
                    <div className={s.words} aria-hidden>
                    {WELCOMES.map((w, i) => (
                      <span
                        key={w}
                        className={s.word}
                        style={{
                          animationDelay: `${250 + i * 220}ms`,
                          fontSize: `${[28, 22, 26, 20, 24][i % 5]}px`,
                        }}
                      >
                        {w}
                      </span>
                    ))}
                    </div>
                  </div>
                </DialogContent>
                <DialogActions>
                  <Button appearance="primary" size="large" onClick={() => go('accessibility')}>
                    {t('onboarding.continue')}
                  </Button>
                </DialogActions>
              </>
            )}

            {step === 'accessibility' && (
              <>
                <DialogTitle>{t('settings.tabs.accessibility')}</DialogTitle>
                <DialogContent className={s.content}>
                  <Body1 className={s.muted}>{t('onboarding.accessibilityText')}</Body1>
                  {/* as mesmas opções de Configurações › Acessibilidade */}
                  <AccessibilityOptions />
                </DialogContent>
                <DialogActions>
                  <Button
                    appearance="secondary"
                    size="large"
                    className={btn.secondary}
                    onClick={() => go('welcome')}
                  >
                    {t('common.back')}
                  </Button>
                  <Button appearance="primary" size="large" onClick={() => go('profile')}>
                    {t('onboarding.continue')}
                  </Button>
                </DialogActions>
              </>
            )}

            {step === 'profile' && (
              <>
                <DialogTitle>{t('onboarding.profileTitle')}</DialogTitle>
                <DialogContent className={s.content}>
                  <Body1 className={s.muted}>{t('onboarding.profileText')}</Body1>
                  {/* como em Configurações › Perfil (avatar grande | campos),
                      sem a bio (pedido do usuário) */}
                  <ProfileForm
                    initial={initial}
                    showBio={false}
                    layout="columns"
                    avatarSide="end"
                    inputSize="large"
                    className={s.profileForm}
                    onChange={onDraft}
                  />
                </DialogContent>
                <DialogActions>
                  <Button
                    appearance="secondary"
                    size="large"
                    className={btn.secondary}
                    onClick={() => go('accessibility')}
                  >
                    {t('common.back')}
                  </Button>
                  <Button
                    appearance="primary"
                    size="large"
                    disabled={!nameOk || finish.isPending}
                    onClick={() => finish.mutate(draft ?? initial)}
                  >
                    {t('onboarding.continue')}
                  </Button>
                </DialogActions>
              </>
            )}

            {step === 'library' && (
              <OnboardingLibrary
                dirs={libraryDirs}
                onAdd={(dir) => setLibraryDirs((cur) => [...cur, dir])}
                onBack={() => go('profile')}
                onNext={() => go('cores')}
              />
            )}

            {step === 'cores' && (
              <OnboardingCores
                onBack={() => go('library')}
                onNext={() => go(online ? 'accounts' : 'done')}
              />
            )}

            {step === 'accounts' && (
              <>
                <DialogTitle>{t('onboarding.accountsTitle')}</DialogTitle>
                <DialogContent className={s.content}>
                  <Body1 className={s.muted}>
                    {t(online ? 'onboarding.accountsText' : 'onboarding.accountsOffline')}
                  </Body1>

                  {online && (
                    <>
                  <TabList
                    aria-label={t('onboarding.accountsTitle')}
                    className={mergeClasses(tb.tabs, s.accountTabs)}
                    selectedValue={accountTab}
                    onTabSelect={(_, d) => setAccountTab(d.value as AccountTab)}
                  >
                    <Tab
                      value="alvanista"
                      id="onboarding-tab-alvanista"
                      aria-controls="onboarding-account-panel"
                      icon={<img src={alvanistaSymbol} alt="" className={s.tabSymbol} />}
                    >
                      {t('onboarding.alvanistaTitle')}
                    </Tab>
                    <Tab
                      value="ra"
                      id="onboarding-tab-ra"
                      aria-controls="onboarding-account-panel"
                      icon={<TrophyRegular />}
                    >
                      {t('onboarding.raTitle')}
                    </Tab>
                    <Tab
                      value="pc"
                      id="onboarding-tab-pc"
                      aria-controls="onboarding-account-panel"
                      icon={<DesktopRegular />}
                    >
                      {t('onboarding.pcStoresTab')}
                    </Tab>
                  </TabList>

                  <div
                    key={accountTab}
                    id="onboarding-account-panel"
                    role="tabpanel"
                    aria-labelledby={`onboarding-tab-${accountTab}`}
                    className={s.accountPanel}
                    data-nav-group
                  >
                    {accountTab === 'alvanista' && (
                      <div className={s.alvaPane}>
                        {/* a mesma arte do site do ReEmu (site/screens/alvanista.webp) */}
                        <img
                          src={alvanistaArt}
                          alt={t('onboarding.alvanistaArtAlt')}
                          className={s.alvaArt}
                        />
                        <div className={s.accountCard}>
                          <div className={s.accountText}>
                            <div className={s.accountHeader}>
                              <Body1Strong>{t('onboarding.alvanistaTitle')}</Body1Strong>
                              {alvaCached.data?.connected && (
                                <Badge appearance="filled" color="success">
                                  {alvaCached.data.username
                                    ? `@${alvaCached.data.username}`
                                    : t('onboarding.connectedBadge')}
                                </Badge>
                              )}
                            </div>
                            <Caption1 className={s.accountDesc}>
                              {t('onboarding.alvanistaDesc')}
                            </Caption1>
                          </div>

                          <div className={s.accountActions}>
                            {alvaCached.data?.connected ? (
                              <Caption1 className={s.accountDesc}>
                                {t('onboarding.alvanistaConnectedHint')}
                              </Caption1>
                            ) : connectingAlva ? (
                              <>
                                <Caption1 className={s.accountDesc}>
                                  {t('onboarding.alvanistaWaiting')}
                                </Caption1>
                                <Button
                                  appearance="secondary"
                                  className={btn.secondary}
                                  onClick={cancelAlvanista}
                                >
                                  {t('common.cancel')}
                                </Button>
                              </>
                            ) : (
                              <AlvanistaButton onClick={connectAlvanista} />
                            )}
                          </div>
                        </div>
                      </div>
                    )}

                    {accountTab === 'ra' && (
                      <div className={mergeClasses(s.accountCard, s.singleCard)}>
                        <div className={s.accountText}>
                          <div className={s.accountHeader}>
                            <div className={s.accountTitleRow}>
                              <TrophyRegular className={s.accountIcon} />
                              <Body1Strong>{t('onboarding.raTitle')}</Body1Strong>
                            </div>
                            {raQuery.data?.connected && (
                              <Badge appearance="filled" color="success">
                                {raQuery.data.displayName ??
                                  raQuery.data.username ??
                                  t('onboarding.connectedBadge')}
                              </Badge>
                            )}
                          </div>
                          <Caption1 className={s.accountDesc}>{t('onboarding.raDesc')}</Caption1>
                        </div>

                        {raQuery.data?.connected ? (
                          <Caption1 className={s.accountDesc}>
                            {t('onboarding.raConnectedHint')}
                          </Caption1>
                        ) : (
                          <form className={s.raForm} onSubmit={onRaSubmit}>
                            <Input
                              value={raUser}
                              placeholder={t('onboarding.raUsernamePlaceholder')}
                              aria-label={t('onboarding.raUsernamePlaceholder')}
                              onChange={(_, d) => setRaUser(d.value)}
                            />
                            <Input
                              type="password"
                              value={raPass}
                              placeholder={t('onboarding.raPasswordPlaceholder')}
                              aria-label={t('onboarding.raPasswordPlaceholder')}
                              onChange={(_, d) => setRaPass(d.value)}
                            />
                            <Button
                              type="submit"
                              appearance="secondary"
                              className={btn.secondary}
                              disabled={!raUser.trim() || !raPass || raSignIn.isPending}
                            >
                              {t('onboarding.raConnectAction')}
                            </Button>
                          </form>
                        )}
                      </div>
                    )}

                    {accountTab === 'pc' && (
                      <div className={mergeClasses(s.accountCard, s.singleCard)}>
                        <div className={s.accountText}>
                          <div className={s.accountHeader}>
                            <div className={s.accountTitleRow}>
                              <DesktopRegular className={s.accountIcon} />
                              <Body1Strong>{t('onboarding.pcStoresTitle')}</Body1Strong>
                            </div>
                            {(pcGamesQuery.data?.games.length ?? 0) > 0 && (
                              <Badge appearance="tint" color="informative">
                                {t('onboarding.pcStoresFoundBadge', {
                                  count: pcGamesQuery.data?.games.length ?? 0,
                                })}
                              </Badge>
                            )}
                          </div>
                          <Caption1 className={s.accountDesc}>
                            {t('onboarding.pcStoresDesc')}
                          </Caption1>
                        </div>

                        <div className={s.accountActions}>
                          <Switch
                            checked={pcGamesQuery.data?.prefs.enabled ?? true}
                            disabled={togglePcGames.isPending || pcGamesQuery.isLoading}
                            label={t('onboarding.pcStoresToggle')}
                            onChange={(_, d) => togglePcGames.mutate(d.checked)}
                          />
                        </div>
                      </div>
                    )}
                  </div>
                    </>
                  )}
                </DialogContent>
                <DialogActions>
                  <Button
                    appearance="secondary"
                    size="large"
                    className={btn.secondary}
                    onClick={() => go('cores')}
                  >
                    {t('common.back')}
                  </Button>
                  <Button appearance="primary" size="large" onClick={() => go('done')}>
                    {anyAccountConnected ? t('onboarding.continue') : t('onboarding.skipForNow')}
                  </Button>
                </DialogActions>
              </>
            )}

            {step === 'done' && (
              <>
                <DialogTitle className={s.srOnly}>
                  {t('onboarding.welcomeUser', { name: (draft?.name ?? initial.name).trim() })}
                </DialogTitle>
                <DialogContent className={mergeClasses(s.content, s.done)}>
                  <ProfileAvatar
                    profile={{ name: draft?.name ?? initial.name, avatar: draft?.avatar ?? initial.avatar }}
                    size={128}
                    className={s.doneAvatar}
                  />
                  <div className={s.doneTitle} aria-hidden>
                    {t('onboarding.welcomeUser', { name: (draft?.name ?? initial.name).trim() })}
                  </div>
                  <div className={s.doneText}>{t('onboarding.readyText')}</div>
                </DialogContent>
                <DialogActions className={s.doneActions}>
                  <Button appearance="primary" size="large" onClick={start}>
                    {t('onboarding.allSet')}
                  </Button>
                </DialogActions>
              </>
            )}
          </DialogBody>
        </DialogSurface>
      </Dialog>
      {/* Portal próprio, uma camada acima do Dialog (o nó do portal do Fluent
          é `z-index: 1000000`): dentro do DialogSurface o `position: fixed`
          ficava preso ao modal, e fora de um portal o modal cobria a barra. */}
      {!keyboard && (
        <Portal mountNode={{ className: s.hintsLayer }}>
          <ButtonHints hints={hints} />
        </Portal>
      )}
    </>
  )
}

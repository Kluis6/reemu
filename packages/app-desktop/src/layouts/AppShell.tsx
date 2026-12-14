import {
  ChatFilled,
  ChatRegular,
  ChevronLeftRegular,
  FullScreenMaximizeRegular,
  FullScreenMinimizeRegular,
  HomeFilled,
  HomeRegular,
  LibraryFilled,
  LibraryRegular,
  LiveFilled,
  LiveRegular,
  PeopleFilled,
  PeopleRegular,
  PowerRegular,
  SettingsFilled,
  SettingsRegular,
} from "@fluentui/react-icons";
import {
  Button,
  SearchBox,
  Tooltip,
  makeStyles,
  mergeClasses,
  tokens,
} from "@fluentui/react-components";
import { Fragment, useEffect, useRef, useState, type ReactNode, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { NavLink, Outlet, useLocation, useNavigate, useNavigation } from "react-router-dom";
import { AnimatedBackground } from "../components/AnimatedBackground";
import { Screensaver } from "../components/Screensaver";
import { useScreensaver } from "../hooks/useScreensaver";
import { ButtonHints } from "../components/ButtonHints";
import { useWallpaperStore } from "../stores/useWallpaperStore";
import { Clock } from "../components/Clock";
import { GamepadStatus } from "../components/GamepadStatus";
import { NetworkStatus } from "../components/NetworkStatus";
import { NotificationBell } from "../components/NotificationBell";
import { PowerMenuDialog } from "../components/PowerMenuDialog";
import { ProfileDrawer } from "../components/ProfileDrawer";
import { ProfileAvatar } from "../components/ProfileAvatar";
import { RouteTransition, useRouteFadeStyles } from "../components/RouteTransition";
import { useCustomCaption } from "../components/WindowCaption";
import { LoadingState } from "../components/EmptyState";
import { UpdateDialog } from "../components/UpdateDialog";
import { ShaderFailureDialog } from "../components/ShaderFailureDialog";
import { useCoreUpdates } from "../hooks/useCoreUpdates";
import { usePackUpdates } from "../hooks/usePackUpdates";
import { useFocusMemory } from "../hooks/useFocusMemory";
import { useNavHints } from "../hooks/useNavHints";
import { navigateBack } from "../lib/focusNav";
import { useShaderFailures } from "../hooks/useShaderFailures";
import { useAlvanistaStatusEvents, useEffectiveProfile } from "../hooks/useEffectiveProfile";
import { useAlvanistaHomeEvents } from "../hooks/useAlvanistaHome";
import { useCatalogEvents } from "../hooks/useCatalog";
import { useCreatorRadarEvents, useCreatorRadarFeed } from "../hooks/useCreatorRadar";
import { useParties, usePartiesEnabled } from "../hooks/useParties";
import { useRealtimeAccess } from "../hooks/useAlvanistaRealtime";
import { useRealtimeStore } from "../stores/useRealtimeStore";
import { useSyncEvents } from "../hooks/useSync";
import { isLiveKind } from "../lib/creatorRadarCatalog";
import { usePodcastPlayerStore } from "../stores/usePodcastPlayerStore";
import { useFullscreen } from "../hooks/useFullscreen";
import { useBackgroundRuntimeSync } from "../hooks/useBackgroundRuntime";
import { useUiActivitySync } from "../hooks/useUiActivitySync";
import { useUpdateCheck } from "../hooks/useUpdateCheck";
import { RailIconBadge } from "../components/RailIconBadge";
import { useSettingsBadges } from "../hooks/useSettingsBadges";
import { SETTINGS_SECTIONS } from "./settingsSections";
import { useSearchStore } from "../stores/useSearchStore";
import { RAIL_ICON, TARGET_MIN, TOPBAR_TOP } from "../styles/metrics";
import { useShellStyles } from "../styles/xbox";
import { TOOLTIP_POSITION } from "../lib/tooltip";

const useLocalStyles = makeStyles({
  // O desenho de People ocupa menos altura no SVG que os demais ícones.
  railNetworkIcon: { fontSize: `${RAIL_ICON + 4}px` },
  topbarControls: { display: "contents" },
  settingsSurface: {
    backgroundColor: "var(--reemuPage)",
    "--reemuPageTop": `calc(${TOPBAR_TOP}px + var(--reemuInsetY, 0px))`,
    // A barra fica (tela cheia, controle, rede e relógio), sem Voltar nem
    // busca: o cabeçalho de Configurações (Voltar e caminho) passa por baixo
    // dela, então só os controles recebem o clique.
    "& [data-nav-topbar]": { pointerEvents: "none" },
    "& [data-nav-topbar] :is(button, .reemu-topbar-status)": { pointerEvents: "auto" },
  },
  // Título da página no lugar da busca (Minha rede, Radar de Criadores,
  // Mensagens): a mesma letra e a mesma linha de 32 px do título de
  // Configurações (`SettingsLayout`, `crumbButton`).
  topbarTitle: {
    margin: 0,
    minWidth: 0,
    overflow: "hidden",
    textOverflow: "ellipsis",
    whiteSpace: "nowrap",
    paddingBlock: "1px",
    // O texto do título de Configurações fica 21 px depois do Voltar: os 12
    // do espaço da barra mais 1 de borda e 8 de padding do `BreadcrumbButton`.
    paddingInline: `calc(1px + ${tokens.spacingHorizontalS})`,
    color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground1})`,
    textShadow: "var(--reemuWallpaperTextShadow, none)",
    fontFamily: "var(--reemuFontDisplay)",
    fontSize: tokens.fontSizeHero700,
    lineHeight: `${TARGET_MIN - 2}px`,
    fontWeight: tokens.fontWeightBold,
  },
  settingsLoading: {
    position: "absolute",
    inset: 0,
    display: "grid",
    placeItems: "center",
  },
  settingsLoadingContent: { display: "none" },
  // Voltar/Fullscreen: mesmo tom de fundo da sidebar (`rail`,
  // `colorNeutralBackground2`) no fundo E na borda — a borda fica sempre da
  // mesma cor do fundo (em repouso e no hover), então nunca aparece como uma
  // linha separada. `border` (não `borderColor`: o Griffel não aceita esse
  // shorthand isolado, só `shorthands.borderColor()` — ver
  // griffel.js.org/react/guides/limitations).
  navBtn: {
    backgroundColor: `${tokens.colorNeutralBackground2} !important`,
    border: `1px solid ${tokens.colorNeutralBackground2} !important`,
    ":hover": {
      backgroundColor: `${tokens.colorNeutralBackground2Hover} !important`,
      border: `1px solid ${tokens.colorNeutralBackground2Hover} !important`,
    },
  },
  scrollWithPodcastDock: {
    paddingBottom: "calc(var(--reemuScrollPadB, 40px) + 92px) !important",
  },
});

// Presença/status do perfil ainda não existe — o badge e o anel do avatar
// entram quando tivermos rede social. Por ora, sempre desligados.
const SHOW_AVATAR_BADGE = false;
const SHOW_AVATAR_RING = false;
const SETTINGS_PATH = /^\/settings(?:\/|$)/;
/** Telas com o título no lugar da busca da barra do topo, e a chave dele. */
const TOPBAR_TITLES: { path: RegExp; title: "nav.network" | "creatorRadar.title" | "chat.title" }[] = [
  { path: /^\/rede\/?$/, title: "nav.network" },
  { path: /^\/radar\/?$/, title: "creatorRadar.title" },
  { path: /^\/mensagens\/?$/, title: "chat.title" },
];

export type AppShellOutletContext = {
  scrollRef: RefObject<HTMLDivElement | null>;
  topbarRef: RefObject<HTMLDivElement | null>;
  topbarControlsRef: RefObject<HTMLDivElement | null>;
  backButton: ReactNode;
};

// Ícone Regular normalmente, Filled quando a rota está ativa — mesma
// linguagem do rail do Xbox de verdade.
const RAIL = [
  {
    to: "/",
    end: true,
    icon: <HomeRegular />,
    activeIcon: <HomeFilled />,
    label: "nav.home",
  },
  {
    to: "/library",
    end: true,
    icon: <LibraryRegular />,
    activeIcon: <LibraryFilled />,
    label: "nav.library",
  },
  {
    to: "/settings",
    // NÃO `end: true`: "/settings" sozinho nunca é a rota renderizada — o
    // índice redireciona pra "/settings/perfil" (ver router.tsx), então com
    // `end` o NavLink nunca batia e o ícone nunca acendia em nenhuma
    // subpágina de Configurações.
    end: false,
    icon: <SettingsRegular />,
    activeIcon: <SettingsFilled />,
    label: "nav.settings",
  },
  {
    to: "/rede",
    end: false,
    icon: <PeopleRegular />,
    activeIcon: <PeopleFilled />,
    label: "nav.network",
  },
  {
    to: "/radar",
    end: true,
    icon: <LiveRegular />,
    activeIcon: <LiveFilled />,
    label: "nav.creatorRadar",
  },
  {
    // Chat do Alvanista; `?c=<AlvaID>` abre a conversa (o NavLink ignora a query).
    to: "/mensagens",
    end: true,
    icon: <ChatRegular />,
    activeIcon: <ChatFilled />,
    label: "nav.messages",
  },
] as const;


export function AppShell() {
  const { t } = useTranslation();
  const s = useShellStyles();
  const l = useLocalStyles();
  const fade = useRouteFadeStyles();
  const navigate = useNavigate();
  const { pathname } = useLocation();
  const pendingPath = useNavigation().location?.pathname;
  const loadingSettings = !!pendingPath && pendingPath !== pathname && SETTINGS_PATH.test(pendingPath);
  const settingsSurface = loadingSettings || SETTINGS_PATH.test(pathname);
  const { on: fullscreen, toggle: toggleFullscreen } = useFullscreen();
  // Barra própria no Windows (`WindowCaption`): a área vazia da topbar
  // arrasta a janela, e o clique duplo maximiza.
  const dragRegion = useCustomCaption() ? "" : undefined;
  const atRoot = pathname === "/";
  const screensaver = useScreensaver(pathname);
  const wallpaperScope = useWallpaperStore((st) => st.scope);
  const [powerOpen, setPowerOpen] = useState(false);
  const [profileOpen, setProfileOpen] = useState(false);
  useUpdateCheck();
  useShaderFailures();
  useCoreUpdates();
  usePackUpdates();
  useUiActivitySync();
  useBackgroundRuntimeSync();
  const countForSettings = useSettingsBadges();
  const settingsCount = SETTINGS_SECTIONS.filter(({ key }) => countForSettings("/settings/" + key) > 0).length;

  // Conectado ao Alvanista, o perfil de lá na barra lateral e no drawer; o
  // perfil local fica guardado e volta ao desconectar.
  const profile = useEffectiveProfile();
  useAlvanistaStatusEvents();
  useAlvanistaHomeEvents();
  useCatalogEvents();
  useCreatorRadarEvents();
  useSyncEvents();
  const radarFeed = useCreatorRadarFeed();
  const radarBadgeCount = (radarFeed.data?.items ?? []).filter(
    (it) => isLiveKind(it.kind) || it.unseen,
  ).length;
  // As notificações e o chat em tempo real escutam no `RootLayout` (seguem
  // durante `/play/`, que fica fora desta casca); aqui só o contador.
  const realtimeAccess = useRealtimeAccess();
  const unreadMessages = useRealtimeStore((st) => st.unreadMessages);
  const messagesBadgeCount = realtimeAccess.chat ? unreadMessages : 0;
  // Convites de partida marcada esperando resposta, no item Minha rede.
  const partyInvites = useParties(usePartiesEnabled()).data?.invites.length ?? 0;
  const hasPodcastDock = usePodcastPlayerStore((st) => st.track !== null);
  const scrollsInsidePagePanel = /^\/(?:radar|rede)\/?$/.test(pathname);
  const search = useSearchStore();
  const searchRef = useRef<HTMLInputElement>(null);
  // Rolagem por wheel é NATIVA (o WebKitGTK já entrega inércia/suavidade
  // sozinho) — um `wheel` handler com `preventDefault` pra suavizar via JS
  // tira o scroll da thread rápida e joga na main thread, que é onde
  // React/estilo competem: fica MAIS lento, não mais suave (ver
  // trac.webkit.org/changeset/270425 e web.dev/articles/animations-guide).
  // `scroll-behavior: smooth` no CSS cobre o scrollIntoView do gamepad.
  const scrollRef = useRef<HTMLDivElement>(null);
  const topbarRef = useRef<HTMLDivElement>(null);
  const topbarControlsRef = useRef<HTMLDivElement>(null);
  // Y no controle / "/" no teclado marcam `open` → foca o campo.
  useEffect(() => {
    if (search.open) searchRef.current?.focus();
  }, [search.open]);
  // volta ao topo ao trocar de tela (a animação de entrada cobre o salto)
  useEffect(() => {
    if (scrollRef.current) scrollRef.current.scrollTop = 0;
  }, [pathname]);
  useFocusMemory(scrollRef);

  const topbarTitle = TOPBAR_TITLES.find(({ path }) => path.test(pathname))?.title;
  const onMessages = /^\/mensagens\/?$/.test(pathname);
  // (Y) Buscar: sem a busca do topo, só onde a página tem busca própria
  // (`data-local-search` em Minha rede e no Radar).
  const hints = useNavHints(scrollRef, !settingsSurface && !onMessages);
  const buttonHints = (
    <ButtonHints
      hints={search.keyboard ? [] : hints}
      placement={onMessages ? "inline" : "bottom-right"}
    />
  );
  const backButton = (
    <Tooltip positioning={TOOLTIP_POSITION} content={t("shell.backTooltip")} relationship="label">
      <Button
        appearance="secondary"
        className={mergeClasses("reemu-nav-back", l.navBtn, s.navIconBtn, s.navIconLg)}
        icon={<ChevronLeftRegular />}
        aria-label={t("hints.back")}
        onClick={() => navigateBack(navigate)}
      />
    </Tooltip>
  );
  return (
    <div className={mergeClasses("reemu-app", s.app)}>
      {/* Papel de parede: só na tela inicial ou em todas as telas (escolha em
          Aparência › Papel de parede); nunca na página do jogo, que tem a
          arte do jogo no hero. */}
      {screensaver ? <Screensaver /> : (
        !settingsSurface && (
          <AnimatedBackground
            showWallpaper={wallpaperScope === "all" ? !pathname.startsWith("/rom/") : atRoot}
          />
        )
      )}
      <nav className={s.rail} data-nav-rail>
        {/* Avatar: abre o perfil num drawer à esquerda (era um menu suspenso;
            pedido do usuário, 2026-10-29). `Button` do Fluent sem fundo
            próprio (o do `railItem`) — estados e foco padrão. */}
        <Button
          appearance="transparent"
          className={mergeClasses(s.railItem, s.railBrand)}
          aria-label={t("shell.profile")}
          aria-haspopup="dialog"
          onClick={() => setProfileOpen(true)}
        >
          <ProfileAvatar
            profile={profile ?? { name: "Jogador", avatar: "preset:1" }}
            size={32}
            className={s.railAvatarSize}
            ring={SHOW_AVATAR_RING}
            tier={profile?.tierColors}
            badge={SHOW_AVATAR_BADGE ? "available" : undefined}
          />
        </Button>

        {RAIL.map((it) => {
          const count =
            it.to === "/settings"
              ? settingsCount
              : it.to === "/radar"
                ? radarBadgeCount
                : it.to === "/mensagens"
                  ? messagesBadgeCount
                  : it.to === "/rede"
                    ? partyInvites
                    : 0;
          const label =
            it.to === "/settings" && count > 0
              ? t("shell.settingsUpdates", { label: t(it.label), count })
              : it.to === "/mensagens" && count > 0
                ? t("chat.railUnread", { count })
                : it.to === "/rede" && count > 0
                  ? t("parties.invitesLabel", { label: t(it.label), count })
                  : t(it.label);
          return (
            <Fragment key={it.to}>
              {it.to === "/rede" && <div className={s.railSep} aria-hidden />}
              <Tooltip positioning={TOOLTIP_POSITION} content={label} relationship="label">
                <NavLink
                  to={it.to}
                  end={it.end}
                  className={mergeClasses(s.railItem, it.to === "/rede" && l.railNetworkIcon)}
                  aria-label={label}
                >
                  {({ isActive }) => (
                    <RailIconBadge count={count}>{isActive ? it.activeIcon : it.icon}</RailIconBadge>
                  )}
                </NavLink>
              </Tooltip>
            </Fragment>
          );
        })}
        <div className={s.railSpacer} />

        <NotificationBell
          className={mergeClasses(s.railItem, s.railButtonIcon)}
        />
        <div className={s.railSep} />
        <Tooltip positioning={TOOLTIP_POSITION} content={t("shell.shutdown")} relationship="label">
          <Button
            className={mergeClasses(s.railItem, s.railButtonIcon)}
            onClick={() => setPowerOpen(true)}
            aria-label={t("shell.shutdown")}
            appearance="subtle"
            icon={<PowerRegular />}
          />
        </Tooltip>
      </nav>

      <PowerMenuDialog open={powerOpen} onOpenChange={setPowerOpen} />
      <ProfileDrawer
        open={profileOpen}
        onOpenChange={setProfileOpen}
        profile={profile ?? { name: "Jogador", avatar: "preset:1", bio: null }}
        bannerUrl={profile?.bannerUrl}
      />
      <UpdateDialog />
      <ShaderFailureDialog />

      <div className={mergeClasses(s.main, settingsSurface && l.settingsSurface)} data-settings-surface={settingsSurface ? "" : undefined}>
        <div className={s.topbar} ref={topbarRef} data-nav-topbar data-tauri-drag-region={dragRegion}>
          <div className={l.topbarControls} ref={topbarControlsRef}>
            {!settingsSurface && !atRoot && backButton}
            {settingsSurface ? null : topbarTitle ? (
              <>
                {/* Sem a busca de jogos aqui: o título da página no lugar
                    dela, e em Mensagens as dicas do controle ao lado. */}
                {/* `key`: o título entra com o mesmo fade da página (`RouteTransition`). */}
                <h1
                  key={pathname}
                  className={mergeClasses(l.topbarTitle, fade.layer, "reemu-on-wallpaper")}
                  data-tauri-drag-region={dragRegion}
                >
                  {t(topbarTitle)}
                </h1>
                {onMessages && buttonHints}
              </>
            ) : (
            <SearchBox
              ref={searchRef}
              className={s.search}
              data-nav-skip
              appearance="filled-darker"
              value={search.query}
              placeholder={t("shell.searchPlaceholder")}
              onFocus={() => {
                if (pathname !== "/library") navigate("/library");
                search.setOpen(true);
              }}
              onBlur={() => search.setOpen(false)}
              onChange={(_, d) => search.setQuery(d.value)}
              onKeyDown={(e) => {
                if (e.key === "Escape") {
                  search.reset();
                  searchRef.current?.blur();
                }
              }}
            />
            )}
            <div className={s.topbarSpacer} data-tauri-drag-region={dragRegion} />
            <Tooltip positioning={TOOLTIP_POSITION}
              content={
                fullscreen
                  ? t("shell.exitFullscreenTip")
                  : t("shell.fullscreenTip")
              }
              relationship="label"
            >
              <Button
                appearance="secondary"
                className={mergeClasses(l.navBtn, s.navIconBtn, s.navIconLg)}
                aria-label={
                  fullscreen ? t("shell.exitFullscreen") : t("shell.fullscreen")
                }
                icon={
                  fullscreen ? (
                    <FullScreenMinimizeRegular />
                  ) : (
                    <FullScreenMaximizeRegular />
                  )
                }
                onClick={() => void toggleFullscreen()}
              />
            </Tooltip>
            <span className={mergeClasses("reemu-topbar-status", pathname.startsWith("/rom/") && s.topbarOnArt)}>
              <GamepadStatus />
              <NetworkStatus />
              <Clock />
            </span>
          </div>
        </div>
        <div
          className={mergeClasses(s.scroll, hasPodcastDock && !settingsSurface && !scrollsInsidePagePanel && l.scrollWithPodcastDock)}
          ref={scrollRef}
          data-nav-content={pathname.startsWith("/rom/") ? "bleed" : ""}
        >
          <RouteTransition
            routeKey={SETTINGS_PATH.test(pathname) ? "/settings" : pathname}
            className={loadingSettings ? l.settingsLoadingContent : undefined}
          >
            <Outlet context={{
              scrollRef,
              topbarRef,
              topbarControlsRef,
              backButton,
            } satisfies AppShellOutletContext} />
          </RouteTransition>
        </div>
        {loadingSettings && <div className={l.settingsLoading}><LoadingState /></div>}
      </div>

      {!onMessages && buttonHints}
    </div>
  );
}

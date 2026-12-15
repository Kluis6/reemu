import {
  Body1,
  Button,
  Caption1,
  CounterBadge,
  DrawerBody,
  DrawerHeader,
  DrawerHeaderTitle,
  OverlayDrawer,
  Spinner,
  Tab,
  TabList,
  Tooltip,
  makeStyles,
  mergeClasses,
  tokens,
} from "@fluentui/react-components";
import {
  AlertRegular,
  ArrowCircleUpRegular,
  HeadphonesRegular,
  LiveRegular,
  PersonRegular,
  SparkleRegular,
  VideoRegular,
  WarningRegular,
} from "@fluentui/react-icons";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { useGamepadStore } from "../stores/useGamepadStore";
import { useNotificationStore, type AppNotification } from "../stores/useNotificationStore";
import { useRealtimeStore } from "../stores/useRealtimeStore";
import { useToastStore } from "../stores/useToastStore";
import { useTranslation } from "react-i18next";
import i18n from "../i18n";
import {
  markAllNotificationsRead,
  openNotification,
  useRealtimeAccess,
  useRealtimeConsent,
} from "../hooks/useAlvanistaRealtime";
import {
  BELL_PAGE_SIZE,
  notificationsKey,
  realtimeErrorCode,
  realtimeErrorKey,
} from "../lib/realtimeChat";
import { alvanistaNotificationsList, alvanistaOpenSite, type PartnerNotification } from "../lib/tauri";
import { sysToast } from "../lib/toast";
import { TOOLTIP_POSITION } from "../lib/tooltip";
import { floatingDrawer, useTabStyles } from "../styles/xbox";
import { CloseButton } from "./CloseButton";
import { FilterSwitch } from "./FilterSwitch";
import { RailIconBadge } from "./RailIconBadge";

const DRAWER_INSET = tokens.spacingVerticalXXL;
const CONTROL_MIN_HEIGHT = "42px";
const ITEM_INSET = 16;
type NotificationTab = "reemu" | "alvanista";

const useStyles = makeStyles({
  // Flutuante à esquerda, como o drawer de perfil e o menu de pausa.
  drawer: {
    ["--fui-Drawer--size" as string]: "min(420px, calc(100vw - 48px))",
    ...floatingDrawer("left"),
    color: tokens.colorNeutralForeground1,
  },
  // O título começa na borda do bloco de filtro.
  // O Fluent puxa o botão de ação 8 px pra fora; aqui ele para na margem.
  header: {
    paddingInline: DRAWER_INSET,
    paddingTop: DRAWER_INSET,
    "::after": { display: "none" },
    "& .fui-DrawerHeaderTitle__action": { marginRight: 0 },
  },
  tabs: {
    marginLeft: 0,
    marginTop: tokens.spacingVerticalS,
    '& .fui-Tab[aria-selected="true"]:focus .fui-CounterBadge': {
      backgroundColor: "var(--reemuOnBrand)",
      color: "var(--reemuBrandSolid)",
    },
  },
  tabContent: { display: "inline-flex", alignItems: "center", gap: tokens.spacingHorizontalS },
  tabBadge: {
    lineHeight: 1,
    // Compensa a posição óptica dos algarismos dentro do badge pequeno.
    paddingBottom: "2px",
  },
  body: {
    paddingInline: DRAWER_INSET,
    ":last-child": { paddingBottom: DRAWER_INSET },
  },
  // Filtro "só não lidas" numa faixa preenchida, como no app Xbox.
  // Mesmo respiro dos dois lados (o indicador do switch já vem sem margem
  // do `FilterSwitch`).
  filter: { marginTop: "8px", minHeight: CONTROL_MIN_HEIGHT, padding: `3px ${tokens.spacingHorizontalL}` },
  // Folga em cima: o anel e o brilho do foco não encostam no filtro.
  list: {
    display: "flex",
    flexDirection: "column",
    rowGap: "4px",
    paddingTop: "20px",
    paddingBottom: "12px",
  },
  // Linha: imagem quadrada e, ao lado, o título com o tempo à direita e o
  // texto embaixo; o bloco fica no meio da altura do ícone. Padding vertical
  // menor que o lateral (pedido do usuário, 2026-11-14). Sem borda e sem
  // fundo: a cor só aparece no hover e no foco, como no app Xbox.
  item: {
    display: "grid",
    gridTemplateColumns: "48px minmax(0, 1fr)",
    alignItems: "center",
    columnGap: "16px",
    width: "100%",
    maxWidth: "none",
    padding: `8px ${ITEM_INSET}px`,
    textAlign: "left",
    fontWeight: tokens.fontWeightRegular,
    borderTopColor: "transparent",
    borderRightColor: "transparent",
    borderBottomColor: "transparent",
    borderLeftColor: "transparent",
    backgroundColor: "transparent",
    ":focus-visible, :global(html[data-nav-focus]) &:focus": {
      backgroundColor: tokens.colorNeutralBackground3,
    },
    ":hover, :hover:active": {
      backgroundColor: tokens.colorNeutralBackground3Hover,
      borderTopColor: "transparent",
      borderRightColor: "transparent",
      borderBottomColor: "transparent",
      borderLeftColor: "transparent",
    },
  },
  // ícone num quadrado na cor de destaque do tema, como o troféu do Xbox
  thumb: {
    display: "grid",
    placeItems: "center",
    width: "48px",
    height: "48px",
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorBrandBackground,
    color: tokens.colorNeutralForegroundOnBrand,
    fontSize: "26px",
    overflow: "hidden",
  },
  thumbImg: {
    width: "100%",
    height: "100%",
    objectFit: "cover",
    display: "block",
  },
  avatarThumb: { borderRadius: tokens.borderRadiusCircular },
  itemText: { display: "flex", flexDirection: "column", rowGap: "2px", minWidth: 0 },
  // título e tempo na mesma linha
  itemHead: {
    display: "flex",
    alignItems: "baseline",
    justifyContent: "space-between",
    columnGap: tokens.spacingHorizontalM,
  },
  itemTitle: { fontWeight: tokens.fontWeightSemibold, color: tokens.colorNeutralForeground1 },
  summary: { color: tokens.colorNeutralForeground2 },
  time: { color: tokens.colorNeutralForeground2, whiteSpace: "nowrap", flexShrink: 0 },
  empty: {
    display: "block",
    color: tokens.colorNeutralForeground2,
    paddingTop: tokens.spacingVerticalM,
    paddingInline: `${ITEM_INSET}px`,
  },
  // Um botão abaixo do outro, cada um com a altura do filtro "Mostrar
  // apenas não lidas" (CONTROL_MIN_HEIGHT).
  sectionActions: {
    display: "flex",
    flexDirection: "column",
    gap: tokens.spacingVerticalS,
    marginTop: tokens.spacingVerticalM,
    "--reemuControlFill": "var(--reemuSurface2)",
    "--reemuControlFillHover": "var(--reemuSurface2Hover)",
    "--reemuControlFillPressed": "var(--reemuSurface2Pressed)",
  },
  sectionAction: { minHeight: CONTROL_MIN_HEIGHT, minWidth: 0, width: "100%" },
  listUnderHead: { paddingTop: tokens.spacingVerticalL },
  // Lida: o título perde o negrito e o tom principal.
  itemTitleRead: { fontWeight: tokens.fontWeightRegular, color: tokens.colorNeutralForeground2 },
  unreadDot: {
    display: "inline-block",
    width: "8px",
    height: "8px",
    marginRight: "6px",
    borderRadius: tokens.borderRadiusCircular,
    backgroundColor: "var(--reemuBrandAccent)",
    verticalAlign: "middle",
  },
  clamp: {
    display: "-webkit-box",
    WebkitLineClamp: "2",
    WebkitBoxOrient: "vertical",
    overflow: "hidden",
    overflowWrap: "anywhere",
  },
  alvanistaPreview: {
    display: "block",
    minWidth: 0,
    whiteSpace: "nowrap",
    overflow: "hidden",
    textOverflow: "ellipsis",
  },
  // Convite, carregando e erro da seção do Alvanista.
  note: {
    display: "flex",
    flexDirection: "column",
    alignItems: "flex-start",
    rowGap: tokens.spacingVerticalS,
    paddingTop: tokens.spacingVerticalS,
    paddingInline: `${ITEM_INSET}px`,
  },
  hint: { color: tokens.colorNeutralForeground3 },
});

function ago(at: number): string {
  const min = Math.round((Date.now() - at) / 60_000);
  if (min < 1) return i18n.t("notifications.now");
  if (min < 60) return i18n.t("notifications.minAgo", { count: min });
  const h = Math.round(min / 60);
  if (h < 24) return i18n.t("notifications.hAgo", { count: h });
  return new Date(at).toLocaleDateString(i18n.language);
}

/**
 * Aba "Alvanista" do drawer: as notificações mais novas da conta (relidas
 * ao abrir e a cada `notification` do stream), com "Marcar todas como lidas"
 * e "Abrir no Alvanista". Sem o escopo, o convite para autorizar. Fechar o
 * drawer não marca nada daqui como lido.
 */
function AlvanistaSection({
  access,
  query,
  onlyUnread,
  onOpened,
  consent,
}: {
  access: ReturnType<typeof useRealtimeAccess>;
  query: ReturnType<typeof useAlvanistaNotifications>;
  onlyUnread: boolean;
  /** Abriu uma notificação no navegador: o drawer fecha. */
  onOpened: () => void;
  /** Vem do sino, que não desmonta: fechar o drawer não cancela a aprovação. */
  consent: ReturnType<typeof useRealtimeConsent>;
}) {
  const { t } = useTranslation();
  const s = useStyles();
  const qc = useQueryClient();
  const push = useToastStore((st) => st.push);
  const [markingAll, setMarkingAll] = useState(false);

  if (!access.ready) {
    return (
      <div className={s.note}>
        <Spinner size="tiny" label={t("notifications.alvanistaLoading")} />
      </div>
    );
  }

  if (!access.connected) {
    return (
      <div className={s.note}>
        <Caption1 className={s.hint}>{t("notifications.alvanistaConnectHint")}</Caption1>
        <Button appearance="primary" disabledFocusable={consent.connecting} onClick={consent.connect}>
          {consent.connecting ? t("realtime.connecting") : t("alvanista.signIn")}
        </Button>
      </div>
    );
  }

  const needsConsent =
    !access.notifications ||
    (query.isError && realtimeErrorCode(query.error) === "needs_consent");
  const items = query.data?.items ?? [];
  const anyUnread = (query.data?.unread ?? 0) > 0;

  const markAll = () => {
    setMarkingAll(true);
    markAllNotificationsRead(qc)
      .catch(() => push(sysToast(t("notifications.alvanistaMarkAllFailed"), "Error")))
      .finally(() => setMarkingAll(false));
  };

  const select = (n: PartnerNotification) => {
    openNotification(qc, n);
    if (n.webUrl) onOpened();
  };

  return (
    <>
      <div className={s.sectionActions}>
        {!needsConsent && anyUnread && (
          <Button
            className={s.sectionAction}
            appearance="secondary"
            aria-busy={markingAll}
            disabledFocusable={markingAll}
            onClick={markAll}
          >
            {t("notifications.alvanistaMarkAllRead")}
          </Button>
        )}
        <Button
          className={s.sectionAction}
          appearance="secondary"
          onClick={() => void alvanistaOpenSite("notifications").catch(() => {})}
        >
          {t("notifications.alvanistaOpenSite")}
        </Button>
      </div>
      {needsConsent ? (
        <div className={s.note}>
          <Caption1 className={s.hint}>{t("notifications.alvanistaConsent")}</Caption1>
          <Button
            appearance="primary"
            disabledFocusable={consent.connecting}
            onClick={consent.connect}
          >
            {consent.connecting ? t("realtime.connecting") : t("realtime.consentAction")}
          </Button>
        </div>
      ) : query.isLoading ? (
        <div className={s.note}>
          <Spinner size="tiny" label={t("notifications.alvanistaLoading")} />
        </div>
      ) : query.isError ? (
        <div className={s.note}>
          <Caption1 className={s.hint}>{t(realtimeErrorKey(query.error))}</Caption1>
          <Button appearance="secondary" onClick={() => void query.refetch()}>
            {t("realtime.retry")}
          </Button>
        </div>
      ) : items.length === 0 ? (
        <Caption1 className={s.empty}>
          {onlyUnread ? t("notifications.alvanistaNoUnread") : t("notifications.alvanistaEmpty")}
        </Caption1>
      ) : (
        <div className={mergeClasses(s.list, s.listUnderHead)}>
          {items.map((n) => {
            const art = n.imageUrl ?? n.actorAvatarUrl;
            const isAvatar = n.actorAvatarUrl
              ? art === n.actorAvatarUrl
              : Boolean(n.actorId && !art);
            const at = Date.parse(n.createdAt);
            return (
              <Button
                key={n.id}
                className={s.item}
                data-unread={n.isRead ? undefined : ""}
                aria-label={
                  n.isRead ? n.title : `${n.title} (${t("notifications.alvanistaUnread")})`
                }
                onClick={() => select(n)}
              >
                <span className={mergeClasses(s.thumb, isAvatar && s.avatarThumb)} aria-hidden>
                  {art ? (
                    <img src={art} alt="" className={s.thumbImg} draggable={false} />
                  ) : n.actorId ? (
                    <PersonRegular />
                  ) : (
                    <AlertRegular />
                  )}
                </span>
                <span className={s.itemText}>
                  <span className={s.itemHead}>
                    <span
                      className={mergeClasses(s.itemTitle, n.isRead && s.itemTitleRead, s.clamp)}
                    >
                      {!n.isRead && <span className={s.unreadDot} aria-hidden />}
                      {n.title}
                    </span>
                    {Number.isFinite(at) && <Caption1 className={s.time}>{ago(at)}</Caption1>}
                  </span>
                  {n.body && (
                    <Body1 className={mergeClasses(s.summary, s.alvanistaPreview)}>
                      {n.body}
                    </Body1>
                  )}
                </span>
              </Button>
            );
          })}
        </div>
      )}
    </>
  );
}

function useAlvanistaNotifications(
  access: ReturnType<typeof useRealtimeAccess>,
  open: boolean,
  onlyUnread: boolean,
) {
  return useQuery({
    queryKey: notificationsKey(access.account, onlyUnread),
    queryFn: () =>
      alvanistaNotificationsList({ page: 1, pageSize: BELL_PAGE_SIZE, unreadOnly: onlyUnread }),
    enabled: open && access.notifications,
    retry: false,
    staleTime: 0,
  });
}

/**
 * Sino da barra lateral (acima do botão Encerrar): avisos do sistema —
 * versão nova, novidades depois de atualizar, shader removido por impedir o
 * jogo de aparecer, abertos num drawer. Contador = não lidas; fechar a lista
 * marca tudo como lido. Clicar num aviso abre o modal da atualização.
 * As abas separam as duas fontes. O sino soma as não lidas das duas.
 */
export function NotificationBell({ className }: { className?: string }) {
  const { t } = useTranslation();
  const s = useStyles();
  const tabStyles = useTabStyles();
  const bell = useRef<HTMLButtonElement>(null);
  const body = useRef<HTMLDivElement>(null);
  const tabId = useId();
  const navigate = useNavigate();
  const padConnected = useGamepadStore((st) => st.devices.length > 0);
  const items = useNotificationStore((n) => n.items);
  const markAllRead = useNotificationStore((n) => n.markAllRead);
  const openDialog = useNotificationStore((n) => n.openDialog);
  const openShaderDialog = useNotificationStore((n) => n.openShaderDialog);
  const [open, setOpen] = useState(false);
  const [tab, setTab] = useState<NotificationTab>("reemu");
  const [onlyUnread, setOnlyUnread] = useState(false);
  const access = useRealtimeAccess();
  const consent = useRealtimeConsent();
  const remoteUnread = useRealtimeStore((st) => st.unreadNotifications);
  const alvanistaQuery = useAlvanistaNotifications(access, open, onlyUnread);
  const localUnread = items.filter((i) => !i.read);
  const alvanistaUnread = access.notifications ? remoteUnread : 0;
  const unread = localUnread.length + alvanistaUnread;
  const shown = onlyUnread ? localUnread : items;
  const tabs = [
    { value: "reemu", label: t("notifications.reemuSection"), count: localUnread.length },
    { value: "alvanista", label: t("notifications.alvanistaSection"), count: alvanistaUnread },
  ] as const;

  const openDrawer = () => {
    setTab("reemu");
    setOpen(true);
  };

  // marca ao FECHAR: enquanto a lista está aberta o destaque de "não lida"
  // continua visível. O foco vindo do controle não volta sozinho ao sino.
  const close = () => {
    setOpen(false);
    markAllRead();
    requestAnimationFrame(() => bell.current?.focus({ preventScroll: true }));
  };

  const select = (n: AppNotification) => {
    close();
    if (n.kind === "notice" || n.kind === "creatorRadar") {
      if (n.route) navigate(n.route);
      return;
    }
    if (n.kind === "shaderFailed") openShaderDialog(n.shader);
    else openDialog({ mode: n.kind === "update" ? "update" : "whatsNew", info: n.update });
  };

  return (
    <>
      <Tooltip positioning={TOOLTIP_POSITION} content={t("notifications.title")} relationship="label">
        <Button
          ref={bell}
          className={className}
          appearance="subtle"
          icon={
            <RailIconBadge count={unread}>
              <AlertRegular />
            </RailIconBadge>
          }
          aria-label={unread > 0 ? t("notifications.titleUnread", { count: unread }) : t("notifications.title")}
          onClick={openDrawer}
        />
      </Tooltip>
      <OverlayDrawer
        open={open}
        onOpenChange={(_, d) => (d.open ? openDrawer() : close())}
        position="start"
        className={s.drawer}
        aria-label={t("notifications.title")}
      >
        <DrawerHeader className={s.header}>
          <DrawerHeaderTitle action={padConnected ? undefined : <CloseButton onClick={close} />}>
            {t("notifications.title")}
          </DrawerHeaderTitle>
          <TabList
            className={mergeClasses(tabStyles.tabs, s.tabs)}
            aria-label={t("notifications.title")}
            selectedValue={tab}
            onTabSelect={(_, { value }) => {
              setTab(value === "alvanista" ? "alvanista" : "reemu");
              if (body.current) body.current.scrollTop = 0;
            }}
          >
            {tabs.map(({ value, label, count }) => (
              <Tab
                key={value}
                id={`${tabId}-tab-${value}`}
                value={value}
                aria-controls={`${tabId}-panel-${value}`}
                aria-label={count > 0 ? t("notifications.tabUnread", { label, count }) : label}
              >
                <span className={s.tabContent}>
                  {label}
                  {count > 0 && (
                    <CounterBadge className={s.tabBadge} aria-hidden count={count} overflowCount={count} size="small" color="brand" />
                  )}
                </span>
              </Tab>
            ))}
          </TabList>
          <FilterSwitch
            className={mergeClasses("reemu-block", s.filter)}
            label={t("notifications.onlyUnread")}
            checked={onlyUnread}
            onCheckedChange={setOnlyUnread}
          />
        </DrawerHeader>
        <DrawerBody ref={body} className={s.body}>
          <div role="tabpanel" id={`${tabId}-panel-reemu`} aria-labelledby={`${tabId}-tab-reemu`} hidden={tab !== "reemu"}>
            {tab === "reemu" && (shown.length === 0 ? (
              <Caption1 className={s.empty}>
                {items.length === 0 ? t("notifications.empty") : t("notifications.noUnread")}
              </Caption1>
            ) : (
              <div className={s.list}>
                {shown.map((n) => (
                  <Button
                    key={n.id}
                    className={s.item}
                    onClick={() => select(n)}
                  >
                    <span className={s.thumb} aria-hidden>
                      {n.kind === "creatorRadar" ? (
                        n.radar.artworkUrl ? (
                          <img src={n.radar.artworkUrl} alt="" className={s.thumbImg} draggable={false} />
                        ) : n.radar.kind === "live_stream" ? (
                          <LiveRegular />
                        ) : n.radar.kind === "podcast_episode" ? (
                          <HeadphonesRegular />
                        ) : (
                          <VideoRegular />
                        )
                      ) : n.kind === "update" ? (
                        <ArrowCircleUpRegular />
                      ) : n.kind === "shaderFailed" || n.kind === "notice" ? (
                        <WarningRegular />
                      ) : (
                        <SparkleRegular />
                      )}
                    </span>
                    <span className={s.itemText}>
                      <span className={s.itemHead}>
                        <span className={s.itemTitle}>{n.title}</span>
                        <Caption1 className={s.time}>{ago(n.at)}</Caption1>
                      </span>
                      <Body1 className={s.summary}>{n.summary}</Body1>
                    </span>
                  </Button>
                ))}
              </div>
            ))}
          </div>
          <div role="tabpanel" id={`${tabId}-panel-alvanista`} aria-labelledby={`${tabId}-tab-alvanista`} hidden={tab !== "alvanista"}>
            {tab === "alvanista" && (
              <AlvanistaSection
                access={access}
                query={alvanistaQuery}
                onlyUnread={onlyUnread}
                onOpened={close}
                consent={consent}
              />
            )}
          </div>
        </DrawerBody>
      </OverlayDrawer>
    </>
  );
}

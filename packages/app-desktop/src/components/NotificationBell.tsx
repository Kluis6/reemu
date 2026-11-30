import {
  Body1,
  Body1Strong,
  Button,
  Caption1,
  DrawerBody,
  DrawerHeader,
  DrawerHeaderTitle,
  OverlayDrawer,
  Spinner,
  Switch,
  Tooltip,
  makeStyles,
  mergeClasses,
  tokens,
} from "@fluentui/react-components";
import {
  AlertRegular,
  ArrowCircleUpRegular,
  CheckmarkRegular,
  HeadphonesRegular,
  LiveRegular,
  OpenRegular,
  PersonRegular,
  SparkleRegular,
  VideoRegular,
  WarningRegular,
} from "@fluentui/react-icons";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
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
import { floatingDrawer } from "../styles/xbox";
import { CloseButton } from "./CloseButton";
import { RailIconBadge } from "./RailIconBadge";

const BODY_INSET = 10;
const ITEM_INSET = 16;

const useStyles = makeStyles({
  // Flutuante à esquerda, como o drawer de perfil e o menu de pausa.
  drawer: {
    ["--fui-Drawer--size" as string]: "min(420px, calc(100vw - 48px))",
    ...floatingDrawer("left"),
    backgroundColor: tokens.colorNeutralBackground2,
    color: tokens.colorNeutralForeground1,
  },
  // O título começa na borda do bloco de filtro.
  // O Fluent puxa o botão de ação 8 px pra fora; aqui ele para na margem.
  header: {
    paddingInline: `${BODY_INSET}px`,
    "& .fui-DrawerHeaderTitle__action": { marginRight: 0 },
  },
  body: { paddingInline: `${BODY_INSET}px` },
  // Filtro "só não lidas" numa faixa preenchida, como no app Xbox.
  filter: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    columnGap: tokens.spacingHorizontalM,
    marginTop: "8px",
    padding: `6px 4px 6px ${ITEM_INSET}px`,
    borderRadius: tokens.borderRadiusMedium,
    backgroundColor: tokens.colorNeutralBackground3,
  },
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
  time: { color: tokens.colorNeutralForeground3, whiteSpace: "nowrap", flexShrink: 0 },
  empty: {
    display: "block",
    color: tokens.colorNeutralForeground3,
    paddingTop: tokens.spacingVerticalM,
    paddingInline: `${ITEM_INSET}px`,
  },
  // Título de cada seção (ReEmu / Alvanista) quando o Alvanista está conectado.
  sectionHead: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    flexWrap: "wrap",
    columnGap: tokens.spacingHorizontalS,
    rowGap: "4px",
    marginTop: "20px",
    paddingInline: `${ITEM_INSET}px`,
  },
  sectionActions: { display: "inline-flex", flexWrap: "wrap", columnGap: "4px" },
  // A lista logo abaixo de um título: menos folga em cima.
  listUnderHead: { paddingTop: "8px" },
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
  // Trecho do comentário: duas linhas no máximo.
  clamp: {
    display: "-webkit-box",
    WebkitLineClamp: "2",
    WebkitBoxOrient: "vertical",
    overflow: "hidden",
    overflowWrap: "anywhere",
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
 * Seção "Alvanista" do drawer: as notificações mais novas da conta (relidas
 * ao abrir e a cada `notification` do stream), com "Marcar todas como lidas"
 * e "Abrir no Alvanista". Sem o escopo, o convite para autorizar. Fechar o
 * drawer não marca nada daqui como lido.
 */
function AlvanistaSection({
  open,
  onlyUnread,
  onOpened,
  consent,
}: {
  open: boolean;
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
  const access = useRealtimeAccess();
  const [markingAll, setMarkingAll] = useState(false);
  // A seção monta com o drawer aberto e a lista está sempre velha
  // (`staleTime: 0`): abrir relê; um `notification` do stream invalida.
  const query = useQuery({
    queryKey: notificationsKey(onlyUnread),
    queryFn: () =>
      alvanistaNotificationsList({ page: 1, pageSize: BELL_PAGE_SIZE, unreadOnly: onlyUnread }),
    enabled: open && access.notifications,
    retry: false,
    staleTime: 0,
  });

  if (!access.connected) return null;

  const needsConsent =
    !access.notifications ||
    (query.isError && realtimeErrorCode(query.error) === "needs_consent");
  const items = query.data?.items ?? [];
  const anyUnread = items.some((n) => !n.isRead);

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
    <section aria-label={t("notifications.alvanistaSection")}>
      <div className={s.sectionHead}>
        <Body1Strong>{t("notifications.alvanistaSection")}</Body1Strong>
        <span className={s.sectionActions}>
          {!needsConsent && anyUnread && (
            <Button
              size="small"
              appearance="subtle"
              icon={markingAll ? <Spinner size="extra-tiny" /> : <CheckmarkRegular />}
              disabledFocusable={markingAll}
              onClick={markAll}
            >
              {t("notifications.alvanistaMarkAllRead")}
            </Button>
          )}
          <Button
            size="small"
            appearance="subtle"
            icon={<OpenRegular />}
            onClick={() => void alvanistaOpenSite("notifications").catch(() => {})}
          >
            {t("notifications.alvanistaOpenSite")}
          </Button>
        </span>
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
                <span className={s.thumb} aria-hidden>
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
                    <Caption1 className={mergeClasses(s.summary, s.clamp)}>{n.body}</Caption1>
                  )}
                </span>
              </Button>
            );
          })}
        </div>
      )}
    </section>
  );
}

/**
 * Sino da barra lateral (acima do botão Encerrar): avisos do sistema —
 * versão nova, novidades depois de atualizar, shader removido por impedir o
 * jogo de aparecer, abertos num drawer. Contador = não lidas; fechar a lista
 * marca tudo como lido. Clicar num aviso abre o modal da atualização.
 * Conectado ao Alvanista, a seção de lá vem embaixo (`AlvanistaSection`) e o
 * contador soma as não lidas dela; fechar não marca as do Alvanista.
 */
export function NotificationBell({ className }: { className?: string }) {
  const { t } = useTranslation();
  const s = useStyles();
  const bell = useRef<HTMLButtonElement>(null);
  const navigate = useNavigate();
  const items = useNotificationStore((n) => n.items);
  const markAllRead = useNotificationStore((n) => n.markAllRead);
  const openDialog = useNotificationStore((n) => n.openDialog);
  const openShaderDialog = useNotificationStore((n) => n.openShaderDialog);
  const [open, setOpen] = useState(false);
  const [onlyUnread, setOnlyUnread] = useState(false);
  const access = useRealtimeAccess();
  const consent = useRealtimeConsent();
  const remoteUnread = useRealtimeStore((st) => st.unreadNotifications);
  const unread = items.filter((i) => !i.read).length + (access.notifications ? remoteUnread : 0);
  const shown = onlyUnread ? items.filter((i) => !i.read) : items;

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
          onClick={() => setOpen(true)}
        />
      </Tooltip>
      <OverlayDrawer
        open={open}
        onOpenChange={(_, d) => (d.open ? setOpen(true) : close())}
        position="start"
        className={s.drawer}
        aria-label={t("notifications.title")}
      >
        <DrawerHeader className={s.header}>
          <DrawerHeaderTitle
            action={<CloseButton onClick={close} />}
          >
            {t("notifications.title")}
          </DrawerHeaderTitle>
        </DrawerHeader>
        <DrawerBody className={s.body}>
          <label className={s.filter}>
            <Body1>{t("notifications.onlyUnread")}</Body1>
            <Switch checked={onlyUnread} onChange={(_, d) => setOnlyUnread(d.checked)} />
          </label>
          {access.connected && (
            <div className={s.sectionHead}>
              <Body1Strong>{t("notifications.reemuSection")}</Body1Strong>
            </div>
          )}
          {shown.length === 0 ? (
            <Caption1 className={s.empty}>
              {items.length === 0 ? t("notifications.empty") : t("notifications.noUnread")}
            </Caption1>
          ) : (
            <div className={mergeClasses(s.list, access.connected && s.listUnderHead)}>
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
                    <Caption1 className={s.summary}>{n.summary}</Caption1>
                  </span>
                </Button>
              ))}
            </div>
          )}
          <AlvanistaSection
            open={open}
            onlyUnread={onlyUnread}
            onOpened={close}
            consent={consent}
          />
        </DrawerBody>
      </OverlayDrawer>
    </>
  );
}

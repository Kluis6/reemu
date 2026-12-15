import {
  Breadcrumb,
  BreadcrumbButton,
  BreadcrumbItem,
  makeStyles,
  mergeClasses,
  tokens,
} from "@fluentui/react-components";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { Outlet, useLocation, useNavigate, useOutletContext } from "react-router-dom";
import { RouteTransition } from "../components/RouteTransition";
import { listCoreCatalog } from "../lib/tauri";
import { PAGE_TOP, SCROLLBAR_W, TARGET_MIN, TOPBAR_TOP } from "../styles/metrics";
import { usePagePanelStyles } from "../styles/pagePanel";
import type { AppShellOutletContext } from "./AppShell";
import { SETTINGS_SECTIONS } from "./settingsSections";

const useStyles = makeStyles({
  header: {
    display: "grid",
    gridTemplateColumns: "auto minmax(0, 1fr)",
    alignContent: "start",
    // Com o caminho em duas linhas (janela estreita), o Voltar fica na
    // primeira, na altura dos controles da barra.
    alignItems: "start",
    flexShrink: 0,
    gap: tokens.spacingHorizontalM,
    // O cabeçalho começa na altura da barra global. Somado ao espaço do
    // painel, ele deixa os primeiros cards na altura do destaque da Início.
    minHeight: `calc(${PAGE_TOP - TOPBAR_TOP}px - ${tokens.spacingVerticalXL} - var(--reemuInsetY, 0px))`,
    // A barra do topo fica por cima, à direita (tela cheia, controle, rede e
    // relógio: 134 px medidos sem controle conectado, ~170 com ele): o
    // caminho quebra a linha antes de chegar nela.
    paddingRight: "200px",
  },
  back: { display: "flex" },
  crumbs: {
    minWidth: 0,
    "& ol": { flexWrap: "wrap", columnGap: tokens.spacingHorizontalS },
  },
  crumbButton: {
    fontSize: tokens.fontSizeHero700,
    // Título do console: seção em negrito e página em regular, na mesma cor.
    fontFamily: "var(--reemuFontDisplay)",
    lineHeight: `${TARGET_MIN - 2}px`,
    fontWeight: tokens.fontWeightBold,
    height: "auto",
    paddingTop: "0 !important",
    paddingBottom: "0 !important",
    color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground1})`,
    "@media (max-width: 640px)": {
      fontSize: tokens.fontSizeBase600,
      lineHeight: tokens.lineHeightBase600,
      whiteSpace: "normal",
      overflowWrap: "anywhere",
    },
  },
  crumbButtonCompact: {
    "@media (max-width: 960px)": {
      fontSize: tokens.fontSizeBase600,
      lineHeight: tokens.lineHeightBase600,
    },
  },
  crumbCurrent: { color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground1}) !important` },
  crumbPage: { fontWeight: tokens.fontWeightRegular },
  bodyPage: {
    flexGrow: 1,
    minWidth: 0,
    minHeight: 0,
    display: "flex",
    flexDirection: "column",
  },
  paneFixed: {
    minHeight: 0,
    overflow: "hidden",
    scrollbarGutter: "auto",
    // A lista reserva `SCROLLBAR_W` para a barra (`settingsList.ts`); sem
    // descontar aqui, o conteúdo ficava a 30 px da borda direita.
    paddingRight: `calc(${tokens.spacingHorizontalXXL} - ${SCROLLBAR_W}px)`,
    // 24 px também embaixo, como nos outros lados do card geral.
    paddingBottom: tokens.spacingHorizontalXXL,
  },
  // Página que se ajusta à altura útil do card em vez de rolar (Shaders: a
  // lista e a prévia descem até o padding de baixo).
  fill: { height: "100%" },
});

/** Categorias que abrem numa grade de cards (subcategorias). */
const HUB_SECTIONS = new Set(["aparencia", "sistema", "emuladores"]);

export function SettingsLayout() {
  const { t } = useTranslation();
  const styles = useStyles();
  const panel = usePagePanelStyles();
  const { pathname } = useLocation();
  const navigate = useNavigate();
  const shell = useOutletContext<AppShellOutletContext | null>();
  // mesma condição da barra de dicas (`ButtonHints`)
  const [, , catKey, sub, detail] = pathname.split("/");
  const section = SETTINGS_SECTIONS.find((s) => s.key === catKey);
  const coreList = catKey === "emuladores" && sub === "nucleos" && !detail;
  const decorations = catKey === "aparencia" && sub === "decoracoes";
  // Lista que rola por dentro, com o cabeçalho (busca, abas) parado.
  const fixedCatalog = coreList || catKey === "biblioteca" || (decorations && detail === "molduras") ||
    (catKey === "emuladores" && sub === "bios");
  const shadersPage = decorations && detail === "shaders";
  const fillPane = fixedCatalog || shadersPage ||
    (catKey === "aparencia" && (sub === "temas" || sub === "papel-de-parede"));
  const crumbButton = mergeClasses(styles.crumbButton, decorations && !!detail && styles.crumbButtonCompact);
  // nome do core no caminho de Configurações › Cores › core
  const catalog = useQuery({
    queryKey: ["core-catalog"],
    queryFn: listCoreCatalog,
    retry: false,
    enabled: catKey === "emuladores" && sub === "nucleos" && !!detail,
  });

  // Caminho do topo: cada nível acima do atual é um link.
  // Na entrada (`/settings`) é só "Configurações", já como item atual: o
  // mesmo componente nas duas telas, então o título e o começo dos cards
  // ficam no mesmo lugar (antes o hub usava um `Title2` 8 px mais alto e os
  // cards subiam 18 px — pedido do usuário).
  const crumbs: { label: string; to?: string }[] = [
    { label: t("settings.title"), to: section ? "/settings" : undefined },
  ];
  if (section) {
    const label = t(`settings.tabs.${section.id}`);
    if (decorations) {
      crumbs.push({ label, to: "/settings/aparencia" });
      crumbs.push({
        label: t("settings.tabs.video"),
        to: detail ? "/settings/aparencia/decoracoes" : undefined,
      });
      if (detail) {
        crumbs.push({
          label: shadersPage ? t("video.tabShaders") : t("video.tabBezels"),
        });
      }
    } else if (section.key === "aparencia" && sub === "protecao-de-tela") {
      crumbs.push({ label, to: "/settings/aparencia" }, { label: t("appearance.screensaver.title") });
    } else if (section.key === "aparencia" && (sub === "temas" || sub === "papel-de-parede")) {
      crumbs.push({ label, to: "/settings/aparencia" });
      crumbs.push({
        label: sub === "temas" ? t("appearance.theme.title") : t("appearance.wallpaper.title"),
      });
    } else if (
      section.key === "sistema" &&
      (sub === "opcoes" || sub === "hardware" || sub === "sobre")
    ) {
      crumbs.push({ label, to: "/settings/sistema" });
      crumbs.push({
        label:
          sub === "opcoes"
            ? t("system.options")
            : sub === "hardware"
              ? t("system.hardware.title")
              : t("about.tab"),
      });
    } else if (section.key === "emuladores" && (sub === "nucleos" || sub === "bios")) {
      crumbs.push({ label, to: "/settings/emuladores" });
      if (sub === "bios") {
        crumbs.push({ label: t("settings.tabs.bios") });
      } else {
        crumbs.push({
          label: t("settings.tabs.cores"),
          to: detail ? "/settings/emuladores/nucleos" : undefined,
        });
        if (detail) {
          crumbs.push({
            label: catalog.data?.find((c) => c.coreId === detail)?.name ?? detail,
          });
        }
      }
    } else {
      crumbs.push({ label });
    }
  }

  return (
    <div className={panel.root}>
      <div className={panel.page}>
        <div className={styles.header}>
          <div className={styles.back}>{shell?.backButton}</div>
          <Breadcrumb
            className={styles.crumbs}
            // Na raiz (`/settings`) o título é estático e o foco entra direto nos cards;
            // dentro de uma subpágina o caminho continua alcançável também pelo controle.
            data-nav-skip={!section ? "" : undefined}
            size="large"
            aria-label={t("settings.title")}
          >
            {crumbs.map((c, i) => (
              <BreadcrumbItem key={i}>
                {c.to ? (
                  <BreadcrumbButton
                    className={crumbButton}
                    onClick={() => navigate(c.to!)}
                  >
                    {c.label}
                  </BreadcrumbButton>
                ) : (
                  <BreadcrumbButton
                    className={mergeClasses(
                      crumbButton,
                      styles.crumbCurrent,
                      i > 0 && styles.crumbPage,
                    )}
                    current
                  >
                    {c.label}
                  </BreadcrumbButton>
                )}
              </BreadcrumbItem>
            ))}
          </Breadcrumb>
        </div>
        {section ? (
          <>
            {/* Remonta a cada rota: a página nova entra com a transição do app
                (e o conteúdo começa do topo). */}
            <RouteTransition routeKey={pathname} className={styles.bodyPage}>
              {/* Entrada de uma subcategoria (Aparência, Decorações): os cards
                  das opções direto na página, sem o card geral — ele só
                  aparece dentro da opção escolhida. */}
              {(HUB_SECTIONS.has(section.key) && !sub) || (decorations && !detail) ? (
                <Outlet />
              ) : (
                <div className={panel.card}>
                  <div className={mergeClasses(panel.pane, fixedCatalog && styles.paneFixed)}>
                    {fillPane ? <div className={styles.fill}><Outlet /></div> : <Outlet />}
                  </div>
                </div>
              )}
            </RouteTransition>
          </>
        ) : (
          <RouteTransition routeKey={pathname} className={styles.bodyPage}>
            <Outlet />
          </RouteTransition>
        )}
      </div>
    </div>
  );
}

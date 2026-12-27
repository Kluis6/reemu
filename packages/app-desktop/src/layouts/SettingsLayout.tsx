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
import { PAGE_TOP, TARGET_MIN, TOPBAR_TOP } from "../styles/metrics";
import { usePagePanelStyles } from "../styles/pagePanel";
import type { AppShellOutletContext } from "./AppShell";
import { groupOfSection, hubGroup, SETTINGS_SECTIONS } from "./settingsSections";

const useStyles = makeStyles({
  header: {
    display: "flex",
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
    "@media (max-width: 760px), (max-height: 500px)": {
      minHeight: `${TARGET_MIN}px`,
    },
    "@media (min-width: 561px) and (max-width: 760px), (min-width: 561px) and (max-height: 500px)": {
      paddingRight: "164px",
    },
    "@media (max-width: 560px)": {
      paddingRight: 0,
      paddingTop: "40px",
    },
  },
  back: { display: "flex", flexShrink: 0 },
  crumbs: {
    flexGrow: 1,
    minWidth: 0,
    "& ol": { flexWrap: "wrap", columnGap: tokens.spacingHorizontalS },
    "@media (max-width: 760px), (max-height: 500px)": {
      // Em pouco espaço, Voltar e o nome da página ficam sempre à vista.
      "& ol > li:not(:last-child)": { display: "none" },
    },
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
    "@media (max-width: 760px), (max-height: 500px)": {
      fontSize: tokens.fontSizeBase500,
      lineHeight: tokens.lineHeightBase500,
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
  // Página que se ajusta à altura útil do card em vez de rolar (Shaders: a
  // lista e a prévia descem até o padding de baixo).
  fill: { height: "100%" },
});

/** Categorias que abrem numa grade de cards (subcategorias). */
const HUB_SECTIONS = new Set(["aparencia", "sistema", "emuladores", "decoracoes"]);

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
  // Grade de um grupo (`/settings/conta`...) e o grupo da categoria aberta.
  const groupHub = section ? undefined : hubGroup(catKey);
  const group = section ? groupOfSection(section.key) : groupHub;
  const inside = !!section || !!groupHub;
  const coreList = catKey === "emuladores" && sub === "nucleos" && !detail;
  // Decorações: `/settings/decoracoes` (hub) e `/shaders` ou `/molduras`.
  const decorations = catKey === "decoracoes";
  // Lista que rola por dentro, com o cabeçalho (busca, abas) parado.
  const fixedCatalog = coreList || catKey === "biblioteca" || (decorations && sub === "molduras") ||
    (catKey === "emuladores" && sub === "bios");
  const shadersPage = decorations && sub === "shaders";
  const fillPane = fixedCatalog || shadersPage ||
    (catKey === "aparencia" && (sub === "temas" || sub === "papel-de-parede"));
  const crumbButton = mergeClasses(styles.crumbButton, decorations && !!sub && styles.crumbButtonCompact);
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
    { label: t("settings.title"), to: inside ? "/settings" : undefined },
  ];
  if (group) {
    crumbs.push({
      label: t(`settings.groups.${group.id}` as "settings.groups.account"),
      to: section ? `/settings/${group.key}` : undefined,
    });
  }
  if (section) {
    const label = t(`settings.tabs.${section.id}`);
    if (decorations) {
      crumbs.push({ label, to: sub ? "/settings/decoracoes" : undefined });
      if (sub) {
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
  // Caminho longo (Decorações › Shaders, Núcleos › núcleo): sem o grupo, para
  // caber numa linha; a categoria continua levando de volta à grade dela.
  if (group && section && crumbs.length > 4) crumbs.splice(1, 1);

  return (
    <div className={panel.root}>
      <div className={panel.page}>
        <div className={styles.header}>
          <div className={mergeClasses("reemu-settings-back", styles.back)}>{shell?.backButton}</div>
          <Breadcrumb
            className={styles.crumbs}
            // Na raiz (`/settings`) o título é estático e o foco entra direto nos cards;
            // dentro de uma subpágina o caminho continua alcançável também pelo controle.
            data-nav-skip={!inside ? "" : undefined}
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
              {HUB_SECTIONS.has(section.key) && !sub ? (
                <Outlet />
              ) : (
                <div className={panel.card}>
                  <div className={mergeClasses(panel.pane, fixedCatalog && panel.paneFixed)}>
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

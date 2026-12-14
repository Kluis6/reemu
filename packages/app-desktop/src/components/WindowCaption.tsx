import { makeStyles, mergeClasses, tokens } from "@fluentui/react-components";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useLocation } from "react-router-dom";
import { useFocusStore } from "../stores/useFocusStore";
import { useFullscreenStore } from "../stores/useFullscreenStore";
import { RAIL_W, SAFE_Y } from "../styles/metrics";

/**
 * Barra de título própria no Windows, como a do app Xbox: o conteúdo sobe
 * até o topo da janela e só os botões de minimizar, maximizar/restaurar e
 * fechar ficam por cima, à direita. A barra nativa sai pelo
 * `tauri.windows.conf.json` (`decorations: false`); no Linux e no macOS a
 * janela segue com a barra do sistema e este componente não desenha nada.
 *
 * Fontes: Tauri 2, "Window Customization" (barra própria com
 * `decorations: false`, `data-tauri-drag-region` e as permissões
 * `core:window:allow-*`); Microsoft Learn, "Title bar" (faixa de 32 epx,
 * glifos do Segoe Fluent Icons E921/E922/E923/E8BB, área vazia arrastável,
 * clique duplo maximiza, elementos semitransparentes com a janela inativa).
 * O clique duplo vem do próprio script de arraste do Tauri
 * (`internal_toggle_maximize`, em `core:window:default`).
 *
 * Em tela cheia não há barra. No jogo, o vídeo nativo cobre a interface:
 * a barra aparece só com o menu de pausa aberto (decisão do dono do
 * projeto, 2026-12-13).
 */

/** Largura de cada botão (o app Xbox e a barra do Windows 11 usam 46). */
const BUTTON_W = 46;
const BUTTONS = 3;
/** Fecha: vermelho do botão Fechar do Windows 11 no hover. */
const CLOSE_RED = "#C42B1C";

const isWindows =
  typeof navigator !== "undefined" && navigator.userAgent.includes("Windows");
const inTauri =
  typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

const useStyles = makeStyles({
  // Faixa arrastável de 32 epx no topo, à esquerda dos botões. Nas telas com
  // topbar ela também cobre só a área de cima da topbar (que já arrasta); nas
  // sem topbar (Configurações, onboarding, menu de pausa) é ela que arrasta.
  drag: {
    position: "fixed",
    top: 0,
    height: `${SAFE_Y}px`,
    right: `${BUTTON_W * BUTTONS}px`,
    zIndex: 3,
  },
  // No jogo o menu de pausa é um OverlayDrawer do Fluent (portal com z-index
  // 1000000): a faixa sobe acima do fundo dele para a janela seguir
  // arrastável pelo topo, abaixo só dos botões.
  dragOverMenu: { zIndex: 1000001 },
  buttons: {
    position: "fixed",
    top: 0,
    right: 0,
    display: "flex",
    // Acima de diálogos e toasts: a janela sempre pode ser movida e fechada.
    zIndex: 1000002,
    color: tokens.colorNeutralForeground1,
  },
  onArt: {
    color: "#ffffff",
    filter: "drop-shadow(0 1px 2px rgba(0, 0, 0, 0.55))",
  },
  // Janela inativa: só os glifos ficam semitransparentes (Learn, "Title
  // bar"); o fundo do hover, como o vermelho do Fechar, segue cheio, e o
  // glifo sob o cursor volta ao normal.
  inactive: { "& button:not(:hover) > span": { opacity: 0.5 } },
  button: {
    width: `${BUTTON_W}px`,
    height: `${SAFE_Y}px`,
    display: "grid",
    placeItems: "center",
    padding: 0,
    border: "none",
    borderRadius: 0,
    backgroundColor: "transparent",
    color: "inherit",
    cursor: "default",
    fontFamily: '"Segoe Fluent Icons", "Segoe MDL2 Assets"',
    // 10 epx, como no app Xbox (medido em capturas dele em 200% e 300%:
    // glifos de 20 e 30 px físicos). O Microsoft Learn ("Title bar") não
    // diz o tamanho do glifo: valor não verificado na documentação.
    fontSize: "10px",
    lineHeight: 1,
    ":hover": { backgroundColor: tokens.colorSubtleBackgroundHover },
    ":active": { backgroundColor: tokens.colorSubtleBackgroundPressed },
    ":focus-visible": {
      outline: `2px solid ${tokens.colorStrokeFocus2}`,
      outlineOffset: "-2px",
    },
  },
  close: {
    ":hover": { backgroundColor: CLOSE_RED, color: "#ffffff" },
    ":active": { backgroundColor: `${CLOSE_RED}e6`, color: "#ffffff" },
  },
});

/** Mostra a barra própria nesta rota e neste estado? */
export function captionVisible(opts: {
  windows: boolean;
  fullscreen: boolean;
  pathname: string;
  menuOpen: boolean;
}): boolean {
  if (!opts.windows || opts.fullscreen) return false;
  if (opts.pathname.startsWith("/play/")) return opts.menuOpen;
  return true;
}

/** A barra própria está valendo (Windows, fora da tela cheia)? A topbar do
 *  `AppShell` só vira área de arraste nesse caso: no Linux e no macOS a
 *  janela tem a barra do sistema, e em tela cheia não se move a janela. */
export function useCustomCaption(): boolean {
  const fullscreen = useFullscreenStore((st) => st.on);
  return inTauri && isWindows && !fullscreen;
}

/** Onde a faixa arrastável começa: depois da barra lateral, onde há uma. */
export function dragLeft(pathname: string): number {
  return pathname.startsWith("/play/") || pathname === "/onboarding"
    ? 0
    : RAIL_W;
}

export function WindowCaption() {
  const { t } = useTranslation();
  const s = useStyles();
  const { pathname } = useLocation();
  const fullscreen = useFullscreenStore((st) => st.on);
  const menuOpen = useFocusStore((st) => st.focus) === "MenuFocused";
  const visible =
    inTauri &&
    captionVisible({ windows: isWindows, fullscreen, pathname, menuOpen });
  const [maximized, setMaximized] = useState(false);
  const [active, setActive] = useState(true);

  useEffect(() => {
    if (!visible) return;
    const win = getCurrentWindow();
    let alive = true;
    const unlisten: Array<() => void> = [];
    const syncMaximized = () =>
      void win
        .isMaximized()
        .then((m) => alive && setMaximized(m))
        .catch(() => {});
    syncMaximized();
    void win
      .isFocused()
      .then((f) => alive && setActive(f))
      .catch(() => {});
    void win
      .onResized(syncMaximized)
      .then((u) => (alive ? unlisten.push(u) : u()));
    void win
      .onFocusChanged(({ payload }) => alive && setActive(payload))
      .then((u) => (alive ? unlisten.push(u) : u()));
    return () => {
      alive = false;
      unlisten.forEach((u) => u());
    };
  }, [visible]);

  if (!visible) return null;
  const win = getCurrentWindow();
  const caption = [
    {
      key: "min",
      glyph: "",
      label: t("shell.windowMinimize"),
      run: () => win.minimize(),
    },
    {
      key: "max",
      glyph: maximized ? "" : "",
      label: maximized ? t("shell.windowRestore") : t("shell.windowMaximize"),
      run: () => win.toggleMaximize(),
    },
    {
      key: "close",
      glyph: "",
      label: t("shell.windowClose"),
      run: () => win.close(),
    },
  ];
  return (
    <>
      <div
        className={mergeClasses(
          s.drag,
          pathname.startsWith("/play/") && s.dragOverMenu,
        )}
        style={{ left: `${dragLeft(pathname)}px` }}
        data-tauri-drag-region=""
        aria-hidden
      />
      <div
        className={mergeClasses(
          s.buttons,
          pathname.startsWith("/rom/") && s.onArt,
          !active && s.inactive,
        )}
        data-nav-skip
      >
        {caption.map((b) => (
          <button
            key={b.key}
            type="button"
            tabIndex={-1}
            className={mergeClasses(
              "reemu-caption",
              s.button,
              b.key === "close" && s.close,
            )}
            aria-label={b.label}
            title={b.label}
            onClick={() => void b.run().catch(() => {})}
          >
            <span aria-hidden>{b.glyph}</span>
          </button>
        ))}
      </div>
    </>
  );
}

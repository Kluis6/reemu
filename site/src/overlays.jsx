import { useEffect, useId, useRef, useState, useSyncExternalStore } from "react";
import { createRoot } from "react-dom/client";
import * as Dialog from "@radix-ui/react-dialog";
import * as Popover from "@radix-ui/react-popover";
import { lang, LANGS, setLang, t } from "../i18n.js";

function subscribeLanguage(callback) {
  addEventListener("reemu-lang", callback);
  return () => removeEventListener("reemu-lang", callback);
}

// Composição de Dialog e Sheet do shadcn/ui, com os tokens do site.
function OverlayContent({ sheet = false, children, ...props }) {
  return (
    <Dialog.Portal>
      <Dialog.Overlay className="site-overlay" />
      <Dialog.Content
        data-slot={sheet ? "sheet-content" : "dialog-content"}
        className={sheet ? "site-sheet" : "site-dialog"}
        aria-describedby={undefined}
        {...props}
      >
        {children}
      </Dialog.Content>
    </Dialog.Portal>
  );
}

function CloseButton({ buttonRef }) {
  return (
    <Dialog.Close ref={buttonRef} className="site-button site-button-subtle site-button-icon" aria-label={t("lightbox.close")}>
      <i className="fi fi-dismiss text-xl" aria-hidden="true" />
    </Dialog.Close>
  );
}

const menuLinks = [
  ["#recursos", "nav.features"],
  ["#junto", "nav.together"],
  ["#alvanista", null],
  ["#sistemas", "nav.systems"],
  ["#apoie", "nav.support"],
];
const languageNames = { "pt-BR": "Português", en: "English", es: "Español" };

function MobileMenu() {
  const locale = useSyncExternalStore(subscribeLanguage, lang);
  const [open, setOpen] = useState(false);
  const destination = useRef(null);

  useEffect(() => {
    const desktop = matchMedia("(min-width: 64rem)");
    const closeOnDesktop = ({ matches }) => {
      if (matches) setOpen(false);
    };
    desktop.addEventListener("change", closeOnDesktop);
    return () => desktop.removeEventListener("change", closeOnDesktop);
  }, []);

  return (
    <Dialog.Root open={open} onOpenChange={setOpen}>
      <Dialog.Trigger id="mobile-menu-button" className="site-button site-button-subtle site-button-icon" aria-label={t("nav.menu")}>
        <i className="fi fi-navigation text-2xl" aria-hidden="true" />
      </Dialog.Trigger>
      <OverlayContent sheet onCloseAutoFocus={(event) => {
        if (!destination.current) return;
        event.preventDefault();
        const section = document.querySelector(destination.current);
        destination.current = null;
        if (section) {
          section.tabIndex = -1;
          section.focus({ preventScroll: true });
        }
      }}>
        <header className="flex shrink-0 items-center justify-between gap-3 p-4">
          <Dialog.Title className="text-xl font-semibold">{t("nav.menu")}</Dialog.Title>
          <CloseButton />
        </header>
        <div className="flex-1 overflow-y-auto px-4 pb-4">
          <nav aria-label={t("nav.aria")} className="grid gap-1">
            {menuLinks.map(([href, key]) => (
              <Dialog.Close key={href} asChild>
                <a href={href} onClick={() => { destination.current = href; }} className="rounded-md px-3 py-2.5 font-semibold hover:bg-white/10 focus-visible:outline-2 focus-visible:outline-green">
                  {key ? t(key) : "Alvanista"}
                </a>
              </Dialog.Close>
            ))}
          </nav>
          <select className="site-button site-button-outline mt-4" aria-label={t("lang.label")} value={locale} onChange={(event) => setLang(event.target.value)}>
            {LANGS.map((language) => <option key={language} value={language}>{languageNames[language]}</option>)}
          </select>
        </div>
        <footer className="shrink-0 p-4">
          <Dialog.Close asChild><a className="download-link" href="#download" onClick={() => { destination.current = "#download"; }}>{t("nav.download")}</a></Dialog.Close>
        </footer>
      </OverlayContent>
    </Dialog.Root>
  );
}

function FeaturePopover({ feature, heading, image, onAccent }) {
  useSyncExternalStore(subscribeLanguage, lang);
  const id = useId();
  const triggerRef = useRef(null);
  const [placement, setPlacement] = useState({ side: "right" });
  const sideOffset = 10;
  const collisionPadding = 12;
  const minSideWidth = 280;
  const title = heading.textContent;
  const triggerTone = onAccent ? "focus-visible:outline-bg" : "text-ink hover:text-green focus-visible:outline-green";

  return (
    <Popover.Root onOpenChange={(open) => {
      if (!open) return;
      const trigger = triggerRef.current.getBoundingClientRect();
      const clearance = sideOffset + collisionPadding;
      const spaceRight = document.documentElement.clientWidth - trigger.right - clearance;
      const spaceLeft = trigger.left - clearance;
      const fitsToTheRight = spaceRight >= spaceLeft;
      const sideWidth = fitsToTheRight ? spaceRight : spaceLeft;
      setPlacement(sideWidth >= minSideWidth
        ? { side: fitsToTheRight ? "right" : "left", maxWidth: Math.floor(sideWidth) }
        : { side: "bottom", align: fitsToTheRight ? "start" : "end" });
    }}>
      <Popover.Trigger
        ref={triggerRef}
        data-feature-trigger
        aria-label={t("tile.learnAbout", { title })}
        className={`inline-flex items-center gap-1.5 rounded-[4px] text-[0.92rem] font-bold tracking-[0.06em] uppercase outline-offset-4 focus-visible:outline-2 ${triggerTone}`}
      >
        {t("tile.learn")}
        <i data-nudge className="fi fi-chevron-right" aria-hidden="true" />
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          data-slot="popover-content"
          side={placement.side}
          align={placement.align ?? "start"}
          sideOffset={sideOffset}
          collisionPadding={collisionPadding}
          sticky="always"
          style={{ maxWidth: placement.maxWidth }}
          className="z-[60] w-[min(24rem,calc(100vw-24px))] rounded-xl border border-line bg-surface text-ink shadow-xl"
          aria-labelledby={`${id}-title`}
          aria-describedby={`${id}-description`}
        >
          <article data-slot="card" className="grid gap-2 p-3 sm:gap-3 sm:p-4">
            <header className="flex items-center justify-between gap-3">
              <h3 id={`${id}-title`} className="text-lg leading-snug font-semibold">{title}</h3>
              <Popover.Close className="site-button site-button-subtle site-button-icon size-8 shrink-0" aria-label={t("lightbox.close")}>
                <i className="fi fi-dismiss text-lg" aria-hidden="true" />
              </Popover.Close>
            </header>
            <img
              src={image.currentSrc || image.src}
              alt={image.alt}
              width={image.getAttribute("width")}
              height={image.getAttribute("height")}
              className={`aspect-video h-auto w-full rounded-md object-contain ${placement.side === "bottom" ? "max-h-[20dvh] max-[360px]:max-h-[14dvh]" : "max-h-[32dvh]"}`}
            />
            <p id={`${id}-description`} className="text-sm leading-normal text-muted">{t(`feature.${feature}`)}</p>
          </article>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  );
}

function GalleryDialog() {
  useSyncExternalStore(subscribeLanguage, lang);
  const [shot, setShot] = useState(null);
  const triggerRef = useRef(null);

  useEffect(() => {
    function openShot(event) {
      const trigger = event.target.closest(".shot-btn");
      const tile = event.target.matches("[data-tile-media] img") && event.target.closest("[data-tile]:not([data-no-zoom])");
      const img = trigger?.querySelector("img") ?? (tile ? event.target : null);
      if (!img || (img.complete && img.naturalWidth === 0)) return;
      triggerRef.current = trigger ?? tile.querySelector("[data-feature-trigger]");
      setShot({ src: img.currentSrc || img.src, alt: img.alt });
    }
    document.addEventListener("click", openShot);
    return () => document.removeEventListener("click", openShot);
  }, []);

  return (
    <Dialog.Root open={Boolean(shot)} onOpenChange={(open) => { if (!open) setShot(null); }}>
      <OverlayContent id="lightbox" onCloseAutoFocus={(event) => {
        event.preventDefault();
        triggerRef.current?.focus();
      }}>
        <div className="mb-2 flex justify-end">
          <Dialog.Title className="sr-only">{t("lightbox.aria")}</Dialog.Title>
          <CloseButton />
        </div>
        {shot && <img src={shot.src} alt={shot.alt} className="mx-auto block max-h-[calc(100dvh-7rem)] max-w-full rounded-sm object-contain" />}
      </OverlayContent>
    </Dialog.Root>
  );
}

createRoot(document.getElementById("mobile-menu-root")).render(<MobileMenu />);
createRoot(document.getElementById("lightbox-root")).render(<GalleryDialog />);
for (const root of document.querySelectorAll("[data-feature-popover]")) {
  const tile = root.closest("[data-tile]");
  createRoot(root).render(
    <FeaturePopover
      feature={root.dataset.featurePopover}
      heading={tile.querySelector("[data-tile-text] h3")}
      image={tile.querySelector("[data-tile-media] img")}
      onAccent={root.hasAttribute("data-on-accent")}
    />,
  );
}

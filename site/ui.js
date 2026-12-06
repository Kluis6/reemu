// Registra os componentes Fluent UI 2 (`fluent-*`), aplica o tema e compõe o
// movimento da página com o Motion (https://motion.dev): o mosaico do topo,
// a entrada dos blocos ao rolar, o mosaico de recursos, a fileira de
// capturas, a faixa de download e as respostas ao mouse e ao toque. Com
// "reduzir movimento" (ou sem JS) a página aparece inteira e parada.
//
// API usada (docs oficiais, Motion 14 em JS puro): `animate` com sequências e
// mola (motion.dev/docs/animate), `stagger` (…/stagger), `inView`
// (…/inview), `scroll` (…/scroll), `hover` (…/hover) e `press` (…/press).
// A documentação do Motion não traz uma opção global de movimento reduzido
// para JS puro (o `MotionConfig` é do React), então a consulta é feita aqui
// com `prefers-reduced-motion` (MDN / Media Queries 5).
import { setTheme } from "./vendor/fluent-web-components-3.1.3.min.js";
import theme from "./vendor/reemu-theme.js";
// Bundle UMD do Motion: registra `globalThis.Motion` (copiado de
// node_modules por scripts/vendor-motion.mjs no build).
import "./vendor/motion.js";
import { t, lang, setLang, LANGS } from "./i18n.js";

const { animate, stagger, inView, scroll, hover, press } = globalThis.Motion;

setTheme(theme);

const reduceMotion = matchMedia("(prefers-reduced-motion: reduce)").matches;
// curva "sai rápido, assenta devagar" da identidade (ease-soft no tema)
const EASE = [0.2, 0.7, 0.2, 1];
// mola curta para respostas ao mouse e ao toque
const SNAP = { type: "spring", visualDuration: 0.35, bounce: 0.3 };


// Tudo o que começa escondido (`js:motion-safe:opacity-0` no HTML): os
// `.reveal`, os blocos do mosaico e os filhos de `[data-stagger]`. Sem
// IntersectionObserver (base do `inView`), aparece tudo de uma vez.
const hidden = () => [
  ...document.querySelectorAll(".reveal, [data-tile], [data-hero-in], [data-mosaic] img"),
  ...[...document.querySelectorAll("[data-stagger]")].flatMap((c) => [...c.children]),
];
const showAll = () => hidden().forEach((el) => (el.style.opacity = "1"));
const animated = !reduceMotion && "IntersectionObserver" in window;

if (animated) {
  document.documentElement.classList.add("js");
  // Entrada ao rolar: sobe 22 px e aparece; irmãos em cascata de 60 ms.
  // Sem devolver função, o `inView` para de observar depois da 1ª vez.
  const order = new Map();
  for (const el of document.querySelectorAll(".reveal")) {
    const i = order.get(el.parentElement) ?? 0;
    order.set(el.parentElement, i + 1);
    inView(
      el,
      () => {
        animate(el, { opacity: [0, 1], y: [22, 0] }, { duration: 0.7, delay: Math.min(i, 8) * 0.06, ease: EASE });
      },
      { margin: "0px 0px -8% 0px" },
    );
  }

  // Listas em cascata (`data-stagger="<s>"`, padrão 0,06 s entre itens).
  for (const box of document.querySelectorAll("[data-stagger]")) {
    const step = Number(box.dataset.stagger) || 0.06;
    inView(
      box,
      () => {
        animate(
          [...box.children],
          { opacity: [0, 1], y: [24, 0] },
          { duration: 0.6, ease: EASE, delay: stagger(step) },
        );
      },
      { amount: 0.15 },
    );
  }

  // Mosaico: o bloco sobe, a captura "assenta" (sai do zoom) e o texto entra
  // em cascata — uma sequência só por bloco.
  for (const tile of document.querySelectorAll("[data-tile]")) {
    const img = tile.querySelector("[data-tile-media] img");
    const text = [...tile.querySelector("[data-tile-text]").children];
    inView(
      tile,
      () => {
        animate([
          [tile, { opacity: [0, 1], y: [48, 0] }, { duration: 0.9, ease: EASE }],
          [img, { scale: [1.16, 1] }, { duration: 1.4, ease: EASE, at: 0 }],
          [text, { opacity: [0, 1], y: [18, 0] }, { duration: 0.6, ease: EASE, delay: stagger(0.07), at: 0.2 }],
        ]);
      },
      { amount: 0.2 },
    );
  }

  // Rede de segurança: se o navegador nunca chamar o observer, nada fica
  // invisível (o IO avisa logo de saída para todo alvo observado).
  let seen = false;
  const probe = new IntersectionObserver(() => {
    seen = true;
    probe.disconnect();
  });
  probe.observe(document.body);
  setTimeout(() => {
    if (!seen) showAll();
  }, 2500);
} else {
  showAll();
}

if (!reduceMotion) {
  // Abertura do topo: as capturas acendem do centro para as bordas, saindo
  // de um leve zoom, e o texto sobe em cascata com mola por cima delas.
  const mosaic = document.querySelector("[data-mosaic]");
  if (mosaic) {
    const tiles = [...mosaic.querySelectorAll("img")];
    const intro = [...document.querySelectorAll("[data-hero-in]")];
    animate([
      [tiles, { opacity: [0, 1], scale: [1.08, 1] }, { duration: 1.1, ease: EASE, delay: stagger(0.045, { from: "center" }) }],
      [intro, { opacity: [0, 1], y: [28, 0] }, { type: "spring", visualDuration: 0.8, bounce: 0.18, delay: stagger(0.1), at: 0.25 }],
    ]);

    // Ao rolar para fora do topo, cada coluna anda num ritmo (umas sobem,
    // outras descem): profundidade sem mexer no texto.
    const hero = document.querySelector("[data-hero]");
    const drift = [-90, 50, -140, 70, -60, 110];
    mosaic.querySelectorAll("[data-col]").forEach((col, i) => {
      scroll(animate(col, { y: [0, drift[i % drift.length]] }, { ease: "linear" }), {
        target: hero,
        offset: ["start start", "end start"],
      });
    });
  }

  // "moderna" do título, o "Emu" de "Baixe o ReEmu" (`.grad`) e o da logo do rodapé (`[data-shine]`): o gradiente verde → azul corre
  // pelo texto. O i18n troca o HTML dos títulos ao mudar o idioma, então a animação deles recomeça.
  const run = (el) => animate(el, { backgroundPosition: ["0% 0%", "-200% 0%"] }, { duration: 6, ease: "linear", repeat: Infinity });
  document.querySelectorAll("[data-shine]").forEach(run);
  let shine = [];
  const startShine = () => {
    shine.forEach((a) => a.stop());
    shine = [...document.querySelectorAll("h1 .grad, #download-titulo .grad")].map(run);
  };
  startShine();
  addEventListener("reemu-lang", startShine);

  // Mouse: a seta das chamadas anda um pouco; os atalhos levantam o ícone;
  // os cartões sobem; a captura do mosaico aproxima. `hover` ignora toque.
  hover("[data-cta]", (el) => {
    const arrow = el.querySelector("[data-nudge]");
    if (!arrow) return;
    animate(arrow, { x: 4 }, SNAP);
    return () => animate(arrow, { x: 0 }, SNAP);
  });
  hover("[data-ql]", (el) => {
    const icon = el.querySelector("[data-ql-icon]");
    animate(icon, { y: -6, scale: 1.1 }, SNAP);
    return () => animate(icon, { y: 0, scale: 1 }, SNAP);
  });
  hover("[data-lift]", (el) => {
    animate(el, { y: -4 }, SNAP);
    return () => animate(el, { y: 0 }, SNAP);
  });
  hover("[data-tile]", (el) => {
    const img = el.querySelector("[data-tile-media] img");
    animate(img, { scale: 1.04 }, { type: "spring", visualDuration: 0.6, bounce: 0.1 });
    return () => animate(img, { scale: 1 }, { type: "spring", visualDuration: 0.6, bounce: 0.1 });
  });

  // Toque/clique: afunda e volta com mola (teclado: Enter, pelo `press`).
  press("[data-press]", (el) => {
    animate(el, { scale: 0.96 }, { type: "spring", visualDuration: 0.12, bounce: 0 });
    return () => animate(el, { scale: 1 }, { type: "spring", visualDuration: 0.3, bounce: 0.45 });
  });

  // Faixa de download: a logo sobe e gira de leve conforme a faixa passa
  // pela tela (ligada à rolagem), e o brilho atrás dela pulsa.
  const banner = document.querySelector("[data-banner]");
  const logo = banner?.querySelector("[data-parallax]");
  const glow = banner?.querySelector("[data-glow]");
  if (logo) {
    scroll(animate(logo, { y: [70, -70], rotate: [-8, 8] }, { ease: "linear" }), {
      target: banner,
      offset: ["start end", "end start"],
    });
  }
  if (glow) animate(glow, { opacity: [0.55, 1], scale: [0.9, 1.06] }, { duration: 4, ease: "easeInOut", repeat: Infinity, repeatType: "reverse" });

}

// ─── Seletor de idioma ([data-langsel]): só as bandeiras ───
// Combobox "select-only" do WAI-ARIA APG
// (w3.org/WAI/ARIA/apg/patterns/combobox/examples/combobox-select-only/):
// o gatilho tem `role="combobox"` e a lista `role="listbox"`; ↑ ↓ Home End
// andam, Enter/Espaço escolhem, Esc fecha, clique fora fecha. Bandeiras em
// SVG (o Windows não desenha bandeira em emoji). Cada idioma no próprio
// idioma, como manda o costume dos seletores de idioma.
const FLAGS = {
  "pt-BR":
    '<svg viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" fill="#009c3b"/><path d="M10 1.6 18.4 7 10 12.4 1.6 7z" fill="#ffdf00"/><circle cx="10" cy="7" r="3.1" fill="#002776"/><path d="M7.1 6.2c2-.6 4.2-.3 5.9.8" stroke="#fff" stroke-width=".7" fill="none"/></svg>',
  en:
    '<svg viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" fill="#fff"/><path d="M0 0h20v1.08H0zm0 2.15h20v1.08H0zm0 2.16h20v1.07H0zm0 2.15h20v1.08H0zm0 2.15h20v1.08H0zm0 2.16h20v1.07H0zm0 2.15h20V14H0z" fill="#b22234"/><rect width="8.4" height="7.54" fill="#3c3b6e"/><g fill="#fff"><circle cx="1.4" cy="1.3" r=".45"/><circle cx="3.5" cy="1.3" r=".45"/><circle cx="5.6" cy="1.3" r=".45"/><circle cx="7.6" cy="1.3" r=".45"/><circle cx="2.45" cy="2.85" r=".45"/><circle cx="4.55" cy="2.85" r=".45"/><circle cx="6.6" cy="2.85" r=".45"/><circle cx="1.4" cy="4.4" r=".45"/><circle cx="3.5" cy="4.4" r=".45"/><circle cx="5.6" cy="4.4" r=".45"/><circle cx="7.6" cy="4.4" r=".45"/><circle cx="2.45" cy="5.95" r=".45"/><circle cx="4.55" cy="5.95" r=".45"/><circle cx="6.6" cy="5.95" r=".45"/></g></svg>',
  es: '<svg viewBox="0 0 20 14" aria-hidden="true"><rect width="20" height="14" fill="#aa151b"/><rect y="3.5" width="20" height="7" fill="#f1bf00"/></svg>',
};
const LANG_NAME = { "pt-BR": "Português (Brasil)", en: "English", es: "Español" };
const FLAG_BOX =
  "block h-[15px] w-[22px] shrink-0 overflow-hidden rounded-[3px] shadow-[0_0_0_1px_rgba(255,255,255,0.18)] [&>svg]:block [&>svg]:size-full";

document.querySelectorAll("[data-langsel]").forEach((box, n) => {
  const listId = `idiomas-${n}`;
  box.innerHTML = `
    <div role="combobox" tabindex="0" aria-haspopup="listbox" aria-expanded="false" aria-controls="${listId}"
      class="flex h-9 cursor-pointer items-center gap-1.5 rounded-[var(--borderRadiusMedium,4px)] px-2.5 text-white/85 transition-colors select-none hover:bg-white/8 hover:text-white focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-green">
      <span data-flag class="${FLAG_BOX}"></span><i class="fi fi-chevron-down text-[0.85rem]" aria-hidden="true"></i>
    </div>
    <ul id="${listId}" role="listbox" tabindex="-1" hidden
      class="absolute top-full right-0 z-50 mt-2 flex flex-col gap-0.5 rounded-[14px] border border-white/10 bg-surface p-1.5 shadow-[0_16px_40px_-12px_rgba(0,0,0,0.9)] lg:right-auto lg:left-1/2 lg:-translate-x-1/2">
      ${LANGS.map(
        (l) => `<li role="option" id="${listId}-${l}" data-lang-opt="${l}" lang="${l}" aria-label="${LANG_NAME[l]}" title="${LANG_NAME[l]}"
          class="grid cursor-pointer place-items-center rounded-[10px] px-3 py-2.5 hover:bg-white/8 data-current:bg-white/12 aria-selected:outline-2 aria-selected:-outline-offset-2 aria-selected:outline-green/70"><span class="${FLAG_BOX}">${FLAGS[l]}</span></li>`,
      ).join("")}
    </ul>`;
  const combo = box.querySelector('[role="combobox"]');
  const list = box.querySelector('[role="listbox"]');
  const opts = [...list.querySelectorAll('[role="option"]')];
  let active = 0;

  const paint = () => {
    const cur = lang();
    combo.querySelector("[data-flag]").innerHTML = FLAGS[cur];
    combo.setAttribute("aria-label", `${t("lang.label")}: ${LANG_NAME[cur]}`);
    list.setAttribute("aria-label", t("lang.label"));
    opts.forEach((o) => o.setAttribute("aria-selected", String(o.dataset.langOpt === cur)));
  };
  const mark = (i) => {
    active = (i + opts.length) % opts.length;
    opts.forEach((o, k) => o.toggleAttribute("data-current", k === active));
    combo.setAttribute("aria-activedescendant", opts[active].id);
  };
  const isOpen = () => combo.getAttribute("aria-expanded") === "true";
  const open = () => {
    if (isOpen()) return;
    combo.setAttribute("aria-expanded", "true");
    list.hidden = false;
    mark(Math.max(0, LANGS.indexOf(lang())));
    if (!reduceMotion)
      animate(opts, { opacity: [0, 1], y: [-6, 0] }, { duration: 0.22, ease: EASE, delay: stagger(0.04) });
  };
  const close = () => {
    combo.setAttribute("aria-expanded", "false");
    combo.removeAttribute("aria-activedescendant");
    list.hidden = true;
  };
  const choose = (i) => {
    setLang(opts[i].dataset.langOpt);
    close();
    combo.focus();
  };

  combo.addEventListener("click", () => (isOpen() ? close() : open()));
  combo.addEventListener("keydown", (e) => {
    const k = e.key;
    if (!isOpen()) {
      if (["ArrowDown", "ArrowUp", "Enter", " ", "Home", "End"].includes(k)) {
        e.preventDefault();
        open();
        if (k === "Home") mark(0);
        if (k === "End") mark(opts.length - 1);
      }
      return;
    }
    if (k === "ArrowDown") mark(active + 1);
    else if (k === "ArrowUp") mark(active - 1);
    else if (k === "Home") mark(0);
    else if (k === "End") mark(opts.length - 1);
    else if (k === "Enter" || k === " ") choose(active);
    else if (k === "Escape") close();
    else if (k === "Tab") {
      choose(active);
      return; // deixa o Tab seguir
    } else return;
    e.preventDefault();
  });
  opts.forEach((o, i) => {
    o.addEventListener("pointerenter", () => mark(i));
    // `mousedown` + preventDefault: o foco fica no combobox
    o.addEventListener("mousedown", (e) => e.preventDefault());
    o.addEventListener("click", () => choose(i));
  });
  document.addEventListener("pointerdown", (e) => {
    if (isOpen() && !box.contains(e.target)) close();
  });
  combo.addEventListener("blur", () => setTimeout(() => !box.contains(document.activeElement) && close(), 0));
  paint();
  addEventListener("reemu-lang", paint);
});

// ─── Fileira de capturas ([data-gal-box]) ───
// Setas andam um cartão; a barra embaixo acompanha a rolagem horizontal
// (Motion `scroll` com `container` e `axis: "x"`).
for (const box of document.querySelectorAll("[data-gal-box]")) {
  const list = box.querySelector("[data-gal]");
  const prev = box.querySelector("[data-gal-prev]");
  const next = box.querySelector("[data-gal-next]");
  const bar = box.querySelector("[data-gal-bar]");
  const step = () => {
    const li = list.querySelector("li");
    return li ? li.getBoundingClientRect().width + parseFloat(getComputedStyle(list).columnGap || "12") : 400;
  };
  const go = (dir) => list.scrollBy({ left: dir * step(), behavior: reduceMotion ? "auto" : "smooth" });
  prev?.addEventListener("click", () => go(-1));
  next?.addEventListener("click", () => go(1));
  const ends = () => {
    if (prev) prev.disabled = list.scrollLeft <= 4;
    if (next) next.disabled = list.scrollLeft + list.clientWidth >= list.scrollWidth - 4;
  };
  list.addEventListener("scroll", ends, { passive: true });
  addEventListener("resize", ends);
  ends();
  if (bar) {
    scroll(
      (p) => {
        const seen = list.clientWidth / list.scrollWidth;
        bar.style.transform = `scaleX(${seen + (1 - seen) * p})`;
      },
      { container: list, axis: "x" },
    );
  }
}

// ─── Ampliador das capturas (#lightbox) ───
// Botões `.shot-btn` (com a imagem dentro) e, no mosaico, o "Ver de perto"
// (`[data-zoom]`) e a própria captura. Imagem que não carregou é ignorada.
const lightbox = document.getElementById("lightbox");
const big = lightbox?.querySelector(".lightbox-img");
const openShot = (img) => {
  if (!big || !img || (img.complete && img.naturalWidth === 0)) return;
  big.src = img.currentSrc || img.src;
  big.alt = img.alt;
  lightbox.show();
};
document.querySelectorAll(".shot-btn").forEach((btn) => btn.addEventListener("click", () => openShot(btn.querySelector("img"))));
document.querySelectorAll("[data-tile]:not([data-no-zoom])").forEach((tile) => {
  const img = tile.querySelector("[data-tile-media] img");
  tile.querySelector("[data-zoom]")?.addEventListener("click", () => openShot(img));
  img?.addEventListener("click", () => openShot(img));
});

// Doação: mostra só as formas com link configurado no HTML (`data-link`,
// `data-pix`). Sem nenhuma, esconde a grade e mostra o aviso.
{
  const grid = document.getElementById("donate-methods");
  let shown = 0;
  grid?.querySelectorAll("[data-link]").forEach((card) => {
    const url = card.dataset.link.trim();
    if (/^https:\/\//.test(url)) {
      card.querySelector("fluent-anchor-button")?.setAttribute("href", url);
      shown++;
    } else {
      card.remove();
    }
  });
  grid?.querySelectorAll("[data-pix]").forEach((card) => {
    const key = card.dataset.pix.trim();
    if (!key) {
      card.remove();
      return;
    }
    shown++;
    card.querySelector(".pix-key").textContent = key;
    // "Copia e cola" (BR Code) do mesmo Pix, o que está no QR code.
    const code = card.dataset.pixCode?.trim();
    const codeBtn = card.querySelector(".pix-code-copy");
    if (code && codeBtn) {
      codeBtn.addEventListener("click", async () => {
        try {
          await navigator.clipboard.writeText(code);
          codeBtn.textContent = t("pixcode.copied");
        } catch {
          codeBtn.textContent = t("pixcode.manual");
        }
        setTimeout(() => (codeBtn.textContent = t("pixcode.copy")), 2500);
      });
    } else {
      codeBtn?.remove();
      card.querySelector("img[src='pix-qr.svg']")?.remove();
    }
    const btn = card.querySelector(".pix-copy");
    btn.addEventListener("click", async () => {
      try {
        await navigator.clipboard.writeText(key);
        btn.textContent = t("pix.copied");
      } catch {
        btn.textContent = t("pix.manual");
      }
      setTimeout(() => (btn.textContent = t("pix.copy")), 2500);
    });
  });
  if (grid && shown === 0) {
    grid.hidden = true;
    document.getElementById("donate-soon").hidden = false;
  }
}

// "Divulgue": compartilhamento nativo quando existe, senão copia o link.
document.querySelectorAll(".share-btn").forEach((btn) => {
  btn.addEventListener("click", async () => {
    const data = {
      title: "ReEmu",
      text: t("share.text"),
      url: "https://kluis6.github.io/reemu/",
    };
    try {
      if (navigator.share) await navigator.share(data);
      else {
        await navigator.clipboard.writeText(data.url);
        btn.textContent = t("share.copied");
      }
    } catch {
      // compartilhamento cancelado — nada a fazer
    }
  });
});

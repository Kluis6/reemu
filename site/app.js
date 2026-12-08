// Lista as Releases publicadas do ReEmu direto da API do GitHub, no
// navegador: publicar uma Release já atualiza a página, sem rebuild.
// A API sem login aceita 60 consultas/hora por IP — a resposta fica em
// cache na sessão por 10 min pra não gastar isso à toa.
//
// Todo texto vindo da API entra como texto (nunca innerHTML).

import { lang, t } from "./i18n.js";

const REPO = "Kluis6/reemu";
const API = `https://api.github.com/repos/${REPO}/releases?per_page=30`;
const RELEASES_PAGE = `https://github.com/${REPO}/releases`;
const CACHE_KEY = "reemu.releases.v1";
const CACHE_MS = 10 * 60 * 1000;

// Instaladores reconhecidos. `.sig` e `latest.json` são do auto-update.
// `key`: rótulo em `dl.<key>` e dica em `dl.<key>Hint` (i18n.js).
const KINDS = [
  { re: /-setup\.exe$/i, os: "windows", key: "exe", main: true },
  { re: /\.msi$/i, os: "windows", key: "msi" },
  { re: /\.AppImage$/i, os: "linux", key: "appimage", main: true },
  { re: /\.deb$/i, os: "linux", key: "deb" },
  { re: /\.rpm$/i, os: "linux", key: "rpm" },
];
const OS_NAME = { windows: "Windows", linux: "Linux" };

function el(tag, attrs = {}, ...children) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === false || v == null) continue;
    if (k === "class") node.className = v;
    else node.setAttribute(k, v === true ? "" : v);
  }
  for (const c of children) {
    if (c == null || c === false) continue;
    node.append(c instanceof Node ? c : document.createTextNode(String(c)));
  }
  return node;
}

function visitorOs() {
  const platform = (navigator.userAgentData?.platform || navigator.platform || "").toLowerCase();
  const agent = navigator.userAgent.toLowerCase();
  // No Android o fallback navigator.platform pode ser "Linux armv8l".
  // ChromeOS também pode se apresentar como Linux nessa propriedade.
  if (/android|cros/.test(platform + " " + agent)) return null;
  const desktop = platform || agent;
  if (desktop.includes("win")) return "windows";
  if (desktop.includes("linux") || desktop.includes("x11")) return "linux";
  return null;
}

const fmtSize = (b) => `${(b / 1_048_576).toLocaleString(lang(), { maximumFractionDigits: 1 })} MB`;
const fmtDate = (iso) =>
  new Date(iso).toLocaleDateString(lang(), { day: "2-digit", month: "long", year: "numeric" });

function installers(release) {
  const out = [];
  for (const a of release.assets || []) {
    const kind = KINDS.find((k) => k.re.test(a.name));
    if (kind)
      out.push({
        ...kind,
        label: t(`dl.${kind.key}`),
        hint: t(`dl.${kind.key}Hint`),
        name: a.name,
        url: a.browser_download_url,
        size: a.size,
      });
  }
  return out;
}

// Markdown mínimo (o que scripts/release-notes.sh gera): `## seção`, `- item`
// e parágrafos. Mesmo recorte do parser do app (lib/releaseNotes.ts).
function renderNotes(md) {
  const box = el("div", { class: "mt-3" });
  let list = null;
  for (const raw of (md || "").split(/\r?\n/)) {
    const line = raw.trim().replace(/\*\*|__|`/g, "");
    if (!line) continue;
    const h = line.match(/^#{1,6}\s+(.*)$/);
    const li = line.match(/^[-*+]\s+(.*)$/);
    if (h) {
      list = null;
      box.append(el("h4", { class: "mt-3.5 mb-1.5 text-[0.95rem] font-bold text-green" }, h[1]));
    } else if (li) {
      if (!list) box.append((list = el("ul", { class: "list-disc pl-5" })));
      list.append(el("li", {}, li[1]));
    } else {
      list = null;
      box.append(el("p", { class: "mt-2 text-muted" }, line));
    }
  }
  return box.childElementCount ? box : null;
}

const DL_BTN = "section-download";
function dlStack(title, sub, compactTitle) {
  return el("span", { class: "flex min-w-0 flex-col items-center gap-0.5 text-center leading-[1.3]" },
    el("span", { class: compactTitle ? "font-semibold download-label-full" : "font-semibold" }, title),
    compactTitle && el("span", { class: "font-semibold download-label-compact" }, compactTitle),
    el("span", { class: "download-detail font-normal opacity-85" }, sub));
}

// Ícone de download ao lado do título e dos detalhes.
const dlIcon = () =>
  el("span", { class: "fi fi-arrow-download shrink-0 text-[1.25rem]", "aria-hidden": "true" });

function downloadButton(f, version, primary, sizeClass) {
  const os = OS_NAME[f.os];
  return el(
    "a",
    { class: `site-button site-button-${primary ? "primary" : "outline"} ${sizeClass}`, href: f.url },
    dlIcon(),
    dlStack(t("dl.for", { os, label: f.label }), `${version} · ${fmtSize(f.size)} · ${f.hint}`,
      sizeClass === DL_BTN ? `${os} · ${f.label}` : null),
  );
}

// Botões de download do topo e da chamada final (`#primary`, `#primary-cta`).
function renderPrimary(latest) {
  for (const id of ["primary", "primary-cta"]) {
    const box = document.getElementById(id);
    if (box) fillPrimary(box, latest);
  }
}

function fillPrimary(box, latest) {
  box.replaceChildren();
  if (!latest) {
    box.append(
      el("div", { class: "site-alert", role: "status" },
        t("dl.none"),
        el("a", { class: "site-link", href: RELEASES_PAGE }, "GitHub Releases"), "."),
    );
    return;
  }
  const files = installers(latest);
  const os = visitorOs();
  // No sistema do visitante: o recomendado em destaque + os outros dele.
  // Fora de Windows/Linux (Mac, celular): o recomendado de cada sistema.
  const order = os
    ? files.filter((f) => f.os === os).sort((a, b) => Number(!!b.main) - Number(!!a.main))
    : files.filter((f) => f.main);
  // `data-compact` (topo): só o recomendado do sistema de quem visita e um
  // link para as outras opções, na seção de download.
  const inHero = "compact" in box.dataset;
  const compact = inHero && !!os && order.length > 0;
  const sizeClass = inHero ? "hero-download" : DL_BTN;
  const buttons = !inHero && order.length > 0
    ? el("div", { class: "download-options" })
    : box;
  (compact ? order.slice(0, 1) : order).forEach((f, i) =>
    buttons.append(downloadButton(f, latest.tag_name, i === 0 && !!os, sizeClass)));
  if (buttons !== box) box.append(buttons);
  if (compact) box.append(el("a", { class: "site-link", href: "#download" }, t("dl.more")));
  if (!os) box.append(el("span", { class: "text-xs text-muted" }, t("dl.otherOs")));
  if (order.length === 0) {
    box.append(
      el("a", { class: `site-button site-button-primary ${sizeClass}`, href: latest.html_url },
        t("dl.viewTag", { tag: latest.tag_name })),
    );
  }
}

function renderDownloads(files) {
  const grid = el("div", { class: "grid grid-cols-[repeat(auto-fit,minmax(min(260px,100%),1fr))] gap-x-6 gap-y-3" });
  for (const os of ["windows", "linux"]) {
    const mine = files.filter((f) => f.os === os);
    if (!mine.length) continue;
    grid.append(
      el("div", { class: "flex flex-col gap-2" },
        el("span", { class: "text-sm font-semibold" }, OS_NAME[os]),
        ...mine.map((f) =>
          el("div", { class: "flex flex-wrap items-center gap-x-2.5 gap-y-1.5" },
            el("a", { class: "site-button site-button-outline site-button-sm", href: f.url }, f.label),
            el("span", { class: "text-xs text-muted" }, `${fmtSize(f.size)} · ${f.hint}`)),
        )),
    );
  }
  return grid;
}

function collapsible(title, content, className) {
  return el("details", { class: "site-collapsible " + className },
    el("summary", {}, title, el("i", { class: "fi fi-chevron-down", "aria-hidden": "true" })),
    content);
}

function renderRelease(r, isLatest) {
  // A mais recente (a primeira) com a borda verde.
  const card = el("article", {
    class: "rounded-card border border-green/45 bg-surface p-6 shadow-card",
    id: r.tag_name,
  });
  card.append(
    el("div", { class: "flex flex-wrap items-center gap-x-3 gap-y-2" },
      el("h3", { class: "text-[1.2rem] font-bold" }, r.name || r.tag_name),
      isLatest && el("span", { class: "site-badge" }, t("dl.latest")),
      r.prerelease && el("span", { class: "site-badge site-badge-warning" }, t("dl.pre")),
      el("span", { class: "text-xs text-muted" }, fmtDate(r.published_at))),
  );

  const notes = renderNotes(r.body);
  if (notes) {
    // As notas ficam num acordeão do Fluent, recolhido, pra o card começar
    // pelos downloads.
    card.append(
      collapsible(t("dl.changes"), notes, "mt-2"),
    );
  }

  const files = installers(r);
  if (files.length) {
    card.append(el("hr", { class: "my-4 border-line" }), renderDownloads(files));
  }
  card.append(
    el("p", { class: "mt-3.5" }, el("a", { class: "site-link", href: r.html_url }, t("dl.viewGithub"))),
  );
  return card;
}

function renderList(releases) {
  const box = document.getElementById("releases");
  box.replaceChildren();
  if (!releases.length) {
    box.append(el("div", { class: "site-alert", role: "status" }, t("dl.noReleases")));
    return;
  }
  const latest = releases.find((r) => !r.prerelease) || releases[0];
  box.append(renderRelease(latest, true));
  const older = releases.filter((r) => r !== latest);
  if (!older.length) return;
  // As anteriores numa lista só, recolhida: uma linha por versão, com os
  // instaladores e o link das notas no GitHub.
  const list = el("div", { class: "divide-y divide-line" }, ...older.map(renderOlder));
  box.append(
    collapsible(`${t("dl.older")} · ${older.length}`, list, "rounded-card border border-line bg-surface px-2"),
  );
}

function renderOlder(r) {
  const files = installers(r);
  return el("div", { class: "flex flex-wrap items-center gap-x-4 gap-y-2 px-2 py-3.5" },
    el("span", { class: "min-w-20 font-bold" }, r.name || r.tag_name),
    el("span", { class: "text-xs text-muted min-w-36 text-muted" }, fmtDate(r.published_at)),
    r.prerelease && el("span", { class: "site-badge site-badge-warning" }, t("dl.pre")),
    el("span", { class: "flex grow flex-wrap gap-2" },
      ...files.map((f) =>
        el("a", { class: "site-button site-button-subtle site-button-sm", href: f.url },
          `${OS_NAME[f.os]} · ${f.label}`))),
    el("a", { class: "site-link", href: r.html_url }, t("dl.viewGithub")),
  );
}

function renderError(message) {
  for (const id of ["primary", "primary-cta"]) {
    document.getElementById(id)?.replaceChildren(
      el("a", { class: `site-button site-button-primary ${id === "primary" ? "hero-download" : DL_BTN}`, href: `${RELEASES_PAGE}/latest` },
        dlIcon(),
        dlStack(t("dl.fallback"), t("dl.fallbackSub"))),
    );
  }
  document.getElementById("releases").replaceChildren(
    el("div", { class: "site-alert site-alert-warning", role: "status" },
      message, " ", el("a", { class: "site-link", href: RELEASES_PAGE }, t("dl.viewAll")), "."),
  );
}

async function loadReleases() {
  try {
    const hit = JSON.parse(sessionStorage.getItem(CACHE_KEY) || "null");
    if (hit && Date.now() - hit.at < CACHE_MS) return hit.data;
  } catch {
    // sem storage (aba privada, bloqueado): só não usa cache
  }
  const res = await fetch(API, { headers: { Accept: "application/vnd.github+json" } });
  if (res.status === 403 || res.status === 429) throw new Error("rate");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  // A API sem login já não devolve drafts; o filtro é só garantia.
  const data = (await res.json()).filter((r) => !r.draft);
  try {
    sessionStorage.setItem(CACHE_KEY, JSON.stringify({ at: Date.now(), data }));
  } catch {
    // idem
  }
  return data;
}

// Guarda o resultado pra remontar no idioma novo sem consultar a API de novo.
let shown = null;
function render() {
  if (!shown) return;
  if (shown.error) {
    renderError(shown.error === "rate" ? t("dl.rate") : t("dl.failed"));
    return;
  }
  renderPrimary(shown.releases.find((r) => !r.prerelease) || shown.releases[0] || null);
  renderList(shown.releases);
}
addEventListener("reemu-lang", render);

loadReleases()
  .then((releases) => {
    shown = { releases };
    render();
  })
  .catch((e) => {
    console.warn("releases:", e);
    shown = { error: e.message === "rate" ? "rate" : "failed" };
    render();
  });

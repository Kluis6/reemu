import {
  Button,
  makeStyles,
  mergeClasses,
  Menu,
  MenuButton,
  MenuItemRadio,
  MenuList,
  MenuPopover,
  MenuTrigger,
  Tab,
  TabList,
  Text,
  tokens,
  Tooltip,
} from "@fluentui/react-components";
import {
  AddRegular,
  ArrowSortRegular,
  DeleteRegular,
  EyeOffRegular,
  FilterRegular,
  MoreHorizontalRegular,
  OpenRegular,
  PlayRegular,
  WarningRegular,
} from "@fluentui/react-icons";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { AddRomsDialog } from "../components/AddRomsDialog";
import { CardGridSkeleton } from "../components/CardGridSkeleton";
import { SearchArt, StarArt } from "../components/EmptyArt";
import { EmptyState } from "../components/EmptyState";
import { NoGamesState } from "../components/NoGamesState";
import { GameCard } from "../components/GameCard";
import { SectionHeader } from "../components/SectionHeader";
import { PlatformTile } from "../components/PlatformTile";
import { Shelf } from "../components/Shelf";
import { ManageLibraryDialog } from "../components/ManageLibraryDialog";
import {
  EXTERNAL_GAMES_QUERY_KEY,
  pcGameDisplayTitle,
  useLibraryPcGames,
} from "../hooks/useExternalGames";
import { libraryPlatform, platformLabel } from "../lib/platform";
import {
  formatCardGroupBadge,
  groupRoms,
  romVariantLabel,
  type GroupedRomEntry,
} from "../lib/romGrouping";
import { errorToast, sysToast } from "../lib/toast";
import { useLibraryScan } from "../lib/useLibraryScan";
import {
  externalGamesLaunch,
  externalGamesSetIgnored,
  listRoms,
  removeRom,
  type ExternalInstalledGameDto,
} from "../lib/tauri";
import { useSearchStore } from "../stores/useSearchStore";
import { useToastStore } from "../stores/useToastStore";
import {
  useBrowseStyles,
  useMotionStyles,
  useShellStyles,
  useTabStyles,
} from "../styles/xbox";
import { useTranslation } from "react-i18next";
import { SearchChip } from "../components/SearchChip";
import { VirtualGrid } from "../components/VirtualGrid";
import { TOOLTIP_POSITION } from "../lib/tooltip";

const useLibStyles = makeStyles({
  // "Adicionar ROM" e os filtros (Plataforma, Limpar filtro, Ordenar): mesmo
  // tom de fundo da sidebar (`rail`, `colorNeutralBackground2`) no fundo E na
  // borda, igual aos botões Voltar/Fullscreen da topbar
  // (`layouts/AppShell.tsx`).
  navBtn: {
    backgroundColor: `${tokens.colorNeutralBackground2} !important`,
    border: `1px solid ${tokens.colorNeutralBackground2} !important`,
    ":hover": {
      backgroundColor: `${tokens.colorNeutralBackground2Hover} !important`,
      border: `1px solid ${tokens.colorNeutralBackground2Hover} !important`,
    },
  },
  bar: {
    display: "flex",
    alignItems: "center",
    justifyContent: "space-between",
    columnGap: "12px",
    flexWrap: "wrap",
    // Respiro entre as tabs (Meus jogos/Favoritos) e a linha de filtros
    // abaixo, igual ao modo Xbox de verdade (tabs bem separadas do filtro).
    marginBottom: "24px",
  },
  barRight: { display: "flex", alignItems: "center", columnGap: "10px" },
  manageBtn: { color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground1})` },
  // A aba (caixa e traço de selecionada) começa na coluna dos filtros e das
  // prateleiras, sem o recuo de −15 px do `useTabStyles` — que alinhava só o
  // texto (pedido do usuário).
  tabsAligned: {
    marginLeft: "0 !important",
    "& .fui-Tab:is(:hover, :focus, :active)": {
      "--reemuWallpaperText": tokens.colorNeutralForeground1,
    },
  },
  // A 1ª prateleira já fica a 27 dos filtros (`toolbar.marginBottom`, como
  // no Xbox) — sem somar o espaço entre prateleiras (`section`, 64).
  firstShelf: { marginTop: 0 },
  // Abas como no app Xbox (prints da biblioteca a 1366×768):
  // - texto 14 semibold, branco também nas inativas; ~40 entre os rótulos;
  // - caixa da aba de 42 de altura com ~13 de cada lado do texto;
  // - indicador branco arredondado de 4, encostado no fundo da caixa, com o
  //   texto + ~10 de cada lado, 11 abaixo das letras;
  // - foco: fundo cinza na caixa (#3E434B no Xbox) e anel branco de 2 a 5
  //   de distância.
  // O indicador é o `::after` do `Tab` do Fluent (`useActiveIndicatorStyles`:
  // recuo `spacingHorizontalM` e altura `strokeWidthThicker` no medium).
  // `MenuItemRadio` do Fluent renderiza [checkmark, content] nessa ordem de
  // DOM (sem prop pra inverter) — reordena visualmente via flex `order`: o
  // `content` (`flexGrow: 1` já de fábrica) ocupa a esquerda e empurra o
  // checkmark pro fim da linha. Usado nos dois dropdowns (Plataforma/Ordenar).
  // com `autoSize` o popover ganha altura máxima; a lista rola dentro dele
  menuPopover: {
    overflowY: "auto",
  },
  radioMenuList: {
    "& .fui-MenuItemRadio__content": {
      order: 1,
      textAlign: "left",
    },
    "& .fui-MenuItemRadio__checkmark": {
      order: 2,
    },
  },
});

type LibTab = "mine" | "fav";
type LibSort = "name" | "added" | "played";

// chave de tradução de cada ordenação
const SORT_LABEL = {
  name: "library.sort.name",
  added: "library.sort.added",
  played: "library.sort.played",
} as const satisfies Record<LibSort, string>;

/**
 * "Meus jogos" — a biblioteca no estilo modo Xbox: abas (todos / favoritos /
 * recém adicionados), filtro de plataforma, grade agrupada por plataforma. A
 * tela inicial (`/`) com hero e faixas curadas fica em `screens/Home`.
 */
export function Library() {
  const { t, i18n } = useTranslation();
  const s = useBrowseStyles();
  const tb = useTabStyles();
  const m = useMotionStyles();
  const l = useLibStyles();
  const shell = useShellStyles();
  const qc = useQueryClient();
  const navigate = useNavigate();
  const push = useToastStore((s) => s.push);
  const query = useSearchStore((s) => s.query)
    .trim()
    .toLowerCase();

  const [tab, setTab] = useState<LibTab>("mine");
  const [sort, setSort] = useState<LibSort>("name");
  const [platform, setPlatform] = useState("all");
  const [addOpen, setAddOpen] = useState(false);
  const [manageOpen, setManageOpen] = useState(false);

  const roms = useQuery({ queryKey: ["roms"], queryFn: listRoms, retry: false });
  const { pcGames } = useLibraryPcGames();

  // Ao abrir a página, o foco vai pro 1º card da 1ª prateleira (controle e
  // teclado já começam nele). Só uma vez por visita - trocar de aba, filtrar
  // ou um refetch não roubam o foco de onde o usuário estiver.
  const rootRef = useRef<HTMLDivElement>(null);
  const focusedOnLoad = useRef(false);
  useEffect(() => {
    if (focusedOnLoad.current || (!roms.data?.length && !pcGames.length)) return;
    const first = rootRef.current
      ?.querySelector("[data-art]")
      ?.closest<HTMLElement>("[tabindex]");
    if (first) {
      first.focus({ preventScroll: true });
      focusedOnLoad.current = true;
    }
  }, [roms.data, pcGames.length]);

  // adicionar uma pasta (o "Atualizar biblioteca" fica em Gerenciar
  // biblioteca, ver `ManageLibraryFields`)
  const scan = useLibraryScan();

  const startScan = (dir: string) => {
    setAddOpen(false);
    scan.mutate(dir);
  };

  const del = useMutation({
    mutationFn: async (ids: string[]) => {
      await Promise.all(ids.map((id) => removeRom(id)));
    },
    onSuccess: () => {
      qc.invalidateQueries({ queryKey: ["roms"] });
      push(sysToast(t("library.removed"), "Success"));
    },
    onError: (e) => push(errorToast(e, "removeGame")),
  });

  const uiLang = i18n.resolvedLanguage ?? i18n.language;
  const all = useMemo(
    () => groupRoms(roms.data ?? [], uiLang),
    [roms.data, uiLang],
  );

  const platformCounts = useMemo(() => {
    const counts = new Map<string, number>();
    for (const rom of all) counts.set(rom.systemId, (counts.get(rom.systemId) ?? 0) + 1);
    return [...counts].sort(([a], [b]) => platformLabel(a).localeCompare(platformLabel(b)));
  }, [all]);

  const platforms = useMemo(() => {
    const set = new Set(all.map(libraryPlatform));
    if (pcGames.length > 0) set.add("pc");
    return [...set].sort((a, b) =>
      platformLabel(a).localeCompare(platformLabel(b)),
    );
  }, [all, pcGames.length]);

  const filteredPcGames = useMemo(() => {
    if (tab !== "mine" || (platform !== "all" && platform !== "pc")) return [];
    let list = pcGames;
    if (query) {
      list = list.filter(
        (g) =>
          pcGameDisplayTitle(g).toLowerCase().includes(query) ||
          g.title.toLowerCase().includes(query) ||
          g.store.toLowerCase().includes(query),
      );
    }
    return [...list].sort((a, b) =>
      pcGameDisplayTitle(a).localeCompare(pcGameDisplayTitle(b)),
    );
  }, [pcGames, tab, platform, query]);

  // aplica busca + filtro de plataforma
  const filtered = useMemo(() => {
    let list = all;
    if (platform !== "all") list = list.filter((r) => libraryPlatform(r) === platform);
    if (query) {
      list = list.filter(
        (r) =>
          r.title.toLowerCase().includes(query) ||
          r.variants.some((v) => v.title.toLowerCase().includes(query)),
      );
    }
    return list;
  }, [all, platform, query]);

  const view = useMemo(() => {
    const base = tab === "fav" ? filtered.filter((r) => r.isFavorite) : filtered;
    const cmp: Record<LibSort, (a: GroupedRomEntry, b: GroupedRomEntry) => number> = {
      name: (a, b) => a.title.localeCompare(b.title),
      added: (a, b) => b.addedAt - a.addedAt,
      played: (a, b) =>
        (b.lastPlayedAt ?? 0) - (a.lastPlayedAt ?? 0) ||
        a.title.localeCompare(b.title),
    };
    return [...base].sort(cmp[sort]);
  }, [filtered, tab, sort]);

  const byPlatform = useMemo(() => {
    const groups = new Map<string, GroupedRomEntry[]>();
    for (const r of view) {
      const platform = libraryPlatform(r);
      const list = groups.get(platform) ?? [];
      list.push(r);
      groups.set(platform, list);
    }
    return [...groups.entries()].sort(([a], [b]) =>
      platformLabel(a).localeCompare(platformLabel(b)),
    );
  }, [view]);

  const cardMenu = (r: GroupedRomEntry) => [
    ...(r.variants.length > 1
      ? r.variants.map((v) => ({
          label: t("library.openVersion", {
            version: romVariantLabel(v, r.variants, t),
          }),
          icon: <OpenRegular />,
          onClick: () => navigate(`/rom/${v.id}`),
        }))
      : [
          {
            label: t("library.open"),
            icon: <OpenRegular />,
            onClick: () => navigate(`/rom/${r.id}`),
          },
        ]),
    {
      label: t("library.remove"),
      icon: <DeleteRegular />,
      onClick: () => del.mutate(r.variants.map((v) => v.id)),
    },
  ];

  const card = (r: GroupedRomEntry) => (
    <GameCard
      key={r.id}
      title={r.title}
      badge={platformLabel(libraryPlatform(r))}
      regionSummary={formatCardGroupBadge(r, t)}
      boxart={r.boxart}
      favorite={r.isFavorite}
      onClick={() => navigate(`/rom/${r.id}`)}
      menu={cardMenu(r)}
    />
  );

  const grid = (list: readonly GroupedRomEntry[]) => (
    <VirtualGrid className={mergeClasses(s.grid, m.fadeIn)} items={list} render={card} />
  );

  const launchPcGame = async (g: ExternalInstalledGameDto) => {
    try {
      await externalGamesLaunch(g.key);
      push(sysToast(t("pcGames.launchingToast", { title: pcGameDisplayTitle(g) })));
    } catch (e) {
      push(errorToast(e, "saveChanges"));
    }
  };

  const ignorePcGame = async (g: ExternalInstalledGameDto) => {
    try {
      const next = await externalGamesSetIgnored(g.key, true);
      qc.setQueryData(EXTERNAL_GAMES_QUERY_KEY, next);
    } catch (e) {
      push(errorToast(e, "saveChanges"));
    }
  };

  const pcCard = (g: ExternalInstalledGameDto) => {
    const title = pcGameDisplayTitle(g);
    return (
      <GameCard
        key={g.key}
        title={title}
        badge={platformLabel("pc")}
        regionSummary={t(`pcGames.store.${g.store}`)}
        boxart={g.cover}
        onClick={() => navigate(`/pc-game/${encodeURIComponent(g.key)}`)}
        menu={[
          {
            label: t("library.open"),
            icon: <OpenRegular />,
            onClick: () => navigate(`/pc-game/${encodeURIComponent(g.key)}`),
          },
          ...(g.launchable && !g.running
            ? [
                {
                  label: t("pcGames.launchAction"),
                  icon: <PlayRegular />,
                  onClick: () => void launchPcGame(g),
                },
              ]
            : []),
          {
            label: t("pcGames.ignoreAction"),
            icon: <EyeOffRegular />,
            onClick: () => void ignorePcGame(g),
          },
        ]}
      />
    );
  };

  const body = () => {
    if (roms.isLoading) return <CardGridSkeleton />;
    if (roms.isError)
      return (
        <EmptyState icon={<WarningRegular />} title={t("library.unavailable")}>
          {t("library.unavailableHint")}
        </EmptyState>
      );
    if (all.length === 0 && pcGames.length === 0)
      return (
        // a mesma tela da Início sem jogos (pedido do usuário), descontando o
        // cabeçalho da página (título + abas, 108 px medidos) pra não rolar
        <div style={{ ["--reemuEmptyOffset" as string]: "112px" }}>
          <NoGamesState onAdd={() => setAddOpen(true)} />
        </div>
      );
    if (view.length === 0 && filteredPcGames.length === 0) {
      if (tab === "fav")
        return (
          <EmptyState art={<StarArt />} title={t("library.noFavorites")}>
            {t("library.noFavoritesHint")}
          </EmptyState>
        );
      return (
        <EmptyState art={<SearchArt />} title={t("library.nothing")}>
          {t("library.nothingHint")}
        </EmptyState>
      );
    }
    // favoritos: grade única
    if (tab !== "mine") return grid(view);

    type ShelfEntry =
      | { kind: "rom"; sys: string; items: GroupedRomEntry[] }
      | { kind: "pc"; sys: "pc"; items: ExternalInstalledGameDto[] };

    const shelves: ShelfEntry[] = byPlatform.map(([sys, plist]) => ({
      kind: "rom",
      sys,
      items: plist,
    }));
    if (filteredPcGames.length > 0) {
      shelves.push({ kind: "pc", sys: "pc", items: filteredPcGames });
      shelves.sort((a, b) =>
        platformLabel(a.sys).localeCompare(platformLabel(b.sys)),
      );
    }

    return shelves.map((shelf, i) => {
      const goAll = () => navigate(`/library/${shelf.sys}`);
      if (shelf.kind === "pc") {
        const capped = shelf.items.slice(0, 40);
        const sample = shelf.items.slice(-8).map((g) => ({
          id: g.key,
          title: pcGameDisplayTitle(g),
          boxart: g.cover,
        }));
        return (
          <section
            className={mergeClasses(s.section, i === 0 && l.firstShelf, m.riseIn)}
            style={{ animationDelay: `${Math.min(i, 6) * 32}ms` }}
            key="pc"
          >
            <SectionHeader
              title={platformLabel("pc")}
              onSeeAll={goAll}
              right={
                <span className={s.shelfCount}>
                  {t("library.games", { count: shelf.items.length })}
                </span>
              }
            />
            <Shelf
              more={
                <PlatformTile
                  key="more"
                  ariaLabel={t("library.seeAll", {
                    count: shelf.items.length,
                    platform: platformLabel("pc"),
                  })}
                  sample={sample}
                  onClick={goAll}
                />
              }
            >
              {capped.map(pcCard)}
            </Shelf>
          </section>
        );
      }

      const plist = shelf.items;
      const capped = plist.slice(0, 40);
      return (
        <section
          className={mergeClasses(s.section, i === 0 && l.firstShelf, m.riseIn)}
          style={{ animationDelay: `${Math.min(i, 6) * 32}ms` }}
          key={shelf.sys}
        >
          <SectionHeader
            title={platformLabel(shelf.sys)}
            onSeeAll={goAll}
            right={
              <span className={s.shelfCount}>
                {t("library.games", { count: plist.length })}
              </span>
            }
          />
          <Shelf
            more={
              <PlatformTile
                key="more"
                ariaLabel={t("library.seeAll", { count: plist.length, platform: platformLabel(shelf.sys) })}
                sample={plist.slice(-8)}
                onClick={goAll}
              />
            }
          >
            {capped.map(card)}
          </Shelf>
        </section>
      );
    });
  };

  return (
    <div ref={rootRef}>
      <div className={l.bar}>
        <TabList
          className={mergeClasses(tb.tabs, l.tabsAligned, "reemu-on-wallpaper")}
          selectedValue={tab}
          onTabSelect={(_, d) => setTab(d.value as LibTab)}
        >
          <Tab value="mine">{t("library.tabMine")}</Tab>
          <Tab value="fav">{t("library.tabFav")}</Tab>
        </TabList>

        <div className={mergeClasses(l.barRight, "reemu-on-wallpaper")}>
          <Text className={s.shelfCount}>
            {t("library.games", { count: all.length + pcGames.length })}
          </Text>
          <Tooltip positioning={TOOLTIP_POSITION} content={t("library.addRom")} relationship="label">
            <Button
              appearance="secondary"
              className={mergeClasses(l.navBtn, shell.navIconBtn, shell.navIconLg)}
              icon={<AddRegular />}
              aria-label={t("library.addRom")}
              onClick={() => setAddOpen(true)}
            />
          </Tooltip>
          <Tooltip positioning={TOOLTIP_POSITION} content={t("library.manage")} relationship="label">
            <Button
              appearance="subtle"
              className={mergeClasses(shell.navIconBtn, shell.navIconLg, l.manageBtn)}
              icon={<MoreHorizontalRegular />}
              aria-label={t("library.manage")}
              onClick={() => setManageOpen(true)}
            />
          </Tooltip>
        </div>
      </div>

      <div className={s.toolbar}>
        <Menu
          // a lista cabe na altura livre da janela e rola por dentro: com
          // muitas plataformas ela passava do fundo da janela, a página
          // ganhava barra de rolagem e as prateleiras mudavam de tamanho
          positioning={{ autoSize: "height" }}
          checkedValues={{ plat: [platform] }}
          onCheckedValueChange={(_, d) => setPlatform(d.checkedItems[0] ?? "all")}
        >
          <MenuTrigger disableButtonEnhancement>
            <MenuButton appearance="secondary" className={l.navBtn}>
              {platform === "all" ? t("common.platform") : platformLabel(platform)}
            </MenuButton>
          </MenuTrigger>
          <MenuPopover className={l.menuPopover}>
            <MenuList className={l.radioMenuList}>
              <MenuItemRadio name="plat" value="all">
                {t("library.allPlatforms")}
              </MenuItemRadio>
              {platforms.map((p) => (
                <MenuItemRadio key={p} name="plat" value={p}>
                  {platformLabel(p)}
                </MenuItemRadio>
              ))}
            </MenuList>
          </MenuPopover>
        </Menu>

        {/* Só com filtro ativo, com texto: desabilitado e só com ícone ele
            virava um quadrado cinza sem significado. */}
        {platform !== "all" && (
          <Button
            appearance="secondary"
            className={l.navBtn}
            icon={<FilterRegular />}
            onClick={() => setPlatform("all")}
          >
            {t("library.clearFilter")}
          </Button>
        )}

        <SearchChip />

        <Menu
          positioning={{ autoSize: "height" }}
          checkedValues={{ sort: [sort] }}
          onCheckedValueChange={(_, d) =>
            setSort((d.checkedItems[0] as LibSort) ?? "name")
          }
        >
          <MenuTrigger disableButtonEnhancement>
            <MenuButton appearance="secondary" className={l.navBtn} icon={<ArrowSortRegular />}>
              {t(SORT_LABEL[sort])}
            </MenuButton>
          </MenuTrigger>
          <MenuPopover className={l.menuPopover}>
            <MenuList className={l.radioMenuList}>
              {(Object.keys(SORT_LABEL) as LibSort[]).map((k) => (
                <MenuItemRadio key={k} name="sort" value={k}>
                  {t(SORT_LABEL[k])}
                </MenuItemRadio>
              ))}
            </MenuList>
          </MenuPopover>
        </Menu>
      </div>

      {body()}

      <AddRomsDialog open={addOpen} onOpenChange={setAddOpen} onScan={startScan} />
      <ManageLibraryDialog
        open={manageOpen}
        onOpenChange={setManageOpen}
        platforms={platformCounts}
      />
    </div>
  );
}

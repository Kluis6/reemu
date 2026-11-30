import { Button, mergeClasses } from "@fluentui/react-components";
import { AddRegular, GridRegular, LibraryRegular, OpenRegular } from "@fluentui/react-icons";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useMemo, useRef, useState, type ReactNode } from "react";
import { useNavigate } from "react-router-dom";
import { AddRomsDialog } from "../components/AddRomsDialog";
import { NoGamesState } from "../components/NoGamesState";
import { LoadingState } from "../components/EmptyState";
import { GameCard } from "../components/GameCard";
import { HeroCarousel } from "../components/HeroCarousel";
import { HomeHighlights } from "../components/HomeHighlights";
import { SectionHeader } from "../components/SectionHeader";
import { libraryPlatform, platformLabel } from "../lib/platform";
import {
  formatCardGroupBadge,
  groupRoms,
  type GroupedRomEntry,
} from "../lib/romGrouping";
import { Shelf } from "../components/Shelf";
import { useAlvanistaHome } from "../hooks/useAlvanistaHome";
import { ALVANISTA_CACHED_KEY } from "../hooks/useEffectiveProfile";
import {
  alvanistaCachedStatus,
  alvanistaOpenHomeItem,
  listRoms,
  scanLibrary,
  type ScanProgress,
} from "../lib/tauri";
import { archivesHint } from "../lib/useLibraryScan";
import { useToastStore } from "../stores/useToastStore";
import { useBrowseStyles, useMotionStyles } from "../styles/xbox";
import { errorPatch } from "../lib/toast";
import { useTranslation } from "react-i18next";
import { useAutoMetadataScan } from "../lib/useAutoMetadataScan";

/** Uma faixa curada da Início (cabeçalho + prateleira). */
function Row({
  title,
  subtitle,
  items,
  onMore,
  render,
  index = 0,
  variant = "added",
}: {
  title: string;
  subtitle?: string;
  items: readonly GroupedRomEntry[];
  onMore?: () => void;
  render: (r: GroupedRomEntry) => ReactNode;
  index?: number;
  variant?: "added" | "played";
}) {
  const s = useBrowseStyles();
  const m = useMotionStyles();
  if (items.length === 0) return null;
  return (
    <section
      className={mergeClasses(s.section, s.featured, variant === "played" && s.featuredPlayed, m.riseIn)}
      style={{ animationDelay: `${40 + index * 40}ms` }}
    >
      <SectionHeader title={title} subtitle={subtitle} onSeeAll={onMore} onCard />
      <Shelf>{items.map(render)}</Shelf>
    </section>
  );
}

/**
 * Tela inicial no estilo "modo Xbox": um hero + faixas curadas (Continuar
 * jogando, Adicionados recentemente…). A biblioteca completa ("Meus jogos")
 * fica em `/library`. Novas seções entram aqui.
 */
export function Home() {
  const { t, i18n } = useTranslation();
  const s = useBrowseStyles();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const push = useToastStore((st) => st.push);
  const updateToast = useToastStore((st) => st.update);
  const roms = useQuery({
    queryKey: ["roms"],
    queryFn: listRoms,
    retry: false,
  });
  const uiLang = i18n.resolvedLanguage ?? i18n.language;
  const alvaCached = useQuery({
    queryKey: ALVANISTA_CACHED_KEY,
    queryFn: alvanistaCachedStatus,
    retry: false,
    staleTime: 0,
  });
  const alvaHome = useAlvanistaHome(uiLang);
  const all = useMemo(
    () => groupRoms(roms.data ?? [], uiLang),
    [roms.data, uiLang],
  );

  const [addOpen, setAddOpen] = useState(false);
  const scanId = useRef<string | null>(null);
  const autoMetadata = useAutoMetadataScan();
  // Mesmo fluxo de scan da Library (modal → toast de progresso) — só
  // acionado daqui, pra não precisar navegar até "Meus jogos" primeiro.
  const scan = useMutation({
    mutationFn: (path: string) =>
      scanLibrary(path, (p: ScanProgress) => {
        if (!scanId.current) return;
        updateToast(scanId.current, {
          message: t("scan.progress", { current: p.current, total: p.total ? `/${p.total}` : "" }),
          progress: p.total ? p.current / p.total : null,
        });
      }),
    onMutate: () => {
      const id = crypto.randomUUID();
      scanId.current = id;
      push({
        id,
        message: t("scan.start"),
        variant: "Info",
        durationMs: 0,
        source: "System",
        progress: null,
      });
    },
    onSuccess: (r) => {
      if (scanId.current) {
        updateToast(scanId.current, {
          message: t("scan.result", { added: r.added, known: r.skippedKnown, skipped: r.skippedUnrecognized }),
          variant: r.errors > 0 ? "Warning" : "Success",
          durationMs: 5000,
          progress: undefined,
        });
      }
      const hint = archivesHint(t, r);
      if (hint) push(hint);
      qc.invalidateQueries({ queryKey: ["roms"] });
      qc.invalidateQueries({ queryKey: ["romSources"] });
      autoMetadata(r.added);
    },
    onError: (e) => {
      if (scanId.current) {
        updateToast(scanId.current, errorPatch(e, "scanFolder"));
      }
    },
    onSettled: () => {
      scanId.current = null;
    },
  });
  const startScan = (dir: string) => {
    setAddOpen(false);
    scan.mutate(dir);
  };

  // Corta num teto generoso; a prateleira mostra só o que enche a linha (varia
  // com o tamanho da tela).
  const recent = useMemo(
    () =>
      all
        .filter((r) => r.lastPlayedAt != null)
        .sort((a, b) => (b.lastPlayedAt ?? 0) - (a.lastPlayedAt ?? 0))
        .slice(0, 30),
    [all],
  );
  const added = useMemo(
    () => [...all].sort((a, b) => b.addedAt - a.addedAt).slice(0, 30),
    [all],
  );
  // Destaques do carrossel: jogados recentemente primeiro, depois os que têm
  // capa, sem repetir; teto de 6.
  const featured = useMemo(() => {
    const seen = new Set<string>();
    const out: GroupedRomEntry[] = [];
    for (const r of [
      ...recent,
      ...all.filter((r) => r.boxart),
      ...all,
    ]) {
      if (seen.has(r.id)) continue;
      seen.add(r.id);
      out.push(r);
      if (out.length >= 6) break;
    }
    return out;
  }, [recent, all]);

  const card = (r: GroupedRomEntry) => (
    <GameCard
      key={r.id}
      title={r.title}
      badge={platformLabel(libraryPlatform(r))}
      regionSummary={formatCardGroupBadge(r, t)}
      boxart={r.boxart}
      onClick={() => navigate(`/rom/${r.id}`)}
      menu={[
        {
          label: t("library.open"),
          icon: <OpenRegular />,
          onClick: () => navigate(`/rom/${r.id}`),
        },
        {
          label: t("home.seeLibrary"),
          icon: <LibraryRegular />,
          onClick: () => navigate("/library"),
        },
      ]}
    />
  );

  if (roms.isLoading) return <LoadingState />;

  if (!roms.isError && all.length === 0) {
    return (
      <>
        <NoGamesState onAdd={() => setAddOpen(true)} />
        <HomeHighlights />
        <AddRomsDialog open={addOpen} onOpenChange={setAddOpen} onScan={startScan} />
      </>
    );
  }

  return (
    <div>
      <HeroCarousel
        items={featured}
        onOpen={(id) => navigate(`/rom/${id}`)}
        alvanista={
          alvaHome.data
            ? {
                enabled: alvaHome.data.enabled,
                status: !alvaCached.isPending && !alvaCached.isError ? alvaCached.data : null,
                news: alvaHome.data.items,
                onConnectClick: () => navigate("/settings/perfil"),
                onProfileClick: () => navigate("/perfil"),
                onOpenNews: (id) => {
                  void alvanistaOpenHomeItem(id).catch(() => {});
                },
              }
            : undefined
        }
      />

      <div className={s.toolbar} style={{ marginTop: 12 }}>
        <Button
          appearance="secondary"
          className={s.pillBtn}
          icon={<GridRegular />}
          onClick={() => navigate("/library")}
        >
          {t("home.allGames", { count: all.length })}
        </Button>
        <Button
          appearance="secondary"
          className={s.pillBtn}
          icon={<AddRegular />}
          onClick={() => setAddOpen(true)}
        >
          {t("home.addRoms")}
        </Button>
      </div>

      <Row
        title={t("home.recent")}
        subtitle={t("home.recentSub")}
        items={added}
        onMore={() => navigate("/library")}
        render={card}
        index={0}
      />
      <HomeHighlights />
      <Row
        title={t("home.continue")}
        subtitle={t("home.continueSub")}
        items={recent}
        onMore={() => navigate("/library")}
        render={card}
        index={1}
        variant="played"
      />

      <AddRomsDialog open={addOpen} onOpenChange={setAddOpen} onScan={startScan} />
    </div>
  );
}

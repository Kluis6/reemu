import {
  DeleteRegular,
  EyeOffRegular,
  OpenRegular,
  PlayRegular,
} from "@fluentui/react-icons";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Button, makeStyles, mergeClasses, tokens } from "@fluentui/react-components";
import { useMemo, useRef } from "react";
import { useNavigate, useParams } from "react-router-dom";
import { CardGridSkeleton } from "../components/CardGridSkeleton";
import { SearchArt } from "../components/EmptyArt";
import { EmptyState } from "../components/EmptyState";
import { GameCard } from "../components/GameCard";
import { SearchChip } from "../components/SearchChip";
import { SectionHeader } from "../components/SectionHeader";
import { VirtualGrid, type VirtualGridHandle } from "../components/VirtualGrid";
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
import { letterIndex } from "../lib/virtualGrid";
import { errorToast, sysToast } from "../lib/toast";
import {
  externalGamesLaunch,
  externalGamesSetIgnored,
  listRoms,
  removeRom,
  type ExternalInstalledGameDto,
} from "../lib/tauri";
import { useSearchStore } from "../stores/useSearchStore";
import { useToastStore } from "../stores/useToastStore";
import { useBrowseStyles } from "../styles/xbox";
import { useTranslation } from "react-i18next";

// Abaixo disso a lista cabe em poucas telas e pular por letra não ajuda.
const LETTERS_MIN_ITEMS = 30;

const useStyles = makeStyles({
  tools: {
    display: "flex",
    flexWrap: "wrap",
    alignItems: "center",
    gap: tokens.spacingHorizontalXS,
    marginBottom: tokens.spacingVerticalL,
  },
  letter: {
    minWidth: "36px",
    maxWidth: "36px",
    paddingLeft: 0,
    paddingRight: 0,
    color: `var(--reemuWallpaperText, ${tokens.colorNeutralForeground1})`,
  },
});

/**
 * `/library/:platform` — grade completa de uma plataforma só. A tela
 * "Meus jogos" mostra só uma prévia de cada plataforma e manda pra cá.
 */
export function PlatformLibrary() {
  const { t, i18n } = useTranslation();
  const s = useBrowseStyles();
  const l = useStyles();
  const grid = useRef<VirtualGridHandle>(null);
  const qc = useQueryClient();
  const navigate = useNavigate();
  const push = useToastStore((t) => t.push);
  const { platform = "" } = useParams();
  const query = useSearchStore((q) => q.query).trim().toLowerCase();

  const isPc = platform === "pc";
  const roms = useQuery({
    queryKey: ["roms"],
    queryFn: listRoms,
    retry: false,
    enabled: !isPc,
  });
  const pcQuery = useLibraryPcGames();
  const uiLang = i18n.resolvedLanguage ?? i18n.language;

  const list = useMemo(() => {
    if (isPc) return [];
    let items = groupRoms(
      (roms.data ?? []).filter((r) => libraryPlatform(r) === platform),
      uiLang,
    );
    if (query) {
      items = items.filter(
        (r) =>
          r.title.toLowerCase().includes(query) ||
          r.variants.some((v) => v.title.toLowerCase().includes(query)),
      );
    }
    return items.sort((a, b) => a.title.localeCompare(b.title));
  }, [isPc, roms.data, platform, query, uiLang]);

  const pcList = useMemo(() => {
    if (!isPc) return [];
    let items = pcQuery.pcGames;
    if (query) {
      items = items.filter(
        (g) =>
          pcGameDisplayTitle(g).toLowerCase().includes(query) ||
          g.title.toLowerCase().includes(query) ||
          g.store.toLowerCase().includes(query),
      );
    }
    return [...items].sort((a, b) =>
      pcGameDisplayTitle(a).localeCompare(pcGameDisplayTitle(b)),
    );
  }, [isPc, pcQuery.pcGames, query]);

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

  const letters = useMemo(() => {
    const titles = isPc
      ? pcList.map((g) => pcGameDisplayTitle(g))
      : list.map((r) => r.title);
    return titles.length >= LETTERS_MIN_ITEMS ? letterIndex(titles) : [];
  }, [isPc, pcList, list]);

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

  const card = (r: GroupedRomEntry) => (
    <GameCard
      key={r.id}
      title={r.title}
      badge={platformLabel(libraryPlatform(r))}
      regionSummary={formatCardGroupBadge(r, t)}
      boxart={r.boxart}
      favorite={r.isFavorite}
      onClick={() => navigate(`/rom/${r.id}`)}
      menu={[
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
      ]}
    />
  );

  return (
    <div>
      <SectionHeader
        title={platformLabel(platform)}
        right={
          <span className={s.shelfCount}>
            {t("library.games", { count: isPc ? pcList.length : list.length })}
          </span>
        }
      />

      <div className={mergeClasses(l.tools, "reemu-on-wallpaper")}>
        <SearchChip />
        {letters.length > 1 &&
          letters.map(({ letter, index }) => (
            <Button
              key={letter}
              className={l.letter}
              appearance="subtle"
              aria-label={t("library.jumpToLetter", { letter })}
              onClick={() => grid.current?.focusIndex(index)}
            >
              {letter}
            </Button>
          ))}
      </div>

      {(isPc ? pcQuery.isLoading : roms.isLoading) ? (
        <CardGridSkeleton />
      ) : (isPc ? pcList.length === 0 : list.length === 0) ? (
        <EmptyState art={<SearchArt />} title={t("home.emptyPlatform")}>
          {t("home.emptyPlatformHint")}
        </EmptyState>
      ) : isPc ? (
        <VirtualGrid className={s.grid} items={pcList} render={pcCard} handle={grid} />
      ) : (
        <VirtualGrid className={s.grid} items={list} render={card} handle={grid} />
      )}
    </div>
  );
}

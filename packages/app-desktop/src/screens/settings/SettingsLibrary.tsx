import {
  Button,
  makeStyles,
  mergeClasses,
  tokens,
} from "@fluentui/react-components";
import { useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { LoadingState } from "../../components/EmptyState";
import { useSettingsCatalogStyles } from "../../styles/settingsList";
import {
  ManageLibraryFields,
  ManageLibraryHeader,
  type ManageTab,
} from "../../components/ManageLibraryFields";
import { platformLabel } from "../../lib/platform";
import { listRoms } from "../../lib/tauri";
import { useManageLibrary } from "../../lib/useManageLibrary";
import { useTranslation } from "react-i18next";

const useStyles = makeStyles({
  // Cabeçalho com as abas fixo e só a lista rolando, como em Núcleos
  // (pedido do usuário, 2026-12-14; `useSettingsCatalogStyles`).
  list: { rowGap: tokens.spacingVerticalM },
  // Sem a margem do cabeçalho do modal: o `gap` da página (12 px) já separa
  // as abas da lista, como em Núcleos e BIOS (pedido do dono do projeto,
  // 2026-12-20; antes eram 24 px).
  header: { marginBottom: 0 },
});

/**
 * Aba "Gerenciar biblioteca" em Configurações — mesma funcionalidade do
 * modal acionado pela Biblioteca (`ManageLibraryDialog`), só que como página
 * cheia em vez de modal, em duas abas (plataformas; pastas). Reusa
 * `useManageLibrary`/`ManageLibraryFields`.
 */
export function SettingsLibrary() {
  const { t } = useTranslation();
  const s = useStyles();
  const shell = useSettingsCatalogStyles();
  const [tab, setTab] = useState<ManageTab>("platforms");
  const roms = useQuery({
    queryKey: ["roms"],
    queryFn: listRoms,
    retry: false,
  });
  const platforms = useMemo(() => {
    const m = new Map<string, number>();
    for (const r of roms.data ?? [])
      m.set(r.systemId, (m.get(r.systemId) ?? 0) + 1);
    return [...m.entries()].sort(([a], [b]) =>
      platformLabel(a).localeCompare(platformLabel(b)),
    );
  }, [roms.data]);

  const state = useManageLibrary(true);

  if (roms.isLoading) return <LoadingState label={t("library.loading")} />;

  return (
    <div className={shell.root}>
      <div className={shell.header}>
        <ManageLibraryHeader
          className={s.header}
          state={state}
          tab={tab}
          onTab={setTab}
          hasGames={platforms.length > 0}
          // Salvar ao lado de "Atualizar biblioteca", no cabeçalho fixo
          // (pedido do usuário, 2026-12-14).
          actions={
            tab === "platforms" && (
              <Button
                appearance="primary"
                disabled={
                  state.save.isPending ||
                  Object.keys(state.pending).length === 0
                }
                onClick={() => state.save.mutate()}
              >
                {t("common.save")}
              </Button>
            )
          }
        />
      </div>
      <div className={mergeClasses(shell.list, s.list)}>
        <ManageLibraryFields state={state} platforms={platforms} part={tab} />
      </div>
    </div>
  );
}

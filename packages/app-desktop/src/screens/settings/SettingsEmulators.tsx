import { DeveloperBoardRegular, PuzzlePieceRegular, TvRegular } from "@fluentui/react-icons";
import { useTranslation } from "react-i18next";
import { SettingsHubCards } from "./SettingsHome";

/**
 * Configurações › Emuladores: entrada com os cards de Núcleos e BIOS (pedido
 * do usuário, 2026-12-14), como Aparência e Sistema. Decorações (shaders e
 * molduras) veio de Aparência em 2026-12-20 (pedido do dono do projeto).
 */
export function SettingsEmulators() {
  const { t } = useTranslation();
  return (
    <SettingsHubCards
      label={t("settings.tabs.emulators")}
      items={[
        {
          to: "nucleos",
          icon: <PuzzlePieceRegular />,
          title: t("settings.tabs.cores"),
          description: t("settings.desc.cores"),
        },
        {
          to: "bios",
          icon: <DeveloperBoardRegular />,
          title: t("settings.tabs.bios"),
          description: t("settings.desc.bios"),
        },
        {
          to: "decoracoes",
          icon: <TvRegular />,
          title: t("settings.tabs.video"),
          description: t("settings.desc.video"),
        },
      ]}
    />
  );
}

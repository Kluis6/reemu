import {
  AccessibilityRegular,
  CloudSyncRegular,
  DesktopRegular,
  DeveloperBoardRegular,
  GamesRegular,
  GlobeRegular,
  KeyboardRegular,
  LibraryRegular,
  PaintBrushRegular,
  PersonRegular,
  Speaker2Regular,
  TagMultipleRegular,
  TrophyRegular,
  CastRegular,
  XboxControllerRegular,
} from "@fluentui/react-icons";
import type { FluentIcon } from "@fluentui/react-icons";

// Categorias das Configurações: o hub (`SettingsHome`) mostra uma por card e o
// `SettingsLayout` usa o nome no caminho do topo. `key` = trecho da rota;
// `id` = chave de tradução em `settings.tabs.*` e `settings.desc.*`.
export const SETTINGS_SECTIONS = [
  { key: "perfil", id: "profile", Icon: PersonRegular },
  { key: "sincronizacao", id: "sync", Icon: CloudSyncRegular },
  { key: "jogos-pc", id: "pcGames", Icon: GamesRegular },
  { key: "conquistas", id: "achievements", Icon: TrophyRegular },
  { key: "aparencia", id: "appearance", Icon: PaintBrushRegular },
  { key: "acessibilidade", id: "accessibility", Icon: AccessibilityRegular },
  { key: "biblioteca", id: "library", Icon: LibraryRegular },
  { key: "audio", id: "audio", Icon: Speaker2Regular },
  { key: "metadata", id: "metadata", Icon: TagMultipleRegular },
  { key: "hotkeys", id: "hotkeys", Icon: KeyboardRegular },
  { key: "controllers", id: "controllers", Icon: XboxControllerRegular },
  { key: "tv", id: "remotePlay", Icon: CastRegular },
  { key: "jogo-online", id: "netplay", Icon: GlobeRegular },
  // Núcleos e BIOS ficam dentro (`/settings/emuladores/nucleos` e `/bios`).
  { key: "emuladores", id: "emulators", Icon: DeveloperBoardRegular },
  { key: "sistema", id: "system", Icon: DesktopRegular },
] as const satisfies readonly {
  key: string;
  id: string;
  Icon: FluentIcon;
}[];

export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];

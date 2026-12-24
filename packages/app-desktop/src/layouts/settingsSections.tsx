import {
  AccessibilityRegular,
  CloudSyncRegular,
  DesktopRegular,
  GamesRegular,
  GlobeRegular,
  KeyboardRegular,
  LibraryRegular,
  PaintBrushRegular,
  PersonRegular,
  PlugConnectedRegular,
  Speaker2Regular,
  TagMultipleRegular,
  TrophyRegular,
  TvRegular,
  CastRegular,
  XboxOneConsoleRegular,
  WindowAppsRegular,
  XboxControllerRegular,
} from "@fluentui/react-icons";
import type { FluentIcon } from "@fluentui/react-icons";

// Categorias das Configurações: o hub (`SettingsHome`) mostra uma por card e o
// `SettingsLayout` usa o nome no caminho do topo. `key` = trecho da rota;
// `id` = chave de tradução em `settings.tabs.*` e `settings.desc.*`.
export const SETTINGS_SECTIONS = [
  { key: "perfil", id: "profile", Icon: PersonRegular },
  { key: "sincronizacao", id: "sync", Icon: CloudSyncRegular },
  { key: "jogos-pc", id: "pcGames", Icon: WindowAppsRegular },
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
  { key: "emuladores", id: "emulators", Icon: XboxOneConsoleRegular },
  // Shaders e molduras: subiu de Emuladores para o grupo (2026-12-24).
  { key: "decoracoes", id: "video", Icon: TvRegular },
  { key: "sistema", id: "system", Icon: DesktopRegular },
] as const satisfies readonly {
  key: string;
  id: string;
  Icon: FluentIcon;
}[];

export type SettingsSection = (typeof SETTINGS_SECTIONS)[number];

/**
 * Os 6 grupos da entrada das Configurações, no modelo do Xbox (Conta,
 * Acessibilidade, Dispositivos e conexões, Sistema) com nomes do Windows 11
 * (Personalização). Grupo com uma categoria só abre direto nela; os outros
 * abrem uma grade com as categorias (`/settings/<grupo>`). As rotas das
 * categorias não mudam. Ver docs/design/levantamento-2026-12.md §9.
 */
export const SETTINGS_GROUPS = [
  { key: "conta", id: "account", Icon: PersonRegular, sections: ["perfil", "sincronizacao", "conquistas"] },
  { key: "aparencia", id: "appearance", Icon: PaintBrushRegular, sections: ["aparencia"] },
  { key: "acessibilidade", id: "accessibility", Icon: AccessibilityRegular, sections: ["acessibilidade"] },
  {
    key: "dispositivos",
    id: "devices",
    Icon: PlugConnectedRegular,
    sections: ["controllers", "hotkeys", "audio", "tv", "jogo-online"],
  },
  { key: "jogos", id: "games", Icon: GamesRegular, sections: ["biblioteca", "metadata", "jogos-pc", "emuladores", "decoracoes"] },
  { key: "sistema", id: "system", Icon: DesktopRegular, sections: ["sistema"] },
] as const satisfies readonly {
  key: string;
  id: string;
  Icon: FluentIcon;
  sections: readonly SettingsSection["key"][];
}[];

export type SettingsGroup = (typeof SETTINGS_GROUPS)[number];

/** Grupo de várias categorias (abre uma grade) pelo trecho da rota. */
export function hubGroup(key: string | undefined): SettingsGroup | undefined {
  return SETTINGS_GROUPS.find((g) => g.key === key && g.sections.length > 1);
}

/** O grupo de várias categorias onde a categoria `key` mora. */
export function groupOfSection(key: string): SettingsGroup | undefined {
  return SETTINGS_GROUPS.find((g) => g.sections.length > 1 && (g.sections as readonly string[]).includes(key));
}

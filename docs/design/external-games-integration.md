# Jogos Externos de PC e Consolidação do Companion no ReEmu

Documento de arquitetura e plano em fases para trazer a detecção de jogos de PC rodando (estilo Discord), check-in automático, screenshots, Cloud Save de PC e utilitários do Alvanista Companion para dentro do repositório do ReEmu como crates próprios.

---

## 1. Auditoria: o que já existe no ReEmu vs. o que vem do Companion

Antes de portar ou criar módulos, mapeamos tudo o que o **ReEmu** já possui para evitar duplicidade:

| Capacidade | Já existe no ReEmu? | Existe no Companion? | Decisão |
| --- | --- | --- | --- |
| Login OAuth PKCE Alvanista + Keyring | Sim (`alvanista/`) | Sim (`auth.rs`) | **Manter do ReEmu** |
| Presença online/jogando (`/api/partner/v1/presence`) | Sim (`presence.rs`, só cores libretro) | Parcial (realtime) | **Estender `presence.rs`** para aceitar jogo externo quando nenhum core estiver rodando |
| Check-in automático de sessão (`/api/partner/v1/play-sessions/sync` e `/end`) | Sim (`gamelog.rs`, só cores libretro) | Não | **Estender `gamelog.rs`** para iniciar/encerrar sessões de jogos externos |
| Chat / DMs / Rede de Gamers / Realtime SSE / Voz 1:1 | Sim (`social.rs`, `realtime.rs`, `voice/`, `Messages.tsx`, `Network.tsx`) | Sim (chat/roster) | **Não portar** - ReEmu já cobre e supera |
| Bandeja do sistema, autostart, notificações, auto-updater | Sim (`system.rs`, `updates.rs`, `Cargo.toml`) | Sim | **Manter do ReEmu** |
| Cloud Save de emulação (libretro) + Save Device Token | Sim (`sync/`, `/api/partner/v1/save-devices`, `/api/v1/saves/*`) | Não | **Manter e reutilizar o token** |
| Descoberta de jogos instalados (Steam, Epic, GOG, Heroic) | Não | Sim (`companion-saves/src/detect.rs`) | **Trazer (Fase 1)** em `crates/external-games` |
| Detecção de jogo PC rodando em tempo real (estilo Discord) | Não | Parcial (`SysinfoProbe` só pausa saves) | **Criar (Fase 1)** em `crates/external-games` |
| Detecção automática de screenshots de jogos externos | Não | Não | **Criar (Fase 2)** sobre o `gamelog.rs` |
| Cloud Save de jogos de PC (manifesto Ludusavi + `/api/v1/saves/batch`) | Não | Sim (`companion-saves`) | **Portar (Fase 3)** para `crates/pc-saves` |
| Pareamento WebDAV do RetroArch (`retroarch.cfg`) | Não | Sim (`retroarch.rs`) | **Portar (Fase 4)** |
| Streaming de janela/desktop WebRTC + controle virtual ViGEm | Parcial (`remote-play` só cores libretro) | Sim (`alvanista-streaming`) | **Avaliar na Fase 4** (requer driver ViGEmBus no Windows) |

---

## 2. Plano em Fases

### Fase 1 - Detector de jogos PC rodando + Presença + Check-in automático (esta branch)
- **Crate puro `crates/external-games`:**
  - Descoberta de jogos instalados sem escrita na coleção:
    - **Steam**: `libraryfolders.vdf` + `appmanifest_*.acf` (root descoberto via Registry `HKCU\Software\Valve\Steam\SteamPath` / `HKLM\SOFTWARE\WOW6432Node\Valve\Steam\InstallPath` no Windows e `~/.local/share/Steam` / `~/.steam/steam` / Flatpak no Linux).
    - **Epic Games**: `%ProgramData%\Epic\EpicGamesLauncher\Data\Manifests\*.item` no Windows.
    - **GOG**: Registry `HKLM\SOFTWARE\WOW6432Node\GOG.com\Games` no Windows.
    - **Heroic**: `installed.json` / `gog_store/installed.json` / `GamesConfig/*.json`.
  - **Sinal rápido Steam no Windows**: leitura de `HKCU\Software\Valve\Steam\RunningAppID` (`REG_DWORD`) via `RegGetValueW` com `RRF_RT_REG_DWORD`. Quando `> 0`, identifica imediatamente o jogo Steam ativo sem ambiguidade de executável.
  - **Detecção por processo (`sysinfo` 0.40)**: polling leve (`ProcessRefreshKind::nothing().with_exe(UpdateKind::OnlyIfNotSet).with_cmd(UpdateKind::OnlyIfNotSet).with_cwd(UpdateKind::OnlyIfNotSet)`), cruzando `exe`, `cmd` (inclusive Proton/Wine removendo prefixo `z:`), `cwd` e fallback por nome do `.exe` (para processos protegidos por anti-cheat no Windows onde `PROCESS_VM_READ` falha).
  - **Proteção contra falsos positivos**:
    - Lista de exclusão de launchers intermediários, crash reporters, redistributables e anti-cheats (`EasyAntiCheat`, `BEService`, `CrashReportClient`, `UEPrereqSetup`, `vc_redist`, `UnityCrashHandler`, etc.).
    - **Estabilização (debounce)**: o jogo precisa ficar rodando continuamente por um tempo mínimo (padrão `30 s` para presença/check-in, configurável) antes de disparar o check-in automático, evitando disparos em splash screens ou falhas imediatas ao abrir.
    - **Nunca** injeta DLL nem faz hook em processos externos.
  - **Persistência SQLite (`crates/db`)**: tabela `external_game_links` armazenando vínculo entre `(store, store_id)` ou `exe_path` e `game_uuid` do Alvanista (além de flag `ignored` para jogos que a pessoa não quer rastrear).
  - **Resolução inicial no catálogo Alvanista**:
    - Primeiro checa o cache/vínculo manual em `external_game_links`.
    - Sem vínculo, tenta busca exata por título normalizado em `GET /api/partner/v1/games/search?q=<title>&platform=pc&limit=5`; só vincula automaticamente se houver correspondência exata (case-insensitive / pontuação normalizada) de título, caso contrário deixa pendente para confirmação manual na UI.
    - *Paralelo no backend Alvanista*: estender `/api/partner/v1/games/resolve` para aceitar `{ store: "steam" | "gog" | "epic", store_id: "..." }` e resolver por ID exato da loja no GameKave.
  - **Integração com `presence.rs` e `gamelog.rs`**:
    - `ActivityCoordinator` recebe `external_game: Option<PresenceGame>` separado do `game` do emulador. **Emulador interno tem prioridade**; quando nenhum core está rodando e um jogo externo está ativo, o `ActivityCoordinator` reporta `is_active = true` e envia o jogo externo para `/api/partner/v1/presence` (evitando backoff de segundo plano enquanto a pessoa joga no PC com o ReEmu na bandeja).
    - `gamelog.rs` ganha `on_external_game_started` e `on_external_game_ended` usando exatamente `/api/partner/v1/play-sessions/sync` (`platform_slug: "pc"`) e `/api/partner/v1/play-sessions/end`, sem interferir em sessões de emulação ativas.
  - **Preferências e UI (Configurações › Jogos do PC ou seção em Perfil/Sistema)**:
    - Toggle principal ("Detectar jogos rodando no PC"), toggle "Check-in automático para jogos do PC", tempo mínimo de sessão, visualização do jogo detectado agora, lista de jogos instalados descobertos e busca/vínculo manual com o catálogo do Alvanista + opção de ignorar jogo.
    - Totalmente traduzido em `pt-BR`, `en` e `es`.

### Fase 2 - Detecção automática de Screenshots de jogos externos
- Watcher de sistema de arquivos (`notify`) focado em:
  1. Steam: `<Steam>\userdata\<userId>\760\remote\<appId>\screenshots\` (mapeamento determinístico por `<appId>`).
  2. Windows Game Bar: `%USERPROFILE%\Videos\Captures`.
  3. Pastas NVIDIA/AMD e pastas extras cadastradas pelo usuário.
- Associação temporal à sessão externa ativa (ou por `<appId>` na Steam), deduplicação no ledger local do `gamelog.rs`, e upload automático (ou fila de revisão) anexado ao check-in da sessão.
- Hotkey global opcional via Windows Graphics Capture (WGC), sem injeção no jogo.

### Fase 3 - Cloud Save de jogos de PC (`crates/pc-saves`)
- Portar `companion-saves` (manifesto Ludusavi, `placeholders`, `scan`, `reconcile`, `restore`, `engine`, `api`) para `crates/pc-saves` no workspace do ReEmu.
- Reutilizar o `save-device token` já gerenciado por `sync/device.rs` e integrar o `SysinfoProbe` ao detector de jogos da Fase 1 (uma única varredura de processos compartilhada).
- Tela de Cloud Save de PC integrada à aba **Sincronização** do ReEmu (usando `useConsoleHubStyles`).

### Fase 4 - Utilitários extras do Companion + Backend Alvanista
- **Backend Alvanista (`alvanista` + `gamekave`)**: resolução direta por `steam_app_id` / `gog_id` / `epic_id` em `/api/partner/v1/games/resolve` para eliminar heurística de título.
- **Pareamento RetroArch**: portar `retroarch.rs` e o deep link `alvanista://sync/pair?code=...` para o ReEmu.
- **Cloud Gaming Host (WebRTC + ViGEm)**: avaliar incorporação opcional sob feature flag após validar demanda de driver ViGEmBus.

### Fase 5 - Xbox App / Microsoft Store, launchers extras e varredura de jogos locais (estilo GOG Galaxy / Xbox App)
- **Xbox App / Microsoft Store / Game Pass (`Store::Xbox`)**: leitura do arquivo binário `<Unidade>:\.GamingRoot` (`RGBX\x01\x00\x00\x00` + destino UTF-16LE), `<Unidade>:\XboxGames` e `Content\MicrosoftGame.Config` (`Identity`, `StoreId`, `ExecutableList`, `ShellVisuals`), somada ao mapeamento de caminhos `WindowsApps\<Identity>_...` em `HKLM\SOFTWARE\Microsoft\GamingServices\PackageRepository\Root`.
- **Launchers adicionais e instalações offline**: EA App / Origin (`Store::Ea`), Ubisoft Connect (`Store::Ubisoft`), Battle.net (`Store::Battlenet`), Riot Games (`Store::Riot`, `%ProgramData%\Riot Games\Metadata\*\*.yaml`) e instalações GOG offline/movidas (`goggame-<id>.info` + `Uninstall` Inno Setup `<id>_is1`).
- **Mapeamento local automático (`Store::Local`) e pastas extras do usuário**: varredura das pastas padrão de jogos (`<Unidade>:\Games`, `<Unidade>:\Game`, `<Unidade>:\PC Games`, `<Unidade>:\GOG Games`, `<Unidade>:\XboxGames`, `~/Games`) e de `extraGameDirs` configuráveis na UI ("Adicionar pasta de jogos"), filtrando pastas de ROMs/consoles, emuladores e pastas residuais desinstaladas sem executável, além de `HKCU\System\GameConfigStore\Children` validado por marcadores reais de engine (`UnityPlayer.dll`, `*_Data`, `Binaries`, `steam_api*.dll`, `EOSSDK*.dll`, `SDL2.dll`, `.pck`, `.wad`, `.pk3`, etc.).

---

## 3. Coexistência com o Alvanista Companion

Para usuários que ainda tiverem o Alvanista Companion instalado durante a transição:
- O detector de jogos externos é um módulo com toggle explícito e detecção de processo `alvanista.exe` (Companion) opcional para aviso na UI caso ambos estejam com Cloud Save PC ligados (Fase 3).
- Como o Companion hoje **não** envia presença nem check-in automático de jogos de PC, a Fase 1 não conflita com o Companion atual.

---

## 4. Fontes Oficiais Consultadas

- **Windows Registry API (`RegGetValueW`, `winreg.h`, `HKEY_CURRENT_USER`, `RRF_RT_REG_DWORD`, `RRF_RT_REG_SZ`)**: Microsoft Learn - `https://learn.microsoft.com/en-us/windows/win32/api/winreg/nf-winreg-reggetvaluew`.
- **`sysinfo` 0.40 (`System::refresh_processes_specifics`, `ProcessesToUpdate`, `ProcessRefreshKind`)**: docs.rs - `https://docs.rs/sysinfo/0.40.5/sysinfo/struct.System.html`.
- **Tauri v2 (events, state, tray, autostart)**: `https://v2.tauri.app/`.

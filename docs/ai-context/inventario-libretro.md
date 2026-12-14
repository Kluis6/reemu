# Inventário de compatibilidade libretro por core

**Recorte dos índices** — 2026-11-18, reconferido em 2026-11-24 e em 2026-12-03. Catálogo atualizado em 2026-12-13.
A disponibilidade indica presença no índice de pacotes. A compatibilidade
será comprovada pelo [roteiro de implementação](26-compatibilidade-libretro.md).

- **357 IDs** na união dos metadados de cores e dos dois índices.
- **263 IDs com pacote desktop**, dos quais 216 já estão no catálogo e 47 faltam. Entre os faltantes, 45 aparecem nos dois índices e 2 apenas no de Linux x64.
- **94 IDs adicionais** dos metadados oficiais ficam na fila de investigação de builds e alvos.
- **Mudanças em 2026-12-03:** `bennugd_libretro` ganhou pacote nos dois índices e saiu da fila sem pacote. `flashem_libretro` apareceu nos dois índices sem arquivo de metadados no Core Info.

## Fontes do recorte

- Catálogo local na data do recorte. [Código do ReEmu](../../crates/core-catalog/src/catalog.rs)
- 349 arquivos de metadados de cores na revisão `eac3a2784d42`, excluídos o modelo `00_example_libretro.info` e o arquivo de avisos `open-source-notices.info`. [Revisão do Core Info](https://github.com/libretro/libretro-core-info/tree/eac3a2784d428444aa2bd472039b5c5540141af1)
- Windows x64, 260 IDs em 2026-12-03. SHA-256 do índice `7caa0abd0e1f3a9c79fe608761da2276f0ac9ab67a6a785b9d1e40e85de3c24e`. No recorte anterior eram 258 IDs. [Índice do buildbot](https://buildbot.libretro.com/nightly/windows/x86_64/latest/.index-extended)
- Linux x64, 263 IDs em 2026-12-03. SHA-256 do índice `05acfa1b20a3ccd4a60573938f01ab7d03f9c6c9191963bff3810ee88a462667`. No recorte anterior eram 261 IDs. [Índice do buildbot](https://buildbot.libretro.com/nightly/linux/x86_64/latest/.index-extended)

## IDs publicados para desktop fora do catálogo (47)

Os exemplos de extensão vêm dos arquivos oficiais de informações.
Confirme o contrato do binário escolhido. Cada entrada passa pelos critérios
do roteiro antes de ser publicada como compatível.

A [ordem de integração](26-compatibilidade-libretro.md#ordem-de-integração)
prioriza plataformas clássicas, cores com rota gráfica, 3DS e Dreamcast,
pilotos de outros consoles e, por último, engines, aplicativos e utilitários.

### Pilotos e casos específicos (1)

- [ ] `xenia_edge_libretro` — Xbox 360. Validar ISO/XEX e saves em `content/` com Vulkan. Encaminhar D3D12 ao [roteiro de GPU](24-direct3d-por-core.md). **Pacote:** Windows e Linux x64.

### Alternativas para plataformas identificadas (2)

- [ ] `fsuae_libretro` — Amiga. Testar a seleção do core no sistema já mapeado com `.adf`, `.ipf`, `.fs-uae`. **Pacote:** Linux x64.
- [ ] `pcem_libretro` — PC. O probe da DLL `v12 alpha` retorna lista de extensões vazia. O código upstream ignora o arquivo recebido em `retro_load_game`. A integração depende de um fluxo de inicialização sem conteúdo, com BIOS e mídia configuradas por máquina. **Pacote:** Windows e Linux x64. [Código consultado](https://github.com/libretro/libretro-pcem/blob/e07923e902dcedcf65a502fb3f14e75b9ded5271/src/libretro.c#L1033-L1054)

### Plataformas e formatos a confirmar (5)

- [ ] `mcsoftserve_libretro` — C713. Só abre sem conteúdo (`supports_no_game`, nenhuma extensão), que o ReEmu ainda não oferece; vai para a etapa 4 com os cores sem conteúdo (2026-12-06). **Pacote:** Windows e Linux x64.
- [ ] `nicaiemu_libretro` — Nome antigo do CoolbarEmu (2026-12-12): o repositório `AloysHF/NicaiEmu` redireciona para `AloysHF/CoolbarEmu` ("formerly NicaiEmu"), e o README avisa que nomes, assinaturas de save state e chaves de configuração anteriores não são suportados. O pacote `nicaiemu` do buildbot é de 2026-10-16 e não tem `.sig`; o `coolbaremu` é atual e assinado. Fica fora do catálogo; o `.cbe` usa o `coolbaremu_libretro`, já integrado. **Pacote:** Windows e Linux x64. [Core Info](https://github.com/libretro/libretro-core-info/blob/master/nicaiemu_libretro.info) · [Repositório](https://github.com/AloysHF/CoolbarEmu)
- [ ] `oberon_libretro` — Oberon RISC machine. **Bloqueado** (2026-12-05): o `retro_load_game` recusa o conteúdo sem `RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK`, que o ReEmu ainda não atende, e o sistema só se usa com teclado e mouse de três botões. O core também abre a imagem `.dsk` com `rb+` e grava nela direto. Depende do teclado e do mouse para cores. **Pacote:** Windows e Linux x64. [Código consultado](https://github.com/pdewacht/oberon-risc-emu/blob/master/Libretro/libretro.c)
- [ ] `qemu_libretro` — QEMU. Confirmar o mapeamento da plataforma e os formatos do core como `.qemu_cmd_line`, `.iso`, `.img`. **Pacote:** Windows e Linux x64.
- [ ] `wqxemu_libretro` — Wenquxing. Não aceita conteúdo: o firmware fica em `system/WQXEmu/<modelo>/` (Core Info; o README fala em `wqxemu/`) e o core abre por **Start Core**. Vai para a etapa 4 com os cores sem conteúdo (2026-12-06). **Pacote:** Windows e Linux x64. [README](https://github.com/AloysHF/WQXEmu)

### Engines, jogos e utilitários (33)

- [ ] `2048_libretro` — 2048 Game Clone. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.
- [ ] `anarch_libretro` — Anarch. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.
- [ ] `bennugd_libretro` — Bennu Game Development. Definir conteúdo inicial com `.dcb`, `.dat`, `.exe` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `cannonball_libretro` — Outrun Game Engine. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.
- [ ] `chailove_libretro` — ChaiLove. Definir conteúdo inicial com `.chai`, `.chailove` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `craft_libretro` — Minecraft Game Clone. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.
- [ ] `dinothawr_libretro` — Dinothawr Game Engine. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.
- [ ] `easyrpg_libretro` — RPG Maker 2000/2003 Game Engine. Definir conteúdo inicial com `.ldb`, `.zip`, `.lzh` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `ecwolf_libretro` — Wolfenstein 3D Game Engine. Definir conteúdo inicial com `.wl6`, `.n3d`, `.sod` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `gme_libretro` — Music. Validar a entrada e saída próprias da categoria (ex.: `.ay`, `.gbs`, `.gym`) e verificar o encerramento. **Pacote:** Windows e Linux x64.
- [ ] `gong_libretro` — Pong Game Clone. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.
- [ ] `jumpnbump_libretro` — Jump 'n Bump. Definir conteúdo inicial com `.dat` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `lowresnx_libretro` — LowRes NX. Definir conteúdo inicial com `.nx` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `lutro_libretro` — Lutro. Definir conteúdo inicial com `.lutro`, `.love`, `.lua` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `mrboom_libretro` — Mr.Boom. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.
- [ ] `nxengine_libretro` — Cave Story Game Engine. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.
- [ ] `pocketcdg_libretro` — Music. Validar a entrada e saída próprias da categoria (ex.: `.cdg`) e verificar o encerramento. **Pacote:** Windows e Linux x64.
- [ ] `radio_libretro` — Internet Radio Player. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.
- [ ] `reminiscence_libretro` — Flashback Game Engine. Definir conteúdo inicial com `.map`, `.aba`, `.seq` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `remotejoy_libretro` — PSP. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.
- [ ] `romcleaner_libretro` — ROM Cleaner. Validar a entrada e saída próprias da categoria (ex.: `.sfc`, `.smc`, `.st`) e verificar o encerramento. **Pacote:** Windows e Linux x64.
- [ ] `superbroswar_libretro` — Super Bros War. Definir conteúdo inicial com `.game` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `tyrquake_libretro` — Quake Game Engine. Definir conteúdo inicial com `.pak` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `uw8_libretro` — MicroW8. Definir conteúdo inicial com `.uw8`, `.wasm` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `vemulator_libretro` — SEGA Visual Memory Unit. Definir conteúdo inicial com `.vms`, `.dci`, `.bin` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `video_processor_libretro` — Video Processor. Validar a entrada e saída próprias da categoria e verificar o encerramento. **Pacote:** Linux x64.
- [ ] `vitaquake2-rogue_libretro` — Quake II Game Engine. Definir conteúdo inicial com `.pak` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `vitaquake2-xatrix_libretro` — Quake II Game Engine. Definir conteúdo inicial com `.pak` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `vitaquake2-zaero_libretro` — Quake II Game Engine. Definir conteúdo inicial com `.pak` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `vitaquake2_libretro` — Quake II Game Engine. Definir conteúdo inicial com `.pak` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `vitaquake3_libretro` — Quake 3 Game Engine. Definir conteúdo inicial com `.pk3` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `wasm4_libretro` — WASM-4. Definir conteúdo inicial com `.wasm` e testar o acesso aos dados auxiliares. **Pacote:** Windows e Linux x64.
- [ ] `xrick_libretro` — Rick Dangerous Game Engine. Validar abertura sem conteúdo, saída do core e encerramento. **Pacote:** Windows e Linux x64.

### Pacotes com metadados a confirmar (6)

- [ ] `boom3_xp_libretro` — Metadados a confirmar. Identificar a origem do pacote e coletar o tipo de core, formatos e opções com o probe. **Pacote:** Windows e Linux x64.
- [ ] `fbalpha_libretro` — Metadados a confirmar. Identificar a origem do pacote e coletar o tipo de core, formatos e opções com o probe. **Pacote:** Windows e Linux x64.
- [ ] `linuxloader_libretro` — Metadados a confirmar. Identificar a origem do pacote e coletar o tipo de core, formatos e opções com o probe. **Pacote:** Windows e Linux x64.
- [ ] `n64emu_libretro` — Metadados a confirmar. Identificar a origem do pacote e coletar o tipo de core, formatos e opções com o probe. **Pacote:** Windows e Linux x64.
- [ ] `odin_libretro` — Metadados a confirmar. Identificar a origem do pacote e coletar o tipo de core, formatos e opções com o probe. **Pacote:** Windows e Linux x64.
- [ ] `pokketstation_libretro` — Nome antigo do Pokket: o README do projeto pede para instalar o `pokket` e apagar o `pokketstation` (2026-12-06). Fica fora do catálogo; o PocketStation usa o `pokket_libretro`. **Pacote:** Windows e Linux x64. [README do Pokket](https://github.com/mentalfoundry/Pokket)

## IDs oficiais sem pacote nos índices Windows e Linux x64 (94)

Confirmar alvo e disponibilidade por core. Se houver build para outra
arquitetura ou plataforma, registrar esse alvo. Se faltar binário utilizável,
registrar o impedimento e manter a entrada em backlog.

- [ ] `advanced_tests_libretro` — Advanced Test Core. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `anybor_libretro` — OpenBOR. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `anygm_libretro` — GameMaker. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `armsx2_libretro` — Sony PlayStation 2. Confirmar builds e arquitetura do port. Validar PS2 quando o alvo do ReEmu correspondente estiver pronto.
- [ ] `beetle_saturn_libretro` — Saturn. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `bnes_libretro` — Nintendo Entertainment System. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `boytacean_libretro` — Game Boy/Game Boy Color. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `chimerasnes_libretro` — Super Nintendo Entertainment System. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `citra_canary_libretro` — 3DS. Localizar release da variante Canary para o alvo. Levar o binário aos testes de 3DS quando houver pacote.
- [ ] `cruzes_libretro` — Cruzes. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `daphne_libretro` — LaserDisc. Em 2026-11-25, o Buildbot retornou HTTP 404 para os pacotes x64 de Windows e Linux. A compilação Windows x64 com MinGW parou nas chamadas `pthread_create`, `pthread_join` e `pthread_detach` do backend SDL. Pendentes um pacote utilizável e a validação de framefile, ROM e vídeo dessa variante. [Código da revisão testada](https://github.com/libretro/daphne/tree/6f1695dd1f376060666eec0a416ff56bb6c9cccc)
- [ ] `directxbox_libretro` — Xbox. Localizar build do alvo e validar boot experimental com Cromwell. Registrar a dependência upstream para jogos comerciais.
- [ ] `dolphin_launcher_libretro` — GameCube / Wii. Identificar o alvo e o papel do launcher na origem. Validar abertura como um ID distinto do Dolphin libretro.
- [ ] `dosbox_svn_ce_libretro` — DOS. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `duckstation_libretro` — PlayStation. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `eka2l1_libretro` — Symbian OS / N-Gage. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `emucv_libretro` — Cassette Vision. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `emux_chip8_libretro` — CHIP-8. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `emux_gb_libretro` — Game Boy/Game Boy Color. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `emux_nes_libretro` — Nintendo Entertainment System. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `emux_sms_libretro` — Sega Master System. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `eternal_libretro` — Eternal Computer. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `fake08_libretro` — PICO-8. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `fbneo_cps12_libretro` — CP System I/II. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `fbneo_neogeo_libretro` — Neo Geo. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `ffmpeg_libretro` — FFmpeg. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `flycast_gles2_libretro` — Sega Dreamcast. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `FreeIntvTSOverlay_libretro` — Intellivision. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `freej2me_libretro` — J2ME. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `freej2me_plus_libretro` — J2ME. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `higan_sfc_libretro` — Super Nintendo Entertainment System. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `imageviewer_libretro` — Imageviewer. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `ishiiruka_libretro` — GameCube / Wii. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `jgenesis_libretro` — Multi System. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `mame2009_libretro` — Arcade (various). Confirmar alvo, origem e disponibilidade do binário.
- [ ] `mamearcade_libretro` — Arcade (various). Confirmar alvo, origem e disponibilidade do binário.
- [ ] `mamemess_libretro` — Multi (various). Confirmar alvo, origem e disponibilidade do binário.
- [ ] `mess2015_libretro` — Multi (various). Confirmar alvo, origem e disponibilidade do binário.
- [ ] `mgba_splitscreen_libretro` — Game Boy Advance (2-4 linked players). Confirmar alvo, origem e disponibilidade do binário.
- [ ] `mkxp-z_libretro` — RPG Maker XP/VX/VX Ace Game Engine. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `moonlight_libretro` — Moonlight. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `mpv_libretro` — MPV. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `mupen64plus_next_develop_libretro` — Nintendo 64. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `mupen64plus_next_gles2_libretro` — Nintendo 64. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `mupen64plus_next_gles3_libretro` — Nintendo 64. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `nes_libretro` — Nintendo Entertainment System. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `onscripter_libretro` — ONScripter. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `onsyuri_libretro` — ONScripter Yuri. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `opentyrian_libretro` — Tyrian Game Engine. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `parallel_n64_debug_libretro` — Nintendo 64. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `parallel_psp_libretro` — PSP. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `parallel_xbox_libretro` — Xbox. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `pascal_pong_libretro` — PascalPong. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `pcsx1_libretro` — PlayStation. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `pcsx_rearmed_interpreter_libretro` — PlayStation. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `pcsx_rearmed_neon_libretro` — PlayStation. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `puzzlescript_libretro` — PuzzleScript. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `redbook_libretro` — Redbook. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `retrodream_libretro` — Sega Dreamcast. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `rp6502_libretro` — Picocomputer 6502. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `rustation_libretro` — PlayStation. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `rvvm_libretro` — RVVM. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `sdlpal_libretro` — SDLPAL. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `simcp_libretro` — SAM coupe. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `sm2_libretro` — Model 2. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `stonesoup_libretro` — Dungeon Crawl Stone Soup. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `syobonaction_libretro` — SyobonAction. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `tempgba_libretro` — Game Boy Advance. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `test_libretro` — Test. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `test_netplay_libretro` — Test for netplay. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testaudio_callback_libretro` — TestAudio Callback. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testaudio_no_callback_libretro` — TestAudio NoCallback. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testaudio_playback_wav_libretro` — TestAudio Playback Wav. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testgl_compute_shaders_libretro` — TestGL ComputeShaders. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testgl_ff_libretro` — TestGL (FF). Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testgl_libretro` — TestGL. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testinput_buttontest_libretro` — Button Test. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testretroluxury_libretro` — Test RetroLuxury. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testsw_libretro` — TestSW. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testsw_vram_libretro` — TestSW VRAM. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testvulkan_async_compute_libretro` — TestVulkan AsyncCompute. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `testvulkan_libretro` — TestVulkan. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `tgpulse_next_m1_libretro` — Model 1. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `trident_libretro` — 3DS. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `uae4arm_libretro` — Amiga. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `ume2015_libretro` — Multi (various). Confirmar alvo, origem e disponibilidade do binário.
- [ ] `uxn_libretro` — Uxn / Varvara. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `vice_x64dtv_libretro` — C64DTV. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `vidtest_libretro` — VidTest. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `vitavoyager_libretro` — Quake 3 Game Engine. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `x64sdl_libretro` — C64. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `yaps2_libretro` — Sony PlayStation 2. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `zcdi_libretro` — CD-i. Confirmar alvo, origem e disponibilidade do binário.
- [ ] `zesarpcw_libretro` — PCW. Confirmar alvo, origem e disponibilidade do binário.

## Cores já no catálogo

Os testes pendentes em Linux x64 estão reunidos na
[tarefa de validação em Linux](../../TASKS.md#testes-em-linux-x64).

| Core | Evidência no Windows x64 | Linux x64 e modos adicionais |
| --- | --- | --- |
| `gam4980_libretro` | Buildbot de 2026-12-10, versão `0.2`, GPLv3+. Pastas `gam4980`, `Longman 4980` e `BBK - Longman 4980` identificam a plataforma. O core-host rodou 60 quadros em 159 × 96 e aceitou restaurar o save state com um programa próprio em GAM, ZIP e 7z e firmware sintético. Essa rodada não emitiu áudio. O loader recusa firmware ausente ou com tamanho incorreto e jogo com cabeçalho truncado. | Importe `8.BIN` e `E.BIN` de 2 MiB em **Configurações → BIOS → Longman 4980**. A API do core também rodou 60 quadros sem jogo com firmware sintético. A abertura sem jogo no app, a execução em Linux x64 e os jogos com firmware real seguem pendentes. [Documentação do GAM4980](https://docs.libretro.com/library/gam4980/) |
| `supermodel_libretro` | Buildbot de 2026-12-12, versão `v0.3a`, GPLv3. Pastas `model3`, `Model 3` e `Sega - Model 3` identificam a plataforma, e o set do MAME em ZIP chega inteiro ao core (`block_extract`; o core só declara `zip`, apesar de o Core Info citar `chd` e `7z`). O `Games.xml` e o `Supermodel.ini` vêm embutidos no core, em `system/supermodel/`, sem BIOS. Com o renderizador padrão (New3D), o core pede `RETRO_HW_CONTEXT_OPENGL_CORE` 4.1 antes de procurar o jogo: a fumaça confirma que o ReEmu aceita esse contexto e que um ZIP fora do `Games.xml` é recusado sem cair. Rewind desligado para o Model 3, como na documentação do core. | Não há set livre de Model 3: imagem, áudio, save state, NVRAM (`.srm`), pistola e volante com um jogo de verdade seguem pendentes, assim como o Legacy3D (`supermodel_renderer_3d=legacy3d`, contexto de compatibilidade) e Linux x64. Capas: sem repositório `Sega - Model 3` no `libretro-thumbnails`. [Libretro Docs](https://docs.libretro.com/library/supermodel/) · [Core Info](https://github.com/libretro/libretro-core-info/blob/master/supermodel_libretro.info) · [Código do core](https://github.com/libretro/Libretro-Supermodel/blob/9b4aece/Src/OSD/libretro/libretro.cpp#L1316-L1410) |
| `openlara_libretro` | Buildbot de 2026-12-12, versão `v1`, BSD-2-Clause. Pasta `Tomb Raider` (ou `openlara`) identifica a plataforma, com `.phd`, `.psx` e `.tr2`. O build do Windows (MinGW, sem `CORE=1`) pede `RETRO_HW_CONTEXT_OPENGL` (compatibilidade). O `retro_load_game` aceita qualquer caminho e só lê a fase no `context_reset`: um arquivo que não é fase derruba o processo do core, até com o número mágico certo e o resto zerado (`0xC0000005`). O loader confere o número mágico da fase (`MAGIC_TR*` de `src/format.h`, offset 0 ou 4) e recusa arquivo compactado antes de carregar a DLL; a fumaça confirma as duas recusas sem cair. | Sem dados livres do Tomb Raider: o contexto de GPU, a imagem, o áudio (OGG em `audio/1/`), os saves em `saves/openlara/` e os controles com uma fase de verdade seguem pendentes, assim como Linux x64. O core não tem save state nem rewind. Uma fase com o número certo e o resto corrompido ainda derruba o core. [Libretro Docs](https://docs.libretro.com/library/openlara/) · [Core Info](https://github.com/libretro/libretro-core-info/blob/master/openlara_libretro.info) · [Código do core](https://github.com/libretro/OpenLara/blob/e4ce52e/src/platform/libretro/main.cpp#L570-L700) |
| `boom3_libretro` | Buildbot de 2026-12-12, versão `v1.5.0` (dhewm3), GPLv3 pela documentação (o Core Info diz GPLv2). Pastas `Doom 3`, `doom_3` e `boom3` identificam a plataforma `doom3`, com `.pk4`; o catálogo separa "Doom 3" do Doom do PrBoom. O core pergunta `GET_PREFERRED_HW_RENDER`; com a resposta padrão do ReEmu (`OPENGL_CORE`) escolhe o renderizador ES 3.1 e pede OpenGL 4.3 core, que o ReEmu aceita (fumaça). Sem `default.cfg` em `base/` ou `demo/`, solto ou dentro de um `.pk4`, o motor encerra o processo com `FatalError`; o loader confere isso antes e recusa com uma mensagem. | Sem os dados do Doom 3 (pak000 a pak008 da 1.3.1, não livres), imagem, áudio, saves em `savegames/` da pasta do jogo e controles seguem pendentes, assim como o renderizador Vulkan (opção `doom_renderer`), o ARB2 de compatibilidade e Linux x64. Resurrection of Evil usa outro core (`boom3_xp`), sem pacote no buildbot. Com o `default.cfg` presente e outro arquivo do jogo faltando, o motor ainda encerra o processo. [Libretro Docs](https://docs.libretro.com/library/boom3/) · [Core Info](https://github.com/libretro/libretro-core-info/blob/master/boom3_libretro.info) · [Código do core](https://github.com/libretro/boom3/blob/3e85f71/neo/sys/libretro/libretro.cpp) |
| `3dengine_libretro` | Buildbot de 2026-12-12, versão `v1 efa2bf6`, GPLv3. Demonstração técnica do libretro GL ("Test Core", experimental no Core Info). Pastas `3D Engine`, `3dengine` e `Libretro 3DEngine` identificam a plataforma `3dengine`, com `.obj`, `.png` e `.jpg`; o `.mtl` fica de fora da varredura porque acompanha o `.obj`. Pede OpenGL de compatibilidade sem versão (`RETRO_HW_CONTEXT_OPENGL`), que o ReEmu já aceitava. Na fumaça, um PNG vermelho virou a textura dos cubos (centro 255,0,0) e um OBJ abriu no visualizador de modelos; PNG e OBJ inválidos não derrubam o core (o PNG inválido fica sem imagem). Sensor (25) e estado das vistas de VR (96) respondem `false`, como o `libretro.h` permite. | Sem saves nem save states (o core não serializa). Câmera, localização, sensores e VR ficam desligados; controle, JPG e um modelo com material e textura seguem sem teste no app, assim como Linux x64. [Libretro Docs](https://docs.libretro.com/library/3dengine/) · [Core Info](https://github.com/libretro/libretro-core-info/blob/master/3dengine_libretro.info) · [Código do core](https://github.com/libretro/libretro-3dengine/blob/master/libretro.cpp) |
| `nuance_libretro` | Buildbot de 2026-12-12, versão `0.6.7`, licença não comercial. Plataforma `nuon` da tabela (`.nuon`, `.run`, `.cof`, `.cd` e imagens só na pasta). Pede OpenGL 2.1 de compatibilidade antes de conferir a BIOS, e o ReEmu aceita. Precisa de `bios.cof`, `minibios.cof` e `minibiosX.cof` em `system/nuance/`: são rotinas escritas para o emulador e vêm com o código do Nuance ([repositório](https://github.com/andkrau/NuanceResurrection)), não no pacote do buildbot; a tabela de BIOS avisa quando faltam. Sem elas, ou com um arquivo que não é programa NUON, o core devolve `false` sem cair. Com a BIOS, o `minibios.cof` rodou como programa a 720x480, com o framebuffer do ReEmu completo e sem erro de GL na NVIDIA. | Sem jogo de verdade: imagem, áudio, controle, saves (`.nuonsave` e `.hiscores` na pasta de saves) e imagens de disco seguem sem teste, assim como Linux x64. Sem save state. O ReEmu cria um contexto 3.1 para o pedido de 2.1, que pela `WGL_ARB_create_context` pode vir sem `GL_ARB_compatibility` em outros drivers (ver TASKS). [Libretro Docs](https://docs.libretro.com/library/nuance/) · [Core Info](https://github.com/libretro/libretro-core-info/blob/master/nuance_libretro.info) · [Código do core](https://github.com/andkrau/NuanceResurrection/blob/master/src/libretro.cpp) |
| `eduke32_libretro` | Buildbot de 2026-12-12, versão `1.0.0`, "GPLv2, Ken Silverman" (BUILDLIC) pelo Core Info. Plataforma nova `duke3d` ("Duke Nukem 3D"): pastas `Duke Nukem 3D`, `duke_nukem_3d`, `eduke32` e `Build Engine`, com `.grp`, `.con`, `.zip`, `.pk3` e `.pk4` só dentro delas. Pede OpenGL de compatibilidade 3.0, que o ReEmu aceita. Sem nenhum `GAME.CON` na pasta (solto, num GRP ou num ZIP), o core encerra o processo; sem `PALETTE.DAT`, roda sem imagem. O loader confere os dois e o cabeçalho `KenSilverman` do GRP antes de carregar a DLL. Com um GRP sintético (GAME.CON vazio e paleta de 32 tons), o motor rodou a 1920x1080 com áudio. | Não há página na documentação libretro nem código-fonte publicado num endereço legível (`git.libretro.com` recusa acesso automático); o comportamento vem só dos testes no core-host e fica **não verificado na fonte**. Sem os dados do jogo (DUKE3D.GRP, completo ou shareware), imagem real, controles, saves e mods seguem sem teste, assim como Linux x64. O core avisa que o ReEmu não atende `SET_HW_SHARED_CONTEXT` ("menu rendering may be affected"). Sem save state. [Core Info](https://github.com/libretro/libretro-core-info/blob/master/eduke32_libretro.info) |
| `uzdoom_libretro` | Buildbot de 2026-12-12 (UZDoom `a1b4c5f`, "experimental" no probe; Core Info `5.0.3`), GPLv3+. Entra no sistema `doom` ao lado do PrBoom (`systemid` do Core Info), que continua o padrão pela ordem do nome. Pergunta `GET_PREFERRED_HW_RENDER` e pede OpenGL de compatibilidade sem versão; o ReEmu cria um 3.0 e o driver entregou 4.6 Compatibility. O `uzdoom.pk3` e o `game_support.pk3` vêm embutidos na DLL. Com o `freedoom2.wad` (Freedoom 0.13.0), 299 de 300 quadros com cor a 640x480 e áudio; um PWAD usa o IWAD da mesma pasta. Sem IWAD o motor pede `RETRO_ENVIRONMENT_SHUTDOWN`, que o ReEmu não atende, e a tela fica preta: o loader recusa antes WAD sem cabeçalho `IWAD`/`PWAD` e PWAD sem IWAD na pasta. | Não há página na documentação libretro nem código do port num endereço legível (o upstream UZDoom não tem o port); comportamento **não verificado na fonte**. Heretic, Hexen e Strife só são reconhecidos dentro da pasta do Doom; PK3/PK7 como conteúdo, controles, saves, Vulkan e Linux x64 seguem sem teste. Sem save state. [Core Info](https://github.com/libretro/libretro-core-info/blob/master/uzdoom_libretro.info) · [UZDoom](https://github.com/UZDoom/UZDoom) |
| `azahar_libretro` | Buildbot de 2026-12-12, versão `2127.1` no probe (Core Info "Git"), GPLv3+. Plataforma `n3ds`, que já estava na tabela. Pergunta `GET_PREFERRED_HW_RENDER` e, com a opção `citra_graphics_api` em Auto, pede OpenGL core 4.3, que o ReEmu aceita (NVIDIA 4.3; desde a entrada do Citra o contexto core sobe até 4.6). Entrega as duas telas num quadro só, empilhadas por padrão (400x480, `citra_layout_option` "Default Top-Bottom"); os outros layouts ficam nas opções do core. O `retro_load_game` confere a ROM antes do vídeo e devolve `false` com a explicação por `SET_MESSAGE`; o loader passou a guardar essa mensagem (como no HypseusHW) e a traduzir as conhecidas: ROM criptografada, formato desconhecido e Virtual Console de GBA. O homebrew Super Haxagon 3.9.1 (`.3dsx`, GPL-3.0) rodou com imagem; a pasta `Azahar/` (`nand`, `sdmc`, `sysdata`, `shaders`) foi criada na pasta de saves. | Áudio sem teste: homebrew só toca som com o firmware DSP copiado de um 3DS (README do Super Haxagon). Toque: pelo analógico direito (`citra_analog_function`, padrão "C-Stick and Touchscreen Pointer"); o pointer o ReEmu responde desde 2026-12-13 (mouse sobre a imagem, Windows), sem teste com o core; o mouse relativo, ainda não. Sem Rewind (documentação). Vulkan (o core oferece) fica para depois: mudaria a rota de GPU do ReEmu. `SET_HW_SHARED_CONTEXT` e `GET_SENSOR_INTERFACE` (movimento) respondidos `false`. Jogos comerciais, Mii e arquivos de sistema, save state com jogo real e Linux x64 seguem sem teste. [Libretro Docs](https://docs.libretro.com/library/azahar/) · [Core Info](https://github.com/libretro/libretro-core-info/blob/master/azahar_libretro.info) · [Código do port](https://github.com/azahar-emu/azahar/tree/master/src/citra_libretro) |
| `citra_libretro` | Buildbot de 2026-12-12, versão `a0483e9` no probe, GPLv2+. Plataforma `n3ds`, ao lado do Azahar, que continua o padrão pela ordem do catálogo. Pede `SET_HW_SHARED_CONTEXT` (respondido `false`) e OpenGL core 3.3, como o Core Info ("OpenGL Core >= 3.3"), mas o renderizador usa funções do 4.x: com o contexto exato que o driver da NVIDIA dá (3.3.0) o processo caía no `context_reset` com uma chamada a ponteiro nulo. Com o contexto core subindo até a versão mais alta (4.6.0 NVIDIA), o Super Haxagon 3.9.1 (`.3dsx`) rodou com imagem nas duas telas empilhadas (400x480). Recusas traduzidas pelo loader (`SET_MESSAGE`): sem as chaves AES, arquivo inválido e NCCH criptografado dão a mesma mensagem ("Failed to determine system mode!"). A pasta `Citra/` fica na pasta de saves. Mesmos layouts e toque do Azahar (`citra_layout_option`, `citra_analog_function`). Sem Rewind (`n3ds`). | Linux x64, áudio, jogos comerciais, save state com jogo real e Vulkan pendentes. |
| `citra2018_libretro` | Buildbot de 2026-12-12, versão `95e2f06` no probe (libretro/citra2018), GPLv2+. Plataforma `n3ds`, depois do Azahar e do Citra. Pede `SET_HW_SHARED_CONTEXT` e OpenGL core 3.3; recebe 4.6.0 NVIDIA pela escada de versões. Termina cada quadro com o scissor ligado em 240x400, o que cortava a metade direita da tela de cima na leitura com inversão (o modo de leitura, sem interop); corrigido no `bind_read_source`. Pelo anel compartilhado do app o quadro já chegava inteiro (300 quadros sem cópia no teste `d3d11_zero_copy_frames_flow_through_the_ring`). Com isso, o Super Haxagon 3.9.1 rodou nas duas telas empilhadas (400x480). Sem save state: `retro_serialize_size` devolve 0 (o Core Info diz `savestate = "false"`). Recusas com as mesmas mensagens do Citra. A pasta `Citra/` fica na pasta de saves (`citra2018_use_libretro_save_path`). Opções com o prefixo `citra2018_`. Sem Rewind (`n3ds`). | Linux x64, áudio e jogos comerciais pendentes. |
| `panda3ds_libretro` | Buildbot de 2026-12-12, versão `0.9.0e9550e` no probe, GPLv3, experimental pelo Core Info. Plataforma `n3ds`, depois dos outros cores de 3DS. Pergunta `GET_PREFERRED_HW_RENDER` e pede OpenGL core 4.1 (o Core Info diz "OpenGL Core >= 4.1 \| OpenGL ES >= 3.1"); recebe 4.6.0 NVIDIA. O Super Haxagon 3.9.1 rodou nas duas telas empilhadas (400x480) no modo de leitura e pelo anel do app (300 quadros sem cópia). Sem save state: `retro_serialize_size` devolve 0, apesar de o Core Info dizer `savestate = "true"`. Toque só por mouse ou pointer (`RETRO_DEVICE_MOUSE`/`POINTER`): o pointer o ReEmu responde desde 2026-12-13 (mouse sobre a imagem, Windows); sem teste com o core. O `retro_load_game` devolve `false` sem mensagem; o loader mostra uma própria. `config.toml` e `Emulator Files/` ficam na pasta de saves. Áudio desligado por padrão (`panda3ds_use_audio`, DSP `Null`). Sem Rewind (`n3ds`). | Áudio (o homebrew não gerou amostras nem com áudio ligado e DSP em HLE), toque, jogos comerciais e Linux x64 pendentes. |
| `parallel_dc_libretro` | Buildbot de 2026-12-12, versão `0.1 c8a2ec8` no probe (libretro/parallel-dc), GPLv2. Sistemas do Flycast (`dreamcast`, `naomi`, `atomiswave`); o Flycast segue o padrão pela ordem do catálogo. Pergunta `GET_PREFERRED_HW_RENDER`: pela opção do app `reemu_renderer`, OpenGL (padrão; pede `RETRO_HW_CONTEXT_OPENGL_CORE` 3.0 e o driver informou 4.6.0 NVIDIA), Vulkan (negociação v2, device criado no filho), Direct3D 11 (interface v2, `set_texture`) ou Direct3D 12 (interface v2, com fence). As quatro APIs e o renderizador por compute (`reicast_rendering_method=compute`, Vulkan e D3D12) passaram pelo anel do app com a validação do Vulkan ligada, sem erros, e com o mesmo quadro. Sem BIOS na pasta de sistema usa o BIOS reimplementado ("Did not load bios, using reios"). O MSR (CUE) rodou com imagem e som no `core-host --run` e pelo anel do app (600 quadros sem cópia, 562 com cor, 16,2 s contra 11,5 s do Flycast no mesmo teste, sem medir a causa). Save state serializa, mas não volta idêntico no teste ("diferente", como o Flycast). Conquistas mapeiam para Dreamcast como no Flycast. | Cenas 3D de jogo (o teste só passou da abertura em vídeo), NAOMI e Atomiswave, Linux x64 e tempo de partida pendentes. |
| `xemu_libretro` | Buildbot de 2026-12-13 (WizzardSK/xemu-libretro, revisão `5bf7ad7`; probe `xemu 0.8.136-53`), GPLv2. Plataforma `xbox`, que já estava na tabela (`.xiso`; `.iso` e `.xbe` só na pasta); o catálogo passou a mapear "Xbox" para `xbox`. Exige o boot ROM `xemu/mcpx_1.0.bin` e a BIOS flash `xemu/Complex_4627v1.03.bin` (o core aceita também `Complex_4627.bin`, e as duas na raiz de `system`): entraram como arquivos de sistema obrigatórios do Xbox em **Configurações → BIOS**, com os MD5 do `System.dat`. O HD (`xbox_hdd.qcow2`, com os saves e o xemu-dashboard) e a EEPROM o core cria em `<system>/xemu`; o cache de cada jogo fica em `xemu/cache`. `xemu_renderer` declara `vulkan` (1.3, negociação v1 com o `create_device` do core), e vai pela rota do filho (`VK_BY_DEFAULT_CORES`); `opengl` pede core 4.0 com contexto compartilhado. O core implementa save state (`ui/libretro-state.c`), ao contrário da documentação; sem teste no app. Testado com Burnout (XISO): anel do app em Vulkan e em OpenGL. |
| `vita3k_libretro` | Buildbot de 2026-12-13 (WizzardSK/vita3k-libretro, revisão `9e0f0fd`; probe `v0.2.1 4250`, upstream `66ddb35d6`), GPLv2+. Plataforma `psvita`, que já estava na tabela (`.vpk`; `.zip`, `.pkg` e `.bin` só na pasta); o catálogo passou a mapear "PlayStation Vita" para `psvita` (antes caía em `psx`). O firmware são três `.pup` separados pelo nome (a Sony publica todos como `PSP2UPDAT.PUP`): em **Configurações → BIOS**, `vita3k/PSVUPDAT.PUP` e `vita3k/preinst.pup` obrigatórios e `vita3k/font.pup` opcional, com os MD5 da 3.74 conferidos nas URLs oficiais; o core os instala no primeiro jogo. `vita3k_backend_renderer` declara `auto`, que segue o `GET_PREFERRED_HW_RENDER`: em Vulkan 1.1 vai pela rota do filho (`VK_BY_DEFAULT_CORES`) com o `create_device` do core; `OpenGL` pede core 4.4. Cartão de memória (`ux0`, saves em `ux0/user/00/savedata`) e caches em `<system>/vita3k`. Sem save state. Testado com o homebrew vitaSnake (GPL-3.0): anel do app em Vulkan e em OpenGL. |
| `rpcs3_libretro` | Buildbot de 2026-12-13 (WizzardSK/rpcs3-libretro, revisão `3705f6d`; Core Info `v0.0.43-20243`), GPLv2. Plataforma `ps3`, que a varredura já reconhecia (ISO de PS3 pelo conteúdo e pastas com `PS3_GAME/USRDIR/EBOOT.BIN`); o catálogo passou a mapear "PlayStation 3" para `ps3` (antes caía em `psx`). Exige o firmware `PS3UPDAT.PUP` em `system/rpcs3` (procurado também em `system` e `system/rpcs3/firmware`), instalado em `rpcs3/dev_flash` no primeiro jogo: entrou como arquivo de sistema obrigatório do PS3 em **Configurações → BIOS**. `rpcs3_renderer` declara `vulkan` (Vulkan 1.2, negociação v1, quadro por `set_image`); `opengl` pede core 4.6 a 3.3. Em Vulkan vai pela rota do filho (`VK_BY_DEFAULT_CORES`) e precisa da pilha de 8 MiB do `reemu-core-host`. HD do console, saves, cache e config em `<system>/rpcs3`. Sem save state. Testado com The Simpsons Game (ISO, BLUS30065): anel do app em Vulkan e em OpenGL. |
| `cemu_libretro` | Buildbot de 2026-12-13 (WizzardSK/cemu-libretro, revisão `290dd22`; Core Info `2.6`), MPL-2.0. Plataforma `wiiu`, que já estava na tabela (`.wud`, `.wux`, `.wua`, `.rpx`, `.iso`, `.elf`, `.tmd`). Discos criptografados precisam das chaves em `system/Cemu/keys.txt`: entrou como arquivo de sistema opcional do Wii U em **Configurações → BIOS** (o Core Info declara `firmware_count = 0`; `.wua`, `.rpx` e jogos instalados abrem sem). A opção `cemu_gpu_api` declara `Vulkan` como padrão (a documentação diz OpenGL; vale o código): o core pede `RETRO_HW_CONTEXT_VULKAN` 1.1 com a negociação v2 e vai para a rota Vulkan do filho (`VK_BY_DEFAULT_CORES`). Com `OpenGL`, pede OpenGL core 4.5 e cria no `context_reset`, na thread do frontend, o contexto compartilhado da thread da GPU, o que o driver NVIDIA aceita (ao contrário do PCEE2). Tekken Tag Tournament 2 (`.wux`, cópia da biblioteca do dono): `core-host --run` em OpenGL com 1198 quadros, 1041 com cor, 1280x720 e som; em Vulkan com 1145 quadros e som; pelo anel do app, em Vulkan, 900 quadros sem cópia, 800 com cor (logo da Namco na abertura). A memória do console fica em `<saves>/Cemu/mlc01`; config, cache de shaders e logs em `<system>/Cemu`. | Sem save state nem rewind (o Cemu não serializa). GamePad: o toque da tela do GamePad vem pelo pointer, que o ReEmu responde desde 2026-12-13 com o mouse sobre a imagem (Windows, vídeo nativo); sem teste num jogo. Layouts de tela pelas opções do core. Jogo além da abertura, saves no `mlc01` num jogo pelo app, `.wua`/`.rpx`, atualizações e DLC (`system/Cemu/titles`) e Linux x64 pendentes. [Libretro Docs](https://docs.libretro.com/library/cemu/) · [Core Info](https://github.com/libretro/libretro-core-info/blob/master/cemu_libretro.info) · [Código da revisão testada](https://github.com/WizzardSK/cemu-libretro/blob/290dd22/src/libretro/CemuLibretro.cpp) |
| `pcee2_libretro` | Buildbot de 2026-12-13, `PCEE2 v2.9.138` no probe (WizzardSK/pcee2-libretro, revisão `36de3ed`, PCSX2 `ab0b401`), GPLv3. Exige uma BIOS em `pcsx2/bios`, como o LRPS2 (`bios_required_for_core`). Renderizador pela opção do core `pcsx2_renderer`: `vulkan` (padrão), `parallel-gs`, `opengl` e `software`. Com `vulkan` ou sem a opção, vai para a rota Vulkan (`VK_BY_DEFAULT_CORES` em `emu-session`): o core cria o `VkDevice` no filho pela negociação v2. O Viewtiful Joe (CHD) rodou pelo anel do app (900 quadros sem cópia, 483 com cor), no `core-host --run` em Vulkan (1721 quadros, som e save state) e por software (804 quadros, 407 com cor). O PCSX2 põe `\\?\` em todo caminho absoluto no Windows e não abre `E:/...`: o loader troca `/` por `\` para este core (`native_content_path`). Memory cards em `<system>/pcsx2/memcards`, a pasta do LRPS2 (o ReEmu passa `pcsx2_memcard_folder=system` quando a opção não foi mudada; um cartão do PCSX2 copiado para lá abriu como `Formatted`); config e cache em `<system>/pcsx2`. paraLLEl-GS pelo anel do app: 900 quadros sem cópia, 467 com cor. Conquistas mapeiam para PlayStation 2. | OpenGL no Windows falha: a thread da GS cria um contexto WGL compartilhado com o do ReEmu, que está current na thread do frontend, e o driver NVIDIA recusa (`ERROR_INVALID_OPERATION`); a correção é no core. Linux x64, jogo além da abertura e memory card salvo num jogo pelo app pendentes. [Código da revisão testada](https://github.com/WizzardSK/pcee2-libretro/blob/36de3ed/pcee2-libretro/Libretro.cpp) |
| `play_libretro` | Buildbot de 2026-12-12, versão `0.77-20-gc15873b` no probe (jpd002/Play-), BSD-2-Clause pelo `License.txt` do projeto (o Core Info diz MIT). Experimental pelo Core Info, que recomenda o LRPS2 primeiro; o LRPS2 segue o padrão do PS2 pela ordem do catálogo. Pede `RETRO_HW_CONTEXT_OPENGL_CORE` 3.2 (o WGL cria 4.6) e roda sem BIOS (HLE). O Viewtiful Joe (CHD) rodou com imagem e som no `core-host --run` (1799 quadros, 1521 com cor) e pelo anel do app (900 quadros sem cópia, 656 com cor). Save state serializa (2,5 MB), mas não volta idêntico no teste ("diferente"). O Play! ignora os diretórios do libretro e grava `config.xml`, memory cards (`vfs/mc0`, `vfs/mc1`) e states em `Play Data Files` na pasta pessoal do usuário (Documentos no Windows); o ReEmu abre o filho deste core com uma pasta pessoal própria em `<saves>/play_libretro` (`USERPROFILE` no Windows, `XDG_CONFIG_HOME` no Linux). Conquistas mapeiam para PlayStation 2. | No Windows, quem moveu Documentos para um caminho fixo (OneDrive, outra unidade) continua com os saves em Documentos. Jogo além da abertura, memory card salvo e lido num jogo, Linux x64 e tempo de partida pendentes. [Código da revisão testada](https://github.com/jpd002/Play-/blob/c15873b/Source/ui_libretro/main_libretro.cpp) |
| `omicron_libretro` | **Integrado sem execução** (decisão do dono do projeto, 2026-12-12): só há pacote para Linux x64 e não havia Linux para testar. Buildbot de 2026-12-12 (pacote só com o `.so`), Apache-2.0, experimental pelo Core Info. Plataforma nova `omicron` (`.omicron`, cartuchos do omicron-player). Primeiro core marcado como só de Linux no catálogo (`LINUX_ONLY` em `core-catalog`): fora do Linux ele não aparece na lista de cores, o download recusa e a fumaça o pula. Pelo código do port (`omicron_libretro.c` e `ejava.c`), o `retro_load_game` devolve `false` sem `system/omicron/omicron.jar` (o omicron-player, gerado com `mvn clean package`; não vem no pacote) ou sem achar a JVM pelo `JAVA_HOME` ou pelo `/usr/bin/java`. O loader confere os dois antes, com mensagem, e o jar entrou na tabela de BIOS. Pede `RETRO_HW_CONTEXT_OPENGL` (compatibilidade, sem versão) com `debug_context`. | Tudo **não verificado**: contexto GL no Linux, imagem, áudio, controles, a JVM dentro do core-host e o encerramento. Sem save state nem opções (Core Info). [Core Info](https://github.com/libretro/libretro-core-info/blob/master/omicron_libretro.info) · [Código do port](https://github.com/msx80/Omicron/tree/master/libretro) |
| `thepowdertoy_libretro` | Buildbot de 2026-12-12, versão `92.5.336`, GPLv3. Plataforma nova `powdertoy` ("The Powder Toy"): pastas `Powder Toy`, `The Powder Toy`, `the_powder_toy`, `thepowdertoy` e `Physics Toy`, com `.cps` só dentro delas. O Core Info diz `hw_render = true` e pede OpenGL ≥ 3.0, mas o port desenha por software: com o rastreio ligado, não chama `SET_HW_RENDER`. Entra como core de software. O conteúdo é um save da simulação; um arquivo sem o cabeçalho `OPS1` (ou `fuC`/`PSv`, formatos antigos) faz o `GameSave` lançar uma exceção que o `retro_load_game` não captura, e o processo cai, então o loader recusa antes. Na fumaça, dois saves OPS1 sintéticos (BSON em bzip2): o vazio deixa o centro preto e o de `wallMap` todo de parede o pinta de cinza; save state aceito. Controle pelo RetroPad (código do port): analógico esquerdo move o cursor, L2 desenha, R2 apaga, Y é o botão do meio, L/R mudam o tamanho do pincel. | Rewind desligado: o estado é a simulação inteira salva e comprimida a cada chamada, de tamanho variável. Um save com o cabeçalho certo e o resto corrompido ainda derruba o core-host. Mouse e pointer (o ReEmu ainda não os repassa aos cores), teclado (atalhos do jogo, `SET_KEYBOARD_CALLBACK`), saves reais da comunidade, abertura sem conteúdo (o core aceita) e Linux x64 seguem sem teste. [Core Info](https://github.com/libretro/libretro-core-info/blob/master/thepowdertoy_libretro.info) · [Port libretro](https://github.com/libretro/ThePowderToy) |
| `doukutsu_rs_libretro` | Buildbot de 2026-12-12, versão `1.2.1` no probe (Core Info `1.2.0 - 0.101.0`; o título mostra doukutsu-rs `0.102.0`), MIT. Plataforma nova `cavestory` ("Cave Story"): pastas `Cave Story`, `cave_story`, `Cave Story (en)`, `doukutsu`, `doukutsu monogatari` e `doukutsu-rs`, com `.exe` só dentro delas; na pasta, só o `Doukutsu.exe` vira jogo (o `DoConfig.exe` e o `OrgView.exe` do freeware ficam de fora). Pede OpenGL core 2.1, que o ReEmu aceita. O core lê a pasta `data` ao lado do executável e extrai o resto do próprio `Doukutsu.exe`; sem a pasta ele abre numa tela de erro, então o loader recusa antes. O Cave Story freeware dos assets do buildbot ("Cave Story (En).zip") chegou à tela de título com música no ritmo real. O core conta o tempo pelo `SET_FRAME_TIME_CALLBACK`: no core-host sem `--paced` fica parado na abertura. | Sem save state (Core Info `savestate = false`). O item Quit do menu pede `RETRO_ENVIRONMENT_SHUTDOWN`, que o ReEmu ainda não atende (ver TASKS). O core grava um `imgui.ini` na pasta de trabalho do processo (apareceu na pasta do teste), fora das pastas de saves e de sistema. Outros ports do Cave Story (o Core Info diz que funcionam), abertura sem conteúdo (o core aceita), controles, saves e Linux x64 seguem sem teste. [Core Info](https://github.com/libretro/libretro-core-info/blob/master/doukutsu_rs_libretro.info) · [Port libretro](https://github.com/DrGlaucous/doukutsu-rs-libretro) |
| `vircon32_libretro` | Buildbot de 2026-12-12, versão `2026.10.25`, BSD-3-Clause. Plataforma `vircon32` da tabela (`.v32`). Pede OpenGL core 3.0, que o ReEmu aceita, e traz a BIOS padrão 1.2 embutida (um `Vircon32Bios.v32` na pasta de sistema a substitui). O cartucho só carrega no `context_reset`: um `.v32` inválido abriria só a BIOS, então o loader confere a assinatura `V32-CART` antes. O "Simple Tennis" do [libretro-content](https://github.com/libretro/libretro-content/tree/master/Vircon32) rodou com imagem, áudio e save state; o cartão de memória (`.memc`) fica na pasta de saves. Rewind desligado: o estado leva os 16 MiB de RAM e as texturas de 4 MiB do cartucho. | Abertura sem conteúdo (o core aceita) espera a etapa 4. Controles, netplay e Linux x64 seguem sem teste. [Libretro Docs](https://docs.libretro.com/library/vircon32/) · [Core Info](https://github.com/libretro/libretro-core-info/blob/master/vircon32_libretro.info) · [Código do core](https://github.com/vircon32/vircon32-libretro) |
| `np2kai_libretro`, `nekop2_libretro`, `quasi88_libretro`, `x1_libretro`, `geartowns_libretro` | Buildbot de 2026-12-03. Neko Project II kai `rev.22 1ea561c` e Neko Project II `0.86+` (MIT), QUASI88 `0.6.4 94ff9bb` (BSD-3-Clause e licença não comercial do MAME), X Millennium `0.60` (BSD) e Geartowns `1.0.12-14-g2ec896d` (GPLv3). A biblioteca reconhece os discos pelas pastas PC-98, PC-88, Sharp X1 e FM Towns, avulsos, em ZIP ou em 7z. Os binários do PC-98, do PC-88 e do X1 não abrem o ZIP inteiro, então o loader extrai deles o disco. O Geartowns recebe o ZIP como está. Na fumaça, o PC-98 e o X1 dão boot pelo setor de um D88 sintético, que pinta a tela e é comparado a um disco vazio. Os dois rodaram 900 quadros em D88 e ZIP com a BIOS interna do np2 e a IPL interna do X1. O QUASI88 rodou 300 quadros sem ROMs, parado em HALT. O Geartowns recusa abrir sem firmware e rodou 300 quadros com firmware sintético. O 7z passou no core-host nos quatro cores de disquete. Save state aceito no QUASI88, no X1 e no Geartowns. O np2kai e o nekop2 não serializam. O nekop2 e o x1 não informam o commit na versão e ficam sem aviso de atualização. | Firmware em **Configurações → BIOS**. No PC-98 é opcional (`np2kai/`). No PC-88 o QUASI88 exige `n88.rom` e `n88_0.rom` em `quasi88/`. No X1, a `IPLROM.X1` é opcional (`xmil/`). O FM Towns exige `FMT_SYS`, `FMT_DOS`, `FMT_FNT` e `FMT_DIC` em `geartowns/`. Pacote Linux x64 publicado. Pendentes: execução em Linux, discos reais com firmware real, HDI e CD-ROM do FM Towns, teclado, mouse, áudio audível e troca de disco. [NP2kai](https://github.com/libretro/NP2kai) · [QUASI88](https://github.com/libretro/quasi88-libretro) · [Geartowns](https://github.com/drhelius/Geartowns) |
| `retro8_libretro`, `numero_libretro`, `mu_libretro`, `pokket_libretro`, `tamalibretro_libretro`, `dingooemu_libretro`, `piece_libretro`, `spmp8000emu_libretro`, `native32emu_libretro`, `squirreljme_libretro`, `mojozork_libretro` | Buildbot de 2026-12-06. Retro8 `0.1b ddc06a1` (GPLv3), Numero `1.1 c0b07a3` (GPLv2), Mu `v1.3.3 afaeb15` (CC BY-NC 3.0, não comercial), Pokket `v1.24` (GPLv3), TamaLIBretro `ea8dd61` (GPLv2), DingooEmu `0.3.0`, SPMP8000Emu `1.0.0` e Native32Emu `1.4.0` (BSD-3-Clause), piece-emu `0.3` (MIT), SquirrelJME `0.3.1` (MPL-2.0) e MojoZork `0.3` (zlib). A biblioteca já reconhecia as pastas de todos os sistemas. Na fumaça: o Retro8 roda um `.p8` em texto com `cls(8)` contra `cls(0)`; o TamaLIBretro roda um programa sintético do E0C6S46 que acende o LCD inteiro contra um que o deixa apagado; o MojoZork roda uma história Z-machine v3 sintética com texto contra uma vazia; o Mu, com a ROM do Palm m515 (`REEMU_PALM_ROM_DIR`), instala um PDB vazio e chega ao launcher do Palm OS; Numero, Mu e Pokket recusam o conteúdo sem firmware; DingooEmu, piece-emu, SPMP8000Emu, Native32Emu e SquirrelJME recusam conteúdo inválido sem derrubar o processo (boot com `REEMU_DINGOO_GAME`, `REEMU_PIECE_PFI`, `REEMU_SPMP8000_GAME`, `REEMU_NATIVE32_GAME` e `REEMU_J2ME_JAR`). Save state ok no TamaLIBretro e no MojoZork, aceito no Mu; o Retro8 não serializa. O Retro8 lê o cartucho como string C: o loader passou a pôr um `\0` depois do conteúdo em memória, fora do `size`, como o `filestream_read_file` do RetroArch. | Firmware em **Configurações → BIOS**: o Numero precisa de `ti83se.rom`, `ti83plus.rom` ou `ti83.rom` (o Core Info as marca como opcionais, mas sem nenhuma o `retro_serialize` e o `retro_deinit` do core derrubam o processo; o loader recusa antes de carregar a DLL); o Mu exige `palmos41-en-m515.rom` no modelo padrão e grava `<conteúdo>-palmos41-en-m515.ram` ao lado do conteúdo ao fechar, como no RetroArch; o Pokket exige `pocketstation.bin` (o README diz que sem ela o conteúdo não carrega); o SquirrelJME procura a biblioteca de classes primeiro com a versão do core no nome e depois sem versão (`squirreljme-fast.jar`); o Core Info lista os nomes da 0.3.0. O TamaLIBretro copia o arquivo num buffer de 12 KiB sem conferir o tamanho: o loader recusa arquivo maior. O MojoZork chama `die()` fora do `setjmp` quando a história é inválida (ex.: objeto 0 na barra de status ao restaurar um save state) e derruba o processo; com uma história válida não acontece. O SquirrelJME 0.3.1 (NanoCoat) ainda não implementa `retro_reset` nem `retro_unload_game`. Pendentes: execução em Linux, jogos reais (DingooEmu, piece-emu, SPMP8000Emu, Native32Emu, SquirrelJME), boot do Numero e do Pokket com firmware, teclado e mouse para o Mu, o MojoZork e o SquirrelJME. [Retro8](https://github.com/libretro/retro8) · [Numero](https://github.com/nbarkhina/numero) · [Mu](https://github.com/libretro/Mu) · [Pokket](https://github.com/mentalfoundry/Pokket) · [TamaLIBretro](https://github.com/celerizer/tamalibretro) · [DingooEmu](https://github.com/AloysHF/DingooEmu) · [piece-emu](https://github.com/autch/piece-emu) · [SPMP8000Emu](https://github.com/AloysHF/SPMP8000Emu) · [Native32Emu](https://github.com/AloysHF/Native32Emu) · [SquirrelJME](https://github.com/SquirrelJME/SquirrelJME) · [MojoZork](https://github.com/icculus/mojozork) |
| `freechaf_libretro`, `emuscv_libretro`, `pd777_libretro`, `hyperscanemu_libretro`, `playdiaemu_libretro`, `flashem_libretro` | Buildbot de 2026-12-05. FreeChaF `1.0 76c7a84` (GPLv3), EmuSCV `0.15` (GPLv3+), PD777 `1.01.01` (MIT), HyperScanEmu `0.1.0` (BSD-3-Clause), PlaydiaEmu `0.1.0` (BSD-3-Clause) e FlashEm `0.7` (MIT, sem Core Info; licença e firmware do `flashem_libretro.info` do projeto). A biblioteca já reconhecia as pastas Channel F, Super Cassette Vision, Cassette Vision, HyperScan e Playdia; o V.Flash ganhou a pasta `vflash` (`.cue` e `.iso`). FreeChaF, PD777 e FlashEm não abrem ZIP: o loader extrai o cartucho do FreeChaF, o `.bin777` do PD777 com o `.ptn777` de mesmo nome ao lado (o core troca "bin777" por "ptn777" no caminho) e o CUE com as trilhas do FlashEm, que pede `block_extract`; a biblioteca usa o hash de dentro. EmuSCV, HyperScanEmu e PlaydiaEmu abrem o ZIP sozinhos. O `.ptn777` avulso deixou de entrar como jogo. Na fumaça: o FreeChaF roda um cartucho sintético que pinta a tela pelas portas de vídeo do F8, em BIN e ZIP, com a BIOS HLE e com a real; o EmuSCV, com a BIOS, roda um `.cart` sintético (cabeçalho e CRC-32 do formato do core) que enche a tela de blocos, em CART e ZIP; o PD777 troca o jogo embutido pelo código BIN777 de NOPs, toca um tom por um código que escreve no FLS, e no ZIP o PTN777 zerado apaga os caracteres; o PlaydiaEmu toca áudio XA de um disco sintético em BIN, CUE e ZIP, contra um disco em silêncio; HyperScanEmu e FlashEm recusam o conteúdo sem firmware (boot com `REEMU_HYPERSCAN_FIRMWARE_DIR` e `REEMU_VFLASH_BIOS_DIR` mais um disco real). Save state aceito no FreeChaF, no EmuSCV e no PlaydiaEmu; o PD777 não serializa. Só o FreeChaF informa o commit (aviso de atualização por `libretro/FreeChaF`). | Firmware em **Configurações → BIOS**: as três ROMs do Channel F são opcionais (sem a sl31253 ou a sl31254 o FreeChaF usa uma BIOS experimental; a sl90025 substitui a sl31253); o EmuSCV exige `upd7801g.s01`; o HyperScanEmu exige `hyperscanemu/spg290.bin` e `hyperscanemu/hyperscan.bin` (só tamanho); o FlashEm exige uma das boot ROMs `70004.bin` ou `vflash_us.bin` (`flashem/`). O PD777 só entrega áudio por `RETRO_ENVIRONMENT_SET_AUDIO_CALLBACK`, que o ReEmu passou a oferecer (uma chamada por quadro). Playdia e HyperScan com CUE e BIN na mesma pasta aparecem duas vezes na biblioteca (a trilha `.bin` também entra). Pendentes: execução em Linux, mídias reais e boot do HyperScan e do V.Flash com firmware. [FreeChaF](https://github.com/libretro/FreeChaF) · [EmuSCV](https://git.libretro.com/libretro/emuscv) · [PD777](https://github.com/W88DodPECuThLOl/PD777) · [HyperScanEmu](https://github.com/AloysHF/HyperScanEmu) · [PlaydiaEmu](https://github.com/AloysHF/PlaydiaEmu) · [FlashEm](https://github.com/WizzardSK/flashem-libretro) |
| `minivmac_libretro`, `theodore_libretro`, `virtualxt_libretro`, `x16emu_libretro`, `galaksija_libretro`, `m2000_libretro` | Buildbot de 2026-12-05. Mini vMac `b36` (GPLv2), Theodore `v3.2-9-g4d469ce` (GPLv3), VirtualXT `3.1.0` (zlib), x16emu `r50` (BSD 2-Clause), Galaksija `0.1` (domínio público) e M2000 `v0.9.3` (GPLv3). A biblioteca já reconhecia as pastas Mac 68k, Thomson MO/TO, PC/XT, Commander X16, Galaksija e P2000T. O Mini vMac anuncia ZIP e não abre o disco de dentro; o VirtualXT pede `block_extract` e também não abre ZIP: nos dois o loader extrai o disco, e a biblioteca usa o hash dele. O x16emu abre o ZIP sozinho. O Galaksija anuncia `.gal` com o ponto; a descoberta de cores tira o ponto. Na fumaça: o Mini vMac roda sem imagem sem a `MacII.ROM` e, com ela (`REEMU_MACII_ROM`), executa os blocos de boot de um disquete sintético em DSK e ZIP; o VirtualXT dá boot pelo setor de um disquete em IMG e ZIP; o x16emu recusa sem `x16/rom.bin` e, com a ROM da r49, roda um PRG em BASIC em PRG e ZIP; o Galaksija carrega um estado `.gal` com um programa que enche a tela; o M2000 carrega e executa uma fita `.cas` com programa BASIC. Galaksija e M2000 são medidos pela fração de pixels claros do quadro, porque o pixel central cai no vão entre os caracteres. O Theodore abre um FD vazio no menu do TO8; o cartucho de MO5 sintético não executou, então a execução de programa ficou sem verificar. Save state aceito no Theodore, no x16emu e no M2000; Mini vMac, VirtualXT e Galaksija não serializam. Só o Theodore informa o commit (aviso de atualização por `Zlika/theodore`). | Firmware em **Configurações → BIOS**: o Mini vMac exige `MacII.ROM` (MD5 do Core Info); o x16emu exige `x16/rom.bin` de uma versão do x16emu; as três ROMs do Galaksija (`galaksija/`) são opcionais. O ReEmu ainda não repassa teclado nem mouse aos cores (só RetroPad), o que limita o uso real dos seis. O VirtualXT abre também `.exe` e `.com` pelo FreeDOS embutido, mas leva uns 80 s para chegar ao programa; a biblioteca só cataloga `.img`. Pendentes: execução em Linux, mídias reais, teclado e mouse, áudio e troca de disco. [Mini vMac](https://docs.libretro.com/library/minivmac/) · [Theodore](https://github.com/Zlika/theodore) · [Galaksija](https://github.com/libretro/galaxy-libretro) · [M2000](https://github.com/p2000t/M2000) · [x16emu](https://github.com/X16Community/x16-emulator) |
| `vice_xvic_libretro`, `vice_xplus4_libretro`, `vice_xpet_libretro`, `vice_xcbm2_libretro`, `vice_xcbm5x0_libretro` | Buildbot de 2026-12-03, GPLv2. xvic, xplus4 e xpet na versão `3.10 9dba373`; xcbm2 e xcbm5x0 ainda na `3.8 67b1876`. A biblioteca reconhece as mídias pelas pastas VIC-20, Plus-4, PET, CBM-II e CBM-5x0. O VICE abre ZIP direto e o loader extrai PRG de 7z. A fumaça roda pelo autostart um programa BASIC que cobre a tela com vídeo reverso, em PRG e ZIP, e compara o pixel central com um programa de controle. Os 7z passaram no core-host. Os cinco rodaram sem ROMs externas. Save state aceito em todos, menos no xpet, que não serializa nesta versão. | Pacote Linux x64 publicado. Execução em Linux, disquetes e fitas reais, cartuchos, teclado físico, joystick, troca de disco e abertura sem conteúdo pendentes. [Documentação do VICE](https://docs.libretro.com/library/vice/) · [Código upstream](https://github.com/libretro/vice-libretro) |
| `coolbaremu_libretro` | Buildbot de 2026-12-01, versão `0.2.0`, BSD-3-Clause. A biblioteca classifica CBE avulsos, em ZIP ou 7z, pela pasta Coolbar. O core recebe um caminho de arquivo e roda sem BIOS. Para títulos com recursos externos, mantenha-os ao lado do CBE avulso. A fumaça em CBE e ZIP usa um programa sintético que pinta um pixel e encerra, verifica o save state e testa a rejeição de um arquivo truncado. A abertura em 7z também passou no core-host. | Pacote Linux x64 publicado. Execução em Linux, títulos reais, toque, controles, áudio audível e rotação automática seguem pendentes. [Libretro Docs](https://docs.libretro.com/library/coolbaremu/) · [Carregador do projeto](https://github.com/AloysHF/CoolbarEmu/blob/f747c2233bb15216cfd6dbc480a794595e897707/crates/coolbaremu-libretro/src/libretro/api.rs) |
| `bk_libretro` | Buildbot de 2026-12-01, versão `v1.0 92042a7`, HPND. O binário anuncia BIN, IMG, DSK e BKD. Esses arquivos, avulsos ou compactados, entram em **Elektronika BK** pela pasta. A fumaça com firmware sintético confere a rejeição sem firmware, executa um programa PDP-11 em BIN e ZIP e verifica o save state. A rodada manual também executou o programa em 7z e confirmou o encaminhamento de BKD avulso e em 7z como disco. | Importe o firmware do modelo em **Configurações → BIOS → Elektronika BK**. O BK-0010 padrão exige `MONIT10.ROM` e `FOCAL10.ROM`. Para abrir disquetes, selecione um modelo com FDD nas configurações do core e importe as ROMs correspondentes. Execução em Linux, boot de disquetes com firmware real, teclado, RetroPad e áudio audível seguem pendentes. [Documentação do core](https://docs.libretro.com/library/bk/) · [Código da revisão testada](https://github.com/libretro/bk-emulator/blob/92042a753289cedf05e7e6bd8e75849f83e48966/libretro.c) |
| `bbkemu_libretro` | Buildbot de 2026-12-01, versão `0.1.0`, GPLv3+. Jogos `.gam` em pastas BBK, avulsos ou compactados. O core carrega por caminho e exige o par `8.BIN` e `E.BIN` em `system/bbkemu/a4980/` ou `system/bbkemu/a4988/`, de acordo com a opção de modelo. A fumaça Windows com programa próprio e firmware sintético confere a rejeição sem firmware e testa vídeo, saída de amostras de áudio e aceite de save state em GAM e ZIP. A rodada manual no core-host abriu também um 7z misto. | Na revisão testada, o save state foi aceito e a serialização posterior gerou bytes diferentes. O pacote Linux x64 está publicado. Execução em Linux, jogos com firmware real, controles, áudio audível e persistência continuam pendentes. [Firmware no código upstream](https://github.com/AloysHF/BBKEmu/blob/f478c3d829059ef6d3c27c812da4abf5826abe1b/crates/bbkemu-core/src/firmware.rs) · [Buildbot Windows x64](https://buildbot.libretro.com/nightly/windows/x86_64/latest/) |
| `b2_libretro` | Buildbot de 2026-11-29, versão `v0.4`, GPLv3. No app passaram instalação, varredura e abertura de SSD, DSD, ZIP e 7z, sem BIOS externa. ZIP e 7z abriram um disquete com `[DEMO]` no nome interno e executaram o programa BASIC por CHAIN. O core-host confirmou vídeo e áudio. | A versão testada está sem save states. O pacote Linux x64 está publicado. Execução em Linux, BBC Master, controle interativo, teclado físico, troca de disco e abertura sem conteúdo seguem pendentes. [Documentação do b2](https://docs.libretro.com/library/b2/) |
| `applewin_libretro` | Buildbot de 2026-11-29, versão `1.32.1.0`, GPLv2. No app passaram instalação pelo catálogo, varredura e abertura de DSK, DO, PO, ZIP, 7z e M3U pela biblioteca Apple II, sem BIOS externa. Um disquete próprio produziu vídeo e áudio audível no core-host. Na interface, o botão A do RetroPad mudou a cor do programa de teste, e o save state restaurou essa cor após fechar e reabrir. A fumaça detectou diferenças na serialização após restaurar. | O scan identifica WOZ pela extensão. Para extensões compartilhadas como DSK, use uma pasta Apple II, inclusive para arquivos compactados. Linux, teclado físico, escrita em disquete, outros formatos, troca de mídia e execução sem conteúdo seguem pendentes. [Documentação do AppleWin](https://docs.libretro.com/library/applewin/) |
| `rust_dos_libretro` | Buildbot de 2026-11-29, versão `1.9.4`, GPLv2+. A fumaça instala o core e executa um programa próprio em COM, ZIP e DOSZ pelo core-host. Um BAT que chama o COM na mesma pasta também passou. Cada formato produziu 180 quadros e áudio audível com pasta de sistema vazia. No app passaram instalação, scan, abertura dos três formatos pela biblioteca DOS e aceite do save state após fechar e reabrir. Na fumaça, a segunda serialização gera bytes diferentes. | Programa avulso com espaços no nome abriu no prompt em vez de iniciar. Use um executável com nome sem espaços, avulso ou dentro de ZIP/DOSZ. A execução em Linux, o teclado, outros formatos e a abertura sem conteúdo seguem no backlog. [Port Libretro](https://github.com/dividebysandwich/rust-dos/blob/v1.9.4/libretro/README.md) · [Código de abertura de executável](https://github.com/dividebysandwich/rust-dos/blob/v1.9.4/libretro/src/content.rs#L350-L360) |
| `geolith_libretro` | A DLL `0.5.0` (`9f2f24de`) abriu três cartuchos `.neo` convertidos localmente e o Neo Geo CD do 240p Test Suite em CUE e em CHD v5. Rodaram 1.800 quadros por execução, com áudio audível e save state restaurado. O teste do catálogo também passou com um cartucho e o CD empacotados em ZIP. O NeoCD mantém a prioridade para discos. | Testar Linux, controle interativo, modos alternativos de BIOS e persistência após reabrir. [Geolith](https://docs.libretro.com/library/geolith/) · [240p Test Suite](https://artemiourbina.itch.io/240p-test-suite) |
| `fbalpha2012_neogeo_libretro` | A DLL `v0.2.97.29` (`e092097`) abriu cinco ZIPs Neo Geo pela rota Arcade. Cada jogo rodou 1.800 quadros, com áudio audível. Dois passaram a comparação do save state após restauração. Nos outros três o core aceitou a restauração, mas o estado serializado ficou diferente. Três ZIPs de outro conjunto foram recusados por ROMs ausentes. Em um teste isolado, o jogo só abriu com `neogeo.zip` ao lado. A fumaça aceita `REEMU_FBA_NEOGEO_ROM` e exige um conjunto que passe também na comparação de estado. | Pacote Linux x64 publicado. Execução em Linux, controle interativo e validação funcional dos três save states divergentes seguem pendentes. [Metadados oficiais do core](https://github.com/libretro/libretro-core-info/blob/master/fbalpha2012_neogeo_libretro.info) |
| `dolphin_libretro` | GameCube integrado inicialmente ao catálogo com OpenGL e instalação dos arquivos `Sys`. A validação interativa do piloto segue no [plano Dolphin](25-dolphin-libretro.md). | Pacote Linux x64 publicado. Validação em Linux e integração do Wii pendentes. |
| `fbalpha2012_cps1_libretro` | A DLL `v0.2.97.28` abre os ZIPs de CPS-1 pela rota Arcade, com o arquivo inteiro e o nome original. Cinco conjuntos locais rodaram 1.800 quadros de 384×224 e restauraram save states com a pasta de sistema vazia. Houve áudio audível em três títulos. Quatro outros ZIPs da biblioteca foram recusados. A seleção automática preserva a ordem dos outros candidatos Arcade que também aceitam ZIP. | Pacote Linux x64 publicado. Execução em Linux e teste interativo de controle pendentes. [Documentação oficial e versão do romset](https://docs.libretro.com/library/fbalpha2012_cps1/) |
| `fbalpha2012_cps2_libretro` | A DLL `v0.2.97.28` abre ZIPs do CP System II pela rota Arcade. Cinco conjuntos locais rodaram 1.800 quadros de 384×224 e restauraram save states usando o ZIP original e uma pasta de sistema vazia. Os cinco enviaram amostras de áudio e três emitiram amostras audíveis nesse intervalo. A fumaça aceita `REEMU_CPS2_ROM` para repetir a execução com um conjunto compatível. | Pacote Linux x64 publicado. Execução em Linux e teste interativo de controle pendentes. [Documentação oficial](https://docs.libretro.com/library/fbalpha2012_cps2/) |
| `fbalpha2012_cps3_libretro` | A DLL `v0.2.97.29` abriu seis conjuntos locais de CP System III em ZIP pela rota Arcade. Cada conjunto rodou 1.800 quadros de 384×224 com áudio audível e restauração de save state, usando uma pasta de sistema vazia. Um ZIP de Street Fighter III sem o arquivo com CRC `fb172a8e` foi recusado. Outra cópia local do jogo passou. A fumaça aceita `REEMU_CPS3_ROM`. | A DLL anuncia `.iso` e `.zip`. A validação cobriu ZIP no Windows x64. Teste interativo de controle, ISO e execução em Linux seguem pendentes. [Documentação oficial](https://docs.libretro.com/library/fbalpha2012_cps3/) |
| `amiarcadia_libretro` | Buildbot de 2026-11-26, versão `4.60`, licença não comercial. Programas de teste próprios abriram sem BIOS externa. No app, passaram instalação, varredura e abertura de Arcadia 2001 e Interton VC 4000 em `.bin`, e Elektor em `.tvc`, inclusive ZIP e 7z. O RetroPad A alterou a imagem no Arcadia e o estado foi restaurado após fechar e reabrir. A fumaça confirma vídeo, tom e restauração de estado com `.bin`, `.tvc` e ZIP. | Pacote Linux x64 publicado. Execução em Linux e integração dos arcades Zaccaria e Malzak ficam pendentes. [Documentação](https://docs.libretro.com/library/amiarcadia/) · [Código consultado](https://github.com/warmenhoven/amiarcadia/tree/8ca27c925833fe0021475155512c7f467924f647) |
| `bsnes-jg_libretro` | Buildbot de 2026-11-23, versão 2.1.0. Descoberta e probe pelo loader. A fumaça do catálogo rodou 180 quadros com imagem, áudio e restauração de save state. Teste adicional confirmou o botão B do RetroPad e a restauração de 2 KiB de SRAM após reabertura. | Pacote publicado. Validação em Linux e dos subsistemas Super Game Boy, BS-X e Sufami Turbo pendente. |
| `mesen-s_libretro` | Buildbot de 2026-11-23, versão 0.4.0. O core-host rodou 180 quadros com imagem, áudio e restauração de save state para `.sfc`, `.gb` e `.gbc` com modo Color obrigatório. Testes adicionais confirmaram o botão B do RetroPad, a restauração da SRAM após reabertura, o modo Super Game Boy com as duas revisões de firmware e a inicialização de Satellaview com `.bs` avulso e em ZIP. | Pacote publicado. Execução em Linux e validação de jogos comerciais de Satellaview pendentes. [Documentação oficial](https://docs.libretro.com/library/mesen-s/) |
| `mesen2_libretro` | Buildbot de 2026-11-23, versão 2.0.0 anunciada pela DLL. O core-host rodou 180 quadros com imagem, áudio e restauração de save state em cada cartucho de teste de NES, SNES, GB, GBC, GBA, PC Engine, SuperGrafx, Master System, Game Gear, WonderSwan e WonderSwan Color. O GBA abriu sem BIOS com a opção de iniciar direto no cartucho aplicada pelo ReEmu. FDS e PC Engine CD passaram com mídia sintética e também com programas homebrew usando firmware original. Super Game Boy 2 passou com firmware sintético e original. | Pacote Linux verificado como ELF64 x86-64 com os símbolos Libretro. Execução em Linux e boot de discos comerciais pendentes. [Documentação oficial](https://docs.libretro.com/library/mesen2/) |
| `DoubleCherryGB_libretro` | Buildbot de 2026-11-24, versão `v0.19.0 d432f97`. O core-host rodou `.gb`, `.gbc` em modo Color obrigatório e `.gbc` dentro de ZIP, com 180 quadros de 160×144, áudio e restauração de save state, usando pasta de BIOS vazia. O loader registrou o botão B do RetroPad e restaurou 8 KiB de SRAM em outro processo. A licença do catálogo vem do [arquivo da revisão da DLL](https://git.libretro.com/libretro/doublecherryGB-libretro/-/blob/d432f97/LICENSE). | Pacote publicado para Linux x64. Execução em Linux e multiplayer pelo cabo Link pendentes. [Projeto oficial](https://git.libretro.com/libretro/doublecherryGB-libretro) |
| `hatari_libretro` | Buildbot de 2026-11-24, versão `2.6.1-devel (Nov 24 2026)`. O core-host executou o setor de boot de um disquete Atari ST com EmuTOS 1.4 em `.st`, `.msa`, ZIP, 7z e lista `.m3u`, com 360 quadros de 320×200, áudio e restauração de estado. O aplicativo instalou o core, reconheceu e importou o firmware pelo MD5, abriu o disco ZIP pela biblioteca, acionou o teclado virtual por RetroPad X e restaurou um save state após reabrir o jogo. | Validação em Linux, teclado físico, troca de disco no menu do ReEmu e demais modelos/formatos pendentes. [Projeto oficial](https://github.com/libretro/hatari) · [Pacote Linux x64](https://buildbot.libretro.com/nightly/linux/x86_64/latest/) |
| `hatari2014_libretro` | Buildbot de 2026-11-24, versão `1.8 ab55c3e`. Testado no core-host com o mesmo EmuTOS em `.st`, `.msa`, ZIP, 7z e `.m3u`. O programa do disquete produziu a imagem esperada em 320×200, com áudio e restauração de estado. O core recusou o conteúdo sem `tos.img`. O app instalou a variante pelo catálogo e abriu o ZIP pela biblioteca após selecioná-la como core da plataforma. O save state foi restaurado depois de fechar e reabrir o jogo. Com Automático e os dois cores instalados, o ZIP abriu pelo Hatari atual. | Validação em Linux, teclado e joystick específicos da variante e troca de disco no menu do ReEmu pendentes. [Core Info](https://github.com/libretro/libretro-core-info/blob/master/hatari2014_libretro.info) |
| `hatarib_libretro` | Buildbot de 2026-11-24, versão `v1.1 5f05733`. O core-host executou o setor de boot em `.st`, `.msa`, ZIP, `.m3u` e `.m3u8` com EmuTOS embutido. Foram 360 quadros de 384×268, áudio e restauração de estado em cada formato. No app, passaram download, scan, abertura de ZIP sem BIOS externa, teclado virtual por RetroPad L1, save state após reabertura e seleção de STE em Configurações. | Validação em Linux, troca de disco pelo menu, boot sem conteúdo, teclado e mouse físicos e outros modelos e mídias pendentes. [Documentação do hatariB](https://docs.libretro.com/library/hatarib/) |
| `px68k_libretro` | Versão `0.15+ 3f4f542` do Buildbot. O core-host executou o setor de boot em XDF, DIM, ZIP e M3U com 359 quadros de 768×512, áudio e restauração de estado em cada formato. Um ZIP com dois discos e uma M3U com o nome da entrada interna também abriram o disco esperado. No app, passaram a instalação pelo catálogo, a importação de firmware renomeado por MD5, a abertura do ZIP pela biblioteca, o menu nativo com RetroPad L2 e a restauração de save state após reabrir o jogo. | Pacote publicado para Linux x64. A validação em Linux, a gravação em disquetes, o boot com HDF e a troca de disco pelo menu do ReEmu seguem pendentes. [Documentação do PX68k](https://docs.libretro.com/library/px68k/) |
| `dirksimple_libretro` | Buildbot de 2026-11-24, versão `0.3`. O core-host executou 120 quadros de 320×240 em OGV e DIRKSIMPLE com vídeo Theora sintético, áudio Vorbis e restauração do save state. No app, passaram download dos dados do Buildbot, scan, abertura pela biblioteca, botão A do RetroPad e restauração de estado após reabrir o jogo. | Pacote publicado para Linux x64. A rodada Linux e a validação com vídeos completos dos jogos ficam pendentes. [Documentação do DirkSimple](https://docs.libretro.com/library/dirksimple/) |
| `hypseushw_libretro` | Versão `0.2.0 (Hypseus Singe 3.0.2-libretro)`. O core-host abriu a mesma mídia de teste por framefile e ZIP, apresentou vídeo MPEG-2 em OpenGL e entregou amostras do áudio Vorbis. Na interface, passaram instalação, seleção pelo framefile com os dois cores LaserDisc instalados, RetroPad B, criação e reutilização do índice e abertura em CPU Fallback. A mídia usa um programa Z80 próprio e vídeo sintético. O loader retornou o erro do core ao faltar o `.m2v`. | Linux, Vulkan, Singe e jogos completos ficam pendentes. O core oferece persistência própria conforme o jogo. [Documentação do HypseusHW](https://docs.libretro.com/library/hypseushw/) |
| `openmsx_libretro` | Versão `21.0 9dcdb1ed14` do Buildbot. O core-host executou 450 quadros com vídeo, áudio e restauração de save state em cartucho MSX2 avulso e em ZIP Deflate, com C-BIOS embutido. No app, passaram instalação, scan, abertura do ZIP e restauração de save state após reabrir o jogo. Uma máquina C-BIOS de teste com drive e firmware sintético montou um DSK diretamente e por M3U. | Pacote Linux x64 publicado. Execução em Linux, boot com disquetes e firmware de máquinas reais, fitas, teclado físico e troca de disco pelo menu do ReEmu pendentes. [Documentação do openMSX](https://docs.libretro.com/library/openmsx/) |
| `jaxe_libretro` | Versão `1.0 c767afd` do Buildbot. A biblioteca agrupa `.ch8`, `.sc8`, `.xo8` e `.hc8` em **CHIP-8**. A fumaça rodou os quatro formatos avulsos e uma ROM em ZIP com vídeo, áudio e save state. O core-host também abriu uma ROM em 7z. No app, passaram instalação, abertura do ZIP, botão B do RetroPad, persistência dos flags em save RAM e restauração de save state após reabrir o jogo. O core usa renderização por software e dispensa BIOS externa. | Pacote Linux x64 publicado. A execução em Linux está no backlog. [Documentação do JAXE](https://docs.libretro.com/library/jaxe/) · [Extensões no código da revisão](https://git.libretro.com/libretro/jaxe/-/blob/c767afd785e01a15bcd575a2d93b737add82b675/src/libretro.c) |
| `ardens_libretro` | Versão `v0.25.13` do Buildbot. O core-host executou um programa AVR próprio como `.hex` e como pacote `.arduboy` com vídeo, áudio e save state. No app, passaram instalação, scan, abertura dos dois formatos, botão B do RetroPad, leitura do flash FX empacotado e restauração da EEPROM e do save state após reabrir. O scan reconhece `.arduboy` diretamente e `.hex` em pastas **Arduboy** ou **Arduboy FX**. O core dispensa BIOS externa. | Pacote Linux x64 publicado. Execução em Linux e gravação de dados no flash FX pendentes. [Documentação do Ardens](https://docs.libretro.com/library/ardens/) · [Código da revisão](https://github.com/tiberiusbrown/Ardens/blob/0af7b20e99fc98352c3f2eab8d76a50cbf6613d2/src/libretro_core/libretro_impl.cpp) |
| `arduous_libretro` | Versão `0.1.0` do Buildbot. A fumaça compartilha o programa AVR `.hex` do Ardens e verifica vídeo, áudio e restauração do save state. No app Windows, passaram instalação, botão B do RetroPad e restauração de EEPROM e save state após reabrir. O Arduous pode ser escolhido para `.hex`. Pacotes `.arduboy` abriram pelo Ardens mesmo com Arduous como padrão da plataforma. A EEPROM de 1 KiB fica em `saves/arduous_libretro`, separada do `.srm` do Ardens. Um `.srm` legado de 1 KiB foi reaproveitado no primeiro uso e preservado no caminho original. | Execução em Linux e sincronização da EEPROM do Arduous pendentes. [Documentação do Arduous](https://docs.libretro.com/library/arduous/) · [Código upstream](https://github.com/libretro/arduous/blob/831b83e67ad46e8c86b8165649ff81bc6fc6c157/src/libretro/libretro.cpp) |
| `uzem_libretro` | Versão `v2.0` do Buildbot. No app Windows, passaram instalação, importação e abertura de `.uze` avulso, ZIP e 7z sem BIOS externa. O teste confirmou restauração do save state e da EEPROM de 2 KiB após reabrir, além da montagem do cartão SD a partir de `system/uzem`. A fumaça com `REEMU_SMOKE_ONLY=uzem_libretro` e `REEMU_UZEM_ROM` verifica imagem, áudio e save state. | Pacote Linux x64 publicado. Execução em Linux no backlog. [Documentação do Uzem](https://docs.libretro.com/library/uzem/) · [Código upstream e licença MIT](https://github.com/libretro/libretro-uzem/blob/d991ee94547c8294abc1c4cb73d63116aa58b5bc/uzem_libretro.cpp) · [ROM de teste do Uzebox](https://github.com/Uzebox/uzebox/blob/ae1dc1d1d98f7205642bbbf88be4e801d1832676/tools/packrom/Test/arkanoid.uze) |
| `vaporspec_libretro` | Versão `1.0 11f6384` do Buildbot. No app Windows, passaram instalação, abertura de `.vaporbin` avulso, ZIP e 7z sem BIOS externa, botão B do RetroPad e restauração de save states após reabrir. A fumaça com `REEMU_SMOKE_ONLY=vaporspec_libretro` verifica o vídeo de 256 × 192 e a restauração do estado com uma ROM sintética. | A versão testada envia amostras silenciosas. O pacote Linux x64 está publicado e a execução ficou no backlog. [Documentação do VaporSpec](https://docs.libretro.com/library/vaporspec/) · [Código upstream](https://github.com/minkcv/vm/blob/11f63848a592644722ea1240b4b96785db9b009f/machine/libretro.c) |
| `gametank_libretro` | Versão `1.0.3 b9d0436` do Buildbot. No app Windows, passaram instalação, abertura de `.gtr` avulso, ZIP e 7z sem BIOS externa, RetroPad e restauração de save states após reabrir. Cartuchos de teste confirmaram a persistência local de `.xor` nos três formatos e de `.srm` de 32 KiB em um cartucho `SAVE`. O `.xor` usa o nome do arquivo da biblioteca. A fumaça `REEMU_SMOKE_ONLY=gametank_libretro` com `REEMU_GAMETANK_ROM` verifica vídeo, áudio e save state. | Pacote Linux x64 publicado. Execução em Linux no backlog. [Documentação do GameTank](https://docs.libretro.com/library/gametank/) · [Código upstream](https://github.com/SundownerSport/gametank-libretro/blob/b9d0436ba70786912e9ef2dda9b3b3ee8e1c3c13/src/libretro.cpp) |
| `sameduck_libretro` | Versão `0.13.6 040e19c` do Buildbot. No app Windows, passaram instalação sem BIOS externa, abertura de `.duck` e `.bin` avulsos, ZIP e 7z, botão B do RetroPad e restauração de save states após reabrir. O scan reconhece `.duck` diretamente e `.bin` em pastas Mega Duck ou Cougar Boy. O `.duck` tem prioridade quando ambos estão no mesmo arquivo compactado. A fumaça `REEMU_SMOKE_ONLY=sameduck_libretro` verifica vídeo, áudio e save state com um cartucho próprio. | A revisão testada expõe save states e retorna tamanho zero para SRAM de cartucho. Pacote Linux x64 publicado e validação em execução no backlog. [Documentação do SameDuck](https://docs.libretro.com/library/sameduck/) · [Código upstream](https://github.com/libretro/SameDuck/blob/040e19c379f00dae10afe0eb0c1b2b019b985bbe/libretro/libretro.c) |
| `gw_libretro` | Versão `1.6.3` do Buildbot. No app Windows, passaram instalação, abertura de `.mgw` avulso, ZIP e 7z, mapa de controles pelo Start e restauração dos 777 bytes de SRAM após reabrir. O core-host executa o primeiro quadro após restaurar a SRAM e usa a geometria do simulador para dimensionar o anel de vídeo. A fumaça `REEMU_SMOKE_ONLY=gw_libretro` com `REEMU_GW_ROM` verifica vídeo e envio de amostras de áudio. | Save states indisponíveis nesta versão. A sessão validada produziu amostras silenciosas. Pacote Linux x64 publicado e execução em backlog. [Documentação do GW](https://docs.libretro.com/library/gw/) · [Código upstream](https://github.com/libretro/gw-libretro/blob/dddc9d553f7503f17c3dfd1906bc94c07eff8515/src/libretro.c) |
| `81_libretro` | Versão `1.0a fa70949` do Buildbot. O core-host abriu `.p` avulso, ZIP e 7z com vídeo, áudio e save state. Na interface, passaram instalação, varredura, abertura de ZIP, teclado virtual via Select, restauração após reabrir e abertura de `.tzx` pelo EightyOne com Fuse instalado. A biblioteca reconhece `.p` pelo cabeçalho e `.t81` pela extensão. Uma fita `.tzx` avulsa ou compactada em uma pasta `ZX81` ou `Sinclair - ZX 81` entra em **Sinclair ZX81**. A página do jogo oferece o core do sistema identificado. | Na fita `.t81` gerada com o conversor oficial, a sessão abriu pela interface do Windows e falhou ao gravar o save state. Essa persistência, teclado físico e execução em Linux seguem pendentes. [Documentação do EightyOne](https://docs.libretro.com/library/eightyone/) · [Código da revisão](https://github.com/libretro/81-libretro/tree/fa7094910d040baa5fd8b11dbf6a1a618330ecd9) |

### Atari ST no Windows

O Hatari recebe o caminho do conteúdo. A biblioteca reconhece `.st` pelo
cabeçalho e tamanho, `.msa` e `.stx` pela extensão e usa a pasta da plataforma
para formatos compartilhados como `.ipf`, `.dim`, `.vhd`, `.ide`, `.gem` e
`.m3u`. A regra de `.st` mantém cartuchos Sufami Turbo em Super Nintendo.
Em ZIP e 7z, a seleção examina a entrada interna. O hatariB lê ZIP
diretamente e aceita listas `.m3u8` em pastas Atari ST. Para 7z, use
Hatari ou Hatari 2014. Nessas duas variantes, use uma imagem avulsa para
gravar no disquete, pois arquivos compactados são extraídos a um caminho
temporário.

Em **Configurações › BIOS**, o Atari ST lista `tos.img`. O scan reconhece o
MD5 do Atari TOS 1.02 US e o do `etos192us.img` da distribuição EmuTOS 1.4 de
192 KiB. A importação grava o arquivo como `tos.img`. O aviso de BIOS na
página do jogo consulta o core selecionado. O Hatari e o Hatari 2014
requerem TOS externo. O hatariB inicia com EmuTOS embutido e aceita o
arquivo externo quando presente. A fumaça usa `REEMU_HATARI_TOS` nas
duas primeiras variantes e uma pasta vazia para o hatariB.

O Hatari 2014 anuncia `ZIP`, mas a abertura direta do pacote testado iniciou
apenas o firmware. O loader extrai a entrada reconhecida antes de abrir essa
variante. A biblioteca usa a extensão interna de `.st`, `.msa` ou `.stx` na
escolha do core, e a descoberta normaliza as extensões anunciadas em maiúsculas.
[Core Info](https://github.com/libretro/libretro-core-info/blob/master/hatari_libretro.info) ·
[EmuTOS 1.4](https://sourceforge.net/projects/emutos/files/emutos/1.4/) ·
[Formato ST](https://github.com/hatari/hatari/blob/main/src/floppies/st.c).

O hatariB anuncia `ENDIAN_DEPENDENT` com um ponteiro para uma constante
em `SET_SERIALIZATION_QUIRKS`. Quando o valor das flags já corresponde à
resposta, o loader devolve sucesso sem escrever no ponteiro. Isso evita a
falha na inicialização e mantém a negociação de flags nos outros cores.
[Fonte do hatariB na revisão testada](https://github.com/bbbradsmith/hatariB/blob/5f05733fc21903dce7d978bd0d7aae445ffe1185/core/core.c) ·
[Contrato Libretro](https://raw.githubusercontent.com/libretro/libretro-common/master/include/libretro.h).

### Sharp X68000 no Windows

Instale o PX68k em **Configurações › Cores**. Em **Configurações › BIOS**,
importe o `iplrom.dat` e o `cgrom.dat`. O scan reconhece os arquivos pelo
MD5 e grava em `system/keropi`. A fumaça usa `REEMU_PX68K_BIOS_DIR`
apontando para uma pasta com esses dois arquivos. A rodada usou o IPL
original e a fonte de substituição baseada na Shinonome do WebX68k. O
loader também aceita as variantes de IPL e de fonte que o core procura.
[Lista de BIOS](https://docs.libretro.com/library/px68k/#bios) ·
[Firmware do WebX68k](https://github.com/uraraworks/WebX68k/blob/master/README.md)

A biblioteca distingue XDF pelo tamanho da imagem e DIM pelo cabeçalho e
mapa de trilhas. Para extensões compartilhadas como IMG, HDF e M3U, use
uma pasta da plataforma. Cada ZIP Sharp X68000 entra na biblioteca como
um único item, pois o próprio PX68k monta os discos do pacote. Uma M3U pode
apontar para uma entrada específica com `arquivo.zip#disquete.dim`.
Extraia arquivos 7z antes de jogar ou converta-os em ZIP.
[Carregamento no core](https://github.com/libretro/px68k-libretro/blob/3f4f542a39a89ca63c626326fa50c4f0ea5871d7/libretro.c) ·
[Leitura de disquetes pelo core](https://github.com/libretro/px68k-libretro/blob/3f4f542a39a89ca63c626326fa50c4f0ea5871d7/x68k/fdd.c)

### LaserDisc com DirkSimple no Windows

Instale **DirkSimple** em **Configurações › Cores**. O ReEmu baixa os
dados auxiliares do Buildbot para `system/DirkSimple` e preserva os arquivos
já presentes nessa pasta. Na primeira abertura de um jogo oficial cuja
pasta ainda não tenha o script, o ReEmu tenta instalar o pacote novamente.
Para Dragon's Lair e Cliff Hanger, adicione os seus vídeos `lair.ogv` e
`cliff.ogv` à biblioteca. Use Ogg Theora com áudio Vorbis. O core também
aceita os mesmos contêineres com a extensão `.dirksimple`. Os nomes são
interpretados até o primeiro ponto. [Dados auxiliares do Buildbot](https://buildbot.libretro.com/assets/system/) ·
[Instruções do mantenedor](https://github.com/icculus/DirkSimple#libretro-core)

Arquivos `.ogv` com outros nomes entram no scan em uma pasta `LaserDisc`.
Para um jogo com dados próprios, a pasta `system/DirkSimple/data/games/<id>`
deve conter `game.lua` ou `game.luac`. O loader usa mídia avulsa e a
biblioteca identifica esses vídeos por nome e tamanho. O relógio usa o
tempo entre quadros durante a partida. Ao iniciar, retomar da pausa ou
avançar quadros fora do loop em tempo real, o core recebe seu intervalo de
referência. [Código do core](https://github.com/icculus/DirkSimple/blob/main/dirksimple_libretro.c) ·
[Contrato `SET_FRAME_TIME_CALLBACK`](https://raw.githubusercontent.com/libretro/libretro-common/master/include/libretro.h)

Para rodar a fumaça do catálogo, gere um vídeo sintético como o do exemplo
abaixo e aponte `REEMU_DIRKSIMPLE_OGV` para esse arquivo. Use
`REEMU_SMOKE_ONLY=dirksimple_libretro` para testar só esse core. O teste
usa as duas extensões e confere se a imagem avançou para o segundo trecho,
se há PCM com amostras diferentes de zero e se o core restaura o estado.
[FFmpeg](https://www.ffmpeg.org/download.html)

```sh
ffmpeg -f lavfi -i 'color=c=cyan:s=320x240:r=30:d=1' \
  -f lavfi -i 'color=c=magenta:s=320x240:r=30:d=19' \
  -f lavfi -i 'sine=frequency=660:sample_rate=44100:duration=20' \
  -filter_complex '[0:v][1:v]concat=n=2:v=1:a=0[v]' -map '[v]' -map 2:a \
  -c:v libtheora -q:v 6 -c:a libvorbis reemu-smoke.ogv
```

### LaserDisc com HypseusHW no Windows

Instale **HypseusHW** em **Configurações › Cores** e adicione a pasta do
jogo à biblioteca mantendo a estrutura do Daphne. No exemplo, a primeira
linha de `lair.txt` é `../vldp/lair` e o primeiro registro de quadro pode
ser `0 video.m2v`. O áudio Vorbis usa o mesmo nome-base do vídeo.
[Estrutura do conteúdo](https://docs.libretro.com/library/hypseushw/#usage)

```text
Daphne/
  framefile/lair.txt
  roms/lair.zip
  vldp/lair/video.m2v
  vldp/lair/video.ogg
```

A biblioteca usa o framefile como entrada e preserva o caminho original
durante a abertura para o core encontrar os arquivos associados. Também
reconhece framefiles MPEG em `vldp/<jogo>/` e em pastas `.daphne`. O jogo
usa o core LaserDisc que aceita sua extensão, inclusive quando o padrão
da plataforma aponta para o outro core. O catálogo registra a rota
OpenGL validada no Windows. A opção **CPU Fallback** pertence ao próprio
core. A primeira abertura pode levar mais tempo enquanto o core indexa o
vídeo. O ReEmu apresenta a mensagem de erro de carga enviada pelo core.
[Código do core](https://github.com/Reznnate/hypseushw/blob/cb4de9f9b3e8264e71b25b5552dfa1e26121c636/libretro/lr_core.cpp) ·
[OpenGL 3.2 Core](https://registry.khronos.org/OpenGL/specs/gl/glspec32.core.pdf) ·
[Contrato Libretro](https://raw.githubusercontent.com/libretro/libretro-common/master/include/libretro.h)

A fumaça cria sua própria ROM de teste e a estrutura acima. Gere os dois
arquivos abaixo numa pasta, aponte `REEMU_HYPSEUS_MEDIA_DIR` para ela e
selecione `REEMU_SMOKE_ONLY=hypseushw_libretro`. O teste verifica abertura
por framefile e ZIP, cor do quadro e áudio. [FFmpeg](https://www.ffmpeg.org/download.html)

```sh
ffmpeg -f lavfi -i 'color=c=magenta:s=320x240:r=24000/1001:d=20' \
  -c:v mpeg2video -pix_fmt yuv420p -g 15 -f mpeg2video color.m2v
ffmpeg -f lavfi -i 'sine=frequency=660:sample_rate=44100:duration=20' \
  -ac 2 -c:a libvorbis color.ogg
```

### openMSX no Windows

Instale **openMSX** em **Configurações › Cores** e selecione-o no jogo ou
como core padrão de **MSX** em **Gerenciar biblioteca**. Use uma pasta
`MSX`, `MSX2`, `MSX2+` ou `MSX Turbo R` para reconhecer extensões ambíguas
como `.rom`, `.dsk` e `.cas`. Guarde um único jogo por ZIP, com compressão
Deflate. Mantenha a lista `.m3u` e os disquetes avulsos na estrutura usada por
seus caminhos relativos. [Formatos do core](https://docs.libretro.com/library/openmsx/#extensions)

O modelo padrão `C-BIOS_MSX2+` abre cartuchos sem firmware adicional. Abra
um cartucho com openMSX para que o ReEmu carregue as opções do core. Para
disquetes, selecione nessas opções uma máquina com drive, como a Philips
NMS 8250, e coloque as ROMs de sistema do modelo em `system/openmsx/share/systemroms`
na pasta de dados do ReEmu. O openMSX identifica esses arquivos pelo SHA-1.
[Requisitos do core](https://docs.libretro.com/library/openmsx/#bios) · [Guia de instalação](https://openmsx.org/manual/setup.html)

A fumaça cria o próprio cartucho Z80 e pode ser selecionada com
`REEMU_SMOKE_ONLY=openmsx_libretro`.

### Satellaview e Sufami Turbo no Windows

A biblioteca agrupa `.bs` e cartuchos `.st` válidos em Super Nintendo,
inclusive em ZIP e 7z. Arquivos `.st` passam pela assinatura e pelo
tamanho de cartucho Sufami Turbo para distinguir disquetes Atari ST.
Quando o jogo e a plataforma seguem a escolha automática, a seleção de
core prioriza o Snes9x e considera a extensão interna dos arquivos compactados.
No Mesen2, o loader repassa em memória os arquivos extraídos de `.bs`
e `.st` porque essas extensões não estão no override de conteúdo do core.
[Porta Libretro do MesenCE](https://github.com/libretro/MesenCE/blob/master/Libretro/libretro.cpp) ·
[Identificação no Snes9x](https://github.com/snes9xgit/snes9x/blob/master/libretro/libretro.cpp)

O homebrew `bs-demo-mpack.bs` abriu no Mesen2, Mesen-S e Snes9x, avulso
e em ZIP, com a edição traduzida DRM-Free de `BS-X.bin`. Foram produzidos
600 quadros, saída PCM e save states restauráveis. A captura do Mesen2
confirmou a tela de criação de personagem do BS-X.
[Homebrew de Krokodyl](https://github.com/Krokodyl/bsdemo-mpack) ·
[BIOS no System.dat](https://github.com/libretro/libretro-database/blob/master/dat/System.dat)

O cartucho sintético Sufami Turbo desenhou a tela vermelha do programa
no Mesen2 e no Snes9x, avulso e em ZIP, com restauração de save state.
O Mesen2 carrega o firmware como `SufamiTurbo.sfc` e o Snes9x usa
`STBIOS.bin`. Ambos os nomes estão na busca de BIOS. A associação de
dois cartuchos e os subsistemas do bsnes-jg seguem pendentes.
[Firmware no MesenCE](https://github.com/libretro/MesenCE/blob/master/Core/Shared/FirmwareHelper.h) ·
[Documentação oficial do Snes9x](https://docs.libretro.com/library/snes9x/)

### Mesen2 e Mesen-S

A fumaça do Mesen 2 roda FDS e PC Engine CD no core-host com dados
gerados em diretório temporário. O teste de FDS confere a cor desenhada
pelo firmware sintético e o aviso quando `disksys.rom` está ausente.
O teste de PC Engine CD confere a recusa sem firmware, a abertura de
`.cue` com trilha separada e a integridade de `syscard3.pce` após o
encerramento. Ambos validam vídeo, áudio e restauração de estado.
A matriz existente do CI inclui Windows e Linux. [Fumaça do catálogo](../../.github/workflows/catalog-smoke.yml)

No Windows x64, o exemplo FDS de Brad Smith rodou avulso e em `.zip`
com `disksys.rom` original. O exemplo Super CD-ROM² do HuC mostrou
`HELLO, WORLD` depois de receber Start com `syscard3.pce` original.
O core-host confirmou vídeo, saída PCM e restauração de save state.
Sem a BIOS de FDS, o core aceitava o disco e exibia uma tela verde
porque preenchia a ROM de BIOS com bytes zerados. O ReEmu agora pede
o arquivo de 8 KiB ao abrir `.fds`, inclusive dentro de arquivo
compactado. [Exemplo FDS](https://github.com/bbbradsmith/NES-ca65-example/tree/fds) ·
[Exemplo HuC](https://github.com/pce-devel/huc/tree/master/examples/asm/elmer/scd-bios-hello) ·
[Carregador FDS do MesenCE](https://github.com/libretro/MesenCE/blob/master/Core/NES/Mappers/FDS/Fds.cpp)

O Mesen2 usa a revisão Super Game Boy 2. Com `SGB2.sfc` na pasta de BIOS,
o carregamento normal do ReEmu abriu o cartucho compatível e produziu
quadros de 256 × 239. Com apenas `SGB1.sfc`, o carregamento comum abriu
como Game Boy, em 160 × 144. A tentativa isolada com `SGB1.sfc` pelo
subsistema de dois arquivos terminou com uma violação de acesso dentro
da DLL. O Mesen-S aceita `SGB1.sfc` ao desligar **Use SGB2** nas opções
do core. [Configuração padrão no MesenCE](https://github.com/libretro/MesenCE/blob/master/Core/Shared/SettingTypes.h) · [Carregamento de firmware no MesenCE](https://github.com/libretro/MesenCE/blob/master/Core/SNES/BaseCartridge.cpp) · [Opções do Mesen-S](https://docs.libretro.com/library/mesen-s/)

No Windows x64, Donkey Kong e Kirby's Dream Land 2 rodaram em `.zip` por
600 quadros a 256 × 239 com áudio. Os testes usaram `SGB2.sfc` no Mesen2
e as duas revisões no Mesen-S, com hashes conferidos no catálogo oficial.
Os dois jogos reproduziram os mesmos quadros após restaurar o save state.
Em Donkey Kong, acionar Start a partir do mesmo estado alterou a sequência
de quadros nas três combinações. A contagem de amostras de áudio após a
restauração variou em relação à execução contínua. [Hashes dos firmwares](https://github.com/libretro/libretro-database/blob/master/dat/System.dat)

A fumaça dos dois cores abre um cartucho GB com a marcação SGB e
`SGB2.sfc` sintético. Ela verifica a resolução de 256 × 239, a cor
produzida pelo firmware, áudio, restauração de save state e integridade
do firmware após a execução. [Fumaça do catálogo](../../.github/workflows/catalog-smoke.yml)

A sondagem isolada do Mesen 2 no Windows travava ao descarregar a DLL
após `retro_init` sem conteúdo. O modo `--probe` agora reutiliza a saída
de processo já usada pelo modo `--run` no Windows, com a DLL carregada
até o encerramento. [Inicialização e encerramento do core](https://github.com/libretro/MesenCE/blob/master/Libretro/libretro.cpp)

A ROM de fumaça de SNES agora inicializa os registradores de vídeo que
afetavam a cor de fundo, além de desligar HDMA e interrupções. Antes do
ajuste, a imagem do bsnes-jg aparecia preta de forma intermitente. Com a
ROM atualizada, as 12 aberturas independentes no Windows produziram
180 quadros com imagem, áudio e restauração de save state. [ROM de teste](../../crates/core-catalog/src/smoke_roms.rs#L119)

A auditoria inclui os cores já catalogados. Usar a lista atual como fonte de IDs
e registrar resultado por plataforma e versão, com teste de conteúdo e
recursos além do probe. [Catálogo do ReEmu](../../crates/core-catalog/src/catalog.rs)

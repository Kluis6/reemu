# TASKS — Progresso do ReEmu

O que está **em aberto**, alinhado com `docs/ai-context/`. O histórico
completo (como cada etapa foi feita, decisões, investigações, itens já
fechados) está em [`docs/historico.md`](docs/historico.md). Ao pedir pra uma
IA continuar o projeto, aponte pra este arquivo primeiro ("veja o TASKS.md e
continue da próxima tarefa em aberto").

**Status**: `todo` · `in-progress` · `blocked` · `done`

---

## Etapas (docs/ai-context/01 a 12)

| # | Etapa | Status |
| --- | --- | --- |
| 01 | Domain + DB (repositórios sqlx) | `done` |
| 02 | Core Loader Desktop (software + GL HW render, interop dma_buf) | `done` |
| 03 | Tauri Desktop Shell (surface nativa `wl_subsurface`) | `done` |
| 04 | Shader Chain + Decoração (slang 99,7% dos presets) | `done` |
| 05 | Input, Hotkeys, UI de Binding | `done` |
| 06 | Áudio (Dynamic Rate Control) | `done` |
| 07 | Frontend React (modo Xbox) | `done` |
| 08 | Save States e Save RAM | `done` |
| 09 | Scraping de Metadata (ScreenScraper) | `done` (MVP) |
| 10 | Catálogo e Download de Cores | `done` |
| 11 | Port Android | `todo`: adiado pelo usuário (2026-08-30); replanejado com foco em TV em 2026-12-20 ([doc 37](docs/ai-context/37-apps-de-tv-android-e-webos.md)) |
| 12 | Vulkan HW Render Fase 2 | `done`: Beetle PSX HW, flycast e mupen64plus_next (Linux 2026-09-25, Windows 2026-10-02), a fase C e o C3 (Vulkan no processo filho, Windows, 2026-10-11) |

Desktop (01–10) fechado. Detalhe de cada etapa: `docs/historico.md` ›
"Etapas de implementação" e o "Estado atual" de cada doc em
`docs/ai-context/`.

## Em aberto

### Levantamento de 2026-12

Avaliação completa e plano em [`docs/design/levantamento-2026-12.md`](docs/design/levantamento-2026-12.md)
(navegação por controle no padrão Xbox, arquitetura da informação, Fluent 2, desempenho,
segurança e dependências). Itens rápidos feitos em 2026-12-24 (§7 do documento).

- [x] `done` — **Cards por fileira na base 1280×720** (2026-12-24): 6 por fileira, como no Xbox
      (`CARD_W` = 168 com `BASE_W`; antes a conta usava 1366 e cabiam 5).
- [x] `done` — **Categoria Acessibilidade** (2026-12-24): tamanho da interface, alto contraste,
      reduzir movimento e volta ao início nas listas.
- [x] `done` — **Acessibilidade no primeiro acesso e aceleração opcional do direcional** nos
      menus. O direcional e o analógico esquerdo aceleram após quatro repetições.
- [x] `done` — **Escala da interface até 200%** no primeiro acesso e em Acessibilidade.
      A busca, os menus e as configurações se reorganizam em janelas pequenas.
- [ ] `todo` — Validar a escala de 200% com controle físico em TV e nos diálogos durante o jogo.
      No navegador, conferimos Acessibilidade, Mensagens e Shaders com margem simulada de 5%
      em português, inglês e espanhol, em 640×360 e 400×300 epx.
- [x] `done` — **Configurações em 6 grupos** (2026-12-24): `SETTINGS_GROUPS` em
      `layouts/settingsSections.tsx`; grades em `/settings/conta`, `/dispositivos` e `/jogos`.
- [x] `done` — **Configurações para baixo na barra lateral** (2026-12-24), entre o sino e a energia.
- [x] `done` — **`AppManifest::commands`:** registro único no desktop, permissões explícitas
      da janela local `main` e testes do registro e do escopo de acesso.
- [x] `done` — **Auditoria das dependências npm no CI** (2026-12-24): job `npm (pnpm audit)`,
      `--audit-level high`, workspace inteiro (app e site).
- [x] `done` — **Navegação** (2026-12-27): foco compartilhado pelo Fluent e Keyborg,
      projeção no `moveFocus` e seta Voltar conforme a entrada ativa.
- [x] `done` — **Desempenho da interface:** abertura da Início, foco e rolagem no
      navegador com controle simulado. [Roteiro e referência](docs/perf/README.md#medir-a-interface).
- [x] `done` — **React Compiler** no app desktop via Babel e Vite, com o runtime do React 19.
- [ ] `todo` — **Atualizar dependências** (só com autorização): lista do que há e do risco
      em §8 do documento.

### Jogos Externos de PC e Consolidação do Companion no ReEmu

Arquitetura, auditoria do que já existia no ReEmu vs. Alvanista Companion e plano completo em [`docs/design/external-games-integration.md`](docs/design/external-games-integration.md) (Fases 1 a 5 concluídas em 2026-12-14; registro completo e fontes em `docs/historico.md` › "Notas de progresso").

- [ ] `todo` - **Streaming opcional de jogos de PC (WebRTC + ViGEmBus)** - captura de janela/monitor para jogos externos de PC e injeção de controle virtual via driver ViGEmBus no Windows (mantido separado por depender de instalação de driver externo).

### TV e Transmissão (Google Chromecast / Google TV, Apple TV via Moonlight e Gamepad Híbrido)

Arquitetura, protocolos e plano completo em [`docs/ai-context/30-streaming-cast-appletv.md`](docs/ai-context/30-streaming-cast-appletv.md).

- [x] `done` — **Fase 1: Núcleo `crates/remote-play`, descoberta mDNS, Google Cast v2, servidor LAN (`/tv`, `/receiver`, `/gamepad`), host Moonlight (pareamento PIN, `/serverinfo`, `/applist`, `/appasset`, `/launch`, RTSP), gamepad híbrido no `emu-session`, integração `BackgroundRuntime` e Configurações › TV e Transmissão** (2026-11-29).
- [x] `done` - **Cliente LG webOS TV (`.ipk`) em `apps/webos`** - manifesto `appinfo.json`, ícones 80x80 e 130x130, interface 10-foot estilo ReEmu Desktop com capas cacheadas e hero/logo, auto-descoberta LAN (`/api/v1/ping`), streaming WebRTC H.264 HW 60 fps com fallback fMP4 MSE / JPEG, bloqueio de screensaver LG Luna, navegação Magic Remote / Voltar `461` / teclas coloridas / gamepad Bluetooth 125 Hz e empacotador `scripts/build-ipk.mjs` (2026-12-09).
- [ ] `todo` - **Fase 2: Validação em Apple TV real (Moonlight tvOS)** - calibrar transporte pós-RTSP (RTP H.264/HEVC com FEC Reed-Solomon, áudio Opus AES-CBC e canal de input ENet UDP porta `47999`).
- [ ] `todo` - **Fase 3: Publicação do Custom Web Receiver HTTPS no Google Cast Console** - registrar App ID público para Chromecasts clássicos sem navegador (o transporte WebRTC H.264 60 fps + fallback fMP4 MSE / MJPEG já está ativo em `/tv` e `apps/webos`).
- [x] `done` - **Fase 4: Multi-jogador remoto e QR Code** - alocação automática e reatribuição ao vivo de portas 1 a 4 entre controles PC + TV + Wi-Fi (com opção de reservar o Jogador 1 para o PC e mesclagem sem conflitos) e QR Codes vetoriais nativos com auto-pareamento `?pin=` em Configurações › TV e Transmissão (2026-12-09).

### Netplay (rollback entre dois ReEmus)

Dois ReEmus jogam um jogo de 8 ou 16 bits pela internet como se estivessem no
mesmo sofá: o ReEmu prevê o input do outro e, se errar, volta ao estado salvo e
re-simula sem vídeo nem áudio. O convite sai pelo Alvanista (API de parceiro) e a
partida vira um cartão "jogando com @fulano". Sete fases, cada uma um PR.
RFC: issue #113, aberta em 2026-12-04.

- [x] `done` — **Fase 1: harness de determinismo, frame headless e lista de cores verificados** (2026-12-04). O loader responde `GET_AUDIO_VIDEO_ENABLE` e roda frame sem vídeo nem áudio (só core de software; GL, Vulkan e Direct3D 11 recusam; o filtro fica no frontend, então segura também core que ignora o ambiente 47); `crates/core-loader-desktop/tests/netplay_harness.rs` prova, por core e com as duas portas apertadas, que um gêmeo que faz rollbacks (salva, joga com input previsto, restaura e re-simula em headless) termina igual a um gêmeo que não faz (B parte do estado de A depois do primeiro frame, como o convidado parte do estado do host), que a RAM volta igual em 50 pontos de salvar, avançar e restaurar, e que um rollback de 4 frames cabe em um tempo de frame; `core_catalog::netplay::NETPLAY_VERIFIED` lista o que passou: fceumm, mesen, snes9x, sameboy e vbam (este só com os botões que o GBA tem, 0x0dfd). Fora: gambatte, mgba e picodrive divergem nos gêmeos com rollback depois de um único restore; blastem passa com uma ROM e diverge com outra; genesis_plus_gx falha cedo em toda variação (estado do gamepad fora do savestate, `gamepad.c` sem save/load). Mega Drive segue sem core de netplay até um patch upstream.
- [x] `done` - **Fase 1b: rodada de relógio do harness e detecção de RTC** (2026-12-10). `verify_rtc_core` em `crates/core-loader-desktop/tests/netplay_harness.rs` gera ROMs sintéticas sem marcas de terceiros (`MBC3+TIMER` `0x10` no Game Boy e GPIO S-3511A `AXVE` no GBA), confirma por controle positivo que o segundo do RTC avança na RAM hasheada e roda fidelidade (50 pontos) e gêmeos com rollback e 2,5 s de diferença no relógio do sistema: o SameBoy passa inteiro (10.000 frames, 84 rollbacks, 166 hashes, 7 em janela re-simulada) com `sameboy_rtc=accurate`, enquanto no padrão `sync to system clock` lê `time(NULL)` ao vivo e diverge até na fidelidade de 8 frames quando vira o segundo civil; o VBA-M não oferece opção para desacoplar o S-3511A de `localtime(time(NULL))`, então passa na fidelidade de 8 frames dentro do mesmo segundo e diverge nos gêmeos defasados quando o jogo consulta o relógio, ficando coberto pela ressinc de estado. `library_scan::cartridge_has_rtc` (cabeçalho `0x0147` em `0x0f`/`0x10` no GB/GBC e lista curta de códigos de GBA, também dentro de `.zip`/`.7z`) e `core_catalog::netplay::core_is_single_port` preparam o aviso condicional do lobby.
- [x] `done` — **Fase 2: crate `netplay`**, o motor de rollback sem I/O (2026-12-03). `checksum`, `proto`, `input`, `ring`, `delay`, `drift`, `handshake` e `session` (com `handshake_flow` e `wire`): entra pacote e frame, sai ação; nenhum socket, relógio ou tokio. Anel de 16 estados, rollback de até 8 frames, atraso de input de 0 a 4 (automático até 3; o host decide e ecoa o pedido do convidado), janela de redundância de até 16 inputs ancorada no ack, checksum xxHash32 a cada 60 frames (300 para estado grande sem RAM do sistema), deriva com zona morta de 0,5 frame e teto de 2%, 5 s sem pacote é instável e 15 s encerram, o estado da ressinc tem 10 s para chegar e 3 ressincs em 60 s encerram. 56 testes unitários e 28 de simulação com dois pares e um link com perda, atraso, reordenação e apagões. Nada chama a crate ainda (fase 3).
- [x] `done` — **Fase 3: integração no filho, mensagens IPC e sinalização manual** (2026-12-05). O filho joga a partida: mensagens de netplay no `core-ipc`, `LoopbackLink` em `crates/netplay-link`, `NetplayHost` e o laço da partida no filho com as trancas (rewind desligado, cheats zerados, `SetCheats`, `RestoreState`, `SetCoreOption` e `InitAchievements` recusados, save state devolve `None`), a API de `emu-session` (`netplay_prepare`, `netplay_peer`, `netplay_start` e o resto), a proteção da SRAM do convidado, os testes de loopback com dois filhos reais e o modo de desenvolvimento atrás de `REEMU_NETPLAY_DEV` (código de conexão colado, cinco comandos Tauri em `netplay_dev.rs`). O RetroAchievements em hardcore ainda não é desligado pela partida.
- [x] `done` — **Fase 4: transporte entre máquinas** (PR 4, 2026-12-05), ainda com o código de conexão colado. STUN (RFC 5389/8489) e TURN sobre UDP (RFC 8656) escritos a partir das RFCs, candidatos locais (IPv6 e IPv4 pela rota da máquina) e refletidos, sonda de caminho (`Direct6`, `Direct4`, `Relay`; o host decide e o convidado segue), um certificado por partida e QUIC (`quinn`) com a impressão digital pinada, no lugar do loopback no filho. O modo dev lê `REEMU_NETPLAY_STUN`, `REEMU_NETPLAY_TURN_URLS`, `REEMU_NETPLAY_TURN_USER`, `REEMU_NETPLAY_TURN_PASS` e `REEMU_NETPLAY_RELAY_ONLY`; o filho lê `REEMU_NETPLAY_NO_V6` (teste). Medido pelo transporte real (QUIC) pelo endereço roteado da máquina, com core real (fceumm, 5 minutos): 0 desync, 0 paradas, 0 ressincs. O teste de campo entre duas casas (roteiro no `//!` de `netplay_dev.rs`) foi dado como concluído em 2026-12-07; os números por cenário não foram registrados.
- [ ] `todo` — **Fase 3b: harness dirigido pela crate `netplay`.** O harness passa a dirigir o rollback do gêmeo B com a própria crate (rollbacks sobrepostos, cadeia de até 8 frames headless, restore de estado salvo depois de frame headless), hoje feito por um laço próprio que só aproxima o motor.
- [x] `done`: **RetroAchievements durante a partida** (2026-12-09). O pai re-arma o RA em softcore antes de `netplay_prepare` e restaura o hardcore ao fim da partida (D207), sem duplicar sessões no GAS nem no Meu Log.
- [x] `done`: **Sinalização pelo Alvanista e cartão "jogando com @fulano"** (2026-12-09). Sessão, credencial TURN por partida, convite, aceite, candidatos e fim via `/api/partner/v1/netplay/*` e quadros SSE `netplay_*`, com vínculo `netplay_session_id` em `/api/partner/v1/play-sessions/sync`.
- [x] `done`: **Fase 5: processo pai** (2026-12-09): máquina de estados pura (`netplay/flow.rs`), cliente de sinalização (`netplay/alvanista.rs`), sink único com fan-out ao modo dev, comandos Tauri, interface (`RomDetail`, `NetplayLobby`, `NetplayGameCard`, `NetplayInviteDialog`, `NetplayHud`, travas no `PauseMenu`, `SettingsNetplay`) e i18n em pt-BR, en e es.
- [x] `done`: **Fase 6: docs** (2026-12-09) em [`docs/ai-context/33-netplay-rollback.md`](docs/ai-context/33-netplay-rollback.md), com ponteiro no doc 28, `TASKS.md`, `historico.md` e `decisoes.md`. Teste de campo entre duas máquinas com o servidor de produção segue pendente da subida de `feat/netplay-signaling`.
- [x] `done`: **Fase 7: oferta temporária de ROM** (2026-12-10, D199 e D207). Desligada por padrão (`netplayRomOfferDefault = false` em `SystemPrefs`, com chave direta no lobby + aviso de responsabilidade e botão `"Aceitar e receber para esta partida"` com barra de progresso no diálogo de convite). Transporte P2P/TURN TLS 1.3 via `Control::RequestRom` e `Control::Rom` limitado a 64 MiB (`MAX_ROM_OFFER_BYTES`, uma resposta por sessão, zero byte passando pelo Alvanista e zero BIOS transferida), verificação de CRC32/MD5/SHA-1 (com salto do cabeçalho iNES de 16 bytes), filho pré-jogo estacionado (`load_for_netplay_guest` + `netplay_attach_loaded` sem gravar `.srm`), pasta temporária `EphemeralRomDir` removida automaticamente ao encerrar a partida/descarregar/sair, sem registro em `RomsRepo` nem Cloud Save, mantendo RetroAchievements em softcore e o cartão `"Jogando online com"` no Alvanista.
- [x] `done`: **Fase 8: expansão de cores verificados e troca de controles P1/P2** (2026-12-10). Rodadas reais de `verify_core` certificam 9 novos cores em `NETPLAY_VERIFIED` (`snes9x2005_plus`, `snes9x2010`, `nestopia`, `quicknes`, `clownmdemu` em duas ROMs de Mega Drive, `gearsystem` para Master System/Game Gear/SG-1000, `stella2014` para Atari 2600, `vba_next` e `gpsp` para GBA, totalizando 14 cores); `NetplaySwapSides` / `Control::SwapSides` e `Control::SwapSidesReq` invertem P1 e P2 com autoridade no host num frame futuro determinístico, com indicador `P1`/`P2` no `NetplayHud`, botão `"Trocar controle"` no `PauseMenu` e toasts `sides_swapped_p1`/`sides_swapped_p2`.
- [x] `done`: **Fase 9: partidas marcadas** (2026-12-11). Co-op Party do Alvanista com lugar de jogo `reemu`, marcada e jogada entre dois ReEmus pela conta Alvanista. Parte Rust em `apps/desktop/src-tauri/src/parties/` (cliente das 12 rotas de `/api/partner/v1/parties`, estado, lançamento armado) e o `party_id` no netplay e no `sync` da sessão de jogo do host; comandos Tauri `party_list`, `party_board`, `party_create`, `party_get`, `party_reschedule`, `party_cancel`, `party_accept_invite`, `party_decline_invite`, `party_join`, `party_leave`, `party_accept_request`, `party_decline_request`, `party_set_rom`, `party_arm_launch` e `party_open_post`; eventos `party-invite`, `party-request` e `party-updated` (quadros SSE `party_invite`, `party_request` e `party_updated`). Interface: aba Partidas em Minha rede (`/rede?aba=partidas`), diálogo "Marcar partida" na página da ROM, convite, lembretes de 10 min e na hora, lobby já endereçado, "Encerrar partida" na pausa e o slide "Próxima partida" no Início. Depende do servidor do Alvanista, em produção desde a 2.243.0 (lugar `reemu` na 2.238.0); o guia `/help` completo volta com a publicação do ReEmu. Doc em [`docs/ai-context/34-partidas-marcadas.md`](docs/ai-context/34-partidas-marcadas.md). O teste ponta a ponta entre dois ReEmus é um roteiro manual no PR.
- [x] `done`: **Fase 10: expansão máxima do catálogo de netplay (41 cores verificados) e opções determinísticas automáticas** (2026-12-11). Varredura em ondas de `verify_core` (10.000 frames em duas portas, gêmeos com rollback, 50 pontos de fidelidade, orçamento de 4 frames e revalidação cruzada em múltiplas ROMs) certifica mais 27 cores em `NETPLAY_VERIFIED` (`fbneo` e `mame2003_plus` em Arcade/Neo Geo/CPS, `pcsx_rearmed` e `mednafen_psx` em PlayStation, `mednafen_pce_fast`, `mednafen_pce`, `mednafen_supergrafx` e `geargrafx` em PC Engine/SuperGrafx, `mesen2`, `mesen-s`, `bsnes_mercury_performance` e `bsnes2014_performance` em NES/SNES, `tgbdual` e `DoubleCherryGB` em cabo Link 2P de Game Boy/Color, `mednafen_gba` e `meteor` em GBA, `mednafen_wswan`, `mednafen_ngp`, `mednafen_lynx` e `gearlynx` em portáteis, `tia` em Atari 2600, `potator`, `sameduck`, `ardens`, `gametank`, `tamalibretro` e `uzem`). `NetplayVerified::forced_options` aplica opções determinísticas obrigatórias durante a partida (`sameboy_rtc=accurate` e `dcgb_rtc_use_system_clock=Off`, com avanço de 1 frame headless ao trocar opções e restauração automática ao encerrar), e `tgbdual_gblink_enable=enabled` passa a ser o padrão do ReEmu no TGB Dual.
- [x] `done`: **Fase 11: alinhamento de partidas marcadas em 17 sistemas e endurecimento assíncrono do filho** (2026-12-11). `PARTY_SYSTEMS` passa a espelhar os 17 sistemas de cartucho e arcade de `NetplaySystems` no Alvanista (`pcengine`, `supergrafx`, `arcade`, `lynx`, `wonderswan`, `ngp` e `supervision` somados aos 10 anteriores); `is_netplay_system_supported` bloqueia sistemas de disco óptico não certificados (`segacd`, `pcenginecd`, `neogeocd`, `disc`) mesmo em cores multi-sistema e `RomDetail` passa `romId` a `netplay_core_verified`; `ephemeral_rom_ext` e `offered_rom_size_ok` cobrem as novas extensões de cartucho e recusam romsets de arcade/planilhas `.cue`/`.m3u`; no processo filho, `NetplayPrepare` (com `manifest_for` fora do laço de quadros e resposta amarrada a `request_id`) e `NetplayPeer` (`connect_cancellable` com `CancelTrigger`) passam a rodar sem bloquear pedidos do pai, `NetplayHost::new_with_manifest` e `fetch_offered_rom` enviam `Control::Bye(Error)` em falhas pós-conexão e `EmuSession::netplay_pause` sincroniza por `SetPaused` + `PausedAck` durante a partida.
- [x] `done`: **Remoção da transferência temporária de ROM (`rom_offer`)** (2026-12-12). Desativa e remove `rom_offer` / `RequestRom` / `Control::Rom` / `EphemeralRomDir` / `EPHEMERAL_NETPLAY_ROM_ID` (`PROTOCOL_VERSION = 2`) para que cada jogador utilize sempre sua própria ROM local na biblioteca (`hasContent` obrigatório no cliente e no Alvanista), mantendo todo o restante do Netplay intacto (incluindo instalação automática do core ausente ao aceitar convite).

### Presets de shader do usuário

Salvar o shader e os ajustes como um preset com nome, num banco geral, e
aplicar em qualquer escopo (padrão, plataforma ou jogo) de qualquer core.
Plano e decisões em [`docs/ai-context/31-presets-de-shader.md`](docs/ai-context/31-presets-de-shader.md).

- [x] `done` — **Fases 1 a 4: banco, comandos, interface e sincronização** (2026-12-06). Preset por referência (`user:<id>` em `shader_presets`), aba "Meus presets", "Salvar como preset…" e "Salvar no preset" abaixo dos parâmetros, Renomear, Duplicar e Excluir (excluir mantém o visual de quem usava). Testado pelo dono no app em 2026-12-06.
- [x] `done` - **Menu de pausa:** escolher um preset salvo durante o jogo (2026-12-10).
- [x] `done` - **Fase 5 (opcional):** exportar e importar Simple Preset `.slangp` (`#reference`) (2026-12-10).

### Transmissão ao vivo pelo Alvanista

Seis PRs (1, 2, 2b, 3, 4 e 5). Detalhe e medidas: `docs/historico.md` › Notas de progresso (2026-12-05, 2026-12-07 e 2026-12-10). A função inteira, com os limites e o que não foi verificado: [`docs/ai-context/33-transmissao-ao-vivo-alvanista.md`](docs/ai-context/33-transmissao-ao-vivo-alvanista.md).

- [x] `done` — **PR 1: crate `crates/live-publish`**, o publicador WebRTC (WHIP) que recebe RTP pronto (H.264 e Opus) em portas locais e o envia ao servidor de mídia (2026-12-05). Nada no app a chama ainda.
- [x] `done` — **PR 2: captura e alimentador** (2026-12-05). A crate `crates/live-feed` encaixa o jogo em 1280x720 a 30 quadros, leva o som a 48 kHz e entrega os dois a um só processo FFmpeg, que devolve RTP às portas da crate do PR 1. O módulo `live` do app traz o cliente WHIP e a `Pipeline`; um gatilho de desenvolvimento, pela variável `REEMU_LIVE_DEV_WHIP_URL`, só vale em build de depuração (`cfg!(debug_assertions)`) e é ignorado no de lançamento. Medido ponta a ponta contra um servidor de teste local. Nada que um usuário alcance ainda.
- [x] `done` — **PR 2b: endurecimento antes da sessão** (2026-12-07). O publicador carimba cada pacote pelo tempo de mídia e conta os que carimbou pela hora de chegada; o codificador tem uma saída por trilha; o som segue a taxa que o jogo entrega quando ela foge da declarada; a partida pode ser cancelada, com prazo na resolução do nome e o prazo da primeira conexão cumprido pela `Pipeline`; o recurso WHIP é apagado quando a sessão é solta; o publicador pode ser trocado com o codificador rodando (`swap_publisher`), e o fechamento do publicador antigo durante a troca espera o resultado dela; o cliente WHIP fica atrás de um tipo; a conferência de codecs tem prazo e fica guardada. Medido contra um servidor de teste local, pelo gatilho de desenvolvimento (`REEMU_LIVE_DEV_WHIP_URL` e `REEMU_LIVE_DEV_SWAP_AFTER_SECS`), que só vale em build de depuração. Nada que um usuário alcance ainda.
- [x] `done` — **PR 3: sessão e permissão** (2026-12-07). A conexão com o Alvanista pede a permissão `live` e o perfil traz `entitlements.live`; o cliente das rotas de transmissão (`live/api.rs`) consulta o plano, abre, consulta a transmissão em andamento e encerra, e cada recusa vira um motivo com nome; a máquina de estados pura (`live/machine.rs`) decide as fases, os bloqueios locais e os do servidor e as causas de fim, troca o publicador nas mesmas portas, com o codificador rodando, na reconexão (janela de 30 s depois de uma queda) e na renovação da credencial (5 min antes do fim, nunca antes de 5 min de uso, e só por uma credencial que acabe depois da em uso), mantém um fim até alguém agir e termina quando a resposta traz outra transmissão; o condutor (`live/session.rs`) é o único dono da máquina, do codificador e da tentativa em curso, com uma geração e um cancelamento por tentativa, nunca larga uma partida e mostra na linha de diagnóstico os carimbados pela hora de chegada; os comandos `live_state`, `live_start`, `live_end` e `live_open_page`, o evento `live-state-changed` e os tipos gerados para a interface; descarregar o jogo e instalar uma atualização encerram a transmissão antes, e a saída do aplicativo a encerra com teto de 2 s, esperando o DELETE; e os resíduos do PR 2b (o DELETE quando um 201 vem com resposta recusada, a partida cancelada que não espera o DELETE, a proteção para recurso antigo e novo com a mesma URL, a janela de medida do som que é pulada em vez de zerar a sequência, os testes da desistência da troca, da falha ao iniciar o publicador novo e do cancelamento por fase). Nada que um usuário alcance ainda: a interface é do PR 4.
- [x] `done` — **PR 4: cartão, textos e documentação para o usuário** (2026-12-10). O cartão "Transmitir ao vivo" no painel do Meu Log, só com jogo aberto e com transmissão no perfil da conta, mostra o que o plano permite, o estado, o relógio (`h:mm:ss` de uma hora em diante), quem assiste e o motivo de cada fim, com um botão nos bloqueios que têm saída; a interface se inscreve no evento de estado antes de pedir o estado, o painel relê os fatos ao abrir, e gravar a preferência de check-in automático também relê; o foco fica no cartão a cada troca de fase, a linha de fase é anunciada, e um botão fica sem efeito por 600 ms depois do toque; um som e um aviso no começo, 30 s antes do corte (marcado pela hora do servidor) e no fim; os textos em português, inglês e espanhol; `REEMU_KEYRING_SERVICE`, só em build de depuração, separa o chaveiro de uma instância de teste; o documento `docs/ai-context/33-transmissao-ao-vivo-alvanista.md`. A ponta a ponta local, com um Alvanista de teste local e o servidor de teste local, rodou os cenários que o PR 3 deixou (renovação que o servidor não estende, reconexão depois de o servidor encerrar, sair pela bandeja com a transmissão no ar, conectar a conta com o painel aberto) e mais o corte por tempo, as recusas do servidor, os fechamentos e o custo no jogo. O relógio local adiantado e instalar uma atualização com a transmissão no ar ficaram de fora (linha do não verificado do PR 4). Fora do alcance de um usuário enquanto o Alvanista não ligar a transmissão.
- [x] `done` — **PR 5: decisões do cartão de transmissão** (2026-12-10). Depois de um fim que a própria pessoa causou (o botão "Encerrar" ou o prazo da bandeja), o cartão mostra o texto do fim e "Transmitir", e um toque consulta o plano e começa a transmissão se a resposta liberar, num prazo de 10 s (`START_INTENT_LIMIT`); um fim por falha segue com "Tentar de novo" e dois toques. O seletor de visibilidade do check-in do painel do Meu Log, em privado, é a última parada local do portão (`visibilityPrivate`), sem pedido ao servidor, com o botão "Ir à visibilidade" que leva o foco ao seletor; gravar a preferência só guarda na memória o que foi escrito no arquivo e relê o portão, e uma troca de verdade da visibilidade manda a sincronização da sessão na hora, em segundo plano. Com a janela na bandeja e a transmissão no ar (só pelo botão de minimizar, com "Minimizar para a bandeja" ligada), o jogo fica pausado e a transmissão segue; o sistema mostra uma notificação (`tauri-plugin-notification`, textos em português, inglês e espanhol pelo comando `live_set_notice_labels`), e passados 10 min (`BACKGROUND_LIMIT`, desarmado ao voltar) a transmissão é encerrada com `live/end`, a causa `backgroundTimeout`, o texto do fim no cartão e uma segunda notificação. O que a ponta a ponta local rodou está na entrada de 2026-12-10 "decisões do cartão (PR 5)" de `docs/historico.md`. O seletor só alcança um cartão que já existe num Alvanista que aplica a visibilidade enviada na sincronização; essa mudança do servidor estava em outro pull request, e uma versão do ReEmu com ela só deve sair depois de a mudança estar em produção.
- [x] `done` — **Primeira transmissão em produção** (2026-12-10). Com a conta do Edward, num build de depuração do PR 5, contra o Alvanista e o servidor de mídia de produção, atrás de um roteador doméstico, no Windows, com um jogo de NES: autorizar a permissão, conectar a conta, no ar 6 s depois do pedido, 20 min no ar, dois espectadores no pico e encerrar pelo botão (o servidor registrou o fim com o motivo `host`). Média de 2,2 Mbps (de 0,6 a 2,9, acompanhando a imagem) a 30 quadros por segundo; nenhum pacote faltando e nenhum envio recusado; o servidor pediu quadro-chave a cada 2 s o tempo todo. Não rodaram em produção: o corte por tempo, fechar o jogo no meio, a queda de rede de 10 s, o cartão privado, a página vista por quem assiste, os sons durante o jogo e a máquina de uma placa de vídeo só.
- [x] `decidido` — **Jogos desenhados pela GPU (cores 3D)** ficam fora da primeira versão.
- [ ] `todo` — **Não verificado do PR 1**: Linux fora do CI; se o servidor de produção corta quem assiste na troca de publicador como o servidor de teste (lá o leitor congela e precisa de sessão nova); se o `str0m` tenta primeiro um candidato remoto morto de prioridade maior no Linux; o provedor de criptografia usado fora do Windows (`rust-crypto`) contra um servidor de mídia real (a execução ponta a ponta foi só no Windows).
- [ ] `todo` — **Não verificado do PR 2**: a recusa de jogo desenhado pela placa de vídeo nunca encontrou um quadro de textura de verdade (nesta máquina todo core roda no processo filho e entrega quadros de CPU, então até um core 3D é transmitido; a recusa só tem teste de unidade), e precisa ser conferida numa máquina com uma placa de vídeo só antes que qualquer interface leia a marca; um jogo de console de 16 bits (nenhum core desses está instalado aqui, foram usados NES e PS1); a tela de jogo guiando o caminho do canvas (foi usado o mesmo comando, no mesmo ritmo); um número de quem assiste para conteúdo de muito movimento sem a perda do equipamento de teste; o que uma leitura bloqueada faz quando o endereço de rede da máquina some; Linux ou macOS fora do CI.
- [ ] `todo` — **Não verificado do PR 2b**: que a saída do aplicativo com uma transmissão da sessão no ar espera um DELETE do recurso que demora a responder (na ponta a ponta do PR 4 o DELETE saiu e foi respondido antes de o processo terminar, em 0,4 s; a resposta foi 404, que o cliente aceita, porque o Alvanista de teste local derruba o caminho ao receber o `live/end`); o que o servidor de produção faz numa troca de publicador (se fecha a sessão anterior quando chega a oferta nova, se mantém quem assiste, se dá URLs de recurso distintas por sessão); o atraso de partida do codificador Opus como deslocamento fixo entre as trilhas; a recusa de jogo desenhado pela placa de vídeo numa máquina de uma placa de vídeo só; Linux fora do CI; o ritmo real com que o som do jogo entra no anel; as duas medidas de distância entre imagem e som contra um servidor de produção; o fechamento guardado durante uma troca contra um servidor (só tem teste puro).
- [ ] `todo` — **Não verificado do PR 3**: contra o Alvanista de produção, tudo além de abrir, consultar e encerrar (o que o servidor faz numa troca de publicador e quando a credencial vence, a mesma conta em duas máquinas); a rota `live/end` não nomeia a transmissão, e um encerramento que o cliente parou de esperar pode chegar ao servidor depois de uma abertura mais nova da mesma conta (desde a versão 2.237.2 do Alvanista, um encerramento que chega ao servidor sempre é concluído lá, mesmo que o cliente desista; desde a 2.238.1, o servidor deixa em paz uma transmissão pedida depois de o encerramento chegar, comparando o relógio do banco com o do processo, então o que sobra é um desvio entre esses dois relógios; a correção completa é o cliente mandar o id da transmissão); os três comportamentos corrigidos no fim da parte rodaram contra um Alvanista de teste local na ponta a ponta do PR 4 (a resposta com outra transmissão; o piso da renovação, com uma credencial de 320 s, em que o segundo pedido saiu aos 300 s; a releitura que mantém o fim, fechando e reabrindo o painel depois de encerrar), e nenhum dos três rodou contra o servidor de produção; se o codificador filho sobrevive ao processo quando o teto da saída vence antes da parada local; se reiniciar depois de instalar uma atualização passa pelo caminho de saída do aplicativo; como o servidor de produção corta um publicador (fechando a sessão de mídia ou em silêncio) e se o derruba quando a credencial vence, e quanto o ReEmu demora para perceber uma queda de rede de verdade (com o servidor de teste local congelado, a reconexão começou aos 24 s); Linux e macOS fora do CI; a máquina de uma placa de vídeo só.
- [ ] `todo` — **Não verificado do PR 4**: o relógio local adiantado; instalar uma atualização com a transmissão no ar; uma queda de rede de verdade (a ponta a ponta congelou o servidor de teste local, e o Alvanista de teste local continuou respondendo); o caminho de vídeo por canvas na medida de custo no jogo; a troca do serviço do chaveiro num build de lançamento (a leitura da variável está atrás de `debug_assertions`, e os testes rodam em depuração); das correções feitas depois da revisão do PR, o relógio com horas e o nome do serviço real do chaveiro em outra caixa só têm testes automáticos (as outras rodaram no aplicativo numa segunda rodada curta: o cartão que acompanha a preferência de check-in automático, o foco que fica no cartão, a linha de fase e os 600 ms sem efeito depois de um toque); a linha de fase não foi ouvida num leitor de tela, e o foco não foi exercitado com um controle de verdade; a marca de jogo desenhado pela placa de vídeo numa máquina de uma placa só, agora que o cartão a mostra como bloqueio; contra o Alvanista de produção, tudo além de começar, ficar no ar e encerrar pelo botão; Linux e macOS fora do CI.
- [ ] `todo` — **Não verificado do PR 5**: a notificação na tela (foi confirmada pelo registro de notificações do Windows, não a olho), num build instalado com o nome do próprio aplicativo, o que um clique nela faz e a assistência de foco e a tela cheia; das correções feitas depois da revisão do PR, só duas têm só testes automáticos: o seletor como a última parada local e a preferência guardada na memória só depois de gravada; a bandeja e a notificação no Linux (a primeira compilação da dependência nova é a CI do PR) e no macOS; o foco movido ao seletor com um leitor de tela ou um controle; qualquer coisa contra o Alvanista de produção.
- [x] `done` - **O prazo do `live/end` é menor que a resposta do Alvanista de produção** (2026-12-11). Orçamento do `live/end` ampliado para 6 s (2 s na saída do aplicativo) em `live/session.rs`, e o pedido interno deixa de repassar o mesmo prazo ao `reqwest`: um eventual estouro passa sempre pelo `tokio::time::timeout` externo e é registrado como estouro de orçamento (`live/end passou do orçamento de ... ms`) em vez de `Refusal::Network`.
- [x] `done` - **A validade da credencial de envio medida contra a data da resposta do servidor** (2026-12-11). `Client::authed_json_with_server_date` extrai o cabeçalho HTTP `Date` (RFC 2822) em `StartAnswer.server_now`, e `live/machine.rs` + `live/session.rs` medem a validade restante contra `server_now` (com fallback para `now.utc` só se o cabeçalho faltar), evitando tanto renovações a cada 5 min com relógio local adiantado quanto renovações tardias com relógio atrasado.
- [ ] `todo` — **Duas medidas que o registro de 2026-12-05 pede e que nenhuma linha acompanhava**: o comportamento com uma entrada parada depois da mudança para uma saída do codificador por trilha; e se os pedidos de repetição do servidor reparam perda de verdade. As duas antes do dia público.
- [x] `done` - **Jogo europeu de GameCube roda 20% rápido com o core Dolphin** (2026-12-11). `DesktopCore::refresh_fps_from_av_info` passou a rodar ao fim de cada quadro quando `fps_from_av_info` está ativo (em vez de só dentro de `apply_geometry_update`, que retornava cedo quando o Dolphin voltava de 59,94 Hz para 50 Hz sem trocar a geometria), e o `reemu-core-host` notifica o pai com `ToParent::AvInfoChanged`.

### Jogar junto pela live

Um espectador da transmissão de um ReEmu pede um assento e joga o jogo do host com o próprio controle: o vídeo continua pela transmissão, e só o controle volta por um canal de dados. Este é o primeiro de cinco planos; o desenho e os planos do lado do Alvanista ficam fora deste repositório.

- [x] `done` - **Plano 1: crate `crates/live-seat`, o canal de controle** (2026-12-10). Canal de dados WebRTC (`str0m` 0.26, com os mesmos recursos de `live-publish`) que roda só por um relay TURN, com o `TurnClient` de `netplay-transport`: uma alocação por assento e um ChannelBind por candidato de relay remoto, pelo novo `TurnClient::channel_bind_on`. Negociação sem trickle: o convidado oferece e abre o canal `pad` (sem ordem, sem retransmissão), o host responde. `relay_only` mantém só candidatos de relay UDP com IP literal (no máximo 8) e zera `raddr` e `rport`. A mensagem de controle v2 tem 19 bytes em little-endian (versão 2, `seq` u32, botões do RetroPad u16, quatro eixos i16, dois gatilhos u16), sem campo de menu; o host guarda só `seq` mais novo e aceita no máximo 250 mensagens por segundo (rajada de meio segundo). `SeatHost`, `PendingGuest` e `SeatGuest`; o assento se fecha sozinho sem conexão em 15 s, com 10 s de silêncio (o convidado manda um sinal a cada 100 ms), com 4 h de duração, com o relay perdido, com o par fechando e com o fechamento local ou o descarte. O controle do host (`latest_pad()`, ou um `pad_reader()` no laço de quadros; o convidado manda por `sender()`) volta a `None` quando o convidado fica meio segundo calado, quando o host retoma o assento e depois de qualquer fim. D361: a credencial TURN do assento sai uma vez, com 4 h 10 min, e nunca é renovada (uma alocação TURN não troca de credencial, erro 441 da RFC 8656).
- [x] `done` - **Prova no navegador** (2026-12-10), pelo exemplo `crates/live-seat/examples/seat_proof.rs` e uma página: Chromium do Playwright com `iceTransportPolicy: "relay"` contra o TURN da Cloudflare. Passou: conectou em 360 ms; 1799 mensagens enviadas a 60 por segundo durante 30 s, 1799 aceitas, 0 velhas, 0 descartadas pelo limite de taxa, 0 malformadas; candidato de relay nos dois lados; RTT de 40 ms (navegador e host na mesma máquina, então não mede a distância real). Para repetir: carregar `REEMU_NETPLAY_TURN_URLS`, `REEMU_NETPLAY_TURN_USER` e `REEMU_NETPLAY_TURN_PASS`, rodar `cargo run -p live-seat --example seat_proof` e abrir o endereço que ele imprime.
- [x] `done` - **Plano 4: o host dentro do app** (2026-12-11). `deep_link.rs` instala trava de instancia unica por pasta de dados (`REEMU_DATA_DIR`, com handoff autenticado em `127.0.0.1` antes de abrir janela), registro `HKCU\Software\Classes\reemu` no Windows e parser estrito de `reemu://live/<uuid>/seat?mode=coop|takeover`. `live_seats/` publica `supported` e `ports` ao entrar no ar, recebe `live_seat_request` pelo stream SSE do Alvanista (`SCOPE_LIVE`), toca som discreto (`liveSeatRequest`), grava anel atomico de ate 3 copias de save+state por ROM antes de `POST .../ready`, abre `live_seat::SeatHost` sobre relay TURN, injeta `PadReader` nas portas `1..3` (coop) ou `0` com porta 0 local silenciada (takeover), relata `played_seconds` descontando pausas e restaura copias respeitando o modo Hardcore das conquistas (`LiveSeatsHostSection.tsx` no `PauseMenu` e resumo de assentos em `LiveBroadcastCard.tsx`).
- [x] `done` - **Plano 5: o convidado dentro do ReEmu** (2026-12-11). `LiveSeatDeepLinkDialog.tsx` confirma explicitamente qualquer abertura `reemu://` (e pede conexao/escopo `live` se faltar) antes de chamar `live_seat_guest_start`; `LiveSeatGuestScreen.tsx` (`/live-seat/:liveId`) reproduz a live por WHEP com SDP negociado via proxy Rust (`whep_exchange` / `whep_delete`, preservando a CSP estrita do WebView2) e envia o controle/teclado local da porta 0 pelo canal `live_seat::PendingGuest` / `SeatGuest`.
- [x] `done` - **Lado do Alvanista** (planos 2 e 3, no repositorio do Alvanista, 2026-12-11): servidor (`internal/liveseat`), interface (`LiveSeatsPanel`, encoder WebRTC `seatPad.ts`, projecao de `players` e `live_seat` nos cartoes do feed) e seed de `/help` (`seed-help-live-seats.mjs`).

### Voz (ligação 1:1 pelo Alvanista e LiveKit)

Ligação de voz 1:1 entre dois Gamers conectados (no chat de Mensagens e integrada às partidas de Netplay), com cancelamento de eco em dois canais de referência (som do jogo + voz recebida) pelo APM do WebRTC. Detalhes e medidas em `docs/historico.md` (entradas de 2026-12-11 e 2026-12-12).

- [x] `done` - **Tasks 1 a 3: crate `crates/voice-chat` e gancho de áudio em `audio-desktop`** (2026-12-12). SDK `livekit =0.13.0` (`rustls-tls-webpki-roots`, `+crt-static` em Windows MSVC e `clang-21` verificado por SHA-256 no Linux), `Framer` 48 kHz mono 10 ms, `ToMono48k`, `Reference` de 2 canais com `Aligner` por latência medida (`tap::game_output_latency_ms`), APM WebRTC (AEC3, NS, AGC2 e HPF), publicação Opus com DTX, `Ringer` e testes offline e ao vivo contra `livekit-server`.
- [x] `done` - **Tasks 4 e 5: módulo `voice` no Tauri, quadros SSE, escopo `voice` sob demanda e atalho `F7`** (2026-12-12). Cliente `/api/partner/v1/voice/*`, máquina de estados `VoiceState` movida por `voice_call_*` e `EngineEvent`, persistência de dispositivos em `voice.json` e `SystemAction::ToggleMicMute` (`F7` padrão, migrado por `seeded_hotkeys` e com supressão do caret browsing no WebView2).
- [x] `done` - **Tasks 6 e 7: interface, denúncia, integração com Netplay e ativação no `release.yml`** (2026-12-12). `useVoiceStore`, `CallButton` e `CallLine` em Mensagens, `IncomingCallDialog`, `CallBar`, `CallReportHost` (preservando o alvo da denúncia após o encerramento da chamada), `NetplayVoiceHud`, `PauseVoiceSection`, `AutoVoiceQuestion`, seletores de dispositivos em Configurações > Áudio, opção de voz automática em Configurações > Jogo online e `clang-21` fixado por SHA-256 na perna Linux do `release.yml`. Lado do Alvanista ativo em produção (`VOICE_CALLS_ENABLED=true`, `VOICE_ROOMS_ENABLED=true` e guias `/help` semeados).

### Conteúdo da comunidade (papéis de parede e fundos animados)

Um repositório ligado ao ReEmu onde a comunidade envia papéis de parede e fundos animados, e o app baixa os itens em Aparência › Papel de parede. Plano, limites do GitHub e decisões em [`docs/ai-context/35-conteudo-da-comunidade.md`](docs/ai-context/35-conteudo-da-comunidade.md).

- [x] `done` — **Decisões do dono do projeto** (2026-12-16): repositório `Kluis6/reemu-community`; os 6 fundos animados embutidos (`"1".."6"`) permanecem no instalador; licenças aceitas restritas a `CC0-1.0` e `CC-BY-4.0`; limites de `15 MiB` para imagem (PNG/WebP/AVIF) e `40 MiB` para vídeo (WebM com pôster de até `2 MiB`); item removido do `index.json` é apagado na hora se inativo ou mantido com `removed_from_index: true` enquanto ativo até o usuário trocar ou limpar o fundo.
- [ ] `todo` — **Fase 1, repositório (`Kluis6/reemu-community`):** pastas por tipo, `manifest.json` com esquema, CI de validação (formato, tipo real, limites, licença, nomes em pt-BR/en/es), geração do `index.json`, publicação da mídia em Release, modelos de PR e de pedido de remoção, `CODEOWNERS`. Enquanto o primeiro release não é publicado, o app trata HTTP 404 como catálogo em preparação.
- [x] `done` — **Fase 2, backend** (2026-12-16): `community_pack.rs` + integração em `appearance.rs`. Leitura e cache de 6 h do `index.json` com `ls-refs` (`crates/net/src/repo_version.rs`), validação estrita de `id`, licença, domínios HTTPS do GitHub, limites de tamanho em manifesto e streaming, assinatura binária (magic bytes de PNG, WebP, AVIF, JPEG e EBML WebM), `SHA-256` e troca atômica em `<dados>/appearance/community/<id>/`, serviço binário por IPC (CSP intacta) e testes com `wiremock`.
- [x] `done` — **Fase 3, galeria** (2026-12-16): botão "Galeria da comunidade" em Aparência › Plano de fundo (`SettingsAppearance.tsx`), diálogo `CommunityWallpapersDialog.tsx` no padrão do Modo Console (`useConsoleHubStyles`, `interactiveCard`, botão `Voltar`, `<SearchBox data-local-search="">`), reprodução `blob:` de imagem e vídeo em `AnimatedBackground.tsx` com revogação limpa de Object URLs, textos em `pt-BR`, `en` e `es` e testes Vitest.
- [x] `done` — **Fase 4, atualizações e remoção** (2026-12-16): aviso `"community-wallpaper-updates"` no sino e no badge de Configurações › Aparência (`usePackUpdates.ts` + `useSettingsBadges.ts`, pausado durante execução de jogo) e reconciliação de itens removidos do índice (exclusão imediata quando inativo e limpeza adiada quando ativo).
- [ ] `todo` — **Fase 5, validação:** baixar e aplicar no Windows contra o primeiro release publicado em `Kluis6/reemu-community`. Linux vai para "Testes em Linux x64".

### Steam Deck (compatibilidade e selo oficial)

O selo oficial (Verified) só existe para produtos publicados na Steam e
revisados pela Valve, e a Steam aceita software que não é jogo só em
categorias listadas, sem emulador. Plano, critérios e fontes em
[`docs/ai-context/36-steam-deck.md`](docs/ai-context/36-steam-deck.md).

- [ ] `blocked` — **0. Decisão do dono do projeto:** publicar na Steam (taxa de US$ 100, aceitação de emulador não garantida, revisão de conteúdo) ou distribuir só por Flatpak e GitHub, sem selo. Bloqueia as etapas 5 e 6.
- [ ] `todo` — **1. Auditoria em 1280×800 e 1280×720:** todas as telas do Modo Console nos temas claro e escuro; menor texto de 12 px (mínimo absoluto de 9 px, critério da Valve); nada cortado em 16:10.
- [ ] `todo` — **2. Tudo só pelo controle:** eliminar o que ainda exige mouse ou teclado físico (diálogos de arquivo, login no navegador, campos sem o `OnScreenKeyboard`); ícones de botão do Deck; conferir o controle no Game Mode pelo Steam Input.
- [ ] `todo` — **3. Pacote Flatpak:** manifesto, permissões (ROMs, cartão SD, controles, áudio, rede), publicação no Flathub ou em repositório próprio, entrada no Game Mode e atualização automática.
- [ ] `todo` — **4. Teste no Steam Deck (LCD e OLED):** Game Mode e Desktop Mode, suspender e retomar com jogo aberto, bateria com limite de fps, cartão SD, cores pesados, sem rede.
- [ ] `blocked` — **5. Publicação na Steam:** conta Steamworks, página da loja, depots Linux e Windows, revisão de build; opcional Steam Cloud e teclado do Steam. Depende da etapa 0.
- [ ] `blocked` — **6. Revisão de compatibilidade da Valve:** pedir pelo Steamworks, corrigir o que der Playable e pedir nova revisão. Depende das etapas 0 e 5.

### Apps para TV: Android TV / Google TV e loja da LG (webOS)

Backlog planejado em 2026-12-20. Foco em Android TV; o app nativo (emular na TV)
só começa depois dos spikes da fase 4 e da decisão 0.2. Opções e tradeoff,
responsividade, requisitos da LG, correções do doc 11 e fontes em
[`docs/ai-context/37-apps-de-tv-android-e-webos.md`](docs/ai-context/37-apps-de-tv-android-e-webos.md).
Mudança estrutural em core, Vulkan ou OpenGL (fases 4 e 5) exige aviso antes.

- [ ] `blocked` — **0.1 Decisão: caminho no Android.** Recomendação do doc 37: Moonlight e cliente de TV próprio pelo PC agora; app nativo depois, com portão de desempenho.
- [ ] `blocked` — **0.2 Decisão: distribuição do app nativo.** Google Play só aceita cores embutidos no App Bundle (baixar `.so` de fora é proibido); alternativas: Play Feature Delivery (não verificado para `.so`) ou APK por fora com o buildbot. Bloqueia a fase 5.
- [ ] `blocked` — **0.3 Decisão: loja da LG.** Publicar ou não; vendedor pessoa física ou empresa; responsável pela política de privacidade. Bloqueia a fase 2.
- [ ] `blocked` — **0.4 Decisão: aparelhos de referência.** Um Google TV de 2 GB, um de 4 GB e uma TV LG com webOS recente. Bloqueia 1.5, 2.3, 3.1 e a fase 4.
- [ ] `todo` — **1.1 Moonlight no Android TV:** validar pareamento, lista, vídeo, áudio e controle com o host do `remote-play` e documentar.
- [ ] `todo` — **1.2 Cliente de TV comum:** separar `apps/webos` em núcleo comum e adaptadores por plataforma (teclas, Voltar, descanso de tela, armazenamento), sem mudar o webOS.
- [ ] `todo` — **1.3 Casca Android TV do cliente:** `LEANBACK_LAUNCHER`, banner 320×180, `touchscreen`/`leanback`/`gamepad` não obrigatórios, `isGame`, Voltar segundo TV-DB, tela ligada no jogo, AAB 64 bits e 16 KB, `minSdk` ≤ 31, target ≥ 34; Kotlin simples ou Tauri (decidir no começo).
- [ ] `todo` — **1.4 Gamepad, D-pad e foco no WebView do Android TV** (Gamepad API no WebView não verificada; ponte por `InputDevice` se faltar).
- [ ] `todo` — **1.5 Responsividade do cliente no Android TV:** matriz da seção 5.3 do doc 37.
- [ ] `todo` — **1.6 Publicação do cliente na Play:** TV opt-in, capturas da TV, política de privacidade, instruções para a revisão (app depende de PC).
- [ ] `todo` — **2.1 Material atual da Seller Lounge:** self-checklist, modelo de UX scenario, regra do Voltar na tela de entrada, capturas, descrição e política de privacidade.
- [ ] `todo` — **2.2 Pendências do `apps/webos` para a loja:** splash 1920×1080 (não preta), ícone 400×400, `requiredACG` das chamadas Luna `tvpower` de descanso de tela (obrigatório a partir do webOS 27), Voltar, token do PC em texto no `localStorage`, botões ≥ 75×75 e texto ≥ 20 px em 1080p.
- [ ] `todo` — **2.3 Testes em TVs LG por versão** (4.x/Chromium 53, 22 e 25 ou 26) e self-checklist preenchido com os resultados.
- [ ] `todo` — **2.4 UX scenario e teste sem PC:** roteiro para o testador e forma de a LG testar o app que depende do PC (perguntar no 1:1 da Seller Lounge).
- [ ] `blocked` — **2.5 Cadastro, envio e aprovação na LG Apps:** regra de versão (cada atualização passa de novo pela LG). Depende de 0.3.
- [ ] `todo` — **3.1 Medir o viewport do WebView no Android TV** (CSS px e `devicePixelRatio` em 720p, 1080p e 4K).
- [ ] `todo` — **3.2 `ui-render.py` com `devicePixelRatio` e modo só D-pad.**
- [ ] `todo` — **3.3 Modo TV no `uiScale`** conforme a medição (zoom pela resolução física) e margem de 5% como padrão no Android TV.
- [ ] `todo` — **3.4 Auditoria de responsividade de todas as telas do app React** (960×540, 1280×720, 1920×1080, margem 0 e 5%, D-pad/gamepad/ponteiro, claro e escuro) com correções.
- [ ] `todo` — **3.5 Entrada sem teclado nem mouse:** teclado da TV em todo campo, nada que exija diálogo de arquivo ou navegador.
- [ ] `todo` — **3.6 Esconder no Android as telas só de PC** (`pc-game`, Jogos de PC e afins).
- [ ] `blocked` — **4.1 Spike: frontend no Tauri Android** (emulador de Android TV, backend falso). Depende de 0.1.
- [ ] `blocked` — **4.2 Spike: vídeo nativo (`SurfaceView`) junto do WebView do Tauri.** Depende de 0.1; exige aviso.
- [ ] `blocked` — **4.3 Spike: processo do core no Android** (`execve` proibido a partir do target 29: serviço em processo separado com JNI × core no mesmo processo). Depende de 0.1; exige aviso.
- [ ] `blocked` — **4.4 Spike: GPU (EGL/GLES e Vulkan), cores HW e shaders nos aparelhos de referência.** Depende de 0.1 e 0.4; exige aviso.
- [ ] `blocked` — **4.5 Spike: áudio AAudio/Oboe com o controle de taxa do doc 06.** Depende de 0.1.
- [ ] `blocked` — **4.6 Portão de desempenho por sistema nos aparelhos de referência.** Depende de 0.4.
- [ ] `blocked` — **5. App nativo MVP** (`core-loader-mobile`, cores de 8 e 16 bits, ROMs por SAF e pendrive, saves, controles, login no Alvanista pelo celular, empacotamento). Depende de 0.2 e da fase 4.
- [ ] `blocked` — **6. Publicação do app nativo** (Play e/ou APK por fora). Depende da fase 5.

### Depende do dono do projeto

- [x] `decidido` — **Sem versão de teste** (dono do projeto, 2026-11-05): só a versão
      oficial é distribuída. Ficam fora o instalador de teste por pull request (PR #12,
      fechado) e o canal beta (`vX.Y.Z-beta.N`). Os pull requests seguem conferidos pelo CI.
- [ ] `todo` — **Credenciais de desenvolvedor do ScreenScraper** (2026-10-08):
      sem `devid`/`devpassword` a API responde 403 em toda busca e nenhum
      metadado vem do ScreenScraper. Pedir no fórum do screenscraper.fr
      (apresentar o ReEmu) e cadastrar como secrets `REEMU_SS_DEVID` e
      `REEMU_SS_DEVPASSWORD` no GitHub — o `release.yml` já repassa ao build
      e o `crates/scraping` envia quando existem. Pra testar local: exportar as
      duas variáveis antes do `cargo tauri dev`.
- [ ] `todo` — **Testar e aprovar cada etapa do plano unificado**: as etapas ficam só
      locais até a aprovação; depois vão com commit e push.

### Plano unificado: robustez e menus para TV e controle

Plano, riscos e portão de desempenho em
[`docs/ai-context/19-plano-unificado.md`](docs/ai-context/19-plano-unificado.md);
detalhe da interface em
[`docs/ai-context/18-experiencia-console-tv.md`](docs/ai-context/18-experiencia-console-tv.md).
Mudança estrutural em core, Vulkan ou OpenGL exige aviso ao dono do projeto antes
de começar. Layout do Xbox para Windows; menus no modelo das configurações do console;
o card atual fica.

- [ ] `in-progress` — Fase 8: estrutura de core e GPU (**cada item exige aviso**). Item 1 publicado; mapa das travas em `20-mapa-travas-session.md`; separar travas e item 3 parados até haver motivo.
- [ ] `todo` — **Plano GPU e crates** (2026-11-13, só planejado; cada etapa com aviso):
      [`22-plano-gpu-e-crates.md`](docs/ai-context/22-plano-gpu-e-crates.md).
      - [x] A1. `vk_frame.rs`: `lock().unwrap()` → `unwrap_or_else(into_inner)` (feito em 2026-11-14).
      - [ ] A2. `gpu/surface.rs`: 5 invariantes sem `unwrap` (risco médio; só com relato real).
      - [x] B1. Experiência sem commit (2026-11-14): **não resolve**. Só o `cargo update` do
        `wgpu` 30.0.1 → 30.0.2 já põe a `windows` 0.61 de volta e o `wgpu-hal` 30.0.2 falha no
        mesmo `dx12/suballocation.rs` (11 erros); com o updater 2.14.1 junto, idem. O
        `gpu-allocator` 0.28.0 ainda é o último. Lock restaurado. Saída: B3, esperar.
      - [ ] B2/B3. Conforme o B1: atualizar Tauri e tirar a `zip` 4.6.1, ou escolher a saída.
      - [x] C. Fase 6 (crates `net`, `core-catalog`, `scraping`): concluída em 2026-11-14.
        - [x] C1. `crates/net`: `http.rs` e `repo_version.rs` (2026-11-14).
        - [x] C2. `crates/core-catalog`: `core_catalog.rs`, `core_updates.rs`, `smoke_roms.rs` (2026-11-14).
        - [x] C3. `crates/scraping` (2026-11-14): o app passa a configuração já carregada e o cache
          de capas pela trait `CoverCache`. Fumaça do catálogo verde (run 43597813777).

### Validação (precisa de hardware/máquina que não é esta)

- [x] `done` — **Remover `zip` 4.6.1 do auto-update** (2026-11-19).
      O manifesto publica instaladores Tauri v2 assinados: NSIS, MSI e
      AppImage. O updater continua na 2.14.0, com TLS e proxy do sistema,
      e o recurso opcional para pacotes compactados foi desabilitado.
      Isso remove a dependência antiga e as quatro exceções de ZIP na CI.
      [Formatos oficiais do updater](https://v2.tauri.app/plugin/updater/#building).
- [x] `done` — **`cargo audit`: avisos sem correção disponível** (2026-11-12; fechado em
      2026-12-24: o lock tem `libsqlite3-sys` 0.40, com a correção, e não tem mais o `rsa`;
      os dois `--ignore` saíram do `ci.yml` e o `cargo audit` segue com saída 0). Ignorados
      no `ci.yml`, com o motivo lá: `libsqlite3-sys` 0.30 (RUSTSEC-2026-0459, CVE no SQLite
      em C; a correção pede a 0.39, que nem o sqlx 0.9.0 aceita — esperar o sqlx) e `rsa`
      0.9 (RUSTSEC-2023-0071; só está no lock como dependência opcional do driver MySQL
      do sqlx, que o ReEmu não compila). Avisos de crate sem manutenção que não falham o
      job: `bincode` 2 (IPC do core-host), `glib` 0.18 e `zbus`/`zvariant` (gtk do Tauri
      no Linux), `ttf-parser`, `smartstring`, `proc-macro-error`. O `cargo update` de
      2026-11-12 já corrigiu `quinn-proto`, `ringbuf`, `rustls-webpki`, `webpki-roots`,
      `rustix` e `tokio`.
- [ ] `blocked` — **Majors do Dependabot adiados** (2026-11-13; decisão do dono do projeto em
      2026-11-14: ficam para futuras atualizações, só com autorização dele, e nenhuma melhora
      desempenho ou segurança do app hoje): `sqlx` 0.9 (PR #23 fechado; não
      solta o `libsqlite3-sys` 0.39 e muda a API), TypeScript 7 (PR #18 fechado; rodada
      própria de teste com o `tsc -b` e o Fluent) e `@vitejs/plugin-react` 6 (mesclado no
      #19 e revertido para a 5: exige o Vite 8; trocar os dois juntos). Mesclados em
      2026-11-13 e conferidos (tsc, vitest, build do app e do site, 432 testes Rust):
      `i18next` 27, `react-i18next` 18, `motion` 14, `pollster` 1, `thiserror` 2, `@types/node`
      26 e `rand` 0.10 (o `OsRng` virou `SysRng` em `alvanista/pkce.rs`).

- [ ] `todo` — **Stella trava no Windows na fumaça do catálogo**
      (2026-10-14): desde 2026-09-28 o `catalog-smoke.yml` falha toda
      semana só no Windows porque `stella_libretro` (Stella 8) e
      `stella2023_libretro` (Stella 7) passam do limite de 60 s rodando a ROM
      de teste do Atari 2600 ("FALHA: travou"). No Linux os dois rodam os 180
      quadros, e o `stella2014_libretro` passa nos dois sistemas. A falha
      começou dois dias depois do VFS v3 (2026-09-26,
      `core-loader-desktop/src/vfs.rs`); suspeita, não confirmada, de um
      caminho do VFS específico do Windows. Em 2026-10-12 o `ppsspp_libretro` também travou
      no Windows, ainda no `retro_init` (> 60 s); precisa ver se repete.
      Reproduzir numa máquina Windows com `reemu-core-host` e a ROM do teste.
      Desde 2026-11-12 a fumaça marca `stella_libretro` e `stella2023_libretro` como
      "conhecido" só no Windows (`KNOWN_BROKEN_WINDOWS` em `crates/core-catalog/src/catalog.rs`), para o job
      semanal voltar a acusar só regressão nova; a causa continua em aberto.

### Atualização automática

- [ ] `todo` — Validar ponta a ponta com duas Releases publicadas: instalar
      a antiga pelo NSIS, atualizar pelo modal e conferir o aviso
      "atualizado" depois do reinício. A validação de AppImage e `.deb`
      fica em [Testes em Linux x64](#testes-em-linux-x64).

### Testes em Linux x64

Tudo o que foi validado só no Windows e ainda precisa rodar em Linux x64
(decisão do dono do projeto, 2026-12-13: todo teste de Linux fica aqui).
Levantamento revisado em 2026-12-14 no `TASKS.md`, no `docs/historico.md`,
no [inventário Libretro](docs/ai-context/inventario-libretro.md) e nos
planos de `docs/ai-context/`. Seguir na ordem abaixo: cada tarefa usa o que
as anteriores deixaram funcionando. Usar um runner Linux para a fumaça
automatizada e uma sessão desktop Linux (Wayland e X11) para interface,
controle e vídeo. Em cada cenário, registrar versão do core, distribuição,
arquitetura, renderizador quando aplicável e o resultado no inventário.
[Fumaça do catálogo](.github/workflows/catalog-smoke.yml) ·
[Inventário Libretro](docs/ai-context/inventario-libretro.md).

- [ ] `backlog` — **1. CI e ambiente de teste.** Validar os checks no
      runner Ubuntu 26 quando a migração de CI estiver disponível (ver
      [CI no Ubuntu 26](#infra--qualidade)) e rodar a fumaça do catálogo no
      runner Linux. Montar a sessão desktop Linux usada pelas tarefas
      seguintes.
- [ ] `backlog` — **2. Instalação, atualização e janela.**
      - Testar a atualização do AppImage pelo modal entre duas releases e
        conferir o fluxo do `.deb` com `pkexec`.
      - Conferir o piso de glibc do instalador Linux depois que o app passou
        a depender de `voice-chat` (`webrtc-sys`, clang 21).
      - Abertura em tela cheia sem faixa no topo e a troca pelo F11, em
        Wayland e X11 (no Windows a janela criada já em tela cheia abria com
        uma faixa, 2026-12-14).
      - Menu de energia: desligamento e reinício numa sessão com systemd e o
        aviso quando o sistema recusar.
- [ ] `backlog` — **3. Bandeja, notificações e instância única.**
      - Modo segundo plano na bandeja (iniciar na bandeja, fechar para a
        bandeja e voltar em tela cheia).
      - Notificações do sistema (`tauri-plugin-notification`, D-Bus): no
        Linux a função nunca rodou
        ([transmissão ao vivo](docs/ai-context/33-transmissao-ao-vivo-alvanista.md)).
      - Instância única por pasta de dados e a porta `reemu://` (no Windows
        o esquema fica em `HKCU\Software\Classes\reemu`; conferir o registro
        pelo `.desktop` e o encaminhamento para a instância aberta).
- [ ] `backlog` — **4. Vídeo e ritmo.**
      - Contexto OpenGL core no EGL: no Windows o contexto core sobe da
        versão pedida até 4.6 (2026-12-12, por causa do Citra). Conferir com
        o Citra se o EGL do Mesa e o da NVIDIA já entregam a versão mais
        alta ou se precisam da mesma escada.
      - Interop GL pelo `dma_buf`: o `bind_write_slot` liga
        `GL_FRAMEBUFFER` como fazia o Windows antes da correção do FBO do
        core (Dolphin em OpenGL com tela preta nas telas 2D, 2026-12-06).
        Conferir com o Dolphin; no GLES 2 só existe `GL_FRAMEBUFFER_BINDING`.
      - Wayland: sincronização do ritmo do core com o monitor, latência 1
        do swapchain e quadros perdidos medidos.
      - Shaders nativos: a linha de base e a matriz de qualidade e
        desempenho em Vulkan, incluindo Wayland, escala fracionária, troca
        de preset e GPU integrada.
        [Plano](docs/ai-context/29-shaders-nativos.md).
      - Papéis de parede animados: avaliar a animação no WebKitGTK e
        GStreamer (AMD/Intel Mesa, NVIDIA proprietário e composição
        desligada); até lá, o pôster segue no Linux.
        [Plano](docs/ai-context/27-papeis-de-parede-animados.md).
- [ ] `backlog` — **5. Gerenciamento de BIOS.** Testar na interface a
      escolha de pasta, a busca em subpastas, o reconhecimento por MD5, a
      importação no destino por core, a revisão manual e a repetição sem
      duplicatas.
- [ ] `backlog` — **6. Cores de consoles e portáteis clássicos.**
      - `bsnes-jg`, `Mesen-S`, `Mesen2` e `DoubleCherryGB`: fumaça do
        catálogo e os testes de cartucho, vídeo, áudio, RetroPad, save
        states e persistência da SRAM. Cobrir Famicom Disk System e PC
        Engine CD no Mesen2 com firmware e mídia sintéticos e originais,
        Super Game Boy nos dois Mesen e os modos pendentes de Satellaview e
        Sufami Turbo nos cores que os oferecem. Incluir as demais variantes
        Linux conforme entrarem no catálogo.
      - JAXE: `REEMU_SMOKE_ONLY=jaxe_libretro`; instalação, varredura
        CHIP-8, abertura de ROM compactada, RetroPad, save state e
        persistência dos flags pela save RAM.
      - Ardens: `REEMU_SMOKE_ONLY=ardens_libretro`; importação de `.hex` e
        `.arduboy`, RetroPad, restauração do save state e persistência de
        EEPROM e de dados de flash FX.
      - Arduous: `REEMU_SMOKE_ONLY=arduous_libretro`; RetroPad, EEPROM, save
        state e seleção de core para `.hex` e `.arduboy` com os dois cores
        instalados.
      - Uzem: `REEMU_SMOKE_ONLY=uzem_libretro` com `REEMU_UZEM_ROM`
        apontando para um cartucho `.uze` com áudio. Instalação, abertura de
        `.uze` avulso, ZIP e 7z, RetroPad, EEPROM, restauração do save state
        pela biblioteca e montagem do cartão SD em `system/uzem`.
      - VaporSpec: `REEMU_SMOKE_ONLY=vaporspec_libretro`; instalação,
        abertura de `.vaporbin` avulso, ZIP e 7z, RetroPad e restauração do
        save state pela biblioteca.
      - GameTank: `REEMU_SMOKE_ONLY=gametank_libretro` com
        `REEMU_GAMETANK_ROM` apontando para `05_audio.gtr` do projeto
        oficial. Abertura de `.gtr` avulso, ZIP e 7z, RetroPad, save states,
        flash `.xor` e SRAM `.srm`.
        [ROMs de teste](https://github.com/clydeshaffer/GameTankEmulator/tree/7fcfbcda5af56490663dba0bc228897e199bb36d/asm/Tutorial)
      - SameDuck: `REEMU_SMOKE_ONLY=sameduck_libretro`; instalação, abertura
        de `.duck` e `.bin` avulsos ou compactados em ZIP e 7z, RetroPad e
        restauração do save state pela biblioteca.
      - GW: `REEMU_SMOKE_ONLY=gw_libretro` com `REEMU_GW_ROM` apontando para
        um simulador `.mgw` do Buildbot. Instalação, abertura de `.mgw`
        avulso, ZIP e 7z, mapa de controles via Start e gravação e
        restauração da SRAM.
        [Amostras oficiais](https://buildbot.libretro.com/assets/cores/Handheld%20Electronic%20Game/)
      - AmiArcadia: `REEMU_SMOKE_ONLY=amiarcadia_libretro`; cartuchos Arcadia
        e Interton em `.bin` e programas Elektor em `.tvc`, avulsos, ZIP e
        7z, RetroPad e save states.
      - BBKEmu: `REEMU_SMOKE_ONLY=bbkemu_libretro`; abertura de GAM, ZIP e
        7z. Com firmware próprio do A4980 ou A4988, controle, áudio,
        gravação e restauração de saves em jogos reais.
      - GAM4980: `REEMU_SMOKE_ONLY=gam4980_libretro`; abertura de GAM, ZIP e
        7z com firmware real em `system/gam4980/`.
      - CoolbarEmu: `REEMU_SMOKE_ONLY=coolbaremu_libretro`; CBE avulso, ZIP
        e 7z, orientação, RetroPad e toque com títulos reais.
      - freechaf, emuscv, pd777, hyperscanemu, playdiaemu e flashem:
        `REEMU_SMOKE_ONLY` com os seis IDs (`REEMU_SCV_BIOS` para o boot do
        EmuSCV; `REEMU_CHANNELF_BIOS_DIR` para a BIOS real do Channel F) e
        mídias reais.
      - retro8, numero, mu, pokket, tamalibretro, dingooemu, piece,
        spmp8000emu, native32emu, squirreljme e mojozork: `REEMU_SMOKE_ONLY`
        com os onze IDs (`REEMU_PALM_ROM_DIR` para o boot do Mu) e jogos e
        firmware reais.
      - Vircon32: controles e netplay.
      - Nuance (NUON): imagem, áudio, controle, saves (`.nuonsave` e
        `.hiscores`) e imagens de disco com um jogo de verdade.
- [ ] `backlog` — **7. Cores de computadores.**
      - Hatari e Hatari 2014: importação de `tos.img`, boot de `.st` e ZIP
        com `REEMU_HATARI_TOS` e abertura pela biblioteca em Atari ST.
      - hatariB: abertura com EmuTOS embutido, incluindo ZIP e `.m3u8`, e
        as opções de modelo e save states.
      - PX68k: importação de `iplrom.dat` e `cgrom.dat`, boot em XDF, DIM,
        ZIP multidisco e M3U com `REEMU_PX68K_BIOS_DIR`, o menu por RetroPad
        L2 e a restauração de save states pela biblioteca.
      - openMSX: fumaça de cartucho avulso e em ZIP Deflate, instalação e
        restauração de save states pela biblioteca, boot de disquetes e
        listas M3U com uma máquina com drive e as ROMs de sistema do modelo,
        RetroPad e teclado físico.
      - EightyOne: `REEMU_SMOKE_ONLY=81_libretro`; `.p` avulso e
        compactado, fitas `.tzx` e `.t81` pela biblioteca, teclado virtual,
        teclado físico e restauração do save state.
      - AppleWin: `REEMU_SMOKE_ONLY=applewin_libretro`; instalação pelo
        catálogo, abertura de disquete 7z pela biblioteca, controle,
        teclado, save states e troca de disco.
      - b2: `REEMU_SMOKE_ONLY=b2_libretro`; SSD, DSD, ZIP e 7z, incluindo o
        boot por nome em colchetes, controles e troca de disco no BBC Micro e
        no BBC Master.
      - Elektronika BK: `REEMU_SMOKE_ONLY=bk_libretro`; teclado, RetroPad,
        áudio e boot de disquete num modelo com FDD usando seu firmware em
        `system/bk/`.
      - VICE xvic, xplus4, xpet, xcbm2 e xcbm5x0: `REEMU_SMOKE_ONLY` com os
        cinco IDs; disquetes D64 e fitas TAP reais, cartuchos, teclado
        físico, joystick, troca de disco, abertura sem conteúdo e a
        restauração de save states pela biblioteca.
      - np2kai, nekop2, quasi88, x1 e geartowns: `REEMU_SMOKE_ONLY` com os
        cinco IDs; discos reais (D88, HDI, CD do FM Towns) com firmware real,
        teclado, mouse, áudio e troca de disco.
      - minivmac, theodore, virtualxt, x16emu, galaksija e m2000:
        `REEMU_SMOKE_ONLY` com os seis IDs (o Mini vMac precisa de
        `REEMU_MACII_ROM`) e mídias reais.
      - Rust-DOS: `REEMU_SMOKE_ONLY=rust_dos_libretro` com COM, ZIP e DOSZ;
        teclado, montagem de discos e persistência após reabrir.
      - FS-UAE (Amiga, só tem pacote Linux x64): continua na fila do Amiga.
- [ ] `backlog` — **8. Arcade e LaserDisc.**
      - FB Alpha 2012 CPS-1: `REEMU_SMOKE_ONLY=fbalpha2012_cps1_libretro`
        (instalação e probe) e um ZIP do conjunto FB Alpha 0.2.97.28 pela
        biblioteca Arcade com seleção manual do core; vídeo, áudio, RetroPad
        e restauração de save state.
      - FB Alpha 2012 CPS-2: `REEMU_SMOKE_ONLY=fbalpha2012_cps2_libretro`
        com `REEMU_CPS2_ROM` (ZIP compatível com FB Alpha 0.2.97.28);
        instalação, seleção manual em Arcade, RetroPad, vídeo, áudio e
        restauração de save state.
      - FB Alpha 2012 CPS-3: `REEMU_SMOKE_ONLY=fbalpha2012_cps3_libretro`
        com `REEMU_CPS3_ROM` (ZIP compatível com FB Alpha 0.2.97.29); os
        mesmos itens do CPS-2.
      - FB Alpha 2012 Neo Geo: `REEMU_SMOKE_ONLY=fbalpha2012_neogeo_libretro`
        com `REEMU_FBA_NEOGEO_ROM` (ZIP do conjunto 0.2.97.29) e
        `neogeo.zip` ao lado do jogo, se a BIOS vier separada; instalação,
        seleção manual em Arcade, RetroPad, vídeo, áudio e restauração de
        save state em mais de um jogo.
      - Geolith: `REEMU_SMOKE_ONLY=geolith_libretro` com
        `REEMU_GEOLITH_BIOS_DIR` e `REEMU_GEOLITH_CART` ou
        `REEMU_GEOLITH_CD`; Neo Geo AES/MVS e Neo Geo CD em CUE ou CHD,
        seleção do core, controle, vídeo, áudio e save state.
      - Supermodel (Sega Model 3): imagem, áudio, save state, NVRAM
        (`.srm`), pistola e volante com um jogo de verdade, e o Legacy3D
        (contexto de compatibilidade).
      - DirkSimple: download de `system/DirkSimple`, abertura de `.ogv` e
        `.dirksimple`, fumaça com `REEMU_DIRKSIMPLE_OGV`, áudio, RetroPad,
        pausa e restauração após reabrir o jogo.
      - HypseusHW: fumaça com `REEMU_HYPSEUS_MEDIA_DIR`, abrir o framefile
        pela biblioteca, conferir a ROM e mídias associadas, o diagnóstico
        de arquivos ausentes e a criação do cache. OpenGL e CPU Fallback;
        registrar a rota Vulkan separadamente.
- [ ] `backlog` — **9. Engines, ports e jogos.**
      - Omicron (só tem pacote Linux x64): contexto GL, JVM no core-host,
        imagem, áudio, controles e encerramento.
      - OpenLara: contexto de GPU, imagem, áudio (OGG em `audio/1/`), saves
        em `saves/openlara/` e controles com uma fase de verdade.
      - Boom 3: imagem, áudio, saves em `savegames/` da pasta do jogo,
        controles, o renderizador Vulkan (`doom_renderer`) e o ARB2.
      - EDuke32: dados do jogo (DUKE3D.GRP), controles, saves e mods.
      - UZDoom: Heretic, Hexen e Strife na pasta do Doom, PK3/PK7 como
        conteúdo, controles, saves e Vulkan.
      - 3D Engine: controle, JPG e um modelo com material e textura.
      - doukutsu-rs: outros ports do Cave Story, abertura sem conteúdo,
        controles e saves.
      - The Powder Toy: saves reais da comunidade, mouse, teclado e
        abertura sem conteúdo.
- [ ] `backlog` — **10. Cores com rota gráfica.**
      - Dolphin (GameCube e Wii): OpenGL e Vulkan, saves e a integração do
        Wii. [Plano do Dolphin](docs/ai-context/25-dolphin-libretro.md).
      - Azahar, Citra, Citra 2018 e Panda3DS: contexto OpenGL core no EGL
        (mesma escada de versões do Windows), duas telas e toque.
      - ParaLLEl DC: OpenGL, Vulkan in-process e o renderizador por
        compute.
- [ ] `backlog` — **11. Pilotos de outros consoles (etapa 6).**
      - Play!: a pasta pessoal própria por `XDG_CONFIG_HOME`
        (`core_home_env`), jogo e memory card.
      - PCEE2: Vulkan e paraLLEl-GS pela rota in-process do Linux, o OpenGL
        por contexto EGL compartilhado (no Windows o WGL recusa) e os memory
        cards em `<system>/pcsx2/memcards`.
      - Cemu: Vulkan pela rota in-process do Linux, OpenGL por GLX e EGL (no
        Wayland o core só dá imagem em Vulkan), `keys.txt` e `mlc01`.
      - RPCS3: Vulkan pela rota in-process do Linux (a pilha das threads do
        core segue o `ulimit -s`, não o `/STACK` do Windows), OpenGL por GLX
        e EGL, firmware e `dev_hdd0`.
      - Vita3K: Vulkan pela rota in-process do Linux (o `create_device` do
        core com `VK_KHR_buffer_device_address`), OpenGL 4.4 por GLX e EGL,
        os três `.pup` e o `ux0`.
      - xemu: Vulkan 1.3 pela rota in-process do Linux, OpenGL 4.0 com
        contexto compartilhado por GLX e EGL, BIOS e `xbox_hdd.qcow2`.
      - Xenia Edge: Vulkan pela rota in-process do Linux, com o
        `create_device` do core, e `Xenia-Edge/content`.
      - Toque na tela (`RETRO_DEVICE_POINTER`): a amostragem do mouse sobre
        a subsurface do Wayland, que ainda não existe no Linux.
- [ ] `backlog` — **12. Multiplayer e recursos extras.** Repetir a matriz
      validada no Windows para redes de PSP e DS, Link, netplay, Netpacket,
      conquistas, troca de disco, latência e periféricos. Conferir também
      sessões Windows–Linux nas combinações elegíveis.
      [Plano](docs/ai-context/28-recursos-extras-libretro.md#ordem-de-entrega-e-validação).
- [ ] `backlog` — **13. Serviços online do Alvanista.**
      - Transmissão ao vivo: a execução ponta a ponta foi só no Windows.
        Conferir se o `str0m` tenta primeiro um candidato remoto morto de
        prioridade maior e o provedor de criptografia de fora do Windows
        (`rust-crypto`) contra um servidor de mídia real.
        [Plano](docs/ai-context/33-transmissao-ao-vivo-alvanista.md).
      - Jogar junto pela live: host e convidado, abrindo pelo `reemu://`.
      - Voz (ligação 1:1 pelo LiveKit): captura e reprodução pelo áudio do
        Linux, o cancelamento de eco com o som do jogo e o atalho F7 do
        microfone.
- [ ] `backlog` — **14. TLS com aws-lc-rs (2026-12-15).** O rustls do
      netplay e do remote play passou do ring para o aws-lc-rs (rustls
      0.23.49, troca de chaves pós-quântica primeiro). No Windows, até agora
      só as Mensagens foram conferidas no app.
      [Histórico](docs/historico.md).
      - Build: o `aws-lc-sys` compila no Linux só com o compilador C (sem
        NASM nem CMake fora do modo FIPS).
      - Netplay pela internet: hospedar e entrar, também contra a 0.1.24
        (ainda com ring) e em sessões Windows–Linux; partida sincronizada por
        alguns minutos, sair e entrar de novo.
      - Moonlight: parear do zero com o PIN, transmitir e reconectar um
        cliente já pareado.
      - Cast: transmitir para um Chromecast ou TV com Google Cast (TLS 1.2)
        e encerrar pelo app.
      - Alvanista: login, Minha rede, Notificações, Mensagens, Radar,
        Rankings e uma live rápida (WHIP).

### Vídeo / GPU

- [ ] `backlog` — **Melhorar a qualidade e o desempenho dos shaders nativos**
      (2026-11-24). Medir `plain`, CRT, LCD e CAS por passe, priorizar a
      estabilidade de scanlines e máscaras do CRT, corrigir a grade do LCD,
      revisar escala e cor e medir as otimizações da prévia e apresentação.
      [Análise, etapas e critérios de aceite](docs/ai-context/29-shaders-nativos.md).

- [ ] `em andamento` — **Aprender com o pacote `slang-shaders` para melhorar
      os shaders do ReEmu** (2026-12-20). Só código de domínio público entra
      no app; o resto (GPL) é só referência.
      [Plano](docs/ai-context/29-shaders-nativos.md#6-aprender-com-o-pacote-slang-shaders-2026-12-20).
  - [x] `done` — **Presets de domínio público embutidos** (2026-12-20):
        `sharp-bilinear`, `sharp-shimmerless`, `crt-lottes` e cor de tela de
        GBA, GBC, DS e PSP, sem precisar do pacote.
  - [x] `done` — **Leitor de presets** (2026-12-20): comentário não vira
        sampler, nome de sampler por `#define` é resolvido, LUT `.jpg` lido
        com `zune-jpeg` e preset recusado libera a memória dos LUTs. Dos 239
        presets sem imagem, 236 carregam.
  - [ ] `backlog` — **Prévia preta da `scanline-classic`**: 136 presets
        carregam mas a prévia sai preta (os de N64 e PSX funcionam), além de
        `crt-royale-intel`, `crt-royale-fake-bloom-intel` e
        `presets/apple-monitor-II`. Suspeita não verificada: presets
        ajustados à resolução de cada console. Os `sdr`/`steamdeck-lcd` (258)
        são recusados pelo WebGPU (fragment lê saída que o vertex não escreve).
  - [ ] `backlog` — **`crt`**: luz linear, scanline que varia com o brilho,
        máscara e scanlines no pixel da tela (sem o alvo de 3×), brilho sem
        estourar e filtro horizontal melhor.
  - [ ] `backlog` — **`plain`**: escala nítida na técnica do `sharp-bilinear`.
  - [ ] `backlog` — **`lcd`**: grade no pixel da tela e cor da tela por portátil.
  - [ ] `backlog` — **CAS**: limitar halos como o RCAS.
  - [ ] `backlog` — **Varredura do pacote como ferramenta**: atalhos curados
        rápidos, marcar o que não compila e regerar o `known_issues.txt`
        (falta o `MBZ__0__SMOOTH-ADV-GLASS__GDV-NTSC`, que travou a GPU).
        Rodar o Mega Bezel com o app fechado.

- [ ] `em andamento` — **Direct3D 11 e 12 por core no Windows** (2026-11-18,
      plano revisado em 2026-12-03). Cinco cores implementam Direct3D:
      PPSSPP e SwanStation (D3D11), Flycast (D3D11), Dolphin e
      `pcsx2_libretro`, que já é o ParaLLEl PS2 (D3D11 e D3D12).
      Fase 0 feita em 2026-12-03. Fase 1 feita em 2026-12-03: o PPSSPP roda
      em D3D11 v1 no `reemu-core-host` com `REEMU_HW=d3d11`, com leitura
      pela CPU. Falta a camada de depuração, que pede as "Ferramentas
      Gráficas" do Windows. Fase 2 em andamento: o app já passa o LUID do
      Vulkan e a escolha `ppsspp_backend=d3d11` chega ao filho; o PPSSPP
      passou no teste da sessão e aguarda o teste no app. O quadro D3D11
      já vai ao app sem cópia pela CPU (texturas compartilhadas com keyed
      mutex), com a leitura pela CPU como reserva. Camada de depuração
      validada. SwanStation liberado com `swanstation_GPU_Renderer=D3D11`
      e testado no app (2026-12-04). `pcsx2_libretro` em D3D11 com a
      interface v2 (`set_texture`), testado no app (2026-12-04). Dolphin e
      Flycast dependem do seletor de renderizador (abaixo). D3D12 fases 3a
      (leitura pela CPU) e 3b (anel compartilhado com fences D3D12 →
      semáforos de linha do tempo no Vulkan) feitas para o Dolphin
      (2026-12-04, testes da sessão). Fase 4 feita no mesmo dia: "Direct3D
      12" no seletor do Dolphin (`reemu_renderer=d3d12`) e
      `pcsx2_renderer=D3D12` liberado, os dois passando no teste da sessão
      pelo anel sem cópia. No app: Wii (Tenchu) e PCSX2 em D3D12 com
      imagem certa e fechamento limpo (2026-12-05). Os testes restantes no
      app foram para o backlog (item abaixo, 2026-12-06). Interface
      v2 do D3D11 no PPSSPP aguarda uma versão estável do PPSSPP (o
      ReEmu já está pronto; detalhes no plano). Interface
      v2 do D3D12 (`set_texture_fenced`) feita em 2026-12-05 para o
      ParaLLEl PS2 e testada no app em 2026-12-06 (negociada, anel sem
      cópia, imagem certa, fechamento limpo). Matriz pela sessão
      (2026-12-05, `d3d_core_lifecycle_through_the_session`): Dolphin D3D12
      e D3D11, PCSX2 D3D12 e D3D11, SwanStation e Flycast D3D11, com pausa,
      save state, escala interna, trocar de jogo (GameCube → Wii no D3D12) e
      encerrar; 6 de 6. O Dolphin declara RGB10A2
      numa textura RGBA8 (defeito do core): conferir em AMD/Intel. [Plano](docs/ai-context/24-direct3d-por-core.md) ·
      [Piloto PPSSPP](docs/ai-context/23-direct3d11-ppsspp.md).

- [ ] `backlog` — **Testes no app dos cores Direct3D no Windows**
      (separado do item acima em 2026-12-06, a pedido do dono do projeto).
      Pela sessão os seis casos já passam
      (`d3d_core_lifecycle_through_the_session`); falta conferir no app,
      olhando a imagem:
      - PPSSPP em D3D11 (interface v1), com escala interna, encerrar,
        trocar de jogo, molduras e shaders. Só quando não houver jogo de
        PSP aberto.
      - Pausa, save state e trocar de jogo num core D3D11 (SwanStation,
        Flycast ou PCSX2) e num D3D12 (Dolphin ou PCSX2), incluindo um
        GameCube em D3D12.
      - Mudar a escala interna no Dolphin ou no PCSX2 e reabrir o jogo.
      [Plano](docs/ai-context/24-direct3d-por-core.md).

- [x] `done` — **Seletor de renderizador do app (Flycast e Dolphin).**
      Feito em 2026-12-04: a opção do ReEmu "Renderizador"
      (`reemu_renderer`: Padrão, OpenGL, Vulkan, Direct3D 11 e, só no
      Dolphin, Direct3D 12) vem primeiro nas opções desses cores, por core e
      por jogo, e vale ao abrir o jogo (`app_renderer_choices` em
      `core-catalog`). "Padrão" mantém o de sempre (Flycast em Vulkan,
      Dolphin em OpenGL). PPSSPP, SwanStation e `pcsx2_libretro` escolhem
      pela opção do próprio core. Usado no app com o Dolphin (Vulkan, D3D11
      e D3D12) e com o Flycast em D3D11 (Soulcalibur, imagem conferida pelo
      dono do projeto em 2026-12-06).
- [x] `done` — **Dolphin em Vulkan no filho.** Antes não entregava
      quadro nenhum: sem superfície no `create_device` ele não cria a cadeia
      de troca (`DolphinLibretro/Video.cpp`). Agora recebe uma superfície
      sobre uma janela oculta (`vk_surface.rs`) e `lock_queue` trava a fila
      de verdade; a opção "Vulkan" voltou ao seletor do Dolphin (2026-12-04).
      Conferido no app pelo dono do projeto em 2026-12-06. A validação acusa só erros do
      próprio core (`VK_EXT_full_screen_exclusive` sem as dependências;
      layout de imagem amostrada).

- [ ] `review` — **VSync na janela do jogo (issue #112, 2026-12-04).**
      Rasgo em tela cheia em placa sem Mailbox no Vulkan (AMD/Intel caíam em
      Immediate). Automático agora é Mailbox → FIFO; opção "Sincronia
      vertical (VSync)" (Automática, Ligada, Desligada) em Configurações ›
      Sistema › Opções, aplicada ao vivo. Falta o teste no app e, se
      possível, numa placa AMD ou Intel; medir o atraso da opção Ligada.
      Responder na issue só com aprovação. Detalhes em `docs/historico.md`.

- [ ] `review` — **PSP: save "corrompido" com outro PPSSPP aberto
      (2026-12-03).** Com uma 2ª instância do PPSSPP na mesma sessão do
      Windows (objeto `/PPSSPP_ID`), o core troca o MAC por
      `00:02:02:02:02:02` e o OpenPSID muda; jogos como o Tekken recusam o
      save do "outro console". Feito: o PPSSPP não abre com outro aberto
      (erro `emulatorAlreadyOpen`, traduzido) e, antes de cada jogo no
      PPSSPP, o `PSP/SAVEDATA` é copiado para `save-backups/psp/` quando
      mudou (ficam as 10 cópias mais novas). Falta o teste no app com um
      PPSSPP de verdade aberto (RetroArch ou standalone) e uma tela para
      restaurar uma cópia. [Histórico](docs/historico.md#notas-de-progresso)

- [ ] `backlog` — **Menus e avisos por cima do jogo em movimento (Windows)**,
      pedido do dono do projeto (2026-10-28): fica para depois. Por ora seguem
      como estão: o menu de pausa esconde o vídeo e usa a foto do quadro, e os
      avisos e as conquistas da fase 4 esperam esta decisão.
      - **Testado em 2026-10-28:** o WebView2 transparente em "Window to
        Visual" (`COREWEBVIEW2_FORCED_HOSTING_MODE=COREWEBVIEW2_HOSTING_MODE_WINDOW_TO_VISUAL`,
        com `REEMU_WIN_OVERLAY=child`) deu **tela branca**, sem o jogo.
        - O modo mudou de fato: só sobrou a janela de hospedagem do WebView2
          no nosso processo.
        - Antes, no modo janela, deu tela preta (2026-10-02).
        - Provável causa, não verificada: aparece o fundo da própria janela do
          WebView, não a janela do jogo embaixo.
      - **O Tauri 2.12.5 e o wry 0.57.1 não mudam isso:** os changelogs só
        trazem transparência para macOS e iOS. O modo visual completo
        (composition controller) exigiria mudar o wry e encaminhar mouse e
        teclado à mão.
      - **Opções levantadas:**
        1. Recorte na janela do jogo (`SetWindowRgn`) onde fica o aviso
           HTML. Rápido, mas o aviso fica opaco.
        2. Avisos ou menu desenhados no wgpu (texto com `glyphon`, ou `egui`).
           Interface duplicada fora do React.
        3. Segunda janela transparente, sem borda e sempre por cima, com um
           WebView próprio. O menu fica em HTML sobre o jogo ao vivo, mas é
           preciso acompanhar posição, minimização e foco. Sugestão para o
           menu.
        4. Modo canvas (`REEMU_NATIVE_VIDEO=0`), que já existe, com o custo da
           cópia de cada quadro.
        5. `TextureStream` do WebView2: só proposta, sem API estável.

- [ ] `todo` — Shaders do pacote que o WebGPU recusa na prévia (2026-10-16,
      `field_render_real_presets`: monta os pipelines e renderiza a cena 2D;
      o `field_validate_real_presets` só compila e não pega isto). Placar
      depois das correções do dia: fora do Mega Bezel ~86% (1006/1164 antes
      do ajuste do último passe); **Mega Bezel 0/1494**. Erros, por grupo:
      - `Parser recursion limit exceeded` do naga ao criar o shader module
        (487, quase todo Mega Bezel);
      - Mega Bezel: "passe 28 não conseguiu resolver uma textura de bind
        group" (alias/histórico na chain) — o quadro é pulado;
      - vertex com mais saídas que `max_inter_stage_shader_variables` (~200);
      - fragment lê `location` que o vertex não escreve (90; o Vulkan aceita,
        o WebGPU não — ex.: `downsample/mixed-res-4x-crt-hyllian`);
      - último passe lido como feedback em `Rgba16Float` × blit `Rgba8Unorm`
        (`blurs/dual_filter_bloom*`).
      Hoje esses presets voltam como erro (o shader anterior continua e a
      prévia mostra o aviso) em vez de derrubar o wgpu.

- [x] `done` — **OpenGL por hardware no Windows** (WGL): validado pelo
      usuário em 2026-10-01 pelos logs — flycast (GL 3.2), Beetle PSX HW
      (3.3) e parallel_n64 (3.0 compat) abriram contexto e renderizaram.
- [x] `done` — Vulkan in-process no Windows: feito e automático (fase C,
      C1 e C2, 2026-10-02; reconferido no código em 2026-10-08:
      `route_local_device` escolhe in-process no Windows os cores de
      `VK_CAPABLE_CORES`). Falta só o C3 (Vulkan no processo filho).

- [x] `done` — Etapa 12: flycast e mupen64plus_next rodam em Vulkan
      in-process no Linux (2026-09-25, `REEMU_HW=vulkan`; mupen com
      `mupen64plus-rdp-plugin=parallel`). Ver docs/historico.md.
- [x] `done` — Etapa 12, fase C (2026-09-25): sem espera de CPU no submit
      dos cmd buffers do core nem no blit; fence-marcador de fim de quadro
      esperada só no `wait_sync_index`. Validado com as camadas de validação
      (sync incluída). Ver docs/historico.md.
- [x] `done` — flycast em Vulkan como padrão (2026-09-26): a rota in-process
      responde Vulkan ao GET_PREFERRED_HW_RENDER; flycast e Beetle PSX HW
      rodam em Vulkan no Linux sem `REEMU_HW`.
- [x] `done` — Interop GL: `glFinish` trocado por fence `sync_file` →
      semáforo Vulkan, e o interop virou padrão no Linux (2026-09-25; ver
      docs/historico.md). Validado com as camadas de validação em
      2026-09-25 (corrigido o modificador DRM fora da negociação).
- [x] `done` — Integer scaling com moldura (2026-09-26): a moldura ganha um
      zoom perto de 1 e o jogo preenche a janela dela no múltiplo inteiro —
      sem faixa preta entre os dois.
- [x] `done` — CAS (2026-10-11): AMD FidelityFX CAS portado do `ffx_cas.h`
      oficial (GPUOpen-Effects/FidelityFX-CAS, MIT) como shader próprio
      embutido (`apps/desktop/src-tauri/shaders/cas`, preset curado
      "Nitidez adaptativa (AMD CAS)", não depende do pacote). Teste
      `cas_matches_the_reference_math`: a saída da GPU bate pixel a pixel com a
      referência das fórmulas da AMD.
- [x] `done` — HDR (2026-10-11): saída HDR na janela do jogo
      (Configurações › Sistema › Vídeo): superfície `Rgba16Float` +
      `ExtendedSrgbLinear` (scRGB) do wgpu 30, branco SDR e pico
      automáticos lidos do monitor (`display_hdr_info`) ou escolhidos, e
      realce de brilhos (inversa do Reinhard estendido). Testes:
      `hdr_blit_maps_sdr_to_scrgb` (matemática na GPU),
      `hdr_surface_diagnostics` (janela real, monitor HDR desta máquina),
      `video_config_hdr_roundtrip_and_defaults`. Falta conferir a olho no app.
- [x] `decidido` — Shader: `test/format.slangp` (textura de inteiros) fica
      sem suporte (2026-10-11). É um preset de teste do RetroArch: o passe 0
      grava em `R32_UINT` e o 1 lê com `usampler2D` + `texelFetch`. No pacote
      inteiro, `usampler2D`/`isampler2D` só aparecem nele; o outro
      `#pragma format R32_UINT` (`nes_raw_palette/.../int_stock.slang`) grava
      `vec4` comum e nenhum `.slangp` o usa (o `cgwg-famicom-geom.slangp`
      funciona). Suportar exigiria `usampler2D` → `utexture2D` no
      `shader-slang` (hoje `contains("sampler2D")` casa com `usampler2D` e o
      declara como float — erro do glslang no `unpackUnorm4x8`) e bind groups
      com tipo de amostra Uint, sem filtragem nem blending no wgpu. Reabrir se
      um preset de verdade passar a usar.

### GPU dos cores no Windows (OpenGL, Vulkan, interop)

Situação em 2026-10-11 (RTX 3060, wgpu em Vulkan):
- **OpenGL (WGL):** os cores rodam no `reemu-core-host` (processo filho) e,
  desde o B5, o quadro chega ao app **sem cópia**: o core desenha num anel de
  imagens Vulkan compartilhadas (`EXT_external_objects_win32`) e o filho
  manda só o índice. GPU sem suporte, import recusado ou nenhum slot livre
  → readback (fase A). `REEMU_GL_INTEROP=0` força o readback.
- **Vulkan dos cores:** desde o C3c, os cores de `VK_CAPABLE_CORES` rodam
  no processo filho com device próprio e o quadro chega ao app pelo mesmo
  anel compartilhado do GL (sem cópia). Um crash do core não derruba mais a
  interface. `REEMU_VK_CHILD=0` volta pra rota in-process (C1/C2).

Regra do projeto: cada decisão de GPU com a documentação oficial (CLAUDE.md).
As fontes já conferidas estão citadas em cada item; o resto fica marcado "a
conferir".

- [x] `done` — **Contexto OpenGL core na versão mais alta** (2026-12-12):
      o `Wgl::create` tenta 4.6, 4.5, ... até a versão pedida quando o core
      pede perfil core 3.2 ou mais, como o `wgl_ctx.c` do RetroArch (revisão
      63537b0). A WGL_ARB_create_context permite devolver uma versão maior
      no mesmo perfil, mas o driver da NVIDIA dá a exata; o Citra pede 3.3,
      usa funções do 4.x e caía. Compatibilidade e ES seguem na versão
      exata. Revalidados em 4.6 com jogos reais: SwanStation, Flycast,
      Dolphin, PCSX2, melonDS DS, Citra e Azahar. EGL fica na
      [tarefa de Linux](#testes-em-linux-x64).
- [x] `done` — **Scissor do core no blit de leitura** (2026-12-12): o
      `glBlitFramebuffer` da inversão passa pelo scissor ("The only fragment
      operations which affect the blit are the pixel ownership test and the
      scissor test", EXT_framebuffer_blit). O Citra 2018 termina o quadro com
      ele ligado em 240x400 e a leitura saía cortada. O `bind_read_source`
      desliga o scissor só durante o blit e o devolve como o core deixou;
      o `gl2.c` do RetroArch também o desliga depois do quadro do core.
- [x] `done` — **Interop GL devolve o FBO do core** (2026-12-06): o Dolphin
      em OpenGL dava tela preta nas telas 2D porque o filho trocava o FBO
      ligado antes de cada `retro_run` (`CoreFbBindings` em `gl_context.rs`,
      nota no `historico.md`). Testado pelo anel e conferido no app (Skies
      of Arcadia: logos da SEGA e da Overworks depois do branco do jogo).
- [ ] `todo` — Mesmo cuidado no `bind_write_slot` do Linux (`dma_buf`): o
      código liga `GL_FRAMEBUFFER` do mesmo jeito. Não verificado; no GLES 2
      só existe `GL_FRAMEBUFFER_BINDING`.

**Fase A — caminho lento mais rápido (sem interop, vale pra qualquer GPU)**

- [x] `done` — A0. Medição de base, `REEMU_PERF=1`, linha `perf readback`
      no core-host (RTX 3060, 2026-10-02). Médias por quadro:

      | | 640×480 (1,2 MB) | 1920×1440 (10,5 MB) |
      |---|---|---|
      | `glFinish` | 0,6–2 ms | 1,3–3,7 ms |
      | `glReadPixels` | 0,5–1,8 ms | 2,1–3,1 ms |
      | flip na CPU | 0,1 ms | 0,75 ms |
      | envio (cópia pro anel) | 0,17 ms | 1,1 ms |
      | `retro_run` inteiro (de 16,7) | 2,5–5 ms | 7–14 ms |

      Em 640×480 o caminho lento não pesa. Em 1920×1440 ele leva ~5–8 ms,
      metade do quadro: com o `retro_run` em 12–14 ms apareceram 7–13
      quadros/s acima do orçamento. Decisão: fazer A1 e A2.
- [x] `done` — A1. Readback assíncrono com PBO (2026-10-02): dois PBOs
      em revezamento. O `glReadPixels` do quadro N vai pra um (byte
      offset no buffer, refpage `glReadPixels`), e o outro, com o N-1, é
      mapeado com `glMapBufferRange`, que só volta "once all pending
      operations on the buffer object have completed" (refpage): isso já
      sincroniza, sem `glFinish`. 1 quadro de latência; o 1º quadro do jogo
      não sai. GL/GLES ≥ 3.0; `REEMU_GL_PBO=0` ou falha no mapeamento volta
      ao síncrono. Teste `pbo_readback_delivers_the_previous_frame` (cor e
      orientação do quadro anterior) passou num WGL 3.3 real. Falta medir
      (A3).
- [x] `done` — A2. Inversão das linhas na GPU (2026-10-02): em vez de
      `flip_rows_in_place` na CPU (~0,75 ms/quadro em 1920×1440), o
      `read_pixels` faz um `glBlitFramebuffer` com o destino de cabeça pra
      baixo pra um FBO à parte e lê dele ("If either the source or
      destination rectangle specifies a negative dimension, the image is
      reversed", EXT_framebuffer_blit; FBO separado porque blit no mesmo
      buffer com sobreposição é indefinido). Só com GL/GLES ≥ 3.0 (refpage
      do `glBlitFramebuffer`); abaixo disso, ou se o FBO falhar, continua na
      CPU. Teste `fbo_clear_and_readback` estendido pra conferir a
      orientação; passou num contexto WGL 3.3 real (RTX 3060). Saiu de outro
      jeito que o planejado (`flip_y` até o wgpu): assim o protocolo entre
      os processos não muda.
- [x] `done` — A3. Medição depois da A1 e da A2 (2026-10-02, Jet Set
      Radio em 1920×1440, 10,5 MB/quadro, RTX 3060): `glFinish` 0,00 ms,
      flip na CPU 0,00 ms, leitura ~2,0–2,5 ms (só a cópia do PBO já
      pronto). O caminho lento caiu de ~5–8 ms pra ~2–2,5 ms por quadro. O
      resto (leitura + ~1,3 ms de envio) é a cópia de CPU de 10,5 MB; só a
      fase B tira. 0 quadros perdidos, intervalo cravado.
- [x] `done` — A4. Ritmo core × monitor (achado no A0, não é do
      readback). Medido em 2026-10-02 com o `perf vídeo` dividido
      (`e912b1c`): ~15,6 dos ~16,7 ms do "render" são espera no
      `get_current_texture`; shaders + submit + present ficam abaixo de 1
      ms. Igual com Mailbox/latência 2 e com latência 1. Pela spec Vulkan
      (`VkPresentModeKHR`), o Mailbox não deveria esperar o refresh; aqui
      espera. A forma como o driver NVIDIA apresenta uma janela composta
      no Windows não está na doc da Khronos (não verificado).
      **Causa: deslize de fase.** O core-host roda no relógio próprio
      (60,0 fps) e o monitor a 59,8 Hz (o pump faz 59,8 voltas/s). Os
      quadros chegam cada vez mais cedo em relação ao refresh, a espera
      cresce até um refresh inteiro e então sobra 1 quadro ("1 perdidos"),
      e o ciclo recomeça a cada ~5 s. A queda da espera coincide com os
      segundos de quadro perdido. Pro jogador: tranco a cada ~5 s e
      latência que oscila entre ~1 e ~2 quadros, em qualquer modo de
      present.
      **Correção proposta:** core no ritmo do monitor. (1) Medir o refresh
      real (Windows: conferir na doc da Microsoft a API certa, provável o
      timing de composição do DWM). (2) Core-host roda nesse período; a
      diferença de ~0,3% no áudio é absorvida pelo Dynamic Rate Control da
      etapa 06. (3) Alinhar a fase: gerar o quadro logo depois do refresh,
      pra espera no acquire ficar perto de zero.
      **Implementado em 2026-10-02, falta validar:** o pump mede o período
      do monitor pelos acquires que bloquearam (`VblankEstimator`) e manda
      `ToChild::VsyncTick` depois de cada present. O core-host
      (`VsyncLock`, em `pacing.rs`) prende o ritmo ao monitor quando o
      período fica a até 0,4% do budget por 30 ticks seguidos, e volta ao
      `Pacer` fora disso ou sem tick por 1,5 quadro.
      `REEMU_VSYNC_PACING=0` desliga.
      **1º teste (2026-10-02, Mailbox + latência 1, sem querer: a variável
      do teste 2 ficou no PowerShell):** com latência 1 o acquire quase não
      bloqueia (~0,03 ms) e o pump não perdeu quadro em ~60 s. O lock
      travava com ticks esparsos e esperava 1,5 quadro pelo tick: intervalo
      de 36 ms a cada 5–9 s. Corrigido: só trava com tick sem buraco de 2
      quadros; travado, espera só até o prazo normal (+1 ms) e destrava
      depois de 3 faltas; tick atrasado não gera quadro extra. Falta
      validar de novo, e comparar latência 1 × 2 com as variáveis limpas
      (pode ser que latência 1 deva virar o padrão).
      **2º teste (latência 1 de novo):** fora do lock o vídeo ficou liso
      (acquire ~0,03 ms, core 16,68 ms). O lock engatou e funcionou (60
      quadros a 16,72 ms, 0 perdidos), mas caía depois de cada travada
      interna do flycast (`retro_run` de 76–83 ms): a fila de present
      esvaziava, os acquires não bloqueavam e 3 faltas destravavam, com
      23–24 ms a cada entrada e saída. Agora destrava só depois de 30
      faltas. Falta testar o caso com latência 2 (variável limpa).
      **3º teste e decisão (2026-10-02):** travado, o core caía pra 48–56
      fps com intervalos de ~25 ms (tick intermitente com latência 1). Fora
      do lock, latência 1 deu 60 fps cravados, 0 perdidos e acquire de
      ~0,03 ms; com latência 2 (teste anterior) eram ~15,6 ms e 1 perdido a
      cada ~5 s. **Latência 1 virou o padrão e o lock ficou opcional**
      (`REEMU_VSYNC_PACING=1`). Pendente: validar latência 1 em outra GPU
      (AMD/Intel) e no Linux/Wayland; o deslize de fase de 0,3% continua
      (o Mailbox descarta o quadro sobrando sem tranco visível).
      **4º teste:** com latência 1 e o binário novo, o acquire voltou a
      esperar ~14,5 ms com 1 quadro perdido a cada 2–4 s. A latência 1 só
      muda quando o deslize aparece, não resolve.
      **Troca de abordagem (2026-10-02): casar o ritmo em vez de travar no
      tick.** O `VsyncLock` saiu. O pump manda o período do monitor uma vez
      por segundo (`ToChild::DisplayPeriod`), medido por soma de refreshes
      inteiros (`VblankEstimator`; teste com jitter de ±0,8 ms: erro abaixo
      de 0,05%). O core-host (`RateMatch`) usa esse período no `Pacer` se
      estiver a até 0,4% do pedido pelo core (`Pacer::set_period`, sem
      salto de fase), senão o do core. O core nunca espera o monitor.
      `REEMU_VSYNC_PACING=0` desliga. Falta validar no jogo: o log do
      core-host mostra `ritmo: casado com o monitor`, e o `perf vídeo` deve
      ficar sem quadros perdidos.
      **Validado no Windows (2026-10-02, flycast, RTX 3060):** `alvo 59.8`
      (casado), 0 quadros perdidos em todos os segundos, espera no acquire
      estável em 14,5–14,7 ms (sem o serrote de 4 → 16,7 ms) e intervalo
      do core cravado em 16,73 ms. Pendente fora daqui: validar numa
      AMD/Intel e no Linux/Wayland.
- [x] `done` — Testes de integração do `emu-session` no Windows (corrigido em
      2026-10-08: `RETRO_API` = `__declspec(dllexport)` no `testcore.c`, como o
      `libretro.h` oficial; workspace inteiro passa no Windows). Era: o core de
      teste (`testcore_path`) carrega sem `retro_set_environment`
      ("GetProcAddress failed"), e os 9 testes de `tests/session.rs`
      falham. Já falhavam antes de 2026-10-02 (conferido com `git stash`).
      Provável: a DLL de teste não exporta os símbolos no Windows.
- [x] `done` — A5. Áudio em dobro no flycast em jogos a 30 fps. **Causa
      (fonte do flycast, `shell/libretro/libretro.cpp`):** com Threaded
      Rendering, o `retro_run` repete `emu.render()` até achar um quadro
      novo; num jogo a 30 fps, cada chamada emula 2 refreshes e o áudio sai
      em dobro. **Correção:** o ReEmu liga por padrão a opção
      `reicast_detect_vsync_swap_interval` ("Detect Frame Rate Changes";
      `FRONTEND_DEFAULTS` em `core-loader-desktop/src/coreopts.rs`), e o
      core avisa por `SET_SYSTEM_AV_INFO` quando o jogo muda de taxa.
      Validado no Jet Set Radio (2026-10-02): 30 chamadas/s e 88.284
      amostras/s de áudio contra ~88.282 esperadas. Jogo de taxa instável
      (Ecco, Unreal Tournament) pode desligar a opção por jogo.
- [x] `done` — B1 (2026-10-11): `domain::gpu_interop::interop_compatible`
      (4 extensões GL + 2 Vulkan + deviceUUID e driverUUID iguais); o app
      manda o `VkInteropId` no `Load`, o filho compara com o contexto WGL e
      registra no log. RTX 3060: tudo presente e UUIDs idênticos — interop
      possível. Testes `wgl_interop_caps_read_this_gpu` e
      `vk_interop_id_reads_this_device` (`--ignored`, GPU real). Texto
      original: Detectar suporte nos dois lados: extensões GL
      `GL_EXT_memory_object`, `GL_EXT_memory_object_win32`,
      `GL_EXT_semaphore` e `GL_EXT_semaphore_win32` no contexto WGL do filho;
      `VK_KHR_external_memory_win32` e `VK_KHR_external_semaphore_win32` no
      device do wgpu. Conferir se é a mesma GPU (UUID do device no GL e
      `VkPhysicalDeviceIDProperties` no Vulkan; a conferir na
      `EXT_external_objects.txt`). Sem suporte, segue no readback.
- [x] `done` — B2 (2026-10-11, atrás de `REEMU_GL_INTEROP=1` até o B5):
      `gpu/win_interop.rs` abre o device com as extensões Win32, aloca 3
      imagens exportáveis (memória dedicada, handle NT opaco), embrulha no
      wgpu e duplica os handles pro filho; `ToParent::InteropRequest` →
      provedor do app (`EmuSession::set_interop_provider`) →
      `ToChild::InteropImages`. Testado na RTX 3060 de ponta a ponta
      (`win32_interop_ring_reaches_the_core_process`) e com as camadas de
      validação, sem nenhum VUID. Texto original: App (Vulkan) aloca um anel de 2–3 imagens exportáveis
      (`VkExportMemoryAllocateInfo`, tipo opaco Win32), pega o handle NT de
      cada uma, duplica pro processo do core-host (`DuplicateHandle`) e
      manda o valor pelo pipe. Hoje o pipe não passa handle inline
      (`transport_win.rs`), então vai uma mensagem nova em `ToChild`.
      Importar no wgpu como textura (o mesmo `texture_from_raw` do
      `dma_buf` do Linux).
- [x] `done` — B3 (2026-10-11, atrás de `REEMU_GL_INTEROP=1`): o
      `GlContext` do Windows importa o anel no próximo quadro
      (`glCreateMemoryObjectsEXT` → `DEDICATED_MEMORY_OBJECT_EXT` →
      `glImportMemoryWin32HandleEXT` → `TEXTURE_TILING_EXT` ótimo →
      `glTexStorageMem2DEXT(GL_RGBA8)`) e o `bind_write_slot` gira o color
      attachment do FBO entre as texturas; o quadro ainda sai por readback.
      Os handles ficam abertos até o anel sumir (a spec do GL não diz que
      dá pra fechar logo depois do import). Do lado Vulkan, a imagem passou
      a ter todos os usos do formato e `MUTABLE_FORMAT` (issues 13 e 17 da
      EXT_external_objects). Teste: `win32_interop_ring_imports_into_gl`
      (RTX 3060, camadas de validação sem VUID).
- [x] `done` — B4 (2026-10-11): dois semáforos binários exportáveis por
      imagem (molde do `open_gl_interop` do Vulkan-Samples): `done` (o GL
      sinaliza no fim do quadro, `GlContext::hand_over_slot`, com a textura
      em `GL_LAYOUT_SHADER_READ_ONLY_EXT`) e `free` (o app sinaliza ao
      terminar de ler; o `bind_write_slot` espera antes de redesenhar no
      slot). Vão no `InteropImages` com a memória; o filho importa com
      `glImportSemaphoreWin32HandleEXT`. Teste de ida e volta
      `win32_interop_semaphores_round_trip` (RTX 3060, sem VUID). Em uso
      real só a partir do B5 (o `hand_over_slot` ainda não é chamado no
      quadro do core).
- [x] `done` — B5 (2026-10-11): o quadro do core GL sai pelo pipe como
      `FrameKind::Hardware` com o índice do slot do anel; o app amostra a
      imagem compartilhada esperando o `done` e sinalizando o `free` na
      mesma submissão do wgpu (`add_wait_semaphore`/`add_signal_semaphore`)
      e, depois de submeter, avisa o filho (`ToChild::InteropSlotFree`) —
      o GL só espera um `free` já enviado. Quadros descartados devolvem o
      slot do mesmo jeito (`take_dropped_interop_slots` → `flush_interop`).
      Sem slot livre, o quadro vai pelo readback (nunca trava). **Ligado
      por padrão**; `REEMU_GL_INTEROP=0` força o readback. Medido na RTX
      3060: mupen64plus_next (GoldenEye, Mario Kart 64) ~59 fps pelo anel,
      flycast (Soulcalibur) 700 quadros sem nenhum readback; orientação e
      cores conferidas num PNG; camadas de validação sem VUID.
- [x] `done` — B6 (2026-10-11, NVIDIA): camadas de validação com a de
      sincronização (`VK_KHRONOS_VALIDATION_VALIDATE_SYNC=true`, do
      `Config/vk_layer_settings.sh` do SDK 1.4.363) sem nenhum aviso em
      todos os testes do interop, com mupen64plus_next e flycast; um
      conflito plantado de propósito gerou `SYNC-HAZARD-WRITE-AFTER-WRITE`,
      o que prova que a camada estava ativa. Medido contra o readback da fase A:
      flycast em 1920×1440, processo do core 4,45 → 1,27 ms/quadro, app
      5,12 → 2,14 ms/quadro, 10,5 MB/quadro a menos e 1 quadro a menos
      de latência (o PBO entregava o quadro anterior).
- [ ] `todo` — B6b. Repetir o B6 numa GPU AMD e numa Intel (esta máquina só
      tem a RTX 3060): `win32_interop_*` com as camadas de validação e
      `REEMU_TEST_GL_CORE`/`REEMU_TEST_GL_ROM`.

**Fase C — cores Vulkan no Windows**

- [x] `done` — C1. Cores Vulkan in-process no Windows (2026-10-02, RTX 3060).
      flycast, Beetle PSX HW, PPSSPP (forçado) e mupen64plus_next com
      ParaLLEl-RDP rodam, salvam/restauram estado e descarregam; com as
      camadas de validação, **nenhum** `VUID`/`SYNC-HAZARD` (teste
      `vk_core_real_rom`, agora também no Windows). Correções que isso
      exigiu: todas as entradas do core na mesma thread (`on_vk_thread`, o
      libco do mupen usa fibers), `context_destroy` antes de descarregar um
      core Vulkan, instância 1.3, `timelineSemaphore` no hook do
      `vkCreateDevice` e dois shaders WGSL. Ver `docs/historico.md`.
- [x] `done` — C2. Vulkan automático no Windows (2026-10-02): a rota
      in-process escolhe sozinha os cores da lista (`VK_CAPABLE_CORES`:
      flycast, Beetle PSX HW, mupen64plus_next com `parallel`), como no
      Linux. Validado com `vk_core_real_rom` sem `REEMU_HW`, e o mupen sem
      `parallel` segue no processo filho. Falta só conferir no app, sem a
      variável.
- [x] `done` — Medir o vazamento de índices de TLS da rota Vulkan
      in-process (2026-10-11, teste `vk_core_tls_leak`, 8 trocas de jogo
      por core): flycast e mupen64plus_next (ParaLLEl) perdem **1 índice de
      TLS por jogo**; Beetle PSX HW, nenhum; FLS, nenhum nos três. Partindo
      de ~1005 livres, o app abortaria ("out of TLS indexes") depois de
      ~1000 trocas numa sessão com esses dois cores. Risco distante, mas
      real — mais um motivo pro C3.
- [x] `done` — C3a (2026-10-11, opt-in `REEMU_VK_CHILD=1`): core Vulkan
      da lista no **processo filho**, com device próprio. O filho cria o
      device (ou chama o `create_device` do core, caso do Beetle e do
      flycast), submete o trabalho do core e copia a imagem por um passe de
      desenho (`textureLoad`, só exige `SAMPLED` — o flycast não dá
      `TRANSFER_SRC`) pra RGBA8 e dali pra CPU; o quadro vai pelo anel de
      memória, como o readback do GL. Teste `vk_core_in_child`: Beetle PSX HW
      e mupen64plus_next (ParaLLEl) a 60 fps, flycast rodando, imagens
      conferidas, camadas de validação sem VUID, e **0 índice de TLS
      perdido no app** trocando de jogo.
- [x] `done` — C3b (2026-10-11, ainda atrás de `REEMU_VK_CHILD=1`):
      zero-cópia do core Vulkan no filho. O filho escolhe a GPU do app pelo
      UUID, liga as extensões Win32 (também no device que o flycast cria,
      pelo hook `vk_hook`), importa o anel do app (mesmos parâmetros de
      imagem, `allocationSize` e `memoryTypeIndex`), desenha no slot, faz o
      *release* pra `VK_QUEUE_FAMILY_EXTERNAL` e sinaliza o `done`; o app
      faz o *acquire* (`AcquireCmds`) antes de amostrar. Teste
      `win32_interop_real_gl_core` com `REEMU_VK_CHILD=1`: flycast,
      mupen64plus_next (ParaLLEl) e Beetle PSX HW pelo anel, imagens
      conferidas, camadas de validação dos dois lados sem VUID.
- [x] `done` — C3c (2026-10-11): processo filho é o **padrão no Windows**
      pros cores Vulkan da lista (`REEMU_VK_CHILD=0` volta pro in-process; no
      Linux segue opt-in). Validação com sync nos dois processos sem nenhum
      aviso (flycast, mupen64plus_next com ParaLLEl, Beetle PSX HW); PPSSPP
      com `ppsspp_backend=vulkan` também roda (antes caía no filho). Medido
      contra o in-process: mesma taxa de quadros, e a thread de vídeo do app
      só amostra o quadro (~0,8–1,1 ms) em vez de também emular o core.

### Biblioteca

### Desempenho do caminho do core

Medir antes de otimizar: `REEMU_PERF=1 scripts/dev.sh` com um jogo pesado
(N64/PS1) e anotar as linhas `perf core`/`perf vídeo` (ver STEP_BY_STEP §4).
Feito em 2026-09-24 (ver `docs/historico.md`): pump acorda no frame
(perdia 12% dos frames), margem de spin adaptativa (33 → 6 ms/s de CPU),
áudio sem alocação por frame, canvas sem a 2ª cópia do frame.

Sem alocação por quadro no caminho software desde 2026-09-25 (pool de buffers
no `emu-session`, ver `docs/historico.md`).

### Funcionalidades

- [ ] `backlog` — **Melhorar os papéis de parede animados** (2026-11-18).
      Seis fundos entregues em 2026-11-20, com loops de 20 s a 900p,
      Fliperama a 60 fps e demais a 30 fps. Consumo da proteção de tela
      comparado no WebView2 com RTX 3060. Validar GPU integrada, telas
      de maior resolução e impacto na navegação e na abertura de jogos.
      [Avaliação e plano de implementação](docs/ai-context/27-papeis-de-parede-animados.md).

- [ ] `backlog` — **Compatibilidade total com cores libretro** (2026-11-18).
      Auditar o catálogo existente e integrar cada core faltante por
      versão e plataforma, ampliando os testes de boot, recursos e
      persistência. Começar por Windows e Linux x64 e acompanhar também
      os alvos e builds em falta.
      [Plano em etapas](docs/ai-context/26-compatibilidade-libretro.md) ·
      [Inventário com uma tarefa por core](docs/ai-context/inventario-libretro.md).
      - Recorte de 2026-12-03: 103 IDs com pacote fora do catálogo, com
        `flashem` e `bennugd` novos, e 94 sem pacote. Com a família VICE,
        os computadores, os consoles e os portáteis, faltam 70. Ordem de integração no
        [plano](docs/ai-context/26-compatibilidade-libretro.md#ordem-de-integração).
      - Etapa 1 feita (2026-12-03): `scripts/gen_core_catalog.py relatorio`
        gera o relatório de diferenças; `gerar` monta as entradas candidatas.
      - Família VICE integrada (2026-12-03): VIC-20, Plus/4, PET, CBM-II
        e CBM-5x0.
      - Computadores japoneses integrados (2026-12-03): PC-98 (np2kai e
        nekop2), PC-88 (quasi88), Sharp X1 (x1) e FM Towns (geartowns).
      - Outros computadores integrados (2026-12-05): Mac 68k (minivmac),
        Thomson MO/TO (theodore), PC/XT (virtualxt), Commander X16
        (x16emu), Galaksija (galaksija) e P2000T (m2000). O `oberon` ficou
        bloqueado: exige `SET_KEYBOARD_CALLBACK` e só se usa com teclado e
        mouse, que o ReEmu ainda não repassa aos cores.
      - Consoles integrados (2026-12-06): Channel F (freechaf), Super
        Cassette Vision (emuscv), Cassette Vision (pd777), HyperScan
        (hyperscanemu), Playdia (playdiaemu) e V.Flash (flashem). O PD777
        só entrega áudio por `SET_AUDIO_CALLBACK`, que o ReEmu passou a
        oferecer (uma chamada por quadro, depois do `retro_run`). Playdia e HyperScan com CUE e BIN na mesma pasta aparecem
        duas vezes na biblioteca.
      - Portáteis e dispositivos integrados (2026-12-06): PICO-8 (retro8),
        TI-83 (numero), Palm OS (mu), PocketStation (pokket), Tamagotchi P1
        (tamalibretro), Dingoo A320 (dingooemu), P/ECE (piece), SPMP8000
        (spmp8000emu), Native32 (native32emu), Java ME (squirreljme) e
        Z-Machine (mojozork). O loader passou a pôr um `\0` depois do
        conteúdo em memória (o Retro8 lê o cartucho como string C, como no
        RetroArch), recusa o Numero sem ROM da TI-83 (sem ela o core cai no
        save state e ao fechar) e ROM do Tamagotchi maior que 12 KiB.
        `wqxemu` e `mcsoftserve` só abrem sem conteúdo e entram no último grupo.
      - Longman 4980 integrado (2026-12-10): `gam4980` abre `.gam` avulso,
        ZIP e 7z no Windows x64 com firmware e programa sintéticos. A pasta
        identifica a plataforma sem disputar a extensão com o BBKEmu.
      - Plataformas clássicas concluídas (2026-12-12): o `nicaiemu` fica
        fora do catálogo, porque é o nome antigo do CoolbarEmu, já integrado
        (o repositório redireciona e o pacote do buildbot parou em
        2026-10-16, sem `.sig`). Ficam o `fsuae` (só Linux x64), o `oberon`
        e o `pcem` (bloqueados).
      - Supermodel integrado (2026-12-12): Sega Model 3 com sets do MAME em
        ZIP. O ReEmu já aceitava o OpenGL 4.1 core do renderizador New3D; a
        fumaça confirma o contexto e a recusa de um ZIP fora do `Games.xml`.
        Falta testar com um jogo de verdade (imagem, áudio, save state,
        NVRAM, pistola e volante) e o Legacy3D.
      - OpenLara integrado (2026-12-12): Tomb Raider clássico pela pasta do
        jogo. O core cai com arquivo que não é fase, então o loader confere o
        número mágico da fase e recusa ZIP antes de carregar a DLL. Falta
        testar com os dados do jogo (contexto de GPU, imagem, áudio e saves).
      - Boom 3 integrado (2026-12-12): motor do Doom 3 com os `.pk4` do
        jogo. O ReEmu aceita o OpenGL 4.3 core que ele pede; sem
        `default.cfg` o motor encerra o processo, então o loader confere
        antes. Falta testar com os dados do jogo e o renderizador Vulkan.
      - 3D Engine integrado (2026-12-12): demonstração técnica do libretro GL
        que abre modelos `.obj` e imagens `.png`/`.jpg` numa pasta
        `3D Engine`. Pede OpenGL de compatibilidade, que o ReEmu já aceitava.
        Falta testar controle, JPG e modelo com material no app.
      - Nuance integrado (2026-12-12): NUON com OpenGL 2.1 de
        compatibilidade e os três `.cof` do emulador em `system/nuance/`
        (na tabela de BIOS). Falta testar com um jogo.
      - **Contexto OpenGL abaixo de 3.2 (não corrigido, mexe na GPU):** o
        core-host sobe a versão principal para 3 e mantém a secundária, então
        um pedido de 2.1 vira 3.1. Pela `WGL_ARB_create_context`, um contexto
        3.1 "may or may not" ter a `GL_ARB_compatibility`; pedidos até 3.0
        garantem compatibilidade. Na NVIDIA funciona; conferir em AMD, Intel
        e Mesa (o caminho EGL faz o mesmo) antes de mudar `create_platform`
        em `gl_context.rs`.
      - EDuke32 integrado (2026-12-12): Duke Nukem 3D com o DUKE3D.GRP numa
        pasta `Duke Nukem 3D`. Sem GAME.CON o core encerra o processo, então
        o loader confere o GAME.CON e a PALETTE.DAT antes. O código do port
        não está publicado num endereço legível: comportamento só testado.
        Falta testar com os dados do jogo.
      - UZDoom integrado (2026-12-12): segundo core do Doom, ao lado do
        PrBoom (que continua o padrão). Rodou o Freedoom 2 com imagem e áudio
        no OpenGL de compatibilidade. Sem IWAD o core pede
        `RETRO_ENVIRONMENT_SHUTDOWN`, então o loader confere o IWAD antes.
      - **`RETRO_ENVIRONMENT_SHUTDOWN` não é atendido:** o core-host
        responde `false` e a sessão continua com a tela preta (visto no
        UZDoom sem IWAD). Avaliar encerrar a sessão com um aviso.
      - Vircon32 integrado (2026-12-12): console virtual com a BIOS
        embutida, OpenGL core 3.0. O loader confere a assinatura `V32-CART`;
        Rewind desligado pelo tamanho do estado. Rodou o "Simple Tennis".
      - doukutsu-rs integrado (2026-12-12): plataforma nova `cavestory`,
        abre o `Doukutsu.exe` freeware (só ele vira jogo na pasta), OpenGL
        core 2.1. O loader confere a pasta `data`. O Quit do menu do jogo
        pede SHUTDOWN (item acima).
      - The Powder Toy integrado (2026-12-12): plataforma nova `powdertoy`,
        abre um save `.cps`; desenha por software apesar do Core Info. O
        loader confere o cabeçalho do save (sem ele o processo cai); Rewind
        desligado. Falta o ReEmu repassar mouse/pointer aos cores (o jogo
        é feito para mouse; hoje vai pelo RetroPad).
      - Omicron integrado sem execução (2026-12-12, decisão do dono do
        projeto): só tem pacote para Linux x64. O catálogo ganhou a marcação
        de core só de Linux (`LINUX_ONLY`): some da lista e do download no
        Windows. O loader confere o `omicron.jar` em `system/omicron` e o
        Java. **Pendente:** rodar num Linux x64, no
        [backlog](#testes-em-linux-x64).
      - Azahar integrado (2026-12-12): 3DS em OpenGL core 4.3, duas telas
        empilhadas (400x480), toque pelo analógico direito. O loader mostra
        em português o motivo da recusa do core (ROM criptografada,
        formato). Pendentes: áudio com jogo real (homebrew precisa do
        firmware DSP), Vulkan (mudaria a rota de GPU; avisar antes), mouse
        e pointer como toque.
      - Citra integrado (2026-12-12): 3DS em OpenGL, ao lado do Azahar (que
        segue o padrão pela ordem do catálogo). Pede OpenGL core 3.3, mas o
        renderizador usa funções do 4.x e caía com o contexto exato; o WGL
        passou a criar o contexto core da versão mais alta até a pedida,
        como o RetroArch. Sem as chaves AES, ROM criptografada e arquivo
        inválido dão a mesma recusa. Pendentes os mesmos do Azahar.
      - Citra 2018 integrado (2026-12-12): mesmo caminho do Citra, sem save
        state (o core devolve tamanho 0). Ele termina o quadro com o scissor
        ligado (240x400), o que cortava a tela de cima no blit de inversão
        do ReEmu; o blit passou a desligar o scissor e devolvê-lo depois.
      - Panda3DS integrado (2026-12-12): experimental pelo Core Info; pede
        OpenGL core 4.1 e roda nas duas telas, também pelo anel do app. Sem
        save state (tamanho 0) e sem toque no ReEmu: o core só lê toque por
        mouse ou pointer. Recusa sem mensagem; o loader escreve a dele. O
        áudio vem desligado por padrão (`panda3ds_use_audio`) e o homebrew
        de teste não gerou amostras nem com ele ligado: não verificado.
      - ParaLLEl DC integrado só em OpenGL (2026-12-12): alternativa ao
        Flycast no Dreamcast, NAOMI e Atomiswave, que segue o padrão pela
        ordem. Roda sem BIOS (HLE do próprio core) e pelo anel do app.
        Rodada Vulkan/Direct3D feita no mesmo dia: a opção do app
        `reemu_renderer` oferece OpenGL (padrão), Vulkan, D3D11 e D3D12, e
        o Vulkan entra em `VK_CAPABLE_CORES` só com a escolha explícita,
        como o Dolphin. As quatro APIs e o renderizador por compute
        (`reicast_rendering_method`, Vulkan e D3D12) passaram pelo anel do
        app com o MSR; falta exercitar cenas 3D de jogo.
      - Play! integrado (2026-12-13), primeiro piloto da etapa 6:
        alternativa ao LRPS2 no PS2, em OpenGL core 3.2 e sem BIOS. Ele
        grava config e memory cards na pasta pessoal do usuário, ignorando
        os diretórios do libretro; o filho deste core parte com uma pasta
        pessoal própria em `<saves>/play_libretro` (decisão do dono do
        projeto). Limite no Windows: Documentos movido para caminho fixo
        (OneDrive) volta a receber os saves. Pendentes jogo além da
        abertura e memory card num jogo; Linux no
        [backlog](#testes-em-linux-x64).
      - PCEE2 integrado (2026-12-13): o PCSX2 atual (v2.9) como terceira
        opção de PS2, com BIOS obrigatória em `pcsx2/bios`. Vulkan é o
        padrão e vai para a rota Vulkan do filho mesmo sem a opção salva
        (`VK_BY_DEFAULT_CORES`); passou pelo anel do app. O loader troca
        `/` por `\` no caminho do jogo para ele no Windows. Revisão no
        mesmo dia: memory cards na pasta do LRPS2 (`<system>/pcsx2/memcards`,
        que o save na nuvem já lê), pelo padrão do ReEmu para a opção
        `pcsx2_memcard_folder`; paraLLEl-GS na rota Vulkan, testado pelo
        anel. O OpenGL no Windows segue fora: com o driver NVIDIA, o WGL
        recusa compartilhar um contexto current em outra thread, e é assim
        que o core cria o contexto da GS; a correção é no core (issue no
        upstream ainda não aberta, por decisão do dono do projeto).
        Pendente: salvar e carregar num jogo pelo app; Linux no
        [backlog](#testes-em-linux-x64).
      - Cemu integrado (2026-12-13): Wii U, em Vulkan por padrão pela
        rota do filho (`VK_BY_DEFAULT_CORES`, aprovado pelo dono do
        projeto) e em OpenGL 4.5 pela opção `cemu_gpu_api`. As chaves de
        disco (`Cemu/keys.txt`) entraram como arquivo de sistema opcional
        do Wii U em Configurações › BIOS; só `.wud`/`.wux` precisam delas.
        `mlc01` em `<saves>/Cemu/mlc01`. Sem save state. Pendentes: jogo
        além da abertura e saves num jogo pelo app, toque do GamePad num
        jogo (o pointer entrou no item abaixo), `.wua`/`.rpx`, atualizações
        e DLC; Linux no [backlog](#testes-em-linux-x64).
      - Toque na tela pelo mouse (2026-12-13, aprovado pelo dono do
        projeto): o ReEmu responde `RETRO_DEVICE_POINTER` (porta 0, um
        toque) com o mouse sobre a imagem do jogo, no Windows com o vídeo
        nativo; o pump amostra cursor e botão, o compositor diz onde
        desenhou a imagem, e o toque vai ao filho por `ToChild::Pointer`
        (fora do netplay). Serve ao GamePad do Cemu e ao toque dos cores de
        3DS e DS que leem pointer. Pendentes: testar num jogo (Cemu,
        Panda3DS, Azahar, melonDS), o modo `<canvas>`, o mouse relativo
        (`RETRO_DEVICE_MOUSE`, The Powder Toy e cores de PC) e a curvatura
        de shaders CRT (o toque segue o retângulo sem curvatura); Linux no
        [backlog](#testes-em-linux-x64).
      - RPCS3 integrado (2026-12-13): PlayStation 3, em Vulkan por padrão
        pela rota do filho (`VK_BY_DEFAULT_CORES`, aprovado pelo dono do
        projeto) e em OpenGL pela opção `rpcs3_renderer`. O firmware
        (`rpcs3/PS3UPDAT.PUP`) entrou como arquivo de sistema obrigatório
        do PS3 em Configurações › BIOS; o core o instala em
        `rpcs3/dev_flash` no primeiro jogo. O `reemu-core-host` passou a
        reservar 8 MiB de pilha no Windows (`build.rs`, aprovado pelo dono
        do projeto): com 1 MiB uma thread do RPCS3 estourava no boot em
        Vulkan. HD do console e saves em `<system>/rpcs3/dev_hdd0`. Sem
        save state. Pendentes: jogo além da abertura e saves num jogo pelo
        app, jogos em pasta (`PS3_GAME`/`EBOOT.BIN`), PKG e instalação em
        `dev_hdd0/game`; Linux no [backlog](#testes-em-linux-x64).
      - Vita3K integrado (2026-12-14): PS Vita, em Vulkan por padrão pela
        rota do filho (`VK_BY_DEFAULT_CORES` com `auto` e `Vulkan`,
        aprovado pelo dono do projeto) e em OpenGL 4.4 pela opção
        `vita3k_backend_renderer`. O firmware entrou em Configurações ›
        BIOS como três arquivos em `vita3k/`: `PSVUPDAT.PUP` e
        `preinst.pup` obrigatórios, `font.pup` opcional, com os MD5 da
        3.74 conferidos nas URLs da Sony; o core os instala no primeiro
        jogo. Cartão de memória (`ux0`, com os saves) em
        `<system>/vita3k/ux0`. Sem save state. Testado com o homebrew
        vitaSnake (GPL-3.0). Pendentes: um jogo comercial, PKG com licença
        (`.zrif`/`.rif`/`work.bin`), modo Install, atualizações e DLC,
        jogos em pasta (`eboot.bin`) e o toque num jogo (o core lê o
        `RETRO_DEVICE_POINTER` da porta 0 como toque frontal, e com L2
        segurado como o traseiro: `libretro_input.cpp`); Linux no
        [backlog](#testes-em-linux-x64).
      - xemu integrado (2026-12-14): Xbox, em Vulkan 1.3 por padrão pela
        rota do filho (`VK_BY_DEFAULT_CORES`, aprovado pelo dono do
        projeto) e em OpenGL 4.0 pela opção `xemu_renderer`. O boot ROM
        (`xemu/mcpx_1.0.bin`) e a BIOS flash
        (`xemu/Complex_4627v1.03.bin`) entraram como arquivos de sistema
        obrigatórios do Xbox, com os MD5 do `System.dat`; o HD
        (`xbox_hdd.qcow2`, com os saves e o xemu-dashboard) e a EEPROM o
        core cria em `<system>/xemu`. O catálogo passou a mapear "Xbox"
        para `xbox`. Testado com Burnout (XISO). Pendentes: jogar além da
        abertura, saves no HD pelo app, o save state (o core implementa,
        ao contrário do que diz a documentação), `.iso` de redump (precisa
        virar XISO), `.chd` e os jogos de Chihiro; Linux no
        [backlog](#testes-em-linux-x64).
      - Xenia Edge integrado sem teste com imagem (2026-12-14): Xbox 360,
        em Vulkan pela rota do filho (`VK_BY_DEFAULT_CORES`, aprovado pelo
        dono do projeto), com o `create_device` da negociação v1 do core.
        Sem BIOS; saves, TUs, DLC e caches em `<system>/Xenia-Edge`. O
        catálogo passou a mapear "Xbox 360" para `xbox360`. Não havia jogo
        de Xbox 360 para testar (a pasta da biblioteca está vazia, e não se
        achou homebrew de distribuição livre que rode no Xenia — não
        verificado): conferidos só o device criado pelo core no filho e o
        lançamento, com um XEX falso que o core recusa. Pendentes: imagem
        num jogo, controles, saves em `content/`, `.m3u` multidisco, TUs e
        DLC, e o Direct3D 12 (`xenia_graphics_api=d3d12`, que hoje o loader
        recusa e o core encerra o load) pelo
        [roteiro de GPU](docs/ai-context/24-direct3d-por-core.md); Linux
        no [backlog](#testes-em-linux-x64).
      - **Ordem concluída:** os pilotos de outros consoles (etapa 6)
        terminaram. Engines, aplicativos e utilitários (etapa 4) ficam em
        backlog para outro momento (decisão do dono do projeto,
        2026-12-14); a lista está no
        [plano em etapas](docs/ai-context/26-compatibilidade-libretro.md#ordem-de-integração).
      - **Ordem aprovada em 2026-12-07:** concluir plataformas clássicas,
        depois integrar os cores com rota gráfica, 3DS e Dreamcast, e os
        pilotos de outros consoles. Engines, aplicativos e utilitários ficam
        para o fim da fila.

- [ ] `backlog` — **Suporte ao Dolphin libretro (GameCube e Wii)** (2026-11-18).
      Integrar catálogo, formatos e arquivos `Sys`. Validar GameCube com
      OpenGL e controle convencional, depois Wii com controles emulados.
      Vulkan e D3D11 têm validações próprias.
      [Plano do Dolphin](docs/ai-context/25-dolphin-libretro.md).

- [ ] `backlog` — **Pesquisar DirectX para compor as telas do ReEmu**
      (pedido em 2026-12-03). Avaliar o backend DX12 do wgpu como opção em
      Configurações › Vídeo. Hoje toda a cópia zero depende do Vulkan do
      compositor: os cores Vulkan usam o mesmo `VkDevice`, o OpenGL passa
      por memória compartilhada com o Vulkan e o D3D11 é importado no
      Vulkan. Pesquisar antes de planejar, na documentação oficial (Microsoft
      Learn: Direct3D 12 e recursos compartilhados; docs.rs do wgpu):
      - como o D3D12 abre as texturas compartilhadas do D3D11;
      - como um core Vulkan exporta quadros para o D3D12;
      - se existe um caminho oficial do OpenGL para o D3D12 (não verificado).

      Mudança estrutural: avisar antes de implementar.

- [ ] `backlog` — **Detectar recursos extras por core e versão.** Registrar
      callbacks e disponibilidade no loader e na interface. [Plano](docs/ai-context/28-recursos-extras-libretro.md#0-detectar-recursos-por-core-e-versão).
- [ ] `backlog` — **Redes próprias do PPSSPP e melonDS DS.** Validar ad hoc
      no PSP, Nintendo Wi-Fi Connection no DS e multiplayer local de DS em LAN
      cabeada. [Plano](docs/ai-context/28-recursos-extras-libretro.md#1-redes-próprias-do-psp-e-do-ds).
- [ ] `backlog` — **Cabo Link e subsistemas.** Testar Link local em TGB Dual,
      DoubleCherryGB e SameBoy. Implementar seleção de dois cartuchos no
      SameBoy e Slot-2 no melonDS DS. [Plano](docs/ai-context/28-recursos-extras-libretro.md#2-cabo-link-local-e-múltiplas-mídias).
- [ ] `backlog` — **Netplay por controles sincronizados.** Decidido em
      2026-12-04 (issue #113, RFC da TellurianCorp): começa **pela
      internet**, não pela LAN; as dependências do RFC podem entrar
      (`twox-hash`, `quinn`, `rustls`, `rcgen`, `socket2`, e `turn` se o PR 4
      a escolher). Expandir depois para FCEUmm, Genesis Plus GX e FinalBurn
      Neo. [Plano](docs/ai-context/28-recursos-extras-libretro.md#3-netplay-por-controles-sincronizados).
- [ ] `backlog` — **Oferta de ROM no netplay: decidir depois.** O RFC da
      issue #113 propõe mandar a ROM de um ReEmu para o outro (desligado por
      padrão, teto de 64 MB, sem BIOS). Fica fora do upstream até a decisão
      do dono do projeto (2026-12-04); pesar o risco legal de distribuir ROM.
- [ ] `backlog` — **Multiplayer via Netpacket.** Implementar a interface
      Libretro e validar trocas no DoubleCherryGB, Wireless Adapter no gpSP,
      rede no DOSBox Pure e LAN no melonDS DS. [Plano](docs/ai-context/28-recursos-extras-libretro.md#4-redes-emuladas-via-netpacket).
- [ ] `backlog` — **Troca de disco no menu de pausa.** Expor Disk Control e
      validar jogos `.m3u` no PCSX ReARMed e Beetle PSX HW. [Plano](docs/ai-context/28-recursos-extras-libretro.md#6-troca-de-disco-no-menu-de-pausa).
- [ ] `backlog` — **Run-ahead e quadros preemptivos.** Começar pelo FinalBurn
      Neo e medir latência de entrada, desempenho e estabilidade. [Plano](docs/ai-context/28-recursos-extras-libretro.md#7-rewind-run-ahead-e-quadros-preemptivos).
- [ ] `backlog` — **Periféricos Libretro.** Expor pistola de luz no Flycast e
      exportação de PNG do Game Boy Printer no DoubleCherryGB. [Plano](docs/ai-context/28-recursos-extras-libretro.md#8-periféricos).

- [ ] `backlog` — **Conquistas e placares (RetroAchievements)**, pedido do
      dono do projeto (2026-10-28). Plano completo em
      [`docs/ai-context/16-retroachievements.md`](docs/ai-context/16-retroachievements.md):
      rcheevos (MIT) compilado num crate nosso; `rc_client` no processo do
      core; HTTPS pelo app com o User-Agent do ReEmu.
      - **Antes do código:** registrar o User-Agent com a equipe do RA. Sem
        isso o servidor rebaixa o hardcore para softcore. Tarefa do dono do
        projeto.
      - **Primeiro passo de código:** tratar o
        `RETRO_ENVIRONMENT_SET_MEMORY_MAPS`, que hoje cai em "não tratado".
- [x] `done` - **Cheats por código e banco `.cht` do libretro** (2026-12-11).
      Plano e fases futuras (cheats de memória) em
      [`docs/ai-context/17-cheats-rewind.md`](docs/ai-context/17-cheats-rewind.md).
      - Fases 0, 1, 2 e 5 entregues: quirks e `GET_SAVESTATE_CONTEXT`, cheats por código no menu de pausa com edição inline e busca, download sob demanda do `libretro-database` (com atribuição CC-BY-SA 4.0) e importação de arquivo `.cht` sem duplicatas, bloqueio automático e aviso no modo Hardcore do RetroAchievements. Cheats de memória (Fase 4) ficam como evolução futura no doc 17.
- [x] `done` - **Rewind em tempo real** (2026-12-11).
      Buffer circular em RAM com deltas XOR comprimidos em LZ4 no processo do core (`crates/core-loader-desktop/src/rewind.rs` e `crates/domain/src/rewind.rs`), orçamento configurável, intervalo (`stride`) por sistema/core (1 quadro nos leves, 3 nos intermediários e desligado nos pesados), atalho de segurar, áudio silenciado durante o retrocesso, respeito aos quirks de serialização e bloqueio em Hardcore e Netplay.
      Detalhes em [Cheats e rewind](docs/ai-context/17-cheats-rewind.md).

- [ ] `in-progress` — **Entrar com Alvanista, trazido do PR #1 em etapas:** núcleo, botão em Perfil, perfil no drawer e página Meu perfil (`/perfil`) publicados; falta testar o cartão com a conta real. A PR segue aberta para os extras, e não será feito merge da versão atual.
- [ ] `todo` — Avaliar integração **GameKave / Alvanista** (pedido do dono
      do projeto, 2026-10-20). A GameKave (Tellurian Corp) é a
      "infraestrutura de identidade gamer" por trás da Alvanista, rede social
      brasileira de jogos. API pública em OpenAPI 3.0
      (`https://api.gamekave.net/api-docs/openapi.json`), **v0.1.0**, 68
      endpoints, OAuth 2.0 (authorization code e client credentials) + JWT.
      - **Serve:** `games/{id}/assets` (capa, hero, logo, screenshots,
        manuais, trilha, vídeos; conquistas de Steam e RetroAchievements),
        `lists` (sincronizar a biblioteca com a coleção do perfil), `gas`
        (o app envia sinais de jogo assinados com HMAC, com limite por minuto,
        e o jogador ganha conquistas e nível no perfil).
      - **Não serve como fonte de metadados por enquanto:** não tem busca por
        nome nem por hash de ROM (só por ID); sem termos de uso, licença dos
        dados nem limites publicados; dados de jogos vêm do IGDB
        (`igdb_id`), então os termos do IGDB também contam. Inconsistência:
        a documentação diz que tudo exige token, mas
        `GET /games/filters/platforms` respondeu sem token.
      - **Antes de codar, perguntar à Tellurian:**
        1. termos de uso e licença dos dados (inclusive o que vem do IGDB);
        2. como registrar o ReEmu como cliente OAuth e como app do GAS, e se
           o client ID pode ir embutido num app de código aberto;
        3. limites de uso;
        4. se vai haver busca por nome e por hash de ROM;
        5. estabilidade da API (a 0.1.0 deve mudar).
      - **Escopo do protótipo (só se os termos permitirem):** opção
        "Conectar conta Alvanista" em Configurações › Perfil, via OAuth
        (token no chaveiro do sistema, como a chave do TheGamesDB),
        desligada por padrão, com consentimento explícito e botão para
        desconectar (LGPD). Começar só pelo que o ReEmu **envia**: sessões e
        tempo de jogo pelo GAS. Depois, hero e logo de jogos já identificados
        para o carrossel e a página do jogo. ScreenScraper e TheGamesDB
        continuam como fontes principais, e o app funciona sem a GameKave.
- [x] `done` - **Shader e proporção gerais nas Configurações:** a página do jogo só
      edita o próprio jogo (pedido do dono do projeto, 2026-10-31), e os valores
      por plataforma e para todos os jogos são editados em Configurações > Decorações > Shaders e Sistema > Opções. As opções por core já têm tela em Configurações >
      Cores > Configurações.
- [ ] `todo` — **Novas telas para a rede social** (pedido do dono do projeto,
      2026-10-31): a Alvanista será a rede social do ReEmu, então virão mais rotas
      como `/conquistas`, sem ícone na barra lateral e abertas pelo drawer de
      perfil. A primeira a seguir é "Minha rede", hoje desativada no drawer. As
      telas e os itens ainda não foram definidos, e a integração segue pendente
      do item acima e do PR #1.
- [ ] `todo` — **Novidades do Alvanista no hero da página inicial** (pedido do dono
      do projeto, 2026-10-31). Hoje o `HeroCarousel` só mostra jogos da biblioteca.
      - **O que existe (conferido em 2026-10-31):** o ReEmu usa `/me`, com escopo
        `profile:read`. O sitemap do site lista artigos, reviews, comunidades e
        trading. A API GameKave 0.1.0 tem `social/posts`, `social/communities` e
        imagens de jogos (`hero`, `logo`, `background`). Nenhuma das duas mostra
        um feed de novidades ou de promoções; a API do parceiro não publica
        documentação (`/api-docs` responde 404).
      - **Não fazer:** extrair conteúdo do HTML do site. Depende de uma fonte
        combinada com a Tellurian.
      - **Etapa 1, sem depender da Tellurian:** slides além de jogo no
        `HeroCarousel`. Sem conexão, convite para entrar no Alvanista. Conectado,
        "Jogando agora" do cartão, com a regra de 30 minutos, e novas badges.
      - **Etapa 2, combinar com a Tellurian:** endpoint público, sem exigir login,
        ex. `GET /api/partner/v1/home?lang=pt-BR`. Cada item: `id`, `kind` (`article`,
        `review`), `title`, `summary`, `image_url`,
        `url`, `starts_at`, `ends_at`, `sponsored`. Perguntar: quem faz a curadoria,
        limite de chamadas, direito de uso das imagens,
        e se o conteúdo tem filtro de idade.
      - **Etapa 3, no ReEmu:** buscar pelo Rust ao abrir o app, no máximo a cada
        algumas horas, com cópia no SQLite. Sem internet, só os slides locais. A
        tela nunca escolhe a URL: abrir só o site do Alvanista, no navegador do
        sistema (`is_site_url`), e parceiros somente com lista combinada.
      - **Conteúdo:** só artigos e reviews. Promoção paga não entra por enquanto
        (decisão do dono do projeto, 2026-10-31).
      - **Regras:** no máximo 2 novidades entre os slides, depois dos jogos; item
        vencido não aparece; opção em
        Configurações para desligar; nada durante o jogo; textos fixos em pt-BR, en
        e es; navegação por controle igual à dos outros slides.
- [ ] `blocked` — **Mais dados do Alvanista: aguardando resposta da Tellurian**
      (decisão do dono do projeto, 2026-10-31). Nada aqui começa antes disso. Base:
      especificação pública da GameKave 0.1.0, conferida em 2026-10-31, sem testar
      chamadas reais. O login atual só tem `profile:read`, então cada item depende
      de novas permissões.
      - **Perguntas para a Tellurian:**
        1. Quais escopos o ReEmu pode pedir, além de `profile:read`?
        2. Termos de uso, licença dos dados (inclusive os do IGDB) e limites?
        3. Busca de jogos por hash (CRC, MD5, SHA-1) e por nome com plataforma?
        4. Endpoint da lista de amigos, com presença e jogo atual?
        5. Como assinar os sinais do GAS em um app de código aberto sem expor a
           chave (chave por conta, por exemplo)?
        6. Há plano de guardar saves? Quem paga o armazenamento?
        7. Endpoint de artigos e reviews para o hero (item acima)?
      - **Ordem combinada:**
        1. **Exibir conquistas e troféus** em `/conquistas`
           (`gas/v1/users/{id}/achievements`, `trophies/users/{id}`). O
           RetroAchievements segue como fonte das conquistas dentro do jogo; somar
           os dados dele só se os termos permitirem.
        2. **Lista de amigos, só leitura**, na tela "Minha rede". Hoje a API só tem
           enviar pedido e ver um usuário por ID. Mostrar online e jogo atual é
           escolha do usuário, desligada por padrão.
        3. **Ganhar conquistas jogando** (`gas/v1/signals`), depois de resolver a
           chave da pergunta 5.
        4. **Saves na nuvem** (`done`, 2026-12-11): sincronização completa com o
           Alvanista nas quatro frentes. Parte 1, a máquina (#35): aparelho do Cloud
           Save da conta e Configurações > Sincronização. Parte 2, os game saves
           (`.srm` e afins com fallback por `crc32`/`game_uuid`, cartões de PS2, VMU,
           cartões `.raw`/`.gcp` e `.gci` de GameCube em `dolphin-emu/User/GC` na
           plataforma `gcn`, e pastas determinísticas `.zip` de PSP, Nintendo DS e
           Wii NAND `dolphin-emu/User/Wii/title/00010000`): sobem ao fechar o jogo,
           descem antes de abrir, conflito entre computadores pergunta e guarda a
           outra versão, histórico para voltar. Parte 3, os save states: sobem com o
           core e a versão, e os das outras máquinas descem quando os dois batem.
           Parte 4, as configurações e credenciais: copiadas de outra máquina por
           grupo, com backup e desfazer, mais sincronização criptografada de
           credenciais de emuladores.
      - **Metadados de jogos (`done`, 2026-11-26):** conectado ao Alvanista e com
        a chave ligada em Configurações > Metadados, o ReEmu resolve a biblioteca
        em lotes por hash, serial, nome e tamanho (`/api/partner/v1/games/resolve`),
        guarda hero, logo, tela de título e capturas no cache local por `game_uuid`,
        permite escolher o jogo manualmente (`/games/search` + `/games/claims`) e
        mantém ScreenScraper, TheGamesDB e busca pública como cascata de reserva
        e modo sem login (D129-D151). Vínculo em lote da biblioteca local com a
        Coleção do Alvanista (`alvanista_collection_sync_library`) entregue em 2026-12-10.
- [x] `done` - **Completar o perfil dos contatos em Minha rede** (2026-12-10).
      Reaproveita `ProfileLayout`, `ProfileHero`, `ProfileGallery` e `AchievementSeal`,
      consulta o cartão público (`/api/v1/public/profiles/:username`, respeitando
      perfis restritos) e os check-ins públicos filtrados pelo autor
      (`alvanista_contact_checkins`), exibindo bio, capa, nível, plano, selos,
      resumo no Alvanista, plataformas principais, jogos em comum com a biblioteca
      local, zerados e check-ins paginados, além de botão direto de mensagem.
- [ ] `in-progress` — **Notificações e chat do Alvanista** (2026-11-30): sino com as
      notificações da conta, avisos na tela (também durante a partida, com opção de
      desligar), tela Mensagens com conversas ao vivo, imagens no chat (ver e enviar
      pelo clipe, arrastando ou colando com Ctrl+V), início direto de conversa 1:1 a
      partir de Minha Rede e do perfil do contato, e Configurações › Perfil ›
      Notificações e chat.
      Depende do Alvanista 2.203.0 (escopos `notifications` e `chat`, upload de
      imagem). Falta:
      - títulos das notificações em espanhol (o Alvanista ainda manda em inglês);
      - conferir com a conta real depois do deploy do Alvanista, inclusive mandar
        e receber uma imagem pelo ReEmu e ver a mesma imagem no site.
      - responder a uma mensagem (citação, `feat/chat-reply`, 2026-12-18): código e testes
        prontos; a tela foi conferida em Chromium sem cabeça com o Tauri simulado (temas escuro e
        claro, teclado e controle simulado). Falta o app real no WebView2 e no WebKitGTK e um
        controle físico.
- [x] `done` - **Predefinições reais dos cores** (2026-12-11). Predefinições completas (`Desempenho`, `Normal`, `Qualidade` e `Personalizado`) em `packages/app-desktop/src/lib/corePresets.ts` e `GamePresets.tsx` para `ppsspp_libretro`, `mednafen_psx_hw_libretro`, `swanstation_libretro`, `pcsx_rearmed_libretro`, `mupen64plus_next_libretro`, `flycast_libretro`, `melonds_libretro`, `melondsds_libretro`, `dolphin_libretro` e `pcsx2_libretro` (chaves e escolhas conferidas nos `libretro_core_options.h` e nos schemas reais das DLLs instaladas), com fallback de escala de resolução nos demais cores 3D (`resolutionPreset`), bloqueio até a primeira execução do core (`needsRun`) e aviso quando o preset altera opções que exigem reabrir o jogo (`restartHint`). Detalhes em `docs/ai-context/21-opcoes-cores-por-cenario.md`.
- [ ] `todo` — **Carregar `.slangp` avulso na página do jogo** (dono do projeto, 2026-11-01): o botão apresentou erro e foi ocultado do dialog de shaders. Voltar em uma atualização futura, com o erro investigado.
- [ ] `todo` — Avaliar no futuro: **ports nativos (recomp/decomp)** como
      launcher externo (pedido do dono do projeto, 2026-10-17). Pesquisa e
      licenças conferidas no GitHub:
      - Ferramentas MIT: N64Recomp, RT64, XenonRecomp/XenosRecomp,
        libultraship. Runtime GPL-3.0: N64ModernRuntime. Ports GPL-3.0:
        Zelda64Recomp, UnleashedRecomp, PS2Recomp. CC0: n64decomp/sm64,
        2ship2harkinian. MIT: perfect_dark (fgsfds). Sem licença detectada
        (conferir no repositório): zeldaret/oot, zeldaret/mm, Shipwright,
        sm64ex, pret/*.
      - **Não portar pra Rust nem copiar código pro ReEmu**: centenas de
        milhares de linhas por jogo, código GPL obrigaria o ReEmu (MIT) a
        virar GPL, os sem licença não podem ser copiados, e mesmo o código
        CC0/MIT reproduz a lógica de jogos com direitos autorais (a Nintendo
        já agiu contra mods feitos sobre a decomp do SM64).
      - Proposta: o ReEmu abre o executável do port como um processo
        separado, como faz com os cores (executar um programa GPL à parte
        não contamina o ReEmu). Cadastro manual do executável e associação
        ao jogo da biblioteca (pelo hash da ROM, que os ports já exigem);
        botão Jogar com a opção "Port nativo"; tempo de jogo e volta ao
        frontend quando o processo fecha; opcional: baixar as versões
        oficiais publicadas no GitHub. Compilar o port a partir da ROM fica
        de fora.
      - Em Rust só existem experimentos (psprecomp, GPL-2.0, gera C++; um
        GCRecomp que geraria Rust). **Pesquisa completa, catálogo com
        licenças, como a recompilação funciona, o que dá pra usar em Rust e a
        arquitetura proposta do launcher:**
        [`docs/ai-context/15-ports-nativos-recomp-decomp.md`](docs/ai-context/15-ports-nativos-recomp-decomp.md)
        (2026-10-20).
- [ ] `todo` — Molduras: repensar a importação de packs de bezels por pasta.
      Os botões "Importar pasta de bezels…" e "Remover bezels"
      (Configurações › Decorações › Molduras) estão escondidos
      (`SHOW_BEZEL_PACK_TOOLS` em `SettingsVideo.tsx`) a pedido do dono do
      projeto (2026-10-16); os comandos `import_decoration_pack` e
      `clear_decorations` e os textos do i18n continuam. Decidir o fluxo
      antes de voltar a mostrar.
- [ ] `blocked` — Metadata: IGDB como 3º provedor. Bloqueado por falta de
      fonte pública confiável pros ids de plataforma do IGDB (a lista só
      sai da API autenticada) — não implementar de memória. Alternativa
      avaliada: o banco do LaunchBox (`gamesdb.launchbox-app.com/Metadata.zip`,
      ~108 MB, atualizado diariamente) — avaliado em 2026-09-24: o site não
      publica termos de uso (só política de privacidade, sobre contas), então
      não há autorização pra usar o banco num app distribuído. Só com
      permissão escrita do LaunchBox.
- [ ] `todo` — **Presets de qualidade nos emuladores** (backlog, pedido em
      2026-10-08): Desempenho, Padrão, Qualidade, Ultra e Personalizado, com
      os valores que a comunidade libretro costuma usar já configurados.
      - **Cores 3D**, onde a resolução interna faz diferença: flycast
        (Dreamcast/NAOMI), Beetle PSX HW, mupen64plus_next / parallel_n64
        (ParaLLEl-RDP) e PPSSPP.
      - **Cores 2D** (acrescentado em 2026-10-08): sem resolução interna, mas
        com opções de core que corrigem a imagem conforme o hardware original.
        Num preset "Qualidade" pra 2D:
        - **Correção de cor dos portáteis** — GBA/GBC (mGBA, Gambatte): as
          telas originais eram escuras e os jogos saturavam as cores pra
          compensar; sem a correção, estouram num monitor atual.
        - **Mistura de quadros / LCD ghosting** (mGBA, Gambatte…): jogos que
          piscavam sprites pra simular transparência/sombra contavam com a
          tela lenta; sem isso, pisca-pisca.
        - **Remover o limite de sprites por linha** (NES, Mega Drive, PC
          Engine): tira a cintilação com muitos objetos na linha (poucos
          jogos usavam o efeito de propósito).
        - **Paleta do NES** (Nestopia, Mesen, FCEUmm): trocar a padrão por uma
          mais fiel (as "FBX", por exemplo).
        - **Transparências da TV**: filtro NTSC do Genesis Plus GX (dithering
          do Mega Drive vira transparência, ex. cachoeiras de Sonic) e
          "Hi-Res Blending" do Snes9x (Kirby's Dream Land 3, Jurassic Park).
        - **Cortar overscan** onde o core oferece.
        Os shaders (CRT, NTSC, xBR/ScaleFX, sharp-bilinear, LCD) e o integer
        scaling, que o ReEmu já tem, ficam fora dos presets: são gosto, não
        qualidade/desempenho. Nomes das opções citados de memória — conferir
        no `libretro_core_options.h` de cada core antes de montar a tabela.
      - **Base já existe:** opções por core e por jogo no banco
        (`set_core_option`/`reset_core_options`, `CoreOptionsRepo`), aplicadas
        na hora quando o core está carregado; `FRONTEND_DEFAULTS` em
        `core-loader-desktop/src/coreopts.rs`. Um preset = um conjunto de
        valores gravado de uma vez no escopo do core ou do jogo; "Personalizado"
        aparece sozinho quando uma opção do preset é mudada à mão.
      - **Chaves e valores só da fonte oficial** de cada core
        (`libretro_core_options.h`), nunca de memória: flyinghead/flycast
        `shell/libretro/`, libretro/beetle-psx-libretro (raiz),
        libretro/mupen64plus-libretro-nx `libretro/`, hrydgard/ppsspp
        `libretro/`, libretro/parallel-n64 `libretro/`. Já conferido no PPSSPP
        (2026-10-08): `ppsspp_internal_resolution` (480x272 … 4800x2720),
        `ppsspp_mulitsample_level` (Disabled/x2/x4/x8, com o erro de grafia
        do próprio core), `ppsspp_texture_anisotropic_filtering`,
        `ppsspp_texture_scaling_level`/`_type`, `ppsspp_texture_filtering`,
        `ppsspp_frameskip`, `ppsspp_lower_resolution_for_effects`. Nos outros
        quatro o formato do arquivo é diferente (macros/arrays por idioma) e
        o extrator ainda não leu — fazer de novo antes de montar as tabelas.
      - **Pesquisa da comunidade** (a fazer): documentação de cada core em
        docs.libretro.com, fórum forums.libretro.com e guias da comunidade —
        anotar a fonte de cada valor escolhido.
      - **Cuidados:** não mexer em opção que quebra save state (tipo de
        emulação da CPU, plugin de vídeo do N64); avisar "aplica no próximo
        jogo" nas que o core só lê ao carregar; Ultra pode ser pesado em GPU
        fraca (opcional: sugerir o preset inicial pela GPU que o wgpu
        detecta). Validar cada core jogando um título pesado em cada nível.

### Infra / qualidade


- [ ] `todo` — **CI no Ubuntu 26**: os workflows ficaram presos em
      `ubuntu-24.04` (2026-10-02), porque o `ubuntu-latest` passa a ser o
      Ubuntu 26 a partir de 19/10/2026 (aviso do GitHub Actions,
      actions/runner-images#14748) e o build Linux instala pacotes de
      sistema por nome (WebKitGTK, GTK, appindicator…). Migrar quando der
      pra validar: trocar pra `ubuntu-26.04`, conferir os nomes dos pacotes
      e rodar o Release por `workflow_dispatch`. **Exceção: o build Linux do
      Release fica no `ubuntu-22.04`** (2026-10-11) — o AppImage/.deb exige
      a glibc do sistema de build ou mais nova, e a doc do Tauri manda
      "build using the oldest base system you intend to support". No 24.04
      os binários exigiam GLIBC 2.39 (fora Ubuntu 22.04, Debian 12, Mint 21);
      no 22.04 exigem GLIBC_2.34 (run 38130076079, passo "glibc mínima").
      Só os checks de CI migram; o Release só sobe de base quando o 22.04
      sair dos runners.

- [ ] `todo` — Etapa 11 (Android): `apps/mobile`, `packages/app-mobile`,
      `packages/ui`, `packages/shared`. Os pacotes compartilhados só nascem
      quando o mobile for o 2º consumidor. Esta máquina ainda precisa de NDK,
      JDK 17, `cmdline-tools` e targets Rust `*-linux-android*`.

- [ ] `backlog` — **Porte para macOS** (avaliado em 2026-11-06; decisão do dono do
      projeto: fica em backlog). Mexe na estrutura de cores e de GPU, então cada passo
      exige aviso antes. O que já serve: Tauri/WebView, áudio, controle, banco, o
      processo do core e o IPC (caminho `cfg(unix)`), o catálogo e o carregador de cores
      (já têm o ramo `macos`, `.dylib` do buildbot em x86_64 e arm64) e o wgpu (Metal).
      O que falta:
      1. **Cores OpenGL**: o contexto hoje é EGL, que o macOS não tem; lá o OpenGL vai
         até 4.1 e está obsoleto. Caminho a decidir (CGL ou ANGLE sobre Metal) com a
         documentação oficial — **não verificado**.
      2. **Cores Vulkan**: só via MoltenVK (subconjunto de portabilidade); conferir core
         a core (PSX-HW, paraLLEl N64) — **não verificado**.
      3. **Quadros sem cópia**: dma_buf (Linux) e anel compartilhado (Windows) não
         existem lá; IOSurface seria o equivalente. Até lá, a leitura pela CPU
         (`gpu/readback.rs`).
      4. **Distribuição**: conta Apple Developer, assinatura e notarização; os cores
         baixados não são assinados (o app precisa da permissão para carregar
         bibliotecas de terceiros).
      5. **CI**: runner `macos-latest` nos testes e no `release.yml`.
      Ordem proposta: app abrindo com os cores de software e leitura pela CPU → CI e
      assinatura → cores 3D. Precisa de um Mac (ou do runner) para testar.

## Projeto futuro: emuladores nativos em Rust

`blocked` — só começa quando o ReEmu for **totalmente compatível com cores
libretro** (critérios na Fase 0 do plano). Plano completo, levantamento de
licenças e ordem: [`docs/ai-context/14-emuladores-nativos-rust.md`](docs/ai-context/14-emuladores-nativos-rust.md).

Resumo: recriar em Rust os emuladores a partir de fontes **livres e
permissivas** (o ReEmu é MIT — traduzir código GPL obrigaria a virar GPL),
substituindo os cores libretro sistema a sistema, sempre com o libretro
como alternativa. Base principal: **ares** (ISC), que cobre quase todos os
sistemas. Ordem, do mais fácil pro mais difícil:

1. ColecoVision + SG-1000 → 2. Master System/Game Gear → 3. Game Boy/Color
→ 4. NES (adaptar o TetaNES, Rust) → 5. Atari 2600 → 6. PC Engine →
7. WonderSwan → 8. Neo Geo Pocket → 9. ZX Spectrum/MSX → 10. Atari 5200 →
11. Mega Drive → 12. GBA → 13. SNES → 14. Neo Geo → 15. Sega CD/32X/PCE CD
→ 16. Amiga → 17. C64 → 18. PlayStation → 19. N64 → 20. Saturn →
21. DS → 22. PS2. Dreamcast, PSP, GameCube/Wii, 3DS, DOS e ScummVM ficam
com libretro (só existem fontes GPL).

## Como atualizar

Ao concluir uma tarefa:

1. Tire a linha daqui (ou marque a etapa como `done` na tabela).
2. Registre o que foi feito, com o porquê e como foi validado, no topo de
   **Notas de progresso** em `docs/historico.md`.
3. Se algo ficou pra trás ou foi simplificado, vira uma linha nova aqui.
4. Se depende de algo externo (decisão, hardware), marque `blocked` com o
   motivo.

# 33 - Netplay por rollback

**Status:** implementado de ponta a ponta (incluindo oferta temporária de ROM, troca coordenada de controles P1/P2, opções determinísticas forçadas por core, preparo e conexão assíncronos canceláveis no filho, gate por sistema para mídias de disco e 41 cores verificados).

## 1. O que é e para quem

O netplay do ReEmu permite que duas pessoas conectadas como Gamers no Alvanista joguem títulos clássicos de 8 e 16 bits pela internet como se estivessem no mesmo sofá. Em vez de travar o jogo esperando o pacote do outro lado a cada frame (delay-based), o motor roda por rollback: prevê o input remoto, salva estados curtos em RAM e, quando o pacote real chega diferente do previsto, volta ao frame divergente e re-simula os frames intermediários em modo headless (sem desenhar vídeo nem emitir áudio) dentro do orçamento de um único frame.

Este documento descreve a arquitetura completa para quem for manter ou estender qualquer uma das camadas entre o motor puro, o transporte QUIC, o processo filho (`reemu-core-host`), o processo pai Tauri (`reemu-desktop`) e o servidor de sinalização do Alvanista.

## 2. Arquitetura em camadas

A implementação é dividida em cinco camadas com responsabilidades isoladas:

- **Motor puro (`crates/netplay`):** crate sem I/O, sem relógio e sem runtime assíncrono. Recebe pacotes e avanços de frame e devolve ações determinísticas (salvar estado no anel de 16 posições, restaurar e re-simular até 8 frames, ajustar atraso automático de 0 a 3 frames ou fixo até 4, corrigir deriva de clock com teto de 2%, calcular checksum xxHash32 periódico e disparar ressincronização ou encerramento após 15 s de silêncio). [Código](../../crates/netplay/src/lib.rs)
- **Transporte P2P e relay (`crates/netplay-transport`):** STUN (RFC 5389/8489) e TURN sobre UDP (RFC 8656), levantamento de candidatos locais (IPv6 e IPv4 pela rota) e refletidos, sonda de caminho (`Direct6`, `Direct4` ou `Relay`, decidida pelo host) e conexão QUIC (`quinn`) autenticada pela impressão digital SHA-256 (64 caracteres hexadecimais) de um certificado efêmero gerado a cada preparo. [Código](../../crates/netplay-transport/src/lib.rs)
- **Processo filho (`crates/core-host-desktop`):** `netplay_loop.rs` integra o motor e o transporte ao core libretro carregado, executa os frames headless de rollback, aplica a máscara de botões verificados do catálogo (`core_catalog::netplay::NETPLAY_VERIFIED`) e tranca mutações incompatíveis enquanto a partida está conectada. [Laço da partida](../../crates/core-host-desktop/src/netplay_loop.rs) · [Cores verificados](../../crates/core-catalog/src/netplay.rs)
- **Sessão e processo pai (`crates/emu-session` e `apps/desktop/src-tauri/src/netplay/`):** `EmuSession` expõe `netplay_prepare`, `netplay_peer`, `netplay_start`, `netplay_set_input_delay`, `netplay_pause`, `netplay_stop` e `netplay_active`. No app Tauri, `netplay/flow.rs` mantém a máquina de estados pura (`Match` -> `Vec<Effect>`), `netplay/alvanista.rs` executa as chamadas HTTP autenticadas sobre `alvanista::Client`, `netplay/dto.rs` define os DTOs exportados via `ts-rs` (sem jamais incluir credenciais do relay) e `netplay/mod.rs` registra o `NetplayState`, instala o único `NetplaySink` (com fan-out ao modo dev), agenda timers com `generation` e expõe os comandos Tauri. [Sessão](../../crates/emu-session/src/session/netplay.rs) · [Módulo do pai](../../apps/desktop/src-tauri/src/netplay/mod.rs) · [Fluxo puro](../../apps/desktop/src-tauri/src/netplay/flow.rs)
- **Sinalização no Alvanista (`/api/partner/v1/netplay/*` e SSE):** cria a sessão, emite credenciais TURN efêmeras por partida, entrega convite, aceite, recusa, candidatos tardios e fim pelo stream SSE (`/api/partner/v1/realtime/stream` com escopo `netplay`) e vincula os check-ins dos dois jogadores num cartão "jogando com" quando o Meu Log sincroniza `netplay_session_id`.

**Partidas marcadas.** O mesmo `POST /netplay/sessions` aceita `party_id`, o `netplay_invite` e o `NetplayInviteDto` carregam `partyId` e `partyMemberStatus`, e o `sync` da sessão de jogo do host leva o `party_id` desde o carregamento da ROM. Tudo sobre a party (rotas, quadros `party_*`, lançamento armado, interface) está em [34-partidas-marcadas.md](34-partidas-marcadas.md).

## 3. Sequência completa entre host, convidado e servidor

```text
Host (ReEmu)                        Alvanista (API + SSE)                 Convidado (ReEmu)
     |                                        |                                   |
  1. | POST /netplay/sessions --------------> | (aloca sessão + credencial TURN)  |
     | <------------- 201 {session_id, relay} |                                   |
  2. | re-arma RA em softcore                 |                                   |
  3. | netplay_prepare(Host, relay) no filho  |                                   |
     | <- (cert_fingerprint, candidates)      |                                   |
  4. | POST /sessions/:id/candidates -------> |                                   |
  5. | POST /sessions/:id/invite {alva_id} -> | === SSE: netplay_invite ========> |
     | (entra em Hosting, timer 120 s)        |     (inclui host, game e relay)   |
     |                                        |                                6. | RomsRepo::find_by_md5
     |                                        |                                   | mostra diálogo (Invited)
     |                                        |                                7. | abre o jogo (se fechado),
     |                                        |                                   | re-arma RA em softcore e
     |                                        |                                   | netplay_prepare(Guest, relay)
     |                                        | <---- POST /sessions/:id/accept - | 8.
     | <=== SSE: netplay_accepted =========== | 200 {host fp + candidates} -----> |
  9. | netplay_peer(guest fp, candidates)     |                                9. | netplay_peer(host fp, candidates)
     | <================ Sonda UDP + QUIC pinado (Direct6 / Direct4 / Relay) ===> |
 10. | filho emite Connected -> netplay_start(porta 0)                            | Connected -> netplay_start(porta 1)
 11. | filho emite Running:                   |                                   | filho emite Running:
     | POST /sessions/:id/connected --------> |                                   | sincroniza Meu Log com
     | sincroniza Meu Log (netplay_session_id)|                                   | netplay_session_id
 12. | Encerramento (filho, SSE ou timer):    |                                   |
     | POST /sessions/:id/end (1x por lado) > | === SSE: netplay_ended =========> | netplay_stop + restaura RA
```

Passos críticos da ordem:

1. A credencial TURN precisa existir antes de `netplay_prepare`, porque o filho aloca o relay durante o preparo. Por isso o host cria a sessão primeiro e publica `cert_fingerprint` e `candidates` no passo 4, antes de disparar o convite no passo 5.
2. O quadro `netplay_invite` já entrega a credencial TURN ao convidado, permitindo que o convidado também rode `netplay_prepare` antes de chamar `POST /sessions/:id/accept`.
3. Se qualquer etapa entre `create` e `invite` falhar no host, o pai chama `netplay_stop` no filho, restaura o modo anterior do RetroAchievements e envia `POST /sessions/:id/end` com `host_left` para não deixar a sessão presa no servidor.

## 4. O que o filho tranca durante a partida

Enquanto `netplay_active` está ligado (do `Connected` até `Ended`, `Error` ou encerramento do processo filho):

- **Rewind e cheats:** o filho desliga o rewind e limpa os cheats ao iniciar a partida; chamadas a `SetCheats`, `ConfigureRewind`, `SetRewinding` e `ClearRewind` são recusadas durante a partida, e `emu-session` restaura a última lista de cheats e a configuração de rewind quando `Ended` chega.
- **Save states e opções do core:** `SaveState` devolve `None`, `RestoreState` devolve `false` e `SetCoreOption` é recusado. Na interface, o `PauseMenu` desabilita as abas de Save States e Cheats com a explicação `netplay.pause.lockedDuringMatch`.
- **Opções alteradas pelo próprio core (`CoreOptionSet`) e opções determinísticas forçadas (`forced_options`):** na abertura da partida, o host aplica `NetplayVerified::forced_options` (como `sameboy_rtc=accurate` no SameBoy e `dcgb_rtc_use_system_clock=Off` no DoubleCherryGB), processa `GET_VARIABLE_UPDATE` em 1 frame headless quando alguma opção muda e envia as opções efetivas ao convidado no handshake (`ApplyOptions`, que também avança 1 frame headless antes de `LoadExternalState`); o pai ignora gravações de `CoreOptionSet` enquanto `netplay_active` está ativo e, ao encerrar a partida, host e convidado restauram as opções locais anteriores.
- **SRAM do convidado (D214):** enquanto o papel ativo é `Guest`, o flush periódico de `.srm` fica suspenso para que a SRAM recebida do host na partida não sobrescreva o save local do convidado.
- **Pausa compartilhada:** pausar em qualquer um dos lados durante a partida ativa passa por `SetPaused` + `PausedAck` no lado local e envia a pausa ao par; o outro lado recebe `PeerPaused` e pausa áudio e execução juntos, sem janela de dessincronia entre pai e filho.

## 5. RetroAchievements em softcore (D207)

Como o rollback restaura estados em memória a qualquer pacote atrasado, uma partida online não pode rodar em modo Hardcore, e o filho também recusa `InitAchievements` depois que a partida conecta.

Por isso `RaState` guarda a última `RaSessionConfig` usada na abertura do jogo e expõe `ra::rearm_achievements(app, hardcore)`:

1. **Antes de `netplay_prepare`** (no host ao convidar, no convidado ao aceitar), o pai chama `rearm_achievements(&app, false)`. Se o jogo estava em Hardcore, o runtime do `rcheevos` reinicia em softcore e a tela mostra o aviso `netplay.toast.softcore`.
2. **Ao encerrar** (por `Ended`, `Error`, cancelamento, recusa ou expiração), se `was_hardcore` era verdadeiro, o pai executa `Effect::RestoreAchievements { hardcore: true }`, voltando ao modo Hardcore com o aviso `netplay.toast.hardcore_back`.
3. O sinalizador `rearming` em `RaState` impede que o `RaLoadedSnapshot` emitido pelo re-arme dispare sessões duplicadas no GAS ou no Meu Log.

## 6. Eventos, comandos Tauri e DTOs

### Comandos Tauri

- `netplay_invite(alvaId, romId, romOffer?) -> Result<NetplayStatusDto, String>`: valida core carregado e verificado e, se `romOffer` estiver ativo, confere o limite de 64 MiB da ROM (solta ou dentro de `.zip`/`.7z`); cria sessão, re-arma RA em softcore, prepara o filho, publica candidatos e envia o convite.
- `netplay_cancel() -> Result<(), String>`: cancela um convite em `Hosting`, para o preparo no filho, restaura o RA e encerra a sessão no servidor.
- `netplay_accept(sessionId) -> Result<NetplayStatusDto, String>`: valida convite ativo e prazo (`expired`) e, se o core do convite ainda não estiver instalado localmente mas constar tanto em `NETPLAY_VERIFIED` quanto em `core_catalog::CATALOG`, baixa e instala o core automaticamente (`install_core_by_id`, devolvendo `core_install_failed` em falha de rede e `core_missing` apenas para cores fora do catálogo); na interface (`NetplayInviteDialog.tsx`), o convidado também baixa o core ausente com progresso visível antes de prosseguir com o aceite ou o recebimento da ROM temporária, preservando o convite aberto para nova tentativa se o download falhar. Quando `hasContent` é verdadeiro usa a ROM da biblioteca, e quando `!hasContent && romOffer` sobe o filho pré-jogo, recebe e valida os hashes da cópia temporária até 64 MiB em pasta exclusiva da sessão (`EphemeralRomDir`), carrega o core sem `.srm`, ativa RetroAchievements em softcore + check-in compartilhado e anexa o jogo à partida (`netplay_attach_loaded`).
- `netplay_decline(sessionId) -> Result<(), String>`: limpa o convite local e avisa `POST /decline` (tolerando sessão já expirada).
- `netplay_leave() -> Result<(), String>`: chama `netplay_stop()`; se a partida ainda não havia chegado a `Connected`, posta `end` imediatamente e volta a `Idle`.
- `netplay_set_input_delay(frames) -> Result<(), String>`: ajusta o atraso (0 automático, 1 a 4 frames fixos), aplicando na hora quando em `Running`.
- `netplay_swap_sides() -> Result<(), String>`: inverte de forma coordenada as portas de controle 0 (P1) e 1 (P2) entre host e convidado (no host agenda `Control::SwapSides` num frame futuro determinístico; no convidado envia `Control::SwapSidesReq` ao host).
- `netplay_state() -> NetplayStatusDto`: retrato atual da máquina de estados para hidratação inicial do `useNetplayStore`.
- `netplay_core_verified(coreId) -> Option<NetplayVerifiedDto>`: consulta `NETPLAY_VERIFIED` para habilitar "Jogar online" e preencher o `NetplayGameCard`.
- `get_netplay_settings() -> NetplaySettings` e `set_netplay_settings(settings) -> Result<NetplaySettings, String>`: lê e grava as preferências em `app-settings.json`.

### Eventos emitidos pelo pai

- `netplay-status` (`NetplayStatusDto`): emitido a cada transição de fase (`idle`, `hosting`, `invited`, `accepting`, `connecting`, `running`, `ended`) e atualização de estatísticas (`path`, `rttMs`, `rollbackAvg`, `rollbackMax`, `stalls`, `resyncs`, `inputDelay`, `stalled`, `transfer`, `transferKind`, `endReason`, `localPort`, `swapSidesSupported`). Nunca contém credenciais do relay nem MD5 da ROM.
- `netplay-invite` (`NetplayInviteDto`): emitido ao receber um convite quando o jogador está livre (`idle` ou `ended`), já com `hasContent`, `romId` e `romOffer` resolvidos pelo processo pai.
- `netplay-toast` (`String` em `snake_case`): `connected`, `peer_paused`, `peer_resumed`, `peer_left`, `ended`, `desync`, `softcore`, `hardcore_back`, `invite_declined`, `invite_expired`, `sides_swapped_p1`, `sides_swapped_p2`. `useNetplayEvents` traduz em `netplay.toast.<kind>` respeitando as preferências de avisos em tempo real.
- `netplay-settings-changed` (`NetplaySettings`): mantém o `NetplayHud` sincronizado ao alternar opções em Configurações > Jogo online.

## 7. Configurações

Guardadas em `SystemPrefs` (`app-settings.json`) e editadas em Configurações > Jogo online (`SettingsNetplay.tsx`):

- `netplayInputDelay` (`0..=4`, padrão `0`): `0` escolhe automaticamente pelo ping; `1` a `4` fixam frames de atraso de entrada.
- `netplayRelayOnly` (`bool`, padrão `false`): quando ligado, o filho não anuncia candidatos locais nem refletidos por STUN e trafega exclusivamente pelo relay TURN, sem expor o endereço IP ao outro jogador.
- `netplayShowHud` (`bool`, padrão `true`): controla a pílula `NetplayHud` no canto superior esquerdo durante `connecting` e `running` (normal, âmbar em `stalled`, vermelha quando `rttMs > 200` ou após ressincronização recente, e porcentagem durante transferência de ROM ou de estado).
- `netplayRomOfferDefault` (`bool`, padrão `false`): define se a chave de oferta temporária de ROM já nasce ligada ao abrir o lobby como host (ainda ajustável a cada convite).

## 8. Como depurar

O modo de desenvolvimento manual continua disponível atrás de `REEMU_NETPLAY_DEV=1`, alimentado por fan-out do sink único de `netplay::init` (sem substituir o sink de produção):

- `REEMU_NETPLAY_DEV=1`: habilita `netplay_dev_host`, `netplay_dev_join`, `netplay_dev_start`, `netplay_dev_state` e `netplay_dev_leave` pelo console (`__TAURI_INTERNALS__.invoke`), sem precisar de conta Alvanista.
- Evento `netplay-dev-log`: recebe cada `NetplayEvent` formatado em texto (com bytes de `NeedsLoad` resumidos apenas pelo comprimento e sem expor segredos). Os últimos 50 eventos também ficam em `netplay_dev_state`.
- `REEMU_NETPLAY_STUN`: sobrescreve a lista de servidores STUN (`host:porta` separados por vírgula; padrão `stun.cloudflare.com:3478,stun.l.google.com:19302`).
- `REEMU_NETPLAY_TURN_URLS`, `REEMU_NETPLAY_TURN_USER`, `REEMU_NETPLAY_TURN_PASS` e `REEMU_NETPLAY_RELAY_ONLY=1`: variáveis lidas pelo modo dev para testar TURN sem passar pelo servidor de sinalização.
- `REEMU_NETPLAY_NO_V6=1`: lida pelo filho em testes para descartar candidatos IPv6 e forçar a sonda IPv4 ou relay.

## 9. Limites conhecidos

- **Um controle por lado e troca P1/P2 (D224):** por padrão o host começa na porta 0 (P1) e o convidado na porta 1 (P2), podendo inverter os lados a qualquer momento pelo menu de pausa (`netplay_swap_sides`), inclusive para revezamento em portáteis de porta única.
- **Relógio interno (D225):** cartuchos com RTC podem começar com horários diferentes entre as duas máquinas; o lobby exibe o aviso fixo e o motor ressincroniza caso o checksum divirja.
- **Oferta temporária de ROM limitada a 64 MiB e sem BIOS (D199):** desligada por padrão; trafega criptografada direto entre os dois ReEmus pelo canal QUIC/TURN (zero byte da ROM passa pelo Alvanista), valida CRC32/MD5/SHA-1 contra o manifesto, vive só em pasta temporária exclusiva da partida (`EphemeralRomDir`), nunca entra em `RomsRepo`, Cloud Save ou `.srm`, é apagada ao encerrar a partida ou fechar o app e nunca transfere arquivos de BIOS. Imagens acima de 64 MiB são recusadas com `rom_too_large`.
- **Apenas cores de software verificados:** somente cores aprovados pelo harness de determinismo em `NETPLAY_VERIFIED` habilitam o botão "Jogar online".

## 10. Onde está cada decisão

As decisões de produto, protocolo e privacidade numeradas de **D198 a D225** (escopo `netplay`, pareamento restrito a Gamers conectados, softcore obrigatório durante a partida em D207, proteção da SRAM do convidado em D214, casamento por `core_id` com aviso de versão em D219, fallback sem cartão de feed quando `game_id` não é identificado em D220, porta única por lado em D224 e nota de relógio interno em D225) estão especificadas no documento de design `2026-12-01-netplay-rollback-reemu-design.md` (pasta `superpowers/specs` do Drive) e resumidas nas entradas de dezembro de 2026 em [`../historico.md`](../historico.md) e [`../decisoes.md`](../decisoes.md).

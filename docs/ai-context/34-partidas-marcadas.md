# 34 - Partidas marcadas

**Status:** implementado no ReEmu (`main` do fork, PR #23), esperando uma versão publicada do ReEmu. O servidor está em produção: o lugar de jogo `reemu` no Alvanista desde a versão 2.238.0 e as rotas de parceiro, o `party_id` no netplay e os quadros `party_*` desde a 2.243.0. Os dez sistemas de partida e o `member`/`by_host` do `party_updated` chegam com o PR #1312 do Alvanista; antes dele, o servidor aceita só os cinco primeiros sistemas e o ReEmu cai no caminho da lista guardada (seção 5).

## 1. O que é e para quem

Uma partida marcada é uma Co-op Party do Alvanista com o lugar de jogo (`venue`) `reemu`: duas pessoas que são Gamers conectadas combinam um dia e uma hora para jogar um título dos sistemas de partida (D326) pelo netplay do doc [33](33-netplay-rollback.md). É uma party como as outras (o mesmo post no feed, o mesmo check-in no fim, as mesmas badges, o mesmo karma de presença e as mesmas regras de falta), com travas que o servidor impõe: dois jogadores, só Gamers, uma plataforma (a do sistema da ROM) e a conta Alvanista como contato, sem usuário de plataforma e sem chave de cofre.

O ReEmu entra de duas formas: quem marca (botão "Marcar partida" na página da ROM) e quem recebe (convite, lembretes, "Jogar com @fulano"). Uma party marcada no site com "Pelo ReEmu, online" aparece no ReEmu do mesmo jeito.

## 2. As duas cenas

- **Marcada pelo ReEmu.** O host abre a página da ROM, aperta "Marcar partida", escolhe com quem (um Gamer, ou "Deixar aberta à minha rede"), quando (Agora, Hoje, Amanhã ou um dia) e um recado. Com "Agora" a party nasce `live` e o ReEmu já abre o lobby com o convite de netplay enviado; esse convite vale como o convite da party (D340).
- **Marcada pelo site.** O host marca no site com "Pelo ReEmu, online" (ou o Gamer entra numa party aberta). O ReEmu do convidado recebe o quadro `party_invite` e mostra o diálogo de convite; o do host recebe `party_request` quando alguém pede para entrar. Nos dois casos, na hora o host aperta "Jogar com @fulano" e o fluxo do netplay de hoje assume.

"Jogar online" imediato, sem party, continua como antes e não passa por nada deste doc.

## 3. Arquitetura no pai (`apps/desktop/src-tauri/src/parties/`)

- `dto.rs`: DTOs exportados via `ts-rs`, todos em `camelCase` (`PartyDto`, `PartyGameDto`, `PartyMemberDto`, `PartyListDto`, `PartyInviteEventDto`, `PartyRequestEventDto`, `PartyUpdatedEventDto`). O Rust lê o fio em `snake_case` e entrega `camelCase` ao frontend (`romId`, `canPlay`, `viewerRole`, `viewerStatus`, `startsAt`, `alvaId`, `pendingRequests`...). `peer_from_json` monta o par a partir de um objeto do quadro e cai para o `alva_id` quando falta o `username`.
- `alvanista.rs`: cliente HTTP sobre `alvanista::Client` para as 12 rotas de `/api/partner/v1/parties`, e o uso do `map_non_success` (seção 6, códigos de erro).
- `mod.rs`: o `PartiesState` (a API atrás do trait `PartiesApi`, mais o arme), o `init` (sem conta Alvanista, a implementação `NoAccountParties` responde `no_account`), a tradução dos quadros SSE em eventos Tauri e os comandos.

### Lançamento armado

`party_arm_launch(partyId, romId, inviteAlvaId)` guarda, no `ArmedSlot`, no máximo uma partida. O arme acontece em um único lugar, o `useGameSession`, logo antes do `loadGame` (cobre recarregar e tentar de novo); quem navega (`launchPartyAsHost`, `MarkPartyDialog`) leva só a intenção `netplay: { kind: 'host', partyId, inviteAlvaId }` na `NetplayLaunchIntent`, lida por `useLaunchInfo`. O `take_armed_for` devolve e limpa o arme só se for da mesma ROM; com outra ROM, limpa e devolve nada: o arme não sobrevive ao lançamento de outro jogo.

### A ROM da party e a ordem de resolução (`rom_for`)

1. A escolha salva em `party_rom:<id>` (tabela de estado do Alvanista), se a ROM ainda existe; senão a chave é apagada.
2. O `rom_md5` da party (`RomsRepo::find_by_md5`), como o convite imediato de netplay.
3. O `game_uuid`, por `MetadataRepo::get_by_game_uuid` e por `RomResolutionRepo::by_game_uuid`, aceitando a ROM só se ela existe e o `system_id` bate com o sistema da party.
4. Nada: o app abre o seletor "Qual ROM?" filtrado pelo sistema, e a escolha vai para `party_set_rom`.

A chave `party_rom:<id>` também é apagada por `party_cancel`, `party_leave`, `party_decline_invite` e quando chega um quadro `party_updated` com status `cancelled` ou `closed`.

## 4. O que muda no netplay e na sessão de jogo

O `party_id` viaja em três lugares:

- **Sessão de netplay** (`netplay/`): `POST /netplay/sessions` leva `party_id`; o `NetplayInviteDto` ganha `partyId` e `partyMemberStatus` (`invited` ou `confirmed`), para o diálogo de convite do outro lado.
- **Convite** (`netplay/dto.rs`): a linha "partida marcada com @host" e, para `invited`, a terceira ação "Recusar a partida" (`party_decline_invite`). Aceitar o convite de netplay confirma o membro na party no servidor.
- **Sessão de jogo do host** (`gamelog.rs`): o `sync` e o `end` de `/play-sessions` levam `party_id` desde o carregamento da ROM, antes de existir sessão de netplay (D341). Se o servidor responde `409 party_mismatch`, o app limpa o `party_id` da sessão e reenvia uma vez como `sync` comum, para o check-in não se perder (um teste cobre o caso).

O fim, na prática: o servidor fecha a party quando uma sessão conectada termina com `host_left`, e não confere quem mandou o motivo. O `end_reason_wire` (`netplay/flow.rs`) manda `host_left` quando o host sai (`LocalLeft`) e também quando o convidado vê o host sair (`PeerLeft` no papel de convidado). Logo, o botão "Encerrar partida" do host fecha a party, e o ReEmu do convidado também pode fechá-la quando o host vai embora; uma party que chegou a conectar fecha de qualquer um dos lados. `guest_left`, `disconnected`, `desync` e `error` não fecham: a party segue ao vivo e o host chama de novo (D329). É o comportamento conhecido da v1 (R18 do contrato). Um `sync` com o `party_id` de uma party já fechada ou cancelada é aceito como `sync` comum, sem `409` (R12 do contrato): não é caminho de erro, o host segue jogando e o tempo e as conquistas não se perdem.

## 5. Interface (`packages/app-desktop/src/screens/parties/`, `hooks/`, `stores/`)

- **Aba Partidas** em Minha rede (`/rede?aba=partidas`, `PartiesTab.tsx`): sub-abas Próximas, Convites e Passadas, mais a seção "Da minha rede" (a vitrine, `party_board`). O contador de convites pendentes aparece no item Minha rede da barra lateral.
- **Convite** (`PartyInviteDialog.tsx`): toast "@fulano marcou X com você" com "Ver", e o diálogo com "você tem esta ROM" (por `rom_md5`) ou "você vai precisar da ROM de X" (party nascida no site, sem md5), com Aceitar e Recusar. Respondido em outro lugar (aba Partidas, site), fecha quando uma lista buscada depois do convite não o mostra mais como convite; remarcado, mostra o horário da lista.
- **Lembretes** (`hooks/usePartyReminders.ts`): toasts 10 min antes e na hora, a partir da lista que o ReEmu já tem; só agenda `setTimeout` para o que começa nas próximas 24 h e reavalia a janela a cada 15 min. Não passam pelo modo discreto (são compromissos da pessoa); os toasts dos eventos `party-*` passam (`realtimeToastsAllowed`).
- **"Marcar partida"** (`MarkPartyDialog.tsx`, na página da ROM ao lado de "Jogar online"): fica desabilitado sem `gameUuid`, com a explicação apontando para "Escolher no catálogo" (D335), e fora dos sistemas de partida do servidor (`partySystems.ts`, D326), com a explicação mandando usar "Jogar online".
- **"Jogar com @fulano"** (`usePartyPlay.ts`, hook compartilhado pela aba e pela Home): acha a ROM por `rom_for`, abre "Qual ROM?" se preciso e lança `/play/:romId` com a intenção de host e o primeiro core verificado para netplay entre o padrão do sistema e a lista ranqueada (`netplayCoreCandidates` mais `netplayCoreVerified`); sem nenhum, leva à página da ROM, que diz que o core não foi verificado. O lobby já endereçado cria a sessão com `party_id`, envia o convite sozinho (uma vez por `partyId`, trava no `usePartiesStore`) e mostra "aguardando @fulano aceitar" com "Chamar de novo".
- **Pausa:** "Encerrar partida" (`netplay.pause.endParty`, com a confirmação `netplay.pause.endPartyConfirm`) no menu de pausa, só para o host de uma party.
- **Início** (`Home.tsx`): o carrossel ganha o slide "Próxima partida" (`selectNextParty`: a ao vivo, ou a mais próxima aberta com `startsAt` entre 30 min atrás e 24 h à frente), com "Jogar com @fulano" como ação irmã, fora do botão do slide. Sem "Qual ROM?" resolvido, a Home leva a `/rede?aba=partidas`.

### Estado e eventos no frontend

`stores/usePartiesStore.ts` guarda o convite pendente, o status mais recente por party (`statusById`, que nunca regride: `closed` não volta para `live`) e os convites automáticos do lobby. `hooks/useParties.ts` é a consulta (react-query com o `staleTime` padrão do app e um `refetchInterval` de 5 min; a aba chama `refetch()` ao abrir; reconexão do stream e eventos `party-*` invalidam). Os toasts do `party-updated` de uma mudança de membro usam o `member` e o `by_host` do quadro (seção 6): o nome vem do quadro, ninguém é avisado do próprio ato (nem o host que aceitou ou recusou um pedido) e quem pediu para entrar ouve que o host recusou o pedido. Num quadro sem os dois (servidor anterior ao Alvanista que os manda, ou quem não vê a linha da pessoa e recebe só o motivo), o nome vem da partida na lista guardada de antes do evento: o quadro de cada membro só traz `requested`, `invited` e `confirmed` (quem recusou some dele) e chega também a quem agiu, então uma recusa sem nome conhecido sai sem nome. `hooks/usePartyEvents.ts` liga os três eventos abaixo ao store, aos toasts e à invalidação.

## 6. Contrato com o Alvanista

A fonte de verdade é o documento `features/specs/launcher/reemu-scheduled-parties.md` (v1.2) no Drive do Alvanista (pasta `alvanista/`), e a seção 13 do `features/specs/integrations/entrar-com-alvanista-partner-kit.md`, o kit do parceiro, no mesmo Drive. Não há URL pública: leia pelo caminho. Escopo: `netplay` (o mesmo do doc 33; o host também precisa de `gamelog` para a sessão de jogo com `party_id`: o `sync` e o `end` de `/play-sessions` só saem com esse escopo, `has_gamelog_scope` em `apps/desktop/src-tauri/src/gamelog.rs`).

### As 12 rotas (`/api/partner/v1/parties`)

| Rota | Comando Tauri |
|---|---|
| `GET /parties` | `party_list` |
| `GET /parties/board?limit=` | `party_board` |
| `POST /parties` | `party_create` |
| `GET /parties/:id` | `party_get` |
| `PATCH /parties/:id` | `party_reschedule` |
| `POST /parties/:id/cancel` | `party_cancel` |
| `POST /parties/:id/invites/accept` | `party_accept_invite` |
| `POST /parties/:id/invites/decline` | `party_decline_invite` |
| `POST /parties/:id/join` | `party_join` |
| `DELETE /parties/:id/join` | `party_leave` |
| `POST /parties/:id/members/:alva_id/accept` | `party_accept_request` |
| `POST /parties/:id/members/:alva_id/decline` | `party_decline_request` |

Mais três comandos que não são rotas: `party_set_rom(partyId, romId)` (grava `party_rom:<id>`), `party_arm_launch(partyId, romId, inviteAlvaId)` (o arme da seção 3) e `party_open_post(postId)` (o Rust monta a URL do post a partir da base do Alvanista configurada, o frontend nunca fixa o domínio). São 15 comandos no total.

### Os três quadros SSE e os eventos Tauri

| Quadro | Evento Tauri | Quando |
|---|---|---|
| `party_invite` | `party-invite` | ao convidado, quando a party é marcada para depois (não para "agora" com convidado, D340) |
| `party_request` | `party-request` | ao host, quando alguém pede para entrar numa party aberta |
| `party_updated` | `party-updated` | a todos os membros, com `reason` em `confirmed`, `declined`, `left`, `removed`, `rescheduled`, `started`, `closed`, `cancelled`; nos quatro primeiros, `member` (`{alva_id, username, avatar_url}` de quem a mudança envolve) e `by_host` (se o host fez a mudança), sempre juntos e só para quem veria a linha dessa pessoa: o host, a própria pessoa e, numa confirmação, outro confirmado; quem não vê recebe só o motivo |

No `party-invite`, o pai já resolve se o convidado tem a ROM (`hasContent`) por `rom_md5`.

### Códigos de erro

As rotas respondem `{"error":{"code":"..."}}`. Cinco respostas vêm de camadas compartilhadas e chegam com `error` em texto plano. O `map_non_success` (em `realtime.rs`, compartilhado com o netplay) lê os dois formatos e devolve ao frontend um código curto:

| Resposta do servidor | Código no app |
|---|---|
| `401 {"error":"invalid_token"}` (qualquer 401) | `no_account` |
| `403 {"error":"insufficient_scope"}` | `needs_consent` |
| `403 {"error":"email_not_verified","message"}` | `email_not_verified` |
| `403 {"error":"account_muted","muted_until","message"}` | `account_muted` (o texto manda ver o aviso no sino do Alvanista) |
| `429 {"error":"rate_limited","message","retry_after"}` | `rate_limited` |

Os braços explícitos (antes do `(403, _) => forbidden` e do `(404, _) => not_found` genéricos): 403 `not_friend`, `account_muted`, `email_not_verified`, `not_host`, `not_member`, `blocked`; 404 `party_not_found`, `member_not_found`, `game_not_found`. Qualquer outro código aninhado passa como veio (`party_mismatch`, `party_full`, `party_closed`, `member_limit`, `bad_state`, `already_member`, `host_limit`, `venue_locked`, `game_unresolved`, `system_not_netplay`, `catalogue_platform_unknown`, `starts_at_out_of_range`...). O texto de cada um vem de `errors.rules.*` (um `{ title, hint }` por código, em pt-BR, en e es). `rom_md5` e `ra_game_id` chegam nulos para quem não é host, convidado ou confirmado: o app nunca assume que existem.

## 7. Decisões

Do desenho (`superpowers/specs/2026-12-10-reemu-scheduled-parties-design.md` no Drive do Alvanista), por número:

- **D324.** A party ganha um lugar de jogo (`venue`): `platform` ou `reemu`.
- **D325.** Party pelo ReEmu: dois jogadores, só Gamers, o contato é a conta Alvanista.
- **D326.** A plataforma é o sistema da ROM, só entre os sistemas de partida do servidor (`NetplaySystems` em `internal/service/coopparty/venue.go`): NES, Super Nintendo, Game Boy, Game Boy Color, Game Boy Advance, Mega Drive, Master System, Game Gear, SG-1000 e Atari 2600, os sistemas que os cores de `NETPLAY_VERIFIED` declaram, menos o Sega CD. O ClownMDEmu abre Sega CD, mas o harness só rodou Mega Drive nele, e uma partida de disco esbarra em mais coisas: precisa de BIOS, que a oferta de ROM nunca transfere (D199), a imagem passa do teto de 64 MiB da oferta e um par cue/bin não tem um `rom_md5` único. O registro do gearsystem não diz qual ROM o harness rodou; Master System, Game Gear e SG-1000 entram porque a certificação é por core e o "Jogar online" já os oferece pelo mesmo core, e uma rodada do `verify_core` com uma ROM de Game Gear e uma de SG-1000 fica pendente. O ReEmu desabilita "Marcar partida" fora da lista do servidor (`screens/parties/partySystems.ts`, com um teste que fixa a lista), com explicação; a lista do ReEmu e a do servidor mudam juntas.
- **D327.** As duas portas de entrada valem: "Marcar partida" no ReEmu e "Onde jogar" no site.
- **D328.** Só o host liga a partida, e o horário é combinado, não trava.
- **D329.** A conexão põe a party ao vivo; só o host encerra (na prática, ver R18 na seção 4).
- **D330.** Um cartão por jogador: o do host é o post da party.
- **D331.** Nascida com convidado, a vaga já está tomada; sem convidado, fica aberta à rede.
- **D332.** "Agora" existe no ReEmu e é diferente de "Jogar online".
- **D333.** Entrar numa party pelo ReEmu, pelo site, não pergunta nada.
- **D334.** Sem chave de cofre numa party pelo ReEmu.
- **D335.** Jogo não identificado = sem party pelo ReEmu, com explicação.
- **D336.** Rotas de parceiro novas, escopo `netplay` reaproveitado.
- **D337.** Partidas é uma aba de Minha rede; a Home ganha "Próxima partida".
- **D338.** Nome do modo "Pelo ReEmu, online"; chip do cartão "pelo ReEmu".
- **D339.** A party guarda o `rom_md5` da ROM do host e o `ra_game_id`, só para o parceiro.
- **D340.** Enquanto o outro membro está só convidado, o convite de netplay vale como o convite da party.
- **D341.** O check-in do host nasce no `sync`, sem post, e só se liga ao post da party no fechamento.
- **D342.** Minutos de jogo têm um dono só: o ReEmu.
- **D343.** Cartão fechado do host: layout do netplay com as ações da party.

Desvios deste plano em relação ao desenho, os que mudam comportamento ou contrato:

- **Base na `main`.** O PR #17 foi integrado por squash na `main` do fork e a branch apagada; esta branch parte da `origin/main` e o PR vai para a `main`.
- **DTOs em `camelCase`.** Todo DTO é `rename_all = "camelCase"` com `ts-rs`; os trechos do plano em `snake_case` foram traduzidos. Os argumentos dos comandos Tauri seguem `camelCase` no `invoke`.
- **12 rotas, não 13.** O contrato publicado tem 12; o `party_open_post` é um comando extra, fora do contrato.
- **`account_muted` como corpo plano.** O servidor responde `403 {"error":"account_muted","muted_until","message"}` (e não o formato aninhado); o `map_non_success` lê os dois formatos e tem braços explícitos antes do `(403, _)` genérico.
- **"Marcar partida" exige `gameUuid`** e o texto de ajuda aponta para "Escolher no catálogo", não para "abra o jogo uma vez" (que não preenche o `gameUuid`). Não há consulta ao RetroAchievements fora do jogo carregado.
- **Três botões no convite de netplay** para o membro só convidado (Aceitar, Recusar, "Recusar a partida"), como D340, sem trocar o "Recusar" existente.
- **O slide da Home é irmão do botão.** A ação "Jogar com @fulano" fica ao lado do botão do slide, nunca dentro dele (botão dentro de botão).
- **Home sem "Qual ROM?"**: leva a `/rede?aba=partidas` em vez de abrir o seletor na Home.
- **Hook compartilhado `usePartyPlay`** (`screens/parties/usePartyPlay.ts`): reler as ROMs, garantir o core e lançar como host, usado pela aba e pela Home, para não duplicar o bloco.
- **Carrossel remonta** quando passa de 1 para 2 ou mais slides (o carrossel de 1 slide não tem rolagem; ao crescer, remonta para medir).
- **Lançamento armado só no `useGameSession`** (antes do `loadGame`), e `party_id` no `sync` com reenvio único sem ele num `409 party_mismatch`.
- **Lembretes fora do modo discreto**, toasts dos eventos dentro dele; lembrete agenda só as próximas 24 h.

## 8. O que fica para depois

- Três ou mais jogadores (o netplay v1 é 1x1).
- Party de console marcada pelo ReEmu (hoje só o lugar `reemu`; o ReEmu não marca party de plataforma).
- Atalho `(Y)` no controle para "Marcar partida".
- Quem pode mandar `host_left` (R18 em `features/specs/launcher/reemu-scheduled-parties.md`, no Drive do Alvanista): o servidor poderia aceitá-lo só do host, ou o ReEmu deixar de mapear `PeerLeft` do convidado para `host_left`. Decisão do Edward, em aberto.
- Busca no catálogo dentro do diálogo, para identificar o jogo antes de a flag da Biblioteca ligar (D335).

Limites conhecidos:

- A Home não mostra o cartão da party quando a biblioteca está vazia.
- "Marcar partida" fica desabilitado até o jogo da ROM estar identificado no catálogo (D335); hoje só o `ra_game_id` identifica, então a ROM sem RetroAchievements pede "Escolher no catálogo" ou a porta do site.
- O teste ponta a ponta entre dois ReEmus é um roteiro manual (no PR), não automatizado: precisa de duas instâncias do app e do servidor.
- O `/help` do Alvanista descreve, por ora, só o que funciona sem o lançador; o guia completo (`partidas-marcadas-reemu`) volta com a publicação do ReEmu.

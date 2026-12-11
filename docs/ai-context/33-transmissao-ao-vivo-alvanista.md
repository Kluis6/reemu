# 33 — Transmissão ao vivo pelo Alvanista

Documento da função que transmite a jogatina ao vivo pelo Alvanista. Com um jogo
aberto, o ReEmu copia a imagem e o som do jogo, codifica os dois com o FFmpeg e
publica o resultado por WebRTC, pelo protocolo WHIP, no servidor de mídia que o
Alvanista indica. A transmissão pertence à sessão de jogo: ela só começa a
partir do cartão de check-in que o Meu Log cria para a sessão. Este documento
descreve as peças, as fases, as rotas, os prazos, os segredos, como testar e o
que ainda não foi verificado, tudo a partir do código como ele está; quando um
texto mais antigo discordar, vale o código.

> **Estado:** implementado nas três camadas: a mídia (`crates/live-feed`,
> `crates/live-publish` e `apps/desktop/src-tauri/src/live/pipeline.rs`), a
> sessão com o Alvanista (a máquina de estados e o condutor, em
> `apps/desktop/src-tauri/src/live/`) e a interface (o cartão no painel do Meu
> Log e os avisos). Os testes automáticos rodam na CI. A ponta a ponta local,
> com um Alvanista de teste local e o servidor de teste local, rodou em
> 2026-12-10 numa máquina Windows (o que ela mediu e o que ficou de fora estão
> na seção 8). Uma terceira rodada local, no mesmo dia, rodou as decisões
> do cartão: um toque depois de um fim voluntário, o seletor de visibilidade do
> check-in e a bandeja com a transmissão no ar. Uma quarta rodada, no código com
> as correções feitas depois da revisão, viu o prazo da bandeja vencer no
> aplicativo. A função nunca foi exercitada
> contra o Alvanista de produção.
>
> **Ordem de lançamento:** o seletor de visibilidade só alcança um cartão que já
> existe num servidor do Alvanista que aplica a visibilidade enviada na
> sincronização da sessão (seção 3). Essa mudança do servidor estava num pull
> request do repositório do Alvanista e não estava em produção quando este
> documento foi escrito. Uma versão do ReEmu com o seletor só deve sair depois
> de essa mudança estar em produção.
>
> **Escopo:** a função só lê o quadro de CPU que os dois pontos de captura já
> recebem e as amostras do som do jogo (`audio-desktop::tap`). Não muda o
> pipeline Vulkan/OpenGL nem os contratos dos cores libretro.

---

## 1. O que é

### O que a pessoa vê

Com um jogo aberto, o painel do Meu Log mostra o cartão "Transmitir ao vivo"
(`packages/app-desktop/src/components/LiveBroadcastCard.tsx`, montado em
`GameLogPanel.tsx` só quando há jogo). Um toque em "Transmitir" abre a
transmissão no Alvanista; depois de um fim que a própria pessoa causou (o botão
"Encerrar", o prazo da bandeja), um toque basta de novo (seção 3). No ar, o cartão mostra o relógio (o tempo que falta
quando o servidor marca um fim, o tempo no ar quando não marca; `mm:ss` abaixo
de uma hora e `h:mm:ss` dela em diante), quantas pessoas assistem, "Encerrar" e
"Abrir a página da live", que abre no navegador a página que o Alvanista
devolveu. O começo, o fim e os 30 s finais de uma
transmissão com fim marcado também tocam um som e mostram um aviso em qualquer
tela do app, conforme as preferências de sons da interface e de avisos
(`packages/app-desktop/src/hooks/useLiveNotices.ts`, montado em
`layouts/RootLayout.tsx`; os tons estão em `lib/uiPrefs.ts`).

### Para quem aparece: o servidor decide

O ReEmu nunca decide sozinho quem pode transmitir. São três camadas, nesta
ordem:

1. **A permissão no `/me`.** O cartão só aparece quando o perfil da conta
   (`/api/partner/v1/me`) traz `entitlements.live.enabled` verdadeiro
   (`LiveEntitlement` em `apps/desktop/src-tauri/src/alvanista/client.rs`).
   Sem conta conectada não há leitura, e sem leitura o cartão não aparece. A
   leitura fica guardada e é refeita quando tem mais de 5 min
   (`Alvanista::live_entitlement` em `alvanista/mod.rs`).
2. **As condições locais** (seção 3): as autorizações da conta, o check-in
   automático, o tipo de jogo, o FFmpeg, a identificação do jogo no catálogo e a
   visibilidade do check-in no painel do Meu Log.
3. **O plano**, consultado na rota `allowance` e, de novo, na resposta do
   `start`: plano sem transmissão, transmissões pausadas, limite diário, cota do
   mês, capacidade do servidor.

Sem banco SQLite o serviço da transmissão não é montado
(`live::commands::install` só roda no ramo com banco, em `lib.rs`), e o cartão
não aparece.

### O que não faz

- **Jogos desenhados pela placa de vídeo não transmitem.** Um quadro que chega
  como textura ou imagem da placa de vídeo marca a sessão (seção 2), o cartão
  mostra o bloqueio "Este jogo ainda não transmite ao vivo", e um jogo que passa
  a desenhar pela placa de vídeo no meio da transmissão a encerra.
- **Sem microfone.** O som é só o do jogo, tirado do mesmo ponto que alimenta a
  saída de áudio (`audio_desktop::tap::push_game_samples`).
- **Sem área de trabalho, janela ou câmera.** A imagem é o quadro do core, antes
  dos shaders e da moldura; menus e avisos do app não entram.
- **Sem escolha de qualidade.** A transmissão sai sempre em 1280x720 a 30
  quadros por segundo, H.264 a 2500 kbps e Opus a 96 kbps (`FeedParams::recommended`
  em `crates/live-feed/src/lib.rs`). O quadro do jogo é convertido, girado e
  encaixado com barras pretas.
- **Sem gravação.** O FFmpeg só escreve RTP em portas locais, e o módulo
  `live` não escreve em disco nem no banco.

---

## 2. As peças e quem conversa com quem

### As peças da mídia

A mídia segue um caminho só. A torneira de quadros e o gancho de som pegam a
imagem e o som do jogo; o alimentador os normaliza e os escreve no FFmpeg; o
FFmpeg codifica e devolve RTP; o publicador envia esse RTP ao servidor de
mídia; o cliente WHIP apresenta o publicador ao servidor. A `Pipeline` é dona de
tudo isso durante um jogo. Uma a uma:

- **A torneira de quadros** (`FrameTap`, `crates/live-feed/src/tap.rs`) é o
  único ponto por onde o app entrega quadros à transmissão. Há uma só no
  processo (`live::tap()` em `apps/desktop/src-tauri/src/live/mod.rs`), porque o
  jogo é apresentado por dois caminhos e os dois precisam ver a mesma marca:
  `poll_frame` (`commands/game.rs`) e a bomba de vídeo (`spawn_video_pump`, em
  `lib.rs`) chamam `live::offer_frame` a cada quadro, na thread que apresenta o
  jogo, haja transmissão ou não. Parada, ela custa duas leituras atômicas. Com
  transmissão, copia o quadro de CPU e o entrega por um canal de uma posição,
  sem nunca fazer a thread do jogo esperar: o quadro que não cabe é descartado
  e contado. Quadros maiores que 1280x720 são copiados no máximo 30 vezes por
  segundo. A torneira também guarda a **marca de placa de vídeo**: um quadro de
  placa de vídeo a liga, e ela só se desfaz com `reset_session` (nenhum jogo
  rodando) ou com 90 quadros de CPU seguidos (`GPU_MARK_HEAL_FRAMES`).
- **O gancho de som** é o `audio_desktop::tap::set_live_audio_hook`. A
  `Pipeline` (abaixo) o instala durante a transmissão; ele recebe as amostras de
  `push_game_samples` e as copia para o anel do alimentador. Um dono por vez
  (`HookTicket` em `pipeline.rs`).
- **O alimentador** (`Feeder`, `crates/live-feed/src/feeder.rs`) pega a
  torneira e o gancho, normaliza as duas fontes (imagem RGBA 1280x720 a 30 por
  segundo; som em blocos de 20 ms a 48 kHz, estéreo) e as escreve no FFmpeg. Ele
  vigia o processo e avisa o fim: o FFmpeg saiu (`EncoderExited`), deixou de ler
  e atrasou mais de 2 s (`EncoderStalled`), um quadro de placa de vídeo chegou
  (`GpuFrame`) ou a escrita falhou (`Io`). Recusa começar numa sessão já marcada
  como de placa de vídeo.
- **O FFmpeg** é um processo filho. `discover_ffmpeg_bin`
  (`apps/desktop/src-tauri/src/gamelog.rs`) o procura nesta ordem, provando cada
  candidato com `-version`: a variável `FFMPEG_BIN`, a pasta `tools` dentro da
  pasta de dados do app, o `PATH` e, no Windows, a instalação do winget.
  `check_codecs` (`crates/live-feed/src/encoder.rs`) confere que ele tem
  libx264 e libopus; uma conferência que deu certo fica guardada por caminho e
  data de modificação do executável. O FFmpeg recebe a imagem pela entrada
  padrão e o som por uma porta TCP local, codifica H.264 (libx264, perfil
  baseline, preset veryfast, ajuste zerolatency, um quadro-chave por segundo,
  sem quadros B) e Opus (libopus), e devolve RTP em duas portas de 127.0.0.1. A
  linha de comando só tem portas locais (`encoder_args`).
- **O publicador** (`crates/live-publish`) lê esse RTP numa entrada local
  (`RtpIntake`, duas portas em 127.0.0.1 que duram a transmissão inteira) e o
  envia ao servidor de mídia por WebRTC, com a biblioteca str0m. Cada sessão com
  um servidor é um `PendingPublisher` (que gera a oferta SDP) e depois um
  `Publisher`. Os eventos dele são `Connected`, `Disconnected`, `Failed` (com o
  motivo `Closed` ou `Engine`) e `Stats`. A crate não fala HTTP.
- **O cliente WHIP** (`apps/desktop/src-tauri/src/live/whip.rs`) faz o POST da
  oferta e o DELETE do recurso, pelo protocolo WHIP (RFC 9725). Só uma resposta
  201 com um SDP que começa por `v=0` é sucesso; o SDP de resposta tem no máximo
  64 KiB (`MAX_ANSWER_BYTES`).
- **A `Pipeline`** (`apps/desktop/src-tauri/src/live/pipeline.rs`) junta as
  peças acima para um jogo. A ordem da partida foi medida e não muda, porque o
  servidor encerra uma sessão sem mídia pouco depois de conectar:
  1. resolve o endereço IP do servidor de mídia;
  2. abre as portas de RTP e sobe o FFmpeg, que precisa abrir as entradas a
     tempo;
  3. instala o gancho de som;
  4. gera a oferta e faz o POST do WHIP;
  5. lança a thread `live-pipeline`, dona do alimentador, do publicador e das
     portas, que repassa os eventos dos dois como `PipelineEvent`
     (`Connected`, `Disconnected`, `Stats` e `Ended`).

  O primeiro `Connected` tem prazo próprio, imposto pela `Pipeline`; vencido,
  ela termina com `NeverConnected`. `swap_publisher` troca o publicador por
  outro (outro endereço, outra credencial) sem reiniciar o FFmpeg nem trocar as
  portas. `stop` tira o gancho, para o publicador, para o alimentador (o que
  mata o FFmpeg e solta a torneira), espera a thread e apaga o recurso WHIP;
  `stop_detached` faz o mesmo sem esperar o DELETE, que segue sozinho. Soltar a
  `Pipeline` sem `stop` faz a mesma parada.

### As peças da sessão

- **A máquina de estados** (`Machine`, `apps/desktop/src-tauri/src/live/machine.rs`)
  é pura: sem relógio, rede nem threads. Recebe uma entrada (`Input`) e a hora
  (`Now`, a monotônica e a de parede), devolve os efeitos (`Effect`) e diz
  quando quer ser acordada (`next_wake`). A seção 3 descreve as fases dela.
- **O condutor** (`LiveService` e `Conductor`, em
  `apps/desktop/src-tauri/src/live/session.rs`) dá vida à máquina. Uma tarefa só
  é dona da máquina, da mídia e da tentativa em curso. Ela lê os **fatos**
  (`Facts`: há jogo, o jogo está no catálogo, o check-in automático, a marca de
  placa de vídeo, o FFmpeg com os dois codecs, a permissão do `/me` e as
  autorizações `live` e `gamelog`) fora do laço, para que um `/me` lento nunca
  segure um encerramento. Executa os efeitos: cada chamada ao Alvanista numa
  tarefa própria, a mídia uma chamada por vez numa fila, e o fim (`live/end` e a
  parada da mídia) esperado no próprio laço. Cada tentativa no ar é uma geração
  com o seu `Cancel`; o que chega de uma geração que já acabou é descartado.
  Os fatos são relidos (`LiveService::refresh`) quando o cartão é montado no
  painel (`live_state` com `refresh`), a cada toque em "Transmitir" ou "Tentar
  de novo" (`live_start`), quando a conta conecta ou desconecta
  (`live::notify_account_changed`), quando termina a renovação do perfil feita
  ao abrir o app (o evento `alvanista-status`) e quando o check-in automático
  ou a visibilidade do Meu Log é gravada (`gamelog_set_prefs` chama
  `live::notify_gamelog_prefs_changed`). Assim, ligar a preferência (o botão do
  bloqueio leva o foco até ela) faz o cartão consultar o plano, e desligá-la o
  bloqueia na hora, sem o painel abrir de novo; o mesmo vale para o seletor de
  visibilidade. A janela indo para a bandeja ou voltando dela chega à máquina
  como a entrada `Background` (`live::notify_background`, chamada por
  `system.rs`), e a máquina a lembra em toda fase.
- **Os comandos e o evento** (`apps/desktop/src-tauri/src/live/commands.rs`):
  `live_state`, `live_start`, `live_end` e `live_open_page`, e o evento
  `live-state-changed` com o `LiveStateDto` (fase, bloqueio, motivo do fim,
  limites do plano, horas, espectadores e `can_open_page`). Os tipos chegam ao
  frontend gerados em `packages/app-desktop/src/lib/bindings/` (`LivePhase`,
  `LiveBlock`, `LiveEnd`, `LiveState`), e as chamadas estão em
  `packages/app-desktop/src/lib/tauri.ts`. O mesmo arquivo tem o
  `WorkloadKeeper`, que, numa thread própria (`live-workload`), segura o
  trabalho de fundo com `NETWORK_IO` e `VIDEO_SURFACE` enquanto a transmissão
  está no ar, para que o app minimizado na bandeja não estacione o vídeo nem a
  rede.
- **O aviso do sistema** (`apps/desktop/src-tauri/src/live/notice.rs`). Quando a
  máquina devolve o efeito `Notify` (`Notice::StillLive` ou
  `Notice::EndedInBackground`), o condutor o executa por último, depois do
  `live/end` e da parada da mídia, pelo plugin `tauri-plugin-notification`
  (versão 2). Os textos vêm da interface, nos três idiomas, pelo comando
  `live_set_notice_labels`, que `useLiveNotices` chama ao montar e a cada troca
  de idioma; até a primeira chamada o Rust usa os textos em português. O
  marcador `{minutes}` chega intacto e o Rust o preenche com o número de minutos
  de `BACKGROUND_LIMIT`, o único lugar com o prazo. Cada pedido deixa uma linha
  de log de nível info, escrita antes do pedido, só com o nome do aviso. A
  seção 3 descreve quando cada aviso sai.
- **O cartão e os avisos** (`LiveBroadcastCard.tsx` e `useLiveNotices.ts`). O
  cartão se inscreve no evento antes de pedir o estado, roda um comando por vez
  e conta o relógio a cada segundo enquanto está no ar. Depois de um toque, os
  botões ficam desabilitados, mas focáveis, até o comando voltar e por pelo
  menos 600 ms (`SECOND_PRESS_GUARD_MS`): o botão que a troca de fase põe no
  lugar do tocado costuma ser o contrário dele ("Transmitir" vira "Encerrar"),
  e um segundo toque logo em seguida não faz nada. Se o foco estava no cartão e
  a troca de fase tirou o botão focado da tela, o foco volta ao primeiro botão
  do cartão; com o foco fora do cartão, nada muda. A linha de fase é uma região
  `role="status"` que fica no cartão em todas as fases, e o leitor de tela a
  anuncia a cada troca; o relógio e o número de espectadores ficam fora dela.

### Quem conversa com quem

```text
  bomba de vídeo (lib.rs)              push_game_samples
  poll_frame (commands/game.rs)        (audio-desktop)
          |                                   |
          | quadro de CPU                     | amostras do jogo
          v                                   v
  +----------------------+          +----------------------+
  | torneira de quadros  |          | gancho de som        |
  +----------------------+          +----------------------+
          | cópia, canal de 1 posição         | anel
          v                                   v
  +-------------------------------------------------------+
  | alimentador: RGBA 1280x720 a 30 por segundo,          |
  | som em blocos de 20 ms a 48 kHz                       |
  +-------------------------------------------------------+
          | imagem pela entrada padrão, som por TCP local
          v
  +----------------------+   RTP em 127.0.0.1   +----------------------+
  | FFmpeg               | -------------------> | publicador           |
  | (H.264 e Opus)       |                      | (entrada RTP e       |
  +----------------------+                      |  sessão WebRTC)      |
                                                +----------------------+
                                                          | WebRTC
                                                          v
  +----------------------+   POST da oferta     +----------------------+
  | cliente WHIP         | -------------------> | servidor de mídia    |
  |                      |   DELETE do recurso  |                      |
  +----------------------+                      +----------------------+

  A Pipeline é dona de tudo acima do servidor de mídia.


  +----------------------+  live_state, live_start,   +----------------------+
  | cartão e avisos      |  live_end, live_open_page  | comandos             |
  | (React)              | -------------------------> | (commands.rs)        |
  |                      | <------------------------- |                      |
  +----------------------+  evento live-state-changed +----------------------+
                                                                 |
                                                                 v
  +----------------------+     Input e Effect         +----------------------+
  | máquina de estados   | <------------------------> | condutor             |
  | (machine.rs)         |                            | (session.rs)         |
  +----------------------+                            +----------------------+
                                                         |               |
                                 rotas de parceiro, HTTP |               | partida, troca,
                                                         v               v parada
                                              +--------------+   +--------------+
                                              | Alvanista    |   | Pipeline     |
                                              +--------------+   +--------------+
```

No ReEmu, só o condutor fala com o Alvanista, e só a `Pipeline` fala com o
servidor de mídia: a resposta do `start` traz o endereço de ingestão e a
credencial, e o condutor os passa à `Pipeline`.

---

## 3. As fases e o que move de uma para outra

### As fases

| Fase (`Phase`) | Na interface | O que é | O cartão |
|---|---|---|---|
| `Unavailable` | `unavailable` | Sem jogo, sem a permissão no `/me` ou sem o serviço | Não aparece |
| `Blocked` | `blocked`, com o `block` | Uma condição impede de transmitir | A frase do bloqueio e, em alguns, um botão |
| `Ready` | `ready` | Pode transmitir | Os limites do plano e "Transmitir" |
| `Starting` | `starting` | Do toque até a primeira conexão da mídia | "Começando..." e "Encerrar" |
| `AwaitingVideo` | `awaitingVideo` | A mídia conectou; o servidor ainda não disse que está no ar | "Conectado. Esperando o vídeo chegar..." e "Encerrar" |
| `Live` | `live` | No ar | Relógio, espectadores, "Encerrar" e "Abrir a página da live" |
| `Reconnecting` | `reconnecting` | A mídia caiu e o ReEmu tenta voltar | "Reconectando..." e "Encerrar" |
| `Ended` | `ended`, com o `end` | A transmissão acabou | O motivo e "Transmitir" (fim voluntário) ou "Tentar de novo" (qualquer outro fim) |

As quatro do meio (`Starting`, `AwaitingVideo`, `Live` e `Reconnecting`) são as
fases **no ar** (`Phase::on_air`): enquanto uma delas vale, o condutor tem uma
tentativa aberta e o app segura o trabalho de fundo.

Os bloqueios e os botões do cartão:

| Bloqueio | Quando | Botão |
|---|---|---|
| `needsAuth` | Falta a autorização `live` ou a `gamelog` | "Autorizar", que pede as duas |
| `autoCheckinOff` | O check-in automático está desligado | "Ir ao check-in automático" |
| `gpuGame` | A sessão tem a marca de placa de vídeo | Nenhum |
| `noFfmpeg` | Nenhum FFmpeg com libx264 e libopus | Nenhum; uma dica de instalação |
| `noCatalogGame` | O jogo não foi identificado no catálogo | Nenhum |
| `tier` | O plano não inclui transmissão | "Ver planos" |
| `paused` | As transmissões estão pausadas | Nenhum |
| `dailyLimit` | O tempo de hoje acabou | Nenhum; a hora da volta, quando o servidor a manda |
| `budget` | A cota do mês acabou | Nenhum; a data da volta, quando o servidor a manda |
| `visibilityPrivate` | O seletor de visibilidade do check-in, no painel do Meu Log, está em privado, ou o servidor recusou o `start` por cartão privado | "Ir à visibilidade", que leva o foco ao seletor, só quando o seletor do painel está em privado; sem o botão quando o bloqueio veio da recusa do servidor com o seletor em outro valor |
| `noSession` | A sessão de jogo não tem cartão de check-in | "Tentar de novo" |
| `capacity` | O servidor está cheio | "Tentar de novo" |
| `unreachable` | Não foi possível falar com o Alvanista | "Tentar de novo" |

### O portão, fora do ar

Cada leitura de fatos fora do ar passa pelo portão (`local_stop` e `gate` em
`machine.rs`). A primeira condição que casar decide:

| Ordem | Condição | Fase |
|---|---|---|
| 1 | Sem jogo aberto, ou sem `entitlements.live.enabled` | `Unavailable` |
| 2 | Falta a autorização `live` ou a `gamelog` | `Blocked` (`needsAuth`) |
| 3 | Check-in automático desligado | `Blocked` (`autoCheckinOff`) |
| 4 | Marca de placa de vídeo | `Blocked` (`gpuGame`) |
| 5 | Nenhum FFmpeg com os dois codecs | `Blocked` (`noFfmpeg`) |
| 6 | Jogo sem identificação no catálogo | `Blocked` (`noCatalogGame`) |
| 7 | O seletor de visibilidade do check-in está em privado | `Blocked` (`visibilityPrivate`) |
| 8 | Nenhuma das anteriores | Consulta o `allowance`, uma consulta por vez; a fase fica como estava até a resposta |

A visibilidade privada é a última parada local de propósito: só se pede para
afrouxar uma preferência de privacidade quando nada mais impede a transmissão.
Uma parada local nunca chama o servidor.

A resposta do `allowance` (`phase_from_allowance`):

| Resposta | Fase |
|---|---|
| `enabled` falso | `Blocked` (`tier`) |
| `paused` verdadeiro | `Blocked` (`paused`) |
| Plano com limite e `daily_seconds_left` igual a zero | `Blocked` (`dailyLimit`), com `daily_resets_at` |
| Qualquer outra | `Ready`, com os limites do plano na vista |
| Uma recusa | O bloqueio da recusa (seção 4) |

Um fim fica na tela até alguém agir: em `Ended`, uma leitura de fatos só o troca
por uma das paradas locais (de 1 a 7) e não consulta o plano. O botão do cartão
chama `live_start`, que relê os fatos e aperta o botão; em `Ended` ou num
bloqueio, o toque passa pelo portão de novo (em `Unavailable`, não faz nada).
Uma resposta do `allowance` que chega depois de uma tentativa ter decidido a
fase é descartada.

**Um toque depois de um fim voluntário.** Um fim voluntário é o da própria
pessoa (o motivo `host`, que o botão "Encerrar" produz e que um servidor que
aplica a visibilidade privada também produz) e o do prazo da bandeja
(`backgroundTimeout`). Depois de um deles o cartão mostra o texto do fim e o
botão "Transmitir", e um toque consulta o plano e, se a resposta liberar,
começa a transmissão: a máquina guarda a hora do toque (`start_intent`) e a
resposta do `allowance` que chega até 10 s depois (`START_INTENT_LIMIT`) leva
direto a `Starting`. Se a resposta demora mais que isso, o cartão fica em
`Ready` e nada começa; a pessoa toca de novo. Uma recusa nessa consulta mostra o
bloqueio dela e não começa nada depois, e uma parada local que decida a fase
apaga a intenção. Os 10 s não aparecem no cartão: enquanto o plano é consultado,
ele mantém o texto do fim e o mesmo botão. Depois de qualquer outro fim (falha
de partida, conexão perdida, FFmpeg parado e os demais) o cartão mantém "Tentar
de novo", que leva a `Ready` (ou a um bloqueio) e pede um segundo toque para
transmitir.

### O seletor de visibilidade do check-in

O seletor de visibilidade do painel do Meu Log (`friends`, `public` ou
`private`; o padrão é `friends`, "Gamers conectados" na interface) é lido pelo portão como o
fato `visibility_private`, e em privado é a parada local de ordem 7
(`Block::VisibilityPrivate`, `visibilityPrivate` para a interface). Nenhum pedido
sai para o servidor. O cartão mostra o texto do bloqueio e, só quando o seletor do
painel está em privado, o botão "Ir à visibilidade", que leva o foco ao seletor
(`onFocusVisibility`, passado por `GameLogPanel.tsx`).

- **Gravar a preferência** (`gamelog_set_prefs`, `store_prefs` em `gamelog.rs`):
  os valores novos vão primeiro ao arquivo e só depois à memória, que o portão e
  as sincronizações leem; se a gravação falhar, a memória segue com os valores de
  antes. Gravar também relê os fatos da transmissão, e o cartão acompanha a
  mudança sem o painel reabrir.
- **A troca leva a visibilidade ao servidor na hora.** Uma troca de verdade do
  valor dispara, em segundo plano e sem o comando esperar, a sincronização da
  sessão de jogo (uma falha é uma linha de log de nível debug). A sincronização
  leva sempre o valor do seletor.
- **No ar, trocar o seletor para privado não encerra a transmissão no ReEmu.** A
  sincronização sai na hora; um servidor que a aplica torna o cartão privado e
  encerra a transmissão com o motivo `host`, e o cartão diz "Você encerrou a
  transmissão". O toque seguinte mostra o bloqueio de visibilidade.

**O que depende da versão do servidor.** O seletor só alcança um cartão que já
existe num Alvanista que aplica a visibilidade enviada na sincronização. Contra
um servidor que não a aplica: um cartão que nasceu privado continua privado,
diga o seletor o que disser; com o seletor em outro valor o portão local passa, o
servidor recusa o `start` (409 `visibility_private`) e o cartão mostra o texto
sem botão, porque nada no ReEmu resolve isso; e trocar o seletor para privado no
ar não faz nada. Por isso uma versão do ReEmu com o seletor só deve sair depois de
a mudança do servidor estar em produção.

### No ar

**`Starting`.** O toque em "Transmitir" com a fase em `Ready` leva a
`Starting`, arma o prazo de começar (45 s) e sincroniza a sessão de jogo.

| Entrada | O que acontece |
|---|---|
| A sessão de jogo ficou pronta, com cartão | Chama o `start` com o `session_id` do cartão |
| A sessão respondeu sem cartão | `Blocked` (`noSession`), sem `live/end` |
| A sincronização da sessão falhou | `Blocked` (`unreachable`), sem `live/end` |
| O `start` recusou | O bloqueio da recusa, sem `live/end` |
| O `start` aceitou | Pede a mídia com a ingestão recebida (uma vez só na tentativa), guarda a validade da credencial e, no plano sem limite, marca a renovação |
| A mídia não começou | `Ended`: `encoderStopped` se o FFmpeg não subiu, `gpuGame` se a sessão é de placa de vídeo, `startFailed` nos outros casos; com `live/end` |
| O primeiro `Connected` | `AwaitingVideo`; a primeira consulta ao `current` sai 2 s depois |
| A `Pipeline` terminou sem nunca conectar | `Ended` (`startFailed`), com `live/end` |
| O prazo de começar venceu | `Ended` (`startFailed`); cancela o que estiver a caminho e chama `live/end` |

**`AwaitingVideo`.** O `current` é consultado no ritmo (seção 5).

| Entrada | O que acontece |
|---|---|
| O `current` diz `live` | `Live`; o prazo de começar cai e a sincronização periódica da sessão é marcada |
| `Disconnected` | `Reconnecting` |
| O prazo de começar venceu | `Ended` (`startFailed`), como acima |

**`Live`.** O `current` segue no ritmo e atualiza os espectadores, o começo e o
fim marcado; um fim marcado mais perto que a próxima consulta adianta a
consulta para ele. A sessão de jogo é sincronizada a cada 30 min (o resultado é
ignorado). No plano sem limite, a credencial de publicação é renovada antes de
acabar (abaixo). Um `Disconnected` leva a `Reconnecting`.

**`Reconnecting`.** Abre uma janela de 30 s e pede ao `start` uma nova
ingestão, ou reaproveita um `start` ou uma troca que já esteja a caminho.

| Entrada | O que acontece |
|---|---|
| O `start` responde com a mesma transmissão | Troca o publicador (`swap_publisher`) com o FFmpeg rodando |
| O `start` responde com outra transmissão | O servidor já tinha encerrado esta: `Ended` (`connectionLost`), com `live/end`, que fecha a nova |
| O `start` responde que a autorização acabou | `Ended` (`authEnded`), sem `live/end` |
| Outra recusa, ou a troca falhou | Nova tentativa 3 s depois, se couber na janela |
| `Connected` | Volta a `Live` se a transmissão já tinha ficado no ar, senão a `AwaitingVideo`; um `start` ainda a caminho passa a ser descartado |
| A janela venceu | Decisão pendente (conexão perdida) e consulta ao `current` |

Uma resposta do `start` que chega depois de a janela vencer é descartada sem ser
lida. A seção 8 descreve o que isso deixa no servidor.

**Em qualquer fase no ar:**

| Entrada | O que acontece |
|---|---|
| "Encerrar" | `Ended` com o motivo `host`; cancela o que estiver a caminho, chama `live/end` e para a mídia |
| O jogo foi descarregado | `Unavailable`; cancela, chama `live/end` e para a mídia |
| O app está fechando | Igual, e a parada da mídia espera o DELETE do recurso WHIP |
| A janela ficou na bandeja por `BACKGROUND_LIMIT` (só em `Starting`, `AwaitingVideo`, `Live` e `Reconnecting`, e sem decisão pendente) | `Ended` (`backgroundTimeout`); cancela o que estiver a caminho, chama `live/end` (se o `start` chegou a responder) e para a mídia, e só então pede o aviso de fim (seção abaixo) |
| O `current` diz que a transmissão terminou | `Ended` com o motivo do servidor, sem `live/end` |
| O `current` não tem transmissão, ou tem outra | `Ended` com o motivo genérico do servidor, sem `live/end` |
| O `current` responde que a autorização acabou | `Ended` (`authEnded`), sem `live/end` |
| O alimentador viu um quadro de placa de vídeo | `Ended` (`gpuGame`), com `live/end` |
| O FFmpeg saiu, travou ou a escrita falhou | `Ended` (`encoderStopped`), com `live/end` |
| Um publicador novo, depois de uma troca, nunca conectou | Decisão pendente (conexão perdida) |
| O servidor de mídia fechou a sessão | Decisão pendente: conexão perdida, se uma troca está a caminho ou falhou há até 10 s; senão sessão de mídia fechada |

Uma **decisão pendente** é uma queda que só o servidor sabe explicar
(`decide`). A fase fica como está, nenhum prazo corre, e o condutor consulta o
`current`. Se o servidor já encerrou a transmissão, vale o motivo dele, sem
`live/end`. Se ela segue aberta (ou a consulta falha), vale a decisão: conexão
perdida (`connectionLost`) com `live/end`, ou sessão de mídia fechada
(`mediaClosed`) sem `live/end`, porque quem fechou foi o servidor. Em
`Reconnecting`, um `Connected` que chega antes da resposta desfaz a decisão.

### A renovação da credencial

Só no plano sem limite (`limits.unlimited` na resposta do `start`). A renovação
é um novo `start`, marcado para 5 min antes do fim da validade da credencial em
uso e nunca antes de 5 min depois de ela entrar em uso. A validade vem do
servidor (`token_expires_at`) e é levada ao relógio local contada do instante
em que a resposta chegou (`local_instant`). A resposta só é usada se a
credencial nova acabar depois da em uso, comparando as duas horas como o
servidor as mandou; então o publicador é trocado. Uma credencial que não
estende a validade, uma recusa ou uma troca que falha são uma renovação que
falhou: a seguinte sai 30 s depois, nunca antes do piso, e só se a credencial
em uso ainda valer nesse instante pelo relógio local; vencida, não há nova
tentativa (`retry_renewal`). Uma resposta do `start` de renovação com outra
transmissão encerra com o motivo genérico do servidor, com `live/end`.

### A janela na bandeja, no ar

**Como se chega à bandeja com a transmissão no ar.** Só há um caminho: o botão de
minimizar da janela, com a preferência "Minimizar para a bandeja" ligada
(`on_main_resized` em `system.rs`; a preferência vem desligada). Esse caminho
pausa o jogo, esconde a janela e avisa a máquina (`live::notify_background`). Os
outros dois caminhos, fechar a janela com "Manter em segundo plano ao fechar" e o comando
`enter_tray`, descarregam o jogo antes de esconder a janela, o que encerra a
transmissão pelo caminho de sempre (seção 3, "Em qualquer fase no ar"); eles não
mostram aviso nenhum. Voltar pelo ícone da bandeja ou pelo menu dela
(`system::restore`) avisa a máquina de novo.

**O que acontece.** Na bandeja, com a transmissão no ar, o jogo fica pausado e a
transmissão continua: o alimentador repete o último quadro, com silêncio, e quem
assiste vê um quadro parado. A máquina arma o prazo `BACKGROUND_LIMIT`, de 10
min, contado do instante em que a janela some, e pede o aviso `StillLive`, que o
condutor mostra como notificação do sistema dizendo que a transmissão segue ao
vivo e quando ela acaba.

- **Voltar antes do prazo** desarma o prazo. Cada ida à bandeja dá um aviso e um
  prazo novo inteiro.
- **No prazo,** a máquina encerra a transmissão com a causa `BackgroundTimeout`
  (`backgroundTimeout` para a interface), pelo mesmo caminho do botão
  "Encerrar" (`live/end`, parada da mídia), e só depois pede o aviso
  `EndedInBackground`, que diz que a transmissão foi encerrada. Quando a janela
  volta, o cartão mostra o texto de `live.end.backgroundTimeout` e o botão
  "Transmitir", que basta tocar uma vez (seção 3, um toque depois de um fim
  voluntário).
- **Uma transmissão que começa com a janela já na bandeja** arma o prazo e pede o
  aviso `StillLive` no começo (`Machine::begin`).
- **Com uma decisão pendente** (queda que só o servidor explica), o relógio do
  prazo fica parado: a decisão encerra a transmissão pelo motivo dela, e nenhum
  aviso de "encerrada na bandeja" sai.
- **Fora do ar** a máquina só lembra que a janela está na bandeja; a fase, a vista
  e a intenção de começar não mudam.

**O aviso.** O pedido passa por `live::notice::show`. Uma falha vira uma linha de
aviso no log e nada mais; o aviso nunca muda a transmissão nem o prazo. `show`
sem erro não prova que a notificação apareceu: no Windows e no macOS o plugin
entrega o pedido a uma tarefa e descarta o resultado. Por isso cada pedido deixa
antes uma linha de log de nível info, só com o nome do aviso. A notificação não
tem clique: nenhum tratador está registrado, e tocar nela não faz nada.

### As três regras

Três regras atravessam todas as transições (o comentário do módulo
`machine.rs` as declara):

1. nunca dois pedidos de mídia (`StartMedia`) numa mesma tentativa;
2. nunca `live/end` numa transmissão que o servidor já encerrou;
3. toda mídia pedida é parada.

A máquina também só aceita o resultado que está esperando: a resposta atrasada
de uma chamada que ela já abandonou não muda nada.

Os efeitos de uma entrada saem sempre na mesma ordem: cancelar a partida,
avisar a interface, o trabalho pedido, `live/end` e parar a mídia. A fase já é a
final quando a lista sai: a tela não espera o `live/end` nem o DELETE para
mudar. O `live/end` só sai se o `start` chegou a responder com sucesso, e a
parada da mídia só sai se a mídia chegou a ser pedida.

---

## 4. As rotas do Alvanista

Todas passam pelo cliente das rotas de parceiro (`partner_json_with_timeout` em
`apps/desktop/src-tauri/src/alvanista/mod.rs`), com o par de tokens da conta.

| Rota | Método | Quando | O que vai | O que a resposta boa vira |
|---|---|---|---|---|
| `/api/partner/v1/me` | GET | Na leitura dos fatos, quando a leitura guardada tem mais de 5 min | Nada | A permissão (`entitlements.live`: `enabled`, `unlimited`, `promo`, `max_seconds`) |
| `/api/partner/v1/play-sessions/sync` | POST | Antes do `start`, a cada 30 min no ar e, em segundo plano, a cada troca de verdade do seletor de visibilidade | A sessão de jogo do Meu Log, como o check-in automático já manda, sempre com a visibilidade do seletor | O `session_id` e o `post_id` do cartão de check-in; sem `post_id` a sessão não tem cartão (`noSession`) |
| `/api/partner/v1/live/allowance` | GET | No portão, com as condições locais em ordem | Nada | `Allowance`: `Ready` ou um bloqueio |
| `/api/partner/v1/live/start` | POST | No toque, em cada reconexão e em cada renovação | O `session_id` e `trigger` igual a `manual` | `StartAnswer`: a transmissão (`live_id`, `post_id`, `state`), a ingestão (protocolo, endereço, credencial e validade), os limites e o `watch_url` |
| `/api/partner/v1/live/current` | GET | 2 s depois da primeira conexão, depois a cada 10 s, e para decidir uma queda | Nada | A transmissão aberta ou recém encerrada da conta (`live_id`, `state`, espectadores, começo, fim marcado, motivo do fim, `watch_url`); `live` nulo é "nenhuma" |
| `/api/partner/v1/live/end` | POST | Quando o ReEmu encerra | Nada: a rota não nomeia a transmissão | Nada; uma falha só vai para o log |

`/api/partner/v1/play-sessions/end` também roda quando o jogo é descarregado,
pelo Meu Log (`gamelog::on_game_unloaded`), fora da função de transmissão.

A sincronização da sessão é a mesma do check-in automático
(`sync_play_session_for_live` chama `sync_active_play_session`), com a mesma
regra: sem o check-in automático, sem a autorização `gamelog` ou sem o jogo
identificado, ela não chama o servidor, e vale o cartão que a sessão já tiver.

A resposta do `start` passa por uma conferência antes de ser aceita: o protocolo
tem que ser `whip` e o endereço, `https` com host. Num build de depuração vale
também `http` para `127.0.0.1` ou `localhost`, o que serve à ponta a ponta local
(`ingest_is_acceptable` em `api.rs`). Um endereço que não passa, um JSON que não
se lê ou uma data ilegível viram recusa (`unavailable`).

### As recusas

`refusal_from` (`apps/desktop/src-tauri/src/live/api.rs`) lê o status e o código
do erro (`error` como texto ou `error.code`). `block_from` (`machine.rs`) diz o
bloqueio que cada recusa mostra:

| Status e código | Recusa | Bloqueio |
|---|---|---|
| 503 `live_unavailable` | `Unavailable` | `unreachable` |
| 400 `invalid_request` | `InvalidRequest` | `unreachable` |
| 503 `live_paused` | `Paused` | `paused` |
| 503 `billing_unavailable`, 500 `billing_not_configured` | `Billing` | `unreachable` |
| 402 `tier_insufficient` | `Tier` | `tier` |
| 409 `no_session` | `NoSession` | `noSession` |
| 409 `visibility_private` | `VisibilityPrivate` | `visibilityPrivate` |
| 402 `budget_exhausted` | `BudgetExhausted`, com `error.resets_at` | `budget` |
| 402 `daily_limit_reached` | `DailyLimit`, com `error.resets_at` | `dailyLimit` |
| 503 `capacity` | `Capacity` | `capacity` |
| 403 `insufficient_scope` | `MissingScope` | `needsAuth` |
| Qualquer outro par | `Unavailable` | `unreachable` |

Antes da tabela, o cliente da conta (`parse_partner_response` em
`alvanista/client.rs`) trata o transporte. Um 401 renova o par de tokens uma vez
e repete o pedido; um segundo 401 é a autorização que acabou, o que limpa o
espelho do perfil e a leitura da permissão, e vira `needsAuth` fora do ar ou o
fim `authEnded` no ar. Um 404 genérico, um 429, um erro 5xx fora da tabela e uma
falha de rede viram falha de rede, que mostra `unreachable`.

### Os motivos de fim do servidor

O `current` de uma transmissão encerrada traz `end_reason`. `EndReason::from_wire`
reconhece `host`, `session_ended`, `time_limit`, `budget_limit`,
`bitrate_limit`, `signal_lost`, `never_started`, `node_lost` e `admin`, cada um
com a sua frase no cartão (`live.end.*` nos textos); qualquer outro valor, ou
nenhum, vira o genérico "A transmissão terminou". Os fins que o ReEmu decide
sozinho são `encoderStopped`, `gpuGame`, `connectionLost`, `mediaClosed`,
`startFailed`, `authEnded` e `backgroundTimeout` (o prazo da janela na bandeja,
seção 3). O botão "Encerrar" vira o motivo `host`.

---

## 5. Os prazos

### A máquina (`apps/desktop/src-tauri/src/live/machine.rs`)

| Prazo | Valor | Constante |
|---|---|---|
| Do toque até o servidor dizer que está no ar | 45 s | `START_DEADLINE` |
| Primeira consulta ao `current`, contada da primeira conexão | 2 s | `CURRENT_FIRST` |
| Ritmo das consultas ao `current` | 10 s | `CURRENT_EVERY` |
| Sincronização da sessão de jogo no ar | 30 min | `SYNC_EVERY` |
| Antecedência da renovação da credencial | 5 min | `RENEW_BEFORE` |
| Mínimo entre a credencial entrar em uso e a renovação seguinte | 5 min | `RENEW_FLOOR` |
| Entre uma renovação que falhou e a seguinte | 30 s | `RENEW_RETRY` |
| Janela de reconexão | 30 s | `RECONNECT_WINDOW` |
| Entre uma tentativa de reconexão que falhou e a seguinte | 3 s | `RECONNECT_RETRY` |
| Primeira conexão da mídia (passado à `Pipeline`) | 15 s | `FIRST_CONNECTION` |
| Quanto tempo um fechamento da sessão de mídia ainda é culpa de uma troca que falhou | 10 s | `SWAP_AFTERMATH` |
| O mais longe que uma hora do servidor vai no relógio local | 366 dias | `FARTHEST` |
| Quanto a janela pode ficar na bandeja com a transmissão no ar, contado de quando ela some | 10 min | `BACKGROUND_LIMIT` |
| Até quanto depois do toque a resposta do plano ainda começa a transmissão sozinha, depois de um fim voluntário | 10 s | `START_INTENT_LIMIT` |

### O condutor (`apps/desktop/src-tauri/src/live/session.rs`)

| Prazo | Valor | Onde |
|---|---|---|
| Teto de uma chamada ao servidor, da sincronização da sessão e de uma troca de publicador | 60 s | `CALL_CEILING` |
| Ritmo do relógio do condutor | 250 ms | `Timing::product`, campo `tick` |
| Orçamento do `live/end` de um encerramento | 2 s | `Timing::product`, campo `end_budget` |
| Idade máxima da leitura da permissão do `/me` | 5 min | `Timing::product`, campo `me_max_age` |
| Orçamento do `live/end` ao fechar o app | 1 s | `Timing::product`, campo `exit_end_budget` |
| Aviso no log quando a partida cancelada demora a voltar (a espera continua) | 3 s | `Timing::product`, campo `start_back_warning` |

### Fora do módulo

| Prazo | Valor | Onde |
|---|---|---|
| Cada pedido às rotas de parceiro | 15 s | `TIMEOUT` em `apps/desktop/src-tauri/src/alvanista/client.rs` |
| Teto total da transmissão ao fechar o app | 2 s | Número no código, sem constante, em volta de `live::on_app_exit` no `ExitRequested` de `apps/desktop/src-tauri/src/lib.rs` |

### A mídia

| Prazo | Valor | Onde |
|---|---|---|
| Resolver o nome do servidor de mídia | 5 s | `RESOLVE_DEADLINE` em `apps/desktop/src-tauri/src/live/pipeline.rs` |
| A thread aceitar uma troca de publicador | 15 s | `SWAP_HANDOVER_DEADLINE` em `pipeline.rs` |
| Ritmo da thread da transmissão | 50 ms | `OWNER_TICK` em `pipeline.rs` |
| Intervalo das estatísticas do alimentador dentro da `Pipeline` | 1 s | `FEED_STATS_INTERVAL` em `pipeline.rs` |
| Cada pedido do cliente WHIP (POST e DELETE) | 10 s | Número no código, sem constante, em `WhipClient::new` (`apps/desktop/src-tauri/src/live/whip.rs`) |
| O FFmpeg abrir as entradas depois de iniciado | 10 s | `ENCODER_START_DEADLINE` em `crates/live-feed/src/lib.rs` |
| Atraso acumulado além do qual o alimentador desiste | 2 s | `BACKLOG_LIMIT` em `crates/live-feed/src/lib.rs` |
| Conferência dos codecs | 5 s | `CODEC_CHECK_DEADLINE` em `crates/live-feed/src/encoder.rs` |
| Espera pela saída escrita de um FFmpeg que já saiu | 1 s | `OUTPUT_GRACE` em `encoder.rs` |
| Ritmo do supervisor do alimentador | 100 ms | `SUPERVISOR_TICK` em `crates/live-feed/src/feeder.rs` |
| Intervalo padrão das estatísticas do alimentador | 10 s | `STATS_INTERVAL` em `feeder.rs` |
| Um erro de escrita esperar o FFmpeg aparecer como encerrado | 500 ms | `EXIT_GRACE` em `feeder.rs` |
| Intervalo mínimo entre cópias de quadros grandes | 1/30 s | `LARGE_FRAME_INTERVAL` em `crates/live-feed/src/tap.rs` |
| Quadros de CPU seguidos que desfazem a marca de placa de vídeo | 90 quadros | `GPU_MARK_HEAL_FRAMES` em `crates/live-feed/src/lib.rs` |
| A parada da entrada RTP insistir antes de deixar a leitora para trás | 2 s | `STOP_LIMIT` em `crates/live-publish/src/intake.rs` |
| Intervalo das estatísticas do publicador | 10 s | `DEFAULT_STATS_INTERVAL` em `crates/live-publish/src/publisher.rs` |
| Espera máxima do laço do publicador | 100 ms | `MAX_WAIT` em `publisher.rs` |

### O gatilho de desenvolvimento (`apps/desktop/src-tauri/src/live/dev.rs`)

| Prazo | Valor | Onde |
|---|---|---|
| Ritmo do vigia | 500 ms | `TICK` |
| Tempo do jogo fora de `Idle` antes de transmitir | 2 s | `SETTLE` |
| Espera de um novo `Connected` depois de um `Disconnected` | 10 s | `RECONNECTION_WAIT` |
| Primeira conexão | 15 s | Número no código, sem constante; o mesmo valor de `FIRST_CONNECTION`, mas não a usa |

### A interface

| Prazo | Valor | Onde |
|---|---|---|
| Antecedência do aviso de fim | 30 s | `WARN_MS` em `packages/app-desktop/src/hooks/useLiveNotices.ts` |
| Relógio do cartão no ar | 1 s | Número no código, em `LiveBroadcastCard.tsx` |
| Botões do cartão sem efeito depois de um toque, no mínimo | 600 ms | `SECOND_PRESS_GUARD_MS` em `LiveBroadcastCard.tsx` |

---

## 6. Segredos

| Segredo | Onde vive | Quem recebe | O que nunca recebe |
|---|---|---|---|
| O par de tokens da conta do Alvanista | O chaveiro do sistema, no serviço `com.reemu.desktop` (`SERVICE` em `apps/desktop/src-tauri/src/credentials.rs`) | O cliente das rotas de parceiro, no cabeçalho dos pedidos | A `Pipeline` e o servidor de mídia: a mídia só recebe a ingestão |
| O endereço de ingestão e a credencial de publicação | Só na memória, da resposta do `start` até a `Pipeline` | O cliente WHIP: o endereço é o destino do POST; a credencial vai só no cabeçalho `Authorization` do POST e do DELETE, marcada como sensível | O log, as mensagens de erro, a interface, a linha de comando do FFmpeg, o disco e o banco |
| O endereço do recurso WHIP (`Location`) | A `WhipSession`, na memória | O DELETE | Outro servidor: um `Location` de outra origem é descartado e nenhum DELETE sai; o de mesma origem é guardado sem usuário e senha |
| As credenciais do ICE (WebRTC) | Dentro do publicador | O servidor de mídia | O log (abaixo) |

Como o código garante isso:

- `Secret` (`apps/desktop/src-tauri/src/live/api.rs`) guarda o endereço e a
  credencial; o `Debug` e o `Display` dele escrevem `<segredo>`, e o conteúdo só
  sai por `expose`, ao montar a `PipelineConfig`. `Ingest`, `StartAnswer`,
  `Input`, `Effect` e `PipelineConfig` não derivam `Debug`.
- O condutor registra da resposta do `start` só o `live_id`, o `session_id`, o
  `post_id` e o estado (`note` em `session.rs`).
- Os erros do cliente WHIP levam só códigos de status. O cliente nunca segue
  redirecionamento, então a credencial não vai para outro endereço.
- O `LiveStateDto` não tem endereço nenhum. O `watch_url` fica no Rust; a
  interface só recebe `can_open_page`, e `live_open_page` só abre um endereço do
  site do Alvanista (`alvanista::is_site_url` e `open_in_browser`). O teste
  `the_dto_has_no_url_and_no_secret` (`commands.rs`) protege isso.
- O FFmpeg só conhece portas locais.
- Os registros de nível TRACE da biblioteca WebRTC levam as credenciais do ICE.
  O app registra a partir de Info (`lib.rs`), e o TRACE dos alvos `str0m` e
  `is` nunca deve ser ligado (`crates/live-publish/src/lib.rs`).
- No gatilho de desenvolvimento, o endereço pode levar uma credencial escrita
  como usuário e senha no próprio endereço; ela acompanha só o POST, nunca vai
  para o log, e o recurso que o servidor devolve é guardado sem ela.

---

## 7. Como testar

### Na CI (`.github/workflows/ci.yml`)

- **Rust, no Ubuntu:** `cargo fmt --all --check`, `cargo clippy --workspace
  --all-targets -- -D warnings`, `cargo test --workspace` e a conferência de que
  os tipos gerados em `packages/app-desktop/src/lib/bindings` estão no commit.
- **`cargo audit`, no Ubuntu:** confere o `Cargo.lock` contra o banco de avisos
  de segurança do RustSec, sem compilar o projeto; os avisos ignorados e o
  motivo de cada um estão no próprio job.
- **Windows, `cargo check` cruzado, no Ubuntu:** `scripts/check-windows.sh`
  confere que o workspace inteiro compila para `x86_64-pc-windows-gnu`, sem
  ligar nem gerar executável.
- **Windows, testes, num Windows de verdade:** instala as dependências do
  frontend e constrói a interface (`pnpm --filter app-desktop build`, porque o
  app embute a interface ao compilar) antes de `cargo test --workspace`.
- **Frontend:** `pnpm --filter app-desktop lint`, `test` (Vitest) e `build`.

O que esses testes cobrem na função:

- `machine.rs`: cada transição, com relógio de mentira, e as três regras.
- `session.rs`: o condutor com mídia de mentira (`FakeMedia`), sessão de jogo de
  mentira (`FakeSession`) e as rotas do Alvanista simuladas por HTTP, no
  próprio teste (`wiremock`).
- `api.rs`: a leitura das respostas e a tabela de recusas.
- `whip.rs` e `pipeline.rs`: o cliente WHIP e as partes da `Pipeline` que não
  precisam do FFmpeg, contra um servidor HTTP de mentira.
- `notice.rs`: o preenchimento de `{minutes}`, o texto de cada aviso e os
  padrões em português. `gamelog.rs`: a gravação que só guarda na memória o que
  foi escrito no arquivo e a troca de visibilidade que conta como mudança.
- `commands.rs`: o DTO sem endereço nem segredo, a página oferecida só quando o
  comando a abriria (contra um site fixo, por `dto_from_against`), e o trabalho
  de fundo.
- `crates/live-feed`: a torneira, o ritmo, o encaixe da imagem e o alimentador
  com um codificador de mentira.
- `crates/live-publish`: o publicador contra um receptor str0m no mesmo
  processo (`testkit.rs`).
- `LiveBroadcastCard.test.tsx` e `useLiveNotices.test.ts`: o cartão e os
  avisos.

Rode os testes sem `REEMU_ALVANISTA_BASE` no ambiente: os de `alvanista/mod.rs`
leem o site por `base_urls()`, que num build de depuração obedece a essa
variável.

### Os testes que pedem um FFmpeg de verdade

Marcados com `#[ignore]`, rodam à mão com `--ignored` e um FFmpeg de
`FFMPEG_BIN` ou do `PATH`:

- nove em `apps/desktop/src-tauri/src/live/pipeline.rs` (partida, cancelamento
  em cada passo, troca de publicador, o fim sem conexão), sem servidor de
  mídia de verdade: o lado WHIP é um servidor HTTP de mentira ou uma porta
  fechada;
- um em `apps/desktop/src-tauri/src/live/session.rs`
  (`the_real_media_port_maps_a_refused_offer_to_refused`);
- dois em `crates/live-feed/src/encoder.rs`, mais um ajudante que só roda como
  filho de outro teste;
- um em `crates/live-feed/src/feeder.rs` (`real_ffmpeg_takes_the_feed`).

Um teste de `crates/live-publish/src/intake.rs` também é ignorado: não usa o
FFmpeg, mas roda em tempo real, cerca de 60 s com a máquina carregada.

Por exemplo, `cargo test -p live-feed -- --ignored` e
`cargo test -p reemu-desktop live:: -- --ignored`.

### O gatilho de desenvolvimento

Só num build de depuração. Com `REEMU_LIVE_DEV_WHIP_URL` apontando para um
recurso WHIP (`http` ou `https`), o app transmite sozinho o jogo que estiver
rodando, sem a máquina, sem o condutor e sem o Alvanista
(`apps/desktop/src-tauri/src/live/dev.rs`). Um vigia olha a sessão a cada meio
segundo; quando o jogo está há 2 s fora de `Idle` e a torneira não tem a marca
de placa de vídeo, ele monta uma `Pipeline` para esse endereço. Depois de uma
falha ou de um fim, só tenta de novo no jogo seguinte. As linhas de estatística
vão para o log (alvo `live`). Com `REEMU_LIVE_DEV_SWAP_AFTER_SECS`, também só de
depuração, a transmissão troca o publicador uma vez, para o mesmo endereço,
essa quantidade de segundos depois do primeiro `Connected`: exercita a troca com
o FFmpeg rodando.

Para medir a sincronia de imagem e som sem o app, o exemplo
`crates/live-feed/examples/pattern.rs` manda, uma vez por segundo, um clarão
branco e um apito de 1 kHz juntos pelo caminho inteiro (alimentador, FFmpeg,
publicador e servidor de mídia); quem assiste no navegador mede a distância
entre os dois. Uso: `cargo run -p live-feed --example pattern -- <endereço WHIP
http> <segundos>`, com o FFmpeg de `FFMPEG_BIN` ou do `PATH`. O programa nunca
imprime o endereço, o recurso nem os SDP.

### A ponta a ponta local

Exercita o caminho inteiro: o cartão, a máquina, o condutor, a sessão de jogo de
verdade, a conta, a mídia e o encerramento. Usa duas coisas de fora do
repositório: o **servidor de teste local**, um servidor de mídia que aceita WHIP
por `http` e deixa assistir no navegador, e **um Alvanista de teste local**, que
responde às rotas que a função usa. O que ela mediu está na seção 8.

O app roda num **build de depuração**, o único que aceita as variáveis abaixo e
a ingestão por `http` em `127.0.0.1` ou `localhost`:

| Variável | Para quê |
|---|---|
| `REEMU_ALVANISTA_BASE` | Aponta o site e a API para o Alvanista de teste local: `"<site>,<api>"`, ou um endereço só para os dois (`alvanista/config.rs`) |
| `REEMU_KEYRING_SERVICE` | Dá à instância de teste um serviço próprio no chaveiro do sistema, para ela não escrever por cima da sessão da instalação de verdade (`credentials.rs`; o log avisa quando o nome foi trocado). Um nome igual a `com.reemu.desktop` sem diferenciar maiúsculas de minúsculas conta como não definido: vale o serviço real, sem a linha no log, porque o Gerenciador de Credenciais do Windows pode comparar os nomes sem diferenciar caixa. `REEMU_DATA_DIR` sozinho não separa o chaveiro |
| `REEMU_DATA_DIR` | Uma pasta de dados vazia: banco, preferências e o resto do app separados da instalação de verdade (vale em qualquer build) |
| `FFMPEG_BIN` | Opcional: o FFmpeg a usar |

O Alvanista de teste local precisa responder:

- a página de consentimento, `/conectar` no site, devolvendo o navegador ao
  retorno local do ReEmu (em `127.0.0.1`) com o código de autorização e o mesmo
  `state` que recebeu;
- `/api/partner/oauth/token`, com um par de tokens cujas autorizações
  concedidas incluam `live` e `gamelog` (as concedidas na resposta valem sobre
  as pedidas);
- `/api/partner/v1/me`, com `entitlements.live.enabled` verdadeiro;
- `/api/partner/v1/play-sessions/sync`, com um `session_id` e um `post_id`, e
  `/api/partner/v1/play-sessions/end`;
- as quatro rotas `live/` da seção 4: o `start` com uma ingestão de protocolo
  `whip` cujo endereço aponta, por `http`, para o servidor de teste local em
  `127.0.0.1`; o `current` passando de `pending` para `live` (e para `ended`
  com um motivo, para testar o fim pelo servidor); e um `watch_url` no site de
  teste, sem o qual "Abrir a página da live" não aparece.

Para exercitar o seletor de visibilidade, o Alvanista de teste local também
precisa aplicar, na sincronização da sessão, a visibilidade que o ReEmu manda
(um cartão que vira privado encerra a transmissão no ar com o motivo `host`) e
recusar o `start` de um cartão privado com 409 `visibility_private`. Para
imitar um servidor que não aplica a visibilidade, ele ignora o campo.

O jogo precisa ser identificado no catálogo (a sincronização da sessão pede o
jogo), desenhar pela CPU e rodar com o check-in automático ligado.

Para exercitar a bandeja: ligue "Minimizar para a bandeja" (vem desligada),
ponha uma transmissão no ar e minimize a janela pelo botão de minimizar. Uma
notificação deve sair no mesmo segundo, o jogo fica pausado e a transmissão
segue no ar; um clique no ícone da bandeja traz a janela de volta. Para ver o
prazo vencer é preciso esperar os 10 min com a janela escondida (não há como
encurtar o prazo num build); o cartão, ao voltar, mostra o texto do fim da
bandeja e "Transmitir". Num build rodado de uma pasta `target\debug`, a
notificação do Windows sai com a identidade do PowerShell; um build instalado
usa o identificador do aplicativo.

---

## 8. Limites conhecidos e o que não foi verificado

Cada item vale sozinho.

### Limites conhecidos

- **Jogos desenhados pela placa de vídeo não transmitem.** O cartão mostra o
  bloqueio, e um jogo que passa a desenhar pela placa no meio da transmissão a
  encerra.
- **A transmissão leva o que a janela do jogo apresenta.** Carga na máquina que
  engasga a apresentação aparece como quadros repetidos e descartados e como
  descartes de som.
- **A validade da credencial é medida contra o relógio de parede local.** Com o
  relógio adiantado em quase a validade inteira, a transmissão sem limite troca
  de publicador a cada 5 min (o piso), e cada troca congela quem assiste; com o
  relógio atrasado em mais de 5 min, a renovação sai depois do vencimento real.
  O condutor só avisa no log quando a credencial de um plano sem limite chega
  com menos de 5 min pelo relógio local.
- **Uma renovação que falha com a credencial já vencida não tenta de novo.** A
  próxima credencial só vem de uma reconexão.
- **Um corte de rede abaixo de cerca de 24 s não é percebido pelo ReEmu:** o
  publicador o absorve, e nada muda na fase. Acima disso a fase vai a
  `Reconnecting`, e a janela da reconexão é de 30 s. Na ponta a ponta local,
  congelar o servidor de teste local por 14 s não mudou a fase nem fez pedido
  novo; por 28 s, a fase passou a `Reconnecting` aos 24 s, e a reconexão pediu
  outra abertura, trocou o publicador e voltou ao ar com o mesmo processo do
  FFmpeg.
- **Cada troca de publicador custa a quem assiste uma reconexão do leitor,** na
  renovação da credencial e na reconexão. Na ponta a ponta local, um leitor que
  não reconecta sozinho parou de receber na troca.
- **Uma resposta de reconexão que chega depois da janela de 30 s é descartada
  sem ser lida.** Se o servidor já tinha encerrado a transmissão, esse pedido
  abriu outra: a transmissão termina com o motivo genérico ("A transmissão
  terminou", quando o `current` já mostra a nova) em vez de "A conexão caiu e
  não voltou", sem `live/end` (a rota não nomeia a transmissão), e a nova fica
  pendente no servidor, sem vídeo, até o servidor cortá-la ou até o próximo
  "Transmitir", que a assume. A ponta a ponta local reproduziu essa ordem, e o
  "Transmitir" seguinte, dentro de um minuto, assumiu a pendente e a pôs no ar.
  O cliente não tem regra própria para esse caso.
- **Minimizar para a bandeja com a transmissão no ar pausa o jogo e mantém a
  transmissão:** quem assiste vê o último quadro parado até a pessoa voltar ao
  jogo ou encerrar, ou até os 10 min da bandeja (seção 3). A bandeja mostra
  "Transmissão ao vivo", e sair por ela encerra a transmissão com `live/end`.
- **O prazo e os avisos da bandeja só cobrem a bandeja.** Com "Minimizar para a
  bandeja" desligada (o padrão), uma janela minimizada para a barra de tarefas
  com a transmissão no ar não ganha aviso nem prazo, como antes.
- **O aviso "você continua ao vivo" pode sair com a transmissão ainda
  começando, e promete 10 min** seja qual for o tempo que o plano ainda tem. Se a
  transmissão acaba por outro motivo enquanto a janela está na bandeja (fim do
  servidor, conexão perdida, partida que falhou), nenhum segundo aviso diz isso.
- **Tocar na notificação não faz nada:** nenhum tratador de clique está
  registrado. Que `show` volte sem erro não prova que ela apareceu (no Windows e
  no macOS o plugin descarta o resultado). Num build rodado de `target\debug`, a
  do Windows sai com a identidade do PowerShell.
- **Se o ícone da bandeja não puder ser criado, o jogo já foi pausado** (a ordem
  é mais antiga que o aviso): a janela fica minimizada e a transmissão fica no ar
  com um quadro parado, sem aviso nem prazo.
- **Trocar o seletor para privado no ar não avisa antes de acontecer,** e o
  cartão diz que a pessoa encerrou a transmissão. Contra um servidor que não
  aplica a visibilidade enviada, o seletor não alcança um cartão que já existe
  (seção 3); a quarta rodada viu o início ser recusado e o cartão mostrar o
  bloqueio sem botão.
- **Quando o seletor sai de privado, o cartão guarda o texto do bloqueio de
  privado** (já sem o botão) até a resposta do plano chegar. Com a resposta do
  plano atrasada 12 s, o texto ficou esses 12 s; com o servidor respondendo na
  hora, o cartão mudou no mesmo segundo.
- **Os 10 s do toque único não aparecem no cartão:** durante a consulta do plano
  ele mantém o texto do fim e o mesmo botão.
- **O fim `mediaClosed` não chama `live/end`.** A transmissão fica aberta no
  servidor até ele cortá-la.
- **O `live/end` não nomeia a transmissão.** Ele encerra a transmissão em
  andamento da conta: um `live/end` que o ReEmu parou de esperar pode chegar
  depois de uma abertura mais nova da mesma conta e encerrá-la.
- **Um cancelamento durante o POST do WHIP pode deixar um recurso no servidor
  de mídia**, na partida e na troca: sem a resposta não há como saber onde ele
  está.
- **Quando o recurso novo tem o mesmo endereço do recurso em uso, só a troca
  aceita é protegida.** Uma troca que falha depois do POST aceito, ou que é
  abandonada, apaga o recurso novo, que é o mesmo da transmissão no ar.
- **Fechar o app tem teto de 2 s para a transmissão inteira.** O `live/end` tem
  1 s, e o DELETE do recurso é esperado dentro do que sobrar; passado o teto, o
  app segue fechando com um aviso no log.
- **Dois pontos do laço do condutor não têm teto:** a volta de uma partida
  cancelada (com aviso no log aos 3 s) e a parada local da mídia.
- **Um pânico dentro do laço do condutor encerra o serviço sem aviso.**
- **A resposta do `start` muda a vista (endereço da página, limites) sem
  evento;** a interface a recebe no evento seguinte.
- **Depois de um fim por falha, "Tentar de novo" só volta a `Ready`.**
  Transmitir pede um segundo toque. Depois de um fim voluntário (o botão, o
  prazo da bandeja) basta um.
- **Entrar no ar não é anunciado a leitores de tela.** A linha de fase fica
  vazia no ar, e o "AO VIVO" está fora dela.
- **Os 600 ms sem efeito contam do toque,** não do aparecimento do botão novo:
  quando o comando demora quase isso, um segundo toque logo depois cai no
  botão contrário.
- **O som e o aviso de fim só saem quando a transmissão deixa `live` ou
  `reconnecting`.** Uma partida que falha em `starting` ou `awaitingVideo` não
  toca nada; o cartão mostra o motivo.
- **Cada leitura dos fatos com um jogo aberto procura o FFmpeg** e roda
  `-version` em cada candidato; só a conferência dos codecs fica guardada.
- **Nada da resposta do `start` muda os parâmetros do codificador:** valem
  sempre os do ReEmu.
- **O prazo de 15 s da primeira conexão existe em dois lugares:** a constante
  `FIRST_CONNECTION` em `machine.rs` e um número solto em `dev.rs`. Os 10 s do
  cliente WHIP e os 2 s do fechamento do app também não têm constante.
- **Os testes de `alvanista/mod.rs` leem `REEMU_ALVANISTA_BASE`:** com a
  variável no ambiente, eles falham.
- **Instalar uma atualização** (`update_install` em `updates.rs`) encerra a
  transmissão pelo caminho do descarregamento do jogo, mas não chama
  `gamelog::on_game_unloaded`.

### O que a ponta a ponta local verificou

Rodou em 2026-12-10, no aplicativo de verdade: build de depuração com a
interface embutida, uma instância de teste com pasta de dados e serviço de
chaveiro próprios, máquina Windows, um jogo de NES (e um de PS1 na medida de
custo), um Alvanista de teste local e o servidor de teste local. Com ela rodaram
pela primeira vez as peças de verdade atrás do condutor (o FFmpeg, a sessão de
jogo, o cliente do Alvanista pelo estado do app), os comandos chamados pela
interface, o evento, o dono do trabalho de fundo e o fechamento com uma
transmissão no ar:

- começar, ficar no ar e encerrar pelo botão, com um leitor de navegador
  recebendo 1280x720 a 30 quadros por segundo sem perder quadro e o cartão
  contando o espectador;
- o corte por tempo, com o tom de aviso 30 s antes do fim, o motivo no cartão e
  nenhum `live/end` depois do corte;
- sair do jogo, sair do app, fechar a janela (com e sem "manter em segundo
  plano") e sair pela bandeja com a transmissão no ar: o `live/end` chega ao
  servidor em todos, e ao sair do app nenhum FFmpeg sobra;
- a renovação da credencial, a que o servidor não estende, o fim visto pela
  consulta do `current`, e a reconexão depois de o servidor encerrar, com a
  resposta dentro e depois da janela;
- quatro recusas do servidor (cartão privado, limite do dia, servidor cheio,
  transmissões pausadas), com o texto de cada uma e um pedido cada;
- o check-in automático desligado, sem pedido ao servidor, e a conta conectada
  com o painel aberto, que faz o cartão aparecer sozinho;
- o custo no jogo, no ar e fora, com 0 quadros perdidos (os números estão em
  `docs/historico.md`, na entrada de 2026-12-10);
- os logs de todas as sessões, sem credencial, endereço ou porta de publicação,
  detalhe de ICE ou de SDP.

Uma segunda rodada, curta, no commit das correções feitas depois da revisão, com
o mesmo arranjo:

- gravar a preferência de check-in automático com o painel aberto: o cartão foi
  ao bloqueio sem pedido ao servidor e voltou a "Transmitir" com uma consulta
  ao plano, sem reabrir o painel;
- o foco: do botão tocado para o que entra no lugar dele ("Transmitir" para
  "Encerrar", "Encerrar" para "Tentar de novo" (antes do toque único, que hoje
  mostra "Transmitir" depois de "Encerrar"), "Tentar de novo" para
  "Transmitir"), sem cair fora do cartão, e um segundo toque 200 ms depois do
  primeiro não fez nada;
- a linha de fase: uma região só em todas as fases, vazia e sem altura no ar;
- o fim que sobrevive à releitura dos fatos: fechar e reabrir o painel depois
  de encerrar manteve o motivo, e o plano só foi consultado no toque;
- o DELETE do recurso ao sair do app com a transmissão no ar: saiu e foi
  respondido antes de o processo terminar, em 0,4 s. A resposta foi 404, que o
  cliente aceita, porque o Alvanista de teste local derruba o caminho ao
  receber o `live/end`.

Uma terceira rodada, também em 2026-12-10, rodou as decisões do cartão no
aplicativo de verdade, como instância de teste isolada (pasta de dados e serviço
de chaveiro próprios), contra um Alvanista de teste local que aplica a
visibilidade da sincronização e encerra uma transmissão cujo cartão vira
privado, e contra o servidor de teste local. Nada falou com o Alvanista de
produção. Ela rodou no commit anterior às correções feitas depois da revisão do
pull request (a quarta rodada, abaixo, rodou com essas correções):

- a primeira partida: no ar 2,3 s depois do toque;
- um toque depois de "Encerrar": o cartão mostrou "Você encerrou a transmissão"
  e "Transmitir", e um toque pôs a transmissão no ar de novo em 2,6 s, uma
  transmissão nova no mesmo cartão;
- o seletor de visibilidade em privado com a transmissão no ar: a sincronização
  saiu no mesmo segundo da troca e o Alvanista de teste local a aplicou
  (`friends` para `private`); ele encerrou a transmissão com `host` 0,8 s depois
  da sincronização, e o aplicativo mostrou o fim cerca de 1 s depois da troca,
  com "Você encerrou a transmissão" e "Transmitir";
- um toque com o seletor em privado: o bloqueio de visibilidade e nenhum pedido ao
  servidor; "Ir à visibilidade" pôs o foco no seletor; trocá-lo para `friends`
  mandou a sincronização na hora (`private` para `friends`, aplicada) e o cartão
  voltou a "Transmitir";
- a bandeja, voltando antes do prazo: a notificação foi pedida no mesmo segundo em
  que a janela sumiu, e o registro de notificações do Windows a deu como entregue
  nesse segundo (com a identidade do PowerShell, como um build de depuração);
  69 s na bandeja, no ar o tempo todo a 56 kbps (quadros repetidos e silêncio,
  jogo pausado), com o caminho de mídia pronto no servidor de teste local; um
  clique no ícone da bandeja trouxe a janela de volta, ainda no ar; uma segunda
  ida à bandeja deu uma segunda notificação.

Uma quarta rodada, ainda em 2026-12-10, repetiu o arranjo da terceira (build de
depuração com a interface embutida, instância de teste isolada com pasta de
dados e serviço de chaveiro próprios, um Alvanista de teste local e o servidor
de teste local; nada falou com o Alvanista de produção), agora no código com as
correções feitas depois da revisão do pull request (o que veio depois dele na
branch é um comentário de código e documentação):

- a bandeja até o prazo: no ar 2,7 s depois do toque; minimizar escondeu a
  janela e a notificação "você continua no ar" foi pedida no mesmo segundo; 5 min
  2 s depois a janela voltou da bandeja e foi minimizada de novo, fora do roteiro
  do teste (a máquina estava em uso), e a segunda ida à bandeja teve a própria
  notificação (o registro do Windows a deu como entregue nesse segundo) e o
  próprio prazo: cada ida à bandeja tem a sua notificação e o seu prazo, visto no
  aplicativo. O prazo venceu 600 s depois da última ida à bandeja (na resolução
  de um segundo do log): o `live/end` saiu e foi respondido com 204, o publicador
  terminou, o processo do FFmpeg sumiu e o caminho de mídia sumiu do servidor de
  teste local. A notificação de "encerrada" foi entregue 51 ms depois da resposta
  do `live/end` (o registro do Windows contra o registro de pedidos do Alvanista
  de teste local, no mesmo relógio da máquina). Com a janela ainda escondida, o
  cartão já dizia "A transmissão foi encerrada porque o ReEmu ficou em segundo
  plano" com o botão "Transmitir". A transmissão ficou no ar o tempo todo na
  bandeja, cerca de 15 min no ar ao todo, a 56 kbps (quadros repetidos e
  silêncio, jogo pausado);
- restaurar depois do prazo: o clique no ícone da bandeja trouxe a janela de
  volta com o mesmo cartão; um toque em "Transmitir" pôs uma transmissão nova no
  ar em 2,3 s, e "Encerrar" deu "Você encerrou a transmissão" e "Transmitir";
- os 10 s do toque único: com a resposta do plano atrasada 12 s no Alvanista de
  teste local, o toque não iniciou nada: 12 s depois o cartão estava pronto de
  novo ("Transmitir") e nenhum `live/start` foi enviado;
- o seletor contra um servidor que não aplica a visibilidade enviada: com o
  seletor em `friends` e o cartão da sessão privado no Alvanista de teste local
  (ajustado para ignorar a visibilidade da sincronização), o toque leu o plano,
  mandou a sincronização (ignorada pelo servidor) e o `live/start` foi recusado
  com 409 `visibility_private`; o cartão mostrou "Seu check-in está privado, e
  transmissão privada não existe" sem botão, e nada começou. Não há caminho
  adiante para essa sessão: é o caso da ordem de lançamento. Na mesma sessão,
  com o Alvanista de teste local aplicando a visibilidade de novo, o seletor em
  privado bloqueou o cartão com o botão "Ir à visibilidade", o seletor em
  `friends` mandou a sincronização (`private` para `friends`, aplicada) e o
  cartão voltou a "Transmitir", e um toque pôs a transmissão no ar em 2,3 s;
- o botão só com o seletor em privado, portanto, foi visto nas duas situações:
  presente quando o próprio seletor está em privado, ausente quando o bloqueio
  vem da recusa do servidor com o seletor em outro valor.

### O que não foi verificado

- **Nada foi exercitado contra o Alvanista de produção:** as rotas, os códigos de
  recusa e os motivos de fim estão aqui como o código os lê.
- **O que o servidor de produção faz** numa troca de publicador, quando a
  credencial vence, e como ele corta um publicador (fechando a sessão de mídia
  ou em silêncio); a página de assistir depois de uma troca.
- **Os cortes do servidor de produção:** o servidor corta uma transmissão
  pendente sem vídeo em cerca de 60 s (janela de 60 s, conferida a cada 5 s,
  lida do código do servidor), o que não foi exercitado contra produção. Que o
  próximo "Transmitir" assume a pendente foi visto só contra o Alvanista de
  teste local, e não se viu o que acontece quando ele a assume com pouco dessa
  janela sobrando.
- **O que o `current` de produção devolve** depois de uma reconexão que abriu
  outra transmissão.
- **A mesma conta transmitindo de duas máquinas.**
- **Uma queda de rede de verdade:** a ponta a ponta congelou o servidor de
  teste local, e o Alvanista de teste local continuou respondendo. O
  `Disconnected` vem da biblioteca WebRTC.
- **O relógio local adiantado.**
- **Instalar uma atualização com a transmissão no ar,** e se o reinício depois
  dela passa pelo caminho de saída do app.
- **Se o FFmpeg filho sobrevive ao processo** quando o teto do fechamento vence
  antes da parada local: na ponta a ponta o app saiu em 0,5 s, longe do teto.
- **O caminho de vídeo por canvas** na medida de custo no jogo.
- **A troca do serviço do chaveiro num build de lançamento:** a leitura da
  variável está atrás de `debug_assertions`, e os testes rodam em depuração.
- **O fechamento do app com um DELETE que demora a responder:** na ponta a
  ponta a resposta veio no mesmo segundo.
- **Duas das correções feitas depois da revisão** (o relógio com horas e o nome
  do serviço real em outra caixa) só têm testes automáticos; não rodaram no
  app. A linha de fase não foi ouvida num leitor de tela, e o foco não foi
  exercitado com um controle de verdade.
- **Linux e macOS fora da CI,** e uma máquina com uma placa de vídeo só.

Das decisões do cartão (a terceira e a quarta rodadas acima):

- **A notificação na tela:** ela foi confirmada pelo registro de notificações do
  Windows, não a olho. Faltam a notificação num build instalado, com o nome do
  próprio aplicativo; o que um clique nela faz; e o comportamento com a
  assistência de foco ou com um jogo em tela cheia.
- **Duas das correções feitas depois da revisão do pull request só têm testes
  automáticos e não rodaram no aplicativo:** o seletor de visibilidade como a
  última parada local, e a preferência guardada na memória só depois de gravada.
- **A bandeja e a notificação no Linux e no macOS.** No Linux a função nunca
  rodou, e a primeira compilação da dependência nova (`tauri-plugin-notification`,
  que traz as famílias do cliente D-Bus da biblioteca de notificações) é a CI do
  pull request.
- **O foco movido ao seletor** com um leitor de tela ou um controle.
- **Qualquer coisa contra o Alvanista de produção,** que continua valendo para
  tudo acima.

---

## 9. Jogar junto pela live (Planos 4 e 5 no ReEmu)

- **Porta `reemu://` e instancia unica por pasta de dados (`apps/desktop/src-tauri/src/deep_link.rs`):**
  a trava `instance.lock` vive dentro de `data_dir` (`REEMU_DATA_DIR`), nunca global na
  maquina (D347). Um segundo processo na mesma pasta encaminha a acao validada por TCP
  autenticado em `127.0.0.1` (`instance.addr`) e sai antes de abrir janela. Apenas
  `reemu://live/<uuid>/seat?mode=coop|takeover` passa pelo parser, e nenhuma chamada de
  rede acontece antes da confirmacao da pessoa em `LiveSeatDeepLinkDialog.tsx`.
- **Host (`apps/desktop/src-tauri/src/live_seats/`, `LiveSeatsHostSection.tsx`):**
  ao entrar na fase `Live`, o ReEmu publica `supported` (exige jogo com arquivo `.srm`/SRAM
  ou suporte a save state) e `ports` (`1..=4`). Eventos `live_seat_request`,
  `live_seat_update`, `live_seat_open`, `live_seat_signal` e `live_seat_closed` chegam
  pelo stream SSE (`realtime.rs`, habilitado tambem com `SCOPE_LIVE`). Antes de responder
  `POST /api/partner/v1/live/seats/:seat_id/ready`, o host grava uma copia atomica de
  SRAM e save state em `save-backups/live-seats/<rom_id>/` (mantendo as 3 mais recentes
  por ROM). O `PadReader` de `SeatHost` alimenta `emu_session::live_seat_pad()` e
  `live_seat_analog()` a ~60 Hz; em `takeover` (porta 0), `set_local_port0_muted(true)`
  silencia o controle local do host ate `Retomar o controle` ou o encerramento do assento.
  `played_seconds` so avanca enquanto a sessao nao esta pausada e e reportado a cada 15 s
  em `/played` e no `/close`.
- **Convidado no ReEmu (`LiveSeatGuestScreen.tsx`, rota `/live-seat/:liveId`):**
  entra na sala por `/api/partner/v1/live/watch/:id/join`, negocia o SDP recvonly do WHEP
  pelo proxy Rust (`live_seat_guest_whep_start` / `live_seat_guest_whep_stop`, mantendo
  intacta a CSP `'self' ipc: http://ipc.localhost` do WebView2 e o token WHEP fora do JS)
  e envia o controle/teclado local da porta 0 a ~60 Hz por `PendingGuest` / `SeatGuest`
  sobre relay TURN.

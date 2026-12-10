# 30 — Transmissão para TV (Google Chromecast / Google TV e Apple TV) + Gamepad Híbrido

Documento de arquitetura, decisões técnicas, protocolos de rede e plano em fases
para transmitir a biblioteca e a jogatina do ReEmu do PC para a TV pela rede
local (LAN), com suporte a **Google Chromecast / Google TV**, **Apple TV** (via
host compatível com Moonlight / GameStream) e **gamepad Bluetooth ou Wi-Fi** em
modo híbrido (conectado no PC, na própria TV ou em dispositivo remoto na rede).

> **Estado:** Fases 1 e 4 concluídas (`crates/remote-play`, descoberta mDNS,
> Cast v2, servidor LAN com `/tv` + `/receiver` + `/gamepad`, WebRTC H.264 60 fps
> com fallback automático fMP4 MSE / MJPEG, cliente LG webOS `.ipk` com
> auto-descoberta LAN, multi-jogador remoto de portas 1 a 4 com reserva opcional
> do Jogador 1 para o PC, QR Codes vetoriais com auto-pareamento `?pin=` e
> integração com `BackgroundRuntime`). Validação em hardware Apple TV físico
> (Fase 2) e publicação HTTPS do Custom Web Receiver Google Cast (Fase 3) seguem
> abertas.
>
> **Nota de escopo GPU/core:** Esta feature consome apenas o readback/captura já
> existente (`FrameProcessor::capture_surface_frame` / `poll_frame`) e o tap de
> áudio PCM (`audio-desktop::tap`), sem alterar o pipeline Vulkan/OpenGL ou
> contratos dos cores libretro.

---

## 1. Visão Geral e Arquitetura Hexagonal

```
┌────────────────────────────────────────────────────────────────────────────┐
│                      ReEmu Desktop (PC na LAN)                             │
│                                                                            │
│  ┌──────────────┐   frames RGBA    ┌───────────────────────────────────┐   │
│  │ Video Pump / │ ───────────────▶ │      crates/remote-play           │   │
│  │ FrameProcessor│                 │                                   │   │
│  └──────────────┘                  │  • MediaHub (vídeo + PCM áudio)   │   │
│  ┌──────────────┐   samples PCM    │  • LanServer (HTTP + WS + WebRTC) │   │
│  │ audio-desktop│ ───────────────▶ │    - /tv (UI 10-foot Google TV)   │   │
│  │   ::tap      │                  │    - /receiver (Cast Receiver)    │   │
│  └──────────────┘                  │    - /gamepad (Controle Wi-Fi)    │   │
│                                    │    - /api/v1/* (biblioteca/sessão)│   │
│  ┌──────────────┐   RetroPad/Nav   │  • CastV2Client (TLS :8009)       │   │
│  │  emu-session │ ◀─────────────── │  • MoonlightHost (:47989/:47984   │   │
│  │ (REMOTE_PAD) │                  │                   + RTSP :48010)  │   │
│  └──────────────┘                  │  • MdnsService (_googlecast,      │   │
│  ┌──────────────┐   WorkloadGuard  │      _nvstream, _reemu)           │   │
│  │ BackgroundRT │ ◀──────────────▶ │                                   │   │
│  └──────────────┘                  └───────────────────────────────────┘   │
└────────────────────────────────────────────────────────────────────────────┘
           │                                │                         │
           ▼                                ▼                         ▼
  ┌─────────────────┐            ┌────────────────────┐     ┌──────────────────┐
  │ Google Cast /   │            │ Apple TV (tvOS)    │     │ Celular / Tablet │
  │ Google TV       │            │ app Moonlight      │     │ / Browser na LAN │
  │                 │            │                    │     │                  │
  │ • Cast v2 :8009 │            │ • mDNS _nvstream   │     │ • /gamepad       │
  │ • /receiver     │            │ • Pareamento PIN   │     │ • Bluetooth no   │
  │ • /tv (browser) │            │ • Lista biblioteca │     │   celular ou     │
  │ • BT na TV/PC   │            │ • BT na Apple TV   │     │   touch Wi-Fi    │
  └─────────────────┘            └────────────────────┘     └──────────────────┘
```

### Princípios
1. **Arquitetura hexagonal**: `crates/remote-play` não depende de Tauri nem de
   `db`. O shell desktop (`apps/desktop/src-tauri/src/remote_play.rs`) implementa
   as portas:
   - `RemoteLibraryProvider`: lê plataformas, ROMs, capas e estado da sessão
     atual do SQLite/AppState.
   - `RemoteSessionController`: inicia (`load_game`), encerra (`unload_game`),
     pausa/retoma e executa quick save/load.
   - `RemoteInputSink`: injeta estado de gamepad remoto (`REMOTE_PAD`,
     `REMOTE_ANALOG`), pulsos de navegação (`NavPulse`) e pedido de menu
     diretamente no `emu-session`.
2. **Custo zero quando desligado**:
   - Captura de vídeo e tap de áudio são protegidos por `AtomicBool` em fast-path
     (`Relaxed`), igual ao `gamelog`.
   - Com o host desligado, nenhuma porta de rede é aberta e nenhuma thread de
     mDNS ou broadcast roda.
3. **Compatibilidade com o modo segundo plano na bandeja (`background.rs`)**:
   - Enquanto o host está apenas aguardando conexões na bandeja, adquire apenas
     `ResourceCaps::NETWORK_IO` (GPU, vídeo e controles locais continuam
     estacionados a 0% de CPU).
   - Quando uma sessão de TV/transmissão entra em jogo ativo, o lease sobe para
     `NETWORK_IO | VIDEO_SURFACE | AUDIO_OUTPUT | CONTROLLER_INPUT` para que o
     PC continue servindo vídeo, áudio e controles (inclusive Bluetooth no PC)
     com a janela minimizada na bandeja.

---

## 2. Suporte a Google Chromecast e Google TV

### 2.1 Descoberta na rede (mDNS / DNS-SD)
- Consulta multicast UDP `224.0.0.251:5353` pelo serviço `_googlecast._tcp.local.`.
- Extrai `PTR` → `SRV` (host/porta) + `TXT` (`id`, `fn` nome amigável, `md` modelo)
  + `A` (IPv4 na LAN).
- Também anuncia `_reemu._tcp.local.` para descoberta automática por clientes
  futuros de Android TV / Google TV.

### 2.2 Protocolo Google Cast v2 (TLS porta `8009`)
- Enquadramento binário oficial do Cast v2: prefixo `u32` big-endian com tamanho
  + mensagem Protobuf `extensions.api.cast_channel.CastMessage` (codificador e
  decodificador em Rust puro no módulo `cast_proto.rs`, sem dependência de
  `protoc`).
- Conexão TLS sobre `tokio-rustls` na porta `8009` do dispositivo descoberto
  (dispositivos Chromecast usam certificado de dispositivo auto-assinado na LAN;
  a verificação customizada fica estritamente escopada ao socket Cast v2).
- Namespaces suportados:
  - `urn:x-cast:com.google.cast.tp.connection` (`CONNECT`, `CLOSE`)
  - `urn:x-cast:com.google.cast.tp.heartbeat` (`PING`, `PONG`)
  - `urn:x-cast:com.google.cast.receiver` (`GET_STATUS`, `LAUNCH`, `STOP`, `SET_VOLUME`)
  - `urn:x-cast:com.reemu.cast` (canal próprio que entrega ao Custom Web Receiver
    a URL LAN do host, token de sessão e estado do jogo)
  - `urn:x-cast:com.google.cast.media` (`LOAD` no Default Media Receiver
    `CC1AD845` quando o usuário não configurou um Custom Receiver App ID)
- **Nota sobre Custom Web Receiver**: para exibir a biblioteca interativa e
  streaming de baixa latência dentro de um Chromecast clássico, o Google Cast
  exige registrar um *Application ID* na Google Cast Developer Console apontando
  para a URL HTTPS do receiver (ou usar o modo Google TV via `/tv` direto na LAN
  sem necessidade de conta de desenvolvedor Google). O ReEmu permite configurar
  o `cast_app_id` em Configurações › TV e Transmissão e também fornece o
  receiver pronto em `/receiver`.

### 2.3 Cliente Web 10-Foot para Google TV / Android TV (`/tv`)
- Interface otimizada para TV (tema escuro, alto contraste, foco visível para
  D-pad/controle, grade de jogos com capas, busca por plataforma).
- Autenticação por PIN de 4 dígitos exibido no ReEmu Desktop (ou zero-tap via QR
  Code com `?pin=XXXX`).
- O PIN da rede local é descartado após um pareamento ou cinco tentativas
  inválidas. Gere outro no ReEmu Desktop para continuar.
- Ao abrir um jogo:
  - Dispara `POST /api/v1/session/launch` no PC;
  - Negocia vídeo H.264 por hardware a 60 fps via **WebRTC** (`POST /api/v1/webrtc/offer`)
    + áudio PCM estéreo de baixa latência em `/ws/media?codec=audio`, com
    fallback automático em cascata para **fMP4 H.264 MSE** (`/ws/media?codec=h264`)
    e **MJPEG** (`/ws/media`);
  - Lê até 4 controles Bluetooth pareados diretamente no Google TV / Smart TV via
    **Web Gamepad API** (`navigator.getGamepads()`) e envia os estados em pacote
    binário compacto pelo WebSocket (`/ws/input`).

---

## 3. Suporte à Apple TV (Host Compatível com Moonlight / GameStream)

Por que Moonlight/GameStream em vez de AirPlay ou app tvOS proprietário?
- **AirPlay vídeo (HLS)** impõe latência de 1,5 s a 6 s (injogável em ação/plataforma)
  e **AirPlay Screen Mirroring** usa criptografia FairPlay proprietária da Apple.
- O aplicativo oficial **Moonlight** já existe gratuitamente na App Store da
  Apple TV (tvOS), suporta **controles Bluetooth nativos da Apple TV** (Xbox,
  DualSense, Switch Pro, MFi via `GCController`), decodificação de vídeo por
  hardware (VideoToolbox H.264/HEVC) e latência de rede local < 25 ms.

### 3.1 Descoberta automática na Apple TV
- O `MdnsService` anuncia `_nvstream._tcp.local.` na porta HTTP `47989`, fazendo
  o PC com ReEmu aparecer automaticamente na tela inicial do Moonlight na Apple TV.

### 3.2 Protocolo de Pareamento, Catálogo e Sessão (`moonlight.rs`)
- **HTTP (`47989`) e HTTPS (`47984`)**:
  - Certificado TLS auto-assinado persistido em `<dados>/remote_play/` (gerado
    uma única vez com `rcgen`).
  - `GET /serverinfo`: XML compatível com Moonlight (UUID único do host, nome,
    versão, estado de pareamento, jogo ativo, portas e capacidades de codec).
  - `GET /pair`: máquina de estados completa de 5 fases do Moonlight:
    1. `phrase=getservercert` (gera/valida PIN de 4 dígitos, devolve certificado
       do servidor em hex);
    2. `clientchallenge` (decifra desafio AES-128-ECB derivado de `SHA256(salt + pin)`,
       devolve `challengeresponse`);
    3. `serverchallengeresp` (valida hash do cliente e devolve `pairingsecret`);
    4. `clientpairingsecret` (valida segredo do cliente e persiste o cliente
       pareado);
    5. `phrase=pairchallenge` sobre HTTPS (confirma pareamento).
  - `GET /applist`: lista o item principal **"ReEmu — Biblioteca"** (`id=1`) e
    todos os jogos da biblioteca local com IDs determinísticos, permitindo abrir
    direto um jogo pela grade da Apple TV ou abrir a biblioteca completa.
  - `GET /appasset?appid=...`: serve a capa do jogo em PNG/JPEG diretamente para
    a interface da Apple TV.
  - `GET /launch`, `GET /resume`, `GET /cancel`: controla o lançamento/encerramento
    do jogo no `EmuSession` e responde o `sessionUrl0=rtsp://<lan_ip>:48010`.
- **RTSP (`48010`) + Transporte de Mídia/Input**:
  - Handshake `OPTIONS`, `DESCRIBE`, `SETUP`, `ANNOUNCE`, `PLAY` implementado em
    `rtsp.rs` para negociar portas de vídeo (`47998`), áudio (`48000`) e
    controle (`47999`).
  - Encoder H.264/HEVC em baixa latência via FFmpeg (`h264_nvenc` / `h264_amf` /
    `h264_qsv` / `h264_vaapi` / `libx264 -tune zerolatency`) quando presente no
    sistema ou `<dados>/tools/ffmpeg`.

> **Limitação conhecida da Fase 1 (documentada transparentemente):** o protocolo
> de transporte binário proprietário do Moonlight pós-RTSP (ENet customizado para
> controle/input + pacotes RTP proprietários com FEC Reed-Solomon e criptografia
> AES-GCM de áudio/vídeo) exige validação direta com uma Apple TV real rodando
> Moonlight tvOS. A Fase 1 entrega toda a descoberta mDNS, pareamento PIN,
> `/serverinfo`, `/applist`, `/appasset`, `/launch`/`/cancel`, handshake RTSP e
> pipeline de captura/encoder; a validação e calibração fina do transporte
> RTP+FEC+ENet com hardware Apple TV entra na Fase 2.

---

## 4. Gamepad Híbrido (Bluetooth no PC, Bluetooth na TV ou Wi-Fi)

### 4.1 Mesclagem sem conflito no `emu-session`
Em `crates/emu-session/src/session.rs`:
- `PARENT_PAD` / `PARENT_ANALOG`: controles físicos conectados ao PC (USB /
  Bluetooth / dongle Wi-Fi via SDL3 ou gilrs).
- `KEYBOARD_PAD` / `KEYBOARD_ANALOG`: teclado local.
- **`REMOTE_PAD` / `REMOTE_ANALOG` (novo)**: controles vindos da rede local
  (Bluetooth pareado na TV/Google TV/Apple TV ou controle Wi-Fi via `/gamepad`).
- No `snapshot_input()`:
  - `joypad_mask = PARENT_PAD | KEYBOARD_PAD | REMOTE_PAD`
  - Analógicos: eixo ativo (fora da zona morta) vence o eixo em repouso; gatilhos
    usam o maior valor entre local e remoto.
  - Suporte a **multi-jogador remoto (Jogadores 1 a 4)**: cada controle remoto
    conectado (sub-slots Bluetooth da TV ou aparelhos no `/gamepad`) recebe
    automaticamente a menor porta livre (`0..3`, ou `1..3` quando **Reservar
    Jogador 1 para controles no PC** está ativo), pode ser reatribuído ao vivo em
    Configurações › TV e Transmissão (`remote_play_set_gamepad_port`), e múltiplos
    controles na mesma porta são mesclados por OR de botões e maior magnitude de
    analógico sem sobrescrever entradas ativas.
- Suporte a `push_remote_nav(NavPulse)` e `request_remote_menu()` para que o
  controle remoto também navegue nos menus e abra o menu de pausa.

### 4.2 Controle Wi-Fi Companion (`/gamepad`)
- Qualquer celular, tablet ou notebook na mesma rede Wi-Fi abre
  `http://<ip-do-pc>:47990/gamepad`.
- Aceita:
  1. **Gamepad Bluetooth pareado no celular/tablet** (lido automaticamente via
     Web Gamepad API e encaminhado em tempo real via WebSocket para o PC);
  2. **Gamepad virtual multi-touch** (D-pad, A/B/X/Y, L/R, L2/R2, Start/Select,
     Menu) para controlar a biblioteca na TV ou jogar sem controle físico extra.

---

## 5. Aplicativo LG webOS TV (`apps/webos`)

Aplicativo Web nativo empacotável como `.ipk` (`com.reemu.tv`) para TVs LG
webOS 4.x até 25.x, consumindo a mesma API LAN de `crates/remote-play`:

- `apps/webos/app/appinfo.json`: manifesto oficial (`resolution: 1920x1080`,
  `disableBackHistoryAPI: true`, `handlesRelaunch: true`, `supportGamepad: true`)
  e ícones exatos `icon.png` (80×80) e `largeIcon.png` (130×130);
- `apps/webos/app/app.js` + `i18n.js` (`pt-BR`, `en`, `es`): múltiplos PCs
  salvos, **auto-descoberta de PCs na rede local** (`discoverLanHosts` via sonda
  de sub-rede WebRTC + varredura paralela `/api/v1/ping`), pareamento por PIN
  (`kind: webos_tv`), visual estilo console do ReEmu Desktop com capas em
  miniatura cacheadas e hero/logo, streaming **WebRTC H.264 HW 60 fps** (< 40 ms)
  com fallback automático fMP4 MSE / JPEG, bloqueio de descanso de tela LG Luna,
  navegação espacial 5-way para Magic Remote + controle LG (`keyCode 461` Voltar
  e teclas coloridas Vermelho/Verde/Amarelo/Azul) e Web Gamepad API a 125 Hz;
- `apps/webos/scripts/build-ipk.mjs`: valida o manifesto/ícones e empacota o
  `.ipk` padrão (`ar` + `control.tar.gz` + `data.tar.gz`) sem exigir o SDK da LG
  (também compatível com `ares-package` / `ares-install` e webOS Dev Manager).

---

## 6. Plano por Fases e Critérios de Aceite

| Fase | Escopo | Status |
|---|---|---|
| **Fase 1** | Arquitetura (`30-streaming-cast-appletv.md`), crate `crates/remote-play` (mDNS, Cast v2, servidor LAN + `/tv` + `/receiver` + `/gamepad`, Moonlight pair/applist/launch/RTSP, pipeline vídeo/áudio), `REMOTE_PAD`/`REMOTE_ANALOG` no `emu-session`, integração `BackgroundRuntime` + Tauri, tela Configurações › TV e Transmissão + i18n (`pt-BR`, `en`, `es`) + testes unitários | `done` |
| **Fase 2** | Validação em hardware real Apple TV (Moonlight tvOS): transporte completo RTP H.264/HEVC com FEC Reed-Solomon, áudio Opus AES-CBC e canal de input ENet UDP porta 47999 com latência < 30 ms | `todo` |
| **Fase 3** | Validação em hardware real Chromecast / Google TV: publicação HTTPS do Custom Web Receiver com App ID oficial (transporte WebRTC H.264 60 fps + fallback fMP4 MSE / MJPEG já entregue em `/tv` e `apps/webos`) | `todo` |
| **Fase 4** | Multi-jogador remoto (mapeamento dinâmico de portas 1 a 4 entre controles PC + TV + Wi-Fi, reserva opcional do Jogador 1 para o PC) e QR Code vetorial nativo com auto-pareamento `?pin=` na tela de configurações | `done` |

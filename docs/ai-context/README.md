# Docs de Contexto para IA

Cada arquivo aqui cobre uma etapa do projeto e foi escrito pra ser colado
(ou referenciado) no início de uma sessão com assistente de IA (Claude Code
ou outro) ao trabalhar especificamente naquela parte — sem precisar
reexplicar o projeto inteiro toda vez.

**Sempre inclua `00-visao-geral.md` junto do documento da etapa atual.**
Os demais são independentes entre si — não precisa incluir todos de uma vez.

**Confira `../../TASKS.md` (raiz do repo) antes de começar** — ele diz qual
etapa está `todo`/`in-progress`/`done`, evitando retrabalho ou pular
pré-requisito entre sessões.

**`REFERENCES.md`** — links da documentação oficial externa (libretro, Tauri,
wgpu, Fluent, Wayland/EGL). Regra do projeto: consultar a fonte oficial antes
de escrever binding FFI / usar API de terceiro / depurar plataforma — não
trabalhar de memória (ver `00-visao-geral.md`).

## Ordem recomendada

| Doc | Etapa | Depende de |
|---|---|---|
| `00-visao-geral.md` | Contexto geral (sempre incluir) | — |
| `01-domain-db.md` | Implementar repositórios SQLite | domain, db (já scaffolded) |
| `02-core-loader-desktop.md` | Carregamento de core, caminho GL | 01 |
| `03-tauri-desktop-shell.md` | App Tauri, surface nativa de vídeo | 02 |
| `04-shader-chain-decoracao.md` | Filtros de imagem, Mega Bezel, bezels | 03 |
| `05-input-hotkeys.md` | Reconhecimento de controle, hotkeys, binding | 03 |
| `06-audio.md` | Saída de áudio, Dynamic Rate Control | 03 |
| `07-frontend-react.md` | UI Fluent, overlay, foco, toast, Zustand | 03 |
| `08-save-states.md` | Save state e save RAM | 02 |
| `09-metadata-scraping.md` | Scraping de biblioteca | 01 |
| `10-core-catalog.md` | Listagem/download de cores | 01 |
| `11-android-port.md` | Port pra Android | tudo acima, no desktop |
| `12-vulkan-hw-render-fase2.md` | HW render Vulkan por-core (backlog) | 02 |
| `13-multi-plataforma.md` | Windows/macOS | 02–10 |
| `14-emuladores-nativos-rust.md` | Emuladores nativos em Rust substituindo cores libretro (**bloqueado**) | compatibilidade total com libretro |
| `15-ports-nativos-recomp-decomp.md` | Ports nativos (recomp/decomp) abertos pela biblioteca: pesquisa, licenças e arquitetura do launcher (**backlog**) | 01, 10 (catálogo) |
| `16-retroachievements.md` | Conquistas do RetroAchievements (rcheevos/`rc_client`): o que a documentação exige, onde encaixa no ReEmu e o plano em 8 fases (**planejado**) | 01, 06/07, save states |
| `17-cheats-rewind.md` | Cheats (código pelo `retro_cheat_set`, banco `.cht` do libretro, cheats de memória) e rewind (estados com delta no processo do core): pesquisa e plano em 6 fases (**planejado**) | 01, 06/07, save states, 16 (memória e hardcore) |
| `18-experiencia-console-tv.md` | Menus confortáveis para TV e controle, com o layout do Xbox para Windows: comparação, medidas e plano em 9 etapas (**planejado**) | 05, 07 |
| `19-plano-unificado.md` | Avaliação do projeto, robustez e frontend juntos: 9 fases, etapas locais até aprovar, riscos, portão de desempenho e mudanças que exigem aviso (**planejado**) | 18 |
| `23-direct3d11-ppsspp.md` | Direct3D 11 no Windows para o PPSSPP (**backlog**) | 02, 12, 19 |
| `24-direct3d-por-core.md` | Roteiro Direct3D 11 e 12 por core no Windows (**backlog**) | 19, 23 |
| `25-dolphin-libretro.md` | Integração do Dolphin libretro para GameCube e Wii (**backlog**) | 02, 05, 10, 12, 24 |
| `26-compatibilidade-libretro.md` | Compatibilidade total com libretro: etapas, tarefas e [inventário por core](inventario-libretro.md) (**backlog**) | 02, 10, 19, 24, 25 |
| `27-papeis-de-parede-animados.md` | Qualidade, fluidez e custo dos fundos animados (**backlog**) | 03, 07, 19 |
| [`28-recursos-extras-libretro.md`](28-recursos-extras-libretro.md) | Multiplayer, cabo Link, serviços de rede, conquistas, troca de disco, latência e periféricos (**backlog**) | 02, 05, 08, 16, 17, 26 |
| [`29-shaders-nativos.md`](29-shaders-nativos.md) | Qualidade, escala, cor e custo dos shaders nativos (**backlog**) | 04, 19 |
| [`30-streaming-cast-appletv.md`](30-streaming-cast-appletv.md) | Transmissão para TV (Google Chromecast / Google TV e Apple TV via Moonlight) e gamepad híbrido Bluetooth/Wi-Fi (**em andamento**) | 03, 05, 06, 07 |
| [`31-presets-de-shader.md`](31-presets-de-shader.md) | Presets de shader salvos pelo usuário por referência e sincronizados (**concluído**) | 04, 07 |
| [`32-perfil-contatos-alvanista.md`](32-perfil-contatos-alvanista.md) | Perfil dos contatos em Minha rede, com dados do Alvanista (**concluído**) | 07 e API de parceiros do Alvanista |
| [`33-netplay-rollback.md`](33-netplay-rollback.md) | Netplay por rollback entre dois ReEmus com sinalização pela conta Alvanista (**concluído**) | 02, 05, 07, 08, 16, 17 |
| [`33-transmissao-ao-vivo-alvanista.md`](33-transmissao-ao-vivo-alvanista.md) | Transmissão ao vivo da jogatina pelo Alvanista: torneira de quadros, FFmpeg, WHIP, a máquina de estados da sessão e o cartão no Meu Log (**implementado; ponta a ponta local feita, produção pendente**) | 03, 06, 07 |
| [`34-partidas-marcadas.md`](34-partidas-marcadas.md) | Partidas marcadas entre dois ReEmus pela conta Alvanista: aba em Minha rede, convite, lembretes, lançamento endereçado (**implementado; servidor em produção desde o Alvanista 2.243.0**) | 07, 33 |
| [`37-apps-de-tv-android-e-webos.md`](37-apps-de-tv-android-e-webos.md) | Apps para TV: Android TV / Google TV (opções e tradeoff, responsividade, distribuição) e publicação do cliente webOS na loja da LG (**só planejado**) | 11, 18, 30 |

Docs 04 a 10 podem ser feitos em paralelo/qualquer ordem entre si, desde
que 01-03 já estejam prontos.

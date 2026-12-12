# Decisões

Registro curto do que foi decidido e não deve ser reaberto sem motivo novo. O porquê
detalhado está em `historico.md`, na mesma data.

| Data | Decisão | Motivo |
|---|---|---|
| 2026-10-30 | Layout do app Xbox para Windows, menus no modelo das configurações do console | Conforto com controle sem copiar o dashboard |
| 2026-10-30 | Card não cresce nem empurra os vizinhos; sem Home do console nem guia global | Pedido do dono do projeto |
| 2026-10-30 | Uma escala só, base 1280×720, sem perfis TV e PC | Os 30 px da Microsoft quebraram as proporções no teste |
| 2026-10-31 | Margem lateral de 47 lógicos, sem coluna centralizada | Pedido no teste: o espaço das capturas ficou grande |
| 2026-10-31 | Configurações sem coluna de categorias; troca de seção pelo hub | Testada e removida a pedido |
| 2026-10-31 | Fontes do dashboard: título em DIN (Bahnschrift), corpo e botões em regular | Comparação com as capturas; identificação pela aparência |
| 2026-10-31 | Barra superior transparente ao rolar | Pedido do dono do projeto |
| 2026-10-31 | Página do jogo edita só o jogo; ajuste por core em Configurações › Cores | Configuração geral não pertence à página do jogo |
| 2026-10-31 | Opções do core listadas só depois da primeira execução, com aviso | Mantém o carregamento de cores como está |
| 2026-10-31 | Navegador de arquivos do app só com controle; mouse usa a janela do sistema | A janela do sistema não funciona com controle |
| 2026-10-31 | Extração de `core_catalog`, `core_updates` e `scraping` adiada | Sem mudança prevista neles, só traria risco |
| 2026-10-31 | Diagnóstico gerado só sob pedido, em arquivo local, sem envio | Sem dados pessoais nem segredos saindo do aparelho |
| 2026-12-09 | Um único `NetplaySink` no pai com fan-out ao modo dev (`netplay-dev-log`) | `EmuSession::set_netplay_sink` substitui o ouvinte; um sink único mantém o modo dev funcionando sem competir com o módulo de produção |
| 2026-12-09 | RetroAchievements re-armado em softcore antes de `netplay_prepare` e restaurado em hardcore ao fim | O filho recusa `InitAchievements` durante a partida conectada e o rollback invalida regras de Hardcore (D207) |
| 2026-12-09 | Credencial TURN emitida por sessão na criação e entregue também no quadro `netplay_invite` | O filho aloca o relay dentro de `netplay_prepare`, então host e convidado precisam da credencial antes de publicar ou aceitar candidatos |
| 2026-12-09 | Candidatos trafegam no texto nativo do filho (`d6:...`, `d4:...`, `relay:...`) e impressão digital em 64 hex | Evita reparse intermediário no pai ou no servidor e preserva o formato exato esperado por `netplay_peer` |
| 2026-12-09 | Trocar lados (`netplay_swap_sides`) adiado na v1 do pai (`swapSidesSupported: false`) | O filho recebe `local_port` apenas em `netplay_start`; inverter portas em partida exige mensagem coordenada nova nos dois lados |
| 2026-12-09 | Configurações de jogo online (`input_delay`, `relay_only`, `show_hud`) em `SystemPrefs` (`app-settings.json`) | Leitura síncrona no processo pai antes do preparo do filho, no mesmo molde das preferências de rewind |
| 2026-12-10 | Oferta temporária de ROM (`rom_offer`, até 64 MiB) desligada por padrão, ativável direto no lobby e aceita no diálogo com limpeza automática | Facilita jogar com a mesma revisão de cartucho sem exigir a mesma biblioteca local; trafega só pelo canal QUIC/TURN entre os pares, não grava `.srm` nem entra em `RomsRepo` e mantém conquistas softcore e check-in compartilhado (D199, D207) |
| 2026-12-12 | Remoção definitiva da transferência temporária de ROM (`rom_offer`) entre jogadores no Netplay e `PROTOCOL_VERSION = 2` | Segurança jurídica para o Alvanista e o ReEmu: cada jogador usa obrigatoriamente a própria ROM local (`hasContent` exigido no cliente e no servidor, sem `RequestRom`/`Control::Rom` nem pasta efêmera), mantendo intacto o restante do Netplay |

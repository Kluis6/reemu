# 26 — Compatibilidade total com libretro

**Estado** — Backlog desde 2026-11-18.

**Meta** — Integrar todos os cores libretro, incluindo variantes, engines,
aplicativos, utilitários e cores que iniciam sem ROM. A compatibilidade é
aferida por **core, versão, sistema operacional, arquitetura e
renderizador**. A execução começa por Windows e Linux x64, os alvos
desktop atuais do ReEmu. A matriz se amplia com os outros alvos do app.
Entradas que dependem de build, plataforma ou correção upstream
continuam na fila.

## Ponto de partida

O [inventário por core](inventario-libretro.md) cruza o catálogo do ReEmu,
os metadados oficiais e os índices do buildbot. No recorte de 2026-12-03 são
**263 IDs publicados para Windows ou Linux x64**, com **194 no catálogo** e
**69 faltando** (contagem atualizada em 2026-12-10). Há mais **94 IDs
oficiais** sem pacote nesses dois índices. Cada ID faltante tem uma
tarefa inicial e a situação do pacote. A disponibilidade de um binário
e a compatibilidade comprovada no ReEmu são verificações distintas.

Na biblioteca, pastas `cps1`, `cps2`, `cps3`, `neogeo`, `pgm` e `midway` identificam
prateleiras próprias, inclusive para ROMs já cadastradas nesses caminhos.
A escolha automática pode sugerir o core dedicado instalado e compatível
com a extensão. O sistema interno continua `arcade`, usado por metadados
e BIOS. Os conjuntos em pastas genéricas ficam em Arcade. Cartuchos `.neo`
com assinatura NeoSD aparecem na prateleira Neo Geo MVS / AES com o Geolith.
O Neo Geo CD mantém seu sistema separado, com Geolith como alternativa ao NeoCD.

Pastas `naomi2`, `naomi 2`, `Sega Naomi 2` e `Sega - Naomi 2` geram a seção
NAOMI 2. A seção NAOMI recebe os demais conjuntos da família. As duas usam
Flycast e o sistema interno `naomi`. Para GD-ROM no formato MAME, abra o
ZIP do jogo e mantenha o CHD na subpasta do conjunto. [Documentação do Flycast](https://docs.libretro.com/library/flycast/)

Famicom Disk System, Satellaview, Sufami Turbo, WonderSwan Color e variantes
de MSX ganham seções pela extensão da mídia ou pela pasta identificada,
mantendo o sistema de origem para cores e BIOS. Doom importa WADs soltos
em `Doom/` ou `PrBoom/`, excluindo `prboom.wad` da lista. TIC-80 importa
`.tic`. Para mídias compartilhadas, use pastas `Commodore 128` ou
`Enterprise 128`. C128 aceita mídias soltas e ZIPs reconhecidos. Validação
de execução do Enterprise continua pendente, conforme o inventário.
[Catálogo atual](../../crates/core-catalog/src/catalog.rs) ·
[Core Info oficial](https://github.com/libretro/libretro-core-info) ·
[Buildbot Windows x64](https://buildbot.libretro.com/nightly/windows/x86_64/latest/) ·
[Buildbot Linux x64](https://buildbot.libretro.com/nightly/linux/x86_64/latest/)

Atualizar o inventário com as revisões dos índices e dos metadados.
Incluir ports mantidos fora do buildbot quando houver uma fonte
identificável. Manter entradas arquivadas, variantes e apelidos
confirmados para que remoções ou renomeações não aumentem a cobertura
por engano.

## Ordem de integração

Prioridade definida em 2026-12-07. Os números de etapa do histórico ficam
como referência. O inventário contínuo e as verificações de metadados
acompanham a fila de integração.

1. **Plataformas clássicas e mídia (etapas 2 e 3).**
   - VICE, feito em 2026-12-03: `vice_xvic`, `vice_xplus4`, `vice_xpet`,
     `vice_xcbm2` e `vice_xcbm5x0` entraram no catálogo com fumaça de PRG e ZIP.
   - Computadores japoneses, feito em 2026-12-03: `np2kai`, `nekop2`,
     `quasi88`, `x1` e `geartowns` entraram no catálogo com fumaça de disco
     D88 e ZIP; o loader extrai o disco de ZIP e 7z para os quatro primeiros.
   - Outros computadores, feito em 2026-12-05: `minivmac`, `theodore`,
     `virtualxt`, `x16emu`, `galaksija` e `m2000` entraram no catálogo com
     fumaça de mídia sintética; o loader extrai o disco de ZIP no Mini vMac e
     no VirtualXT. Bloqueado: `oberon`, que exige o callback de teclado do
     libretro e só se usa com teclado e mouse.
   - Consoles, feito em 2026-12-06: `freechaf`, `emuscv`, `pd777`,
     `hyperscanemu`, `playdiaemu` e `flashem` entraram no catálogo. A fumaça
     usa cartucho, `.cart`, código BIN777 e disco XA sintéticos; HyperScanEmu
     e FlashEm só recusam sem firmware, porque o boot depende de firmware e
     disco reais. O loader extrai o ZIP no FreeChaF, no PD777 (com o
     `.ptn777` ao lado do `.bin777`) e no FlashEm. O PD777 só entrega áudio
     por `SET_AUDIO_CALLBACK`, que o ReEmu passou a oferecer.
   - Portáteis e dispositivos, feito em 2026-12-06: `retro8`, `numero`,
     `mu`, `pokket`, `tamalibretro`, `dingooemu`, `piece`, `spmp8000emu`,
     `native32emu`, `squirreljme` e `mojozork` entraram no catálogo. A
     fumaça roda cartucho PICO-8, programa do Tamagotchi e história
     Z-machine sintéticos, e o launcher do Palm OS com a ROM do usuário; os
     demais recusam conteúdo inválido ou sem firmware, porque o boot depende
     de jogos ou firmware reais. O loader passou a pôr um `\0` depois do
     conteúdo em memória (o Retro8 lê o cartucho como string C), recusa o
     Numero sem ROM da TI-83 e ROM do Tamagotchi maior que 12 KiB.
     `wqxemu` e `mcsoftserve` só abrem sem conteúdo e entram no último grupo.
   - Longman 4980, feito em 2026-12-10: `gam4980` usa a pasta da plataforma
     para distinguir `.gam` do BBKEmu. Passaram GAM, ZIP e 7z com firmware
     sintético no Windows x64.
   - `nicaiemu` fica fora (2026-12-12): é o nome antigo do CoolbarEmu, já
     integrado; o pacote do buildbot está parado desde 2026-10-16 e sem `.sig`.
     Com isso o grupo fecha.
   - Alternativa só para Linux: `fsuae`. Bloqueado: `pcem`, que ignora o
     conteúdo em `retro_load_game`.
2. **Cores com rota gráfica (etapas 3 e 4).** Validar o contexto e a
   primeira saída pelo core-host. Cada mudança em core ou GPU exige aviso
   prévio. `supermodel` entrou em 2026-12-12: o ReEmu já aceitava o
   OpenGL 4.1 core que ele pede, sem mudar a estrutura de GPU; falta um
   jogo de verdade. `openlara` entrou no mesmo dia, com a recusa de
   arquivo que não é fase no loader, e `boom3` também, com a conferência
   do `default.cfg`. `3dengine` (demonstração técnica) entrou sem mudar a
   GPU, e `nuance` também, com a BIOS do emulador na tabela de BIOS.
   `eduke32` entrou com a conferência do `GAME.CON` e da paleta no loader,
   e `uzdoom` com a do IWAD. `vircon32` entrou com a conferência do
   cartucho e sem Rewind. `doukutsu_rs` entrou abrindo o `Doukutsu.exe`
   (plataforma `cavestory`), com a conferência da pasta `data`, e
   `thepowdertoy` abrindo um save `.cps` (plataforma `powdertoy`), por
   software. `omicron` (só Linux x64) entrou sem execução, por decisão do
   dono do projeto, como o primeiro core só de Linux do catálogo. O grupo
   segue com `vitaquake3`.
3. **3DS e Dreamcast (etapa 5).** `azahar` entrou em OpenGL, com as duas
   telas empilhadas por padrão e o toque pelo analógico direito. `citra`
   entrou do mesmo jeito, depois de o contexto OpenGL core subir até a
   versão mais alta do driver, e `citra2018` depois de a leitura do quadro
   ignorar o scissor deixado pelo core. `panda3ds` entrou em OpenGL core
   4.1, sem toque até o ReEmu repassar mouse e pointer. `parallel_dc`
   entrou como alternativa ao Flycast, em OpenGL por padrão e em Vulkan,
   Direct3D 11 e 12 pela opção do app. GameCube e Wii já
   estão no catálogo via Dolphin, com as validações restantes no
   [plano do Dolphin](25-dolphin-libretro.md).
4. **Pilotos de outros consoles (etapa 6).** `play` entrou como
   alternativa de PS2, com pasta pessoal própria nos saves porque ignora os
   diretórios do libretro. `pcee2` entrou como terceira opção de PS2, em
   Vulkan por padrão e com BIOS obrigatória. `cemu` entrou para Wii U, em
   Vulkan por padrão e com as chaves de disco como arquivo de sistema
   opcional. `rpcs3` entrou para PS3, em Vulkan por padrão e com o firmware
   como arquivo de sistema obrigatório. `vita3k` entrou para PS Vita, em
   Vulkan por padrão e com os três pacotes do firmware como arquivos de
   sistema. `xemu` entrou para Xbox, em Vulkan por padrão e com o boot ROM
   e a BIOS flash como arquivos de sistema. `xenia_edge` entrou para Xbox
   360, em Vulkan por padrão e sem BIOS, ainda sem teste com imagem (não
   havia jogo).
5. **Engines, aplicativos e utilitários (etapa 4).** Em backlog para outro
   momento (decisão do dono do projeto, 2026-12-14), depois de concluídos
   os pilotos de outros consoles.
   - Sem conteúdo: `2048`, `mrboom`, `nxengine`, `cannonball`, `dinothawr`,
     `gong`, `xrick`, `anarch`, `craft`, e os dispositivos `wqxemu`
     (Wenquxing, firmware em `system/WQXEmu/<modelo>/`) e `mcsoftserve`
     (C713).
   - Com dados do jogo: `tyrquake`, `vitaquake2` e as variantes `rogue`,
     `xatrix` e `zaero`, `ecwolf`, `easyrpg`, `reminiscence`, `jumpnbump`,
     `superbroswar`, `bennugd`.
   - Plataformas de fantasia: `lutro`, `chailove`, `lowresnx`, `wasm4`, `uw8`,
     `vemulator`.
   - Música e utilitários: `gme`, `pocketcdg`, `radio`, `romcleaner`,
     `remotejoy`, `video_processor`.

Os pacotes com metadados a confirmar passam pelo probe antes de receber uma
posição na fila. O [inventário](inventario-libretro.md) registra os casos
específicos.

## Etapas de implementação

| Etapa | Tarefas pendentes | Resultado esperado |
| --- | --- | --- |
| **1. Inventário contínuo** | Feito em 2026-12-03: `python scripts/gen_core_catalog.py relatorio --info <clone do Core Info>` registra fonte, alvo, versão, categoria, sistema e recursos; `gerar` fica separado. Falta rodar o relatório a cada recorte e, depois, na CI. | Relatório de diferenças que inclui variantes, cores de um único alvo e lançamentos novos. |
| **2. Alternativas para plataformas conhecidas** | bsnes-jg, Mesen-S, Mesen 2 e DoubleCherryGB entraram no catálogo e passaram testes de cartucho no Windows. FB Alpha 2012 CPS-1, CPS-2, CPS-3 e Neo Geo abriram conjuntos de Arcade em ZIP. Geolith abriu cartuchos Neo Geo e o CD do 240p Test Suite em CUE e CHD. Conferir os recursos pendentes no inventário. A rodada em Linux está em [backlog](../../TASKS.md#testes-em-linux-x64). | Novas opções entram pelo fluxo normal, com regressões testadas nos cores padrão. |
| **3. Plataformas clássicas e mídia** | Hatari, Hatari 2014, hatariB e PX68k passaram o boot de disquete no Windows. O DirkSimple abriu vídeos LaserDisc com dados auxiliares, o HypseusHW abriu mídia pelo framefile Daphne e o openMSX abriu cartuchos com C-BIOS. Integrar os demais sistemas e formatos do inventário. | Importação confiável, saves persistentes e diagnóstico de arquivos de sistema ausentes. |
| **Rota gráfica (etapas 3 e 4)** | Confirmar a API gráfica de cada binário e validar o primeiro quadro, o ciclo da sessão e o encerramento. | Renderizadores validados por plataforma e versão. |
| **5. 3DS e Dreamcast** | Usar Azahar para estabelecer formatos, layout e toque do 3DS. Validar Citra, Citra 2018 e Panda3DS individualmente. Citra Canary depende de pacote para o alvo. Testar ParaLLEl DC no fluxo de Dreamcast. | 3DS compartilha uma base com validação por core. Dreamcast ganha uma alternativa com renderizadores e persistência conferidos. |
| **6. Pilotos de outros consoles** | Fazer pilotos independentes para as alternativas de PS2, Wii U, PS3, PS Vita, Xbox e Xbox 360. Conferir formatos, armazenamento emulado, GPU e controles. Liberar D3D12 do Xenia Edge após validar a base gráfica. | Importação, jogo e persistência aferidos por core e alvo. [Roteiro Direct3D](24-direct3d-por-core.md) |
| **4. Engines, aplicativos e utilitários** | Após os pilotos, usar a capacidade de iniciar sem conteúdo quando anunciada. Criar o fluxo de seleção de pasta ou arquivo para engines e mídias. Descobrir as dependências de dados e os diretórios graváveis por core. | Cada categoria tem forma de abrir, operar e encerrar pelo ReEmu. |
| **7. Revalidação e alvos restantes** | Auditar os IDs já catalogados. Ampliar o smoke test para mais tipos de conteúdo e tratar as entradas sem pacote x64. Verificar outros alvos conforme o suporte do app e documentar impedimentos. | Matriz completa para o recorte, com próxima tarefa e evidência por combinação. |

O smoke test atual executa o probe dos cores e roda conteúdo em um
subconjunto de sistemas. Ampliar esse caminho reaproveitando o core-host,
as fixtures e os testes existentes. [Workflow](../../.github/workflows/catalog-smoke.yml) ·
[Fixtures](../../crates/core-catalog/src/smoke_roms.rs) ·
[Gerador do catálogo](../../scripts/gen_core_catalog.py)

## Tarefas específicas dos primeiros projetos

| Core | Trabalho próprio |
| --- | --- |
| **Dolphin** | Instalar `Sys`, validar GameCube em OpenGL com RetroPad e memória persistente, depois Wii com Classic Controller e Wiimote emulado. Fazer Vulkan e D3D11 em rodadas próprias. [Plano do Dolphin](25-dolphin-libretro.md) |
| **Azahar** | Validar OpenGL, os layouts de duas telas, o toque e a persistência. [Azahar](https://docs.libretro.com/library/azahar/) |
| **Citra, Citra 2018, Citra Canary e Panda3DS** | Reusar a integração 3DS e testar as opções, formatos, touch e saves de cada binário. Conferir a disponibilidade da variante Canary e o contexto gráfico específico do Panda3DS. [Citra](https://docs.libretro.com/library/citra/) · [Panda3DS](https://docs.libretro.com/library/panda3ds/) |
| **Cemu** | Importar WUA/RPX, validar GamePad e toque, persistir `mlc01` e comparar Vulkan e OpenGL. Exibir a limitação de save state prevista no port documentado. [Cemu](https://docs.libretro.com/library/cemu/) |
| **RPCS3** | Importar firmware, detectar disco e pasta PS3, avaliar a instalação de PKG e validar Vulkan, saves e encerramento após a criação de cache. [RPCS3](https://docs.libretro.com/library/rpcs3/) |
| **Vita3K** | Validar firmware e assets da versão, instalação por VPK, abertura pela biblioteca após instalar, Vulkan e saves. Avaliar OpenGL separadamente. [Vita3K](https://docs.libretro.com/library/vita3k/) |
| **xemu** | Validar XISO, arquivos de boot e disco QCOW2. Conferir controles, save no disco emulado e encerramento em OpenGL e Vulkan. [xemu](https://docs.libretro.com/library/xemu/) |
| **DirectXbox** | Confirmar um build e validar a inicialização experimental com Cromwell. Jogos comerciais dependem de evolução upstream. [DirectXbox](https://github.com/libretro/libretro-directxbox) |
| **Xenia Edge** | Identificar ISO/XEX, validar Vulkan, saves em `content/` e listas multidisco. D3D12 no Windows segue o projeto gráfico. [Xenia Edge](https://docs.libretro.com/library/xenia_edge/) |
| **Hatari, Hatari 2014 e hatariB** | Cada variante tem teste próprio de TOS, disquete, teclado/joystick e troca de disco quando anunciada. Compartilhar o perfil Atari ST. [Hatari](https://docs.libretro.com/library/hatari/) · [hatariB](https://docs.libretro.com/library/hatarib/) |
| **PX68k** | Sharp X68000 integrado com BIOS e boot de XDF, DIM, ZIP e M3U verificados no Windows. Validar HDF, gravação em disquetes e troca de disco pelo menu do ReEmu. Execução em Linux está em [backlog](../../TASKS.md#testes-em-linux-x64). [Evidência e formatos](inventario-libretro.md#sharp-x68000-no-windows) |
| **DirkSimple** | LaserDisc integrado com `.ogv` e `.dirksimple`, dados auxiliares automáticos e relógio por quadro. Validar vídeos completos dos jogos e executar a rodada Linux do backlog. [Evidência e formatos](inventario-libretro.md#laserdisc-com-dirksimple-no-windows) |
| **HypseusHW** | Framefile MPEG, ROM ZIP, vídeo e áudio integrados no Windows. Passaram OpenGL e CPU Fallback. Validar jogos completos, Vulkan, Singe e a rodada Linux. [Evidência e formatos](inventario-libretro.md#laserdisc-com-hypseushw-no-windows) |
| **Daphne** | Aguardando pacote x64. A compilação Windows com MinGW está bloqueada no backend de threads SDL. Depois de obter um binário, validar framefile, ROM e mídia. [Projeto oficial](https://github.com/libretro/daphne) |
| **openMSX** | Cartucho MSX2 avulso e em ZIP com C-BIOS passou no Windows. Validar boot de disquetes e fitas em máquinas reais, teclado físico e troca de disco. Execução em Linux está em [backlog](../../TASKS.md#testes-em-linux-x64). [Evidência e formatos](inventario-libretro.md#openmsx-no-windows) |
| **JAXE** | Plataforma CHIP-8 integrada com `.ch8`, `.sc8`, `.xo8` e `.hc8`. A fumaça de Windows usa uma ROM própria e a rodada Linux está em [backlog](../../TASKS.md#testes-em-linux-x64). [Documentação do JAXE](https://docs.libretro.com/library/jaxe/) |
| **Ardens** | Plataforma Arduboy integrada com `.arduboy` e `.hex` em pastas identificadas. No Windows, passaram leitura de flash FX empacotado, persistência da EEPROM e save state. Validar gravação no flash FX. A rodada Linux está em [backlog](../../TASKS.md#testes-em-linux-x64). [Documentação do Ardens](https://docs.libretro.com/library/ardens/) |
| **Arduous** | Alternativa para `.hex` na plataforma Arduboy. A validação no Windows cobriu vídeo, áudio, controle, save state e EEPROM separada do Ardens. A rodada Linux está em [backlog](../../TASKS.md#testes-em-linux-x64). [Código oficial](https://github.com/libretro/arduous) |
| **Uzem** | Plataforma Uzebox com cartuchos `.uze` avulsos ou compactados em ZIP e 7z. No Windows, passaram instalação, abertura dos três formatos e restauração de save state e EEPROM. O cartão SD emulado usa `system/uzem`. A rodada Linux está no [backlog](../../TASKS.md#testes-em-linux-x64). [Documentação oficial](https://docs.libretro.com/library/uzem/) |
| **VaporSpec** | Plataforma virtual com arquivos `.vaporbin` avulsos ou compactados em ZIP e 7z. No Windows, passaram instalação, abertura dos três formatos, botão B do RetroPad e restauração de save states. A versão testada produz vídeo de 256 × 192 e envia amostras silenciosas. A rodada Linux está no [backlog](../../TASKS.md#testes-em-linux-x64). [Documentação oficial](https://docs.libretro.com/library/vaporspec/) |
| **GameTank** | Cartuchos `.gtr` avulsos ou compactados em ZIP e 7z. No Windows, passaram vídeo, áudio, RetroPad, restauração de save states, persistência de flash `.xor` nos três formatos e de SRAM `.srm` em cartucho `SAVE`. A rodada Linux está no [backlog](../../TASKS.md#testes-em-linux-x64). [Documentação oficial](https://docs.libretro.com/library/gametank/) |
| **SameDuck** | Mega Duck / Cougar Boy com `.duck` e `.bin` avulsos ou compactados em ZIP e 7z. O scan de `.bin` usa o nome da pasta para identificar o console. No Windows, passaram instalação, vídeo, áudio, botão B do RetroPad e restauração de save states. A rodada Linux está no [backlog](../../TASKS.md#testes-em-linux-x64). [Documentação oficial](https://docs.libretro.com/library/sameduck/) |
| **GW** | Simuladores Handheld Electronic em `.mgw` avulso, ZIP e 7z. No Windows, passaram instalação, inicialização com a geometria do simulador, mapa de controles via Start e restauração da SRAM de 777 bytes. A rodada Linux está no [backlog](../../TASKS.md#testes-em-linux-x64). [Documentação oficial](https://docs.libretro.com/library/gw/) |
| **EightyOne** | Sinclair ZX81 integrado com identificação de `.p` pelo cabeçalho e seleção de core para `.tzx` pelo sistema do jogo. Confirmar T81 e teclado físico. Execução em Linux está em [backlog](../../TASKS.md#testes-em-linux-x64). [Documentação do EightyOne](https://docs.libretro.com/library/eightyone/) |
| **AmiArcadia** | Emerson Arcadia 2001 e Interton VC 4000 com `.bin` em pastas identificadas. O Elektor TV Games Computer usa `.tvc`. A fumaça usa programas próprios e a rodada Linux está em [backlog](../../TASKS.md#testes-em-linux-x64). [Documentação do AmiArcadia](https://docs.libretro.com/library/amiarcadia/) |

## Como concluir cada tarefa

1. **Disponibilidade.** Registrar origem, versão, licença, alvo e
   instalação. Para pacote ausente, verificar o alvo upstream ou um build
   reproduzível e registrar a evidência do impedimento.
2. **Integração.** Conferir documentação e código oficiais da revisão.
   Usar o que o core anuncia em `retro_get_system_info`, nos callbacks
   de ambiente e na negociação gráfica. Tratar formatos, caminho
   integral, VFS, arquivos auxiliares e opções conforme o contrato
   de cada core. [ABI libretro](https://github.com/libretro/RetroArch/blob/master/libretro-common/include/libretro.h)
3. **Validação.** Fazer probe, abrir pelo fluxo normal do app e testar
   saída, entrada, persistência quando disponível, encerramento e segunda
   abertura. Conferir tratamento de conteúdo inválido ou dependências
   ausentes quando aplicável. Usar fixture redistribuível quando houver.
4. **Publicação.** Marcar o que foi validado por alvo e versão. Apresentar
   ao usuário as capacidades do binário. A cobertura de boot e a de
   recursos são registradas separadamente.
5. **Regressão.** Acrescentar a combinação à fumaça ou à matriz local de
   GPU e revalidar quando a DLL mudar. Medir as rotas existentes e novas
   antes de mudar padrões. [Roteiro de desempenho](../perf/README.md)

Consultar fontes oficiais antes de decisões técnicas, citar a revisão
consultada e registrar os pontos sem evidência. Mudanças estruturais em
core ou GPU seguem o aviso prévio do projeto. [Instruções do ReEmu](../../CLAUDE.md) ·
[Plano unificado](19-plano-unificado.md)

**Acompanhamento da meta** — Mostrar quantas combinações foram validadas
em relação às identificadas por plataforma, com recursos testados e
impedimentos. A meta de 100% é aferida na matriz revisada por alvo.
A cobertura de jogos é acompanhada dentro de cada core.

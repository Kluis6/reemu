# 36 — Steam Deck: compatibilidade e o selo oficial

Plano para o ReEmu funcionar bem no Steam Deck e, se o dono do projeto
decidir, buscar o selo oficial da Valve. Pesquisa feita em 2026-12-15 na
documentação oficial (fontes no fim).

## O que é o selo oficial

A Valve revisa cada produto e dá uma de quatro classificações
(partner.steamgames.com/doc/steamdeck/compat):

- **Verified:** "passes all compatibility checks. No configuration work is
  required for users to access all game functionality."
- **Playable:** funciona, mas pode pedir trabalho manual do usuário (escolher
  uma configuração de controle da comunidade, abrir o teclado na tela à mão,
  usar a tela de toque para navegar num launcher).
- **Unsupported:** não funciona por incompatibilidade com o Proton ou com o
  hardware.
- **Unknown:** ainda não revisado.

A classificação não bloqueia a venda; muda só como o produto aparece na
Steam.

### Quem pode ser revisado

- A revisão é pedida pela página do app no Steamworks ("Steam Hardware
  Compatibility Review", em Technical Tools), depois da revisão normal do
  build. A Valve diz que tenta terminar em uma semana e que o
  desenvolvedor vê o resultado uma semana antes de publicar. Novos builds e
  novas versões do Proton podem gerar nova revisão.
- **Só para jogos:** a página diz que o processo vale apenas para jogos
  (ficam de fora demos, DLC, ferramentas e trilhas sonoras, salvo casos
  excepcionais). *Esse trecho veio de um resumo da página, não do texto
  literal: não verificado palavra por palavra.*
- **Software que não é jogo na Steam:** "We are primarily accepting games for
  distribution on Steam. Non-game software may be accepted for distribution
  if it fits into one of the following categories" — animação e modelagem,
  produção de áudio e vídeo, design e ilustração, edição de foto, educação,
  finanças, *Player Tools* e ferramentas de SteamVR
  (partner.steamgames.com/doc/gettingstarted/onboarding). Emulador não está
  na lista, e a documentação não diz se um emulador seria aceito.
- **Custo:** taxa do Steam Direct de US$ 100 por app, não reembolsável,
  recuperável depois de US$ 1.000 de receita; 21 dias de espera entre pagar e
  lançar nos primeiros títulos (partner.steamgames.com/doc/gettingstarted/appfee).

**Conclusão:** o selo oficial depende de o ReEmu ser publicado na Steam e de
a Valve aceitar um emulador como produto revisável. Nenhuma das duas coisas
está garantida pela documentação. Fora da Steam não existe selo; o que dá
para fazer é cumprir os mesmos critérios e distribuir por Flatpak (a Valve
diz que apps fora da Steam funcionam e que o Flatpak instala sem modo
desenvolvedor; o que é instalado fora do Flatpak "may be wiped with the next
SteamOS update" — partner.steamgames.com/doc/steamdeck/faq).

## Critérios do Verified e onde o ReEmu está

Os quatro grupos de testes (steamdeck.com/en/verified e a página de
compatibilidade):

| Critério | O que a Valve pede | ReEmu hoje |
|---|---|---|
| Entrada | Controle completo na configuração padrão, sem mexer em opções; ícones de botão do dispositivo em uso; teclado na tela aberto sozinho quando precisa de texto (`ShowFloatingGamepadTextInput` / `ShowGamepadTextInput`, ou teclado próprio no idioma do jogador) | Modo Console navegável por controle; `OnScreenKeyboard.tsx` próprio. Falta conferir telas que ainda exigem mouse (diálogos de arquivo do sistema, OAuth no navegador) e os ícones A/B/X/Y do Deck |
| Tela | Resolução 1280×800 ou 1280×720 por padrão; texto legível a 30 cm: nenhum caractere abaixo de 9 px de altura em 1280×800, 12 px recomendado *(o valor de 9 px veio do resumo da página: não verificado palavra por palavra)* | Layout pensado para a base de 1280×720 (`lib/uiScale.ts`); precisa auditar 1280×800 (16:10) e os textos de 10–11 px (`Caption2`, selos) |
| Fluidez | Nenhum aviso de sistema ou hardware não suportado; launcher também navegável por controle | Sem launcher separado; conferir os avisos de "plataforma não testada" e os diálogos nativos |
| Sistema | Roda no Proton ou nativo no Linux; middleware sem suporte (alguns anti-cheat e codecs) dá Unsupported | Build Linux x64 (AppImage e `.deb`) ainda em validação ("Testes em Linux x64"); sem anti-cheat |
| Desempenho | Taxa jogável na configuração padrão (30 fps a 800p no Deck, segundo o resumo da página) | A emulação depende do core; a interface precisa de teste no hardware |

Recomendações (não obrigatórias) da página de recomendações e do FAQ: Vulkan
como API principal; salvar na nuvem automaticamente, sem sincronizar
resolução e opções gráficas; tudo que é de um jogador funcionando offline;
limite de fps para poupar bateria; salvar antes de suspender, porque o Wi-Fi
cai na suspensão.

## Etapas

0. **Decisão do dono do projeto (bloqueia as etapas 5 e 6):** publicar o
   ReEmu na Steam ou só distribuir por Flatpak e GitHub. Pesar: taxa de US$
   100, a lista de categorias aceitas sem emulador, a revisão de conteúdo
   da Valve, o risco jurídico de emulador numa loja e o que entra no pacote
   (o ReEmu não baixa BIOS, mas baixa núcleos). Sem Steam, o objetivo vira
   "pronto para Steam Deck", sem selo.
1. **Auditoria em 1280×800:** rodar o teste visual (`scripts/ui-render.py`)
   em 1280×800 e 1280×720 em todas as telas do Modo Console, nos temas claro
   e escuro. Medir o menor texto (meta: nada abaixo de 12 px; mínimo
   absoluto 9 px) e o que corta ou sobrepõe em 16:10.
2. **Entrada só por controle:** listar e eliminar o que ainda exige mouse ou
   teclado físico (diálogos de arquivo e pasta do sistema, login no
   navegador, campos sem o `OnScreenKeyboard`). Ícones de botão do Deck
   (A/B/X/Y, View, Menu, trackpads), e conferir como o Steam Input entrega o
   controle ao ReEmu no Game Mode (o ReEmu lê o controle direto, sem a API do
   Steam Input).
3. **Pacote Flatpak:** manifesto Flatpak, permissões (pastas de ROM, cartão
   SD, controles, áudio, rede) e publicação no Flathub ou num repositório
   próprio. Entrar no Game Mode como "atalho não Steam". Conferir a
   atualização automática dentro do Flatpak.
4. **Teste no hardware:** Steam Deck LCD e OLED, Game Mode e Desktop Mode;
   suspender e retomar com jogo aberto (salvar antes de suspender), bateria
   com limite de fps, cartão SD, cores mais pesados (PS2, GameCube) com o
   preset padrão, sem rede. Os cenários de Linux comuns continuam em "Testes
   em Linux x64".
5. **Publicação na Steam** (só se a etapa 0 decidir por isso): conta
   Steamworks, taxa, página da loja, depots Linux e Windows, revisão de
   build. Opcional: Steam Cloud para saves e o teclado do Steam
   (`ShowFloatingGamepadTextInput`).
6. **Pedido de revisão de compatibilidade:** pedir pelo Steamworks, ver o
   resultado prévio, corrigir o que der Playable e pedir nova revisão.
   Repetir a cada build grande.

## Fontes

- partner.steamgames.com/doc/steamdeck/compat — classificações, critérios e
  pedido de revisão (lida em parte literal e em parte por resumo).
- partner.steamgames.com/doc/steamdeck/recommendations — recomendações.
- partner.steamgames.com/doc/steamdeck/faq — Flatpak, suspensão, limite de fps.
- www.steamdeck.com/en/verified — resumo público dos critérios.
- partner.steamgames.com/doc/gettingstarted/onboarding — categorias de
  software aceitas.
- partner.steamgames.com/doc/gettingstarted/appfee — taxa do Steam Direct.

Não está nessas páginas: se um emulador pode ser publicado na Steam, se
software que não é jogo recebe classificação do Deck e qualquer regra sobre
contas externas (o login no Alvanista).

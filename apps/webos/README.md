# ReEmu TV para LG webOS (`.ipk`)

Aplicativo Web nativo para TVs LG com **webOS 4.x até webOS 25.x**. Conecta-se
ao **ReEmu Desktop** na sua rede local (`crates/remote-play`) para navegar na
biblioteca completa com capas, iniciar jogos no PC e jogar em tela cheia usando
**Magic Remote**, **gamepad Bluetooth/USB pareado na TV**, **gamepad no PC** ou
**controle Wi-Fi** (modo híbrido).

## Requisitos no PC
1. Abra o ReEmu Desktop e vá em **Configurações › TV e Transmissão**.
2. Ative **Ativar transmissão para TV** (porta LAN padrão `47990`).
3. Anote o **IP do PC** exibido e clique em **Gerar PIN de 4 dígitos**.

## Gerando o pacote `.ipk`

Sem precisar instalar o SDK da LG:

```bash
cd apps/webos
node scripts/build-ipk.mjs
```

Isso valida o `appinfo.json` e os ícones (`80x80` e `130x130`) e gera
`apps/webos/dist/com.reemu.tv_0.1.0_all.ipk`.

Se você tiver a CLI oficial da LG (`npm i -g @webos-tools/cli`), também pode
empacotar usando:

```bash
npm run pack:ares
```

## Instalando na TV LG webOS

### Opção A — webOS Dev Manager (mais fácil, interface gráfica)
1. Instale o app **Developer Mode** na LG Content Store da TV e faça login com
   sua conta LG Developer gratuita.
2. Ative **Dev Mode Status** e **Key Server** na TV.
3. No PC, abra o **webOS Dev Manager**, adicione sua TV e arraste o arquivo
   `apps/webos/dist/com.reemu.tv_0.1.0_all.ipk` para instalar.

### Opção B — CLI oficial da LG (`@webos-tools/cli`)
```bash
ares-setup-device            # cadastra a TV uma única vez
ares-novacom --device tv --getkey
npm run install:tv
npm run launch:tv
```

### Opção C — webOS Homebrew Channel
Envie `com.reemu.tv_0.1.0_all.ipk` pelo **webOS Dev Manager** (instalação
permanente sem precisar renovar o timer do Developer Mode).

## Controles na TV LG
- **Setas / Magic Remote / Gamepad**: navegar na biblioteca e abrir jogos.
- **Voltar (`461`) / Botão Guia no Gamepad**: abre o menu rápido durante o jogo
  (ou pede confirmação para sair na tela principal).
- **Teclas coloridas do controle LG** durante o jogo:
  - **Vermelho**: Salvar rápido (Quick Save)
  - **Verde**: Carregar rápido (Quick Load)
  - **Amarelo**: Ativar / silenciar áudio
  - **Azul**: Abrir menu rápido

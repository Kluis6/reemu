# 35 — Conteúdo da comunidade (papéis de parede e fundos animados)

**Estado**: Implementado no ReEmu Desktop em 2026-12-16 (Fases 2, 3 e 4:
`community_pack.rs`, integração em `appearance.rs` e `AnimatedBackground.tsx`,
`CommunityWallpapersDialog.tsx`, avisos no sino e testes unitários/`wiremock` e
Vitest). A Fase 1 (criação e primeiro release do repositório externo
`Kluis6/reemu-community`) e a Fase 5 (validação ao vivo contra o primeiro
release publicado) seguem abertas; enquanto `index.json` responder HTTP 404, o
app exibe um estado amigável de "Catálogo em preparação".

**Objetivo** — Criar um repositório ligado ao ReEmu onde a comunidade envia
papéis de parede (imagens) e fundos animados (vídeos). Quem usa o ReEmu
escolhe e baixa esses itens pelo próprio app, em Aparência › Papel de parede.

## Como é hoje

- **Fundos animados embutidos:** seis vídeos VP9 `.webm` (`"1".."6"`) com pôster
  `.jpg` continuam empacotados dentro do instalador
  (`packages/app-desktop/public/wallpapers/`), gerados por
  `scripts/wallpaper-video/render.py`. O backend guarda só o id escolhido
  (`<dados>/appearance/wallpaper.preset`).
- **Papel de parede próprio:** uma imagem do disco, copiada para
  `<dados>/appearance/wallpaper.<ext>` e servida por IPC (`read_wallpaper`).
- **Galeria da comunidade (`Kluis6/reemu-community`):** itens baixados sob
  demanda para `<dados>/appearance/community/<id>/` (`media.<ext>`,
  `preview.<ext>` e `installed.json`), com o item ativo registrado em
  `<dados>/appearance/wallpaper.community` e servido por IPC binário
  (`tauri::ipc::Response` -> `Blob` -> `blob:`, sem alterar a CSP).
- **Downloads de pacotes que já existem e servem de modelo:**
  - molduras do The Bezel Project (`apps/desktop/src-tauri/src/bezel_pack.rs`);
  - `slang-shaders` (`shader_pack.rs`);
  - versão pelo `ls-refs` do Git sem gastar a API
    (`crates/net/src/repo_version.rs`);
  - aviso de atualização no sino e no contador do card de Configurações.
- **Hash:** o `sha2` 0.11 já é dependência do `src-tauri`. Nenhuma biblioteca
  nova é necessária.

## Desenho proposto

### Repositório

- Um só no começo, `reemu-community`, com uma pasta por tipo: `wallpapers/`
  (imagens) e `animated/` (vídeos). Temas, proteção de tela e presets de
  shader podem entrar depois como pastas novas.
- Cada item numa pasta própria, com um `manifest.json`:
  - `id`, `version`, `type` (`image` | `video`);
  - `name` e `description` em `pt-BR`, `en` e `es`;
  - `author` (nome e link opcional) e `license`;
  - `file` e `preview`, cada um com tamanho, `sha256`, dimensões e, no vídeo,
    duração.
- O CI gera um `index.json` com todos os itens, que o app lê.
- **Arquivos grandes:** a mídia final sai como asset de uma Release, não fica no
  Git nem no Git LFS. Limites do GitHub (documentação oficial, consultada em
  2026-12-14):
  - **Releases:** cada arquivo abaixo de 2 GiB, até 1000 assets por release,
    sem limite de tamanho total nem de banda
    ([About releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases)).
  - **Git:** aviso acima de 50 MiB, bloqueio acima de 100 MiB, repositório
    idealmente abaixo de 1 GB
    ([About large files on GitHub](https://docs.github.com/en/repositories/working-with-files/managing-large-files/about-large-files-on-github)).
  - **Git LFS gratuito:** 10 GiB de banda e 10 GiB de armazenamento por mês;
    passou disso, o LFS fica desligado até o mês seguinte
    ([About billing for Git LFS](https://docs.github.com/en/billing/managing-billing-for-your-products/managing-billing-for-git-large-file-storage/about-billing-for-git-large-file-storage)).
    Por isso o LFS fica de fora.

### Contribuição e revisão

- **Envio por PR:** o contribuidor adiciona a pasta do item; a mídia pode vir
  no PR e o CI a publica na Release depois do merge. Como fica o PR com
  mídia de até 100 MiB ainda está por decidir (ver a Fase 1).
- **Validação automática no CI do repositório:**
  - formato: imagem WebP, AVIF ou PNG; vídeo WebM VP9 ou AV1 sem trilha de
    áudio, como os embutidos;
  - tipo real do arquivo (assinatura), não só a extensão;
  - limites de resolução, peso e duração;
  - pôster e miniatura presentes;
  - licença numa lista aceita;
  - `manifest.json` no esquema;
  - nomes nos três idiomas.
- **Revisão humana:** antes do merge, alguém confere direitos autorais e
  conteúdo. Há um `CODEOWNERS` e um modelo de PR com a declaração de autoria
  e de licença.
- **Remoção:** um modelo de issue para pedido de remoção. Remover um item tira
  a entrada do `index.json`; o app apaga a cópia local na próxima leitura do
  índice ou mantém até a pessoa trocar o fundo (decisão pendente).

### No app

- **Backend** (Rust, `src-tauri`, `community_pack.rs` + `appearance.rs`):
  - consulta `https://raw.githubusercontent.com/Kluis6/reemu-community/main/index.json`
    (com fallback para `https://github.com/Kluis6/reemu-community/releases/latest/download/index.json`
    e override `REEMU_COMMUNITY_INDEX_URL` apenas em `debug_assertions` / `test`);
  - verifica `HEAD` por `ls-refs` (`crates/net/src/repo_version.rs`) com janela
    de cache de 6 h (pausada enquanto há jogo carregado) e trata HTTP 404 como
    catálogo ainda não publicado (`repo_ready: false`);
  - valida `id` (`^[a-z0-9][a-z0-9_-]{0,63}$`), licença (`CC0-1.0` ou
    `CC-BY-4.0`), URLs HTTPS restritas ao GitHub (`github.com`,
    `raw.githubusercontent.com`, `objects.githubusercontent.com`), limites de
    peso (`15 MiB` para imagem PNG/WebP/AVIF, `40 MiB` para vídeo WebM com
    pôster obrigatório de até `2 MiB` em PNG/WebP/AVIF/JPEG), assinatura real
    por magic bytes e hash `SHA-256` antes da troca atômica de diretório em
    `<dados>/appearance/community/<id>/`;
  - serve mídia e miniatura por IPC binário (`read_community_wallpaper_media` e
    `read_community_wallpaper_preview`), sem alterar a CSP;
  - comandos expostos: `community_wallpapers_list`,
    `community_wallpaper_download`, `community_wallpaper_apply`,
    `community_wallpaper_remove`, `get_active_community_wallpaper`,
    `read_community_wallpaper_media`, `read_community_wallpaper_preview`,
    `community_wallpaper_updates` e `community_wallpaper_open_author`.
- **Frontend:** em Aparência › Plano de fundo (`SettingsAppearance.tsx`), botão
  "Galeria da comunidade" (com contador de atualizações) que abre
  `CommunityWallpapersDialog.tsx` no padrão do Modo Console
  (`useConsoleHubStyles`, superfícies opacas `var(--reemuSurface1..3)`, cartões
  `<button type="button">` com `interactiveCard`, botão explícito `Voltar` e
  `<SearchBox data-local-search="">` compatível com `(Y) Buscar`). `AnimatedBackground.tsx`
  exibe imagem ou vídeo `blob:` respeitando `CAN_ANIMATE_WALLPAPER`,
  `useReducedMotion` e pausa em segundo plano (`idle`), revogando `blob:` URLs
  antigas ao trocar ou desmontar. Textos em `pt-BR`, `en` e `es`.
- **Atualizações e remoção do índice:** itens instalados com `version` maior no
  `index.json` acendem o aviso `"community-wallpaper-updates"` no sino e no
  contador de Configurações › Aparência (`usePackUpdates.ts` +
  `useSettingsBadges.ts`). Quando um refresh com HTTP 200 traz um `index.json`
  sem um item instalado localmente: se não estiver ativo, a pasta local é
  apagada na hora; se for o papel de parede ativo, permanece no disco com
  `removed_from_index: true` enquanto estiver em uso e é apagada automaticamente
  assim que o usuário troca para qualquer outro fundo (embutido, imagem do
  disco ou outro item da comunidade) ou remove o plano de fundo.

### Segurança

- Só mídia, sem código executável.
- O risco que sobra é um arquivo malformado no decodificador da WebView2. Para
  reduzir:
  - poucos formatos aceitos;
  - checagem do tipo real do arquivo no CI e no app;
  - hash conferido antes de usar;
  - limite de tamanho;
  - download só do domínio do GitHub, por HTTPS.

## Fases

1. **Repositório e regras (pendente no GitHub):** estrutura de pastas em
   `Kluis6/reemu-community`, esquema do `manifest.json`, CI de validação,
   geração do `index.json`, publicação na Release, modelos de PR e de pedido de
   remoção, `CODEOWNERS`.
2. **Backend (`done`, 2026-12-16):** `community_pack.rs`, integração em
   `appearance.rs`, comandos Tauri e suíte de testes com `wiremock`.
3. **Galeria no app (`done`, 2026-12-16):** `CommunityWallpapersDialog.tsx`,
   suporte em `AnimatedBackground.tsx` e `SettingsAppearance.tsx`, textos em
   `pt-BR`, `en` e `es` e testes Vitest.
4. **Atualizações e remoção (`done`, 2026-12-16):** aviso no sino e no badge de
   Configurações, remoção imediata de itens inativos fora do índice e limpeza
   adiada do item ativo ao trocar/limpar o fundo.
5. **Validação (pendente após Fase 1):** baixar e aplicar no Windows contra o
   primeiro release real de `Kluis6/reemu-community`; Linux no backlog de testes
   em Linux x64.

## Decisões do dono do projeto (confirmadas em 2026-12-16)

- **Repositório:** `Kluis6/reemu-community` (`index.json` lido de
  `raw.githubusercontent.com/Kluis6/reemu-community/main/index.json` com
  checagem `ls-refs` e fallback para `releases/latest/download/index.json`;
  HTTP 404 tratado como catálogo em preparação).
- **Fundos embutidos:** todos os 6 fundos animados existentes (`"1".."6"`)
  continuam empacotados no instalador.
- **Licenças aceitas:** lista estrita `CC0-1.0` (`CC0`) e `CC-BY-4.0`
  (`CC BY 4.0`); qualquer outra licença é recusada.
- **Limites e formatos verificados por magic bytes:** imagem até `15 MiB`
  (PNG, WebP ou AVIF); vídeo até `40 MiB` (WebM com cabeçalho EBML `0x1A45DFA3`
  e `DocType` `webm`) acompanhado obrigatoriamente de pôster/miniatura de até
  `2 MiB` (PNG, WebP, AVIF ou JPEG); downloads restritos a HTTPS nos domínios
  do GitHub com conferência de tamanho exato e `SHA-256`.
- **Item removido do índice:** num refresh com HTTP 200, itens instalados que
  saíram do `index.json` são apagados imediatamente se não estiverem ativos; se
  o item estiver aplicado como plano de parede atual, permanece em disco com
  `removed_from_index: true` enquanto ativo e é removido automaticamente assim
  que a pessoa escolhe outro fundo ou limpa o plano de fundo.

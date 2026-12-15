# 35 — Conteúdo da comunidade (papéis de parede e fundos animados)

**Estado** — Planejado em 2026-12-14, no backlog do `TASKS.md`. Nada
implementado. As decisões da seção "Decisões do dono do projeto" bloqueiam
o início.

**Objetivo** — Criar um repositório ligado ao ReEmu onde a comunidade envia
papéis de parede (imagens) e fundos animados (vídeos). Quem usa o ReEmu
escolhe e baixa esses itens pelo próprio app, em Aparência › Papel de parede.

## Como é hoje

- **Fundos animados:** cinco vídeos VP9 `.webm` com pôster `.jpg` vêm dentro do
  app (`packages/app-desktop/public/wallpapers/`, ~15 MB), gerados por
  `scripts/wallpaper-video/render.py`. O backend guarda só o id escolhido
  (`<dados>/appearance/wallpaper.preset`).
- **Papel de parede próprio:** uma imagem do disco, copiada para
  `<dados>/appearance/wallpaper.<ext>` e servida por IPC (`read_wallpaper`).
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

- **Backend** (Rust, `src-tauri`, módulo novo `community_pack.rs` no modelo
  de `bezel_pack.rs`):
  - baixa o `index.json` com o cliente de `crates/net`;
  - verifica versão pelo `ls-refs`;
  - baixa só o item escolhido para
    `<dados>/appearance/community/<id>/`, confere o `sha256` e o tamanho e
    grava de forma atômica, num arquivo temporário renomeado no fim;
  - serve o arquivo pelo mesmo caminho local dos papéis de parede de hoje (IPC
    ou protocolo local), então a CSP não muda;
  - comandos: listar, baixar, remover e aplicar.
- **Frontend:** em Aparência › Papel de parede, uma galeria "Comunidade" com
  as miniaturas, filtro por tipo, crédito do autor e licença, baixar, aplicar
  e remover. Textos em pt-BR, en e es; layout do console (cards
  `interactiveCard`, Voltar, `(Y) Buscar`).
- **Atualizações:** um item com `version` nova aparece no sino, como as
  molduras.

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

1. **Repositório e regras:** estrutura de pastas, esquema do `manifest.json`,
   CI de validação, geração do `index.json`, publicação na Release, modelos de
   PR e de pedido de remoção, `CODEOWNERS`. Os cinco fundos embutidos entram
   como primeiros itens, para testar o fluxo.
2. **Backend:** `community_pack.rs`, os comandos, os testes, com o índice e os
   arquivos falsos servidos localmente.
3. **Galeria no app:** a galeria em Aparência, os textos nos três idiomas e os
   testes do frontend.
4. **Atualizações e remoção:** aviso no sino, item removido do índice e
   limpeza local.
5. **Validação:** baixar e aplicar no Windows; Linux no backlog de testes
   em Linux x64.

## Decisões do dono do projeto

- Repositório no usuário `Kluis6` ou numa organização nova.
- Licenças aceitas (proposta: CC0, CC BY 4.0, ou obra própria cedida sob uma
  delas).
- Limites de peso: imagem (proposta: até 15 MB) e vídeo (proposta: até 40 MB,
  20–60 s, até 3840×2160).
- Quem aprova os PRs.
- O que fazer com um item já baixado que sai do índice.
- Se os fundos embutidos continuam no instalador ou passam a vir do repositório.

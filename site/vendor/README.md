# Dependências do site (sem CDN)

- `overlays.js` (não versionado): menu móvel e ampliador da galeria, com
  [Sheet](https://ui.shadcn.com/docs/components/radix/sheet) e
  [Dialog](https://ui.shadcn.com/docs/components/radix/dialog) do shadcn/ui
  adaptados ao tema do ReEmu. O esbuild reúne React e Radix a partir de
  `src/overlays.jsx` no `build` ou `dev`. Os tokens e as variantes de
  botão, badge, alerta e painel recolhível ficam em `src/input.css`.
- Ícones: **Fluent UI System Icons** (`@fluentui/svg-icons`, licença MIT,
  © Microsoft) — o mesmo conjunto que o app usa via `@fluentui/react-icons`.
  Só os usados entram, em `src/fluent-icons.css` (classes `fi fi-<nome>`,
  herdam a cor e o tamanho do texto), gerado por `scripts/fluent-icons.mjs`
  — a lista de ícones fica no script; pra adicionar um, inclua lá e rode
  `node site/scripts/fluent-icons.mjs`.
- `motion.js` (não versionado): bundle UMD do [Motion](https://motion.dev)
  (licença MIT), copiado de `node_modules` por `scripts/vendor-motion.mjs`
  no `build`/`dev`. A versão fica travada em `site/package.json`.

O CSS é Tailwind v4: classes no HTML/JS, tokens em `src/input.css`, saída
em `tailwind.css` (não versionado). Tailwind e shadcn/ui são exclusivos do
site. O app desktop continua com Fluent UI. Para ver o site localmente:
`pnpm --filter reemu-site dev` e sirva a pasta `site/` (ex.:
`python3 -m http.server -d site`).

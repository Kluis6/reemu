#!/usr/bin/env node
// Limite de tamanho do JavaScript que o app carrega ao abrir. A CI roda
// depois do `vite build` e falha se o limite for passado:
//
//   node scripts/bundle-budget.mjs [pasta do build]   (padrão: packages/app-desktop/dist)
//
// "Ao abrir" = o <script type="module"> e os <link rel="modulepreload"> do
// index.html gerado; telas e idiomas carregados sob demanda (`import()`) ficam
// de fora. O `build.chunkSizeWarningLimit` do Vite só avisa e mede cada arquivo
// sem compressão (https://vite.dev/config/build-options#build-chunksizewarninglimit);
// aqui vale a soma, crua e em gzip, e o passo falha.
//
// Ao subir o limite de propósito, anote o motivo em docs/historico.md.
import { readFileSync, readdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

// kB = 1000 bytes, como no relatório do `vite build`.
const BUDGET = { rawKb: 1750, gzipKb: 520 };

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const dist = process.argv[2] ?? join(root, "packages", "app-desktop", "dist");
const html = readFileSync(join(dist, "index.html"), "utf8");

const initial = [
  ...html.matchAll(/<script\b[^>]*\btype="module"[^>]*\bsrc="([^"]+)"/g),
  ...html.matchAll(/<link\b[^>]*\brel="modulepreload"[^>]*\bhref="([^"]+)"/g),
].map((m) => m[1].replace(/^\//, ""));

if (initial.length === 0) {
  console.error(`bundle-budget: nenhum script de entrada em ${join(dist, "index.html")}`);
  process.exit(1);
}

const kb = (bytes) => bytes / 1000;
const sizeOf = (rel) => {
  const buf = readFileSync(join(dist, rel));
  return { rel, raw: buf.length, gzip: gzipSync(buf, { level: 9 }).length };
};

const files = initial.map(sizeOf);
const total = files.reduce((a, f) => ({ raw: a.raw + f.raw, gzip: a.gzip + f.gzip }), { raw: 0, gzip: 0 });

for (const f of files) {
  console.log(`  ${f.rel.padEnd(40)} ${kb(f.raw).toFixed(1).padStart(9)} kB  gzip ${kb(f.gzip).toFixed(1).padStart(7)} kB`);
}
console.log(
  `Ao abrir: ${kb(total.raw).toFixed(1)} kB (limite ${BUDGET.rawKb}) · gzip ${kb(total.gzip).toFixed(1)} kB (limite ${BUDGET.gzipKb})`,
);

// Os maiores arquivos sob demanda, só para acompanhar.
const assets = join(dist, "assets");
const lazy = readdirSync(assets)
  .filter((n) => n.endsWith(".js") && !initial.includes(`assets/${n}`))
  .map((n) => sizeOf(`assets/${n}`))
  .sort((a, b) => b.raw - a.raw)
  .slice(0, 5);
console.log("Maiores sob demanda:");
for (const f of lazy) {
  console.log(`  ${f.rel.padEnd(40)} ${kb(f.raw).toFixed(1).padStart(9)} kB  gzip ${kb(f.gzip).toFixed(1).padStart(7)} kB`);
}

const over = [];
if (kb(total.raw) > BUDGET.rawKb) over.push(`${kb(total.raw).toFixed(1)} kB > ${BUDGET.rawKb} kB`);
if (kb(total.gzip) > BUDGET.gzipKb) over.push(`gzip ${kb(total.gzip).toFixed(1)} kB > ${BUDGET.gzipKb} kB`);
if (over.length > 0) {
  console.error(
    `bundle-budget: o JavaScript carregado ao abrir passou do limite (${over.join("; ")}). ` +
      "Mova o que não é da primeira tela para import() ou suba o limite em scripts/bundle-budget.mjs com o motivo.",
  );
  process.exit(1);
}

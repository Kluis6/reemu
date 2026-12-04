#!/usr/bin/env node
/**
 * Empacotador `.ipk` cross-platform para LG webOS TV (formato Debian `ar` +
 * `control.tar.gz` + `data.tar.gz`, compatível com webOS Dev Manager, Homebrew
 * Channel e `ares-install`).
 *
 * Também valida:
 * - campos obrigatórios do `appinfo.json` (`id`, `version`, `main`, `icon`, `largeIcon`);
 * - dimensões exatas de `icon.png` (80x80) e `largeIcon.png` (130x130) exigidas pela LG.
 */

import fs from "node:fs";
import path from "node:path";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const rootDir = path.resolve(__dirname, "..");
const appDir = path.join(rootDir, "app");
const distDir = path.join(rootDir, "dist");

function readPngSize(filePath) {
  const buf = fs.readFileSync(filePath);
  const sig = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  if (buf.length < 24 || !buf.subarray(0, 8).equals(sig)) {
    throw new Error(`Arquivo PNG inválido: ${filePath}`);
  }
  return {
    width: buf.readUInt32BE(16),
    height: buf.readUInt32BE(20),
  };
}

function collectFiles(dir, prefix = "") {
  const entries = [];
  for (const name of fs.readdirSync(dir).sort()) {
    const full = path.join(dir, name);
    const rel = prefix ? `${prefix}/${name}` : name;
    const stat = fs.statSync(full);
    if (stat.isDirectory()) {
      entries.push(...collectFiles(full, rel));
    } else if (stat.isFile()) {
      entries.push({ full, rel, data: fs.readFileSync(full) });
    }
  }
  return entries;
}

function padOctal(num, width) {
  return num.toString(8).padStart(width - 1, "0") + "\0";
}

function createTarHeader(name, size, isDir = false) {
  const header = Buffer.alloc(512, 0);
  header.write(name, 0, 100, "utf8");
  header.write(padOctal(isDir ? 0o755 : 0o644, 8), 100, 8, "ascii");
  header.write(padOctal(0, 8), 108, 8, "ascii");
  header.write(padOctal(0, 8), 116, 8, "ascii");
  header.write(padOctal(size, 12), 124, 12, "ascii");
  header.write(padOctal(Math.floor(Date.now() / 1000), 12), 136, 12, "ascii");
  header.fill(0x20, 148, 156); // checksum placeholder
  header.write(isDir ? "5" : "0", 156, 1, "ascii");
  header.write("ustar\0", 257, 6, "ascii");
  header.write("00", 263, 2, "ascii");
  header.write("root", 265, 32, "utf8");
  header.write("root", 297, 32, "utf8");

  let sum = 0;
  for (let i = 0; i < 512; i++) sum += header[i];
  header.write(sum.toString(8).padStart(6, "0") + "\0 ", 148, 8, "ascii");
  return header;
}

function buildTarGz(items) {
  const chunks = [];
  for (const item of items) {
    const data = item.data ?? Buffer.alloc(0);
    chunks.push(createTarHeader(item.tarPath, item.isDir ? 0 : data.length, !!item.isDir));
    if (!item.isDir && data.length > 0) {
      chunks.push(data);
      const rem = data.length % 512;
      if (rem !== 0) chunks.push(Buffer.alloc(512 - rem, 0));
    }
  }
  chunks.push(Buffer.alloc(1024, 0)); // EOF blocks
  return zlib.gzipSync(Buffer.concat(chunks), { level: 9 });
}

function buildAr(members) {
  const parts = [Buffer.from("!<arch>\n", "ascii")];
  const mtime = Math.floor(Date.now() / 1000).toString();
  for (const m of members) {
    const hdr =
      m.name.padEnd(16, " ") +
      mtime.padEnd(12, " ") +
      "0     " +
      "0     " +
      "100644  " +
      String(m.data.length).padEnd(10, " ") +
      "`\n";
    parts.push(Buffer.from(hdr, "ascii"));
    parts.push(m.data);
    if (m.data.length % 2 === 1) {
      parts.push(Buffer.from("\n", "ascii"));
    }
  }
  return Buffer.concat(parts);
}

// --- Validação do app webOS ---
const appInfoPath = path.join(appDir, "appinfo.json");
const appInfo = JSON.parse(fs.readFileSync(appInfoPath, "utf8"));
for (const key of ["id", "version", "type", "main", "title", "icon", "largeIcon"]) {
  if (!appInfo[key]) {
    throw new Error(`appinfo.json sem campo obrigatório '${key}'`);
  }
}

const iconSize = readPngSize(path.join(appDir, appInfo.icon));
if (iconSize.width !== 80 || iconSize.height !== 80) {
  throw new Error(`icon.png deve ser 80x80 (atual: ${iconSize.width}x${iconSize.height})`);
}
const largeSize = readPngSize(path.join(appDir, appInfo.largeIcon));
if (largeSize.width !== 130 || largeSize.height !== 130) {
  throw new Error(`largeIcon.png deve ser 130x130 (atual: ${largeSize.width}x${largeSize.height})`);
}

const files = collectFiles(appDir);
const totalBytes = files.reduce((acc, f) => acc + f.data.length, 0);
const installedSizeKb = Math.max(1, Math.ceil(totalBytes / 1024));

const appBase = `./usr/palm/applications/${appInfo.id}`;
const dataItems = [
  { tarPath: "./usr/", isDir: true },
  { tarPath: "./usr/palm/", isDir: true },
  { tarPath: "./usr/palm/applications/", isDir: true },
  { tarPath: `${appBase}/`, isDir: true },
  ...files.map((f) => ({ tarPath: `${appBase}/${f.rel}`, data: f.data })),
];
const dataTarGz = buildTarGz(dataItems);

const controlText = [
  `Package: ${appInfo.id}`,
  `Version: ${appInfo.version}`,
  `Section: misc`,
  `Priority: optional`,
  `Architecture: all`,
  `Installed-Size: ${installedSizeKb}`,
  `Maintainer: ${appInfo.vendor || "ReEmu"}`,
  `Description: ${appInfo.title} — LG webOS TV client for ReEmu`,
  `webOS-Package-Format-Version: 2`,
  `webOS-Packager-Version: 1.0.0`,
  "",
].join("\n");

const controlTarGz = buildTarGz([
  { tarPath: "./control", data: Buffer.from(controlText, "utf8") },
]);

const ipk = buildAr([
  { name: "debian-binary", data: Buffer.from("2.0\n", "ascii") },
  { name: "control.tar.gz", data: controlTarGz },
  { name: "data.tar.gz", data: dataTarGz },
]);

fs.mkdirSync(distDir, { recursive: true });
const outFile = path.join(distDir, `${appInfo.id}_${appInfo.version}_all.ipk`);
fs.writeFileSync(outFile, ipk);

console.log(
  `Pacote webOS gerado: ${outFile} (${ipk.length} bytes, ${files.length} arquivos, ícones ${iconSize.width}x${iconSize.height} e ${largeSize.width}x${largeSize.height})`
);

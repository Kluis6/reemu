/**
 * Gerador compacto de QR Code ISO/IEC 18004 (modo Byte UTF-8, nível ECC L,
 * versões 1 a 6, até 134 bytes) sem dependências externas, retornando a matriz
 * booleana e o caminho SVG vetorial para exibição nítida na interface.
 */

export interface QrMatrix {
  version: number;
  size: number;
  modules: boolean[][];
}

interface VersionSpec {
  version: number;
  dataCodewordsPerBlock: number;
  ecCodewordsPerBlock: number;
  blocks: number;
  alignmentCenters: number[];
}

const VERSION_SPECS: readonly VersionSpec[] = [
  { version: 1, dataCodewordsPerBlock: 19, ecCodewordsPerBlock: 7, blocks: 1, alignmentCenters: [] },
  { version: 2, dataCodewordsPerBlock: 34, ecCodewordsPerBlock: 10, blocks: 1, alignmentCenters: [6, 18] },
  { version: 3, dataCodewordsPerBlock: 55, ecCodewordsPerBlock: 15, blocks: 1, alignmentCenters: [6, 22] },
  { version: 4, dataCodewordsPerBlock: 80, ecCodewordsPerBlock: 20, blocks: 1, alignmentCenters: [6, 26] },
  { version: 5, dataCodewordsPerBlock: 108, ecCodewordsPerBlock: 26, blocks: 1, alignmentCenters: [6, 30] },
  { version: 6, dataCodewordsPerBlock: 68, ecCodewordsPerBlock: 18, blocks: 2, alignmentCenters: [6, 34] },
];

const GF_EXP = new Uint8Array(512);
const GF_LOG = new Uint8Array(256);

(() => {
  let x = 1;
  for (let i = 0; i < 255; i++) {
    GF_EXP[i] = x;
    GF_LOG[x] = i;
    x <<= 1;
    if ((x & 0x100) !== 0) {
      x ^= 0x11d;
    }
  }
  for (let i = 255; i < 512; i++) {
    GF_EXP[i] = GF_EXP[i - 255];
  }
})();

function gfMul(a: number, b: number): number {
  if (a === 0 || b === 0) return 0;
  return GF_EXP[GF_LOG[a] + GF_LOG[b]];
}

function rsGeneratorPoly(degree: number): Uint8Array {
  let poly = new Uint8Array([1]);
  for (let i = 0; i < degree; i++) {
    const next = new Uint8Array(poly.length + 1);
    const factor = GF_EXP[i];
    for (let j = 0; j < poly.length; j++) {
      next[j] ^= poly[j];
      next[j + 1] ^= gfMul(poly[j], factor);
    }
    poly = next;
  }
  return poly;
}

function rsRemainder(data: Uint8Array, ecLen: number): Uint8Array {
  const gen = rsGeneratorPoly(ecLen);
  const rem = new Uint8Array(ecLen);
  for (let i = 0; i < data.length; i++) {
    const lead = data[i] ^ rem[0];
    rem.copyWithin(0, 1);
    rem[ecLen - 1] = 0;
    if (lead !== 0) {
      for (let j = 0; j < ecLen; j++) {
        rem[j] ^= gfMul(gen[j + 1], lead);
      }
    }
  }
  return rem;
}

function pickSpec(byteLength: number): VersionSpec {
  for (const spec of VERSION_SPECS) {
    const totalData = spec.dataCodewordsPerBlock * spec.blocks;
    // 4 bits modo Byte (0100) + 8 bits tamanho + payload <= totalData * 8
    if (byteLength + 2 <= totalData) {
      return spec;
    }
  }
  throw new Error(`Texto muito longo para QR Code compacto (${byteLength} bytes)`);
}

function buildCodewords(bytes: Uint8Array, spec: VersionSpec): Uint8Array {
  const totalData = spec.dataCodewordsPerBlock * spec.blocks;
  const bits: number[] = [];
  const pushBits = (val: number, len: number) => {
    for (let i = len - 1; i >= 0; i--) {
      bits.push((val >>> i) & 1);
    }
  };

  pushBits(0b0100, 4); // Modo Byte
  pushBits(bytes.length, 8);
  for (const b of bytes) {
    pushBits(b, 8);
  }

  const maxBits = totalData * 8;
  const terminator = Math.min(4, maxBits - bits.length);
  pushBits(0, terminator);
  while (bits.length % 8 !== 0) {
    bits.push(0);
  }

  const dataWords = new Uint8Array(totalData);
  for (let i = 0; i < bits.length / 8; i++) {
    let byte = 0;
    for (let b = 0; b < 8; b++) {
      byte = (byte << 1) | bits[i * 8 + b];
    }
    dataWords[i] = byte;
  }

  const padBytes = [0xec, 0x11];
  for (let i = bits.length / 8, p = 0; i < totalData; i++, p++) {
    dataWords[i] = padBytes[p & 1];
  }

  const dataBlocks: Uint8Array[] = [];
  const ecBlocks: Uint8Array[] = [];
  for (let b = 0; b < spec.blocks; b++) {
    const start = b * spec.dataCodewordsPerBlock;
    const block = dataWords.subarray(start, start + spec.dataCodewordsPerBlock);
    dataBlocks.push(block);
    ecBlocks.push(rsRemainder(block, spec.ecCodewordsPerBlock));
  }

  const out = new Uint8Array(totalData + spec.ecCodewordsPerBlock * spec.blocks);
  let ptr = 0;
  for (let i = 0; i < spec.dataCodewordsPerBlock; i++) {
    for (let b = 0; b < spec.blocks; b++) {
      out[ptr++] = dataBlocks[b][i];
    }
  }
  for (let i = 0; i < spec.ecCodewordsPerBlock; i++) {
    for (let b = 0; b < spec.blocks; b++) {
      out[ptr++] = ecBlocks[b][i];
    }
  }
  return out;
}

function computeFormatBits(mask: number): number {
  // Nível ECC L = 01
  const data = (0b01 << 3) | (mask & 0b111);
  let rem = data << 10;
  for (let bit = 14; bit >= 10; bit--) {
    if (((rem >>> bit) & 1) !== 0) {
      rem ^= 0x537 << (bit - 10);
    }
  }
  return ((data << 10) | rem) ^ 0x5412;
}

function maskPredicate(mask: number, row: number, col: number): boolean {
  switch (mask) {
    case 0:
      return (row + col) % 2 === 0;
    case 1:
      return row % 2 === 0;
    case 2:
      return col % 3 === 0;
    case 3:
      return (row + col) % 3 === 0;
    case 4:
      return (Math.floor(row / 2) + Math.floor(col / 3)) % 2 === 0;
    case 5:
      return ((row * col) % 2) + ((row * col) % 3) === 0;
    case 6:
      return (((row * col) % 2) + ((row * col) % 3)) % 2 === 0;
    default:
      return (((row + col) % 2) + ((row * col) % 3)) % 2 === 0;
  }
}

function writeFormatModules(modules: boolean[][], isFunc: boolean[][], mask: number): void {
  const size = modules.length;
  const bits = computeFormatBits(mask);
  const bitAt = (idx: number) => ((bits >>> idx) & 1) === 1;

  const setFixed = (row: number, col: number, dark: boolean) => {
    modules[row][col] = dark;
    isFunc[row][col] = true;
  };

  // Cópia superior-esquerda
  const topLeftCoords: readonly [number, number][] = [
    [8, 0], [8, 1], [8, 2], [8, 3], [8, 4], [8, 5], [8, 7], [8, 8],
    [7, 8], [5, 8], [4, 8], [3, 8], [2, 8], [1, 8], [0, 8],
  ];
  for (let i = 0; i < 15; i++) {
    const [r, c] = topLeftCoords[i];
    setFixed(r, c, bitAt(14 - i));
  }

  // Cópia dividida: inferior-esquerda (bits 14..8) + superior-direita (bits 7..0)
  for (let i = 0; i < 7; i++) {
    setFixed(size - 1 - i, 8, bitAt(14 - i));
  }
  for (let i = 0; i < 8; i++) {
    setFixed(8, size - 8 + i, bitAt(7 - i));
  }
}

function penaltyScore(modules: boolean[][]): number {
  const n = modules.length;
  let score = 0;

  // Regra N1: sequências >= 5 da mesma cor em linhas e colunas
  for (let r = 0; r < n; r++) {
    let runLen = 1;
    for (let c = 1; c < n; c++) {
      if (modules[r][c] === modules[r][c - 1]) {
        runLen++;
      } else {
        if (runLen >= 5) score += 3 + (runLen - 5);
        runLen = 1;
      }
    }
    if (runLen >= 5) score += 3 + (runLen - 5);
  }
  for (let c = 0; c < n; c++) {
    let runLen = 1;
    for (let r = 1; r < n; r++) {
      if (modules[r][c] === modules[r - 1][c]) {
        runLen++;
      } else {
        if (runLen >= 5) score += 3 + (runLen - 5);
        runLen = 1;
      }
    }
    if (runLen >= 5) score += 3 + (runLen - 5);
  }

  // Regra N2: blocos 2x2 da mesma cor
  for (let r = 0; r < n - 1; r++) {
    for (let c = 0; c < n - 1; c++) {
      const v = modules[r][c];
      if (v === modules[r][c + 1] && v === modules[r + 1][c] && v === modules[r + 1][c + 1]) {
        score += 3;
      }
    }
  }

  // Regra N4: proporção de módulos escuros
  let dark = 0;
  for (let r = 0; r < n; r++) {
    for (let c = 0; c < n; c++) {
      if (modules[r][c]) dark++;
    }
  }
  const pct = (dark * 100) / (n * n);
  score += Math.floor(Math.abs(pct - 50) / 5) * 10;
  return score;
}

export function encodeQrMatrix(text: string): QrMatrix {
  const bytes = new TextEncoder().encode(text);
  const spec = pickSpec(bytes.length);
  const size = 17 + spec.version * 4;
  const codewords = buildCodewords(bytes, spec);

  const baseModules: boolean[][] = Array.from({ length: size }, () =>
    Array.from({ length: size }, () => false),
  );
  const isFunc: boolean[][] = Array.from({ length: size }, () =>
    Array.from({ length: size }, () => false),
  );

  const setFunc = (row: number, col: number, dark: boolean) => {
    if (row < 0 || row >= size || col < 0 || col >= size) return;
    baseModules[row][col] = dark;
    isFunc[row][col] = true;
  };

  const drawFinder = (top: number, left: number) => {
    for (let dr = -1; dr <= 7; dr++) {
      for (let dc = -1; dc <= 7; dc++) {
        const onBorder = dr === -1 || dr === 7 || dc === -1 || dc === 7;
        const onOuter = dr === 0 || dr === 6 || dc === 0 || dc === 6;
        const onInner = dr >= 2 && dr <= 4 && dc >= 2 && dc <= 4;
        setFunc(top + dr, left + dc, !onBorder && (onOuter || onInner));
      }
    }
  };

  drawFinder(0, 0);
  drawFinder(0, size - 7);
  drawFinder(size - 7, 0);

  // Timing patterns
  for (let i = 8; i < size - 8; i++) {
    const dark = i % 2 === 0;
    if (!isFunc[6][i]) setFunc(6, i, dark);
    if (!isFunc[i][6]) setFunc(i, 6, dark);
  }

  // Alignment patterns
  const centers = spec.alignmentCenters;
  for (const cr of centers) {
    for (const cc of centers) {
      const overlapsFinder =
        (cr <= 8 && cc <= 8) ||
        (cr <= 8 && cc >= size - 9) ||
        (cr >= size - 9 && cc <= 8);
      if (overlapsFinder) continue;
      for (let dr = -2; dr <= 2; dr++) {
        for (let dc = -2; dc <= 2; dc++) {
          const dist = Math.max(Math.abs(dr), Math.abs(dc));
          setFunc(cr + dr, cc + dc, dist !== 1);
        }
      }
    }
  }

  // Dark module fixo + reserva das áreas de formato antes do preenchimento zigue-zague
  setFunc(size - 8, 8, true);
  writeFormatModules(baseModules, isFunc, 0);

  // Preenche bits de dados + ECC em zigue-zague da direita para a esquerda
  let bitIdx = 0;
  const totalBits = codewords.length * 8;
  let upward = true;
  for (let rightCol = size - 1; rightCol >= 1; rightCol -= 2) {
    if (rightCol === 6) rightCol = 5;
    for (let step = 0; step < size; step++) {
      const row = upward ? size - 1 - step : step;
      for (let dx = 0; dx < 2; dx++) {
        const col = rightCol - dx;
        if (isFunc[row][col]) continue;
        let dark = false;
        if (bitIdx < totalBits) {
          const byte = codewords[bitIdx >>> 3];
          dark = ((byte >>> (7 - (bitIdx & 7))) & 1) === 1;
          bitIdx++;
        }
        baseModules[row][col] = dark;
      }
    }
    upward = !upward;
  }

  let bestMask = 0;
  let bestScore = Number.POSITIVE_INFINITY;
  let bestModules = baseModules;

  for (let mask = 0; mask < 8; mask++) {
    const candidate = baseModules.map((row, r) =>
      row.map((val, c) => (!isFunc[r][c] && maskPredicate(mask, r, c) ? !val : val)),
    );
    writeFormatModules(candidate, isFunc, mask);
    const score = penaltyScore(candidate);
    if (score < bestScore) {
      bestScore = score;
      bestMask = mask;
      bestModules = candidate;
    }
  }

  // Garante bits de formato da máscara vencedora
  writeFormatModules(bestModules, isFunc, bestMask);
  return { version: spec.version, size, modules: bestModules };
}

export function qrMatrixToSvgPath(matrix: QrMatrix, quietZone = 2): { viewBoxSize: number; path: string } {
  const viewBoxSize = matrix.size + quietZone * 2;
  const parts: string[] = [];
  for (let r = 0; r < matrix.size; r++) {
    for (let c = 0; c < matrix.size; c++) {
      if (matrix.modules[r][c]) {
        parts.push(`M${c + quietZone} ${r + quietZone}h1v1h-1z`);
      }
    }
  }
  return { viewBoxSize, path: parts.join("") };
}

//! ROMs mínimas pro teste de fumaça do catálogo (fase 2), geradas aqui —
//! escritas por nós, sem arquivo de terceiro nem licença a conferir. Cada
//! uma só monta o cabeçalho do formato, aponta o reset pra um laço e pinta a
//! cor de fundo, pra dar pra conferir que o core carregou o jogo, rodou
//! quadros e mandou imagem (não preta).
//!
//! Sem logos/marcas de terceiros (logo da Nintendo no cabeçalho do GB/GBA,
//! "SEGA" do TMSS): os cores sem BIOS não conferem. Um core que exigir fica
//! como falha visível no relatório, não é mascarado.

/// Sistema de uma ROM de teste.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RomKind {
    Nes,
    Snes,
    Gb,
    Gba,
    MegaDrive,
    MasterSystem,
    PcEngine,
    Atari2600,
}

impl RomKind {
    pub fn extension(self) -> &'static str {
        match self {
            RomKind::Nes => "nes",
            RomKind::Snes => "sfc",
            RomKind::Gb => "gb",
            RomKind::Gba => "gba",
            RomKind::MegaDrive => "md",
            RomKind::MasterSystem => "sms",
            RomKind::PcEngine => "pce",
            RomKind::Atari2600 => "a26",
        }
    }

    pub fn build(self) -> Vec<u8> {
        match self {
            RomKind::Nes => nes(),
            RomKind::Snes => snes(),
            RomKind::Gb => gb(),
            RomKind::Gba => gba(),
            RomKind::MegaDrive => mega_drive(),
            RomKind::MasterSystem => master_system(),
            RomKind::PcEngine => pc_engine(),
            RomKind::Atari2600 => atari2600(),
        }
    }

    /// Pelo texto `systems` do catálogo (`core_catalog::CATALOG`). A ordem
    /// importa: Mega Drive/Genesis e "SNES" antes de "NES", "Game Boy
    /// Advance" antes de "Game Boy".
    pub fn for_systems(systems: &str) -> Option<RomKind> {
        let s = systems.to_ascii_lowercase();
        let has = |w: &str| s.contains(w);
        // Mega Drive antes de NES: "ge-nes-is" contém "nes".
        if has("mega drive") || has("genesis") || has("md/") || has("/md") {
            Some(RomKind::MegaDrive)
        } else if has("snes") || has("super nintendo") {
            Some(RomKind::Snes)
        } else if has("nes") || has("famicom") {
            Some(RomKind::Nes)
        } else if has("advance") || has("gba") {
            Some(RomKind::Gba)
        } else if has("game boy") {
            Some(RomKind::Gb)
        } else if has("master system") || has("ms/gg") {
            Some(RomKind::MasterSystem)
        } else if has("pc engine") || has("turbografx") || has("supergrafx") {
            Some(RomKind::PcEngine)
        } else if has("atari 2600") {
            Some(RomKind::Atari2600)
        } else {
            None
        }
    }
}

fn put(rom: &mut [u8], at: usize, bytes: &[u8]) {
    rom[at..at + bytes.len()].copy_from_slice(bytes);
}

/// PRG em BASIC tokenizado para as máquinas do VICE. Com `fill`, imprime
/// 2000 espaços em vídeo reverso (`CHR$(18)`) e cobre a tela com a cor do
/// texto; sem `fill`, só repete `GOTO`. Os tokens usados (`FOR`, `TO`, `=`,
/// `PRINT`, `CHR$`, `NEXT`, `GOTO`) são iguais nos BASIC 2.0, 3.5 e 4.0.
pub fn commodore_basic(load_address: u16, fill: bool) -> Vec<u8> {
    let lines: Vec<(u16, Vec<u8>)> = if fill {
        let mut body = vec![0x81, b'I', 0xb2, b'1', 0xa4];
        body.extend(b"2000:");
        body.extend([0x99, 0xc7]);
        body.extend(b"(18);\" \";:");
        body.push(0x82);
        vec![(10, body), (20, vec![0x89, b'2', b'0'])]
    } else {
        vec![(10, vec![0x89, b'1', b'0'])]
    };
    let mut prg = load_address.to_le_bytes().to_vec();
    let mut address = load_address;
    for (number, body) in lines {
        address += 4 + body.len() as u16 + 1;
        prg.extend(address.to_le_bytes());
        prg.extend(number.to_le_bytes());
        prg.extend(body);
        prg.push(0);
    }
    prg.extend([0, 0]);
    prg
}

/// Geometria de um disquete D88: tipo de mídia, bytes por setor, setores
/// por trilha e trilhas (as duas faces contam como trilhas separadas).
#[derive(Clone, Copy)]
pub struct D88Format {
    media: u8,
    sector_size: usize,
    sectors: u8,
    tracks: u8,
}

impl D88Format {
    /// 2HD do PC-98: 1024 bytes, 8 setores, 77 cilindros.
    pub const PC98_2HD: D88Format = D88Format {
        media: 0x20,
        sector_size: 1024,
        sectors: 8,
        tracks: 154,
    };
    /// 2D do X1: 256 bytes, 16 setores, 40 cilindros.
    pub const X1_2D: D88Format = D88Format {
        media: 0x00,
        sector_size: 256,
        sectors: 16,
        tracks: 80,
    };
    /// 2D do PC-8801, na mesma geometria do X1.
    pub const PC88_2D: D88Format = D88Format::X1_2D;
}

/// D88 com `boot` gravado a partir do primeiro setor da trilha 0.
pub fn d88(format: D88Format, boot: &[u8]) -> Vec<u8> {
    const HEADER: usize = 0x2b0;
    let size_code = format.sector_size.trailing_zeros() as u8 - 7;
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    for track in 0..format.tracks {
        offsets.push((HEADER + data.len()) as u32);
        for record in 1..=format.sectors {
            data.extend([track / 2, track % 2, record, size_code]);
            data.extend(u16::from(format.sectors).to_le_bytes());
            data.extend([0; 8]);
            data.extend((format.sector_size as u16).to_le_bytes());
            let mut sector = vec![0; format.sector_size];
            if track == 0 {
                let from = (usize::from(record) - 1) * format.sector_size;
                if let Some(chunk) = boot.get(from..) {
                    let len = chunk.len().min(format.sector_size);
                    sector[..len].copy_from_slice(&chunk[..len]);
                }
            }
            data.extend(sector);
        }
    }
    let mut disk = b"REEMU".to_vec();
    disk.resize(26, 0);
    disk.extend([0, format.media]);
    disk.extend(((HEADER + data.len()) as u32).to_le_bytes());
    offsets.resize(164, 0);
    disk.extend(offsets.into_iter().flat_map(u32::to_le_bytes));
    disk.extend(data);
    disk
}

/// Setor de boot x86 do PC-98: preenche a VRAM de texto (A000h) com espaços
/// e os atributos (A200h) com branco, reverso e visível; depois fica parado.
pub fn pc98_boot() -> Vec<u8> {
    vec![
        0xfc, // cld
        0xb8, 0x00, 0xa0, 0x8e, 0xc0, 0x31, 0xff, // es = A000h, di = 0
        0xb9, 0xd0, 0x07, 0xb8, 0x20, 0x00, 0xf3, 0xab, // 2000 espaços
        0xb8, 0x00, 0xa2, 0x8e, 0xc0, 0x31, 0xff, // es = A200h, di = 0
        0xb9, 0xd0, 0x07, 0xb8, 0xe5, 0x00, 0xf3, 0xab, // atributo E5h
        0xeb, 0xfe, // jmp $
    ]
}

/// Disquete de boot do X1 para a IPL do X Millennium: o primeiro setor é o
/// registro (`01`, nome, `Sys`, tamanho, carga, execução e registro inicial)
/// e o segundo traz o programa Z80, que pinta os 2 KiB de atributos em
/// vídeo reverso pela porta $2000.
pub fn x1_boot() -> Vec<u8> {
    let program = [
        0x01, 0x00, 0x20, // ld bc, $2000
        0x26, 0x0f, // ld h, $0f
        0x11, 0x00, 0x08, // ld de, $0800
        0xed, 0x61, // out (c), h
        0x03, 0x1b, 0x7a, 0xb3, // inc bc; dec de; ld a, d; or e
        0x20, 0xf8, // jr nz, out
        0x18, 0xfe, // jr $
    ];
    let mut disk = vec![0; 512];
    disk[0] = 1;
    disk[1..14].copy_from_slice(b"REEMU TESTE  ");
    disk[0x0e..0x11].copy_from_slice(b"Sys");
    disk[0x12..0x14].copy_from_slice(&(program.len() as u16).to_le_bytes());
    disk[0x14..0x16].copy_from_slice(&0x8000u16.to_le_bytes());
    disk[0x16..0x18].copy_from_slice(&0x8000u16.to_le_bytes());
    disk[0x1e..0x20].copy_from_slice(&1u16.to_le_bytes());
    disk[256..256 + program.len()].copy_from_slice(&program);
    disk
}

/// Disquete de 800 KiB do Mac para o Mini vMac (Mac II). Os blocos de boot
/// têm a assinatura `LK`, o salto para 8Ah e a versão 4418h; a ROM do Mac II
/// executa o código deles. Com `paint`, o código 68020 enche 300 KiB a partir
/// de `ScrnBase` (824h) com 1, a tela toda preta em 8 bits por pixel; sem,
/// só fica parado. Conferido no Mini vMac b36 em 2026-12-05.
pub fn mac_boot_disk(paint: bool) -> Vec<u8> {
    let code: &[u8] = if paint {
        &[
            0x20, 0x79, 0x00, 0x00, 0x08, 0x24, // movea.l ($824).l, a0
            0x20, 0x3c, 0x00, 0x01, 0x2c, 0x00, // move.l #76800, d0
            0x20, 0xfc, 0xff, 0xff, 0xff, 0xff, // move.l #-1, (a0)+
            0x53, 0x80, // subq.l #1, d0
            0x66, 0xf6, // bne do move.l
            0x60, 0xfe, // bra *
        ]
    } else {
        &[0x60, 0xfe]
    };
    let mut disk = vec![0; 800 * 1024];
    put(&mut disk, 0, b"LK");
    put(&mut disk, 2, &[0x60, 0x00, 0x00, 0x86]); // bra 8Ah
    put(&mut disk, 6, &[0x44, 0x18]);
    put(&mut disk, 0x8a, code);
    disk
}

/// Disquete de 360 KiB do PC/XT com setor de boot x86. Com `paint`, enche a
/// tela de texto do CGA (B800h) com blocos cheios amarelos (atributo 4Eh);
/// sem, só fica parado.
pub fn pcxt_boot_floppy(paint: bool) -> Vec<u8> {
    let code: &[u8] = if paint {
        &[
            0xb8, 0x00, 0xb8, 0x8e, 0xc0, 0x31, 0xff, // es = B800h, di = 0
            0xb8, 0xdb, 0x4e, 0xb9, 0xd0, 0x07, // ax = 4EDBh, cx = 2000
            0xfc, 0xf3, 0xab, // cld; rep stosw
            0xeb, 0xfe, // jmp $
        ]
    } else {
        &[0xeb, 0xfe]
    };
    let mut disk = vec![0; 360 * 1024];
    put(&mut disk, 0, code);
    put(&mut disk, 510, &[0x55, 0xaa]);
    disk
}

/// Estado `.gal` do Galaksija no formato que o core lê quando o arquivo não
/// tem o tamanho do formato DOS: registradores de 16 bits (AF, BC, DE, HL,
/// IX, IY, PC, SP e os alternativos), IFF/IM, I, R, 25 bytes que o core
/// pula e a RAM de 2000h a 3FFFh (`galaxy_load_state` em
/// libretro/galaxy-libretro 1857582). O core só desenha com interrupções
/// ligadas; o IM 2 aponta para um `ei; reti` na RAM, para a ROM não
/// reiniciar a máquina. Com `paint`, o programa em 3000h enche a tela
/// (2800h a 29FFh) com o caractere BFh; sem, só fica parado.
pub fn galaksija_snapshot(paint: bool) -> Vec<u8> {
    let code: &[u8] = if paint {
        &[
            0xfb, // ei
            0x21, 0x00, 0x28, // ld hl, $2800
            0x01, 0x00, 0x02, // ld bc, $0200
            0x36, 0xbf, // ld (hl), $bf
            0x23, 0x0b, 0x78, 0xb1, // inc hl; dec bc; ld a, b; or c
            0x20, 0xf8, // jr nz, ld (hl)
            0x18, 0xfe, // jr $
        ]
    } else {
        &[0xfb, 0x18, 0xfe]
    };
    let mut registers = [0u16; 12];
    registers[6] = 0x3000; // PC
    registers[7] = 0x3f00; // SP
    let mut snapshot: Vec<u8> = registers.iter().flat_map(|r| r.to_le_bytes()).collect();
    snapshot.extend([0x05, 0x3e]); // IFF1 e IM 2; I = 3Eh
    snapshot.resize(52, 0);
    let mut ram = vec![0; 0x2000];
    put(&mut ram, 0, &[0xff; 0x800]); // teclado solto
    put(&mut ram, 0x800, &[b' '; 0x200]); // tela vazia
    put(&mut ram, 0x1000, code);
    put(&mut ram, 0x1100, &[0xfb, 0xed, 0x4d]); // ei; reti
    put(&mut ram, 0x1e00, &0x3100u16.to_le_bytes()); // vetor do IM 2
    snapshot.extend(ram);
    snapshot
}

/// Fita `.cas` do P2000T com um bloco: 256 bytes de cabeçalho, com os 32 do
/// P2000T a partir do 48º (`HEADER_OFFSET` em p2000t/M2000 `src/P2000.c`),
/// e 1 KiB de dados. O BASIC carrega e executa a fita ao ligar. Com
/// `paint`, o programa repete `PRINT` de 40 blocos (7Fh) e cobre a tela;
/// sem, só repete `GOTO`. Tokens da tabela do Philips Cassette BASIC 1.1
/// (`PRINT` A5h, `GOTO` 88h); o BASIC refaz os ponteiros de linha.
pub fn p2000t_cassette(paint: bool) -> Vec<u8> {
    let mut body = Vec::new();
    if paint {
        body.push(0xa5);
        body.push(b'"');
        body.extend([0x7f; 40]);
        body.extend(b"\";:");
    }
    body.push(0x88);
    body.extend(b"10");
    let mut program = vec![0x01, 0x01];
    program.extend(10u16.to_le_bytes());
    program.extend(body);
    program.extend([0, 0, 0]);
    let length = (program.len() as u16).to_le_bytes();
    let mut tape = vec![0; 256 + 1024];
    put(&mut tape, 48, &0x6547u16.to_le_bytes()); // endereço de transferência
    put(&mut tape, 50, &length); // tamanho do arquivo
    put(&mut tape, 52, &length); // tamanho do registro
    put(&mut tape, 54, b"TESTE   BAS");
    tape[65] = b'B';
    put(&mut tape, 256, &program);
    tape
}

/// Cartucho de 2 KiB do Channel F, visto em 0800h: 55h no primeiro byte e
/// o código a partir de 0802h. Com `paint`, o F8 percorre os 128×64 pixels
/// pelas portas de vídeo do FreeChaF (`video.c`: porta 1 é a cor, invertida
/// nos bits 7-6; portas 4 e 5, coluna e linha invertidas; porta 0 grava o
/// pixel com 60h e depois 40h) e pinta tudo com a cor 1. Sem `paint`, só
/// para. Desvios do F8 contam a partir do byte de deslocamento.
pub fn channelf_cart(paint: bool) -> Vec<u8> {
    let mut code = vec![0x1a]; // di
    if paint {
        code.extend([
            0x20, 0x80, 0xb1, // li 80h; outs 1 (cor 1)
            0x20, 0x40, 0x51, // li 40h; lr 1,a (64 linhas)
            0x20, 0x80, 0x50, // linha: li 80h; lr 0,a (128 colunas)
            0x40, 0x18, 0xb4, // coluna: lr a,0; com; outs 4
            0x41, 0x18, 0xb5, // lr a,1; com; outs 5
            0x20, 0x60, 0xb0, 0x20, 0x40, 0xb0, // grava o pixel
            0x30, 0x94, 0xf2, // ds 0; bnz coluna
            0x31, 0x94, 0xec, // ds 1; bnz linha
        ]);
    }
    code.extend([0x90, 0xff]); // br para si mesmo
    let mut cart = vec![0; 0x800];
    cart[0] = 0x55;
    put(&mut cart, 2, &code);
    cart
}

/// CRC-32 (IEEE 802.3, refletido), o mesmo do zlib e do `get_crc32` do
/// EmuSCV.
fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xedb8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

/// Cartucho `.cart` do EmuSCV (`src/vm/scv/memory.h` e `memory.cpp`):
/// cabeçalho de 32 bytes ("EmuSCV" 19 84 07 17, "CART", versão 1, um bloco
/// de 32 KiB de ROM em 8000h em todos os bancos e o CRC-32 dos 4 bancos de
/// 32 KiB) e os dados. A BIOS (upd7801g.s01, 0706h) só salta para 8001h se
/// 8000h valer 48h. Com `paint`, o uPD7801 põe o VDP no modo de blocos
/// (3400h = 03h) e enche a tela de texto (3000h–31FFh) com FFh, a cor 15;
/// sem, só para. Opcodes do disassembler do próprio core (`upd7801.cpp`).
pub fn scv_cart(paint: bool) -> Vec<u8> {
    let mut code = vec![0x48, 0x48, 0x24]; // marca; di
    if paint {
        code.extend([
            0x69, 0x03, 0x34, 0x00, 0x34, 0x3d, // mvi a,03h; lxi h,3400h; stax h+
            0x69, 0x00, 0x3d, 0x3d, 0x3d, // mvi a,0; stax h+ (3×)
            0x69, 0xff, 0x34, 0x00, 0x30, // mvi a,FFh; lxi h,3000h
            0x6a, 0x01, // mvi b,1 (2 × 256 bytes)
            0x6b, 0xff, 0x3d, 0x53, 0xfd, // mvi c,FFh; stax h+; dcr c; jr -3
            0x52, 0xf9, // dcr b; jr -7
        ]);
    }
    code.push(0xff); // jr para si mesmo
    let mut data = vec![0xff; 0x8000];
    put(&mut data, 0, &code);
    let crc = crc32(&data.repeat(4));
    let mut cart = b"EmuSCV\x19\x84\x07\x17CART\x01\x01".to_vec();
    cart.extend(0xf161u16.to_le_bytes()); // 32 KiB | ROM | bancos 0-3 | 8000h
    cart.extend([0; 10]);
    cart.extend(crc.to_le_bytes());
    cart.extend(data);
    cart
}

/// Código `.bin777` do PD777 no formato "raw order" (`romSetup.cpp`): 0F00h
/// bytes, palavras de 12 bits big-endian na ordem dos endereços. O PC do
/// uPD777 é um contador polinomial de 7 bits (`Registers.h`,
/// `nextPCAddress`: 0, 1, 3, 7...), então as instruções vão nesses
/// endereços. Com `tone`: `$20 => A1` (600h | K), `A1 => FLS` (308h) e
/// `JP $007` (800h | K), um tom de 15734/31 Hz no canal esquerdo
/// (`Sound.h`); sem, só NOPs. Codificações do `Decoder.h`.
pub fn pd777_code(tone: bool) -> Vec<u8> {
    let mut words = [0u16; 0x780];
    if tone {
        words[1] = 0x620;
        words[3] = 0x308;
        words[7] = 0x807;
    }
    words.iter().flat_map(|word| word.to_be_bytes()).collect()
}

/// Disco raw MODE2/2352 de uma faixa para o PlaydiaEmu: 200 setores de áudio
/// XA (submode 24h, Form 2 com áudio; coding 0, mono a 37800 Hz). Com
/// `tone`, os 18 grupos de cada setor têm filtro 0, range 0 e uma onda
/// quadrada de nibbles 7 e -7; sem, ficam em silêncio. Layout do
/// `docs/Game-File-Formats.md` e do `audio.rs` do PlaydiaEmu.
pub fn playdia_xa_disc(tone: bool) -> Vec<u8> {
    let bcd = |n: u32| (((n / 10) << 4) | (n % 10)) as u8;
    let mut disc = Vec::with_capacity(200 * 2352);
    for lba in 0..200u32 {
        let mut sector = vec![0u8; 2352];
        put(&mut sector, 1, &[0xff; 10]); // sync
        let address = lba + 150;
        put(
            &mut sector,
            12,
            &[
                bcd(address / 4500),
                bcd(address / 75 % 60),
                bcd(address % 75),
            ],
        );
        sector[15] = 2; // modo 2
        let subheader = [1, 0, 0x24, 0];
        put(&mut sector, 16, &subheader);
        put(&mut sector, 20, &subheader);
        if tone {
            for group in 0..18 {
                let base = 24 + group * 128;
                for row in 0..28 {
                    let level = if row < 14 { 0x77 } else { 0x99 };
                    put(&mut sector, base + 16 + row * 4, &[level; 4]);
                }
            }
        }
        disc.extend(sector);
    }
    disc
}

/// Cartucho PICO-8 em texto (`.p8`) cujo `_draw` limpa a tela com a cor
/// `color` da paleta (8 = vermelho, 0 = preto).
pub fn pico8_cart(color: u8) -> String {
    format!(
        "pico-8 cartridge // http://www.pico-8.com\nversion 16\n__lua__\nfunction _draw()\n cls({color})\nend\n"
    )
}

/// ROM do Tamagotchi P1 no formato do TamaLIBretro: 6144 palavras de 12
/// bits, dois bytes big-endian por palavra (`retro_load_game` em `main.c`).
/// No reset (banco 0, página 1, passo 0) o programa do E0C6S46 põe `XP` em
/// 0xE e grava `fill` em todas as posições das duas memórias de display
/// (0xE00 e 0xE80, 0x50 nibbles cada) com `LDPX MX`. Depois vêm zeros, que
/// são `JP 0x00` e voltam ao início. Codificações da tabela `ops` do
/// `cpu.c` do TamaLIB.
pub fn tamagotchi_rom(fill: u16) -> Vec<u8> {
    let mut words = vec![0u16; 6144];
    let mut program = vec![0xe0e, 0xe80, 0xb00]; // LD A,0xE; LD XP,A; LD X,0x00
    program.extend([0xe60 | fill; 0x50]); // LDPX MX,fill
    program.push(0xb80); // LD X,0x80
    program.extend([0xe60 | fill; 0x50]);
    words[0x100..0x100 + program.len()].copy_from_slice(&program);
    words.into_iter().flat_map(u16::to_be_bytes).collect()
}

/// História Z-machine versão 3 de 2 KiB: `lines` linhas de 60 letras "w"
/// (`print` + `new_line`) e `quit`. Tem a tabela de objetos com o objeto 1
/// ("sala") e a global 0 apontando para ele: a barra de status do
/// MojoZork lê esse objeto ao restaurar um save state, e um objeto 0 faz o
/// core chamar `die()` fora do `setjmp` e derrubar o processo.
pub fn z3_story(lines: usize) -> Vec<u8> {
    fn zstring(text: &str) -> Vec<u8> {
        // Alfabeto A0: a=6..z=31; 5 completa a última palavra.
        let mut codes: Vec<u16> = text.bytes().map(|c| u16::from(c - b'a') + 6).collect();
        while !codes.len().is_multiple_of(3) {
            codes.push(5);
        }
        let mut words: Vec<u16> = codes
            .chunks(3)
            .map(|c| (c[0] << 10) | (c[1] << 5) | c[2])
            .collect();
        *words.last_mut().unwrap() |= 0x8000;
        words.into_iter().flat_map(u16::to_be_bytes).collect()
    }
    let mut story = vec![0u8; 2048];
    let mut code = Vec::new();
    for _ in 0..lines {
        code.push(0xb2); // print
        code.extend(zstring(&"w".repeat(60)));
        code.push(0xbb); // new_line
    }
    code.push(0xba); // quit
    put(&mut story, 0x40, &code);
    put(&mut story, 0x500, &[0, 1]); // global 0 = objeto 1
                                     // Objeto 1 depois dos 31 padrões de propriedade: atributos, pai, irmão,
                                     // filho e o endereço da tabela de propriedades.
    put(&mut story, 0x600 + 62 + 7, &[0x06, 0x60]);
    let name = zstring("sala");
    story[0x660] = (name.len() / 2) as u8;
    put(&mut story, 0x661, &name);
    // Cabeçalho: versão, flags, release, high memory, PC inicial,
    // dicionário, objetos, globais, memória estática.
    for (offset, word) in [
        (2, 1u16),
        (4, 0x40),
        (6, 0x40),
        (8, 0x700),
        (10, 0x600),
        (12, 0x500),
        (14, 0x40),
        (0x18, 0x780),
        (0x1a, 1024),
    ] {
        put(&mut story, offset, &word.to_be_bytes());
    }
    story[0] = 3;
    put(&mut story, 0x12, b"261206");
    let checksum = story[0x40..]
        .iter()
        .fold(0u16, |sum, &b| sum.wrapping_add(u16::from(b)));
    put(&mut story, 0x1c, &checksum.to_be_bytes());
    story
}

/// Banco de dados Palm (PDB) vazio: cabeçalho de 78 bytes, tipo `DATA`,
/// criador `REEM` e lista de registros sem nenhum. O Mu instala, não
/// encontra aplicativo para abrir e fica no launcher do Palm OS.
pub fn palm_pdb() -> Vec<u8> {
    let mut pdb = vec![0u8; 80];
    put(&mut pdb, 0, b"ReEmuTeste");
    put(&mut pdb, 34, &[0, 1]); // versão
    put(&mut pdb, 36, &0xc000_0000u32.to_be_bytes()); // criação
    put(&mut pdb, 40, &0xc000_0000u32.to_be_bytes()); // modificação
    put(&mut pdb, 60, b"DATAREEM");
    pdb
}

/// CBE sintético. O programa Thumb pinta o pixel central e encerra via semihosting.
pub fn coolbar_program() -> Vec<u8> {
    let marker = [0xfe; 8];
    let mut code: Vec<_> = [0x4802u16, 0x4903, 0x8001, 0x2018, 0xdfab, 0x46c0]
        .into_iter()
        .flat_map(u16::to_le_bytes)
        .collect();
    let center = 0x0580_0420u32 + 2 * (200 * 240 + 120);
    code.extend(center.to_le_bytes());
    code.extend(0xf800u32.to_le_bytes());
    let checksum = code.as_chunks::<4>().0.iter().fold(0u32, |sum, word| {
        sum.wrapping_add(u32::from_le_bytes(*word))
    });

    let mut rom = Vec::new();
    for field in [0x0010_0000u32, 0x2000, 0x0010_1000, 0, 0] {
        rom.extend(marker);
        rom.extend(field.to_be_bytes());
    }
    rom.extend([0; 8]);
    for field in [code.len() as u32, checksum, 4, 0, 4, 0] {
        rom.extend(marker);
        rom.extend(field.to_be_bytes());
    }
    for segment in [code.as_slice(), &[0; 4], &[0; 4], &[0; 4]] {
        rom.extend(marker);
        rom.extend_from_slice(segment);
    }
    rom.extend(marker);
    rom
}

/// Programa DOS .COM de teste. Preenche a tela VGA com vermelho e toca no alto-falante do PC.
pub const DOS_COM: &[u8] = &[
    0xb8, 0x13, 0x00, 0xcd, 0x10, // MOV AX,13h; INT 10h
    0xb8, 0x00, 0xa0, 0x8e, 0xc0, // MOV AX,A000h; MOV ES,AX
    0x31, 0xff, 0xb9, 0x00, 0xfa, // XOR DI,DI; MOV CX,64000
    0xb0, 0x04, 0xfc, 0xf3, 0xaa, // MOV AL,4; CLD; REP STOSB
    0xb0, 0xb6, 0xe6, 0x43, // Configura o canal 2 do PIT.
    0xb0, 0x98, 0xe6, 0x42, 0xb0, 0x0a, 0xe6, 0x42, // Divisor de 2712 (aprox. 440 Hz).
    0xe4, 0x61, 0x0c, 0x03, 0xe6, 0x61, // Ativa o alto-falante.
    0xeb, 0xfe, // JMP $
];

/// Disquete de teste do BBC Micro com um arquivo DFS de inicialização automática.
pub fn bbc_micro_disk(double_sided: bool) -> Vec<u8> {
    const TRACK_BYTES: usize = 10 * 256;
    const TRACKS: usize = 80;
    const BOOT: &[u8] = b"MODE 2\rVDU 19,0,1,0,0,0\rSOUND 1,-15,100,200\r";

    let sides = if double_sided { 2 } else { 1 };
    let mut disk = vec![0; TRACKS * TRACK_BYTES * sides];
    // Catálogo DFS, com um arquivo $.!BOOT a partir do setor 2.
    disk[..16].copy_from_slice(b"REEMU   !BOOT  $");
    disk[256 + 5] = 8; // Uma entrada no catálogo.
    disk[256 + 6] = 0x33; // Boot *EXEC e bits superiores de 800 setores.
    disk[256 + 7] = 0x20;
    disk[256 + 12] = BOOT.len() as u8;
    disk[256 + 15] = 2;
    disk[512..512 + BOOT.len()].copy_from_slice(BOOT);
    if double_sided {
        // DSD intercala as trilhas. O lado 1 tem um catálogo DFS vazio.
        disk[TRACK_BYTES + 256 + 6] = 3;
        disk[TRACK_BYTES + 256 + 7] = 0x20;
    }
    disk
}

/// Disquete de teste do Apple II com um setor de boot próprio.
pub fn apple_ii_disk() -> Vec<u8> {
    // Setor inicial do Disk II: carrega uma página em $0800 e entra em $0801.
    const BOOT: &[u8] = &[
        0x01, // Um setor de boot.
        0xad, 0x50, 0xc0, 0xad, 0x52, 0xc0, 0xad, 0x54, 0xc0, 0xad, 0x56, 0xc0, // Lo-res.
        0xa2, 0x00, 0xa9, 0x11, // LDX #0; LDA #$11 (magenta).
        0x9d, 0x00, 0x04, 0x9d, 0x00, 0x05, 0x9d, 0x00, 0x06, 0x9d, 0x00, 0x07, // Vídeo.
        0xe8, 0xd0, 0xf1, // INX; BNE no início do preenchimento.
        0xad, 0x30, 0xc0, 0xa0, 0xd0, 0x88, 0xd0, 0xfd, 0x4c, 0x20, 0x08, // Alto-falante.
    ];
    let mut disk = vec![0; 35 * 16 * 256];
    disk[..BOOT.len()].copy_from_slice(BOOT);
    disk
}

/// Imagem `.p` de memória BASIC do ZX81 com um retângulo preto no centro.
pub fn zx81_program() -> Vec<u8> {
    const START: usize = 0x4009;
    const DISPLAY: usize = 0x407d;
    const VARIABLES: usize = DISPLAY + 1 + 24 * 33;
    const END: usize = VARIABLES + 1;
    let mut ram = vec![0; END - START];

    for (addr, ptr) in [
        (0x400c, DISPLAY),     // D_FILE
        (0x400e, DISPLAY + 1), // DF_CC
        (0x4010, VARIABLES),   // VARS
        (0x4014, END),         // E_LINE
        (0x401a, END),         // STKBOT
        (0x401c, END),         // STKEND
        (0x401f, 0x405d),      // MEM
        (0x4029, DISPLAY),     // NXTLIN
        (0x4034, 0xffff),      // FRAMES
        (0x4039, 0x1821),      // S_POSN
    ] {
        put(&mut ram, addr - START, &(ptr as u16).to_le_bytes());
    }
    ram[0x4022 - START] = 2; // DF_SZ
    ram[0x4028 - START] = 55; // MARGIN, PAL
    ram[0x403b - START] = 0x40; // CDFLAG, modo lento

    ram[DISPLAY - START] = 0x76;
    for (y, line) in ram[DISPLAY + 1 - START..VARIABLES - START]
        .chunks_exact_mut(33)
        .enumerate()
    {
        if (7..=17).contains(&y) {
            line[6..=25].fill(0x80); // Espaço invertido.
        }
        line[32] = 0x76; // HALT encerra a linha na memória de vídeo.
    }
    ram[VARIABLES - START] = 0x80;
    ram
}

/// Signetics 2650: toca um tom e muda a cor conforme a tecla 2 (RetroPad A).
pub const AMIARCADIA_BIN: &[u8] = &[
    0x04, 0x24, 0xCC, 0x18, 0xFD, // pitch
    0x04, 0x0F, 0xCC, 0x18, 0xFE, // volume e tom ligado
    0x0C, 0x19, 0x01, 0x44, 0x08, // lê a tecla 2
    0x50, 0x50, 0x50, 0x64, 0x02, // cor 2 ou 3
    0xCC, 0x19, 0xF9, 0x1F, 0x00, 0x0A, // escreve a cor e volta à leitura
];

/// Programa Elektor. Cabeçalho TVC com carga e entrada em $1000.
pub const AMIARCADIA_TVC: &[u8] = &[
    0x02, 0x10, 0x00, 0x10, 0x00, 0x04, 0x1C, 0xCC, 0x1F, 0xC6, // fundo vermelho
    0x04, 0x24, 0xCC, 0x1F, 0xC7, // pitch
    0x04, 0x04, 0xCC, 0x1E, 0x80, // tom ligado
    0x1F, 0x10, 0x00, // repete
];

/// Cartucho Mega Duck com tom contínuo e fundo cinza que escurece ao apertar B.
pub fn megaduck_program() -> Vec<u8> {
    let program = [
        0xf3, 0x31, 0xff, 0xdf, // Desliga interrupções e inicializa a pilha.
        0xaf, 0xe0, 0x10, // Desliga o LCD.
        0x21, 0x00, 0x80, 0x01, 0x00, 0x20, 0x16, 0x00, // VRAM e tamanho.
        0x7a, 0x22, 0x0b, 0x78, 0xb1, 0x20, 0xf9, // Zera a VRAM.
        0x3e, 0x55, 0xe0, 0x1b, 0x3e, 0xd0, 0xe0, 0x10, // Fundo cinza.
        0x3e, 0x80, 0xe0, 0x45, 0x3e, 0x77, 0xe0, 0x44, 0x3e, 0x11, 0xe0, 0x46, 0x3e, 0x80, 0xe0,
        0x22, 0x3e, 0xf0, 0xe0, 0x21, 0xaf, 0xe0, 0x23, 0x3e, 0x87, 0xe0,
        0x24, // Aciona o primeiro canal de áudio.
        0x3e, 0x10, 0xe0, 0x00, // Seleciona os botões.
        0xf0, 0x00, 0xf0, 0x00, 0xe6, 0x02, 0x20, 0xf8, // Espera B.
        0x3e, 0xff, 0xe0, 0x1b, 0x18, 0xf2, // Mantém a paleta escura.
    ];
    let mut rom = vec![0; 32 * 1024];
    put(&mut rom, 0, &program);
    rom
}

/// Programa VaporSpec. Liga o vídeo em vermelho e muda para branco ao apertar B.
pub fn vaporspec_program() -> Vec<u8> {
    let words: [u16; 17] = [
        0xb07f, // LRC r0, segmento de vídeo e entrada
        0xb111, // LRC r1, endereço dos controles de vídeo
        0xb201, // LRC r2, habilita o vídeo
        0xa201, // STR r2, r0, r1
        0xb110, // LRC r1, endereço da cor de fundo
        0xb2e0, // LRC r2, vermelho
        0xa201, // STR r2, r0, r1
        0xb300, // LRC r3, endereço do primeiro controle e segmento do salto
        0xb420, // LRC r4, máscara para o botão B no core libretro
        0xb50a, // LRC r5, instrução 10 (laço)
        0x9603, // LDR r6, r0, r3
        0xc664, // AND r6, r6, r4
        0x5663, // CMP r6, r6, r3
        0x8635, // JEQ r6, r3, r5
        0xb2ff, // LRC r2, branco
        0xa201, // STR r2, r0, r1
        0x0535, // JMP r3, r5
    ];
    std::iter::once(words.len() as u16)
        .chain(words)
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// Programa AVR próprio em Intel HEX. Acende o OLED por SPI e alterna PC6
/// para produzir um tom. Ao apertar B (PB4), apaga o OLED e silencia o som.
pub const ARDUBOY_HEX: &str = concat!(
    ":1000000007E004B901E105B904ED0AB904E80BB948\n",
    ":1000100000E50CBD0DE813D004E111D007EA0FD0C4\n",
    ":100020000FEA0DD000E407B9469A0FD046980DD0DC\n",
    ":100030001C99FACF00E007B906EA01D0FFCF0EBD48\n",
    ":100040001DB517FFFDCF1EB5089528E030E03A95A5\n",
    ":08005000F1F72A95D9F7089594\n",
    ":00000001FF\n",
);

/// Programa CHIP-8 que desenha um bloco no centro e aciona o temporizador de som.
pub const CHIP8_ROM: &[u8] = &[
    0x00, 0xe0, // Limpa a tela.
    0x60, 0x1c, 0x61, 0x0e, // Posição x=28, y=14 no modo 64×32.
    0xa2, 0x14, 0xd0, 0x15, // Desenha as cinco linhas do sprite em $214.
    0x62, 0x10, 0xf2, 0x18, // Toca por 16 ticks.
    0x12, 0x0e, // Permanece em $20E.
    0x00, 0x00, 0x00, 0x00, // Preenchimento até $214.
    0xff, 0xff, 0xff, 0xff, 0xff,
];

/// Cartucho Z80 de 8 KiB. A BIOS chama $4010, que escreve a cor de fundo no
/// VDP, produz um tom no PSG e estaciona o processador num loop.
pub fn msx_cartridge() -> Vec<u8> {
    let mut rom = vec![0; 8192];
    put(&mut rom, 0, b"AB\x10\x40");
    put(
        &mut rom,
        0x10,
        &[
            0xf3, 0x3e, 0x0d, 0xd3, 0x99, 0x3e, 0x87, 0xd3, 0x99, // VDP
            0xaf, 0xd3, 0xa0, 0x3e, 0x64, 0xd3, 0xa1, 0x3e, 0x07, 0xd3, 0xa0, // PSG
            0x3e, 0x3e, 0xd3, 0xa1, 0x3e, 0x08, 0xd3, 0xa0, 0x3e, 0x08, 0xd3, 0xa1, 0x18,
            0xfe, // JR $
        ],
    );
    rom
}

/// Disquete 2HD com setor de boot próprio. Exibe magenta após o IPL carregar
/// o programa e habilitar a primeira camada gráfica.
pub fn x68000_media() -> (Vec<u8>, Vec<u8>) {
    let mut xdf = vec![0; 77 * 2 * 8 * 1024];
    put(&mut xdf, 0, &[0x60, 0x1e]); // BRA.S para o código no offset 32
    put(&mut xdf, 2, b"REEMUX68");
    let mut pos = 32;
    for (address, value) in [
        (0xe82400u32, 0u16), // modo gráfico de 16 cores
        (0xe82500, 0x02e4),  // ordem das páginas
        (0xe82600, 1),       // habilita a página gráfica 0
        (0xe82002, 0x07fe),  // magenta na entrada 1 da paleta
    ] {
        put(&mut xdf, pos, &[0x33, 0xfc]); // MOVE.W #valor, endereço.l
        put(&mut xdf, pos + 2, &value.to_be_bytes());
        put(&mut xdf, pos + 4, &address.to_be_bytes());
        pos += 8;
    }
    #[rustfmt::skip]
    let fill_page = [
        0x20, 0x7c, 0x00, 0xc0, 0x00, 0x00, // MOVEA.L #$C00000,A0
        0x30, 0xfc, 0x00, 0x01,             // MOVE.W  #1,(A0)+
        0xb1, 0xfc, 0x00, 0xc8, 0x00, 0x00, // CMPA.L  #$C80000,A0
        0x66, 0xf4,                         // BNE.S   para o MOVE.W
        0x60, 0xfe,                         // BRA.S   para si mesmo
    ];
    put(&mut xdf, pos, &fill_page);

    let mut dim = vec![0; 256];
    dim[1..=154].fill(1); // 77 cilindros, duas trilhas por cilindro
    dim.extend_from_slice(&xdf);
    (xdf, dim)
}

/// Disquete Atari ST de 720 KiB. O código do setor de boot pinta a paleta 0
/// de magenta, para distinguir o boot do disquete da tela inicial do firmware.
pub fn atari_st_media() -> Vec<u8> {
    const SECTOR_SIZE: usize = 512;
    let mut disk = vec![0; 720 * 1024];
    put(&mut disk, 0, &[0x60, 0x1c]); // BRA.S para o código no offset 30
    put(&mut disk, 2, b"REEMU ");
    put(
        &mut disk,
        11,
        &[0, 2, 2, 1, 0, 2, 112, 0, 0xa0, 5, 0xf9, 3, 0, 9, 0, 2, 0],
    ); // BPB FAT12, 80 cilindros, 2 lados e 9 setores por trilha
    put(
        &mut disk,
        30,
        &[0x31, 0xfc, 0x07, 0x07, 0x82, 0x40, 0x60, 0xfe],
    );
    for sector in [1, 4] {
        put(&mut disk, sector * SECTOR_SIZE, &[0xf9, 0xff, 0xff]);
    }
    let checksum = disk[..SECTOR_SIZE - 2]
        .chunks_exact(2)
        .map(|word| u16::from_be_bytes([word[0], word[1]]))
        .fold(0u16, u16::wrapping_add);
    put(
        &mut disk,
        SECTOR_SIZE - 2,
        &0x1234u16.wrapping_sub(checksum).to_be_bytes(),
    );
    disk
}

/// NES, iNES mapeador 0: 16 KiB de PRG em $C000 + 8 KiB de CHR zerado.
/// Pinta o fundo ($3F00) de azul-claro e liga o fundo no PPUMASK.
#[rustfmt::skip]
const NES_TEST_PROGRAM: &[u8] = &[
        0x78,             // $C000 SEI
        0xD8,             //       CLD
        0xA9, 0x00,       //       LDA #$00
        0x8D, 0x01, 0x20, //       STA $2001   ; renderização desligada
        0xAD, 0x02, 0x20, //       LDA $2002   ; zera o latch de endereço
        0xA9, 0x3F,       //       LDA #$3F
        0x8D, 0x06, 0x20, //       STA $2006
        0xA9, 0x00,       //       LDA #$00
        0x8D, 0x06, 0x20, //       STA $2006   ; PPUADDR = $3F00
        0xA9, 0x21,       //       LDA #$21    ; azul-claro
        0x8D, 0x07, 0x20, //       STA $2007
        0xA9, 0x08,       //       LDA #$08
        0x8D, 0x01, 0x20, //       STA $2001   ; mostra o fundo
        0x4C, 0x1E, 0xC0, // $C01E JMP $C01E
        0x40,             // $C021 RTI (NMI/IRQ)
];

fn nes() -> Vec<u8> {
    let mut prg = vec![0u8; 16 * 1024];
    put(&mut prg, 0, NES_TEST_PROGRAM);
    // vetores: NMI, RESET, IRQ
    put(&mut prg, 0x3FFA, &[0x21, 0xC0, 0x00, 0xC0, 0x21, 0xC0]);
    let mut rom = vec![b'N', b'E', b'S', 0x1A, 1, 1, 0, 0];
    rom.resize(16, 0);
    rom.extend(prg);
    rom.extend(vec![0u8; 8 * 1024]);
    rom
}

/// Disco FDS vazio e firmware de teste que pinta o mesmo fundo azul do NES.
pub fn fds_media() -> (Vec<u8>, Vec<u8>) {
    let mut disk = vec![0; 16 + 65_500];
    put(&mut disk, 0, b"FDS\x1A\x01");
    put(&mut disk, 16, b"\x01*NINTENDO-HVC*");
    disk[16 + 56] = 0x02; // marcador do bloco de contagem de arquivos

    let mut firmware = vec![0; 8192];
    put(&mut firmware, 0, NES_TEST_PROGRAM);
    firmware[NES_TEST_PROGRAM.len() - 2] = 0xE0; // JMP no banco $E000
    put(&mut firmware, 0x1FFA, &[0x21, 0xE0, 0x00, 0xE0, 0x21, 0xE0]);
    (disk, firmware)
}

/// SNES LoROM, 128 KiB (código no banco $00:8000). Cor 0 do CGRAM =
/// vermelho, tela ligada em brilho máximo. 128 KiB e não 32: o Snes9x 2010
/// recusa ROM menor ("ROM is corrupt or invalid", testado com 32 e 64).
fn snes() -> Vec<u8> {
    let mut rom = vec![0u8; 128 * 1024];
    #[rustfmt::skip]
    let code: &[u8] = &[
        0x78,             // $8000 SEI
        0x18,             //       CLC
        0xFB,             //       XCE          ; modo nativo
        0xE2, 0x20,       //       SEP #$20     ; A de 8 bits
        0xA9, 0x8F,       //       LDA #$8F
        0x8D, 0x00, 0x21, //       STA $2100    ; forced blank
        0x9C, 0x00, 0x42, //       STZ $4200    ; desliga NMI/IRQ
        0x9C, 0x0C, 0x42, //       STZ $420C    ; desliga HDMA
        0x9C, 0x2C, 0x21, //       STZ $212C    ; desliga camadas na tela principal
        0x9C, 0x2D, 0x21, //       STZ $212D    ; desliga camadas na subtela
        0x9C, 0x30, 0x21, //       STZ $2130    ; sem recorte por janela
        0x9C, 0x31, 0x21, //       STZ $2131    ; sem mistura de cores
        0x9C, 0x33, 0x21, //       STZ $2133    ; vídeo sem entrelaçamento
        0x9C, 0x21, 0x21, //       STZ $2121    ; CGADD = 0
        0xA9, 0x1F,       //       LDA #$1F     ; BGR555 vermelho
        0x8D, 0x22, 0x21, //       STA $2122
        0x9C, 0x22, 0x21, //       STZ $2122
        0xA9, 0x0F,       //       LDA #$0F
        0x8D, 0x00, 0x21, //       STA $2100    ; tela ligada, brilho 15
        0x80, 0xFE,       //       BRA *
        0x40,             //       RTI
    ];
    put(&mut rom, 0, code);
    let h = 0x7FC0;
    put(&mut rom, h, b"REEMU SMOKE TEST     "); // título, 21 bytes
    rom[h + 0x15] = 0x20; // LoROM
    rom[h + 0x16] = 0x00; // só ROM
    rom[h + 0x17] = 0x07; // 128 KiB (1 << 7 KiB)
    rom[h + 0x19] = 0x01; // América do Norte

    // Vetores nativos ($FFE4..) e de emulação ($FFF4..) → RTI; reset → $8000.
    let rti = (0x8000 + code.len() as u16 - 1).to_le_bytes();
    for v in (0x7FE4..0x7FFC).step_by(2) {
        put(&mut rom, v, &rti);
    }
    put(&mut rom, 0x7FFC, &[0x00, 0x80]);
    put(&mut rom, 0x7FFE, &rti);
    // checksum: soma dos bytes com complemento/checksum = FFFF/0000
    put(&mut rom, h + 0x1C, &[0xFF, 0xFF, 0x00, 0x00]);
    let sum = rom.iter().fold(0u16, |a, &b| a.wrapping_add(u16::from(b)));
    put(&mut rom, h + 0x1C, &(!sum).to_le_bytes());
    put(&mut rom, h + 0x1E, &sum.to_le_bytes());
    rom
}

/// Game Boy, 32 KiB sem mapeador. A tela já liga depois do boot com o mapa
/// de fundo zerado (branco); o código só fica parado.
fn gb() -> Vec<u8> {
    let mut rom = vec![0u8; 32 * 1024];
    put(&mut rom, 0x100, &[0x00, 0xC3, 0x50, 0x01]); // NOP; JP $0150
    put(&mut rom, 0x134, b"REEMUSMOKE");
    rom[0x143] = 0x00; // só DMG
    rom[0x147] = 0x00; // ROM sem mapeador
    rom[0x148] = 0x00; // 32 KiB
    rom[0x149] = 0x00; // sem RAM
    let chk = rom[0x134..=0x14C]
        .iter()
        .fold(0u8, |x, &b| x.wrapping_sub(b).wrapping_sub(1));
    rom[0x14D] = chk;
    put(&mut rom, 0x150, &[0xF3, 0x18, 0xFE]); // DI; JR -2
    rom
}

/// Cartucho GB com a marcação SGB e um firmware SGB2 sintético que pinta
/// o fundo de vermelho. Assim a fumaça distingue SGB de um fallback para GB.
pub fn sgb2_media() -> (Vec<u8>, Vec<u8>) {
    let mut cart = gb();
    cart[0x146] = 0x03; // compatível com Super Game Boy
    cart[0x14B] = 0x33; // usa o novo código de licença
    cart[0x14D] = cart[0x134..=0x14C]
        .iter()
        .fold(0u8, |x, &b| x.wrapping_sub(b).wrapping_sub(1));

    let mut firmware = snes();
    firmware.resize(512 * 1024, 0);
    let header = 0x7FC0;
    firmware[header + 0x16] = 0xE3; // coprocessador Super Game Boy
    firmware[header + 0x17] = 0x09; // 512 KiB
    put(&mut firmware, header + 0x1C, &[0xFF, 0xFF, 0, 0]);
    let sum = firmware
        .iter()
        .fold(0u16, |sum, &b| sum.wrapping_add(u16::from(b)));
    put(&mut firmware, header + 0x1C, &(!sum).to_le_bytes());
    put(&mut firmware, header + 0x1E, &sum.to_le_bytes());
    (cart, firmware)
}

/// GBA: salto pro código em $C0, que pinta a cor 0 da paleta (fundo) de
/// vermelho e zera o DISPCNT (modo 0, sem camadas, sem forced blank).
fn gba() -> Vec<u8> {
    let mut rom = vec![0u8; 0x200];
    put(&mut rom, 0x00, &0xEA00_002Eu32.to_le_bytes()); // B $C0
    put(&mut rom, 0xA0, b"REEMUSMOKE\0\0"); // título, 12 bytes
    put(&mut rom, 0xAC, b"RSMK00");
    rom[0xB2] = 0x96; // valor fixo
    let chk = rom[0xA0..=0xBC]
        .iter()
        .fold(0u8, |a, &b| a.wrapping_sub(b))
        .wrapping_sub(0x19);
    rom[0xBD] = chk;
    #[rustfmt::skip]
    let code: [u32; 7] = [
        0xE3A0_0405, // MOV  r0, #0x05000000  ; paleta
        0xE3A0_101F, // MOV  r1, #0x1F        ; vermelho
        0xE1C0_10B0, // STRH r1, [r0]
        0xE3A0_0301, // MOV  r0, #0x04000000  ; DISPCNT
        0xE3A0_1000, // MOV  r1, #0
        0xE1C0_10B0, // STRH r1, [r0]
        0xEAFF_FFFE, // B    .
    ];
    for (i, w) in code.iter().enumerate() {
        put(&mut rom, 0xC0 + i * 4, &w.to_le_bytes());
    }
    rom
}

/// Mega Drive (68000, big-endian), 128 KiB. Cor 0 do CRAM = vermelho e
/// display ligado (reg 1 = $44). Sem TMSS (os cores só exigem com BIOS).
fn mega_drive() -> Vec<u8> {
    let mut rom = vec![0u8; 128 * 1024];
    put(&mut rom, 0, &0x00FF_FE00u32.to_be_bytes()); // SP inicial
    put(&mut rom, 4, &0x0000_0200u32.to_be_bytes()); // PC inicial
    for v in (8..0x100).step_by(4) {
        put(&mut rom, v, &0x0000_021Cu32.to_be_bytes()); // exceções → RTE
    }
    put(&mut rom, 0x100, b"SEGA MEGA DRIVE ");
    put(&mut rom, 0x150, b"REEMU SMOKE TEST");
    put(&mut rom, 0x1A0, &0u32.to_be_bytes());
    let end = (rom.len() as u32) - 1;
    put(&mut rom, 0x1A4, &end.to_be_bytes());
    put(&mut rom, 0x1F0, b"JUE");
    #[rustfmt::skip]
    let code: &[u8] = &[
        0x23, 0xFC, 0xC0, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x04, // MOVE.L #$C0000000,$C00004 ; CRAM 0
        0x33, 0xFC, 0x00, 0x0E, 0x00, 0xC0, 0x00, 0x00,             // MOVE.W #$000E,$C00000     ; vermelho
        0x33, 0xFC, 0x81, 0x44, 0x00, 0xC0, 0x00, 0x04,             // MOVE.W #$8144,$C00004     ; display on
        0x60, 0xFE,                                                 // BRA.S *
        0x4E, 0x73,                                                 // $21C RTE
    ];
    put(&mut rom, 0x200, code);
    let sum = rom[0x200..].chunks_exact(2).fold(0u16, |a, w| {
        a.wrapping_add(u16::from_be_bytes([w[0], w[1]]))
    });
    put(&mut rom, 0x18E, &sum.to_be_bytes());
    rom
}

/// Master System (Z80), 32 KiB. Modo 4, cor de fundo = entrada 16 do CRAM
/// (reg 7 = 0) pintada de vermelho, display ligado.
fn master_system() -> Vec<u8> {
    let mut rom = vec![0u8; 32 * 1024];
    #[rustfmt::skip]
    let code: &[u8] = &[
        0xF3,                               // DI
        0x3E, 0x04, 0xD3, 0xBF, 0x3E, 0x80, 0xD3, 0xBF, // reg 0 = $04 (modo 4)
        0x3E, 0x00, 0xD3, 0xBF, 0x3E, 0x87, 0xD3, 0xBF, // reg 7 = 0 (fundo = cor 16)
        0x3E, 0x10, 0xD3, 0xBF, 0x3E, 0xC0, 0xD3, 0xBF, // endereço CRAM 16
        0x3E, 0x03, 0xD3, 0xBE,             // vermelho
        0x3E, 0x40, 0xD3, 0xBF, 0x3E, 0x81, 0xD3, 0xBF, // reg 1 = $40 (display on)
        0x18, 0xFE,                         // JR $
    ];
    put(&mut rom, 0, code);
    put(&mut rom, 0x66, &[0xED, 0x45]); // NMI (botão pause): RETN
    put(&mut rom, 0x7FF0, b"TMR SEGA");
    rom[0x7FFF] = 0x4C; // SMS export, 32 KiB
    rom
}

/// PC Engine (HuC6280), HuCard de 8 KiB mapeado em $E000 no reset. Cor 0
/// do VCE = azul.
fn pc_engine() -> Vec<u8> {
    let mut rom = vec![0u8; 8 * 1024];
    #[rustfmt::skip]
    let code: &[u8] = &[
        0x78,             // $E000 SEI
        0xD8,             //       CLD
        0xA9, 0xFF,       //       LDA #$FF
        0x53, 0x01,       //       TAM #$01   ; MPR0 = página de E/S
        0xA9, 0x00,       //       LDA #$00
        0x8D, 0x02, 0x04, //       STA $0402  ; endereço da cor no VCE
        0x8D, 0x03, 0x04, //       STA $0403
        0xA9, 0x07,       //       LDA #$07   ; azul (GRB 3-3-3)
        0x8D, 0x04, 0x04, //       STA $0404
        0xA9, 0x00,       //       LDA #$00
        0x8D, 0x05, 0x04, //       STA $0405
        0x80, 0xFE,       // $E018 BRA $E018
        0x40,             // $E01A RTI
    ];
    put(&mut rom, 0, code);
    // vetores IRQ2, IRQ1, TIMER, NMI → RTI; RESET → $E000
    for v in (0x1FF6..0x1FFE).step_by(2) {
        put(&mut rom, v, &[0x1A, 0xE0]);
    }
    put(&mut rom, 0x1FFE, &[0x00, 0xE0]);
    rom
}

/// Atari 2600, 4 KiB em $F000. Fundo vermelho (COLUBK) e quadros com VSYNC
/// de verdade (3 linhas) + 255 linhas.
fn atari2600() -> Vec<u8> {
    let mut rom = vec![0u8; 4 * 1024];
    #[rustfmt::skip]
    let code: &[u8] = &[
        0x78,             // $F000 SEI
        0xD8,             //       CLD
        0xA2, 0xFF,       //       LDX #$FF
        0x9A,             //       TXS
        0xA9, 0x44,       //       LDA #$44
        0x85, 0x09,       //       STA COLUBK ; fundo vermelho
        0xA9, 0x02,       // $F009 LDA #$02   ; quadro:
        0x85, 0x00,       //       STA VSYNC
        0x85, 0x02,       //       STA WSYNC
        0x85, 0x02,       //       STA WSYNC
        0x85, 0x02,       //       STA WSYNC
        0xA9, 0x00,       //       LDA #$00
        0x85, 0x00,       //       STA VSYNC
        0xA2, 0xFF,       //       LDX #$FF
        0x85, 0x02,       // $F019 STA WSYNC  ; linha:
        0xCA,             //       DEX
        0xD0, 0xFB,       //       BNE linha
        0x4C, 0x09, 0xF0, //       JMP quadro
    ];
    put(&mut rom, 0, code);
    put(&mut rom, 0xFFC, &[0x00, 0xF0, 0x00, 0xF0]); // RESET, IRQ
    rom
}

pub(crate) const DIRKSIMPLE_LUA: &str = r#"
local started = false
local action = false

function DirkSimple.tick(_, _, inputs)
    if not started then
        started = true
        DirkSimple.start_clip(0)
    end
    if inputs.pressed.action then
        action = true
    end
    if action then
        DirkSimple.clear_screen(32, 240, 52)
    end
end

function DirkSimple.serialize()
    return { action }
end

function DirkSimple.unserialize(saved)
    action = saved[1]
    return true
end
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_from_catalog_systems() {
        assert_eq!(RomKind::for_systems("NES / Famicom"), Some(RomKind::Nes));
        assert_eq!(
            RomKind::for_systems("Nintendo SNES / SFC"),
            Some(RomKind::Snes)
        );
        assert_eq!(RomKind::for_systems("Super Nintendo"), Some(RomKind::Snes));
        assert_eq!(
            RomKind::for_systems("Game Boy Advance / GB / GBC"),
            Some(RomKind::Gba)
        );
        assert_eq!(RomKind::for_systems("Game Boy / Color"), Some(RomKind::Gb));
        assert_eq!(RomKind::for_systems("Sega MD/CD"), Some(RomKind::MegaDrive));
        assert_eq!(
            RomKind::for_systems("Mega Drive / Genesis"),
            Some(RomKind::MegaDrive)
        );
        assert_eq!(
            RomKind::for_systems("Sega MS/GG"),
            Some(RomKind::MasterSystem)
        );
        assert_eq!(
            RomKind::for_systems("NEC PC Engine / SuperGrafx / CD"),
            Some(RomKind::PcEngine)
        );
        assert_eq!(RomKind::for_systems("Atari 2600"), Some(RomKind::Atari2600));
        assert_eq!(RomKind::for_systems("PlayStation"), None);
    }

    #[test]
    fn headers_and_checksums() {
        let nes = RomKind::Nes.build();
        assert_eq!(&nes[..4], b"NES\x1A");
        assert_eq!(nes.len(), 16 + 16 * 1024 + 8 * 1024);
        // reset → $C000
        assert_eq!(&nes[16 + 0x3FFC..16 + 0x3FFE], &[0x00, 0xC0]);

        let snes = RomKind::Snes.build();
        let chk = u16::from_le_bytes([snes[0x7FDE], snes[0x7FDF]]);
        let cmp = u16::from_le_bytes([snes[0x7FDC], snes[0x7FDD]]);
        assert_eq!(chk ^ cmp, 0xFFFF);
        let sum = snes.iter().fold(0u16, |a, &b| a.wrapping_add(u16::from(b)));
        assert_eq!(sum, chk, "a soma com o checksum gravado continua igual");

        let gb = RomKind::Gb.build();
        let x = gb[0x134..=0x14C]
            .iter()
            .fold(0u8, |x, &b| x.wrapping_sub(b).wrapping_sub(1));
        assert_eq!(gb[0x14D], x);

        let gba = RomKind::Gba.build();
        let s = gba[0xA0..=0xBD].iter().fold(0u8, |a, &b| a.wrapping_add(b));
        assert_eq!(s.wrapping_add(0x19), 0, "complemento do cabeçalho GBA");

        let md = RomKind::MegaDrive.build();
        assert_eq!(&md[0x100..0x110], b"SEGA MEGA DRIVE ");

        let pce = RomKind::PcEngine.build();
        assert_eq!(&pce[0x1FFE..], &[0x00, 0xE0]);
        let a26 = RomKind::Atari2600.build();
        assert_eq!(a26.len(), 4096);
    }

    #[test]
    fn console_media_match_the_files_the_cores_ran() {
        // CRC que o EmuSCV 0.15 calculou e gravou no cartucho de teste.
        let scv = scv_cart(true);
        assert_eq!(scv.len(), 32 + 0x8000);
        assert_eq!(&scv[28..32], &0x78d6_22a1u32.to_le_bytes());
        assert_eq!(&scv[32..34], &[0x48, 0x48]);
        assert_eq!(crc32(b"123456789"), 0xcbf4_3926);

        let chf = channelf_cart(true);
        assert_eq!(chf.len(), 0x800);
        assert_eq!(
            &chf[..0x20],
            &[
                0x55, 0x00, 0x1a, 0x20, 0x80, 0xb1, 0x20, 0x40, 0x51, 0x20, 0x80, 0x50, 0x40, 0x18,
                0xb4, 0x41, 0x18, 0xb5, 0x20, 0x60, 0xb0, 0x20, 0x40, 0xb0, 0x30, 0x94, 0xf2, 0x31,
                0x94, 0xec, 0x90, 0xff,
            ]
        );

        let pd777 = pd777_code(true);
        assert_eq!(pd777.len(), 0xf00);
        assert_eq!(&pd777[2..4], &[0x06, 0x20]);
        assert_eq!(&pd777[6..8], &[0x03, 0x08]);
        assert_eq!(&pd777[14..16], &[0x08, 0x07]);

        let disc = playdia_xa_disc(true);
        assert_eq!(disc.len(), 200 * 2352);
        assert_eq!(&disc[12..19], &[0x00, 0x02, 0x00, 0x02, 0x01, 0x00, 0x24]);
    }

    #[test]
    fn handheld_media_match_the_files_the_cores_ran() {
        let tama = tamagotchi_rom(0xf);
        assert_eq!(tama.len(), 12288);
        assert_eq!(
            &tama[0x200..0x208],
            &[0x0e, 0x0e, 0x0e, 0x80, 0x0b, 0x00, 0x0e, 0x6f]
        );
        assert_eq!(&tama[0x200 + 2 * 0x53..0x200 + 2 * 0x54], &[0x0b, 0x80]);

        // Checksums das histórias que o MojoZork 0.3 rodou (12 linhas e 0).
        let story = z3_story(12);
        assert_eq!(story.len(), 2048);
        assert_eq!(&story[0x1c..0x1e], &[0x18, 0xbd]);
        assert_eq!(&z3_story(0)[0x1c..0x1e], &[0x03, 0x91]);
        assert_eq!(&story[0x40..0x43], &[0xb2, 0x73, 0x9c]);

        let pdb = palm_pdb();
        assert_eq!(pdb.len(), 80);
        assert_eq!(&pdb[60..68], b"DATAREEM");
        assert!(pico8_cart(8).contains("cls(8)"));
    }
}

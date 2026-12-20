//! Importação de um pacote de decoração (bezels) e resolução em runtime.
//! O scan puro fica em `library_scan::scan_decoration_pack`; aqui a gente
//! mapeia os stems de ROM pra `rom_id` (contra o banco) e persiste.

use std::path::Path;

use domain::decoration::{
    DecorationAssignment, DecorationPack, DecorationPackSource, DecorationStore,
};
use domain::library::RomRepository;
use domain::shader_chain::AssignmentScope;
use library_scan::{scan_decoration_pack, DecoScope};

/// Importa o pacote em `path` → `decoration_packs` + `decoration_assignments`.
/// Devolve quantas atribuições foram gravadas.
pub async fn import_pack(pool: &db::Db, path: &Path) -> Result<usize, String> {
    import(pool, path, false).await
}

pub async fn import_downloaded_pack(pool: &db::Db, path: &Path) -> Result<usize, String> {
    import(pool, path, true).await
}

async fn import(pool: &db::Db, path: &Path, downloaded: bool) -> Result<usize, String> {
    if !path.is_dir() {
        return Err("escolha a pasta do pacote de bezels".into());
    }
    let scanned = scan_decoration_pack(path);
    log::info!(
        "decoração: {} imagem(ns) reconhecida(s) em {}",
        scanned.len(),
        path.display()
    );
    if scanned.is_empty() {
        return Err(format!(
            "nenhum .png de bezel reconhecido em '{}' (nem em subpastas) — \
             aponte a pasta raiz do pacote",
            path.display()
        ));
    }

    let roms = db::RomsRepo::new(pool.clone())
        .list()
        .await
        .map_err(|e| e.to_string())?;
    // stem minúsculo → ROMs com o mesmo nome de arquivo
    let mut by_stem: std::collections::HashMap<String, Vec<&domain::library::Rom>> =
        std::collections::HashMap::new();
    for r in &roms {
        if let Some(stem) = Path::new(&r.file_path).file_stem().and_then(|s| s.to_str()) {
            by_stem.entry(stem.to_lowercase()).or_default().push(r);
        }
    }
    // casa um bezel de jogo → rom_id(s). Devolve TODAS as linhas de ROM que
    // batem (a biblioteca costuma ter o mesmo jogo duplicado — dois pontos de
    // montagem do mesmo drive, cópias em pastas diferentes — e o launcher pode
    // abrir qualquer uma delas; se só a 1ª recebe bezel, o jogo abre "sem
    // decoração"). Sistema conhecido pela pasta ⇒ exige bater; desconhecido ⇒
    // aceita se todos os candidatos forem do mesmo sistema.
    let match_roms = |system: &Option<String>, stem: &str, variant: Option<&str>| -> Vec<String> {
        let Some(cands) = by_stem.get(&stem.to_lowercase()) else {
            return Vec::new();
        };
        match system {
            Some(sys) => cands
                .iter()
                .filter(|r| r.system_id == *sys && (variant.is_none() || rom_variant(r) == variant))
                .map(|r| r.id.clone())
                .collect(),
            None => {
                let same_sys = cands.iter().all(|r| r.system_id == cands[0].system_id);
                if same_sys {
                    cands.iter().map(|r| r.id.clone()).collect()
                } else {
                    Vec::new() // ambíguo (mesmo nome em sistemas diferentes)
                }
            }
        }
    };

    let pack_id = format!("pack:{}", path.display());
    let pack_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("bezels")
        .to_string();

    let mut assignments = Vec::new();
    let mut variant_defaults = Vec::new();
    let mut game_bezels_matched = 0usize;
    let mut entries: Vec<_> = scanned
        .iter()
        .filter_map(|d| {
            if downloaded {
                let relative = d.asset_path.strip_prefix(path).ok()?;
                let (pack, scope) = crate::bezel_pack::downloaded_scope(relative)?;
                Some((Some(pack), scope, d))
            } else {
                Some((None, d.scope.clone(), d))
            }
        })
        .collect();
    // Arte de variantes identificáveis ganha no jogo. O padrão do sistema
    // canônico ganha de outras edições que compartilham o mesmo ID.
    entries.sort_by_key(|(pack, scope, _)| match pack {
        Some(pack) if crate::bezel_pack::overlay_variant(pack).is_some() => 0,
        Some(pack)
            if matches!(scope, DecoScope::System(_))
                && crate::bezel_pack::overlay_system(pack) != *pack =>
        {
            2
        }
        _ => 1,
    });
    for (pack, scope, d) in entries {
        let variant = pack.and_then(crate::bezel_pack::overlay_variant);
        let asset_path = d.asset_path.display().to_string();
        match &scope {
            DecoScope::Default => assignments.push(DecorationAssignment {
                scope: AssignmentScope::Default,
                system_id: None,
                rom_id: None,
                pack_id: pack_id.clone(),
                asset_path,
            }),
            DecoScope::System(sys) if variant.is_some() => {
                variant_defaults.push((variant, sys.clone(), asset_path));
            }
            DecoScope::System(sys) => assignments.push(DecorationAssignment {
                scope: AssignmentScope::System,
                system_id: Some(sys.clone()),
                rom_id: None,
                pack_id: pack_id.clone(),
                asset_path,
            }),
            DecoScope::Rom { system, stem } => {
                let ids = match_roms(system, stem, variant);
                if ids.is_empty() {
                    continue; // nenhuma ROM correspondente na biblioteca
                }
                game_bezels_matched += 1;
                for rom_id in ids {
                    assignments.push(DecorationAssignment {
                        scope: AssignmentScope::Rom,
                        system_id: None,
                        rom_id: Some(rom_id),
                        pack_id: pack_id.clone(),
                        asset_path: asset_path.clone(),
                    });
                }
            }
        }
    }
    for (variant, system, asset_path) in variant_defaults {
        assignments.extend(
            roms.iter()
                .filter(|rom| rom.system_id == system && rom_variant(rom) == variant)
                .map(|rom| DecorationAssignment {
                    scope: AssignmentScope::Rom,
                    system_id: None,
                    rom_id: Some(rom.id.clone()),
                    pack_id: pack_id.clone(),
                    asset_path: asset_path.clone(),
                }),
        );
    }

    // Packs grandes cobrem o mesmo jogo em várias pastas — só a 1ª atribuição
    // de cada alvo conta (os índices únicos por escopo exigem isso).
    let mut seen = std::collections::HashSet::new();
    assignments.retain(|a| {
        let key = match a.scope {
            AssignmentScope::Default => "default".to_string(),
            AssignmentScope::System => format!("s:{}", a.system_id.as_deref().unwrap_or("")),
            AssignmentScope::Rom => format!("r:{}", a.rom_id.as_deref().unwrap_or("")),
        };
        seen.insert(key)
    });

    let (n_def, n_sys, n_rom) = assignments
        .iter()
        .fold((0, 0, 0), |(d, s, r), a| match a.scope {
            AssignmentScope::Default => (d + 1, s, r),
            AssignmentScope::System => (d, s + 1, r),
            AssignmentScope::Rom => (d, s, r + 1),
        });
    log::info!(
        "decoração: {} atribuição(ões) — {n_def} default, {n_sys} sistema, {n_rom} jogo \
         ({game_bezels_matched} bezel(s) de jogo casaram, duplicatas da biblioteca incluídas)",
        assignments.len()
    );
    if assignments.is_empty() {
        if downloaded {
            return Ok(0);
        }
        return Err(format!(
            "{} imagem(ns) encontrada(s), mas nenhuma casou com um jogo/sistema da biblioteca \
             (nomes de arquivo têm que bater com as ROMs)",
            scanned.len()
        ));
    }

    let sc = db::DecorationRepo::new(pool.clone());
    sc.upsert_pack(&DecorationPack {
        id: pack_id.clone(),
        name: pack_name,
        source: DecorationPackSource::UserImported,
        base_path: path.display().to_string(),
    })
    .await
    .map_err(|e| e.to_string())?;
    sc.replace_assignments(&pack_id, &assignments)
        .await
        .map_err(|e| e.to_string())?;

    let persisted = sc.count_assignments().await.unwrap_or(-1);
    log::info!("decoração: {persisted} atribuição(ões) no banco após import");

    Ok(assignments.len())
}

fn rom_variant(rom: &domain::library::Rom) -> Option<&'static str> {
    let path = Path::new(&rom.file_path);
    let extension = rom
        .ident_name
        .as_deref()
        .and_then(|name| Path::new(name).extension())
        .or_else(|| path.extension())
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    library_scan::library_system_variant(&rom.system_id, path, &extension)
}

/// Textura de preset de shader → `(rgba8, w, h)`: JPEG (`.jpg`/`.jpeg`, como
/// as molduras do `bezel/scanline-classic`) ou PNG. Antes só havia PNG e o
/// preset com `.jpg` ficava sem a textura: a chain pulava todo quadro.
pub fn decode_image(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if ext == "jpg" || ext == "jpeg" {
        decode_jpeg(&std::fs::read(path).map_err(|e| e.to_string())?)
    } else {
        decode_png(path)
    }
}

/// JPEG → RGBA8 com o `zune-jpeg` 0.5 (exemplo "Decode a JPEG file to RGBA
/// format" da documentação: `jpeg_set_out_colorspace(ColorSpace::RGBA)`).
pub fn decode_jpeg(bytes: &[u8]) -> Result<(Vec<u8>, u32, u32), String> {
    use zune_jpeg::zune_core::bytestream::ZCursor;
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let rgba = decoder.decode().map_err(|e| e.to_string())?;
    let (w, h) = decoder.dimensions().ok_or("JPEG sem dimensões")?;
    if rgba.len() != w * h * 4 {
        return Err(format!("JPEG {w}x{h}: {} bytes, esperava RGBA", rgba.len()));
    }
    Ok((rgba, w as u32, h as u32))
}

/// Decodifica um PNG qualquer → `(rgba8, w, h)`. Os bezels do Bezel Project /
/// RetroBat são **PNG paletado (colortype 3) com tRNS** — por isso a gente pede
/// `EXPAND` (paleta→RGB, tRNS→alpha, <8bit→8bit) + `STRIP_16` (16→8bit) e
/// depois normaliza Gray/GrayAlpha/RGB/RGBA pra RGBA8.
pub fn decode_png(path: &Path) -> Result<(Vec<u8>, u32, u32), String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let size = reader
        .output_buffer_size()
        .ok_or("Tamanho do PNG inválido")?;
    let mut buf = vec![0u8; size];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if info.bit_depth != png::BitDepth::Eight {
        return Err(format!(
            "PNG {:?} não suportado após EXPAND",
            info.bit_depth
        ));
    }
    let px = (info.width * info.height) as usize;
    let mut rgba = vec![0u8; px * 4];
    match info.color_type {
        png::ColorType::Rgba => rgba.copy_from_slice(&buf[..px * 4]),
        png::ColorType::Rgb => {
            for i in 0..px {
                rgba[i * 4..i * 4 + 3].copy_from_slice(&buf[i * 3..i * 3 + 3]);
                rgba[i * 4 + 3] = 255;
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for i in 0..px {
                let (g, a) = (buf[i * 2], buf[i * 2 + 1]);
                rgba[i * 4..i * 4 + 3].copy_from_slice(&[g, g, g]);
                rgba[i * 4 + 3] = a;
            }
        }
        png::ColorType::Grayscale => {
            for i in 0..px {
                let g = buf[i];
                rgba[i * 4..i * 4 + 4].copy_from_slice(&[g, g, g, 255]);
            }
        }
        png::ColorType::Indexed => {
            return Err("PNG ainda paletado após EXPAND (inesperado)".into());
        }
    }
    Ok((rgba, info.width, info.height))
}

/// Descobre o retângulo do jogo (em pixels da imagem) pela **janela
/// transparente** no meio da moldura. The Bezel Project não põe
/// `custom_viewport_*` nos `.cfg` dos packs "games" (eles são só definição de
/// overlay), então sem isto todo bezel de jogo cai no fallback "altura cheia +
/// AR do core" — que estica jogos verticais e não-4:3 pra fora da arte.
///
/// Heurística: conta pixels quase-transparentes (`alpha <= 24`) por linha e por
/// coluna; uma linha/coluna faz parte da janela se ao menos metade dela é
/// transparente (ignora bordas finas e cantos arredondados). O bbox dessas
/// linhas/colunas é a janela — validado por tamanho e por densidade de
/// transparência lá dentro (>= 80%), senão devolve `None` (a arte é opaca ou
/// tem transparência espalhada demais pra confiar).
pub fn transparent_bbox(rgba: &[u8], w: u32, h: u32) -> Option<crate::gpu::DecoViewport> {
    if w < 32 || h < 32 || rgba.len() != (w as usize) * (h as usize) * 4 {
        return None;
    }
    let (wu, hu) = (w as usize, h as usize);
    const CLEAR: u8 = 24;
    let mut row = vec![0u32; hu];
    let mut col = vec![0u32; wu];
    for y in 0..hu {
        let line = &rgba[y * wu * 4..(y + 1) * wu * 4];
        for x in 0..wu {
            if line[x * 4 + 3] <= CLEAR {
                row[y] += 1;
                col[x] += 1;
            }
        }
    }
    let max_row = *row.iter().max().unwrap_or(&0);
    let max_col = *col.iter().max().unwrap_or(&0);
    if max_row == 0 || max_col == 0 {
        return None;
    }
    let ys: Vec<usize> = (0..hu).filter(|&y| row[y] * 2 >= max_row).collect();
    let xs: Vec<usize> = (0..wu).filter(|&x| col[x] * 2 >= max_col).collect();
    let (y0, y1) = (*ys.first()?, *ys.last()?);
    let (x0, x1) = (*xs.first()?, *xs.last()?);
    let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
    let (fw, fh) = (w as f32, h as f32);
    // Rejeita só o degenerado (janela minúscula, ou a imagem TODA transparente
    // = sem moldura de verdade). Janela de altura ou largura cheia é normal num
    // bezel com arte só nas laterais (GBA, GB) ou só em cima/embaixo.
    if bw < fw * 0.10 || bh < fh * 0.10 || (bw > fw * 0.985 && bh > fh * 0.985) {
        return None;
    }
    let mut clear_in = 0u64;
    for y in y0..=y1 {
        let line = &rgba[y * wu * 4..(y + 1) * wu * 4];
        for x in x0..=x1 {
            if line[x * 4 + 3] <= CLEAR {
                clear_in += 1;
            }
        }
    }
    if clear_in * 100 < (bw as u64) * (bh as u64) * 80 {
        return None;
    }
    Some(crate::gpu::DecoViewport {
        x: x0 as f32,
        y: y0 as f32,
        w: bw,
        h: bh,
    })
}

#[cfg(test)]
mod tests {
    use super::{decode_png, import_downloaded_pack, transparent_bbox};
    use domain::decoration::DecorationResolver;
    use domain::library::{Rom, RomRepository};
    use std::io::BufWriter;

    #[tokio::test]
    async fn imports_platform_pack_without_requiring_games_and_scopes_variants() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for pack in ["wii", "nes", "fds"] {
            let dir = root.join(pack);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join(format!("{pack}.png")), b"fake png").unwrap();
            std::fs::write(dir.join(format!("{pack}.cfg")), b"").unwrap();
        }
        let pool = db::connect_in_memory().await.unwrap();
        let decorations = db::DecorationRepo::new(pool.clone());
        assert_eq!(import_downloaded_pack(&pool, root).await.unwrap(), 2);
        let wii = decorations.resolve("wii", None).await.unwrap().unwrap();
        assert!(wii.asset_path.ends_with("wii.png"));

        let roms = db::RomsRepo::new(pool.clone());
        for (id, path) in [("disk", "Example.fds"), ("cart", "Example.nes")] {
            roms.add(&Rom {
                id: id.into(),
                file_path: path.into(),
                system_id: "nes".into(),
                ..Rom::default()
            })
            .await
            .unwrap();
        }
        assert_eq!(import_downloaded_pack(&pool, root).await.unwrap(), 3);
        let disk = decorations
            .resolve("nes", Some("disk"))
            .await
            .unwrap()
            .unwrap();
        let cart = decorations
            .resolve("nes", Some("cart"))
            .await
            .unwrap()
            .unwrap();
        assert!(disk.asset_path.ends_with("fds.png"));
        assert!(cart.asset_path.ends_with("nes.png"));
    }

    #[test]
    fn finds_transparent_window_in_bezel() {
        // moldura 200×100 opaca com janela transparente (60,20)–(139,79)
        let (w, h) = (200usize, 100usize);
        let mut rgba = vec![255u8; w * h * 4];
        for y in 20..80 {
            for x in 60..140 {
                rgba[(y * w + x) * 4 + 3] = 0;
            }
        }
        let vp = transparent_bbox(&rgba, w as u32, h as u32).expect("achou janela");
        assert_eq!((vp.x, vp.y, vp.w, vp.h), (60.0, 20.0, 80.0, 60.0));
    }

    #[test]
    fn rejects_fully_opaque_frame() {
        let rgba = vec![255u8; 200 * 100 * 4];
        assert!(transparent_bbox(&rgba, 200, 100).is_none());
    }

    #[test]
    fn accepts_full_height_window_side_art_bezel() {
        // bezel estilo GBA: janela de altura CHEIA, arte só nas laterais
        let (w, h) = (200usize, 100usize);
        let mut rgba = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 40..160 {
                rgba[(y * w + x) * 4 + 3] = 0;
            }
        }
        let vp = transparent_bbox(&rgba, w as u32, h as u32).expect("achou janela");
        assert_eq!((vp.x, vp.y, vp.w, vp.h), (40.0, 0.0, 120.0, 100.0));
    }

    /// Os bezels do Bezel Project são PNG paletado (colortype 3) + tRNS —
    /// `decode_png` tem que expandir pra RGBA8 em vez de recusar.
    #[test]
    fn decodes_indexed_png_with_trns() {
        let dir = std::env::temp_dir().join("reemu_png_test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("indexed.png");

        let file = std::fs::File::create(&path).unwrap();
        let mut enc = png::Encoder::new(BufWriter::new(file), 2, 2);
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_palette(vec![255, 0, 0, 0, 255, 0]); // idx0 vermelho, idx1 verde
        enc.set_trns(vec![0u8, 255u8]); // idx0 transparente, idx1 opaco
        let mut w = enc.write_header().unwrap();
        w.write_image_data(&[0, 1, 1, 0]).unwrap();
        w.finish().unwrap();

        let (rgba, width, height) = decode_png(&path).unwrap();
        assert_eq!((width, height), (2, 2));
        assert_eq!(rgba.len(), 16);
        assert_eq!(&rgba[0..4], &[255, 0, 0, 0]); // vermelho transparente
        assert_eq!(&rgba[4..8], &[0, 255, 0, 255]); // verde opaco
    }

    /// JPEG 16×8 (metade esquerda vermelha, direita azul), gerado com o
    /// Pillow em qualidade 95 sem subamostragem de cor.
    const JPEG_16X8: &[u8] = &[
        0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10, 0x4a, 0x46, 0x49, 0x46, 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01, 0x00, 0x01, 0x00, 0x00, 0xff, 0xdb, 0x00, 0x43, 0x00, 0x02, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x02, 0x01, 0x01, 0x01, 0x02, 0x02, 0x02, 0x02, 0x02, 0x04, 0x03, 0x02, 0x02, 0x02,
        0x02, 0x05, 0x04, 0x04, 0x03, 0x04, 0x06, 0x05, 0x06, 0x06, 0x06, 0x05, 0x06, 0x06, 0x06,
        0x07, 0x09, 0x08, 0x06, 0x07, 0x09, 0x07, 0x06, 0x06, 0x08, 0x0b, 0x08, 0x09, 0x0a, 0x0a,
        0x0a, 0x0a, 0x0a, 0x06, 0x08, 0x0b, 0x0c, 0x0b, 0x0a, 0x0c, 0x09, 0x0a, 0x0a, 0x0a, 0xff,
        0xdb, 0x00, 0x43, 0x01, 0x02, 0x02, 0x02, 0x02, 0x02, 0x02, 0x05, 0x03, 0x03, 0x05, 0x0a,
        0x07, 0x06, 0x07, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
        0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
        0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a,
        0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0x0a, 0xff, 0xc0, 0x00, 0x11, 0x08, 0x00, 0x08,
        0x00, 0x10, 0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xff, 0xc4, 0x00,
        0x1f, 0x00, 0x00, 0x01, 0x05, 0x01, 0x01, 0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
        0xff, 0xc4, 0x00, 0xb5, 0x10, 0x00, 0x02, 0x01, 0x03, 0x03, 0x02, 0x04, 0x03, 0x05, 0x05,
        0x04, 0x04, 0x00, 0x00, 0x01, 0x7d, 0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21,
        0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07, 0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xa1, 0x08,
        0x23, 0x42, 0xb1, 0xc1, 0x15, 0x52, 0xd1, 0xf0, 0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0a,
        0x16, 0x17, 0x18, 0x19, 0x1a, 0x25, 0x26, 0x27, 0x28, 0x29, 0x2a, 0x34, 0x35, 0x36, 0x37,
        0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56,
        0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75,
        0x76, 0x77, 0x78, 0x79, 0x7a, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93,
        0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a, 0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9,
        0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7, 0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6,
        0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4, 0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe1, 0xe2,
        0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea, 0xf1, 0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7,
        0xf8, 0xf9, 0xfa, 0xff, 0xc4, 0x00, 0x1f, 0x01, 0x00, 0x03, 0x01, 0x01, 0x01, 0x01, 0x01,
        0x01, 0x01, 0x01, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x02, 0x03, 0x04, 0x05,
        0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0xff, 0xc4, 0x00, 0xb5, 0x11, 0x00, 0x02, 0x01, 0x02,
        0x04, 0x04, 0x03, 0x04, 0x07, 0x05, 0x04, 0x04, 0x00, 0x01, 0x02, 0x77, 0x00, 0x01, 0x02,
        0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71, 0x13, 0x22,
        0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xa1, 0xb1, 0xc1, 0x09, 0x23, 0x33, 0x52, 0xf0, 0x15,
        0x62, 0x72, 0xd1, 0x0a, 0x16, 0x24, 0x34, 0xe1, 0x25, 0xf1, 0x17, 0x18, 0x19, 0x1a, 0x26,
        0x27, 0x28, 0x29, 0x2a, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3a, 0x43, 0x44, 0x45, 0x46, 0x47,
        0x48, 0x49, 0x4a, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5a, 0x63, 0x64, 0x65, 0x66,
        0x67, 0x68, 0x69, 0x6a, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7a, 0x82, 0x83, 0x84,
        0x85, 0x86, 0x87, 0x88, 0x89, 0x8a, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9a,
        0xa2, 0xa3, 0xa4, 0xa5, 0xa6, 0xa7, 0xa8, 0xa9, 0xaa, 0xb2, 0xb3, 0xb4, 0xb5, 0xb6, 0xb7,
        0xb8, 0xb9, 0xba, 0xc2, 0xc3, 0xc4, 0xc5, 0xc6, 0xc7, 0xc8, 0xc9, 0xca, 0xd2, 0xd3, 0xd4,
        0xd5, 0xd6, 0xd7, 0xd8, 0xd9, 0xda, 0xe2, 0xe3, 0xe4, 0xe5, 0xe6, 0xe7, 0xe8, 0xe9, 0xea,
        0xf2, 0xf3, 0xf4, 0xf5, 0xf6, 0xf7, 0xf8, 0xf9, 0xfa, 0xff, 0xda, 0x00, 0x0c, 0x03, 0x01,
        0x00, 0x02, 0x11, 0x03, 0x11, 0x00, 0x3f, 0x00, 0xf9, 0x6e, 0xbf, 0x9f, 0xcf, 0xf5, 0xf0,
        0xf9, 0xce, 0xbf, 0xdf, 0xc3, 0xfc, 0x47, 0x3f, 0xff, 0xd9,
    ];

    #[test]
    fn decodes_jpeg_textures_to_rgba() {
        let (rgba, w, h) = super::decode_jpeg(JPEG_16X8).unwrap();
        assert_eq!((w, h), (16, 8));
        assert_eq!(rgba.len(), 16 * 8 * 4);
        let px = |x: usize, y: usize| &rgba[(y * 16 + x) * 4..][..4];
        let (l, r) = (px(2, 4), px(13, 4));
        assert!(l[0] > 180 && l[2] < 80 && l[3] == 255, "esquerda {l:?}");
        assert!(r[2] > 180 && r[0] < 80 && r[3] == 255, "direita {r:?}");
        assert!(super::decode_jpeg(b"nao e jpeg").is_err());
    }

    #[test]
    fn decode_image_picks_the_decoder_by_extension() {
        let dir = std::env::temp_dir().join(format!("reemu_jpg_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moldura.JPG");
        std::fs::write(&path, JPEG_16X8).unwrap();
        let (_, w, h) = super::decode_image(&path).unwrap();
        assert_eq!((w, h), (16, 8));
        std::fs::remove_dir_all(&dir).ok();
    }
}

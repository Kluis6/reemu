use std::io::{self, Write};
use std::path::Path;

// Endereços do catálogo do RetroBat para GKPJ6E. O último campo é a
// instrução original verificada na ISO americana. O Dolphin só escreve
// quando ela coincide. O OnFrame roda também com cheats do usuário desativados.
const GP_USA_PRESET: &str = "[OnFrame]
$ReEmu - Disable NamCam2
0x800790A0:dword:0x98650025:0x98C50025
$ReEmu - Skip cabinet link wait
0x80032410:dword:0x60000000:0x4817E9A9
$ReEmu - Skip cabinet boot checks
0x800320FC:dword:0x60000000:0x4819618D
[OnFrame_Enabled]
$ReEmu - Disable NamCam2
$ReEmu - Skip cabinet link wait
$ReEmu - Skip cabinet boot checks
";

pub(crate) fn prepare_dolphin(rom: &Path, save_dir: &Path) -> io::Result<()> {
    if !rom
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("iso") || ext.eq_ignore_ascii_case("gcm"))
        || !library_scan::is_mario_kart_arcade_gp_usa(rom)
    {
        return Ok(());
    }

    let directory = save_dir.join("User/GameSettings");
    let preset = directory.join("GKPJ6E.ini");
    // Preserva configurações de gabinete e INIs pessoais já existentes.
    if directory.join("GKPJ6Er0.ini").exists()
        || save_dir
            .join("User/Triforce/tribackup_GKPJ6E.bin")
            .metadata()
            .is_ok_and(|file| file.len() > 0)
        || preset.exists()
    {
        return Ok(());
    }

    std::fs::create_dir_all(&directory)?;
    let mut staged = tempfile::NamedTempFile::new_in(directory)?;
    staged.write_all(GP_USA_PRESET.as_bytes())?;
    match staged.persist_noclobber(preset) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.error),
    }
}

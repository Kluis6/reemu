//! Regras de classificação derivadas de Core Info. Independentes do catálogo
//! de download e da lista de cores que o ReEmu consegue executar.
use std::collections::HashMap;
use std::sync::LazyLock;

#[derive(Default)]
struct Index {
    folders: HashMap<String, &'static str>,
    extensions: HashMap<&'static str, &'static str>,
    scoped_extensions: HashMap<&'static str, &'static str>,
}

static INDEX: LazyLock<Index> = LazyLock::new(|| {
    let mut index = Index::default();
    for line in include_str!("libretro-platforms.txt")
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
    {
        let mut fields = line.split('|');
        let (Some(id), Some(label), Some(aliases), Some(specific), Some(scoped)) = (
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
            fields.next(),
        ) else {
            continue;
        };
        for alias in [id, label]
            .into_iter()
            .chain(aliases.split(';').filter(|s| !s.is_empty()))
        {
            index.folders.insert(alias.to_ascii_lowercase(), id);
        }
        for ext in specific.split(';').filter(|s| !s.is_empty()) {
            index.extensions.insert(ext, id);
        }
        index.scoped_extensions.insert(id, scoped);
    }
    index
});

pub(crate) fn by_folder(name: &str) -> Option<&'static str> {
    INDEX.folders.get(name).copied()
}

pub(crate) fn by_extension(ext: &str) -> Option<&'static str> {
    INDEX.extensions.get(ext).copied()
}

pub(crate) fn folder_media(system: Option<&str>, ext: &str) -> Option<&'static str> {
    let (id, extensions) = INDEX.scoped_extensions.get_key_value(system?)?;
    extensions
        .split(';')
        .any(|candidate| !candidate.is_empty() && candidate.eq_ignore_ascii_case(ext))
        .then_some(*id)
}

pub fn is_libretro_scan_platform(system: &str) -> bool {
    INDEX.scoped_extensions.contains_key(system)
}

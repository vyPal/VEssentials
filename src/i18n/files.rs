use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

pub const EN: &str = "en_us";
pub const PACK_LIMIT: usize = 256;

pub fn normalize(name: &str) -> String {
    name.replace('-', "_").to_ascii_lowercase()
}

// Share the same locale rules between the build and the live server.
pub fn scan(dir: &Path) -> io::Result<BTreeMap<String, PathBuf>> {
    let mut packs = BTreeMap::<String, PathBuf>::new();
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension() != Some("json".as_ref()) || !entry.file_type()?.is_file() {
            continue;
        }
        let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let locale = normalize(name);
        if locale
            .split('_')
            .any(|s| s.is_empty() || !s.bytes().all(|c| c.is_ascii_alphanumeric()))
        {
            continue;
        }
        if let Some(first) = packs.get(&locale) {
            return Err(io::Error::other(format!(
                "duplicate locale {locale} in {} and {}",
                first.display(),
                path.display()
            )));
        }
        packs.insert(locale, path);
        if packs.len() > PACK_LIMIT {
            return Err(io::Error::other(format!(
                "more than {PACK_LIMIT} language files"
            )));
        }
    }
    Ok(packs)
}

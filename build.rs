use std::{env, fs, io::Write, path::Path};

#[path = "src/i18n/files.rs"]
mod files;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed=assets/lang");
    println!("cargo::rerun-if-changed=src/i18n/files.rs");
    let packs = files::scan(Path::new("assets/lang"))?;
    if !packs.contains_key(files::EN) {
        return Err("assets/lang is missing the default English translations".into());
    }
    let mut out = fs::File::create(Path::new(&env::var("OUT_DIR")?).join("packs.rs"))?;
    writeln!(out, "const BUNDLED: &[(&str, &[u8])] = &[")?;
    for (locale, path) in packs {
        writeln!(
            out,
            "    ({locale:?}, include_bytes!({:?})),",
            path.canonicalize()?
        )?;
    }
    writeln!(out, "];")?;
    Ok(())
}

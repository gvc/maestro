//! Puts the built web app, `web/dist`, into the binary: it writes a table of its files for
//! `src/web/assets.rs`. Without a build the table is empty.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Keeps the folder in git, so that cargo has something to watch before the first build of the app.
const KEEP: &str = ".gitkeep";

fn main() -> io::Result<()> {
    let env = |name| PathBuf::from(std::env::var_os(name).expect("cargo sets it"));
    let dist = env("CARGO_MANIFEST_DIR").join("web").join("dist");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=web/dist");

    let mut files = Vec::new();
    if dist.is_dir() {
        add_files(&dist, &mut files)?;
    }
    files.sort();
    let mut table = String::from("&[\n");
    for file in &files {
        let name = file.strip_prefix(&dist).expect("it is in dist");
        let name = name.to_str().expect("vite writes UTF-8 names");
        table += &format!("    (\"/{name}\", include_bytes!({file:?})),\n");
    }
    table += "]\n";
    fs::write(env("OUT_DIR").join("web_assets.rs"), table)
}

fn add_files(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            add_files(&path, files)?;
        } else if path.file_name().is_some_and(|name| name != KEEP) {
            files.push(path);
        }
    }
    Ok(())
}

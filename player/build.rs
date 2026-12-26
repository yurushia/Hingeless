//! Builds every kit in kits/ into the program, so that adding a game is adding a file.

use std::fmt::Write;
use std::path::PathBuf;

fn main() {
    let kits = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../kits");
    println!("cargo:rerun-if-changed={}", kits.display());
    let mut files: Vec<PathBuf> = std::fs::read_dir(&kits).expect("kits/ is there").map(|entry| entry.unwrap().path()).collect();
    files.retain(|path| path.extension().is_some_and(|extension| extension == "toml"));
    files.sort();
    let mut list = String::from("&[\n");
    for path in files {
        println!("cargo:rerun-if-changed={}", path.display());
        writeln!(list, "    ({:?}, include_str!({:?})),", path.file_name().unwrap().to_str().unwrap(), path.canonicalize().unwrap()).unwrap();
    }
    list.push_str("]\n");
    std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("kits.rs"), list).unwrap();
}

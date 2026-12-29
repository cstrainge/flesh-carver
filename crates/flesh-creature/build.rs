//! Puts the ready-made pieces into the program as they are, for when their folder is not there.

use std::{env, fmt::Write as _, fs, path::Path};

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let source = env::var("CARGO_MANIFEST_DIR").unwrap();
    let folder = Path::new(&source).join("../../pieces");
    println!("cargo::rerun-if-changed={}", folder.display());
    let files = fs::read_dir(&folder).into_iter().flatten().flatten();
    let files = files.map(|file| file.path());
    let mut files: Vec<_> = files
        .filter(|file| file.extension().is_some_and(|end| end == "flesh"))
        .collect();
    files.sort();
    let mut list = "&[".to_owned();
    for file in files {
        println!("cargo::rerun-if-changed={}", file.display());
        let name = file.file_stem().unwrap().to_string_lossy();
        let text = fs::read_to_string(&file).unwrap();
        write!(list, "({name:?}, {text:?}),").unwrap();
    }
    list.push(']');
    let to = Path::new(&env::var("OUT_DIR").unwrap()).join("pieces.rs");
    fs::write(to, list).unwrap();
}

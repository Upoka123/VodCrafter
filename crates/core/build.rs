//! Embeds every built-in effect so adding one is just adding a `.wgsl` file.
use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-changed=effects");
    let dir = Path::new(&env::var("CARGO_MANIFEST_DIR").unwrap()).join("effects");
    let mut names: Vec<_> = fs::read_dir(&dir).unwrap().filter_map(|e| Some(e.ok()?.path())).filter(|p| p.extension().is_some_and(|e| e == "wgsl")).collect();
    names.sort();
    let list: String = names.iter().map(|p| format!("include_str!(r\"{}\"),\n", p.display())).collect();
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("builtin.rs"), format!("pub const BUILTIN: &[&str] = &[\n{list}];\n")).unwrap();
}

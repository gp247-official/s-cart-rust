//! Build script of the application: rebuilds on migration changes, and lists the files of the templates shipped in
//! the binary (`templates/<Key>/`) for `include_bytes!` (ADR-frontend-template-dev-bundled-default-template).
// @aidlc-unit frontend-template-dev
// @aidlc-story US-TPL-template-vendor-resident
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Templates shipped in the binary, by directory under `templates/`.
const SHIPPED: [&str; 1] = ["GP247Front"];

fn main() {
    println!("cargo::rerun-if-changed=database/migrations");
    println!("cargo::rerun-if-changed=database/schema");
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let mut code = String::new();
    for name in SHIPPED {
        let dir = root.join("templates").join(name);
        println!("cargo::rerun-if-changed={}", dir.display());
        let mut files = Vec::new();
        collect(&dir, &dir, &mut files);
        files.sort();
        let constant = name.to_uppercase();
        let _ = writeln!(code, "/// Files of the shipped template `{name}`.");
        let _ = writeln!(code, "pub static {constant}: &[(&str, &[u8])] = &[");
        for (relative, path) in files {
            let _ = writeln!(
                code,
                "    ({relative:?}, include_bytes!({:?})),",
                path.display().to_string()
            );
        }
        let _ = writeln!(code, "];");
        let _ = writeln!(code, "/// Source directory of `{name}`.");
        let _ = writeln!(
            code,
            "pub const {constant}_DIR: &str = {:?};",
            dir.display().to_string()
        );
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("out dir")).join("bundled_templates.rs");
    std::fs::write(out, code).expect("write the shipped template list");
}

/// Every regular file under `dir`, as (path relative to `root` with `/`, absolute path).
fn collect(root: &Path, dir: &Path, files: &mut Vec<(String, PathBuf)>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        println!("cargo::rerun-if-changed={}", path.display());
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => collect(root, &path, files),
            Ok(kind) if kind.is_file() => {
                let relative = path
                    .strip_prefix(root)
                    .expect("inside the template")
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push((relative, path));
            }
            _ => {}
        }
    }
}

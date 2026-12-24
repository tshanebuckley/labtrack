//! Two things that have to be settled while labtrack is being built, not while it runs.
//!
//! The commit it was built from, so the modules it carries can say where they came from. A working copy
//! with changes in it is said to be so: a pin that named a commit the files don't match would be worse
//! than no pin at all.
//!
//! And the modules themselves. Every file under `library/modules/` is read here and written into
//! `carried.rs` as an `include_bytes!`, so the list is whatever is on disk. It used to be typed out by
//! hand, which meant a file added to a module and not added to the list shipped a module that was quietly
//! incomplete — and incomplete in a way the pin would not catch, because the pin is made from the list.

use std::path::{Path, PathBuf};

/// Written by labtrack when it installs a module, not carried by it.
const WRITTEN_ON_INSTALL: &str = "pin.yaml";

fn main() {
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/index");
    let git = |args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    let commit = git(&["rev-parse", "HEAD"]).unwrap_or_default();
    // Only the modules matter: a change anywhere else doesn't make the ones it carries a different build.
    let changed = git(&["status", "--porcelain", "--", "library/modules"]).unwrap_or_default();
    println!("cargo:rustc-env=LABTRACK_COMMIT={commit}");
    println!("cargo:rustc-env=LABTRACK_CHANGED={}", !changed.is_empty());
    carry();
}

/// Write out the table of modules labtrack carries, read from the folders as they are.
fn carry() {
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("the crate's folder"));
    let modules = here.join("../../library/modules").canonicalize().expect("library/modules is where it was");
    println!("cargo:rerun-if-changed={}", modules.display());

    let mut out = String::from("// Written by build.rs from library/modules. Do not edit.\nconst CARRIED: &[Payload] = &[\n");
    let mut ids: Vec<PathBuf> = std::fs::read_dir(&modules)
        .expect("read library/modules")
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir() && !name_of(p).starts_with('.'))
        .collect();
    ids.sort();
    assert!(!ids.is_empty(), "labtrack carries no modules: library/modules is empty");
    for folder in &ids {
        let id = name_of(folder);
        let mut files = vec![];
        walk(folder, folder, &mut files);
        files.sort();
        assert!(files.iter().any(|(p, _)| p == "module.yaml"), "module {id} has no module.yaml");
        out.push_str(&format!("    ({:?}, &[\n", id));
        for (path, full) in &files {
            println!("cargo:rerun-if-changed={}", full.display());
            out.push_str(&format!("        ({path:?}, include_bytes!({:?}) as &'static [u8]),\n", full.display().to_string()));
        }
        out.push_str("    ]),\n");
    }
    out.push_str("];\n");

    let to = PathBuf::from(std::env::var("OUT_DIR").expect("a folder to write to")).join("carried.rs");
    std::fs::write(&to, out).expect("write carried.rs");
}

/// Every file under `folder`, named the way the module holds it (`samples/slide.yaml`).
fn walk(root: &Path, folder: &Path, into: &mut Vec<(String, PathBuf)>) {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(folder).expect("read a module").flatten().map(|e| e.path()).collect();
    entries.sort();
    for path in entries {
        let name = name_of(&path);
        if name.starts_with('.') || name == WRITTEN_ON_INSTALL {
            continue;
        }
        match path.is_dir() {
            true => walk(root, &path, into),
            false => {
                let under = path.strip_prefix(root).expect("under the module").to_string_lossy().replace('\\', "/");
                into.push((under, path));
            }
        }
    }
}

fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

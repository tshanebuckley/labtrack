//! The commit labtrack was built from, so that the analyses it carries can say where they came from.
//!
//! A working copy with changes in it is said to be so: a pin that named a commit the files don't match would be
//! worse than no pin at all.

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
    // Only the analyses matter: a change anywhere else doesn't make the modules a different build.
    let changed = git(&["status", "--porcelain", "--", "library/modules"]).unwrap_or_default();
    println!("cargo:rustc-env=LABTRACK_COMMIT={commit}");
    println!("cargo:rustc-env=LABTRACK_CHANGED={}", !changed.is_empty());
}

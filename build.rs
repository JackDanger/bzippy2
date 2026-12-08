//! Build script for lazippy.
//!
//! Idempotently installs git hooks from scripts/ into .git/hooks/ on every
//! `cargo build`. The hooks enforce formatting and prevent direct pushes to main.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=scripts/pre-commit");
    println!("cargo:rerun-if-changed=scripts/pre-push");
    install_git_hooks();
    #[cfg(feature = "ffi-anchor")]
    build_ffi_anchor();
}

/// Compile the vendored libbzip2, unmodified, plus `ffi/anchor.c`.
/// `fprintf` is remapped to the anchor's timestamp hook (see anchor.c).
#[cfg(feature = "ffi-anchor")]
fn build_ffi_anchor() {
    let dir = std::path::Path::new("vendor/bzip2");
    assert!(
        dir.join("compress.c").exists(),
        "ffi-anchor: vendor/bzip2 is empty; run `git submodule update --init`"
    );
    println!("cargo:rerun-if-changed=ffi/anchor.c");
    let mut b = cc::Build::new();
    for f in [
        "blocksort.c",
        "huffman.c",
        "crctable.c",
        "randtable.c",
        "compress.c",
        "decompress.c",
        "bzlib.c",
    ] {
        b.file(dir.join(f));
        println!("cargo:rerun-if-changed=vendor/bzip2/{f}");
    }
    b.file("ffi/anchor.c")
        .include(dir)
        .opt_level(2) // libbzip2's own Makefile: -O2
        .define("_FILE_OFFSET_BITS", "64")
        .define("fprintf", "anchor_fprintf")
        .flag("-U_FORTIFY_SOURCE")
        .warnings(false)
        .compile("bz2anchor");
}

fn install_git_hooks() {
    let git = std::path::Path::new(".git");
    if !git.is_dir() {
        return; // missing or a file (git worktree)
    }
    install_hook("scripts/pre-commit", ".git/hooks/pre-commit");
    install_hook("scripts/pre-push", ".git/hooks/pre-push");
}

fn install_hook(src: &str, dst: &str) {
    let src = std::path::Path::new(src);
    let dst = std::path::Path::new(dst);

    if !src.exists() {
        return;
    }

    let needs_update = !dst.exists() || {
        let src_mtime = src.metadata().and_then(|m| m.modified()).ok();
        let dst_mtime = dst.metadata().and_then(|m| m.modified()).ok();
        src_mtime > dst_mtime
    };

    if needs_update {
        let content = std::fs::read(src).unwrap_or_else(|_| panic!("read {}", src.display()));
        std::fs::write(dst, &content).unwrap_or_else(|_| panic!("write {}", dst.display()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(dst, std::fs::Permissions::from_mode(0o755))
                .unwrap_or_else(|_| panic!("chmod +x {}", dst.display()));
        }
    }
}

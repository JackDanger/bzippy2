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
    build_bzip3();
    build_7zip();
    build_libarchive();
}

/// Compile bzip3 1.5.5 (`external/bzip3`) as a measurement oracle. Single C
/// TU (the BWT is the header-only forked libsais); block sizes are the bytes
/// `bz3_new` takes, arch-native opts are off upstream by default and stay
/// off here (`-O2`).
#[cfg(feature = "ffi-anchor")]
fn build_bzip3() {
    let dir = std::path::Path::new("external/bzip3");
    assert!(
        dir.join("src/libbz3.c").exists(),
        "ffi-anchor: external/bzip3 is empty; run `git submodule update --init external/bzip3`"
    );
    println!("cargo:rerun-if-changed=external/bzip3/src/libbz3.c");
    cc::Build::new()
        .file(dir.join("src/libbz3.c"))
        .include(dir.join("include"))
        .define("VERSION", "\"1.5.5\"")
        .opt_level(2)
        .warnings(false)
        .compile("bz3anchor");
}

/// Compile 7-Zip's BZip2 coder classes (`external/7zip`, C++) with the
/// single-threaded build (`-DZ7_ST`), plus the `ffi/z7_anchor.cpp` C ABI
/// shim. `-O2` is what upstream's `CPP/7zip/7zip_gcc.mak` uses. GUID
/// definitions come from `MyInitGuid.h` in the shim TU.
#[cfg(feature = "ffi-anchor")]
fn build_7zip() {
    let dir = std::path::Path::new("external/7zip");
    assert!(
        dir.join("CPP/7zip/Compress/BZip2Encoder.cpp").exists(),
        "ffi-anchor: external/7zip is empty; run `git submodule update --init external/7zip`"
    );
    println!("cargo:rerun-if-changed=ffi/z7_anchor.cpp");
    let mut b = cc::Build::new();
    b.cpp(true)
        .define("Z7_ST", None) // single-threaded build, as -mmt=0
        .opt_level(2)
        .include(dir.join("CPP"))
        .warnings(false);
    for f in [
        "CPP/7zip/Compress/BZip2Encoder.cpp",
        "CPP/7zip/Compress/BZip2Decoder.cpp",
        "CPP/7zip/Compress/BZip2Crc.cpp",
        "CPP/7zip/Common/StreamObjects.cpp",
        "CPP/7zip/Common/InBuffer.cpp",
        "CPP/7zip/Common/OutBuffer.cpp",
        "CPP/7zip/Common/StreamUtils.cpp",
        "C/Alloc.c",
        "C/BwtSort.c",
        "C/HuffEnc.c",
        "C/Sort.c",
    ] {
        b.file(dir.join(f));
    }
    b.file("ffi/z7_anchor.cpp");
    b.compile("z7anchor");
}

/// Build vendored libarchive (`external/libarchive`) with cmake as a static
/// library (bench-only) and compile `ffi/la_anchor.c` against it. All
/// optional formats/filters are off except the bzip2 read/write filters and
/// the raw format reader. Links the system `libbz2` (libarchive's bzip2
/// filters wrap libbz2's `BZ2_bz*` calls).
#[cfg(feature = "ffi-anchor")]
fn build_libarchive() {
    let dir = std::path::Path::new("external/libarchive");
    assert!(
        dir.join("libarchive/archive_read_support_filter_bzip2.c").exists(),
        "ffi-anchor: external/libarchive is empty; run `git submodule update --init external/libarchive`"
    );
    println!("cargo:rerun-if-changed=ffi/la_anchor.c");
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let build = std::path::Path::new(&out_dir).join("libarchive-build");
    let status = std::process::Command::new("cmake")
        .args([
            "-S",
            "external/libarchive",
            "-B",
            build.to_str().unwrap(),
            "-DBUILD_SHARED_LIBS=OFF",
            "-DCMAKE_BUILD_TYPE=Release",
            "-DCMAKE_C_FLAGS_RELEASE=-O2",
            // bench-only: exactly the pieces the FFI harness touches
            "-DENABLE_TAR=OFF",
            "-DENABLE_CPIO=OFF",
            "-DENABLE_CAT=OFF",
            "-DENABLE_UNZIP=OFF",
            "-DENABLE_TEST=OFF",
            "-DENABLE_OPENSSL=OFF",
            "-DENABLE_NETTLE=OFF",
            "-DENABLE_LIBB2=OFF",
            "-DENABLE_LZ4=OFF",
            "-DENABLE_ZSTD=OFF",
            "-DENABLE_LZMA=OFF",
            "-DENABLE_ZLIB=OFF",
            "-DENABLE_EXPAT=OFF",
            "-DENABLE_ICONV=OFF",
            "-DENABLE_ACL=OFF",
            "-DENABLE_XATTR=OFF",
        ])
        .status()
        .expect("run cmake for external/libarchive");
    assert!(status.success(), "cmake configure for libarchive failed");
    let status = std::process::Command::new("cmake")
        .args([
            "--build",
            build.to_str().unwrap(),
            "-j",
            "2",
            "--target",
            "archive_static",
        ])
        .status()
        .expect("run cmake build for external/libarchive");
    assert!(status.success(), "cmake build for libarchive failed");

    println!("cargo:rerun-if-changed=external/libarchive");
    cc::Build::new()
        .file("ffi/la_anchor.c")
        .include(dir.join("libarchive"))
        .include(&build)
        .warnings(false)
        .compile("laanchor");
    println!(
        "cargo:rustc-link-search=native={}",
        build.join("libarchive").display()
    );
    println!("cargo:rustc-link-lib=static=archive");
    println!("cargo:rustc-link-lib=bz2");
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

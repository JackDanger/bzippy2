//! Identity gates for the native encoder. Every stream it writes must
//! decode to the input through
//!
//! 1. bzippy2's own decoder,
//! 2. libbz2-rs-sys (the `bzip2` crate, the Phase 1 backend),
//! 3. the canonical libbzip2 C decoder (`ffi-anchor` feature), and
//! 4. system `bzip2 -dc` (skipped with a note when not installed),
//!
//! and stay within 2% of libbzip2's own output size at the same level.
//! Bytes need not match libbzip2's encoder.

use std::io::Write;
use std::process::{Command, Stdio};

use crate::tests::decode_equiv::{backend_decode, corpus, text};
use crate::tests::fixtures;

fn system_bzip2() -> Option<&'static str> {
    let ok = Command::new("bzip2")
        .arg("--help")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok();
    ok.then_some("bzip2")
}

fn system_decode(bin: &str, enc: &[u8]) -> Vec<u8> {
    let mut child = Command::new(bin)
        .arg("-dc")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    let enc = enc.to_vec();
    let writer = std::thread::spawn(move || stdin.write_all(&enc).unwrap());
    let out = child.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(out.status.success(), "system bzip2 rejected the stream");
    out.stdout
}

/// Extra shapes aimed at the encoder: RLE1 edges, periodic blocks (the BWT's
/// primitive-root path), block-boundary sizes, every byte value.
fn encoder_shapes() -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = corpus()
        .into_iter()
        .map(|(n, d)| (n.to_string(), d))
        .collect();
    for r in [3usize, 4, 5, 255, 256, 259, 260, 1000] {
        v.push((format!("run_{r}"), vec![b'q'; r]));
    }
    v.push(("abc_periodic".into(), b"abc".repeat(200_000)));
    v.push((
        "ab_then_c".into(),
        [b"ab".repeat(150_000), b"c".to_vec()].concat(),
    ));
    v.push((
        "all_bytes".into(),
        (0..=255u8).cycle().take(70_000).collect(),
    ));
    v.push(("two_symbols".into(), {
        let r = fixtures::random_seeded(300_000);
        r.iter().map(|b| b & 1).collect()
    }));
    v.push(("runs_mixed".into(), {
        let r = fixtures::random_seeded(4000);
        r.iter()
            .flat_map(|&b| std::iter::repeat_n(b % 7, 1 + (b as usize % 300)))
            .collect()
    }));
    // Exactly one level-1 block of RLE1 output, and one past it.
    v.push(("level1_edge".into(), fixtures::random_seeded(99_981)));
    v.push(("level1_edge_plus".into(), fixtures::random_seeded(99_982)));
    v.push(("text_3m".into(), text(3 << 20)));
    v
}

#[test]
fn native_streams_decode_everywhere() {
    let sys = system_bzip2();
    if sys.is_none() {
        eprintln!("note: system bzip2 not found; gate 4 skipped");
    }
    for (name, data) in encoder_shapes() {
        for level in [1, 6, 9] {
            let enc = crate::encode(&data, level).unwrap();
            let ctx = format!("{name} level {level}");
            assert!(crate::decode(&enc).unwrap() == data, "{ctx}: own decoder");
            assert!(
                backend_decode(&enc).unwrap() == data,
                "{ctx}: libbz2-rs-sys"
            );
            #[cfg(feature = "ffi-anchor")]
            assert!(
                crate::ffi_anchor::decompress(&enc, data.len()).unwrap() == data,
                "{ctx}: libbzip2 C"
            );
            if let Some(bin) = sys {
                assert!(system_decode(bin, &enc) == data, "{ctx}: system bzip2");
            }
        }
    }
}

/// Size parity against libbzip2 at the same level (block size). The table
/// scheme is libbzip2's, so sizes should agree closely; the gate is 2%.
#[cfg(feature = "ffi-anchor")]
#[test]
fn size_within_two_percent_of_libbzip2() {
    for (name, data) in encoder_shapes() {
        if data.len() < 4096 {
            continue; // fixed header/table overhead dominates
        }
        for level in [1, 6, 9] {
            let ours = crate::encode(&data, level).unwrap().len();
            let theirs = crate::ffi_anchor::compress(&data, level).len();
            let r = ours as f64 / theirs as f64;
            assert!(
                r <= 1.02,
                "{name} level {level}: {ours} vs C {theirs} ({r:.4})"
            );
        }
    }
}

/// Opt-in corpus gate: BZIPPY2_ENCODE_CORPUS=<dir> runs every regular file
/// in the directory (non-recursive) through all gates at level 6.
#[test]
fn corpus_files_pass_gates() {
    let Ok(dir) = std::env::var("BZIPPY2_ENCODE_CORPUS") else {
        return;
    };
    let sys = system_bzip2();
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .collect();
    paths.sort();
    for path in paths {
        let data = std::fs::read(&path).unwrap();
        let enc = crate::encode(&data, 6).unwrap();
        let ctx = path.display().to_string();
        assert!(crate::decode(&enc).unwrap() == data, "{ctx}: own decoder");
        assert!(
            backend_decode(&enc).unwrap() == data,
            "{ctx}: libbz2-rs-sys"
        );
        #[cfg(feature = "ffi-anchor")]
        {
            assert!(
                crate::ffi_anchor::decompress(&enc, data.len()).unwrap() == data,
                "{ctx}: libbzip2 C"
            );
            let theirs = crate::ffi_anchor::compress(&data, 6).len();
            let r = enc.len() as f64 / theirs as f64;
            eprintln!("{ctx}: {} vs C {theirs} ({r:.4})", enc.len());
            assert!(r <= 1.02, "{ctx}: size {r:.4}");
        }
        if let Some(bin) = sys {
            assert!(system_decode(bin, &enc) == data, "{ctx}: system bzip2");
        }
    }
}

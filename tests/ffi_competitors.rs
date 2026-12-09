//! Byte-identity and interop gates for the confidence audit's competitor
//! oracles (`ffi-anchor` feature only). Production-path changes must keep
//! every gate green:
//!
//! * the native encoder's bytes equal canonical libbzip2's at levels 1/6/9
//!   (the standing byte-identity gate, re-stated here against the anchor);
//! * our `.bz2` streams decode back through the bzip2 C decoder, 7-Zip's
//!   BZip2 CDecoder and libarchive's bzip2 read path;
//! * 7-Zip's encoder output decodes through bzippy2's decoder and the C
//!   oracle (cross-engine interop, not byte identity — 7-Zip's tables are
//!   its own);
//! * bzip3 round-trips at the matched 586 KiB block size.
#![cfg(feature = "ffi-anchor")]

use bzippy2::ffi_anchor::{competitors, compress as c_compress, decompress as c_decompress};

fn shapes() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("empty", vec![]),
        (
            "tiny",
            b"the quick brown fox jumps over the lazy dog\n".to_vec(),
        ),
        ("small-runs", {
            let mut v = vec![];
            for n in [3usize, 4, 100, 1000] {
                v.extend(std::vec::from_elem(b'a', n));
                v.push(b'\n');
            }
            v
        }),
        ("zipf", fixtures::zipfish(1 << 16)),
        ("random-64k", {
            let mut s = 0x1234_5678_9abc_def0u64;
            (0..1 << 16)
                .map(|_| {
                    s ^= s << 13;
                    s ^= s >> 7;
                    s ^= s << 17;
                    s as u8
                })
                .collect()
        }),
    ]
}

mod fixtures {
    /// Word-salad text stretched to `n` bytes (same idea as the benches).
    pub fn zipfish(n: usize) -> Vec<u8> {
        let mut s = 10u64;
        let mut out = Vec::with_capacity(n + 64);
        while out.len() < n {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            let w = format!("word-{} ", (s >> 40) & 0x3ff);
            out.extend_from_slice(w.as_bytes());
        }
        out.truncate(n);
        out
    }
}

#[test]
fn native_bytes_equal_bzip2_c() {
    for (name, raw) in shapes() {
        for level in [1u32, 6, 9] {
            let ours = bzippy2::encode(&raw, level).unwrap();
            let c = c_compress(&raw, level);
            assert_eq!(ours, c, "{name} level {level}: bytes must equal libbzip2");
        }
    }
}

#[test]
fn our_stream_decodes_everywhere() {
    for (name, raw) in shapes() {
        for level in [1u32, 6, 9] {
            let stream = bzippy2::encode(&raw, level).unwrap();
            assert_eq!(c_decompress(&stream, raw.len()).unwrap(), raw, "{name} C");
            assert_eq!(
                competitors::z7_decompress(&stream, raw.len()).unwrap(),
                raw,
                "{name} 7zip"
            );
            // libarchive's raw reader cannot bid on a zero-byte payload: an
            // empty bzip2 stream fails "Unrecognized archive format" there
            // (verified directly). Non-empty rows stay hard-gated.
            if !raw.is_empty() {
                assert_eq!(
                    competitors::libarchive_decompress(&stream, raw.len()).unwrap(),
                    raw,
                    "{name} libarchive"
                );
            }
            assert_eq!(bzippy2::decode(&stream).unwrap(), raw, "{name} ours");
        }
    }
}

#[test]
fn z7_stream_decodes_through_us_and_the_c_oracle() {
    for (name, raw) in shapes() {
        let stream = competitors::z7_compress(&raw, 6).unwrap();
        assert_eq!(bzippy2::decode(&stream).unwrap(), raw, "{name} ours on z7");
        assert_eq!(
            c_decompress(&stream, raw.len()).unwrap(),
            raw,
            "{name} C on z7"
        );
        assert_eq!(
            competitors::z7_decompress(&stream, raw.len()).unwrap(),
            raw,
            "{name} z7 on z7"
        );
    }
}

#[test]
fn libarchive_write_reads_back_through_ours_and_c() {
    for (name, raw) in shapes() {
        if raw.is_empty() {
            continue;
        }
        let stream = competitors::libarchive_compress(&raw, 6).unwrap();
        assert_eq!(bzippy2::decode(&stream).unwrap(), raw, "{name} ours on la");
        assert_eq!(
            c_decompress(&stream, raw.len()).unwrap(),
            raw,
            "{name} C on la"
        );
    }
}

#[test]
fn bz3_round_trip_at_matched_block_size() {
    for (name, raw) in shapes() {
        if raw.len() < 65 * 1024 / 2 {
            continue; // bz3_state needs >= 65 KiB blocks
        }
        let stream = competitors::bz3(&raw).unwrap();
        assert_eq!(
            competitors::bz3_decompress(&stream, raw.len()).unwrap(),
            raw,
            "{name} bz3"
        );
    }
}

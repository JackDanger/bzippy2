//! Decode equivalence: the native decoder must match the Phase 1 backend
//! (libbz2-rs-sys through the `bzip2` crate) byte for byte on valid input,
//! and agree on accept/reject (and error text) on damaged input. Streams come
//! from the libbzip2 encoder (`encode_wrapper`) so the decoder is held to
//! reference streams; `encode_gates.rs` covers the native encoder.

use std::io::Read;

use crate::tests::fixtures;

/// The pre-native decode path, kept as the reference.
pub(crate) fn backend_decode(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    bzip2::read::BzDecoder::new(input)
        .read_to_end(&mut out)
        .map(|_| out)
        .map_err(|e| e.to_string())
}

fn native_decode(input: &[u8]) -> Result<Vec<u8>, String> {
    crate::decode(input).map_err(|e| match e {
        crate::Bzippy2Error::Backend(s) => s,
        other => other.to_string(),
    })
}

fn fnv1a64(data: &[u8]) -> u64 {
    data.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

pub(crate) fn text(n: usize) -> Vec<u8> {
    let words: &[&[u8]] = &[
        b"block", b"sort", b"huffman", b"the", b"of", b"move", b"to", b"front", b"run", b"\n",
    ];
    let mut s: u64 = 1;
    let mut out = Vec::with_capacity(n + 16);
    while out.len() < n {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        out.extend_from_slice(words[(s >> 59) as usize % words.len()]);
        out.push(b' ');
    }
    out.truncate(n);
    out
}

pub(crate) fn corpus() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("empty", Vec::new()),
        ("one", vec![b'x']),
        ("four_equal", vec![7; 4]),
        ("five_equal", vec![7; 5]),
        ("zeros_1m", fixtures::zeros(1 << 20)),
        ("seq_300k", fixtures::sequential(300_000)),
        ("random_64k", fixtures::random_seeded(64 * 1024)),
        ("random_1m", fixtures::random_seeded(1 << 20)),
        ("mixed_1m", fixtures::mixed(1 << 20)),
        ("text_10k", text(10 * 1024)),
        ("text_2m", text(2 << 20)),
    ]
}

/// Pinned fixture: `tests/fixtures/text_words.bz2` (system `bzip2 -9`).
/// The hash was taken from the original file before the native decoder
/// existed, so this pins decoded bytes across the backend swap.
#[test]
fn pinned_fixture_decodes_identically() {
    let input = include_bytes!("../../tests/fixtures/text_words.bz2");
    let native = native_decode(input).expect("native decode");
    assert_eq!(native.len(), 211_872);
    assert_eq!(fnv1a64(&native), 0xcbce_565b_72c8_5075);
    assert_eq!(native, backend_decode(input).expect("backend decode"));
}

#[test]
fn matches_backend_across_levels_and_shapes() {
    for (name, data) in corpus() {
        for level in [1, 6, 9] {
            let enc = crate::encode_wrapper(&data, level).unwrap();
            let native = native_decode(&enc).unwrap_or_else(|e| panic!("{name} l{level}: {e}"));
            assert!(native == data, "{name} level {level}: output differs");
            assert_eq!(native, backend_decode(&enc).unwrap(), "{name} l{level}");
        }
    }
}

#[test]
fn trailing_bytes_after_stream_are_ignored() {
    let data = text(50_000);
    let mut enc = crate::encode_wrapper(&data, 9).unwrap();
    let second = crate::encode_wrapper(b"second stream", 9).unwrap();
    enc.extend_from_slice(&second);
    assert_eq!(native_decode(&enc), backend_decode(&enc));
    assert_eq!(native_decode(&enc).unwrap(), data);
}

#[test]
fn damaged_streams_agree_with_backend() {
    let data = text(150_000);
    let enc = crate::encode_wrapper(&data, 1).unwrap();
    // Every truncation point near the header, then a stride through the body.
    let cuts = (0..64).chain((64..enc.len()).step_by(97));
    for cut in cuts {
        let s = &enc[..cut];
        assert_eq!(native_decode(s), backend_decode(s), "truncated at {cut}");
    }
    // Single bit flips across the stream.
    for (k, pos) in (0..enc.len()).step_by(41).enumerate() {
        let mut s = enc.clone();
        s[pos] ^= 1 << (k % 8);
        assert_eq!(native_decode(&s), backend_decode(&s), "bit flip at {pos}");
    }
}

#[test]
fn garbage_and_bad_headers_agree_with_backend() {
    for s in [
        &b""[..],
        b"B",
        b"BZ",
        b"BZh",
        b"BZh0",
        b"BZhA",
        b"XZh9",
        b"BZh9",
        b"BZh91AY&SY",
        b"BZh9\x17rE8P\x90\x00\x00\x00\x00",
        b"BZh9\x17rE8P\x90\x00\x00\x00\x01",
    ] {
        assert_eq!(native_decode(s), backend_decode(s), "input {s:?}");
    }
}

#[test]
fn crc_matches_reference_check_value() {
    // CRC-32/BZIP2 check value.
    assert_eq!(
        !crate::decode::crc_update(u32::MAX, b"123456789"),
        0xFC89_1918
    );
}

/// Locate `pattern` (48 bits) at any bit offset in `data`.
fn find_bits48(data: &[u8], pattern: u64) -> Option<usize> {
    let bit = |i: usize| (data[i / 8] >> (7 - i % 8)) & 1;
    (0..data.len() * 8 - 48)
        .rev()
        .find(|&o| (0..48).all(|k| u64::from(bit(o + k)) == (pattern >> (47 - k)) & 1))
}

fn put_bits32(data: &mut [u8], off: usize, v: u32) {
    for k in 0..32 {
        let i = off + k;
        let b = ((v >> (31 - k)) & 1) as u8;
        data[i / 8] = (data[i / 8] & !(1 << (7 - i % 8))) | (b << (7 - i % 8));
    }
}

/// Legacy randomised blocks: take a valid one-block stream, set the
/// randomised bit, and re-stamp both CRCs with the CRC of what the native
/// decoder produces. libbzip2 then accepts the stream only if its own
/// de-randomised output has exactly that CRC.
#[test]
fn randomised_block_matches_backend() {
    let data = fixtures::random_seeded(40_000);
    let mut enc = crate::encode_wrapper(&data, 9).unwrap();
    // Header (4) + block magic (6) + block CRC (4): the randomised bit is the
    // MSB of byte 14.
    enc[14] |= 0x80;
    let eos = find_bits48(&enc, 0x1772_4538_5090).expect("eos marker");
    let out = crate::decode::decode_unchecked_crc(&enc).expect("decode body");
    assert_ne!(out, data, "randomisation must change the output");
    let crc = !crate::decode::crc_update(u32::MAX, &out);
    put_bits32(&mut enc, 80, crc);
    put_bits32(&mut enc, eos + 48, crc); // one block: combined == block CRC
    assert_eq!(native_decode(&enc), Ok(out.clone()));
    assert_eq!(backend_decode(&enc), Ok(out));
}

#[test]
fn staged_corpora_match_backend() {
    // Opt-in: BZIPPY2_CORPUS_DIR=/tmp/bzw (a directory of .bz2 files).
    let Ok(dir) = std::env::var("BZIPPY2_CORPUS_DIR") else {
        return;
    };
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "bz2") {
            let enc = std::fs::read(&path).unwrap();
            let native = native_decode(&enc).unwrap();
            assert!(
                native == backend_decode(&enc).unwrap(),
                "{}: differs",
                path.display()
            );
        }
    }
}

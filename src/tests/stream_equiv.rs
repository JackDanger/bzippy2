//! Streaming decode identity: [`crate::decode_streaming`] writes exactly what
//! the whole-Vec [`crate::decode`] returns, and accepts/rejects with the same
//! error text on damaged input — every corpus shape, truncations, bit flips,
//! trailing bytes and garbage headers alike. The per-block flush contract
//! (one `write_all` per decoded block, no whole-output buffer) is pinned by a
//! collecting writer.

use crate::tests::decode_equiv::{corpus, text};
use crate::tests::fixtures;
use crate::Bzippy2Error;

/// A writer that records every `write_all` call, for the fragmentation and
/// failure gates.
struct Collecting {
    fragments: Vec<Vec<u8>>,
    fail_from: Option<usize>, // fail (io error) once this many bytes have passed
    written: usize,
}

impl Collecting {
    fn new() -> Self {
        Self {
            fragments: Vec::new(),
            fail_from: None,
            written: 0,
        }
    }
}

impl std::io::Write for Collecting {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if let Some(limit) = self.fail_from {
            if self.written + buf.len() > limit {
                return Err(std::io::Error::other("sink stopped"));
            }
        }
        self.written += buf.len();
        self.fragments.push(buf.to_vec());
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The pipelined route forced on regardless of size (the tests' only
/// handle on the parallel loop's error ordering after the size gate).
fn stream_decode_pipeline(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut sink = Vec::new();
    crate::decode::decode_stream_parallel_for_tests(input, &mut sink)
        .map(|_| sink)
        .map_err(|e| e.to_string())
}

fn stream_decode(input: &[u8]) -> Result<Vec<u8>, String> {
    let mut sink = Vec::new();
    crate::decode_streaming(input, &mut sink)
        .map(|_| sink)
        .map_err(|e| e.to_string())
}

/// Streaming and whole-Vec decode agree on the output bytes and the error
/// text, across the corpus at every level.
#[test]
fn streaming_matches_decode_across_corpus() {
    for (name, data) in corpus() {
        for level in [1, 6, 9] {
            let enc = crate::encode_wrapper(&data, level).unwrap();
            let whole = crate::decode(&enc).unwrap_or_else(|e| panic!("{name} l{level}: {e}"));
            let streamed = stream_decode(&enc).unwrap_or_else(|e| panic!("{name} l{level}: {e}"));
            assert_eq!(streamed, whole, "{name} level {level}: output differs");
            assert_eq!(streamed, data, "{name} level {level}");
        }
    }
}

/// The streaming route fails the same damaged input with the same error text
/// the whole-Vec route reports: every truncation near the header, a stride
/// through the body, and single bit flips.
#[test]
fn streaming_matches_decode_on_damaged_streams() {
    let data = text(150_000);
    let enc = crate::encode_wrapper(&data, 1).unwrap();
    for label in ["stream", "pipeline"] {
        let decode = |s: &[u8]| -> Result<Vec<u8>, String> {
            if label == "pipeline" {
                stream_decode_pipeline(s)
            } else {
                stream_decode(s)
            }
        };
        let cuts = (0..64).chain((64..enc.len()).step_by(97));
        for cut in cuts {
            let s = &enc[..cut];
            assert_eq!(
                decode(s),
                crate::decode(s).map_err(|e| e.to_string()),
                "{label}: truncated at {cut}"
            );
        }
        for (k, pos) in (0..enc.len()).step_by(41).enumerate() {
            let mut s = enc.clone();
            s[pos] ^= 1 << (k % 8);
            assert_eq!(
                decode(&s),
                crate::decode(&s).map_err(|e| e.to_string()),
                "{label}: bit flip at {pos}"
            );
        }
    }
}

/// Garbage and bad headers accept/reject identically on the streaming route.
#[test]
fn streaming_garbage_and_bad_headers_match_decode() {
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
        let streamed = stream_decode(s);
        let whole = crate::decode(s).map_err(|e| e.to_string());
        assert_eq!(streamed, whole, "input {s:?}");
    }
}

/// Trailing bytes after the first stream's end-of-stream marker are ignored,
/// like the whole-Vec route.
#[test]
fn streaming_trailing_bytes_after_stream_are_ignored() {
    let data = text(50_000);
    let mut enc = crate::encode_wrapper(&data, 9).unwrap();
    let second = crate::encode_wrapper(b"second stream", 9).unwrap();
    enc.extend_from_slice(&second);
    assert_eq!(stream_decode(&enc), Ok(data));
}

/// A multi-block stream flushes once per decoded block: the fragments tile
/// the whole output in order, and there is more than one of them (level 1
/// decodes 2 MB of text through ~100 KB blocks).
#[test]
fn streaming_flushes_per_block() {
    let data = text(2 << 20);
    let enc = crate::encode_wrapper(&data, 1).unwrap();
    let whole = crate::decode(&enc).unwrap();
    let mut sink = Collecting::new();
    crate::decode_streaming(&enc, &mut sink).expect("streaming decode");
    assert!(
        sink.fragments.len() > 10,
        "a multi-block stream must flush per block, got {} fragments",
        sink.fragments.len()
    );
    let streamed: Vec<u8> = sink.fragments.concat();
    assert_eq!(streamed, whole, "fragments must tile the output");
    assert_eq!(sink.written, whole.len());
}

/// The single-`write_all`-per-block shape also holds on degenerate streams
/// (empty, one byte): the fragments still concatenate to the whole output.
#[test]
fn streaming_flushes_degenerate_streams() {
    let zeros = fixtures::zeros(1 << 20);
    let random = fixtures::random_seeded(1 << 20);
    for data in [&b""[..], &b"x"[..], &b"xxxxx"[..], &zeros[..], &random[..]] {
        let enc = crate::encode_wrapper(data, 6).unwrap();
        let mut sink = Collecting::new();
        crate::decode_streaming(&enc, &mut sink).expect("streaming decode");
        let streamed: Vec<u8> = sink.fragments.concat();
        assert_eq!(streamed, data);
        assert_eq!(
            crate::decode(&enc).unwrap(),
            streamed,
            "streamed bytes equal the whole-Vec output"
        );
    }
}

/// A write failure surfaces as [`Bzippy2Error::Io`] and stops the decode.
#[test]
fn streaming_write_failure_is_an_io_error() {
    let enc = crate::encode_wrapper(&text(200_000), 1).unwrap();
    for limit in [0usize, 1, 1234] {
        let mut sink = Collecting::new();
        sink.fail_from = Some(limit);
        let err = crate::decode_streaming(&enc, &mut sink).unwrap_err();
        assert!(
            matches!(err, Bzippy2Error::Io(_)),
            "sink failure at byte {limit} must surface as Io"
        );
    }
}

/// Opt-in staged corpora through the streaming route too: every `.bz2` in
/// `BZIPPY2_CORPUS_DIR` must stream exactly its whole-Vec output.
#[test]
fn staged_corpora_stream_identically() {
    let Ok(dir) = std::env::var("BZIPPY2_CORPUS_DIR") else {
        return;
    };
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|e| e == "bz2") {
            let enc = std::fs::read(&path).unwrap();
            let streamed = stream_decode(&enc).unwrap();
            assert!(
                streamed == crate::decode(&enc).unwrap(),
                "{}: streaming differs",
                path.display()
            );
        }
    }
}

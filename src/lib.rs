//! bzippy2 — Pure-Rust BZip2 compression, part of the 7zippy umbrella.
//!
//! Encode and decode are native (`src/encode.rs`, `src/sais.rs`,
//! `src/decode.rs`). The `bzip2` crate (libbz2-rs-sys) stays as the
//! reference for the equivalence tests and as the `encode_wrapper` bench
//! baseline. The `ffi-anchor` feature builds canonical libbzip2 from
//! `vendor/bzip2` as a measurement oracle (see `study/ffi-anchor-encode.md`).

#![deny(unsafe_op_in_unsafe_fn)]

mod decode;
mod encode;
pub mod error;
#[cfg(feature = "ffi-anchor")]
#[doc(hidden)]
pub mod ffi_anchor;
mod hugebuf;
mod randtable;
mod sais;

#[cfg(test)]
mod tests;

use std::io::Read;

use bzip2::read::BzEncoder;
use bzip2::Compression;

pub use error::{Bzippy2Error, Bzippy2Result};

/// Compress `input` bytes using BZip2: one stream of `level` * 100k blocks.
///
/// `level` should be in `1..=9`; values outside this range are clamped. The
/// output is a standard bzip2 stream (libbzip2's table scheme, so its size
/// matches libbzip2 at the same level).
///
/// # Errors
/// Currently infallible; the `Result` keeps the Phase 1 signature.
pub fn encode(input: &[u8], level: u32) -> Bzippy2Result<Vec<u8>> {
    Ok(encode::encode(input, level, None))
}

/// [`encode`], also reporting wall time per encode stage. Instrumentation
/// for benchmarks; not a stable API.
#[doc(hidden)]
pub fn encode_with_phase_times(input: &[u8], level: u32) -> (Vec<u8>, EncPhaseTimes) {
    let mut t = EncPhaseTimes::default();
    let out = encode::encode(input, level, Some(&mut t));
    (out, t)
}

#[doc(hidden)]
pub use encode::EncPhaseTimes;

/// The Phase 1 wrapper encoder (`bzip2` crate backend). Kept as a bench
/// baseline; not a stable API.
#[doc(hidden)]
pub fn encode_wrapper(input: &[u8], level: u32) -> Bzippy2Result<Vec<u8>> {
    let level = level.clamp(1, 9);
    let compression = Compression::new(level);
    let cursor = std::io::BufReader::new(input);
    let mut encoder = BzEncoder::new(cursor, compression);
    let mut out = Vec::new();
    encoder
        .read_to_end(&mut out)
        .map_err(|e| Bzippy2Error::Backend(e.to_string()))?;
    Ok(out)
}

/// Decompress BZip2-compressed `input` bytes.
///
/// Decodes the first BZip2 stream in `input`; bytes after its end-of-stream
/// marker are ignored. Output and accept/reject behaviour match libbzip2.
///
/// # Errors
/// Returns [`Bzippy2Error::Backend`] if the stream is corrupt or truncated.
pub fn decode(input: &[u8]) -> Bzippy2Result<Vec<u8>> {
    decode::decode(input, None)
}

/// [`decode`], also reporting wall time per decode stage. Instrumentation
/// for benchmarks; not a stable API.
#[doc(hidden)]
pub fn decode_with_phase_times(input: &[u8]) -> (Bzippy2Result<Vec<u8>>, decode::PhaseTimes) {
    let mut t = decode::PhaseTimes::default();
    let r = decode::decode(input, Some(&mut t));
    (r, t)
}

#[doc(hidden)]
pub use decode::PhaseTimes;

/// Decompress BZip2-compressed `input`, writing the output to `out`
/// incrementally: one `write_all` per decoded BZip2 block, so the engine
/// never holds the whole output — its memory stays at block-window scale
/// (the block-sized decode windows plus one block's expansion), where the
/// whole-Vec [`decode`] holds every decoded byte.
///
/// The bytes written are exactly [`decode`]'s output, in order, and the
/// accept/reject behaviour matches [`decode`] on every input (including
/// malformed ones); bytes after the first stream's end-of-stream marker are
/// ignored, like [`decode`]. A write failure aborts the decode with the
/// underlying [`Bzippy2Error::Io`]; a corrupt or truncated stream fails the
/// way [`decode`] reports it.
///
/// # Errors
/// Returns [`Bzippy2Error::Backend`] if the stream is corrupt or truncated,
/// and [`Bzippy2Error::Io`] if `out` fails.
///
/// ```
/// let packed = bzippy2::encode(b"hello bzip2", 6).unwrap();
/// let mut out = Vec::new();
/// bzippy2::decode_streaming(&packed, &mut out).unwrap();
/// assert_eq!(out, b"hello bzip2");
/// ```
pub fn decode_streaming<W: std::io::Write>(input: &[u8], out: &mut W) -> Bzippy2Result<()> {
    decode::decode_into(input, out, None)
}

//! bzippy2 — Pure-Rust BZip2 compression, part of the 7zippy umbrella.
//!
//! Decode is native (see [`decode`] and `src/decode.rs`); encode is still the
//! Phase 1 wrapper around the `bzip2` crate (libbzip2-rs pure-Rust backend).

#![deny(unsafe_op_in_unsafe_fn)]

mod decode;
pub mod error;
mod hugebuf;
mod randtable;

#[cfg(test)]
mod tests;

use std::io::Read;

use bzip2::read::BzEncoder;
use bzip2::Compression;

pub use error::{Bzippy2Error, Bzippy2Result};

/// Compress `input` bytes using BZip2.
///
/// `level` should be in `1..=9`; values outside this range are clamped.
///
/// # Errors
/// Returns [`Bzippy2Error::Backend`] if the bzip2 stream cannot be written.
pub fn encode(input: &[u8], level: u32) -> Bzippy2Result<Vec<u8>> {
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

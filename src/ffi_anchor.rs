//! FFI anchor: the canonical libbzip2 C implementation (`vendor/bzip2`, built
//! unmodified by `build.rs` under the `ffi-anchor` feature). A measurement
//! oracle and a third, independent decoder for the encoder's identity gates.
//! Not part of the shipped crate.

use std::os::raw::{c_char, c_int, c_uint, c_ulonglong};

extern "C" {
    fn anchor_compress(
        dst: *mut c_char,
        dst_len: *mut c_uint,
        src: *const c_char,
        src_len: c_uint,
        level: c_int,
        phases: *mut c_ulonglong,
    ) -> c_int;
    fn anchor_decompress(
        dst: *mut c_char,
        dst_len: *mut c_uint,
        src: *const c_char,
        src_len: c_uint,
    ) -> c_int;
    fn anchor_fallback_blocks() -> c_int;
}

/// Wall time per encode section, in nanoseconds. Same split as
/// [`crate::EncPhaseTimes`].
#[derive(Clone, Copy, Debug, Default)]
pub struct CPhases {
    pub bwt: u64,
    pub mtf: u64,
    pub tables: u64,
    pub sel_lens: u64,
    pub symbols: u64,
    pub total: u64,
    /// Blocks where mainSort gave up and fallbackSort ran (its time is in `bwt`).
    pub fallback_blocks: u32,
}

impl CPhases {
    /// RLE1 + block CRC + buffer copies: everything outside the block coder.
    pub fn rle1_crc(&self) -> u64 {
        self.total
            .saturating_sub(self.bwt + self.mtf + self.tables + self.sel_lens + self.symbols)
    }
}

fn compress_impl(input: &[u8], level: u32, phases: Option<&mut [u64; 6]>) -> Vec<u8> {
    // libbzip2's documented bound: 1% + 600 bytes.
    let cap = input.len() + input.len() / 100 + 600;
    let mut out = vec![0u8; cap];
    let mut len = cap as c_uint;
    let p = phases.map_or(std::ptr::null_mut(), |p| p.as_mut_ptr() as *mut c_ulonglong);
    // SAFETY: buffers are valid for the lengths passed; the C side writes at
    // most `len` bytes and stores the produced length back.
    let r = unsafe {
        anchor_compress(
            out.as_mut_ptr() as *mut c_char,
            &mut len,
            input.as_ptr() as *const c_char,
            input.len() as c_uint,
            level.clamp(1, 9) as c_int,
            p,
        )
    };
    assert_eq!(r, 0, "libbzip2 compress failed: {r}");
    out.truncate(len as usize);
    out
}

/// Compress with libbzip2 (workFactor 30, verbosity 0).
pub fn compress(input: &[u8], level: u32) -> Vec<u8> {
    compress_impl(input, level, None)
}

/// Compress with libbzip2 and report per-section wall time. Runs at
/// verbosity 3 so the stage-boundary prints become timestamps.
pub fn compress_timed(input: &[u8], level: u32) -> (Vec<u8>, CPhases) {
    let mut a = [0u64; 6];
    let out = compress_impl(input, level, Some(&mut a));
    // SAFETY: reads a C int set by the call above.
    let fb = unsafe { anchor_fallback_blocks() } as u32;
    let p = CPhases {
        bwt: a[0],
        mtf: a[1],
        tables: a[2],
        sel_lens: a[3],
        symbols: a[4],
        total: a[5],
        fallback_blocks: fb,
    };
    (out, p)
}

/// Decompress with libbzip2. `expected_len` sizes the output buffer exactly;
/// returns the libbzip2 error code on failure.
pub fn decompress(input: &[u8], expected_len: usize) -> Result<Vec<u8>, i32> {
    let mut out = vec![0u8; expected_len.max(1)];
    let mut len = out.len() as c_uint;
    // SAFETY: as in compress_impl.
    let r = unsafe {
        anchor_decompress(
            out.as_mut_ptr() as *mut c_char,
            &mut len,
            input.as_ptr() as *const c_char,
            input.len() as c_uint,
        )
    };
    if r != 0 {
        return Err(r);
    }
    out.truncate(len as usize);
    Ok(out)
}

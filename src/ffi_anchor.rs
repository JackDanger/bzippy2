//! FFI anchor: the canonical libbzip2 C implementation (`vendor/bzip2`, built
//! unmodified by `build.rs` under the `ffi-anchor` feature), plus the three
//! audited competitors built from `external/{bzip3,7zip,libarchive}`:
//! `bz3` (whole-buffer `bz3_compress`/`bz3_decompress`), 7-Zip's BZip2 coder
//! C++ classes (via `ffi/z7_anchor.cpp`) and libarchive's bzip2 read/write
//! filters (via `ffi/la_anchor.c`). All are measurement oracles for the
//! confidence audit; none are part of the shipped crate.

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

    // ffi/z7_anchor.cpp: 7-Zip's BZip2 coder classes
    fn z7_bzip2_encode(
        src: *const u8,
        src_len: usize,
        dst: *mut u8,
        dst_cap: usize,
        dst_len: *mut usize,
        block_size_mult: u32,
    ) -> c_int;
    fn z7_bzip2_decode(
        src: *const u8,
        src_len: usize,
        dst: *mut u8,
        dst_cap: usize,
        dst_len: *mut usize,
    ) -> c_int;

    // external/bzip3/src/libbz3.c
    fn bz3_bound(input_size: usize) -> usize;
    fn bz3_compress(
        block_size: u32,
        input: *const u8,
        out: *mut u8,
        input_size: usize,
        out_size: *mut usize,
    ) -> c_int;
    fn bz3_decompress(
        input: *const u8,
        out: *mut u8,
        input_size: usize,
        out_size: *mut usize,
    ) -> c_int;

    // ffi/la_anchor.c: libarchive bzip2 filters
    fn la_bzip2_read(src: *const u8, src_len: usize, dst: *mut u8, dst_cap: usize) -> isize;
    fn la_bzip2_write(
        src: *const u8,
        src_len: usize,
        level: c_int,
        dst: *mut u8,
        dst_cap: usize,
    ) -> isize;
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

/// Competitor oracles (`external/` submodules, bench-only). The block/tuning
/// parameters are the matched settings for the grid: bzip2 `-6` / 7-Zip
/// `-md=600k` / bzip3 `586 KiB` blocks are all 600k-class block sizes.
pub mod competitors {
    use std::os::raw::c_int;

    use super::{bz3_bound, bz3_compress, bz3_decompress as bz3_decompress_c};
    use super::{la_bzip2_read, la_bzip2_write, z7_bzip2_decode, z7_bzip2_encode};

    /// bzip2's `.bz2` overhead bound (1% + 600 bytes).
    fn cap(src_len: usize) -> usize {
        src_len + src_len / 100 + 600
    }

    /// 7-Zip's BZip2 CEncoder at a `.bz2` level (1..=9); `kDictionarySize`
    /// in bytes like 7-Zip's own `-md` prop. Returns Err on tool failure.
    pub fn z7_compress(input: &[u8], level: u32) -> Result<Vec<u8>, i32> {
        let mut out = vec![0u8; cap(input.len())];
        let mut len = 0usize;
        // SAFETY: buffers sized exactly as the C side reads/writes them.
        let r = unsafe {
            z7_bzip2_encode(
                input.as_ptr(),
                input.len(),
                out.as_mut_ptr(),
                out.len(),
                &mut len,
                level.clamp(1, 9),
            )
        };
        if r != 0 {
            return Err(r);
        }
        out.truncate(len);
        Ok(out)
    }

    /// 7-Zip's BZip2 CDecoder on a complete `.bz2` stream (with BZh magic).
    pub fn z7_decompress(input: &[u8], expected_len: usize) -> Result<Vec<u8>, i32> {
        let mut out = vec![0u8; expected_len];
        let mut len = 0usize;
        // SAFETY: as above.
        let r = unsafe {
            z7_bzip2_decode(
                input.as_ptr(),
                input.len(),
                out.as_mut_ptr(),
                out.len(),
                &mut len,
            )
        };
        if r != 0 {
            return Err(r);
        }
        out.truncate(len);
        Ok(out)
    }

    /// bzip3's `bz3_compress` at a 586 KiB block size (`1024 * 586` bytes,
    /// what `bzip3 -b 586` passes): the 600k-class block of the matched
    /// settings. Its `.bz3` framing differs from `.bz2`; separate grid lane.
    pub fn bz3(input: &[u8]) -> Result<Vec<u8>, i32> {
        let bound = unsafe { bz3_bound(input.len()) };
        let mut out = vec![0u8; bound];
        let mut len = out.len();
        // SAFETY: buffers sized per `bz3_bound` as documented.
        let r = unsafe {
            bz3_compress(
                586 * 1024,
                input.as_ptr(),
                out.as_mut_ptr(),
                input.len(),
                &mut len,
            )
        };
        if r != 0 {
            return Err(r);
        }
        out.truncate(len);
        Ok(out)
    }

    /// bzip3's `bz3_decompress` on a `.bz3` stream.
    pub fn bz3_decompress(input: &[u8], expected_len: usize) -> Result<Vec<u8>, i32> {
        let mut out = vec![0u8; expected_len];
        let mut len = out.len();
        // SAFETY: `out` holds at least the original size.
        let r =
            unsafe { bz3_decompress_c(input.as_ptr(), out.as_mut_ptr(), input.len(), &mut len) };
        if r != 0 {
            return Err(r);
        }
        out.truncate(len);
        Ok(out)
    }

    /// libarchive's bzip2 read path (`archive_read_open_memory` +
    /// `archive_read_data`) over a complete `.bz2` stream.
    pub fn libarchive_decompress(input: &[u8], expected_len: usize) -> Result<Vec<u8>, isize> {
        let mut out = vec![0u8; expected_len.max(1)];
        // SAFETY: the C shim reads `src_len` and writes at most `dst_cap`.
        let r = unsafe { la_bzip2_read(input.as_ptr(), input.len(), out.as_mut_ptr(), out.len()) };
        if r < 0 {
            return Err(r);
        }
        out.truncate(r as usize);
        Ok(out)
    }

    /// libarchive's bzip2 write filter (`compression-level` 1..9) into a
    /// memory sink. The filter wraps BZ2_bzCompress, so the row also measures
    /// libarchive's own chunking on top of the same cryptographic gist as the
    /// `(bzip2 C)` row.
    pub fn libarchive_compress(input: &[u8], level: u32) -> Result<Vec<u8>, isize> {
        let mut out = vec![0u8; cap(input.len()) + 64];
        // SAFETY: the C shim writes at most `dst_cap` and returns -4 on full.
        let r = unsafe {
            la_bzip2_write(
                input.as_ptr(),
                input.len(),
                level.clamp(1, 9) as c_int,
                out.as_mut_ptr(),
                out.len(),
            )
        };
        if r < 0 {
            return Err(r);
        }
        out.truncate(r as usize);
        Ok(out)
    }
}

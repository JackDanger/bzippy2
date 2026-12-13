//! Native BZip2 decoder.
//!
//! Behaviour-exact with libbzip2 (and its Rust port `libbz2-rs-sys`, the
//! Phase 1 backend) on every input, including malformed ones: the same
//! header/selector/code-length checks in the same order, the same canonical
//! `limit/base/perm` Huffman semantics, the same persistent `perm` and
//! `seqToUnseq` state across blocks, and the same RLE1 tokenisation. The
//! speed comes from *how* each stage runs, not from what it accepts:
//!
//! 1. **Bit reader** — 64-bit MSB-first buffer refilled 8 bytes at a time
//!    (libbzip2 pulls one byte per refill through a resumable state machine).
//! 2. **Huffman** — a 2^12-entry lookup table per coding group resolves one
//!    symbol per probe; each entry is computed by *running libbzip2's own
//!    `limit/base/perm` walk* on that 12-bit prefix, so table and walk agree
//!    by construction, even for incomplete or over-subscribed code sets. Codes
//!    longer than 12 bits (and error cases) drop to the exact bit-by-bit walk.
//! 3. **Inverse BWT** — the walk is a chain of dependent loads into a
//!    block-sized (up to 3.6 MB) link table, so it is TLB- and cache-miss
//!    bound. The table lives in 2 MiB-aligned memory advised for transparent
//!    huge pages (see `hugebuf.rs`); with 4 KiB pages nearly every step is
//!    also a TLB miss. (A two-ended walk using a
//!    second, backward link table was tried and is slower: doubling the
//!    working set past L2 costs more than the second miss chain wins.)
//! 4. **RLE1 + CRC** — un-RLE1 runs as a separate linear pass (with a 3-byte
//!    skip scan for 4-byte runs and bulk copies between them); the block CRC
//!    runs slicing-by-8 over the finished output.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use crate::error::{Bzippy2Error, Bzippy2Result};
use crate::hugebuf::HugeBuf;
use crate::randtable::RNUMS;

const MAX_GROUPS: usize = 6;
const MAX_ALPHA: usize = 258;
const MAX_CODE_LEN: usize = 23;
const MAX_SELECTORS: usize = 2 + 900_000 / 50;
const G_SIZE: u32 = 50;
const LUT_BITS: u32 = 12;
const LUT_SIZE: usize = 1 << LUT_BITS;

/// Same text the Phase 1 backend surfaced for these failures.
const MSG_DATA: &str = "bzip2: invalid data";
const MSG_MAGIC: &str = "bzip2: bz2 header missing";
const MSG_EOF: &str = "decompression not finished but EOF reached";

fn data_err() -> Bzippy2Error {
    Bzippy2Error::Backend(MSG_DATA.into())
}

/// Wall time spent per decode stage, summed over blocks (instrumentation for
/// the decode-wall attribution; see STATUS.md).
#[doc(hidden)]
#[derive(Debug, Default, Clone, Copy)]
pub struct PhaseTimes {
    /// Block header, selectors, code lengths, table builds, Huffman + MTF + RLE2.
    pub huffman_mtf: Duration,
    /// Counting sort / scatter building the BWT link tables.
    pub bwt_build: Duration,
    /// The inverse-BWT pointer chase.
    pub bwt_walk: Duration,
    /// De-randomisation (if any), RLE1 expansion and block CRC.
    pub rle1_crc: Duration,
}

// ---------------------------------------------------------------- bit reader

struct Bits<'a> {
    data: &'a [u8],
    /// Next byte of `data` to load (may run past the end: zero padding).
    pos: usize,
    /// Pending bits, MSB-aligned.
    buf: u64,
    /// Number of valid bits in `buf`.
    cnt: u32,
}

impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            buf: 0,
            cnt: 0,
        }
    }

    /// Ensure at least 56 valid bits (zero bits past the end of input).
    #[inline(always)]
    fn refill(&mut self) {
        if self.cnt >= 32 {
            return;
        }
        if let Some(chunk) = self.data.get(self.pos..self.pos + 8) {
            let w = u64::from_be_bytes(chunk.try_into().unwrap());
            self.buf |= w >> self.cnt;
            self.pos += ((63 - self.cnt) >> 3) as usize;
            self.cnt |= 56;
        } else {
            while self.cnt <= 56 {
                let b = self.data.get(self.pos).copied().unwrap_or(0);
                self.buf |= u64::from(b) << (56 - self.cnt);
                self.pos += 1;
                self.cnt += 8;
            }
        }
    }

    #[inline(always)]
    fn peek(&self, n: u32) -> u32 {
        (self.buf >> (64 - n)) as u32
    }

    #[inline(always)]
    fn consume(&mut self, n: u32) {
        self.buf <<= n;
        self.cnt -= n;
    }

    /// Read `n` (1..=32) bits.
    #[inline(always)]
    fn get(&mut self, n: u32) -> u32 {
        self.refill();
        let v = self.peek(n);
        self.consume(n);
        v
    }

    #[inline(always)]
    fn bit(&mut self) -> bool {
        self.get(1) != 0
    }

    /// True once more bits were consumed than the input holds: libbzip2 would
    /// have stopped and asked for more input before this point.
    /// The input's byte length (cheap gate input for the pipeline).
    fn len(&self) -> usize {
        self.data.len()
    }

    fn overrun(&self) -> bool {
        (self.pos as u64) * 8 - u64::from(self.cnt) > (self.data.len() as u64) * 8
    }
}

// ------------------------------------------------------------------- CRC

const fn crc_tables() -> [[u32; 256]; 8] {
    let mut t = [[0u32; 256]; 8];
    let mut i = 0;
    while i < 256 {
        let mut c = (i as u32) << 24;
        let mut k = 0;
        while k < 8 {
            c = if c & 0x8000_0000 != 0 {
                (c << 1) ^ 0x04c1_1db7
            } else {
                c << 1
            };
            k += 1;
        }
        t[0][i] = c;
        i += 1;
    }
    let mut s = 1;
    while s < 8 {
        let mut i = 0;
        while i < 256 {
            let p = t[s - 1][i];
            t[s][i] = (p << 8) ^ t[0][(p >> 24) as usize];
            i += 1;
        }
        s += 1;
    }
    t
}

static CRC: [[u32; 256]; 8] = crc_tables();

/// BZip2 (MSB-first, poly 0x04c11db7) CRC update, slicing-by-8.
pub(crate) fn crc_update(mut crc: u32, data: &[u8]) -> u32 {
    let (chunks, rest) = data.as_chunks::<8>();
    for c in chunks {
        let x = crc ^ u32::from_be_bytes([c[0], c[1], c[2], c[3]]);
        crc = CRC[7][(x >> 24) as usize]
            ^ CRC[6][((x >> 16) & 0xff) as usize]
            ^ CRC[5][((x >> 8) & 0xff) as usize]
            ^ CRC[4][(x & 0xff) as usize]
            ^ CRC[3][c[4] as usize]
            ^ CRC[2][c[5] as usize]
            ^ CRC[1][c[6] as usize]
            ^ CRC[0][c[7] as usize];
    }
    for &b in rest {
        crc = (crc << 8) ^ CRC[0][((crc >> 24) ^ u32::from(b)) as usize];
    }
    crc
}

// --------------------------------------------------------------- Huffman

/// One coding group: libbzip2's canonical tables plus the lookup table.
struct Group {
    limit: [i32; MAX_ALPHA],
    base: [i32; MAX_ALPHA],
    /// Persistent across blocks, like libbzip2's (stale tail entries are
    /// reachable from malformed code sets, so they must match).
    perm: [u16; MAX_ALPHA],
    min_len: u8,
    /// `sym << 5 | len` (sym <= 257, len <= 12); `len == 0` means "take the
    /// exact slow walk". u16 keeps all six tables (48 KiB) in L1.
    lut: [u16; LUT_SIZE],
}

impl Group {
    fn new() -> Self {
        Self {
            limit: [0; MAX_ALPHA],
            base: [0; MAX_ALPHA],
            perm: [0; MAX_ALPHA],
            min_len: 0,
            lut: [0; LUT_SIZE],
        }
    }

    /// Port of libbzip2 `BZ2_hbCreateDecodeTables`, then the lookup table.
    fn build(&mut self, length: &[u8]) {
        let min_len = length.iter().copied().min().unwrap_or(32);
        let max_len = length.iter().copied().max().unwrap_or(0);
        self.min_len = min_len;

        let mut pp = 0;
        for i in min_len..=max_len {
            for (j, &e) in length.iter().enumerate() {
                if e == i {
                    self.perm[pp] = j as u16;
                    pp += 1;
                }
            }
        }
        self.base[..MAX_CODE_LEN].fill(0);
        for &l in length {
            self.base[usize::from(l) + 1] += 1;
        }
        for i in 1..MAX_CODE_LEN {
            self.base[i] += self.base[i - 1];
        }
        self.limit[..MAX_CODE_LEN].fill(0);
        let mut vec = 0i32;
        for i in usize::from(min_len)..=usize::from(max_len) {
            vec += self.base[i + 1] - self.base[i];
            self.limit[i] = vec - 1;
            vec <<= 1;
        }
        for i in usize::from(min_len)..usize::from(max_len) {
            self.base[i + 1] = 2 * (self.limit[i] + 1) - self.base[i + 1];
        }

        // Lookup table: replay the canonical walk on every 12-bit prefix.
        // The walk's outcome depends only on the bits it examined, so one
        // walk fills the whole range of prefixes sharing those bits.
        let mut v = 0u32;
        while v < LUT_SIZE as u32 {
            let (entry, used) = self.walk_prefix(v);
            let span = 1usize << (LUT_BITS - used);
            self.lut[v as usize..v as usize + span].fill(entry);
            v += span as u32;
        }
    }

    /// libbzip2's walk on the top bits of the 12-bit prefix `v`: returns the
    /// table entry (0 = undecidable in 12 bits, or an error the slow walk
    /// will report) and how many leading bits of `v` the walk examined.
    fn walk_prefix(&self, v: u32) -> (u16, u32) {
        let mut zn = u32::from(self.min_len);
        if zn == 0 || zn > LUT_BITS {
            return (0, 0);
        }
        let mut zvec = (v >> (LUT_BITS - zn)) as i32;
        loop {
            if zn > 20 {
                return (0, LUT_BITS);
            }
            if zvec <= self.limit[zn as usize] {
                let idx = zvec - self.base[zn as usize];
                return match usize::try_from(idx).ok().and_then(|i| self.perm.get(i)) {
                    Some(&sym) => ((sym << 5) | zn as u16, zn),
                    None => (0, zn),
                };
            }
            zn += 1;
            if zn > LUT_BITS {
                return (0, LUT_BITS);
            }
            zvec = (zvec << 1) | ((v >> (LUT_BITS - zn)) & 1) as i32;
        }
    }

    /// The exact libbzip2 bit-at-a-time walk (`GET_MTF_VAL`).
    #[cold]
    fn slow(&self, bits: &mut Bits) -> Bzippy2Result<u16> {
        let mut zn = u32::from(self.min_len);
        let mut zvec = bits.get(zn) as i32;
        loop {
            if zn > 20 {
                return Err(data_err());
            }
            if zvec <= self.limit[zn as usize] {
                let idx = zvec - self.base[zn as usize];
                return usize::try_from(idx)
                    .ok()
                    .and_then(|i| self.perm.get(i))
                    .copied()
                    .ok_or_else(data_err);
            }
            zn += 1;
            zvec = (zvec << 1) | bits.get(1) as i32;
        }
    }
}

// --------------------------------------------------------------- decoder

struct Decoder {
    groups: Vec<Group>,
    /// Persistent across blocks, like libbzip2's.
    seq_to_unseq: [u8; 256],
    selector: Vec<u8>,
    /// BWT last column (block bytes, after MTF/RLE2), then reused for the
    /// walk output.
    ll: Vec<u8>,
    tt: HugeBuf,
}

impl Decoder {
    fn new(block_max: usize) -> Self {
        Self {
            groups: (0..MAX_GROUPS).map(|_| Group::new()).collect(),
            seq_to_unseq: [0; 256],
            selector: vec![0; MAX_SELECTORS],
            ll: vec![0; block_max],
            tt: HugeBuf::new(0),
        }
    }

    /// Decode one block's entropy layer into `self.ll`. Returns
    /// `(nblock, orig_ptr, randomised, counts)`.
    fn read_block(&mut self, bits: &mut Bits) -> Bzippy2Result<(usize, usize, bool, [u32; 256])> {
        let block_max = self.ll.len();
        let randomised = bits.bit();
        let orig_ptr = bits.get(24) as usize;
        if orig_ptr > 10 + block_max {
            return Err(data_err());
        }

        // Symbol map.
        let in_use16 = bits.get(16);
        let mut n_in_use = 0usize;
        for i in 0..16 {
            if in_use16 & (0x8000 >> i) != 0 {
                let w = bits.get(16);
                for j in 0..16 {
                    if w & (0x8000 >> j) != 0 {
                        self.seq_to_unseq[n_in_use] = (i * 16 + j) as u8;
                        n_in_use += 1;
                    }
                }
            }
        }
        if n_in_use == 0 {
            return Err(data_err());
        }
        let alpha_size = n_in_use + 2;

        // Selectors.
        let n_groups = bits.get(3) as usize;
        if !(2..=6).contains(&n_groups) {
            return Err(data_err());
        }
        let n_selectors = bits.get(15) as usize;
        if n_selectors < 1 {
            return Err(data_err());
        }
        let mut pos: [u8; 6] = [0, 1, 2, 3, 4, 5];
        // Selectors past MAX_SELECTORS are read (and validated) but dropped.
        for i in 0..n_selectors {
            let mut j = 0usize;
            while bits.bit() {
                j += 1;
                if j >= n_groups {
                    return Err(data_err());
                }
            }
            if let Some(slot) = self.selector.get_mut(i) {
                let v = pos[j];
                pos.copy_within(0..j, 1);
                pos[0] = v;
                *slot = v;
            }
        }
        let n_selectors = n_selectors.min(MAX_SELECTORS);

        // Code lengths.
        let mut len = [[0u8; MAX_ALPHA]; MAX_GROUPS];
        for lens in len.iter_mut().take(n_groups) {
            let mut curr = bits.get(5) as u8;
            for l in lens.iter_mut().take(alpha_size) {
                loop {
                    if !(1..=20).contains(&curr) {
                        return Err(data_err());
                    }
                    if !bits.bit() {
                        break;
                    }
                    if bits.bit() {
                        curr -= 1;
                    } else {
                        curr += 1;
                    }
                }
                *l = curr;
            }
        }
        for (g, lens) in self.groups.iter_mut().zip(len.iter()).take(n_groups) {
            g.build(&lens[..alpha_size]);
        }

        // MTF values. The MTF list holds unseq'd bytes directly.
        let eob = (n_in_use + 1) as u32;
        let mut mtf = [0u8; 256];
        for (i, m) in mtf.iter_mut().enumerate() {
            *m = self.seq_to_unseq[i];
        }
        let mut counts = [0u32; 256];
        let ll = &mut self.ll[..];
        let mut nblock = 0usize;
        let mut es = 0usize;
        let mut log_n = 0u32;
        let mut group_no = 0usize;
        let mut group_pos = 0u32;
        let mut group = &self.groups[0];
        loop {
            if group_pos == 0 {
                if group_no >= n_selectors {
                    return Err(data_err());
                }
                group = &self.groups[usize::from(self.selector[group_no])];
                group_no += 1;
                group_pos = G_SIZE;
            }
            group_pos -= 1;

            bits.refill();
            let e = u32::from(group.lut[bits.peek(LUT_BITS) as usize]);
            let sym = if e & 31 != 0 {
                bits.consume(e & 31);
                e >> 5
            } else {
                u32::from(group.slow(bits)?)
            };

            if sym <= 1 {
                // RUNA / RUNB
                if log_n >= 21 {
                    return Err(data_err());
                }
                es += ((sym + 1) as usize) << log_n;
                log_n += 1;
                continue;
            }
            if es > 0 {
                let uc = mtf[0];
                let run = ll.get_mut(nblock..nblock + es).ok_or_else(data_err)?;
                run.fill(uc);
                counts[usize::from(uc)] += es as u32;
                nblock += es;
                es = 0;
                log_n = 0;
            }
            if sym == eob {
                break;
            }
            if nblock >= block_max {
                return Err(data_err());
            }
            let nn = (sym - 1) as usize;
            if nn >= 256 {
                // Only reachable through stale `perm` entries of a crafted
                // stream; libbzip2-rs indexes out of bounds here.
                return Err(data_err());
            }
            let uc = mtf[nn];
            if nn < 16 {
                // Short shifts dominate; keep them off the memmove call.
                let mut k = nn;
                while k > 0 {
                    mtf[k] = mtf[k - 1];
                    k -= 1;
                }
            } else {
                mtf.copy_within(0..nn, 1);
            }
            mtf[0] = uc;
            ll[nblock] = uc;
            counts[usize::from(uc)] += 1;
            nblock += 1;
        }

        if orig_ptr >= nblock {
            return Err(data_err());
        }
        Ok((nblock, orig_ptr, randomised, counts))
    }

    /// Build the link table and walk it, leaving the block's pre-RLE1
    /// bytes in `self.ll[..n]`.
    fn inverse_bwt(
        &mut self,
        n: usize,
        orig_ptr: usize,
        counts: &[u32; 256],
        times: &mut Option<PhaseTimes>,
    ) {
        let t0 = times.as_ref().map(|_| Instant::now());
        let mut cf = [0u32; 256];
        let mut sum = 0u32;
        for (c, &k) in cf.iter_mut().zip(counts.iter()) {
            *c = sum;
            sum += k;
        }
        if self.tt.len() < n {
            // Grows to the largest block seen in this stream.
            self.tt = HugeBuf::new(n);
        }
        // tt[j] = (i << 8) | L[i] where row j of the sorted matrix continues at
        // row i: one load yields both the output byte and the next index.
        let tt = &mut self.tt.as_mut_slice()[..n];
        for (i, &c) in self.ll[..n].iter().enumerate() {
            let j = cf[usize::from(c)];
            cf[usize::from(c)] = j + 1;
            tt[j as usize] = ((i as u32) << 8) | u32::from(c);
        }
        let t1 = times.as_ref().map(|_| Instant::now());

        // out[k] = L[T^(k+1)(orig)], exactly libbzip2's walk order.
        let mut p = orig_ptr;
        for o in self.ll[..n].iter_mut() {
            let v = tt[p];
            *o = v as u8;
            p = (v >> 8) as usize;
        }
        if let (Some(t), Some(t0), Some(t1)) = (times.as_mut(), t0, t1) {
            t.bwt_build += t1 - t0;
            t.bwt_walk += t1.elapsed();
        }
    }
}

/// Undo legacy block randomisation (libbzip2 `BZ_RAND_UPD_MASK`).
fn derandomise(w: &mut [u8]) {
    let mut n_to_go = 0u16;
    let mut t_pos = 0usize;
    for b in w.iter_mut() {
        if n_to_go == 0 {
            n_to_go = RNUMS[t_pos];
            t_pos = (t_pos + 1) & 511;
        }
        n_to_go -= 1;
        *b ^= u8::from(n_to_go == 1);
    }
}

/// RLE1 expansion of one block, libbzip2 tokenisation: after four equal
/// bytes the next byte is a repeat count.
fn unrle1(w: &[u8], out: &mut Vec<u8>) -> Bzippy2Result<()> {
    let n = w.len();
    let mut start = 0;
    let mut i = 0;
    while i + 4 <= n {
        if w[i + 3] != w[i + 2] {
            i += 3;
        } else if w[i + 2] != w[i + 1] {
            i += 2;
        } else if w[i + 1] != w[i] {
            i += 1;
        } else {
            let c = w[i];
            let &count = w.get(i + 4).ok_or_else(data_err)?;
            out.extend_from_slice(&w[start..i]);
            out.resize(out.len() + 4 + usize::from(count), c);
            i += 5;
            start = i;
        }
    }
    out.extend_from_slice(&w[start..]);
    Ok(())
}

/// Decode one BZip2 stream; trailing bytes after it are ignored.
pub(crate) fn decode(input: &[u8], times: Option<&mut PhaseTimes>) -> Bzippy2Result<Vec<u8>> {
    let mut bits = Bits::new(input);
    let mut local = times.as_ref().map(|_| PhaseTimes::default());
    // A guess (BZip2 is usually 3-5x); capped so huge inputs grow on demand.
    let capacity = input.len().saturating_mul(4).min(1 << 28);
    let res = decode_stream(
        &mut bits,
        &mut local,
        true,
        Dest::Whole(Vec::with_capacity(capacity)),
    );
    if let (Some(t), Some(l)) = (times, local) {
        *t = l;
    }
    match res {
        // Anything found past the end of input is really "ran out of input".
        Err(_) if bits.overrun() => Err(Bzippy2Error::Backend(MSG_EOF.into())),
        r => r.map(|dest| match dest {
            Dest::Whole(out) => out,
            Dest::Stream { .. } => unreachable!("decode only streams into Dest::Whole"),
        }),
    }
}

/// [`decode`] streaming: every decoded block is handed to `w` as one write,
/// and nothing past that write is held — the engine keeps its fixed decode
/// windows (block-sized `ll`, the inverse-BWT link table, one per-block
/// scratch) but never the whole output. The bytes written are exactly
/// [`decode`]'s output, in order, including the accept/reject behaviour and
/// error messages of the whole-Vec route.
pub(crate) fn decode_into(
    input: &[u8],
    w: &mut dyn Write,
    times: Option<&mut PhaseTimes>,
) -> Bzippy2Result<()> {
    let mut bits = Bits::new(input);
    match times {
        // The instrumented lane (phase-time bench callers) keeps the serial
        // loop so `--phases` stays a per-stage timeline.
        Some(_) => {
            let mut local = Some(PhaseTimes::default());
            let res = decode_stream(
                &mut bits,
                &mut local,
                true,
                Dest::Stream {
                    w,
                    block: Vec::new(),
                },
            );
            if let (Some(t), Some(l)) = (times, local) {
                *t = l;
            }
            match res {
                Err(_) if bits.overrun() => Err(Bzippy2Error::Backend(MSG_EOF.into())),
                r => r.map(|_| ()),
            }
        }
        // The production lane runs the pipelined loop: block walks on
        // workers while this thread parses the next block.
        None => decode_stream_parallel(bits, true, w),
    }
}

// ---------------------------------------------------------------- pipeline
//
// The streaming route's block walk runs on walk workers while the calling
// thread parses the next block's entropy layer. Every other decision —
// error classes, write boundaries, CRC gates, ordering — stays the serial
// loop's, so `decode_streaming` callers (7zippy's one production path) get
// the same bytes with fewer serial stalls.

/// An entropy-parsed block waiting for its inverse BWT walk.
///
/// `Decoder::read_block` owns all bitstream parsing and MTF/RLE2 state
/// (`seq_to_unseq`, selectors, the MTF list, group tables): that stage is a
/// single serial scan of the compressed stream. Everything after — the link
/// table build, the walk, RLE1 expansion, the block CRC — depends only on
/// the block's own bytes, so it can run on a worker while the parser
/// consumes the next block. Blocks are independent in the .bz2 layout.
struct BlockJob {
    /// Stream-order id the drain owes the caller.
    idx: usize,
    /// The block's last column (post-MTF/RLE2), walked in place.
    ll: Box<[u8]>,
    counts: [u32; 256],
    orig_ptr: usize,
    randomised: bool,
    stored_crc: u32,
    check: bool,
}

/// One walk worker's finished block.
struct BlockOut {
    out: Vec<u8>,
    crc: u32,
}

/// The per-block walk stage: inverse BWT (the link table grows to the block
/// in the worker's own huge-page buffer), optional legacy derandomisation,
/// RLE1 expansion, the block CRC — the exact sequence `decode_stream` runs
/// inline on the serial route. A CRC mismatch raises the same `data_err()`
/// at this block's position, in stream order.
fn walk_job(mut job: BlockJob, tt: &mut HugeBuf) -> Result<BlockOut, Bzippy2Error> {
    let n = job.ll.len();
    let mut cf = [0u32; 256];
    let mut sum = 0u32;
    for (c, &k) in cf.iter_mut().zip(job.counts.iter()) {
        *c = sum;
        sum += k;
    }
    if tt.len() < n {
        // Grows to the largest block seen in this stream, per worker.
        *tt = HugeBuf::new(n);
    }
    // tt[j] = (i << 8) | L[i] where row j of the sorted matrix continues at
    // row i: one load yields both the output byte and the next index.
    let link = &mut tt.as_mut_slice()[..n];
    for (i, &c) in job.ll.iter().enumerate() {
        let j = cf[usize::from(c)];
        cf[usize::from(c)] = j + 1;
        link[j as usize] = ((i as u32) << 8) | u32::from(c);
    }

    // out[k] = L[T^(k+1)(orig)], exactly libbzip2's walk order.
    let mut p = job.orig_ptr;
    for o in job.ll.iter_mut() {
        let v = link[p];
        *o = v as u8;
        p = (v >> 8) as usize;
    }
    let w = &mut job.ll;
    if job.randomised {
        derandomise(w);
    }
    let mut out = Vec::with_capacity(n / 2 + 32);
    unrle1(w, &mut out)?;
    let crc = !crc_update(u32::MAX, &out);
    if job.check && crc != job.stored_crc {
        return Err(data_err());
    }
    Ok(BlockOut { out, crc })
}

/// Walk-worker count for the pipelined streaming decode.
/// `BZIPPY2_DECODE_WORKERS` overrides (0/1 = the serial shape) so the
/// receipt's A/B rows run against one binary; default = 2 walkers on top
/// of the parser thread (the measured optimum on this 4-core box: 3
/// walkers oversubscribe the drain thread).
fn pipeline_workers() -> usize {
    if let Ok(v) = std::env::var("BZIPPY2_DECODE_WORKERS") {
        if let Ok(n) = v.trim().parse::<usize>() {
            return n.clamp(0, 9);
        }
    }
    2
}

/// The pipelined streaming decode. The calling thread runs the serial
/// bitstream scan (`read_block`: every symbol, the MTF list, selectors and
/// group tables — shared across blocks in the .bz2 layout) and drains
/// finished blocks **in stream order**; `workers` threads run the per-block
/// walk stage (independent in the format). The bytes handed to `w`, the
/// write boundaries (one `write_all` per block), the block and stream CRC
/// checks, and accept/reject behaviour land exactly as the serial route's.
/// A block failing at any stage aborts with the first error the serial loop
/// would report; blocks after it are never written.
///
/// Back-pressure keeps the engine at block-window scale: no more than
/// `workers + 1` blocks are ever unwritten or unwalked, so no stage grows
/// with output size or block count (the knob-off contract).
fn decode_stream_parallel(mut bits: Bits, check_crc: bool, w: &mut dyn Write) -> Bzippy2Result<()> {
    use std::collections::BTreeMap;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};

    let workers = pipeline_workers();
    // Streams that cannot hold two blocks gain nothing from the walk
    // pipeline (one block's walk is the whole stream) and tiny streams pay
    // the pipeline's spawn cost on sub-MiB members. Gate on the cheap
    // bound (2 x the smallest possible block = 200 KB) before any parsing:
    // the header stays the serial loop's first read.
    if workers < 2 || bits.len() < 200_000 {
        // The pre-pipeline shape (also this receipt's A/B knob). The
        // serial loop's post-map (`Err(_) if bits.overrun()` -> MSG_EOF)
        // lives in `decode_into`'s tail; the fallback returns through it.
        let mut none = None;
        let res = decode_stream(
            &mut bits,
            &mut none,
            check_crc,
            Dest::Stream {
                w,
                block: Vec::new(),
            },
        );
        return match res {
            Err(_) if bits.overrun() => Err(Bzippy2Error::Backend(MSG_EOF.into())),
            r => r.map(|_| ()),
        };
    }

    let (job_tx, job_rx) = mpsc::channel::<BlockJob>();
    let fanout = Arc::new(Mutex::new(job_rx));
    // `res_rx` is the ordered drain's only consumer; every send carries the
    // block's stream id, so the window reassembles order.
    let (res_tx, res_rx) = mpsc::channel::<(usize, Result<BlockOut, Bzippy2Error>)>();

    std::thread::scope(|scope| {
        for _ in 0..workers {
            let fanout = fanout.clone();
            let res_tx = res_tx.clone();
            scope.spawn(move || {
                // One link window per worker, reused across the stream.
                let mut tt = HugeBuf::new(0);
                loop {
                    let job = {
                        let rx = fanout.lock().unwrap();
                        rx.recv()
                    };
                    let job = match job {
                        Ok(job) => job,
                        Err(_) => return, // the parser dropped the sender
                    };
                    let idx = job.idx;
                    if res_tx.send((idx, walk_job(job, &mut tt))).is_err() {
                        return;
                    }
                }
            });
        }
        drop(res_tx);
        let mut job_tx = Some(job_tx); // the parser holds the only sender

        // The serial loop maps every parse-side error to MSG_EOF once the
        // bit reader ran past the input (empty and truncated streams land
        // there rather than on `invalid data`); the pipeline mirrors it.
        let parse_err = |e: Bzippy2Error, overrun: bool| {
            if overrun {
                Bzippy2Error::Backend(MSG_EOF.into())
            } else {
                e
            }
        };
        for want in *b"BZh" {
            if bits.get(8) != u32::from(want) {
                return Err(parse_err(
                    Bzippy2Error::Backend(MSG_MAGIC.into()),
                    bits.overrun(),
                ));
            }
        }
        let level = bits.get(8);
        if !(u32::from(b'1')..=u32::from(b'9')).contains(&level) {
            return Err(parse_err(
                Bzippy2Error::Backend(MSG_MAGIC.into()),
                bits.overrun(),
            ));
        }
        let block_max = (level - u32::from(b'0')) as usize * 100_000;
        let mut dec = Decoder::new(block_max);
        let mut combined = 0u32;

        // Ordered-drain state.
        let mut idx = 0usize; // next id the parse hands out
        let mut next = 0usize; // next id the drain owes the caller
        let mut window: BTreeMap<usize, Result<BlockOut, Bzippy2Error>> = BTreeMap::new();
        // in-flight = dispatched minus written (bounded `workers + 1`)
        let mut inflight = 0usize;
        let mut parse_fail: Option<Bzippy2Error> = None;
        let mut end_stored: Option<u32> = None;
        let mut parsing = true;

        loop {
            // 1) drain the ordered frontier ad far as results allow.
            let mut moved = true;
            while moved {
                moved = false;
                if let Some(r) = window.remove(&next) {
                    match r {
                        Ok(out) => {
                            combined = combined.rotate_left(1) ^ out.crc;
                            w.write_all(&out.out)?;
                            next += 1;
                            inflight -= 1;
                            moved = true;
                        }
                        Err(e) => return Err(e),
                    }
                }
            }

            // 2) parse one block while the pipeline has head-room.
            if parsing && inflight < workers + 1 {
                let magic = (u64::from(bits.get(24)) << 24) | u64::from(bits.get(24));
                let stored_crc = bits.get(32);
                match magic {
                    0x1772_4538_5090 => {
                        if bits.overrun() {
                            return Err(Bzippy2Error::Backend(MSG_EOF.into()));
                        }
                        end_stored = Some(stored_crc);
                        parsing = false;
                        drop(job_tx.take());
                    }
                    0x3141_5926_5359 => {
                        let parsed = match dec.read_block(&mut bits) {
                            Ok(v) => v,
                            Err(e) => {
                                parse_fail = Some(parse_err(e, bits.overrun()));
                                drop(job_tx.take());
                                break;
                            }
                        };
                        let (n, orig_ptr, randomised, counts) = parsed;
                        if parsing {
                            if bits.overrun() {
                                parse_fail = Some(Bzippy2Error::Backend(MSG_EOF.into()));
                                parsing = false;
                                drop(job_tx.take());
                            } else if orig_ptr >= n {
                                parse_fail = Some(data_err());
                                parsing = false;
                                drop(job_tx.take());
                            } else {
                                let job = BlockJob {
                                    idx,
                                    ll: dec.ll[..n].to_vec().into_boxed_slice(),
                                    counts,
                                    orig_ptr,
                                    randomised,
                                    stored_crc,
                                    check: check_crc,
                                };
                                idx += 1;
                                inflight += 1;
                                if job_tx.as_ref().unwrap().send(job).is_err() {
                                    // Workers gone: the writer failed and
                                    // the drain already returned.
                                    return Ok(());
                                }
                            }
                        }
                    }
                    _ => {
                        parse_fail = Some(parse_err(data_err(), bits.overrun()));
                        parsing = false;
                        drop(job_tx.take());
                    }
                }
                continue;
            }

            // 3) terminal states once nothing is left in flight.
            if inflight == 0 {
                if let Some(e) = parse_fail.take() {
                    return Err(e);
                }
                if let Some(stored) = end_stored {
                    if check_crc && stored != combined {
                        return Err(data_err());
                    }
                }
                return Ok(());
            }

            // 4) nothing new to serve: wait for a worker result.
            match res_rx.recv() {
                Ok((i, r)) => {
                    window.insert(i, r);
                }
                Err(_) => break, // workers gone; the loop ends below
            }
        }

        // Workers gone: the parse recorded the first failure, or the stream
        // finished. Anything still unwritten past the frontier followed a
        // failed block and is never written (the serial loop's shape).
        if let Some(e) = parse_fail.take() {
            return Err(e);
        }
        if next != idx {
            // Blocks dispatched but never served: the writer path tore the
            // pipeline down; the drain already surfaced its error.
            return Ok(());
        }
        if let Some(stored) = end_stored {
            if check_crc && stored != combined {
                return Err(data_err());
            }
        } else if end_stored.is_none() && parse_fail.is_none() && next > 0 {
            // Disconnected with neither an end marker nor a failure: the
            // input ran dry mid-stream.
            return Err(Bzippy2Error::Backend(MSG_EOF.into()));
        }
        Ok(())
    })
}

/// Test hook: decode without verifying block or stream CRCs.
#[cfg(test)]
pub(crate) fn decode_unchecked_crc(input: &[u8]) -> Bzippy2Result<Vec<u8>> {
    decode_stream(
        &mut Bits::new(input),
        &mut None,
        false,
        Dest::Whole(Vec::new()),
    )
    .map(|dest| match dest {
        Dest::Whole(out) => out,
        Dest::Stream { .. } => unreachable!("decode_unchecked_crc streams into Dest::Whole"),
    })
}

/// Test hook: the pipelined loop regardless of stream size, so the
/// damaged-stream gates keep covering the parallel path's error order
/// after the small-stream size gate (`decode_stream_parallel`).
#[cfg(test)]
pub(crate) fn decode_stream_parallel_for_tests(
    input: &[u8],
    w: &mut dyn Write,
) -> Bzippy2Result<()> {
    decode_stream_parallel(Bits::new(input), true, w)
}

/// Where a stream's decoded bytes go.
///
/// `decode` and `decode_into` share one decode loop; only where each
/// already-decoded block's RLE1-expanded bytes land differs. The whole-Vec
/// route appends into one buffer handed back at the end; the streaming
/// route gathers each block in a reused per-block scratch and writes it to
/// the caller's `Write` whole, so the engine holds at most one block's
/// expansion, never the whole output.
enum Dest<'d> {
    /// Whole-output route (the public `decode`).
    Whole(Vec<u8>),
    /// Streaming route: caller's writer plus the per-block scratch (cleared
    /// per block; capacity is kept once the biggest block has been seen).
    Stream {
        w: &'d mut dyn Write,
        block: Vec<u8>,
    },
}

impl Dest<'_> {
    /// The buffer the current block's expanded bytes are gathered in
    /// (cleared first on the streaming route).
    fn block_buf(&mut self) -> &mut Vec<u8> {
        match self {
            Dest::Whole(out) => out,
            Dest::Stream { block, .. } => {
                block.clear();
                block
            }
        }
    }

    /// Offset of the current block's first byte inside [`Dest::block_buf`].
    fn block_start(&self) -> usize {
        match self {
            Dest::Whole(out) => out.len(),
            Dest::Stream { .. } => 0,
        }
    }

    /// Send the current block's expanded bytes to their destination. The
    /// whole route keeps them in place; the streaming route writes the
    /// bytes gathered since `start` to the caller's `Write`.
    fn block_flush(&mut self, start: usize) -> io::Result<()> {
        match self {
            Dest::Whole(_) => Ok(()),
            Dest::Stream { w, block } => w.write_all(&block[start..]),
        }
    }
}

fn decode_stream<'d>(
    bits: &mut Bits,
    times: &mut Option<PhaseTimes>,
    check_crc: bool,
    mut dest: Dest<'d>,
) -> Bzippy2Result<Dest<'d>> {
    let magic_err = || Bzippy2Error::Backend(MSG_MAGIC.into());
    for want in *b"BZh" {
        if bits.get(8) != u32::from(want) {
            return Err(magic_err());
        }
    }
    let level = bits.get(8);
    if !(u32::from(b'1')..=u32::from(b'9')).contains(&level) {
        return Err(magic_err());
    }
    let block_max = (level - u32::from(b'0')) as usize * 100_000;
    let mut dec = Decoder::new(block_max);
    let mut combined = 0u32;

    loop {
        let t0 = times.as_ref().map(|_| Instant::now());
        let magic = (u64::from(bits.get(24)) << 24) | u64::from(bits.get(24));
        let stored_crc = bits.get(32);
        match magic {
            0x1772_4538_5090 => {
                if bits.overrun() {
                    return Err(Bzippy2Error::Backend(MSG_EOF.into()));
                }
                if check_crc && stored_crc != combined {
                    return Err(data_err());
                }
                return Ok(dest);
            }
            0x3141_5926_5359 => {}
            _ => return Err(data_err()),
        }
        let (n, orig_ptr, randomised, counts) = dec.read_block(bits)?;
        if bits.overrun() {
            return Err(Bzippy2Error::Backend(MSG_EOF.into()));
        }
        if let (Some(t), Some(t0)) = (times.as_mut(), t0) {
            t.huffman_mtf += t0.elapsed();
        }

        dec.inverse_bwt(n, orig_ptr, &counts, times);

        let t2 = times.as_ref().map(|_| Instant::now());
        let w = &mut dec.ll[..n];
        if randomised {
            derandomise(w);
        }
        let block_start = dest.block_start();
        {
            // This block's expanded bytes: the whole-Vec route appends into
            // its buffer (block_start = its old end); the streaming route
            // reuses a per-block scratch (block_start stays 0). Identical
            // RLE1 expansion and CRC on both routes, then the streaming
            // route flushes the block's bytes to the caller's write.
            let dest_buf = dest.block_buf();
            unrle1(w, dest_buf)?;
            let crc = !crc_update(u32::MAX, &dest_buf[block_start..]);
            if check_crc && crc != stored_crc {
                return Err(data_err());
            }
            combined = combined.rotate_left(1) ^ crc;
        }
        // The streaming route's write lands in the rle1_crc phase window
        // (output-side cost of the same block; the whole route is a no-op).
        dest.block_flush(block_start)?;
        if let (Some(t), Some(t2)) = (times.as_mut(), t2) {
            t.rle1_crc += t2.elapsed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The range-filled lookup table must equal a per-prefix replay of the
    /// libbzip2 walk, for well-formed and malformed code-length sets alike.
    #[test]
    fn lut_matches_per_prefix_walk() {
        let mut s: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = move || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s
        };
        let mut g = Group::new();
        for round in 0..400 {
            let alpha = 3 + (next() % 256) as usize;
            let spread = 1 + (round % 20) as u64;
            let base = 1 + next() % 20;
            let lens: Vec<u8> = (0..alpha)
                .map(|_| (base + next() % spread).min(20) as u8)
                .collect();
            g.build(&lens);
            for v in 0..LUT_SIZE as u32 {
                assert_eq!(g.lut[v as usize], g.walk_prefix(v).0, "round {round} v {v}");
            }
        }
    }
}

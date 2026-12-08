//! Native BZip2 encoder.
//!
//! Per block:
//! 1. **RLE1 + CRC**: runs of 4..=255 equal bytes become 4 bytes plus a
//!    count byte. The block CRC is slicing-by-8 over the raw input span.
//! 2. **BWT**: an exact rotation sort through SA-IS on the block's Lyndon
//!    rotation (`src/sais.rs`).
//! 3. **MTF + RLE2**: move-to-front over the used bytes, with zero runs
//!    written as bijective base-2 RUNA/RUNB digits.
//! 4. **Huffman tables**: libbzip2's scheme: 2..=6 tables by symbol count,
//!    an initial split by cumulative frequency, then 4 refinement passes
//!    that pick a table per 50-symbol group and rebuild lengths (max 17).
//! 5. **Emit**: mapping table, MTF-coded selectors, delta-coded code
//!    lengths, then the symbols, through a 64-bit MSB-first bit writer.
//!
//! The output is a valid bzip2 stream; it is not required to match
//! libbzip2's bytes, only its size (the table scheme is the same).

use std::time::{Duration, Instant};

use crate::decode::crc_update;
use crate::sais::{bwt, BwtScratch};

const G_SIZE: usize = 50;
const N_ITERS: usize = 4;
const MAX_ALPHA: usize = 258;
const MAX_CODE_LEN: u8 = 17;
const RUNA: u16 = 0;
const RUNB: u16 = 1;
const LO: u64 = 0x0101_0101_0101_0101;
const HI: u64 = 0x8080_8080_8080_8080;

/// Wall time per encode section, summed over blocks. Instrumentation for
/// benchmarks (`examples/bzencode.rs`); not a stable API.
#[derive(Clone, Copy, Debug, Default)]
pub struct EncPhaseTimes {
    /// RLE1 and the block CRC.
    pub rle1_crc: Duration,
    /// Block sort.
    pub bwt: Duration,
    /// Move-to-front and zero-run coding.
    pub mtf: Duration,
    /// Table count, initial split, refinement passes, code assignment.
    pub tables: Duration,
    /// Mapping table, selectors and code lengths.
    pub sel_lens: Duration,
    /// The coded symbols.
    pub symbols: Duration,
    /// Whole call.
    pub total: Duration,
}

// ------------------------------------------------------------- bit writer

/// MSB-first bit writer: a 64-bit accumulator flushed 32 bits at a time
/// into a pre-sized buffer (callers [`BitWriter::reserve`] ahead of a run
/// of writes, so the hot path is a store, not a `Vec` push).
struct BitWriter {
    out: Vec<u8>,
    pos: usize,
    buf: u64,
    n: u32,
}

impl BitWriter {
    fn new(cap: usize) -> Self {
        Self {
            out: vec![0; cap.max(64)],
            pos: 0,
            buf: 0,
            n: 0,
        }
    }

    /// Make room for `bytes` more output bytes.
    fn reserve(&mut self, bytes: usize) {
        let need = self.pos + bytes + 8;
        if need > self.out.len() {
            self.out.resize(need.max(self.out.len() * 2), 0);
        }
    }

    /// Append the low `n` bits of `v` (`n <= 32`), MSB first.
    #[inline(always)]
    fn put(&mut self, n: u32, v: u32) {
        debug_assert!(n <= 32 && (n == 32 || v >> n == 0));
        self.buf = (self.buf << n) | u64::from(v);
        self.n += n;
        if self.n >= 32 {
            self.n -= 32;
            let w = (self.buf >> self.n) as u32;
            self.out[self.pos..self.pos + 4].copy_from_slice(&w.to_be_bytes());
            self.pos += 4;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        self.reserve(8);
        while self.n >= 8 {
            self.n -= 8;
            self.out[self.pos] = (self.buf >> self.n) as u8;
            self.pos += 1;
        }
        if self.n > 0 {
            self.out[self.pos] = (self.buf << (8 - self.n)) as u8;
            self.pos += 1;
        }
        self.out.truncate(self.pos);
        self.out
    }
}

// --------------------------------------------------------------- RLE1

/// Fill `block` from `input[pos..]` with RLE1 runs until it holds at least
/// `max` bytes (each run adds at most 5, so the block stays under
/// `max + 5`). Returns the new input position.
fn rle1(input: &[u8], mut pos: usize, block: &mut Vec<u8>, max: usize) -> usize {
    block.clear();
    let end = input.len();
    while pos < end && block.len() < max {
        // Copy a literal span: everything before the next 4-run, bounded so
        // the block cannot pass `max`.
        let lim = end.min(pos + (max - block.len()));
        let mut i = pos;
        while i + 3 < lim {
            let b = input[i];
            if input[i + 1] == b && input[i + 2] == b && input[i + 3] == b {
                break;
            }
            i += 1;
        }
        if i + 3 >= lim {
            // No 4-run starts in [pos, lim - 3); the tail may still start one
            // that crosses lim, so stop literals at lim - 3 when room remains.
            i = if lim == end {
                lim
            } else {
                lim.saturating_sub(3).max(pos)
            };
            if i == pos && lim < end {
                // Room for less than one more probe: take one byte (or run)
                // through the run path below.
            } else {
                block.extend_from_slice(&input[pos..i]);
                pos = i;
                continue;
            }
        } else {
            block.extend_from_slice(&input[pos..i]);
            pos = i;
        }
        // A run starts at pos (or we are at the lim edge): measure it.
        let b = input[pos];
        let mut r = 1;
        while r < 255 && pos + r < end && input[pos + r] == b {
            r += 1;
        }
        if r >= 4 {
            block.extend_from_slice(&[b, b, b, b, (r - 4) as u8]);
        } else {
            block.extend(std::iter::repeat_n(b, r));
        }
        pos += r;
    }
    pos
}

// ---------------------------------------------------------- MTF + RLE2

struct Mtf {
    /// Symbols: RUNA/RUNB, 1 + MTF index, EOB.
    v: Vec<u16>,
    freq: [u32; MAX_ALPHA],
    in_use: [bool; 256],
    alpha: usize,
}

#[inline(always)]
fn put_zrun(v: &mut Vec<u16>, freq: &mut [u32; MAX_ALPHA], mut z: u32) {
    z -= 1;
    loop {
        let s = if z & 1 != 0 { RUNB } else { RUNA };
        v.push(s);
        freq[s as usize] += 1;
        if z < 2 {
            break;
        }
        z = (z - 2) / 2;
    }
}

fn mtf_rle2(block: &[u8], last: &[u8], m: &mut Mtf) {
    m.in_use = [false; 256];
    for &b in block {
        m.in_use[b as usize] = true;
    }
    let mut unseq = [0u8; 256];
    let mut n_in_use = 0usize;
    for (i, &u) in m.in_use.iter().enumerate() {
        if u {
            unseq[i] = n_in_use as u8;
            n_in_use += 1;
        }
    }
    let eob = (n_in_use + 1) as u16;
    m.alpha = n_in_use + 2;
    m.freq = [0; MAX_ALPHA];
    m.v.clear();
    m.v.reserve(last.len() + 1);

    let mut yy = [0u8; 256];
    for (i, y) in yy.iter_mut().enumerate() {
        *y = i as u8;
    }
    let mut zpend = 0u32;
    for &c in last {
        let ll = unseq[c as usize];
        if yy[0] == ll {
            zpend += 1;
            continue;
        }
        if zpend > 0 {
            put_zrun(&mut m.v, &mut m.freq, zpend);
            zpend = 0;
        }
        // Find ll (j >= 1): zero-byte search eight list entries at a time
        // (entries are distinct, so the lowest flagged byte is exact).
        // Text mostly hits the first word: shift that one in a register.
        let bc = LO * u64::from(ll);
        let w0 = u64::from_le_bytes(yy[..8].try_into().unwrap());
        let x = w0 ^ bc;
        let hit = x.wrapping_sub(LO) & !x & HI;
        let j;
        if hit != 0 {
            j = (hit.trailing_zeros() / 8) as usize;
            let keep = if j == 7 { 0 } else { !0u64 << (8 * (j + 1)) };
            let w0 = (w0 & keep) | ((w0 << 8) & !keep) | u64::from(ll);
            yy[..8].copy_from_slice(&w0.to_le_bytes());
        } else {
            let mut jj = 0;
            for w in 1..32 {
                let x = u64::from_le_bytes(yy[w * 8..w * 8 + 8].try_into().unwrap()) ^ bc;
                let hit = x.wrapping_sub(LO) & !x & HI;
                if hit != 0 {
                    jj = w * 8 + (hit.trailing_zeros() / 8) as usize;
                    break;
                }
            }
            j = jj;
            yy.copy_within(0..j, 1);
            yy[0] = ll;
        }
        let s = (j + 1) as u16;
        m.v.push(s);
        m.freq[s as usize] += 1;
    }
    if zpend > 0 {
        put_zrun(&mut m.v, &mut m.freq, zpend);
    }
    m.v.push(eob);
    m.freq[eob as usize] += 1;
}

// ---------------------------------------------------------------- Huffman

/// libbzip2's `BZ2_hbMakeCodeLengths`: heap Huffman with depth tie-breaks
/// packed into the weights, halving frequencies until no code passes
/// `max_len`.
fn make_code_lengths(len: &mut [u8], freq: &[u32], alpha: usize, max_len: u8) {
    let mut heap = [0usize; MAX_ALPHA + 2];
    let mut weight = [0u32; MAX_ALPHA * 2];
    let mut parent = [0i32; MAX_ALPHA * 2];
    for i in 0..alpha {
        weight[i + 1] = freq[i].max(1) << 8;
    }
    loop {
        let mut n_nodes = alpha;
        let mut n_heap = 0usize;
        heap[0] = 0;
        weight[0] = 0;
        parent[0] = -2;
        macro_rules! upheap {
            ($z:expr) => {{
                let mut zz = $z;
                let tmp = heap[zz];
                while weight[tmp] < weight[heap[zz >> 1]] {
                    heap[zz] = heap[zz >> 1];
                    zz >>= 1;
                }
                heap[zz] = tmp;
            }};
        }
        macro_rules! downheap {
            ($z:expr) => {{
                let mut zz = $z;
                let tmp = heap[zz];
                loop {
                    let mut yy = zz << 1;
                    if yy > n_heap {
                        break;
                    }
                    if yy < n_heap && weight[heap[yy + 1]] < weight[heap[yy]] {
                        yy += 1;
                    }
                    if weight[tmp] < weight[heap[yy]] {
                        break;
                    }
                    heap[zz] = heap[yy];
                    zz = yy;
                }
                heap[zz] = tmp;
            }};
        }
        for (i, p) in parent.iter_mut().enumerate().take(alpha + 1).skip(1) {
            *p = -1;
            n_heap += 1;
            heap[n_heap] = i;
            upheap!(n_heap);
        }
        while n_heap > 1 {
            let n1 = heap[1];
            heap[1] = heap[n_heap];
            n_heap -= 1;
            downheap!(1);
            let n2 = heap[1];
            heap[1] = heap[n_heap];
            n_heap -= 1;
            downheap!(1);
            n_nodes += 1;
            parent[n1] = n_nodes as i32;
            parent[n2] = n_nodes as i32;
            let (w1, w2) = (weight[n1], weight[n2]);
            weight[n_nodes] =
                ((w1 & 0xffff_ff00) + (w2 & 0xffff_ff00)) | (1 + (w1 & 0xff).max(w2 & 0xff));
            parent[n_nodes] = -1;
            n_heap += 1;
            heap[n_heap] = n_nodes;
            upheap!(n_heap);
        }
        let mut too_long = false;
        for i in 1..=alpha {
            let mut j = 0u8;
            let mut k = i;
            while parent[k] >= 0 {
                k = parent[k] as usize;
                j += 1;
            }
            len[i - 1] = j;
            too_long |= j > max_len;
        }
        if !too_long {
            return;
        }
        for w in &mut weight[1..=alpha] {
            *w = (1 + (*w >> 8) / 2) << 8;
        }
    }
}

struct Tables {
    n_groups: usize,
    len: [[u8; MAX_ALPHA]; 6],
    /// `code << 5 | len` per table and symbol.
    lc: [[u32; MAX_ALPHA]; 6],
    selectors: Vec<u8>,
    /// Selectors after move-to-front over the table numbers.
    sel_mtf: Vec<u8>,
}

fn n_groups_for(n_mtf: usize) -> usize {
    match n_mtf {
        0..200 => 2,
        200..600 => 3,
        600..1200 => 4,
        1200..2400 => 5,
        _ => 6,
    }
}

fn build_tables(m: &Mtf, t: &mut Tables) {
    let v = &m.v;
    let n_mtf = v.len();
    let alpha = m.alpha;
    let ng = n_groups_for(n_mtf);
    t.n_groups = ng;
    for l in t.len.iter_mut() {
        l.fill(15);
    }

    // Initial split: contiguous symbol ranges of about equal frequency.
    {
        let mut n_part = ng;
        let mut rem_f = n_mtf as i64;
        let mut gs: i64 = 0;
        while n_part > 0 {
            let t_freq = rem_f / n_part as i64;
            let mut ge = gs - 1;
            let mut a_freq: i64 = 0;
            while a_freq < t_freq && ge < alpha as i64 - 1 {
                ge += 1;
                a_freq += i64::from(m.freq[ge as usize]);
            }
            if ge > gs && n_part != ng && n_part != 1 && (ng - n_part) % 2 == 1 {
                a_freq -= i64::from(m.freq[ge as usize]);
                ge -= 1;
            }
            for (sym, l) in t.len[n_part - 1][..alpha].iter_mut().enumerate() {
                let sym = sym as i64;
                *l = if sym >= gs && sym <= ge { 0 } else { 15 };
            }
            n_part -= 1;
            gs = ge + 1;
            rem_f -= a_freq;
        }
    }

    let n_sel = n_mtf.div_ceil(G_SIZE);
    t.selectors.clear();
    t.selectors.resize(n_sel, 0);
    let mut rfreq = [[0u32; MAX_ALPHA]; 6];
    for _ in 0..N_ITERS {
        for r in rfreq.iter_mut().take(ng) {
            r.fill(0);
        }
        // Costs of all tables for a symbol, four 16-bit lanes per u64 (a
        // group costs at most 50 * 17 < 2^16).
        let mut pack = [[0u64; 2]; MAX_ALPHA];
        for (sym, p) in pack[..alpha].iter_mut().enumerate() {
            for tt in 0..ng {
                p[tt / 4] |= u64::from(t.len[tt][sym]) << (16 * (tt % 4));
            }
        }
        for (g, grp) in v.chunks(G_SIZE).enumerate() {
            let (mut c0, mut c1) = (0u64, 0u64);
            for &s in grp {
                let p = &pack[s as usize];
                c0 += p[0];
                c1 += p[1];
            }
            let mut bt = 0usize;
            let mut bc = u32::MAX;
            for tt in 0..ng {
                let c = if tt < 4 {
                    c0 >> (16 * tt)
                } else {
                    c1 >> (16 * (tt - 4))
                };
                let c = (c & 0xffff) as u32;
                if c < bc {
                    bc = c;
                    bt = tt;
                }
            }
            t.selectors[g] = bt as u8;
            let rf = &mut rfreq[bt];
            for &s in grp {
                rf[s as usize] += 1;
            }
        }
        for tt in 0..ng {
            make_code_lengths(&mut t.len[tt], &rfreq[tt], alpha, MAX_CODE_LEN);
        }
    }

    // MTF the selectors (libbzip2 does this here too, before any emit).
    t.sel_mtf.clear();
    let mut pos = [0u8, 1, 2, 3, 4, 5];
    for &s in &t.selectors {
        let mut j = 0u8;
        let mut tmp = pos[0];
        while tmp != s {
            j += 1;
            std::mem::swap(&mut tmp, &mut pos[j as usize]);
        }
        pos[0] = tmp;
        t.sel_mtf.push(j);
    }

    // Canonical codes per table, shortest first.
    for tt in 0..ng {
        let l = &t.len[tt][..alpha];
        let min = *l.iter().min().unwrap();
        let max = *l.iter().max().unwrap();
        let mut code = 0u32;
        for n in min..=max {
            for (i, &li) in l.iter().enumerate() {
                if li == n {
                    t.lc[tt][i] = code << 5 | u32::from(li);
                    code += 1;
                }
            }
            code <<= 1;
        }
    }
}

/// The 16 + 16 * 16-bit map of bytes used in the block.
fn emit_mapping(w: &mut BitWriter, m: &Mtf) {
    w.reserve(64);
    let mut in_use16 = 0u32;
    for i in 0..16 {
        if m.in_use[i * 16..i * 16 + 16].iter().any(|&u| u) {
            in_use16 |= 1 << (15 - i);
        }
    }
    w.put(16, in_use16);
    for i in 0..16 {
        if in_use16 & (1 << (15 - i)) != 0 {
            let mut bits = 0u32;
            for j in 0..16 {
                if m.in_use[i * 16 + j] {
                    bits |= 1 << (15 - j);
                }
            }
            w.put(16, bits);
        }
    }
}

/// Table count, MTF-coded selectors and delta-coded code lengths.
fn emit_tables(w: &mut BitWriter, m: &Mtf, t: &Tables) {
    // Selectors <= 18002 * 6 bits, lengths <= 6 * 258 * 41 bits.
    w.reserve(64 + 18002 * 6 / 8 + 6 * 258 * 41 / 8);
    w.put(3, t.n_groups as u32);
    w.put(15, t.selectors.len() as u32);
    // Selectors, MTF-coded (see build_tables), unary: j ones then a zero.
    for &j in &t.sel_mtf {
        w.put(u32::from(j) + 1, ((1u32 << j) - 1) << 1);
    }

    // Code lengths, delta-coded.
    for len in &t.len[..t.n_groups] {
        let l = &len[..m.alpha];
        let mut cur = u32::from(l[0]);
        w.put(5, cur);
        for &li in l {
            let li = u32::from(li);
            while cur < li {
                w.put(2, 2);
                cur += 1;
            }
            while cur > li {
                w.put(2, 3);
                cur -= 1;
            }
            w.put(1, 0);
        }
    }
}

fn emit_symbols(w: &mut BitWriter, m: &Mtf, t: &Tables) {
    w.reserve(m.v.len() * usize::from(MAX_CODE_LEN) / 8 + 8);
    for (grp, &sel) in m.v.chunks(G_SIZE).zip(&t.selectors) {
        let lc = &t.lc[sel as usize];
        for &s in grp {
            let e = lc[s as usize];
            w.put(e & 31, e >> 5);
        }
    }
}

// ----------------------------------------------------------------- driver

/// Encode `input` as one bzip2 stream with `level` (1..=9) * 100k blocks.
pub(crate) fn encode(input: &[u8], level: u32, times: Option<&mut EncPhaseTimes>) -> Vec<u8> {
    let t_all = Instant::now();
    let level = level.clamp(1, 9);
    let max = 100_000 * level as usize - 19;
    let mut w = BitWriter::new(input.len() / 3 + 64);
    w.reserve(64);
    w.put(24, u32::from_be_bytes([0, b'B', b'Z', b'h']));
    w.put(8, u32::from(b'0') + level);

    let mut block = Vec::with_capacity(max + 5);
    let mut last = Vec::new();
    let mut sc = BwtScratch::default();
    let mut m = Mtf {
        v: Vec::new(),
        freq: [0; MAX_ALPHA],
        in_use: [false; 256],
        alpha: 0,
    };
    let mut tab = Tables {
        n_groups: 0,
        len: [[0; MAX_ALPHA]; 6],
        lc: [[0; MAX_ALPHA]; 6],
        selectors: Vec::new(),
        sel_mtf: Vec::new(),
    };
    let mut combined = 0u32;
    let mut pos = 0;
    let mut lap = Instant::now();
    let mut tick = |slot: &mut Duration| {
        let now = Instant::now();
        *slot += now - lap;
        lap = now;
    };
    let mut scratch = EncPhaseTimes::default();
    let tm = times.unwrap_or(&mut scratch);
    while pos < input.len() {
        let start = pos;
        pos = rle1(input, pos, &mut block, max);
        let crc = !crc_update(u32::MAX, &input[start..pos]);
        combined = combined.rotate_left(1) ^ crc;
        tick(&mut tm.rle1_crc);

        last.resize(block.len(), 0);
        let orig = bwt(&block, &mut last, &mut sc);
        tick(&mut tm.bwt);

        // Section boundaries follow libbzip2's (see ffi/anchor.c): the
        // block header goes with MTF, the mapping table with the tables.
        w.reserve(64);
        w.put(24, 0x31_4159);
        w.put(24, 0x26_5359);
        w.put(32, crc);
        w.put(1, 0);
        w.put(24, orig);
        mtf_rle2(&block, &last, &mut m);
        tick(&mut tm.mtf);

        build_tables(&m, &mut tab);
        emit_mapping(&mut w, &m);
        tick(&mut tm.tables);

        emit_tables(&mut w, &m, &tab);
        tick(&mut tm.sel_lens);

        emit_symbols(&mut w, &m, &tab);
        tick(&mut tm.symbols);
    }
    w.reserve(64);
    w.put(24, 0x17_7245);
    w.put(24, 0x38_5090);
    w.put(32, combined);
    let out = w.finish();
    tm.total += t_all.elapsed();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rle1_matches_reference() {
        // Reference: libbzip2's run semantics, byte at a time.
        fn reference(input: &[u8]) -> Vec<u8> {
            let mut out = vec![];
            let mut i = 0;
            while i < input.len() {
                let b = input[i];
                let mut r = 1;
                while r < 255 && i + r < input.len() && input[i + r] == b {
                    r += 1;
                }
                if r >= 4 {
                    out.extend_from_slice(&[b, b, b, b, (r - 4) as u8]);
                } else {
                    out.extend(std::iter::repeat_n(b, r));
                }
                i += r;
            }
            out
        }
        let mut s: u64 = 3;
        for len in [0usize, 1, 3, 4, 5, 9, 100, 1000, 5000] {
            for alpha in [1u64, 2, 3, 256] {
                let t: Vec<u8> = (0..len)
                    .map(|_| {
                        s = s
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        ((s >> 33) % alpha) as u8
                    })
                    .collect();
                // Whole input in one block.
                let mut blk = vec![];
                assert_eq!(rle1(&t, 0, &mut blk, 1 << 20), t.len());
                assert_eq!(blk, reference(&t));
                // Tiny blocks: concatenated runs decode back to the input.
                for max in [1usize, 2, 7, 64] {
                    let mut pos = 0;
                    let mut joined = vec![];
                    while pos < t.len() {
                        let p0 = pos;
                        pos = rle1(&t, pos, &mut blk, max);
                        assert!(pos > p0);
                        assert!(blk.len() < max + 5, "block {} > max {max}", blk.len());
                        assert_eq!(blk, reference(&t[p0..pos]));
                        joined.extend_from_slice(&t[p0..pos]);
                    }
                    assert_eq!(joined, t);
                }
            }
        }
    }
}

//! BWT block sort for the encoder: an exact bzip2 (cyclic-rotation) BWT
//! computed by suffix sorting.
//!
//! bzip2 sorts the *rotations* of a block; a suffix array sorts suffixes.
//! They agree on a Lyndon word: if `w` is strictly smaller than each of its
//! proper suffixes, no proper suffix of `w` is a prefix of `w`. So when
//! suffix `s1` is a proper prefix of suffix `s2`, the rotations continue with
//! `w` against a proper suffix of `w`, and `w` is smaller and differs inside
//! that suffix. Rotation order then equals suffix order with the usual
//! "shorter prefix sorts first" rule, which is SA-IS with a virtual sentinel.
//!
//! So the block is rotated to its least rotation (the unique Lyndon conjugate
//! when the block is primitive) and suffix-sorted with SA-IS. A periodic block
//! `u^m` (runs of one byte after RLE1, for example) is sorted through its
//! primitive root `u`: its BWT is `BWT(u)` with every byte repeated `m` times.
//!
//! The SA-IS core follows the shape of Yuta Mori's sais-lite: no suffix-type
//! array (the type of a suffix's predecessor rides in the sign bit of its SA
//! entry), one cached bucket pointer per induce scan, and LMS substrings named
//! by length + byte compare.

trait Sym: Copy + PartialEq {
    fn idx(self) -> usize;
}
impl Sym for u8 {
    #[inline(always)]
    fn idx(self) -> usize {
        self as usize
    }
}
impl Sym for i32 {
    #[inline(always)]
    fn idx(self) -> usize {
        self as usize
    }
}

/// Reusable scratch for [`bwt`].
#[derive(Default)]
pub(crate) struct BwtScratch {
    dbl: Vec<u8>,
    sa: Vec<i32>,
    lms: Vec<u64>,
    cand: Vec<u32>,
    keyed: KeyScratch,
}

fn bucket_starts(c: &[i32], b: &mut [i32]) {
    let mut sum = 0;
    for (b, &c) in b.iter_mut().zip(c) {
        *b = sum;
        sum += c;
    }
}

fn bucket_ends(c: &[i32], b: &mut [i32]) {
    let mut sum = 0;
    for (b, &c) in b.iter_mut().zip(c) {
        sum += c;
        *b = sum;
    }
}

/// Induced sort, L pass then S pass, from LMS seeds at the bucket ends.
///
/// Entry `j >= 0` still has to induce its predecessor in the current pass;
/// `!j` does not (it is done, or its predecessor has the other type).
#[inline(always)]
fn induce<T: Sym>(s: &[T], sa: &mut [i32], c: &[i32], b: &mut [i32]) {
    let n = s.len();
    bucket_starts(c, b);
    let j = n - 1;
    let mut c1 = s[j].idx();
    let mut bp = b[c1] as usize;
    sa[bp] = if j > 0 && s[j - 1].idx() < c1 {
        !(j as i32)
    } else {
        j as i32
    };
    bp += 1;
    for i in 0..n {
        let jj = sa[i];
        sa[i] = !jj;
        if jj > 0 {
            let j = (jj - 1) as usize;
            let c0 = s[j].idx();
            if c0 != c1 {
                b[c1] = bp as i32;
                c1 = c0;
                bp = b[c1] as usize;
            }
            sa[bp] = if j > 0 && s[j - 1].idx() < c1 {
                !(j as i32)
            } else {
                j as i32
            };
            bp += 1;
        }
    }
    bucket_ends(c, b);
    c1 = 0;
    bp = b[0] as usize;
    for i in (0..n).rev() {
        let jj = sa[i];
        if jj > 0 {
            let j = (jj - 1) as usize;
            let c0 = s[j].idx();
            if c0 != c1 {
                b[c1] = bp as i32;
                c1 = c0;
                bp = b[c1] as usize;
            }
            bp -= 1;
            sa[bp] = if j == 0 || s[j - 1].idx() > c1 {
                !(j as i32)
            } else {
                j as i32
            };
        } else {
            sa[i] = !jj;
        }
    }
}

#[inline(always)]
fn bit(bits: &[u64], i: usize) -> bool {
    (bits[i >> 6] >> (i & 63)) & 1 != 0
}

/// LMS positions in text order.
fn for_each_lms(bits: &[u64], mut f: impl FnMut(usize)) {
    for (w, &word) in bits.iter().enumerate() {
        let mut x = word;
        while x != 0 {
            f(w * 64 + x.trailing_zeros() as usize);
            x &= x - 1;
        }
    }
}

/// SA-IS (Nong, Zhang & Chan 2009) with a virtual end sentinel: `sa` gets
/// the suffixes of `s` in lexicographic order, a suffix sorting before any
/// longer string it is a prefix of. `k` bounds the alphabet.
fn sais<T: Sym>(s: &[T], sa: &mut [i32], k: usize, lms: &mut Vec<u64>) {
    let n = s.len();
    debug_assert_eq!(sa.len(), n);
    match n {
        0 => return,
        1 => {
            sa[0] = 0;
            return;
        }
        _ => {}
    }
    let mut c = vec![0i32; k];
    for &x in s {
        c[x.idx()] += 1;
    }
    let mut b = vec![0i32; k];

    // Stage 1: seed the LMS positions at their bucket ends (any order),
    // marking them in `lms`. Types come from a right-to-left scan.
    sa.fill(0);
    lms.clear();
    lms.resize(n.div_ceil(64), 0);
    bucket_ends(&c, &mut b);
    let mut m = 0usize;
    {
        let mut next_s = false; // type of i+1; s[n-1] is L
        let mut c1 = s[n - 1].idx();
        for i in (0..n - 1).rev() {
            let c0 = s[i].idx();
            let is_s = c0 < c1 || (c0 == c1 && next_s);
            if !is_s && next_s {
                let p = i + 1;
                lms[p >> 6] |= 1 << (p & 63);
                b[c1] -= 1;
                sa[b[c1] as usize] = p as i32;
                m += 1;
            }
            next_s = is_s;
            c1 = c0;
        }
    }
    if m == 0 {
        // Non-increasing string: the sentinel alone induces everything.
        induce(s, sa, &c, &mut b);
        return;
    }
    induce(s, sa, &c, &mut b);

    // Sorted LMS substrings to the front.
    let mut w = 0;
    for i in 0..n {
        let p = sa[i] as usize;
        if bit(lms, p) {
            sa[w] = p as i32;
            w += 1;
        }
    }
    debug_assert_eq!(w, m);

    // Name them: lengths first (slot m + p/2; LMS positions are >= 2 apart).
    sa[m..].fill(0);
    {
        let mut prev = usize::MAX;
        for_each_lms(lms, |p| {
            if prev != usize::MAX {
                sa[m + prev / 2] = (p - prev + 1) as i32;
            }
            prev = p;
        });
        // The last LMS substring runs into the sentinel: unique.
        sa[m + prev / 2] = (n - prev + 1) as i32;
    }
    let mut name = 0i32;
    {
        let mut prev = 0usize;
        let mut prev_len = 0usize;
        for i in 0..m {
            let p = sa[i] as usize;
            let len = sa[m + p / 2] as usize;
            let same = i > 0
                && len == prev_len
                && p + len <= n
                && prev + len <= n
                && s[p..p + len] == s[prev..prev + len];
            if !same {
                name += 1;
                prev = p;
                prev_len = len;
            }
            sa[m + p / 2] = name;
        }
    }
    let mut j = n;
    for i in (m..n).rev() {
        if sa[i] != 0 {
            j -= 1;
            sa[j] = sa[i] - 1;
        }
    }

    // Stage 2: sort the reduced string, then map ranks to LMS positions.
    {
        let (sa1, rest) = sa.split_at_mut(m);
        let s1 = &mut rest[n - 2 * m..];
        if (name as usize) < m {
            let mut lms2 = Vec::new();
            sais::<i32>(s1, sa1, name as usize, &mut lms2);
        } else {
            for (i, &x) in s1.iter().enumerate() {
                sa1[x as usize] = i as i32;
            }
        }
        let mut j = 0;
        for_each_lms(lms, |p| {
            s1[j] = p as i32;
            j += 1;
        });
        for x in sa1.iter_mut() {
            *x = s1[*x as usize];
        }
    }

    // Stage 3: sorted LMS suffixes to their bucket ends, induce the rest.
    sa[m..].fill(0);
    bucket_ends(&c, &mut b);
    for i in (0..m).rev() {
        let p = sa[i];
        sa[i] = 0;
        let x = s[p as usize].idx();
        b[x] -= 1;
        sa[b[x] as usize] = p;
    }
    induce(s, sa, &c, &mut b);
}

/// Least rotation of the block `d[..n]`, given `d = block ++ block`, and
/// its smallest period.
///
/// Two-pointer scan (i, j, matched length k). A position is skipped only
/// after a proof that its rotation is strictly larger than another's, so
/// every least-rotation start survives: the scan ends with `k == n` exactly
/// when the block is periodic, and then |i - j| is the smallest period
/// (every position between them was skipped).
///
/// Only starts of maximal runs of the smallest byte can begin the least
/// rotation, so i and j step over those candidates alone (text: one per
/// line or word, not one per byte).
fn least_rotation(d: &[u8], n: usize, cand: &mut Vec<u32>) -> (usize, usize) {
    debug_assert!(d.len() >= 2 * n);
    let lo = *d[..n].iter().min().unwrap();
    cand.clear();
    let mut prev = d[n - 1];
    for (i, &x) in d[..n].iter().enumerate() {
        if x == lo && prev != lo {
            cand.push(i as u32);
        }
        prev = x;
    }
    if cand.is_empty() {
        return (0, 1); // one byte value throughout
    }
    if cand.len() == 1 {
        return (cand[0] as usize, n);
    }
    let nc = cand.len();
    let (mut a, mut b, mut k) = (0usize, 1usize, 0usize);
    let (mut i, mut j) = (cand[0] as usize, cand[1] as usize);
    while k < n {
        while k + 8 <= n {
            let x = u64::from_le_bytes(d[i + k..i + k + 8].try_into().unwrap());
            let y = u64::from_le_bytes(d[j + k..j + k + 8].try_into().unwrap());
            if x != y {
                k += ((x ^ y).trailing_zeros() / 8) as usize;
                break;
            }
            k += 8;
        }
        if k >= n {
            break;
        }
        let (x, y) = (d[i + k], d[j + k]);
        if x == y {
            k += 1;
            continue;
        }
        // The larger side loses positions [p, p + k]: next candidate past it.
        let (idx, p) = if x > y { (&mut a, i) } else { (&mut b, j) };
        let lim = p + k;
        while *idx < nc && (cand[*idx] as usize) <= lim {
            *idx += 1;
        }
        if a == b {
            b += 1;
        }
        if a >= nc || b >= nc {
            break;
        }
        i = cand[a] as usize;
        j = cand[b] as usize;
        k = 0;
    }
    if k >= n {
        (i.min(j), i.abs_diff(j))
    } else if a < nc {
        (cand[a] as usize, n)
    } else {
        (cand[b] as usize, n)
    }
}

#[inline(always)]
fn key_at(d: &[u8], i: usize) -> u64 {
    u64::from_be_bytes(d[i..i + 8].try_into().unwrap())
}

/// Radix + rank-doubling rotation sort, for blocks without long repeats.
///
/// A two-byte radix pass scatters `next 5 bytes << 24 | position` words
/// (the key read is sequential), and each of the 65536 buckets sorts as
/// plain integers: rotations are then ordered by their first 7 bytes. Groups
/// still tied at depth h are refined Larsson-Sadakane style: every position
/// carries its group's rank (the group's last row), and a tied group sorts
/// by the rank of rotation i+h, which orders it to depth 2h. Refining ranks
/// in place stays sound because a refined rank is still consistent with the
/// true order and still means "at least h bytes shared".
///
/// `d` is the block twice plus 8 bytes of padding. Gives up (returns false)
/// once the tied groups processed exceed `budget` entries, or when h reaches
/// n (equal rotations: a periodic block); the caller then runs SA-IS.
fn keyed_sort(d: &[u8], n: usize, sa: &mut Vec<u32>, sc: &mut KeyScratch, budget: usize) -> bool {
    debug_assert!(d.len() >= 2 * n + 8);
    debug_assert!(n < 1 << 24);
    sa.resize(n, 0);
    sc.cnt.clear();
    sc.cnt.resize(65537, 0);
    for i in 0..n {
        let k = (usize::from(d[i]) << 8) | usize::from(d[i + 1]);
        sc.cnt[k + 1] += 1;
    }
    for k in 0..65536 {
        sc.cnt[k + 1] += sc.cnt[k];
    }
    sc.pos.clear();
    sc.pos.extend_from_slice(&sc.cnt[..65536]);
    sc.kp.resize(n, 0);
    for i in 0..n {
        let k = (usize::from(d[i]) << 8) | usize::from(d[i + 1]);
        let key = key_at(d, i + 2) >> 24 << 24;
        sc.kp[sc.pos[k] as usize] = key | i as u64;
        sc.pos[k] += 1;
    }
    sc.rank.resize(n, 0);
    sc.groups.clear();
    for k in 0..65536 {
        let (lo, hi) = (sc.cnt[k] as usize, sc.cnt[k + 1] as usize);
        let grp = &mut sc.kp[lo..hi];
        match grp.len() {
            0 => continue,
            1 => {
                let p = grp[0] as u32 & 0xff_ffff;
                sa[lo] = p;
                sc.rank[p as usize] = lo as u32;
                continue;
            }
            2 => {
                if grp[0] > grp[1] {
                    grp.swap(0, 1);
                }
            }
            _ => grp.sort_unstable(),
        }
        let mut run = 0;
        for j in 1..=grp.len() {
            if j == grp.len() || grp[j] >> 24 != grp[j - 1] >> 24 {
                let last = (lo + j - 1) as u32;
                for &v in &grp[run..j] {
                    sc.rank[(v & 0xff_ffff) as usize] = last;
                }
                if j - run > 1 {
                    sc.groups.push(((lo + run) as u32, (lo + j) as u32));
                }
                run = j;
            }
        }
        for (s, &v) in sa[lo..hi].iter_mut().zip(grp.iter()) {
            *s = (v & 0xff_ffff) as u32;
        }
    }

    let mut work = 0usize;
    let mut h = 7usize;
    while !sc.groups.is_empty() {
        if h >= n {
            return false; // equal rotations
        }
        sc.next.clear();
        for gi in 0..sc.groups.len() {
            let (lo, hi) = sc.groups[gi];
            let (lo, hi) = (lo as usize, hi as usize);
            work += hi - lo;
            if work > budget {
                return false;
            }
            sc.keys.clear();
            for &p in &sa[lo..hi] {
                let mut q = p as usize + h;
                if q >= n {
                    q -= n;
                }
                sc.keys.push(u64::from(sc.rank[q]) << 32 | u64::from(p));
            }
            sc.keys.sort_unstable();
            let mut run = 0;
            let len = hi - lo;
            for j in 1..=len {
                if j == len || sc.keys[j] >> 32 != sc.keys[j - 1] >> 32 {
                    let last = (lo + j - 1) as u32;
                    for &v in &sc.keys[run..j] {
                        sc.rank[(v as u32) as usize] = last;
                    }
                    if j - run > 1 {
                        sc.next.push(((lo + run) as u32, (lo + j) as u32));
                    }
                    run = j;
                }
            }
            for (s, &v) in sa[lo..hi].iter_mut().zip(sc.keys.iter()) {
                *s = v as u32;
            }
        }
        std::mem::swap(&mut sc.groups, &mut sc.next);
        h *= 2;
    }
    true
}

#[derive(Default)]
struct KeyScratch {
    cnt: Vec<u32>,
    pos: Vec<u32>,
    kp: Vec<u64>,
    rank: Vec<u32>,
    groups: Vec<(u32, u32)>,
    next: Vec<(u32, u32)>,
    keys: Vec<u64>,
    sa: Vec<u32>,
    table: Vec<u64>,
}

/// Repeat rate: the fraction of sampled 8-byte windows (every 32nd
/// position) already seen among earlier samples. Long repeats (text,
/// structured data) score high; high-entropy blocks near zero.
fn repeat_rate(d: &[u8], n: usize, table: &mut Vec<u64>) -> f64 {
    const BITS: u32 = 13;
    table.clear();
    table.resize(1 << BITS, u64::MAX);
    let (mut seen, mut dup) = (0usize, 0usize);
    let mut i = 0;
    while i + 8 <= n {
        let k = key_at(d, i);
        let h = (k.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> (64 - BITS)) as usize;
        if table[h] == k {
            dup += 1;
        } else {
            table[h] = k;
        }
        seen += 1;
        i += 32;
    }
    dup as f64 / seen.max(1) as f64
}

/// Blocks whose sampled repeat rate is below this take the keyed sort;
/// the rest go to SA-IS. Fit on every silesia/squishy block at level 6
/// (study/ffi-anchor-encode.md): total BWT time within 4% of picking the
/// faster sort per block with hindsight.
const KEYED_MAX_REPEAT: f64 = 0.08;

/// Safety net for blocks the predictor misreads: give up on the keyed sort
/// after this many tied-group entries per block byte.
const KEYED_WORK_PER_BYTE: usize = 8;

/// bzip2 BWT of `block`: writes the last column to `out` and returns
/// `origPtr`, the row holding the unrotated block.
pub(crate) fn bwt(block: &[u8], out: &mut [u8], sc: &mut BwtScratch) -> u32 {
    let n = block.len();
    debug_assert_eq!(out.len(), n);
    if n == 0 {
        return 0;
    }
    sc.dbl.clear();
    sc.dbl.extend_from_slice(block);
    sc.dbl.extend_from_slice(block);
    sc.dbl.extend_from_slice(&[0; 8]);
    if (16..1 << 24).contains(&n) && repeat_rate(&sc.dbl, n, &mut sc.keyed.table) < KEYED_MAX_REPEAT
    {
        let mut ks = std::mem::take(&mut sc.keyed);
        let mut sa = std::mem::take(&mut ks.sa);
        let ok = keyed_sort(&sc.dbl, n, &mut sa, &mut ks, n * KEYED_WORK_PER_BYTE);
        if ok {
            let mut orig = 0;
            for (r, (&i, o)) in sa.iter().zip(out.iter_mut()).enumerate() {
                *o = sc.dbl[i as usize + n - 1];
                if i == 0 {
                    orig = r as u32;
                }
            }
            ks.sa = sa;
            sc.keyed = ks;
            return orig;
        }
        ks.sa = sa;
        sc.keyed = ks;
    }
    let (k, p) = least_rotation(&sc.dbl, n, &mut sc.cand);
    let m = n / p;
    let root = &sc.dbl[k..k + p];
    sc.sa.resize(p, 0);
    sais::<u8>(root, &mut sc.sa, 256, &mut sc.lms);
    // The unrotated block is rotation (n-k) of the rotated one, i.e. root
    // rotation q.
    let q = ((n - k) % n % p) as i32;
    let mut orig = 0u32;
    let last = |sa: i32| {
        if sa == 0 {
            root[p - 1]
        } else {
            root[sa as usize - 1]
        }
    };
    if m == 1 {
        for (i, (&sa, o)) in sc.sa.iter().zip(out.iter_mut()).enumerate() {
            *o = last(sa);
            if sa == q {
                orig = i as u32;
            }
        }
    } else {
        for (i, (&sa, o)) in sc.sa.iter().zip(out.chunks_exact_mut(m)).enumerate() {
            o.fill(last(sa));
            if sa == q {
                orig = (i * m) as u32;
            }
        }
    }
    orig
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Naive reference: sort rotations directly.
    fn naive_bwt(t: &[u8]) -> (Vec<u8>, Vec<usize>) {
        let n = t.len();
        let mut idx: Vec<usize> = (0..n).collect();
        idx.sort_by(|&a, &b| {
            let ra = t[a..].iter().chain(&t[..a]);
            let rb = t[b..].iter().chain(&t[..b]);
            ra.cmp(rb)
        });
        let l = idx.iter().map(|&i| t[(i + n - 1) % n]).collect();
        // Rows equal to rotation 0 (several when periodic).
        let rows = idx
            .iter()
            .enumerate()
            .filter(|&(_, &i)| t[i..].iter().chain(&t[..i]).eq(t.iter()))
            .map(|(r, _)| r)
            .collect();
        (l, rows)
    }

    fn check(t: &[u8]) {
        let mut out = vec![0u8; t.len()];
        let mut sc = BwtScratch::default();
        let o = bwt(t, &mut out, &mut sc);
        let (l, rows) = naive_bwt(t);
        assert_eq!(out, l, "bwt mismatch for {t:?}");
        if !t.is_empty() {
            assert!(rows.contains(&(o as usize)), "origPtr {o} not in {rows:?}");
        }
    }

    #[test]
    fn least_rotation_and_period_match_naive() {
        let mut s: u64 = 11;
        let mut cand = vec![];
        for len in 1..200usize {
            for alpha in [1u64, 2, 3, 5] {
                let base: Vec<u8> = (0..len)
                    .map(|_| {
                        s = s
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        ((s >> 33) % alpha) as u8
                    })
                    .collect();
                for reps in [1usize, 2, 3] {
                    let t: Vec<u8> = base.repeat(reps);
                    let n = t.len();
                    let rot = |i: usize| -> Vec<u8> { [&t[i..], &t[..i]].concat() };
                    let best = (0..n).map(rot).min().unwrap();
                    let period = (1..=n)
                        .find(|&p| n.is_multiple_of(p) && rot(p) == t)
                        .unwrap();
                    let d = t.repeat(2);
                    let (k, p) = least_rotation(&d, n, &mut cand);
                    assert_eq!(rot(k), best, "least rotation of {t:?}");
                    assert_eq!(p, period, "period of {t:?}");
                }
            }
        }
    }

    /// Both sort paths, forced, on the same inputs: low and high entropy,
    /// near-periodic, and long-repeat blocks.
    #[test]
    fn keyed_sort_and_sais_agree_with_naive() {
        let mut s: u64 = 5;
        let mut rnd = |m: u64| {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (s >> 33) % m
        };
        let mut inputs: Vec<Vec<u8>> = vec![];
        for len in [16usize, 17, 40, 100, 333, 1000, 3000] {
            for alpha in [2u64, 4, 256] {
                inputs.push((0..len).map(|_| rnd(alpha) as u8).collect());
            }
            let unit: Vec<u8> = (0..7).map(|_| rnd(3) as u8).collect();
            let mut near = unit.repeat(len / 7 + 3);
            near.truncate(len);
            let last = near.len() - 1;
            near[last] ^= 1; // primitive, but rotations share long prefixes
            inputs.push(near);
            inputs.push(unit.repeat(len / 7 + 3)); // periodic
        }
        for t in inputs {
            let n = t.len();
            let (want, rows) = naive_bwt(&t);
            let d = [&t[..], &t[..], &[0u8; 8][..]].concat();
            let mut sa = vec![];
            let mut ks = KeyScratch::default();
            if keyed_sort(&d, n, &mut sa, &mut ks, usize::MAX) {
                let got: Vec<u8> = sa.iter().map(|&i| d[i as usize + n - 1]).collect();
                assert_eq!(got, want, "keyed bwt of {t:?}");
                let o = sa.iter().position(|&i| i == 0).unwrap();
                assert!(rows.contains(&o));
            } else {
                // Only equal rotations may defeat an unbounded keyed sort.
                assert!(rows.len() > 1, "keyed sort gave up on primitive {t:?}");
            }
            // A zero budget must give up, not mis-sort.
            let mut sa0 = vec![];
            let ok0 = keyed_sort(&d, n, &mut sa0, &mut ks, 0);
            if ok0 {
                let got: Vec<u8> = sa0.iter().map(|&i| d[i as usize + n - 1]).collect();
                assert_eq!(got, want);
            }
            check(&t);
        }
    }

    #[test]
    fn bwt_matches_naive_rotation_sort() {
        for t in [
            &b""[..],
            b"a",
            b"ab",
            b"ba",
            b"aaaa",
            b"abab",
            b"banana",
            b"abracadabra",
            b"mississippi",
            b"abcabcabc",
            b"zyxwvu",
            b"aabaab",
            b"baabaa",
        ] {
            check(t);
        }
        let mut s: u64 = 7;
        for len in 1..300 {
            for alpha in [2u64, 3, 4, 26, 256] {
                let t: Vec<u8> = (0..len)
                    .map(|_| {
                        s = s
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        ((s >> 33) % alpha) as u8
                    })
                    .collect();
                check(&t);
                // Periodic variants.
                let mut p = t[..len.min(7)].to_vec();
                let r = p.clone();
                for _ in 0..(len % 5) {
                    p.extend_from_slice(&r);
                }
                check(&p);
            }
        }
    }
}

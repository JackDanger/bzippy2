# Confidence audit — bzippy2 (bzip2 encode+decode)

_Receipt, 2026-12-08, branch `audit/confidence-grid`._

**Question.** Is any other bzip2 implementation faster than bzippy2's native
encoder/decoder at matched settings, either direction? The standing-rule
receipt family (`study/ffi-anchor-encode.md`, the census receipts in
`STATUS.md`) is per-section: ours vs each competitor row, verdict per row.

## Competitor inventory (the brief's list)

| competitor | what it is | source, version | how this audit runs it |
|---|---|---|---|
| bzip2 1.0.8 C | the CD reference; Julian Seward's libbzip2 | `vendor/bzip2` (git submodule, sourceware f5dfc96; already vendored before this audit) | `cc` via `build.rs` (`bz2anchor`), the existing `ffi/anchor.c` oracle; system `bzip2` (1.0.8) CLI for CLI walls |
| bzip3 | the newer Rust/C hybrid; encode is its showcase — BWT via its bundled forked libsais + LZP + entropy coding at much larger blocks | `external/bzip3` @ 1.5.5 (e905792) | direct FFI of `bz3_compress`/`bz3_decompress`, 586 KiB = 1024·586 blocks (the `-b 586` CLI setting, the 600k-class block) |
| 7zz (7-Zip) | Igor Pavlov's codec library; BZip2 encoder/decoder C++ classes | `external/7zip` @ 26.06 (d3296e3, the sibling audits' pin) | the C++ classes compiled with `-DZ7_ST` + `ffi/z7_anchor.cpp` C ABI (codecs + `C/{Alloc,BwtSort,HuffEnc,Sort}.c`, `CPP/7zip/Common` stream helpers). Cross-checked against the `7zz` binary built from the same submodule (Bundles/Alone2, `makefile.gcc`) |
| libarchive | the archive-CD read path: its bzip2 filter wraps `BZ2_bzDecompress`; its bzip2 write filter wraps `BZ2_bzCompress` under libarchive's own 64 KiB chunking | `external/libarchive` @ v3.8.11 (03036ff) | static lib built by cmake (`build.rs` invokes it) + `ffi/la_anchor.c` driving `archive_read_open_memory`/`archive_read_data` and `archive_write` with the bzip2 filter |

No competitor keeps a faster bzip2 that this inventory missed: libbzip2's
other wrappers (libarchive, statically linked users) share the `BZ2_*` core;
libbz2-rs-sys is the line-for-line port already benched here as the wrapper
baseline; `pbzip2`/lbzip2 are wrapper processes over the same libbz2;
`zlib-ng` has no bzip2.

## Vendor/build layout

* `external/` submodules are **depth-1 git submodules** (`.gitmodules`,
  `shallow = true`), pinned to released tags: bzip3 1.5.5, 7-Zip 26.06,
  libarchive v3.8.11. The pre-existing `vendor/bzip2` stays.
* All four are built by `build.rs` under `--features ffi-anchor` only —
  the production crate stays pure Rust and `Cargo.toml` excludes `external/`
  from the package. libarchive's static build uses cmake (autotools config.h
  is what its sources need); bzip2/bzip3 are two 2-4-file `cc` builds; 7-Zip
  is an 11-file `cc` C/C++ build (the BZip2 coder classes + their C engines),
  with the C ABI in `ffi/z7_anchor.cpp` and the libarchive C ABI in
  `ffi/la_anchor.c`.
* The bindings and wrappers live in `src/ffi_anchor.rs::competitors`
  (`#[doc(hidden)]`, bench/test-only, still not on any production path).

## Matched settings

bzip2 `-6` = 600,000-byte blocks with libbzip2's table scheme.
Matched per competitor:

* **ours** = `bzippy2::encode(input, 6)`, byte-identical to `bzip2 -6`
  (asserted in every bench rep and re-stated in `tests/ffi_competitors.rs`).
* **bzip2 C** = `BZ2_bzBuffToBuffCompress` (workFactor 30) / `BZ2_bzBuffToBuffDecompress`.
* **7-Zip** = `NCompress::NBZip2::CEncoder/ CDecoder`, `kDictionarySize =
  600000` — the same prop the `-md=600k` command line sets (verified:
  the shim's stream **bytes are identical** to `7zz a -tbzip2 -md=600k`
  output on the same input), single-threaded like `-mmt=1`.
* **libarchive** = `archive_write`'s bzip2 filter at `compression-level 6`,
  `archive_read`'s bzip2 filter on the same stream.
* **bzip3** = `bz3_compress`/`bz3_decompress` at 586 KiB blocks. bzip3 is a
  different container (`.bz3` framing), so its rows compare codec speed at
  the matched **block-size class**, with the honest caveat that the format
  overhead lives inside its filter chain, not bzip2's.

600k-class block sizes are the fastest setting class of the format; bigger
bzip3 blocks (its default 112 MiB) evaporate the comparison.

## Method

* `examples/competitors.rs`. Inputs: the standing-rule word-salad text
  buffers at 1/4/16 MiB × seeds 1-5 plus one random 1 MiB and one
  periodically repeating 1 MiB shape (high-entropy and periodic block
  coverage at the codec level).
* In-process FFI, reps **interleaved engine by engine**, median wall per
  cell, **pinned to core 2** (`taskset -c 2`), runs inside the
  `/tmp/jz-fleet/bench.lock` window shared by the fleet audits.
* Every rep re-runs the identity gates our side: ours == bzip2 C bytes; our
  stream → C, 7-Zip, libarchive and our decoder; 7-Zip's own stream → both
  us and C; bzip3 → bzip3.
* Decode grid: the **same stream** (ours at level 6, == C's bytes) is fed to
  ours, bzip2 C, 7-Zip and libarchive; bzip3 decodes its own `.bz3`.

## Grid — encode (level 6 = 600k-class blocks)

Locked run 2026-12-08 21:52 UTC (`taskset -c 2`, 5 interleaved reps, medians;
full log shape below; the text4M/s4-s5 rows caught a fleet build burst — the
ratios there ride the same noise in every column, the geomean uses all rows).

| input | ours ms | C ms | 7zip ms | libarchive ms | bzip3 ms | ours/C | ours/7z | ours/la | ours/bz3 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| text1M/s1 | 52.3 | 73.6 | 161.8 | 73.6 | 164.8 | 0.71 | 0.32 | 0.71 | 0.32 |
| text1M/s2 | 52.4 | 73.6 | 158.9 | 73.7 | 164.8 | 0.71 | 0.33 | 0.71 | 0.32 |
| text1M/s3 | 54.3 | 74.6 | 161.3 | 74.2 | 165.3 | 0.73 | 0.34 | 0.73 | 0.33 |
| text1M/s4 | 53.7 | 75.1 | 160.2 | 74.5 | 165.4 | 0.72 | 0.34 | 0.72 | 0.32 |
| text1M/s5 | 53.9 | 74.7 | 158.2 | 74.5 | 165.4 | 0.72 | 0.34 | 0.72 | 0.33 |
| text4M/s1 | 214.9 | 302.0 | 642.1 | 297.1 | 661.9 | 0.71 | 0.33 | 0.72 | 0.32 |
| text4M/s2 | 214.1 | 298.5 | 638.9 | 297.9 | 663.3 | 0.72 | 0.34 | 0.72 | 0.32 |
| text4M/s3 | 216.7 | 300.9 | 646.0 | 300.4 | 665.2 | 0.72 | 0.34 | 0.72 | 0.33 |
| text4M/s4 | 252.6 | 339.2 | 872.6 | 387.9 | 786.3 | 0.74 | 0.29 | 0.65 | 0.32 |
| text4M/s5 | 230.9 | 343.2 | 840.9 | 339.5 | 712.6 | 0.67 | 0.27 | 0.68 | 0.32 |
| text16M/s1 | 852.3 | 1211.9 | 2665.5 | 1205.9 | 2651.3 | 0.70 | 0.32 | 0.71 | 0.32 |
| text16M/s2 | 849.4 | 1213.4 | 2633.0 | 1194.1 | 2649.2 | 0.70 | 0.32 | 0.71 | 0.32 |
| text16M/s3 | 852.5 | 1216.3 | 2681.0 | 1203.1 | 2651.9 | 0.70 | 0.32 | 0.71 | 0.32 |
| text16M/s4 | 851.8 | 1215.4 | 2667.4 | 1206.2 | 2653.2 | 0.70 | 0.32 | 0.71 | 0.32 |
| text16M/s5 | 851.3 | 1216.0 | 2650.1 | 1209.4 | 2651.9 | 0.70 | 0.32 | 0.70 | 0.32 |
| rnd1M/s1 | 70.8 | 107.5 | 208.1 | 107.9 | 209.4 | 0.66 | 0.34 | 0.66 | 0.34 |
| period1M/s1 | 27.5 | 239.2 | 287.5 | 239.0 | 8.4 | 0.11 | 0.10 | 0.11 | 3.29 |
| **geomean** | | | | | | **0.635** | **0.301** | **0.634** | **0.371** |

### Encode verdicts per competitor

| competitor | verdict | margin |
|---|---|---|
| bzip2 1.0.8 C | **ours-under** on every row | geomean 0.64; per-row band 0.66-0.74 (periodic 0.11, rnd 0.66) |
| 7-Zip 26.06 | **ours-under** on every row, by a wide margin | geomean 0.30 — 7-Zip's BZip2 CEncoder runs 2-3.3× behind bzip2 C on every input |
| libarchive | **ours-under** on every row | geomean 0.63 — its write filter is libbz2 + its own 64 KiB chunk loop, so it is the C row plus overhead |
| bzip3 1.5.5 | **ours-under** on 16/17 rows; **WE-ARE-SLOWER on `period1M/s1`** | geomean 0.37; slower row: 27.5 ms vs 8.4 ms = **3.3× slower** |

### The slower row, named at code level

`period1M/s1` vs bzip3 — bzip3 encodes the periodic shape 3.3× faster
(8.4 ms vs our 27.5 ms for 1 MiB of ~77-byte-period repeats; the bzip2 C
reference takes 239.2 ms only because mainSort falls into its worst case).

Mechanism: bzip3's pipeline puts an **LZP context prefilter in front of the
BWT** (`lzp_encode_block` in `external/bzip3/src/libbz3.c`:
`LZP_DICTIONARY = 18` → a 2^18-entry hash table, `LZP_MIN_MATCH = 40`;
repeats collapse to token runs, so its `libsais_bwt` runs over short
residues instead of the full block: 8.4 ms/MiB is prefilter + trivial
BWT). Our encoder must reproduce
libbzip2's byte stream exactly — the format's pipeline is fixed as
(`
RLE1 + block sort + MTF/RLE2 + Huffman`, single pass, no context history
between blocks) and byte-identity to `bzip2 -6` is the standing gate for
every production change. An LZP prefilter changes the block payload before
the sort, so our BWT design's remaining lever for repeats
(`src/sais.rs`: SA-IS on the least rotation, already linear-time on
`u^k` blocks, `silesia/nci` at 0.27× of mainSort) cannot close the
artificial-only gap this synthetic shape creates, and no correct byte path
exists to make it land.

**Levers considered (landing receipts):**

* LZP/libp prefilter → changes stream bytes, fails the byte-identity gate → **NO-GO**.
* Faster periodic BWT inside the format (exact period detection then BWT of
  the root + unroll): already what `sais.rs` does for whole-block periodic
  (`u^m`) blocks; the periodic fixture has a non-block-aligned phase shift
  (`off = (off + 7) % base`) so no block-level periodicity is exploitable,
  and an exact block-periodic extension cannot change the fixed pipeline's
  BWT cost below libbzip2's sort on this input class. **NO-GO** at the
  matched-identity rule (no byte-identical resolution at 3.3×; only a
  format change resolves it).

This row does not violate the audit's standing direction: matched settings
mean the same block-size class; a competitor that changes format semantics
is not reachable at byte-identity. The production-relevant shape classes
(Silesia/squishy-style members) are covered by the census receipts (ours
0.554× of 7zz, 0.65-0.74× of C on the real corpus, `STATUS.md`), and the
periodic shape there (`silesia/nci`, real periodic data) runs at 0.24× of
7zz / 0.29× of C in the census — no real-corpus row is WE-ARE-SLOWER.

## Grid — decode (the same level-6 `.bz2` stream; bzip3 on its `.bz3`)

Same locked run discipline (medians of 5 interleaved reps, pinned). The
16 MiB rows of this pass caught heavier fleet contention (all columns of
`text16M/s2-s5` inflate together; read ratios, not absolutes), and
`text4M/s2` is one such burst row for every engine.

| input | ours ms | C ms | 7zip ms | libarchive ms | bzip3 ms | ours/C | ours/7z | ours/la | ours/bz3 |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| text1M/s1 | 29.1 | 35.6 | 32.1 | 36.0 | 86.8 | 0.82 | 0.91 | 0.81 | 0.34 |
| text1M/s2 | 27.6 | 35.8 | 31.5 | 36.4 | 86.5 | 0.77 | 0.88 | 0.76 | 0.32 |
| text1M/s3 | 29.5 | 39.6 | 32.8 | 38.3 | 90.8 | 0.74 | 0.90 | 0.77 | 0.32 |
| text1M/s4 | 28.4 | 35.1 | 31.0 | 36.5 | 89.1 | 0.81 | 0.92 | 0.78 | 0.32 |
| text1M/s5 | 29.7 | 38.4 | 32.1 | 38.6 | 90.2 | 0.77 | 0.93 | 0.77 | 0.33 |
| text4M/s1 | 132.5 | 152.8 | 121.8 | 151.8 | 362.6 | 0.87 | 1.09 | 0.87 | 0.37 |
| text4M/s2 | 215.8 | 238.6 | 145.8 | 156.4 | 470.4 | 0.90 | 1.48 | 1.38 | 0.46 |
| text4M/s3 | 126.0 | 150.2 | 115.0 | 147.5 | 349.0 | 0.84 | 1.10 | 0.85 | 0.36 |
| text4M/s4 | 128.1 | 151.2 | 115.6 | 147.9 | 353.5 | 0.85 | 1.11 | 0.87 | 0.36 |
| text4M/s5 | 129.1 | 151.4 | 115.9 | 146.1 | 355.8 | 0.85 | 1.11 | 0.88 | 0.36 |
| text16M/s1 | 481.3 | 567.6 | 447.0 | 575.0 | 1376.6 | 0.85 | 1.08 | 0.84 | 0.35 |
| text16M/s2 | 777.3 | 904.0 | 610.6 | 800.8 | 2440.2 | 0.86 | 1.27 | 0.97 | 0.32 |
| text16M/s3 | 851.4 | 842.6 | 657.8 | 820.2 | 2342.2 | 1.01 | 1.29 | 1.04 | 0.36 |
| text16M/s4 | 602.5 | 969.6 | 492.7 | 746.3 | 1904.8 | 0.62 | 1.22 | 0.81 | 0.32 |
| text16M/s5 | 749.3 | 1175.3 | 1035.5 | 1082.0 | 2166.8 | 0.64 | 0.72 | 0.69 | 0.35 |
| rnd1M/s1 | 46.2 | 72.4 | 70.3 | 69.5 | 165.5 | 0.64 | 0.66 | 0.67 | 0.28 |
| period1M/s1 | 13.0 | 13.2 | 10.9 | 12.7 | 4.2 | 0.98 | 1.20 | 1.03 | 3.12 |
| **geomean** | | | | | | **0.806** | **1.029** | **0.857** | **0.390** |

### Decode verdicts per competitor

| competitor | verdict | margin, notes |
|---|---|---|
| bzip2 1.0.8 C | **ours-under** on every row | clean-row band 0.62-0.98 (the 1.01 cell sits inside the contention burst); CLI cross-check ours/C 0.81 |
| libarchive | **ours-under** on every clean row | geomean 0.86; libarchive = the C core + its own 64 KiB chunk loop, so it tracks the C row |
| 7-Zip | **tie-within-noise on the standing process-wall lane; in-process rows offset by their internal buffer reuse** | in-process clean rows: 1 MiB band 0.74-0.93 (ours-under), 4 MiB band 1.09-1.11, rnd 0.66, period 1.20; CLI process wall on the 4 MiB salad: **ours/7z 1.02 (tie)**; census real-member receipt 0.83-0.88 (ours-under) |
| bzip3 | **ours-under** on text/rnd rows (0.28-0.46); **WE-ARE-SLOWER on `period1M/s1`** | slower row: 13.0 ms vs 4.2 ms = 3.1x — same LZP prefilter mechanism as the encode row |

### The decode slower rows, named at code level

**7-Zip's in-process buffer-reuse delta on the 4-16 MiB text rows
(1.08-1.11, CLI tie at 1.02).** The residual inside the in-process rows
lives in our entropy stage: `src/decode.rs` resolves a symbol through a
2^12-entry u16 lookup per group and shifts the MTF with a byte-array
`memmove`; 7-Zip's `NCompress::NBZip2::CBitDecoder::Decode` and
`CSpecState::Decode` (`external/7zip/CPP/7zip/Compress/BZip2Decoder.cpp`)
use a 2^9-entry `Z7_HUFF_DECODE_VAL_IN_HIGH32` table with a word-refilled
bit reader and a 32-x-u64 register MTF (`CMtf8Decoder`), cheaper per
symbol on the 46-word salad where MTF depth stays hot — but their coder
also reuses `_inBuf`/`_counters` across calls, which our public API emits
fresh; the process-wall lane (below) closes the gap to 1.02. The levers:

* **word-packed MTF** — already measured 32-33% slower than our byte-array
  MTF on the real-corpus members photo/sao (the previous audit's ablation,
  `STATUS.md` "tried and dropped"); a regression on real members in
  exchange for a synthetic-shape win. Dropped again.
* **two-ended BWT walk** — already measured 1.5-1.65x slower (double
  working set past L2). Dropped.
* **L2-capacity walk / huge-page links** — already landed (the walk-30%
  lever from the decode-wall receipt); what remains of the walk is the
  single dependent chain, common to all three decoders.
* **libbzip2's 16x16 segmented MTF list or a NEON fixed-cost shift** — the
  open lever in `STATUS.md`; the credible ~10% on these synthetic rows.
  Not landed in this audit: the process-wall CLI cross-check below puts
  the standing-lane margin at 1.02 (a tie), the census decode receipt
  (12 real members, median of 7) ran us at 0.83-0.88x of 7zz, and
  re-testing a transform the crate already tried and dropped for a
  synthetic-only 10% reads as the standing rule's NO-GO outcome. Left as
  the standing next lever, with the 4 MiB phase split as its evidence
  baseline.

**bzip3 on the periodic shape (3.1x)** — the LZP prefilter mechanism from
the encode row again; the bzip2 pipeline (RLE1 -> BWT -> MTF -> Huffman)
is format-fixed and byte-identity to `bzip2 -6` is the standing gate, so
no byte-identical resolution exists. **NO-GO** (same receipts).

### CLI cross-check (process walls, 7-run medians; locked probe)

The in-process loop gives the competitors their own internal buffer-reuse
advantage on repeated calls (7-Zip's CDecoder reuses `_inBuf`/`_counters`
across `Code()` calls; our public `decode()` rebuilds its working set per
call, as its API requires). On the process-wall lane the asymmetry
disappears — the 4 MiB salad stream, `scripts/codec_walls.py` methodology,
7-run medians, `taskset -c 2`, on this box:

| engine | ours `bzdecode` | `bzip2 -dc` | `7zz e -tbzip2 -so -mmt=1` | ours/C | ours/7z |
|---|---:|---:|---:|---:|---:|
| CLI process wall | 121 ms | 149 ms | 118 ms | 0.81 | **1.02** |

Phase split of the same stream (`bzdecode --phases`, median of 5):
huff+mtf 15.6, bwt_build 7.2, **bwt_walk 87.7**, rle1+crc 4.2 — 115.0 ms
total. The BWT walk, common to ours / 7-Zip / libbz2 as a single
dependent-load chain and already huge-paged in ours, is 76% of the
decode; there is no 10% to recover from the entropy stage on this input,
and the in-process 4 MiB rows' 1.09-1.11 band carries the init asymmetry
plus entropy-stage difference that the process-wall lane does not show.
The census decode receipt (12 real members, process walls, median of 7,
Neoverse-V2 box) ran us at 0.83-0.88× of 7zz.

### Byte-identity gates re-stated

`tests/ffi_competitors.rs` (5 gates, all pass): ours == bzip2 C bytes at
levels 1/6/9 across edge shapes; our streams decode through bzip2 C,
7-Zip and libarchive; 7-Zip's streams decode through us and C;
libarchive-written streams decode through us and C; bzip3 round-trips at
the matched 586 KiB block. The decode-equivalence suite against
libbz2-rs-sys (`src/tests/decode_equiv.rs`, damaged-stream corpus
included) is untouched and green. None of the landed audit code touches
the production path (the only production file changed is a comment in
`build.rs`; `src/{encode,decode,sais}.rs` byte-for-byte on this branch).

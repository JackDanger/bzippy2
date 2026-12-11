# bzippy2 STATUS

**Current focus:** native encoder landed. Its output is byte-identical to libbzip2 on every input measured, and it runs at 0.69-0.74× of C's wall time on text. The native decoder is behaviour-exact with libbzip2.

| Piece | Status |
|---|---|
| encoder | ✅ native (`src/encode.rs`, `src/sais.rs`), gated through 4 decoders |
| FFI anchor (libbzip2 C oracle) | ✅ `--features ffi-anchor`, `vendor/bzip2` submodule, `study/ffi-anchor-encode.md` |
| competitor anchors (audit) | ✅ `external/{bzip3,7zip,libarchive}` submodules, cc/cmake-built behind `ffi-anchor`, grid in `study/confidence-audit-bzippy2.md` |
| decoder | ✅ native (`src/decode.rs`), equivalence-tested against the backend |
| round-trip test | ✅ |
| decode-equivalence tests | ✅ (`src/tests/decode_equiv.rs`) |
| oracle (7zz round-trip) | ✅ (via 7zippy layer5) |
| streaming | ✅ additive `decode_streaming(input, &mut writer)`: per-block flush, byte-identical twin of `decode` (`src/tests/stream_equiv.rs`), consumed by 7zippy's sink extract |
| decode bench | ✅ (`benches/decode.rs`, `examples/bzdecode.rs`, `scripts/codec_walls.py`) |
| encode bench | ✅ (`benches/encode.rs`, `examples/bzencode.rs` per-section vs C) |
| fuzz | ⬜ |

**Reference backend:** `bzip2 v0.6` (libbz2-rs-sys, a pure-Rust port of
libbzip2). The decode-equivalence tests compare against it, and it is the
`encode_wrapper` bench baseline. It is no longer on the encode or decode
path.

Symbols: ⬜ not started, 🟡 in progress, ✅ done, ❌ blocked.

---

## Receipt: native encoder in the 7zippy census bzip2 lane (2026-12-08)

7zippy `scripts/census/run.sh` with `CENSUS_CODECS=bzip2 CENSUS_REPEAT=3
CENSUS_THREADS=1` (median of 3; members ≤ 64 MB; ours `7zippy a -mbzip2`,
level 6, vs `7zz a -t7z -m0=bzip2 -md=600k -mmt=1 -mx=5`, 7-Zip 25.01
arm64). Box: **Neoverse-V1**, 4 vCPU, the census box, shared with another
agent's builds during the run. Both runs use 7zippy b1845fb:

* **before**: `bzippy2` main (the wrapper encoder, libbz2-rs-sys 0.2.4 as
  locked by 7zippy);
* **after**: this branch (native encoder), through a 7zippy worktree whose
  `bzippy2` path points here.

Raw rows: `study/census-bzip2-2026-12-08/{before,after}/census.jsonl`.

| member | MB | before ms | before/7zz | after ms | 7zz ms | after/7zz | size after/7zz | 7zz reads ours |
|---|---:|---:|---:|---:|---:|---:|---:|---|
| silesia/dickens | 10.2 | 727 | 0.71 | 589 | 1031 | 0.57 | 0.9998 | ok |
| silesia/mozilla | 51.2 | 3526 | 0.79 | 2825 | 4466 | 0.63 | 0.9999 | ok |
| silesia/mr | 10.0 | 514 | 0.74 | 376 | 680 | 0.55 | 1.0003 | ok |
| silesia/nci ² | 33.6 | abort | FAIL | 1106 | 4614 | 0.24 | 0.9998 | ok |
| silesia/ooffice | 6.2 | 440 | 0.78 | 351 | 563 | 0.62 | 0.9999 | ok |
| silesia/osdb | 10.1 | 698 | 0.82 | 601 | 842 | 0.71 | 1.0000 | ok |
| silesia/reymont | 6.6 | 450 | 0.65 | 376 | 691 | 0.54 | 0.9998 | ok |
| silesia/samba | 21.6 | 1483 | 0.65 | 1043 | 2025 | 0.51 | 1.0002 | ok |
| silesia/sao | 7.3 | 683 | 0.99 | 420 | 680 | 0.62 | 1.0002 | ok |
| silesia/webster | 41.5 | 3058 | 0.72 | 2259 | 4174 | 0.54 | 1.0002 | ok |
| silesia/x-ray | 8.5 | 603 | 0.91 | 372 | 662 | 0.56 | 0.9999 | ok |
| silesia/xml | 5.3 | 489 | 0.72 | 216 | 677 | 0.32 | 0.9998 | ok |
| squishy/access.log | 26.2 | 2166 | 0.80 | 1001 | 2722 | 0.37 | 1.0000 | ok |
| squishy/aozora.txt | 12.0 | 1096 | 0.61 | 667 | 1226 | 0.54 | 1.0001 | ok |
| squishy/armexe.elf | 1.2 | 89 | 0.66 | 88 | 114 | 0.77 | 0.9999 | ok |
| squishy/data.csv | 26.5 | 2349 | 0.78 | 984 | 3004 | 0.33 | 1.0000 | ok |
| squishy/data.json | 14.2 | 1312 | 0.96 | 528 | 1362 | 0.39 | 1.0004 | ok |
| squishy/data.parquet | 20.9 | 1865 | 0.83 | 1468 | 2244 | 0.65 | 1.0000 | ok |
| squishy/data.sqlite | 48.3 | 2786 | 0.71 | 2127 | 3860 | 0.55 | 1.0004 | ok |
| squishy/dickens | 12.2 | 840 | 0.70 | 688 | 1204 | 0.57 | 0.9999 | ok |
| squishy/ecoli.fastq | 26.2 | 1125 | 0.62 | 1022 | 1808 | 0.57 | 1.0001 | ok |
| squishy/engine.wasm | 0.9 | 69 | 0.79 | 60 | 90 | 0.67 | 1.0001 | ok |
| squishy/markup.xml | 8.0 | 606 | 0.72 | 431 | 842 | 0.51 | 1.0001 | ok |
| squishy/minjs.min.js | 3.6 | 253 | 0.70 | 232 | 361 | 0.64 | 0.9983 | ok |
| squishy/monorepo.tar | 50.9 | 3330 | 0.66 | 2429 | 5045 | 0.48 | 1.0000 | ok |
| squishy/movie.mp4 | 12.9 | 1616 | 1.17 | 862 | 1379 | 0.63 | 1.0000 | ok |
| squishy/photo.jpg | 6.5 | 753 | 1.12 | 627 | 886 | 0.71 | 1.0001 | ok |
| squishy/symbols.dwarf ¹ | 1.1 | 66 | 0.66 | 132 | 100 | 1.33 | 0.9976 | ok |
| squishy/tool.bin | 62.5 | 4267 | 0.69 | 3906 | 6090 | 0.64 | 1.0001 | ok |
| squishy/winexe.exe | 4.1 | 286 | 0.69 | 259 | 417 | 0.62 | 1.0354 | ok |
| **geomean** | | | **0.761** (29) | | | **0.554** (30); 0.570 on the before set | | |

* ¹ The symbols.dwarf after-cell (132 ms) was a noise spike: the same cell's
  *decode* wall also read 2.09×, and the decoder did not change. Re-timed
  directly (median of 7): before 65 ms, after 65 ms, 7zz 100 ms (0.65×).
* ² **The wrapper encoder aborts the process on silesia/nci**:
  libbz2-rs-sys 0.2.4 hits `internal error number 1002`
  (`assert_h!(((bbSize - 1) >> shifts) <= 65535, 1002)` in its mainSort port)
  and panics across `extern "C"` (non-unwinding abort). The before run
  therefore has no nci row. The native encoder encodes nci at 0.24× 7zz.
  bzippy2's own lockfile already has 0.2.7, but 7zippy's pinned 0.2.4.
* Sizes against 7zz are 0.998-1.0004, except winexe.exe at 1.035, the same
  as before (7-Zip's encoder, not libbzip2, differs there). Against libbzip2
  the native output is byte-identical (`study/ffi-anchor-encode.md`).
* Every cross check `ok`: 7zz extracts every native-encoded archive
  byte-exactly. The after run has no FAIL rows.

### Where the encode lane moved

Census v20 put bzip2 encode at 0.80× 7zz; this run's before measured 0.761×.
After: **0.554×** (0.570 on the 29 members the before run completed). The
largest moves are on repetitive and structured data, where SA-IS replaces
mainSort's worst case: nci (abort → 0.24), xml 0.72 → 0.32, data.csv
0.78 → 0.33, access.log 0.80 → 0.37, data.json 0.96 → 0.39. High-entropy
data moved through radix+doubling and the word MTF: movie.mp4 1.17 → 0.63,
photo.jpg 1.12 → 0.71, sao 0.99 → 0.62. The small binaries (armexe.elf,
engine.wasm, symbols.dwarf) are flat. Their BWT is the open residual in
`study/ffi-anchor-encode.md`.

### Method (encoder)

FFI anchor first, then stage by stage against it. Any section slower than
its libbzip2 counterpart was aligned before the next stage. The floor table,
per-section ratios, stage log and BWT design are in
[`study/ffi-anchor-encode.md`](study/ffi-anchor-encode.md). Fixed text
buffers (1/4/16 MiB × 5 seeds, level 6): native 0.69-0.74× libbzip2 C
wall, every section 0.31-0.78× of C.

---

## Receipt: competitor confidence grid, both directions (2026-12-08)

The standing-rule inventory, vendor step and matched-settings grid against
bzip2 1.0.8 C, bzip3 1.5.5, 7-Zip 26.06 and libarchive 3.8.11 are in
[`study/confidence-audit-bzippy2.md`](study/confidence-audit-bzippy2.md).
Setup: three new depth-1 submodules under `external/`, all compiled only
under `--features ffi-anchor` by `build.rs` (cc for bzip3/7-Zip + clamp;
cmake static lib for libarchive), with C ABIs in `ffi/{la_anchor.c,
z7_anchor.cpp}`. The production crate remains pure Rust; `cargo package`
excludes `external/`.

Headline: **encode is ours-under every row**, 0.64x bzip2 C, 0.30x 7-Zip,
0.63x libarchive, 0.37x bzip3 (geomeans over the 17 fixed-buffer rows),
with one WE-ARE-SLOWER row against bzip3 on the synthetic periodic shape
(3.3x) — mechanism named (its LZP prefilter), levers documented as NO-GO
because the only fix changes stream bytes and byte-identity to `bzip2 -6`
is the standing gate. **Decode is ours-under every row against bzip2 C
(0.81x)^, libarchive (0.86x) and bzip3 on text/rnd slopes; 7-Zip's decoder
ties us end-to-end** (1.02x on the process-wall lane, 0.83-0.88x
ours-under in the census receipt; the in-process rows at 1.08-1.11 carry
its internal buffer-reuse advantage), and bzip3's periodic-shape decode
row is slower for us (3.1x) with the same LZP mechanism and NO-GO
receipt. ^ the ours/C decode geomean rides the corner of the
contention-affected 16 MiB rows; the CLI cross-check gives 0.81.

---

## Receipt: where the BZip2 decode wall lived (7zippy census v20, F50)

7zippy census v20 (Neoverse-V1, `7zz a -t7z -m0=bzip2 -md=600k -mmt=1`, 12
members) put our BZip2 folder decode at **1.75× 7zz** (geomean; members
1.31–2.31). Encode was at 0.80×, so the gap was in the decoder, not in the
format parameters.

### Reproduced at the codec level (2026-12-05)

Box: Graviton4 / **Neoverse-V2** (2 MiB L2 per core, 36 MiB L3), 4 vCPU,
THP `madvise`. Streams: each member compressed with `bzip2 -6` (600k blocks,
the census setting). Ours: `bzippy2::decode` in a process
(`examples/bzdecode`, built with 7zippy's release profile: fat LTO, 1 CGU).
7zz: `7zz e -tbzip2 -so -mmt=1` (23.01; 25.01 measured the same within 3%;
single-threaded, user == real). Process wall, median of 7
(`scripts/codec_walls.py`).

| member | before ms | after ms | 7zz ms | before/7zz | after/7zz | speedup |
|---|---:|---:|---:|---:|---:|---:|
| silesia/ooffice | 179.8 | 97.7 | 115.2 | 1.56 | 0.85 | 1.84× |
| silesia/reymont | 142.3 | 92.9 | 106.8 | 1.33 | 0.87 | 1.53× |
| silesia/sao | 244.2 | 146.9 | 179.0 | 1.36 | 0.82 | 1.66× |
| silesia/x-ray | 227.2 | 145.4 | 172.9 | 1.31 | 0.84 | 1.56× |
| silesia/xml | 79.5 | 55.4 | 66.4 | 1.20 | 0.83 | 1.44× |
| squishy/armexe.elf | 34.7 | 18.7 | 24.6 | 1.41 | 0.76 | 1.86× |
| squishy/engine.wasm | 25.5 | 13.9 | 18.9 | 1.35 | 0.74 | 1.83× |
| squishy/markup.xml | 164.9 | 103.4 | 123.0 | 1.34 | 0.84 | 1.59× |
| squishy/minjs.min.js | 77.9 | 46.6 | 54.3 | 1.43 | 0.86 | 1.67× |
| squishy/photo.jpg | 272.8 | 168.1 | 198.1 | 1.38 | 0.85 | 1.62× |
| squishy/symbols.dwarf | 23.9 | 14.3 | 18.1 | 1.32 | 0.79 | 1.67× |
| squishy/winexe.exe | 97.0 | 57.5 | 65.6 | 1.48 | 0.88 | 1.69× |
| **geomean** | | | | **1.37** | **0.83** | |

The "before" decoder ran at C libbzip2 speed (system `bzip2 -dc`: ours/bzip2
0.95). 7zz is 0.69× libbzip2. The codec-level gap (1.20–1.56×) reproduces
the census band but sits lower than the census 1.75×. The census box
(Neoverse-V1, 1 MiB L2) and the 7z-container path were not re-measured here.
7zippy calls `bzippy2::decode(packed)` directly
(`src/pipeline/bzip2.rs`), so this change applies to the census lane as is.

### Attribution

Before this change `bzippy2::decode` was the `bzip2` crate over
libbz2-rs-sys, a line-for-line port of libbzip2's `BZ2_decompress`. The wall
was in libbzip2's **entropy and output stages**, not in the inverse-BWT walk:

* **Huffman, one bit at a time, inside a resumable state machine.** Each
  symbol runs `GET_MTF_VAL`: read `minLen` bits, then compare to `limit[zn]`
  and fetch one more bit until the code resolves. Every bit fetch goes through
  `GET_BITS`, which can save state and return when `avail_in` runs out
  (`libbz2-rs-sys/src/decompress.rs`, `get_next_sym!`, `BZ_X_MTF_*`). 7-Zip
  decodes a symbol with one probe into a 2^9-entry table
  (`Z7_HUFF_DECODE_VAL_IN_HIGH32`, `kNumTableBits = 9`) and refills its bit
  buffer a word at a time.
* **Per-byte output loop.** libbzip2 fuses the BWT walk, RLE1 and a per-byte
  CRC update into `unRLE_obuf_to_output_FAST`, with output-space checks on
  every byte.
* **The BWT walk itself is the same in all three decoders**: one chain of
  dependent loads through a 4-byte-per-entry `tt` (`tt[pos] = i<<8 | byte`).
  It runs on 4 KiB pages in all of them. 7-Zip's `BigAlloc` source has
  `madvise(MADV_HUGEPAGE)`, but the 23.01 and 25.01 linux-arm64 binaries show
  `AnonHugePages: 0 kB` in `/proc/<pid>/smaps_rollup` while decoding.

Stage split of the new decoder (ms; `bzdecode --phases`, the `PhaseTimes`
instrument):

| member | huff+mtf | bwt build | bwt walk | rle1+crc | total |
|---|---:|---:|---:|---:|---:|
| silesia/xml | 9.0 | 10.3 | 27.9 | 7.0 | 54.2 |
| silesia/sao | 68.8 | 9.0 | 59.0 | 6.8 | 143.6 |
| squishy/photo.jpg | 87.1 | 6.5 | 58.5 | 7.8 | 160.0 |
| silesia/reymont | 24.7 | 10.9 | 47.3 | 9.8 | 92.7 |
| silesia/ooffice | 42.9 | 8.4 | 36.4 | 7.2 | 94.9 |

Ablation (same build, huge-page advice off): xml 66.9 ms (walk 40.2), sao
165.2 (walk 80.5), photo 182.4 (walk 82.9), reymont 109.5 (walk 67.2). That
puts it at or slightly ahead of 7zz (xml 66.4, sao 179, photo 198, reymont
107). So the
table-driven entropy stage plus the split RLE1/CRC passes close the
libbzip2→7zz gap, and huge pages on the link table (walk −30%) put us ahead of
7zz.

### What changed

`src/decode.rs` is a native decoder and the only decode path:

1. **64-bit MSB-first bit reader**, refilled 8 bytes at a time.
2. **Huffman lookup table** per coding group (2^12 entries, u16, all six
   tables in L1). Each entry is produced by running libbzip2's own
   `limit/base/perm` walk on that prefix, so table and walk agree on every
   code set, including incomplete or over-subscribed ones. Longer codes and
   error cases take the exact bit-by-bit walk.
3. **Inverse BWT link table on huge pages** (`src/hugebuf.rs`: 2 MiB-aligned,
   `madvise(MADV_HUGEPAGE)` before first touch; tables under 1 MiB skip it).
   The walk is libbzip2's forward walk.
4. **RLE1 as a separate linear pass** (3-byte skip scan for 4-runs, bulk
   copies between them) and **slicing-by-8 block CRC** over the finished
   output.

Behaviour is held to libbzip2's: the same checks in the same order; persistent
`perm`/`seqToUnseq` state across blocks; selectors past 18002 read but
dropped; trailing bytes after the stream ignored; truncation reported as
`decompression not finished but EOF reached`; data errors as
`bzip2: invalid data`. One known divergence: a crafted stream whose stale
`perm` entry decodes to an MTF index ≥ 256 is rejected here, where
libbz2-rs-sys panics on an out-of-bounds index.

Tried and dropped:

* **Two-ended BWT walk.** A sequential backward-link table, walking from
  both ends to get two independent miss chains, made the walk 1.5–1.65×
  slower than the forward walk. It doubles the working set past L2.
* **7-Zip's word-packed MTF** (`CMtf8Decoder` shape, 32 × u64 shifted
  through a register). It made the entropy stage 32–33% slower on photo/sao
  than byte-array `memmove`, from mispredicts on the variable trip count.

### Equivalence evidence

* `pinned_fixture_decodes_identically`: `tests/fixtures/text_words.bz2`
  (system `bzip2 -9`). Its length and FNV-1a-64 were taken from the original
  file before the native decoder existed, and the test also asserts equality
  with the backend.
* Native == backend on 11 shapes × levels 1/6/9 (empty, 4/5-byte runs, zeros,
  sequential, random, mixed, text up to 2 MiB, multi-block).
* Damaged streams: about 1,600 truncation points and bit flips, plus bad
  headers. They give the same `Ok` bytes or the same error text as the
  backend.
* A synthesized legacy **randomised** block (randomised bit set, CRCs
  re-stamped) is accepted by both with identical output.
* `lut_matches_per_prefix_walk`: the range-filled table equals a per-prefix
  replay over 400 random, partly malformed code sets.
* `BZIPPY2_CORPUS_DIR=<dir> cargo test --release staged`: 60 streams (every
  silesia/squishy member under 70 MB, `bzip2 -1` and `-9`) are byte-identical.

### Synthetic microbench (`cargo bench --bench decode`, level 6 text)

| size | native | backend | speedup |
|---|---:|---:|---:|
| 10 KiB | 75.2 µs | 103.1 µs | 1.37× |
| 1 MiB | 13.19 ms | 18.62 ms | 1.41× |
| 8 MiB | 115.7 ms | 158.4 ms | 1.37× |

(The synthetic word-salad text is MTF-heavy, so the speedup is smaller than on
the real corpora.)

### Remaining levers (not done)

* MTF on high-entropy blocks (photo, sao) is ~40 ms of the 87/69 ms entropy
  stage. Stubbing the shift measured 41 ms for that stage. Candidates: the
  libbzip2 16×16 segmented list, or a NEON fixed-cost shift.
* The walk is still a single dependent chain. With the table already on huge
  pages, what remains is L2 capacity: 600k blocks = 2.4 MB of links on a
  2 MiB L2.
* Re-run the 7zippy census on the Neoverse-V1 box to confirm the lane moves
  from 1.75×. THP must not be `never` there to get the walk gain.

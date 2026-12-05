# bzippy2 STATUS

**Current focus:** native decoder landed (behaviour-exact with libbzip2); encode is still the Phase 1 wrapper.

| Piece | Status |
|---|---|
| encoder (wrapper) | ✅ (bzip2 crate backend) |
| decoder | ✅ native (`src/decode.rs`), equivalence-tested against the backend |
| round-trip test | ✅ |
| decode-equivalence tests | ✅ (`src/tests/decode_equiv.rs`) |
| oracle (7zz round-trip) | ✅ (via 7zippy layer5) |
| streaming | ⬜ |
| decode bench | ✅ (`benches/decode.rs`, `examples/bzdecode.rs`, `scripts/codec_walls.py`) |
| encode bench | ⬜ |
| fuzz | ⬜ |

**Encode backend:** `bzip2 v0.6` (libbzip2-rs pure-Rust port). It is also the
reference that the decode-equivalence tests compare against.

Symbols: ⬜ not started, 🟡 in progress, ✅ done, ❌ blocked.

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

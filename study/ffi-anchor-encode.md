# FFI anchor: bzip2 encode

The measurement oracle for bzippy2's native encoder: canonical libbzip2,
built unmodified from `vendor/bzip2` (git submodule,
`https://sourceware.org/git/bzip2.git` at f5dfc96, depth 1) by `build.rs`
under `--features ffi-anchor`. The C is built at `-O2`, the flag in its own
Makefile.

## Setup

* Box: **Neoverse-V1** (Graviton3), 4 vCPU, THP `madvise`. This is
  the 7zippy census box. gcc 13.3.0, rustc 1.100.1, bzippy2 release
  profile.
* Inputs: seeded word-salad text (`examples/bzencode.rs::text`: a
  46-word vocabulary with skewed picks, punctuation, line breaks and the odd
  number) at **1, 4 and 16 MiB, seeds 1-5**. Level **6** (600k blocks, the
  census `-md=600k` setting).
* Each engine runs 5 times per input, interleaved. Values are medians.
  Benches are pinned to one core (`taskset -c 3`), because another agent's
  builds shared the box.
* Reproduce:
  `cargo run --release --features ffi-anchor --example bzencode` (wrapper vs C
  plus the C floor), the same with `--native` (native vs C plus per-section
  ratios), and `--file PATH` for real data.

### How the C is timed per section, without patching it

Every vendored `.c` file is compiled with `-Dfprintf=anchor_fprintf`, and the
timed entry point runs `BZ2_bzBuffToBuffCompress` at **verbosity 3**.
libbzip2 already prints a line at each stage boundary, and
`ffi/anchor.c::anchor_fprintf` turns each print into a `CLOCK_MONOTONIC`
timestamp and prints nothing:

| boundary print | marks |
|---|---|
| `    block %d: crc = …` (compressBlock, before `BZ2_blockSort`) | sort start |
| `      %d work, %d block, ratio …` (blockSort, after mainSort) | sort end |
| `      %d in block, %d after MTF …` (sendMTFValues entry) | MTF end |
| `      bytes: mapping %d, ` | tables end (includes the mapping-table emit) |
| `code lengths %d, ` | selector + code-length emit end |
| `codes %d\n` | symbol emit end |

`rle1+crc+io` is the whole call minus the block sections: RLE1, the per-byte
CRC in `ADD_CHAR_TO_BLOCK`, and buffer copies. Verbosity 3 changes no
algorithmic path; the extra per-block work is a few dozen hook calls. When
mainSort falls back to fallbackSort (the "too repetitive" print), that sort
time goes into `bwt`. No input in this study triggered it, and the
`fallback blocks` column records it. The native encoder (`EncPhaseTimes`)
uses the same boundaries: the block header goes with MTF, the mapping table
with the tables, and selector MTF with the tables, as in libbzip2.

## Floor: current wrapper vs C

The Phase 1 wrapper is the `bzip2` crate over libbz2-rs-sys, a line-for-line
Rust port of libbzip2. It matches the C anchor's speed (0.96-0.98×) and its
bytes.

| input | wrapper ms | C ms | wrapper/C | C size | wrapper size |
|---|---:|---:|---:|---:|---:|
| text1M/s1 | 72.7 | 75.0 | 0.97 | 169979 | 169979 |
| text1M/s2 | 72.3 | 75.0 | 0.96 | 169582 | 169582 |
| text1M/s3 | 72.2 | 74.9 | 0.96 | 169943 | 169943 |
| text1M/s4 | 72.2 | 74.4 | 0.97 | 169867 | 169867 |
| text1M/s5 | 72.1 | 74.1 | 0.97 | 170155 | 170155 |
| text4M/s1 | 289.6 | 298.5 | 0.97 | 678680 | 678680 |
| text4M/s2 | 287.4 | 298.9 | 0.96 | 678935 | 678935 |
| text4M/s3 | 287.9 | 298.1 | 0.97 | 678640 | 678640 |
| text4M/s4 | 287.1 | 297.7 | 0.96 | 679416 | 679416 |
| text4M/s5 | 286.5 | 299.4 | 0.96 | 678687 | 678687 |
| text16M/s1 | 1147.7 | 1176.0 | 0.98 | 2715367 | 2715367 |
| text16M/s2 | 1147.5 | 1181.2 | 0.97 | 2716786 | 2716786 |
| text16M/s3 | 1147.0 | 1184.6 | 0.97 | 2715620 | 2715620 |
| text16M/s4 | 1157.3 | 1188.3 | 0.97 | 2716580 | 2716580 |
| text16M/s5 | 1151.0 | 1193.2 | 0.96 | 2716210 | 2716210 |

### C per-section floor (ms)

| input | rle1+crc+io | bwt | mtf+rle2 | huff tables | sel+lens emit | symbol emit | total | fallback blocks |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| text1M/s1 | 6.03 | 54.76 | 7.40 | 5.46 | 0.03 | 1.19 | 74.9 | 0 |
| text1M/s2 | 6.08 | 54.82 | 7.44 | 5.46 | 0.03 | 1.18 | 75.0 | 0 |
| text1M/s3 | 6.07 | 54.57 | 7.42 | 5.46 | 0.03 | 1.19 | 74.6 | 0 |
| text1M/s4 | 6.10 | 55.28 | 7.56 | 5.46 | 0.03 | 1.21 | 75.6 | 0 |
| text1M/s5 | 6.06 | 55.17 | 7.23 | 5.45 | 0.03 | 1.21 | 75.2 | 0 |
| text4M/s1 | 22.27 | 220.00 | 29.33 | 21.71 | 0.11 | 4.73 | 299.2 | 0 |
| text4M/s2 | 22.07 | 219.63 | 29.85 | 21.72 | 0.12 | 4.72 | 298.7 | 0 |
| text4M/s3 | 22.07 | 218.75 | 29.97 | 21.69 | 0.11 | 4.74 | 298.7 | 0 |
| text4M/s4 | 22.07 | 219.31 | 29.77 | 21.71 | 0.12 | 4.78 | 298.6 | 0 |
| text4M/s5 | 22.16 | 219.67 | 29.91 | 21.74 | 0.11 | 4.75 | 298.1 | 0 |
| text16M/s1 | 89.64 | 871.82 | 114.98 | 86.91 | 0.47 | 19.08 | 1181.6 | 0 |
| text16M/s2 | 88.34 | 872.20 | 115.51 | 86.97 | 0.48 | 19.08 | 1181.6 | 0 |
| text16M/s3 | 88.29 | 872.65 | 115.89 | 86.99 | 0.46 | 19.09 | 1183.2 | 0 |
| text16M/s4 | 92.12 | 874.57 | 116.58 | 86.90 | 0.46 | 19.09 | 1189.3 | 0 |
| text16M/s5 | 94.95 | 872.29 | 117.15 | 87.96 | 0.47 | 19.15 | 1190.9 | 0 |

BWT (mainSort) is 73% of the C encoder on text. RLE1+CRC, MTF and the table
build are 6-8% each, and the emits are small.

## Native encoder vs the floor

`src/encode.rs` + `src/sais.rs`. The output is **byte-identical to libbzip2's
encoder** on every input here, and on all 30 silesia/squishy members tested.
The BWT is exact, there is no randomisation, and the table scheme is
libbzip2's, so identical bytes follow.

| input | native ms | C ms | native/C | native size | C size | size ratio | bytes == C |
|---|---:|---:|---:|---:|---:|---:|---|
| text1M/s1 | 53.1 | 73.8 | 0.72 | 169979 | 169979 | 1.0000 | yes |
| text1M/s2 | 53.1 | 73.5 | 0.72 | 169582 | 169582 | 1.0000 | yes |
| text1M/s3 | 53.6 | 74.2 | 0.72 | 169943 | 169943 | 1.0000 | yes |
| text1M/s4 | 52.9 | 74.2 | 0.71 | 169867 | 169867 | 1.0000 | yes |
| text1M/s5 | 52.7 | 73.9 | 0.71 | 170155 | 170155 | 1.0000 | yes |
| text4M/s1 | 216.6 | 297.8 | 0.73 | 678680 | 678680 | 1.0000 | yes |
| text4M/s2 | 214.9 | 299.4 | 0.72 | 678935 | 678935 | 1.0000 | yes |
| text4M/s3 | 216.9 | 299.9 | 0.72 | 678640 | 678640 | 1.0000 | yes |
| text4M/s4 | 215.7 | 303.0 | 0.71 | 679416 | 679416 | 1.0000 | yes |
| text4M/s5 | 217.4 | 298.1 | 0.73 | 678687 | 678687 | 1.0000 | yes |
| text16M/s1 | 855.7 | 1194.8 | 0.72 | 2715367 | 2715367 | 1.0000 | yes |
| text16M/s2 | 856.6 | 1201.9 | 0.71 | 2716786 | 2716786 | 1.0000 | yes |
| text16M/s3 | 881.2 | 1198.3 | 0.74 | 2715620 | 2715620 | 1.0000 | yes |
| text16M/s4 | 1051.2 | 1516.0 | 0.69 | 2716580 | 2716580 | 1.0000 | yes |
| text16M/s5 | 875.9 | 1189.7 | 0.74 | 2716210 | 2716210 | 1.0000 | yes |

### Per section, native / C ms (ratio)

| input | rle1+crc | bwt | mtf+rle2 | huff tables | sel+lens emit | symbol emit |
|---|---:|---:|---:|---:|---:|---:|
| text1M/s1 | 2.11 / 5.50 (0.38) | 41.11 / 54.03 (0.76) | 5.41 / 7.54 (0.72) | 3.37 / 5.40 (0.62) | 0.02 / 0.03 (0.61) | 0.92 / 1.20 (0.77) |
| text1M/s2 | 2.06 / 6.04 (0.34) | 41.07 / 53.51 (0.77) | 5.38 / 7.33 (0.73) | 3.36 / 5.42 (0.62) | 0.02 / 0.03 (0.54) | 0.86 / 1.19 (0.72) |
| text1M/s3 | 2.10 / 6.04 (0.35) | 41.88 / 54.07 (0.77) | 5.38 / 7.54 (0.71) | 3.37 / 5.40 (0.62) | 0.02 / 0.03 (0.63) | 0.87 / 1.20 (0.72) |
| text1M/s4 | 2.10 / 5.51 (0.38) | 41.30 / 54.31 (0.76) | 5.39 / 7.59 (0.71) | 3.37 / 5.43 (0.62) | 0.02 / 0.03 (0.58) | 0.87 / 1.22 (0.71) |
| text1M/s5 | 2.11 / 5.34 (0.40) | 41.05 / 54.30 (0.76) | 5.39 / 7.46 (0.72) | 3.36 / 5.40 (0.62) | 0.02 / 0.03 (0.57) | 0.87 / 1.22 (0.71) |
| text4M/s1 | 8.37 / 21.58 (0.39) | 169.83 / 219.97 (0.77) | 21.49 / 29.26 (0.73) | 13.37 / 21.56 (0.62) | 0.07 / 0.11 (0.60) | 3.32 / 4.75 (0.70) |
| text4M/s2 | 8.33 / 24.16 (0.34) | 168.25 / 219.36 (0.77) | 21.46 / 29.70 (0.72) | 13.39 / 21.56 (0.62) | 0.07 / 0.12 (0.56) | 3.32 / 4.76 (0.70) |
| text4M/s3 | 8.37 / 24.15 (0.35) | 171.10 / 220.09 (0.78) | 21.47 / 30.76 (0.70) | 13.37 / 21.55 (0.62) | 0.07 / 0.11 (0.58) | 3.32 / 4.76 (0.70) |
| text4M/s4 | 8.40 / 24.15 (0.35) | 168.84 / 218.84 (0.77) | 21.40 / 29.09 (0.74) | 13.37 / 21.56 (0.62) | 0.07 / 0.12 (0.55) | 3.39 / 4.82 (0.70) |
| text4M/s5 | 8.46 / 24.18 (0.35) | 170.75 / 218.87 (0.78) | 21.48 / 29.63 (0.72) | 13.37 / 21.51 (0.62) | 0.07 / 0.11 (0.58) | 3.34 / 4.77 (0.70) |
| text16M/s1 | 33.50 / 96.68 (0.35) | 675.60 / 876.51 (0.77) | 85.71 / 117.41 (0.73) | 53.46 / 86.15 (0.62) | 0.27 / 0.48 (0.56) | 13.43 / 19.10 (0.70) |
| text16M/s2 | 33.46 / 96.70 (0.35) | 669.14 / 885.35 (0.76) | 85.91 / 122.56 (0.70) | 53.48 / 86.13 (0.62) | 0.26 / 0.48 (0.55) | 13.42 / 19.10 (0.70) |
| text16M/s3 | 33.63 / 99.69 (0.34) | 689.62 / 901.82 (0.76) | 86.11 / 125.15 (0.69) | 53.49 / 92.14 (0.58) | 0.26 / 0.47 (0.57) | 13.32 / 19.23 (0.69) |
| text16M/s4 | 33.56 / 108.72 (0.31) | 752.44 / 1057.61 (0.71) | 105.23 / 145.25 (0.72) | 64.53 / 104.38 (0.62) | 0.26 / 0.46 (0.57) | 16.44 / 25.25 (0.65) |
| text16M/s5 | 33.42 / 96.59 (0.35) | 660.37 / 887.61 (0.74) | 85.79 / 123.93 (0.69) | 53.50 / 86.18 (0.62) | 0.26 / 0.47 (0.56) | 13.42 / 19.14 (0.70) |

Every section is below its C counterpart on every buffer.

## Stage log: what was slower than C, and how it was aligned

Measured on 1/4 MiB seeds 1-2 at each step. Ratios are native/C for that
section.

| step | bwt | mtf | tables | sel+lens | symbols | change |
|---|---:|---:|---:|---:|---:|---|
| first native build | 1.15 | 0.70 | 0.60 | 1.6 | 1.05 | SA-IS on the Lyndon rotation; Vec-push bit writer |
| sais-lite core | 1.02 | | | | | sign-bit types (no type array), cached bucket pointer, length-based LMS naming |
| candidate least-rotation | **0.77** | | | | | scan only starts of runs of the smallest byte; 8-byte compares; period read off the scan (no Duval pass) |
| pre-sized bit writer | | | | 1.15 | **0.70** | 32-bit stores into a reserved buffer; `code<<5\|len` table entries |
| boundaries matched to C | | | | 1.11 | | block header to MTF, mapping to tables (as C) |
| branch-free selector MTF | | | | 1.7 | | **dropped**: a u64-packed list makes each selector depend on the last; the short, predictable loop was faster |
| selector MTF into tables (as C) | | | | **0.58** | | C computes selector MTF before any emit |

Then the corpus check below exposed high-entropy blocks (BWT up to 2.0×,
MTF up to 1.19× on photo.jpg). These were aligned before shipping:

| change | effect |
|---|---|
| MTF: word-at-a-time zero-byte search; in-register shift when the hit is in the first 8 entries, `copy_within` otherwise | photo MTF 1.19 → 0.68; text unchanged (0.72) |
| BWT: radix + rank-doubling sort for low-repeat blocks, SA-IS for the rest | photo BWT 2.0 → 0.84, sao 1.50 → 0.76, x-ray 1.40 → 0.63 |

### BWT design

bzip2 sorts *rotations*. For a Lyndon word, rotation order equals suffix
order with the "shorter prefix first" rule: no proper suffix of a Lyndon word
is also a prefix of it. So `sais.rs` takes one of two exact paths:

* **SA-IS on the least rotation.** The block is rotated to its least
  rotation (the Lyndon conjugate) and suffix-sorted with a sentinel-free
  SA-IS (sais-lite shape). A periodic block `u^m` sorts its root `u`; its BWT
  is BWT(`u`) with each byte repeated `m` times. Linear time; immune to
  repeats (nci 0.27×, xml 0.38× of mainSort).
* **Radix + rank doubling** for blocks without long repeats. A 2-byte radix
  pass scatters `next 5 bytes << 24 | pos` words (one sequential read, then
  in-cache integer sorts per bucket), and tied groups are refined
  Larsson-Sadakane style (sort by the rank of rotation i+h; h = 7, 14,
  28, …). This beats mainSort on high-entropy data, where SA-IS's induce
  passes scatter over a 2.4 MB array.

The choice is made per block by a **repeat rate**: the fraction of sampled
8-byte windows (every 32nd position, 8K-entry table) already seen. The
threshold of 0.08 was fit on the level-6 blocks of the 24
silesia/squishy members under 30 MB plus the 1 MiB text buffer (427 block sorts), timing both sorts on each:

| policy | total BWT ms |
|---|---:|
| always SA-IS | 20910 |
| always radix/doubling | 23137 |
| repeat rate < 0.08 → radix/doubling | **17921** |
| per-block oracle (faster of the two, chosen with hindsight) | 17217 |

A work budget (8 tied-group entries per byte) backs up the predictor. When it
runs out, or a tie reaches a full rotation (a periodic block), the block
goes to SA-IS.

## Real data (level 6, median of 3, pinned)

| input | native ms | C ms | native/C | native size | C size | size ratio | bytes == C |
|---|---:|---:|---:|---:|---:|---:|---|
| xml | 203.5 | 504.5 | 0.40 | 443783 | 443783 | 1.0000 | yes |
| sao | 418.8 | 609.5 | 0.69 | 4952849 | 4952849 | 1.0000 | yes |
| x-ray | 378.4 | 553.1 | 0.68 | 4078641 | 4078641 | 1.0000 | yes |
| ooffice | 334.1 | 437.7 | 0.76 | 2875739 | 2875739 | 1.0000 | yes |
| reymont | 354.0 | 451.3 | 0.78 | 1279319 | 1279319 | 1.0000 | yes |
| nci | 1376.0 | 4675.2 | 0.29 | 1888459 | 1888459 | 1.0000 | yes |
| mr | 361.9 | 489.4 | 0.74 | 2465445 | 2465445 | 1.0000 | yes |
| osdb | 586.6 | 670.9 | 0.87 | 2891128 | 2891128 | 1.0000 | yes |
| photo.jpg | 423.8 | 619.4 | 0.68 | 6388290 | 6388290 | 1.0000 | yes |
| armexe.elf | 71.6 | 80.2 | 0.89 | 567720 | 567720 | 1.0000 | yes |
| engine.wasm | 45.4 | 64.1 | 0.71 | 368097 | 368097 | 1.0000 | yes |
| minjs.min.js | 221.0 | 252.4 | 0.88 | 958932 | 958932 | 1.0000 | yes |
| symbols.dwarf | 51.5 | 57.1 | 0.90 | 367447 | 367447 | 1.0000 | yes |
| ecoli.fastq | 969.2 | 1206.2 | 0.80 | 3608739 | 3608739 | 1.0000 | yes |
| access.log | 951.6 | 2230.4 | 0.43 | 1622207 | 1622207 | 1.0000 | yes |

### Per section, native / C ms (ratio)

| input | rle1+crc | bwt | mtf+rle2 | huff tables | sel+lens emit | symbol emit |
|---|---:|---:|---:|---:|---:|---:|
| xml | 10.31 / 28.01 (0.37) | 165.43 / 435.88 (0.38) | 15.69 / 22.59 (0.69) | 9.38 / 14.41 (0.65) | 0.07 / 0.20 (0.34) | 2.27 / 3.68 (0.62) |
| sao | 13.59 / 46.78 (0.29) | 173.95 / 228.22 (0.76) | 165.53 / 243.03 (0.68) | 47.90 / 70.30 (0.68) | 0.28 / 0.89 (0.32) | 14.60 / 19.41 (0.75) |
| x-ray | 15.96 / 51.14 (0.31) | 159.71 / 253.75 (0.63) | 141.97 / 156.38 (0.91) | 48.34 / 70.48 (0.69) | 0.29 / 0.57 (0.50) | 10.99 / 18.37 (0.60) |
| ooffice | 13.94 / 40.97 (0.34) | 184.47 / 216.21 (0.85) | 88.50 / 106.36 (0.83) | 36.79 / 54.99 (0.67) | 0.23 / 0.81 (0.29) | 11.88 / 18.73 (0.63) |
| reymont | 13.51 / 36.77 (0.37) | 277.04 / 313.48 (0.88) | 35.60 / 52.20 (0.68) | 24.19 / 38.70 (0.63) | 0.15 / 0.50 (0.30) | 6.57 / 10.17 (0.65) |
| nci | 100.98 / 204.78 (0.49) | 1205.44 / 4467.98 (0.27) | 102.84 / 157.46 (0.65) | 50.34 / 72.38 (0.70) | 0.31 / 1.00 (0.31) | 13.05 / 17.79 (0.73) |
| mr | 16.94 / 54.42 (0.31) | 221.83 / 278.90 (0.80) | 79.11 / 90.14 (0.88) | 35.68 / 51.79 (0.69) | 0.22 / 0.58 (0.39) | 8.76 / 13.38 (0.66) |
| osdb | 21.30 / 57.74 (0.37) | 419.20 / 421.64 (0.99) | 94.33 / 113.49 (0.83) | 40.16 / 57.62 (0.70) | 0.27 / 0.63 (0.44) | 10.50 / 16.31 (0.64) |
| photo.jpg | 12.45 / 46.07 (0.27) | 129.52 / 154.12 (0.84) | 220.03 / 322.48 (0.68) | 50.09 / 73.12 (0.68) | 0.29 / 1.38 (0.21) | 11.25 / 19.35 (0.58) |
| armexe.elf | 2.39 / 7.10 (0.34) | 42.50 / 37.79 (1.12) | 17.65 / 21.33 (0.83) | 6.91 / 10.19 (0.68) | 0.04 / 0.16 (0.28) | 2.36 / 3.45 (0.68) |
| engine.wasm | 1.69 / 5.16 (0.33) | 25.54 / 35.31 (0.72) | 10.99 / 12.37 (0.89) | 5.76 / 8.44 (0.68) | 0.04 / 0.13 (0.32) | 1.68 / 2.62 (0.64) |
| minjs.min.js | 7.26 / 20.33 (0.36) | 165.20 / 164.12 (1.01) | 28.29 / 33.23 (0.85) | 15.19 / 23.70 (0.64) | 0.09 / 0.38 (0.25) | 4.73 / 7.30 (0.65) |
| symbols.dwarf | 2.47 / 6.23 (0.40) | 31.04 / 27.06 (1.15) | 11.55 / 14.26 (0.81) | 4.96 / 7.15 (0.69) | 0.03 / 0.10 (0.33) | 1.49 / 2.25 (0.66) |
| ecoli.fastq | 66.68 / 156.43 (0.43) | 716.07 / 726.46 (0.99) | 85.26 / 161.23 (0.53) | 77.77 / 130.92 (0.59) | 0.41 / 1.40 (0.29) | 19.93 / 27.78 (0.72) |
| access.log | 56.07 / 137.32 (0.41) | 790.86 / 1926.71 (0.41) | 58.22 / 94.88 (0.61) | 36.16 / 56.25 (0.64) | 0.27 / 0.70 (0.39) | 8.44 / 13.83 (0.61) |

Every member encodes faster than C (0.29-0.90× whole-file), with identical
bytes.

### Residual (open)

Three BWT sections are still at or above C on real data. All are
mid-repeat binaries or minified code, blocks with repeat rates of 0.08-0.17:

* **symbols.dwarf** 1.15×, **armexe.elf** 1.12×, **minjs.min.js** 1.01×.
  Per block, on symbols.dwarf block 2 (repeat rate 0.116) SA-IS takes
  21.2 ms and radix/doubling 24.2 ms, and C's mainSort is faster than both.
  On armexe.elf block 2 (0.097) radix/doubling would win (18.5 vs 24.4 ms),
  but the predictor sends it to SA-IS.
* Levers not yet tried: a mainSort-style bucket-order induction (sort only
  small buckets, copy the rest from the sorted ones), and prefetching the
  rank gathers in the doubling levels.

These members still encode faster than C overall, because MTF, tables and
emit are 0.6-0.9× of C. The fixed text buffers, the benchmark this rule is
measured on, clear every section.

## Identity gates (`src/tests/encode_gates.rs`)

* Every native stream decodes through **bzippy2's decoder**,
  **libbz2-rs-sys**, the **libbzip2 C decoder** (FFI anchor) and **system
  `bzip2 -dc`** (1.0.8). That covers 32 shapes (RLE1 edges, runs of
  3-1000, periodic blocks, block-boundary sizes, all byte values, text up to
  3 MiB, random, zeros) × levels 1/6/9.
* Size within 2% of libbzip2 at the same level: every shape at or above
  4 KiB, at levels 1/6/9. Measured ratio: 1.0000 everywhere.
* `BZIPPY2_ENCODE_CORPUS=<dir>`: the 30 silesia/squishy members under 70 MB
  at level 6. All four decoders return the input, and the size ratio is
  1.0000 on all 30.
* `sais.rs` unit tests: both sort paths against a naive rotation sort,
  including forced budget-0 aborts, near-periodic and periodic inputs. The
  least rotation and smallest period are checked against brute force.

# HANDOFF: bzippy2 native encode (2026-12-08)

## 1. Done and merged

| PR | branch | state | what |
|---|---|---|---|
| #2 | `termag-jdanger/cmx9rnau427u8r54tpfnoshfx` | merged 2026-12-05 | native decoder (1.37× → 0.83× 7zz decode wall) |
| #3 | `perf/native-encode` | **merged 2026-12-08** (CI green on ubuntu and macOS) | native encoder plus the FFI anchor |

Main is at `1d81a98` (merge of #3). PR #3 shipped:
- `src/encode.rs`: RLE1+CRC, MTF/RLE2, libbzip2's 2-6 table scheme, emit.
- `src/sais.rs`: an exact BWT with two paths, Lyndon-rotation SA-IS and
  2-byte radix + rank doubling, chosen per block by a sampled repeat rate.
- `src/ffi_anchor.rs`, `ffi/anchor.c` and the `vendor/bzip2` submodule:
  libbzip2 C behind `--features ffi-anchor`.
- `examples/bzencode.rs`: per-section bench against C.
- `src/tests/encode_gates.rs`: the identity gates.
- `study/ffi-anchor-encode.md`: floor table, section grids, stage log, BWT
  design, residual.
- STATUS.md census receipt; raw census rows in `study/census-bzip2-2026-12-08/`.

Result: the native output is byte-identical to libbzip2 on every input
measured. It runs at 0.69-0.74× C wall time on text. The census bzip2 encode
lane moved from 0.761× to 0.554× 7zz.

## 2. Uncommitted work / running things

- **No uncommitted work.** This file is the only change, on branch
  `docs/handoff-native-encode` off main.
- **No monitors or background jobs running** (the census monitor expired
  after the census finished; no bench or test processes are alive).
- Left on the box on purpose: the 7zippy worktree
  `~/termag/projects/7zippy-census` (detached at 7zippy b1845fb). Its
  `Cargo.toml` points `bzippy2` at `../bz-agent`; it is the census "after"
  build. Remove it with
  `git -C ~/termag/projects/7zippy worktree remove --force ../7zippy-census`
  once it is no longer needed.
- Scratch data in `/tmp`: `/tmp/bzgate`, symlinks to the 30 corpus members
  under 70 MB, and `/tmp/census-bz-{before,after}`. All of it can be
  regenerated.
- `kernel.perf_event_paranoid` was set back to 4. To profile, run
  `sudo -n sysctl kernel.perf_event_paranoid=1`.

## 3. Standing-rule next steps (verbatim from study/ and STATUS.md)

The standing rule is: FFI anchor first, then go stage by stage with
per-section timing against the anchor. "Any section slower than its FFI
counterpart is aligned before the next stage ships." Byte-identity gates go
through our decoder, the C decoder and system bzip2, with size parity within
2%. Note: neither study/ nor STATUS.md has a "both-axes rule" table. The
grids below are the per-section (section × input) tables and the census rows,
quoted as they stand.

### Section grid: fixed text buffers (all sections < C; the rule holds)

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


### Section grid: real data (level 6, median of 3, pinned)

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


### Open residual (the next work under the rule)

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


### Stage log (how earlier sections were aligned)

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


### Census rows (bzip2 lane, before = wrapper, after = native; from STATUS.md)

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

Census footnotes, in short:
- symbols.dwarf's after-cell was a noise spike. Re-timed directly: 65 ms
  ours vs 100 ms 7zz.
- The wrapper (libbz2-rs-sys 0.2.4, as 7zippy locks it) aborts on
  silesia/nci with internal error 1002, so the before run has no nci row.

## 4. How to pick it up

```sh
cd ~/termag/projects/bz-agent && git checkout main && git pull
git submodule update --init            # vendor/bzip2, needed for ffi-anchor
sudo -n sysctl kernel.perf_event_paranoid=1   # only if profiling with perf
```

Work on the residual (BWT on mid-repeat blocks, repeat rate 0.08-0.17: symbols.dwarf block 2,
armexe.elf block 2, minjs). The candidate levers are listed in the residual
above. Branch off main (`perf/bwt-midrepeat` or similar); never push to main
(a pre-push hook refuses it).

Measure:

```sh
# fixed text buffers, per-section native/C grid (the rule's benchmark)
taskset -c 3 cargo run --release --features ffi-anchor --example bzencode -- --native
# real data (the residual files)
taskset -c 3 ./target/release/examples/bzencode --native --seeds 0 --reps 3 \
  --file /tmp/7zippy-corpora/squishy/symbols.dwarf \
  --file /tmp/7zippy-corpora/squishy/armexe.elf \
  --file /tmp/7zippy-corpora/squishy/minjs.min.js
# wrapper-vs-C floor table
taskset -c 3 ./target/release/examples/bzencode
```

The predictor threshold is `KEYED_MAX_REPEAT` in `src/sais.rs`, at 0.08.
It was fit by timing both sorts on every block; the method is in the study,
under "BWT design". If you change either sort, refit it. Check for other
load on the box (`uptime`) before trusting absolute times. Native and C
runs are interleaved, so compare ratios.

Gates, all of which must pass before a PR:

```sh
cargo fmt --check && cargo clippy --all-targets -- -D warnings \
  && cargo clippy --all-targets --features ffi-anchor -- -D warnings
cargo test --release                              # CI shape (no submodule)
cargo test --release --features ffi-anchor        # + C decoder gate + 2% size gate
# corpus gate: all 4 decoders + size parity on the 30 members under 70 MB
mkdir -p /tmp/bzgate && cd /tmp/bzgate && for f in /tmp/7zippy-corpora/{silesia,squishy}/*; do \
  s=$(stat -c %s "$f"); [ "$s" -gt 0 ] && [ "$s" -lt 73400320 ] && \
  ln -sf "$f" "$(basename $(dirname $f))-$(basename $f)"; done; cd -
BZIPPY2_ENCODE_CORPUS=/tmp/bzgate cargo test --release --features ffi-anchor corpus_files_pass_gates -- --nocapture
```

Expect `bytes == C: yes` in the bench and `(1.0000)` on every corpus line.
If a BWT change ever breaks byte identity with C, the BWT is wrong: an
exact BWT plus libbzip2's tables gives libbzip2's bytes.

Census receipt (after a change ships):

```sh
cd ~/termag/projects/7zippy-census   # or re-create: git -C ../7zippy worktree add --detach ../7zippy-census HEAD
sed -i 's|path = "../bzippy2"|path = "../bz-agent"|' Cargo.toml   # if re-created
cargo build --release
CENSUS_CODECS=bzip2 CENSUS_REPEAT=3 CENSUS_THREADS=1 CENSUS_OUT=/tmp/census-bz-after \
  ZZ=~/termag/projects/7zippy/vendor/bin/7zz bash scripts/census/run.sh
```

Compare `encode_bzip2_us` against `encode_bzip2_7zz` per member, and copy the
jsonl into `study/`. A 30-member run takes about 15 minutes.

Follow-up outside this repo: 7zippy's `Cargo.lock` still pins
libbz2-rs-sys 0.2.4 (the nci abort). 7zippy no longer encodes through it,
but bumping it to 0.2.7 removes the trap.

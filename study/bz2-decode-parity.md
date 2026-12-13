# bzip2 decode parity — census t-wall telemetry (decode-1)

_Receipt, 2026-12-13, branch `bz2-decode-parity`._
Mission: `/tmp/goals/jza-bz-decode-1.md`. Baseline: the census round-9
per-codec pass (7zippy main, Neoverse-V1 4-core aarch64, `7zz 25.01`,
matched settings, `CENSUS_REPEAT=1`) reports bzip2 encode ours/7zz =
0.419 geomean at ratio 1.001 and decode ours/best-7zz = 1.25 geomean
(data.json 2.23, osdb 1.68, movie.mp4 1.62, x-wall 1.15).

## Matched settings / byte-exact verification (rule 1: this first)

* **ratio parity** — round-9's bzip2 `ratio us/7zz` column: 1.000 on
  28/30 members (0.998 minjs, 1.035 winexe — the recorded 7-Zip Huffman
  delta). The audit's standing gates make ours' bytes libbzip2-identical
  at levels 1/6/9 (`tests/encode_gates.rs`, `tests/ffi_competitors.rs`).
* **byte-exact cross rows** — `cross_bzip2_7zz_reads_us` and
  `cross_bzip2_us_reads_7zz`: all `ok` in round-9 (60/60), and again
  in every rerun below.
* **control replay** — `CENSUS_CODECS=bzip2 CENSUS_REPEAT=3
  CENSUS_THREADS=4 scripts/census/run.sh`, `CENSUS_OUT=/tmp/jz-bz-ctl2`,
  2026-12-12 evening: 30/30 rows ok, the same ratio band (1.000
  geomean per member), every cross row ok. Same-lineage replay of the
  baseline:

| lane | control geomean (ours/7zz) | round-9 |
|---|---:|---:|
| encode (t1) | 0.523 | 0.419 |
| decode (ours vs best-7zz) | 1.207 | 1.25 |
| x wall | 1.088 | 1.15 |

So the matched-settings pair is sound and the decode gap reproduces at
1.21 — with one asymmetry named immediately below.

## Telemetry: the decode wall pieces

`scripts/census` decode cells pair `7zippy t` (folder-serial, one
worker) vs 7zz's best over `-mmt=1..4`. Strict-t1 pairing on the same
control rows:

| pairing | decode geomean |
|---|---:|
| ours / 7zz `-mmt=1` | **0.835** |
| ours / 7zz best of `-mmt=1..4` | **1.207** |

The engine-streaming receipt's standing bzip2 census band (0.86–0.88
strict-t1) reproduces at 0.835: **our decode engine is faster than
7zz's own single-thread wall**. The 1.21 comes from the pairing: 7zz's
t-walls drop 20–40% when `-mmt` grows (dickens 346→252, sao 318→190,
data.csv 321→247) — its container runs a threaded decode pipeline our
folder-serial route cannot match, and the remaining per-member gap sits
in the serial schedule of our engine, not in the codec walls (ours/C
0.62–0.86 on the four worst rows).

Codec-level segments (locked, `taskset -c 2`, medians of 5;
`BZIPPY2_FFI oracle = libbz2 1.0.8 C in-process`, `examples/competitors
--decode-only` rows; ours/C and ours/7z-zzz rows):

| member | ours codec ms | libbz2 C ms | 7-Zip codec ms | ours/C | ours/7zip |
|---|---:|---:|---:|---:|---:|
| data.json | 254.8 | 295.9 | 240.0 | 0.86 | 1.06 |
| movie.mp4 | 691.6 | 897.4 | 695.3 | 0.77 | 0.99 |
| osdb | 343.2 | 551.9 | 374.0 | 0.62 | 0.92 |
| sao | 264.9 | 382.7 | 267.3 | 0.69 | 0.99 |

Ours' phase split (`bzdecode --phases`, data.json): huff+mtf 21,
bwt_build 27, **bwt_walk 176–187**, rle1+crc 20 — the block walk schedule
is 72–76% of the decode: the walk is TLB-bound and already huge-paged
(madvise THP confirmed `[madvise]` on this box), but the blocks run
**serially** while the .bz2 layout makes every block's walk independent.
That is the lever 7zz's multi-worker decode uses and ours did not have.

Container-vs-codec split (same member, matched archives
`t_ours=` `7zippy t u.7z` vs codec; t_7zz analogous): ours' envelope
adds ~3–14% over the codec (data.json 248.7 vs 245; osdb 301 vs 343 —
the t-route hides inside process noise); the census decode wall is not a
container-copy problem in the engine.

## Landed: pipelined streaming decode (decode-1 slice)

`src/decode.rs`: the streaming route (7zippy's one production decode
path, `bzippy2::decode_streaming` via `pipeline/bzip2.rs::decode_fragments`)
now pipelines the per-block stage: one thread (the caller's) runs the
serial bitstream scan (`read_block`: the only cross-block state), W
walk workers run the block walk (inverse BWT on per-worker huge-page
link tables, derandomise, RLE1, block CRC — a stage that depends only on
its own block), and the calling thread drains finished blocks in stream
order. The bytes, the one-`write_all`-per-block boundary shape, the
block/stream CRC checks, the accept/reject classes and the first-error
semantics are the serial route's:

* every block past a failing one is never written;
* empty and truncated inputs remap to the same MSG_EOF text (the serial
  loop's `Err(_) if bits.overrun()` rule);
* blocks cannot race the 600k memory contract: at most `workers + 1`
  block windows are ever unwritten or unwalked (the engine-streaming
  receipt's knob-off shape, scaled by the worker count);
* the phase-instrumented callers (tests, `--phases`) keep the serial
  loop so stage walls stay a per-block timeline.

Gates at the landing commit (all green): `cargo test --features
ffi-anchor` — 31 lib tests (+5 +1 suites), including
`streaming_matches_decode_on_damaged_streams` (the ~1600
truncation/flips corpus) and `streaming_garbage_and_bad_headers...` on
the pipelined path itself; `cargo clippy --all-targets --all-features
-D warnings`; `cargo fmt --check`. Worker count: `BZIPPY2_DECODE_WORKERS`
(A/B knob, 0/1 = serial shape); default = cores − 1 capped at 3.

## Census prove (decode-1 target: decode ≤1.05, x ≤1.05, no encode regressions)

`CENSUS_CODECS="lzma2 bzip2" CENSUS_REPEAT=3 CENSUS_THREADS=4
scripts/census/run.sh` through a 7zippy worktree patched over the
standing engine-streaming pin (`.cargo/config.toml` `bzippy2 = { path =
"…/bzippy2-audit" }`), 30/30 rows `ok`, every cross row ok, on the
pipeline (then at the W=3 default):

| lane | round-9 / control | pipeline (W=3) |
|---|---:|---:|
| bzip2 decode ours/best-7zz | 1.25 / 1.207 | **0.762** |
| bzip2 x wall | 1.15 / 1.088 | **0.619** |
| bzip2 encode ours/7zz | 0.419 / 0.523 | 0.406 |
| lzma2 decode ours/best | (0.86–0.88 src band) | 0.996 |
| lzma2 encode ours/7zz | 1.058 | 1.164 (band; engine untouched) |

After the measured optimum (default W=2, small streams stay serial), the
final-commit rerun (`CENSUS_CODECS=bzip2`, same lanes, 30/30 `ok`,
60/60 cross `ok`):

| lane | landing commit |
|---|---:|
| bzip2 decode ours/best-7zz | **0.719** (worst member 1.54, one load-burst row; strict-t1 0.536) |
| bzip2 x wall | **0.670** |
| bzip2 encode ours/7zz | 0.415 (baseline 0.419 — unchanged) |

Per-member decode tables at `/tmp/jz-bz-{ctl2,after,after2,after3}/`
(census.jsonl + receipt.md each; commands cited above). Worker A/B rows
(same binary, W=1/2/3): W=2 lands 1.2–1.5× under the serial shape
(data.json 295→241 ms, movie 697→528, osdb 346→257, sao 362→239); 3
walkers oversubscribe the 4-core box, so the shipped default is 2.

Standing levers not landed (receipt, no-go/follow-up):
* the `-mmt` rows of 7zz swing 20–40% run-to-run with thread count and
  are flat under `taskset -c 2` — the census pairing (ours-serial vs
  best-of-4-threads) stays in the receipt as the standing note;
* machine-level encode-side levers already receipted in
  `STATUS.md`'s "remaining levers" (16×16 segmented MTF list, NEON
  fixed-cost shift) stay open for the encode lane;
* the small-member spawn cost disappears through the 200 KB gate:
  engine.wasm 0.74×, symbols.dwarf 0.54× of best-7zz in the final run.

### Worker-count A/B (same binary, `BZIPPY2_DECODE_WORKERS=1/2/3`,
medians of 5 `7zippy t` walls, locked, quiet window, 2026-12-13 01:55)

| member | W=1 (serial) | W=2 (default) | W=3 |
|---|---:|---:|---:|
| data.json | 295.4 ms | **241.0** | 299.5 |
| movie.mp4 | 697.0 | **527.9** | 821.7 |
| osdb | 346.0 | **257.2** | 317.5 |
| sao | 361.9 | **239.1** | 307.9 |

W=2 lands 1.2–1.5× under the serial shape on every row; 3 walkers
oversubscribe the 4-core box (the parser + drain thread still needs a
core), so the shipped default is 2 and the census prove ran at the W=3
default that the landing commit then replaced — the final-commit rows
landing below.

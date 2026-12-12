# The engine-streaming row on bzippy2 — `decode_streaming` (rec'd, landed)

**Slice:** the round-2 Claude audit's engine-level knob-off row
(`7zippy study/claude-audit2/resources.md`: the umbrella's single-member
BZip2 decode held ~1.0× the member in private heap vs 7zz's few-MB
fixed-window streaming; the CLI sink routes landed on 7zippy main in 7z#104,
but the ENGINE API only offered whole-Vec). This receipt covers the additive
engine API and its umbrella consumption, on one axis only: **bzip2** (no
other engine touched).

## What landed

1. **`bzippy2::decode_streaming(input, &mut writer)`** (additive; the whole-Vec
   `decode` API is untouched): decodes the first BZip2 stream, handing each
   decoded block's RLE1-expanded bytes to the caller's `Write` as ONE
   `write_all` per block. The engine never holds the whole output — its
   memory stays at block-window scale (the block-sized `ll` window, the
   inverse-BWT link table, one reused per-block scratch).
2. **No hot-loop restructuring**: the production decode internals
   (`src/decode.rs` `read_block`, `inverse_bwt`, the 2^12 LUT walk, the
   slicing-by-8 CRC, `unrle1`, bit reader) run unchanged. The only change is
   where each already-decoded block's bytes go: a small `Dest` enum —
   `Whole(Vec)` for the existing route (capacity hint preserved, exactly the
   old code shape) or `Stream { writer, block-scratch }` (per-block flush
   after the same RLE1 + CRC step). Same loop, same accept/reject order, same
   error strings; a write failure surfaces as `Bzippy2Error::Io`.
3. **7zippy consumption** (second PR, references this one): single-coder
   BZip2 folders on the knob-off target routes (`t`/`x`/`e` extract) route
   each engine block's fragment straight into the extraction targets via
   `fan_spans` at its folder-output offset (`7ZIPPY_MEM_PROBE` branch
   `stream-folder`); the member never materialises. Collect routes and every
   other codec keep the whole-Vec path exactly as receipted in
   `study/memory-axis.md`.

## Byte-identity evidence (non-negotiable)

- **Engine suite, green (`src/tests/stream_equiv.rs`, new):** every corpus
  shape × levels 1/6/9 streams exactly `decode`'s bytes; every truncation
  point near the header, a stride through the body, single bit flips, the
  garbage/bad-header list and trailing-bytes cases reject with the same
  error text the whole-Vec route reports; a >10-fragment stream proves the
  per-block flush shape; sink failures surface as `Bzippy2Error::Io` and
  stop the decode; the pinned `tests/fixtures/text_words.bz2` decodes, and
  the whole `decode_equiv.rs` battery still passes unchanged (30 test
  functions + doc-test, `cargo test --release`).
- **Umbrella suite, green:** `cargo test --workspace --release` 283 passed /
  0 failed (was 282; the +1 is the new multiblock streamed-route gate).
  `layer9_stream_targets` already round-trips `bzip2_default.7z` through the
  grouped and block-dir target routes against the collect route — the same
  routes with a byte-identical output. New gate: a ~3 MB member through
  ~31 BZip2 blocks (`bzip2_stream_targets_match_collect_route_on_multiblock`)
  streams byte-identically through both target routes, plus the CRC digest
  fold row.
- **Census cross-checks:** the 7zippy bzip2 census lane re-run below reads
  240/240 rows `ok` on both binaries (all cross rows — each engine reading
  the other's archive — ok both sides).

## Memory A/B — 256 MB member knob-off, per-branch counters named

Protocol: `/proc` 2 ms sampler (`samp.py`, the round-2 audit's instrument)
over the child + the family `7ZIPPY_MEM_PROBE=1` per-branch counters;
`flock /tmp/jz-fleet/bench.lock` held, `taskset -c 0,1`. Member: word-salad
text ~sizes below; archives `7zz a -t7z -m0=bzip2 -mx=3 -mmt=2` (7zz 23.01).
Branch column from the probe; medians of one sampled run (RSS is
load-stable), the run's VmHWM cross-checked against `/usr/bin/time -v` %M.

| row | route (probe branch) | ours peak anon / file / VmHWM MB | 7zz† anon / VmHWM MB | anon ÷ member |
|---|---|---|---|---|
| BEFORE b64 (`t`, knob-off) | whole-folder (1 job) | 66.6 / 14.8 / 81.5 | 3.9-4.2 / 8.4-8.6 | 1.00 |
| BEFORE b256 (`t`, knob-off) | whole-folder | 258.3 / 53.0 / 311.5 | " | 1.008 |
| AFTER b64 (`t`) | **stream-folder** | **3.2** / 14.7 / 17.9 | " | **0.048** |
| AFTER b256 (`t`) | **stream-folder** | **3.2** / 53.0 / 56.1 | " | **0.012** |
| `x` twins | same branches | identical anon peaks (x rows above all hold; full table in the 7zippy PR receipt) | " | — |

The 256 MB knob-off row drops from **258.3 MB private heap (1.008× the
member — the audit's quantified row, reproduced) to 3.2 MB** — sink+window
scale, UNDER 7zz's own 3.9-4.2 MB anon for the same archive. VmHWM 56.1 MB is
3.2 MB anon + the 53.0 MB file-backed archive map (the round-2 metric note
M3: the map pages are clean, shared, reclaimable; the anon/projected columns
are the honest comparison). The AFTER `stream-folder` branch sample includes
every block boundary (`samples=3,486` on b256 `t`) — the streamed route's
peak stays at the decode windows across the whole run.

## Wall A/B (decode lane holds)

Interleaved A/B, med-of-5, same-file pairwise (base binary then branch
binary back to back on the same destination), `taskset -c 0,1`, fleet lock
held, quiet-gated (load ≤ 2.1 through the run). Branch per row named from
the mem-probe rows above (BEFORE = whole-folder, AFTER = stream-folder).

| row | wall base → after (ms, med-of-5 raws) | RSS before → after (MB anon) |
|---|---|---|
| t b64 knob-off | 2064 → 2018 (base raws 2026,2031,2064,2148,2474; after raws 1946,1954,2018,2079,2136) | 66.6 → 3.2 |
| x b64 knob-off | 2273 → 2181 (base 2270,2316,2403; after 2288,2313) | 66.6 → 3.2 |
| t b256 knob-off | 8397 → 8288 (−1.3%); after raws 7943-8447 | 258.3 → 3.2 |
| x b256 knob-off | 8373 → 8282 (−1.1%) | 258.3 → 3.2 |

7zz oracle refs (`7zz t`, ×5, same window): b64 1656 ms raws 1647-1815,
b256 6594 ms (raws 6489-6909) — the single-member scheme band (~1.22×
ours/7zz on the word-salad 64 MB member, matching the round-2 audit's B64
row 0.81-0.82 s vs 0.64-0.70 s) is unchanged in band; the streamed route
owes no wall.

perf stat pairs (med-of-3, own window per cell; fields task-clock ms /
cycles / instructions / page-faults / ctx-sw / migrations; IPC = cycles/instr):

| row | BEFORE | AFTER |
|---|---|---|
| t b64 | 2030-2112 ms tc, IPC med 1.206, **16,890 faults**, ctx 20-23 | 1982/1996 ms tc (r3 strayed 2357), IPC med 1.198 (1.206/1.198/1.406 stray), **628-629 faults**, ctx 19-573 |
| t b256 | 8218-8476 ms tc (10.9 GB instr), IPC 1.195, **66,653 faults** | 7910-8001 ms tc, IPC 1.194-1.200, **1,244 faults** |
| x b256 | 8341-9065 ms tc, 66,652 faults | 8203-8221 ms tc, 1237-1239 faults |

The fault collapse is the round-2 audit's O2 row (67k faults = the 256 MB
output Vec's first-touch) eliminated by the streamed route; task-clock and
IPC stay flat (the engine decode hot loop is untouched; the per-block
pwrite schedule replaces the one big write, and the tally of context
switches stays in 7zz's own magnitude).

## The standing bzip2 census lane (v-census style, strict t1 pairing)

`scripts/census/run.sh` with `CENSUS_THREADS=1 CENSUS_CODECS=bzip2
CENSUS_REPEAT=3 CENSUS_MAX_MB=64` — twice, one quiet window (≤ load 2.1),
oracle 7zz 23.01 arm64 both sides: baseline `census-base` on a 7zippy
`c48b0b1` release binary, `census-after` on this slice (branch `0c117fd3`
whose bzippy2 dep pins this PR's `engine-streaming` branch at `a4a412a`).
decode ours/7zz strict-t1 geomean **0.904 → 0.884** (30 ≤-cap members each
side, all rows `ok`, every cross row ok):

- the standing band (v20c–v25b 0.86–0.88 ours-under; v24 0.863 strict-t1)
  **holds at 0.884**;
- encode rows: 240/240 ok on both sides (encode route untouched);
- cross rows: each engine reads the other's archives byte-exactly, both
  sides.

Receipt notes:

- The census env.json's sibling table can't express a git dependency (it
  reads the path-siblings' trees); the lineage line for the AFTER run is
  "7zippy 0c117fd, bzippy2 pinned at JackDanger/bzippy2 `engine-streaming`
  a4a412a (this PR)" — recorded here because the field's format cannot say
  it.
- The streamed route changes the *timing* of sub-stream-length failures (a
  header lie surfaces after the fragments land instead of after a full
  decode); accept/reject classes and messages are the same, and the CLI's
  pre-existing partial-output-on-failure semantics are unchanged.
- Bound of this slice: single-coder BZip2 folders only (the "the 7zippy
  production route calls a whole-Vec bzippy2 decode" row). Every other
  engine's knob-off row (LZMA chains, AES, Deflate…) remains receipted as
  the memory axis's named remainder.

## Standing-disproof pass (2026-12-12, day-2 overseer steer)

Standing rule: try to kill the landed claim on the pulled mains, then
record each row (claim → attack command → survived/refuted). The attack ran
against the CURRENT state: 7zippy main at `629c536` (this slice merged there
as 7z#108, four successor pulls since), bzippy2 main unchanged at
`64d4178`, engine branch tip `4076984` unchanged (PR #5 still open), fleet
lock held through every measurement.

| # | claim | attack command (what it ran) | verdict |
|---|---|---|---|
| D1 | `decode_streaming` is byte-identical with `decode` on every valid input and matches the error text on every damaged input | `cargo test --release` + `cargo test --doc` at the branch tip: 30 tests + doc-test green, incl. `damaged_streams_agree_with_backend`, the garbage-header and truncation twins (`streaming_garbage_and_bad_headers_match_decode`, `streaming_matches_decode_on_damaged_streams`) | **survived** |
| D2 | the streamed route lands byte-identical through the umbrella's target routes on every fixture | fresh worktree at 7zippy origin/main; `cargo build --release && cargo test --workspace --release` → **287 passed / 0 failed / 2 ignored** (was 283 at merge; the 4 growth rows are the successors' own tests, none regressed); `layer9_stream_targets::bzip2_stream_targets_match_collect_route_on_multiblock` green | **survived** |
| D3 | the standing bzip2 decode lane holds on current main | `CENSUS_THREADS=1 CENSUS_CODECS=bzip2 CENSUS_REPEAT=3 CENSUS_MAX_MB=64` on the current-HEAD binary, two windows: geomean strict-t1 **0.884** (contentious window, one load-spiked member row) and **0.881** at a quiet gate (range 0.759-0.980; 240 rows, 0 non-ok; every cross row ok) vs the standing band 0.86-0.88 | **survived** |
| D4 | the engine branch merges cleanly into current bzippy2 main | `git fetch && git merge-tree --write-tree origin/main origin/engine-streaming` → tree `b5e97b4`, no conflict entries | **survived** |
| D5 | the knob-off route streams on current main with the branch counter | current-HEAD binary, `7ZIPPY_MEM_PROBE=1 samp.py 0,1 -- 7zippy t|x b256.7z` → `[mem] knob-off branch stream-folder` on both rows; peak anon **3.2 MB**, VmHWM 56.3-56.4 MB (t and x) — the receipt's AFTER row reproduces on the pulled main | **survived** |
| D6 | the LANE bzip2-streaming wording matches what actually landed | `git show origin/main:docs/board/sprint-2026-11-30/LANE_AGREEMENT.md` — the Memory-axis row reads ✅ **bzip2 engine streaming LANDED** (7z#108): "the knob-off whole-Vec row is closed for bzip2 (per-block streaming decode, byte-identical)". Substance matches the staged wording's specifics; the landed form drops the telemetry numbers and the receipt pointer (both live here and in the 7zippy PR text) | **survived** (note: condensed form, citation pointer absent; semantics intact) |
| D7 | no successor commit changed the claim's paths | `git log c48b0b1..origin/main -- src/read.rs src/pipeline/bzip2.rs src/tests/layer9_stream_targets.rs Cargo.toml Cargo.lock LANE_AGREEMENT.md STATUS.md` → 8 commits; the bzip2 route region is untouched — `2d43bce` adds the LZMA2-chain + AES-pair routes *after* my eligibility block (my template followed); `9f801c1` changes fd-pool truncate semantics to first-open `set_len(0)` with truncate-false re-opens, which happens before any fragment write so streamed fragments stay disjoint; bzippy2 main itself has 0 new commits' decode surface since `64d4178` | **survived** |
| D8 | the streamed `x` output is bit-identical with 7zz on fresh data | `7zz x` and the current-HEAD `7zippy x` side by side, `diff -r` on both word-salad members (b64 + b256) → `DIFF -r IDENTICAL` on both; `t` returns "Everything is Ok" | **survived** |

Attack summary: **8 rows, 8 survived, 0 refuted.** No follow-up PR required
(no refuted row); D6's condensed-wording note stays informational.

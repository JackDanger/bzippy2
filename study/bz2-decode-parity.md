# bzip2 decode parity — census t-wall telemetry (decode-1)

_Receipt, in progress, branch `bz2-decode-parity`._
Mission: `/tmp/goals/jza-bz-decode-1.md`. Baseline receipt: the census
round-9 per-codec pass (`/tmp/7zippy-census/receipt-codecs-round9.md`,
7zippy main, Neoverse-V1, `7zz 25.01`, `CENSUS_REPEAT=1`).

## How each comparison is made (executed commands)

* **Census t-wall** — `CENSUS_THREADS=4 CENSUS_CODECS=bzip2
  CENSUS_REPEAT=3 scripts/census/run.sh` with `CENSUS_OUT=/tmp/jz-bz-baseline`
  from the audit tree; report via `scripts/census/report.py`. The lane pairs
  `7zippy t <member archive -mbzip2>` (CRC-verified, level 6 own route) vs
  `7zz t -mmt=1..4` with the best 7zz wall recorded, exactly the round-9
  pairing.
* **Codec-level walls** — `examples/bzdecode <member.bz2> 1 [--phases]` in
  the `bzippy2` worktree, `bzip2 -dc` (1.0.8 CLI), `7zz e -tbzip2 -so
  -mmt=1`; medians of 5.
* **Container split** — for each worst member: `7zippy a -mbzip2 u.7z` /
  `7zz a -t7z -m0=bzip2 -md=600k -mmt=1 -mx=5 i.7z` (deterministic
  matched archives), then `7zippy t u.7z` vs `7zz t i.7z`, same `t`
  semantics the census lane uses; the `codec ↔ t` delta on the same
  stream is the container overhead. `7ZIPPY_DEBUG_EXTRACT=1` rows give
  the t-route's per-stage walls where the CLI emits them.
* **Segment profile (ours)** — `bzdecode --phases` per-phase walls
  (huff+mtf / bwt_build / bwt_walk / rle1+crc, the standing decode-stage
  instrument) against the FFI-bound vendored libbz2 oracle (`vendor/bzip2`,
  `ffi/anchor.c`, compiled by `build.rs`) and 7-Zip's own codec.

## Matched settings / byte-exact verification (what the receipt already shows)

* ratio parity: census bzip2 rows `ratio us/7zz` = 1.000 on 28/30 members
  (0.998 minjs, 1.035 winexe — the known 7-Zip Huffman-table delta);
* byte-exact cross rows: `cross_bzip2_7zz_reads_us` / `cross_bzip2_us_reads_7zz`
  both `ok` for all 30 members in round-9;
* ours' own bytes are libbzip2-identical at those levels (`tests/
  encode_gates.rs`, `tests/ffi_competitors.rs` from the confidence audit).

(TBD: control-run rows fill here; segment table for the four worst rows
(data.json, osdb, movie.mp4, sao); the container/codec split; the landed
change; the re-prove census run.)

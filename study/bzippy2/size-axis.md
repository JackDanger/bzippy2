# The bzip2 SIZE axis — where 7zz's smaller streams come from (rec'd, landed as NO-GO)

**Slice:** the disproof pass's finding that 7zz streams 2-4% smaller on some
members (winexe.exe: ours 1,471,297 vs 7zz 1,420,956 in the census cell).
Mission: reproduce the gap rows, attribute them from the C twin's own knobs,
run the candidate settings row (level 8→9, matched `-md=900k`) through the
standing grid, give the size rows their honest verdict. NO warehouse changes
— this is the settings lane. **Verdict: the candidate is a NO-GO (the
standing decode gate breaks at level 9); the 2-4% cell is 7zz's -t7z
CONTAINER-side bzip2 encoder, not a settings row — no bzlib2 knob reaches
it.**

## Method

Fleet lock held; quiet entry (load 1.38-1.66) with per-row pre/post load
quoted (all rows pre ≤ 2.70, no SUSPECT-LOAD flags; the "5-min load < 3,
discard mid-window jumps" gate enforced by re-running flagged rows).
Members: every census corpora member ≤ 64 MB (31 rows) + the full weights
row (269 MB) for scale. Binary: ours = 7zippy main `629c536` (bzip2 lane =
level 6 = 600k blocks; level-9 rows via `bzippy2::encode(input, 9)` through
a scratch caller — the CLI pins level 6 and `-mbzip2` takes no parameter);
7zz 23.01 arm64 `-m0=bzip2 -md=<600k|900k> -mmt=1 -mx=5`. Size rows are
raw `.bz2` stream sizes (container excluded) after a container-vs-raw
normalization (below). Each cell med-of-3; packed bytes were deterministic
(all repeats identical) unless noted.

## One: reproduced gap rows (small grid, 6 members, med-of-3, bytes)

| member | ours@600k | 7zz@600k | ours@900k | 7zz@900k |
|---|---|---|---|---|
| winexe.exe (.7z forms, the census cell shapes) | 1,471,297 | 1,420,956 (−3.4%) | 1,449,900 | 1,398,972 (−3.5%) |
| sao (.7z / raw pair) | 4,952,931 | 4,952,100 (−0.02%) | 4,940,524 | 4,940,749 (ours −0.005%) |
| webster | 8,889,806 | 8,888,449 (−0.02%) | 8,644,714 | 8,646,000 (ours −0.015%) |
| mozilla | 18,066,572 | 18,068,607 (ours −0.01%) | 17,914,392 | 17,913,191 (−0.007%) |
| engine.wasm | 368,193 | 368,140 (−0.01%) | 368,765 (+0.16%) | 368,903 (ours −0.04%) |
| xml | 443,864 | 443,972 (ours −0.02%) | 441,186 | 440,268 (−0.2%) |

The standalone 2-4% cell fades to a ±0.05% tie on 5 of 6 members once the
settings are read side by side; the surviving member-shaped row is
winexe-class input — and its delta survives level changes (−3.4% at 600k,
−3.5% at 900k), so the block size is not the driver.

## Two: what the C twin and 7zz's own raw writer say drives it

The vendored bzlib2 twin (sourceware f5dfc96 — ours is receipted
byte-identical to it) has exactly two encoder knobs, `blockSize100k` and
`workFactor`. Both swept on the gap member (`BZ2_bzBuffToBuffCompress`,
workFactor 1..100 × level {6,9}):

- **workFactor moves no bytes at all**: one unique output per level across
  the entire sweep (1,471,202 bytes at level 6; 1,449,900 at level 9 — the
  latter EQUALS our level-9 stream byte count exactly).
- level (blocks100k) moves bytes ~1.4%/step on both sides symmetrically
  (wide-grid geomeans below: our 6→9 gain 1.48%, 7zz's 1.49%).
- at the census pin (600k), the RAW streams tie: ours 1,471,202 vs 7zz's
  own `-tbzip2` output 1,471,229 — ours SMALLER by 27 bytes (0.002%).

And the container form explains the census cell **without any encoder
setting**: 7zz writes TWO bzip2 encoder paths. Its `-t7z -m0=bzip2`
container pack for winexe.exe is 1,420,861 packed bytes (1 block marker
inside the container; the .7z total 1,420,956) while its OWN `-tbzip2` raw
writer produces 1,471,229 — a 3.5% delta INSIDE 7zz between its container
encoder and its raw encoder, at identical `-md`/`-mx`. Ours ties the raw
class (the libbzip2 class everywhere). The census "ours/7zz encode size"
row therefore compares 7zz's container-side encoder against ours — a
member-shaped packing difference on winexe-class input that no bzlib2 knob
exposes (the twin's sweep has one unique output per level), staying outside
our byte-identity contract (which pins libbzip2, not 7zz's container
encoder).

## Three: the candidate settings row through the standing grid (level 9, matched `-md=900k`)

31 members, med-of-3, quiet window (entry load 1.38; per-row pre/post load
≤ 2.70, zero SUSPECT flags), fleet lock held. Sizes as raw .bz2 pairs;
decode rows = both engines `t` on the SAME 7zz-made 900k-container archive;
C rows = the system bzlib2 oracle (`bzip2 1.0.8`) reading OUR level-9
output byte-for-byte (`bzip2 -dc | cmp`).

| axis | result |
|---|---|
| sizes, 600k pair | 7zz/ours geomean **1.0001** (7zz nominally smaller on 16/31, ours on 15/31 — all within ±0.03% except the container-cell above) |
| sizes, 900k pair | 7zz/ours geomean **1.0000** (13/31 nominally smaller) |
| our level 6→9 size gain | **1.48%** geomean (7zz's own `-md` 600→900: 1.49%) |
| C-oracle decodability | **31/31 OK** — bzlib2 reads every our-level-9 output byte-exact |
| decode walls at 900k | ours/7zz geomean **1.096**, range 0.672..1.358 — **23 of 31 members ours-over** (the standing ours-under band 0.759-0.980 does NOT hold at the candidate; the big-text members (mozilla 1.318, weights 1.358, sqlite 1.340, parquet 1.276) pay most — the 900k BWT walk's window footprint (tt 3.6 MB vs 2.4 MB) crosses the cache tiers where our walk's locality was winning) |
| encode walls at 900k | ours-only rows collected in-sweep (winexe 273 ms, webster 2423 ms, tool.bin 3565 ms — level 9 is proportionally slower for both sides' raw writers; the 7zz arm's in-sweep rows all failed with a harness-side `E_INVALIDARG` on the sweep process's 7zz invocation (31×3 rows, identical command works standalone byte-for-byte) — the honest A/B row is recorded as **BLOCKED: lock-stamped skip** (retry command below) and is NOT load-bearing for the verdict |

**Gate verdict: NO-GO.** The size axis gains nothing anywhere (1.0000-1.0001
at both matched pairs — the block-size ladder is symmetric between the two
engines), and the decode standing gate breaks (ours-over 1.096 geomean at
the candidate). The settings change does not land; bzippy2's level-6 census
pair stays.

## Ledger

| row | state |
|---|---|
| reproduce the gap (small grid) | ✅ landed above |
| C-twin knob determination | ✅ landed above (workFactor no-op; level symmetric) |
| container-vs-raw attribution | ✅ landed above (7zz's -t7z pack vs its own raw writer differ 3.5% on winexe-class input; no settings row) |
| candidate settings row (31 members, matched 900k) | ✅ **NO-GO** — sizes tie (1.0000), decode gate breaks (1.096 geomean, 23/31 ours-over), C-oracle decodes ours fine. NOT byte-identical to today's output at level 9 and NOT a candidate for a landed default |
| the standing bzip2 size cell (2-4% on some members) | ✅ re-understood: 7zz's container-side encoder on winexe-class members; ours ties every raw pair at both settings |
| retry command (blocked encode arm) | `cd /tmp/jz-bz2stream/size-axis && flock /tmp/jz-fleet/bench.lock — see `eb/ez` loop in the session log (7zz -y a -tbzip2 -md=900k … med-of-3)` |

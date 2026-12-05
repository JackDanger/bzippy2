#!/usr/bin/env python3
"""Codec-level decode walls: bzippy2 vs 7zz vs system bzip2.

Usage: python3 -I scripts/codec_walls.py <bzdecode-binary> <dir-of-.bz2> [N]

<bzdecode-binary> is `cargo build --release --example bzdecode` output
(target/release/examples/bzdecode). Each tool decodes each stream once per
process; the median process wall of N runs is reported. 7zz runs with
`-mmt=1` (single-threaded, verified user == real).
"""
import glob, os, statistics, subprocess, sys, time

ours, d = sys.argv[1], sys.argv[2]
n = int(sys.argv[3]) if len(sys.argv) > 3 else 5


def wall(cmd):
    ws = []
    for _ in range(n):
        s = time.perf_counter()
        subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, check=True)
        ws.append((time.perf_counter() - s) * 1e3)
    return statistics.median(ws)


rows = []
for f in sorted(glob.glob(os.path.join(d, "*.bz2"))):
    us = wall([ours, f, "1"])
    z = wall(["7zz", "e", "-tbzip2", "-so", "-mmt=1", f])
    b = wall(["bzip2", "-dc", f])
    rows.append((us, z, b))
    print(f"{os.path.basename(f):32s} ours {us:8.1f}  7zz {z:8.1f}  bzip2 {b:8.1f}  "
          f"ours/7zz {us / z:5.2f}  ours/bzip2 {us / b:5.2f}", flush=True)
g = statistics.geometric_mean
print(f"geomean ours/7zz {g([r[0] / r[1] for r in rows]):.2f}  "
      f"ours/bzip2 {g([r[0] / r[2] for r in rows]):.2f}  7zz/bzip2 {g([r[1] / r[2] for r in rows]):.2f}")

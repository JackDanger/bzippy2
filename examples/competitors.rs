//! Confidence-audit grid: bzippy2's native engine vs the four audited
//! competitors from `external/`, at matched settings (level 6 = 600k-class
//! blocks) on the fixed buffers of `study/ffi-anchor-encode.md`, plus one
//! random and one periodic 1 MiB shape, plus optional `--file` members.
//!
//! Reproduce (inside the `/tmp/jz-fleet/bench.lock` window):
//!   cargo run --release --features ffi-anchor --example competitors -- \
//!     [--reps 5] [--level 6] [--sizes 1,4,16] [--seeds 5] [--file PATH]...
//!     [--skip-bz3]
//!
//! In-process walls for every engine (no process I/O), reps interleaved
//! engine by engine, medians printed as markdown tables. Every rep re-runs
//! the identity gates: our stream bytes equal the bzip2 C bytes; bzip2 C,
//! 7-Zip and libarchive all decode our stream back to the input; we decode
//! 7-Zip's own stream. bzip3 is `.bz3` framing at 586 KiB blocks — its own
//! encode/decode lane (it cannot read `.bz2` streams).
use std::time::Instant;

use bzippy2::ffi_anchor::{competitors, compress, decompress};

/// Seeded word-salad text, the exact generator of `examples/bzencode.rs`.
fn text(n: usize, seed: u64) -> Vec<u8> {
    const WORDS: &[&str] = &[
        "the",
        "of",
        "and",
        "to",
        "a",
        "in",
        "is",
        "it",
        "that",
        "for",
        "block",
        "sort",
        "huffman",
        "move",
        "front",
        "run",
        "wheeler",
        "burrows",
        "table",
        "symbol",
        "stream",
        "decode",
        "encode",
        "selector",
        "length",
        "bit",
        "byte",
        "window",
        "match",
        "literal",
        "compress",
        "archive",
        "member",
        "header",
        "footer",
        "checksum",
        "random",
        "order",
        "suffix",
        "array",
        "rotation",
        "pointer",
        "origin",
        "group",
        "iteration",
        "cost",
    ];
    let mut s = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut out = Vec::with_capacity(n + 32);
    let mut col = 0;
    while out.len() < n {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let r = s >> 33;
        let a = (r & 0xffff) as usize % WORDS.len();
        let b = ((r >> 16) & 0xffff) as usize % WORDS.len();
        let w = WORDS[a.min(b)];
        out.extend_from_slice(w.as_bytes());
        col += w.len() + 1;
        if col > 72 {
            out.push(b'\n');
            col = 0;
        } else if r & 0x1f000000 == 0 {
            out.extend_from_slice(b", ");
        } else {
            out.push(b' ');
        }
        if r.is_multiple_of(97) {
            out.extend_from_slice(format!("{} ", r % 100_000).as_bytes());
        }
    }
    out.truncate(n);
    out
}

/// Uniform random bytes (high-entropy: the photo/movie sector shape).
fn random(n: usize, seed: u64) -> Vec<u8> {
    let mut s = seed | 1;
    (0..n)
        .map(|_| {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (s >> 40) as u8
        })
        .collect()
}

/// Periodic repeats (the nci/xml sentence-grid shape: mainSort's worst case).
fn periodic(n: usize, seed: u64) -> Vec<u8> {
    let base = format!("mv {seed}: sensor reading table of cpu iterations and loads x\n");
    let b = base.as_bytes();
    let mut out = Vec::with_capacity(n);
    let mut off = 0usize;
    while out.len() < n {
        let take = (b.len() - off).min(n - out.len());
        out.extend_from_slice(&b[off..off + take]);
        off = (off + 7) % b.len();
    }
    out
}

fn median(v: &[f64]) -> f64 {
    let mut v = v.to_vec();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn geomean(v: &[f64]) -> f64 {
    v.iter().product::<f64>().powf(1.0 / v.len() as f64)
}

struct Args {
    level: u32,
    reps: usize,
    sizes: Vec<usize>,
    seeds: u64,
    files: Vec<String>,
    skip_bz3: bool,
    dump: Option<String>,
    decode_only: bool,
    skip_shapes: bool,
}

fn parse() -> Args {
    let mut a = Args {
        level: 6,
        reps: 5,
        sizes: vec![1, 4, 16],
        seeds: 5,
        files: vec![],
        skip_bz3: false,
        dump: None,
        decode_only: false,
        skip_shapes: false,
    };
    let mut it = std::env::args().skip(1);
    while let Some(k) = it.next() {
        match k.as_str() {
            "--level" => a.level = it.next().unwrap().parse().unwrap(),
            "--reps" => a.reps = it.next().unwrap().parse().unwrap(),
            "--seeds" => a.seeds = it.next().unwrap().parse().unwrap(),
            "--sizes" => {
                a.sizes = it
                    .next()
                    .unwrap()
                    .split(',')
                    .map(|x| x.parse().unwrap())
                    .collect()
            }
            "--file" => a.files.push(it.next().unwrap()),
            "--skip-bz3" => a.skip_bz3 = true,
            "--dump" => a.dump = Some(it.next().unwrap()),
            "--decode-only" => a.decode_only = true,
            "--skip-shapes" => a.skip_shapes = true,
            _ => panic!("unknown arg {k}"),
        }
    }
    a
}

fn cell(vals: &[f64]) -> String {
    if vals.is_empty() {
        "-".to_owned()
    } else {
        format!("{:.1}", median(vals))
    }
}

fn ratio_row(mo: f64, others: &[(&str, &[f64])]) -> String {
    let mut out = String::new();
    for (_, v) in others {
        if v.is_empty() {
            out.push_str(" | -");
        } else {
            out.push_str(&format!(" | {:.2}", mo / median(v)));
        }
    }
    out
}

fn main() {
    let a = parse();
    let mut inputs: Vec<(String, Vec<u8>)> = vec![];
    for &mb in &a.sizes {
        for seed in 1..=a.seeds {
            inputs.push((format!("text{mb}M/s{seed}"), text(mb << 20, seed)));
        }
    }
    if !a.skip_shapes {
        inputs.push(("rnd1M/s1".to_owned(), random(1 << 20, 1)));
        inputs.push(("period1M/s1".to_owned(), periodic(1 << 20, 1)));
    }
    for f in &a.files {
        let name = std::path::Path::new(f)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        inputs.push((name, std::fs::read(f).unwrap()));
    }

    let reps = a.reps;
    if let Some(path) = &a.dump {
        std::fs::write(path, &inputs[0].1).unwrap();
        println!("dumped {} to {}", inputs[0].1.len(), path);
        return;
    }
    println!("level {}, median of {} interleaved reps\n", a.level, reps);

    let header = |title: &str| {
        println!("{title}");
        println!("| input | ours ms | C ms | 7zip ms | libarchive ms | bzip3 ms | ours/C | ours/7z | ours/la | ours/bz3 |");
        println!("|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|");
    };

    // ---- encode grid -----------------------------------------------------
    header("## encode (level, our stream == bzip2 C bytes)");
    if !a.decode_only {
        let (mut ratios_c, mut ratios_z7, mut ratios_la, mut ratios_bz3) =
            (vec![], vec![], vec![], vec![]);
        for (name, raw) in &inputs {
            let (mut t_ours, mut t_c, mut t_z7, mut t_la, mut t_bz3) =
                (vec![], vec![], vec![], vec![], vec![]);
            for _ in 0..reps {
                let t = Instant::now();
                let ours = bzippy2::encode(raw, a.level).unwrap();
                t_ours.push(t.elapsed().as_secs_f64() * 1e3);
                let t = Instant::now();
                let c = compress(raw, a.level);
                t_c.push(t.elapsed().as_secs_f64() * 1e3);
                assert!(
                    ours == c,
                    "our stream must be byte-identical to bzip2 C at {name}"
                );
                // Identity gates, re-run every rep: our stream decodes back
                // through bzip2 C, 7-Zip (and 7-Zip's own stream through us).
                assert_eq!(decompress(&ours, raw.len()).unwrap(), *raw);
                let t = Instant::now();
                let z7 = competitors::z7_compress(raw, a.level).unwrap();
                assert_eq!(competitors::z7_decompress(&z7, raw.len()).unwrap(), *raw);
                assert_eq!(bzippy2::decode(&z7).unwrap(), *raw);
                t_z7.push(t.elapsed().as_secs_f64() * 1e3);
                let t = Instant::now();
                let la = competitors::libarchive_compress(raw, a.level).unwrap();
                t_la.push(t.elapsed().as_secs_f64() * 1e3);
                assert!(
                    la.len() < raw.len() + raw.len() / 20 + 4096,
                    "libarchive wrote implausible bytes at {name}"
                );
                if !a.skip_bz3 {
                    let t = Instant::now();
                    let z3 = competitors::bz3(raw).unwrap();
                    t_bz3.push(t.elapsed().as_secs_f64() * 1e3);
                    assert_eq!(competitors::bz3_decompress(&z3, raw.len()).unwrap(), *raw);
                }
            }
            let mo = median(&t_ours);
            let mc = median(&t_c);
            println!(
                "| {name} | {mo:.1} | {mc:.1} | {} | {} | {} |{}|",
                cell(&t_z7),
                cell(&t_la),
                cell(&t_bz3),
                ratio_row(
                    mo,
                    &[("C", &t_c), ("7z", &t_z7), ("la", &t_la), ("bz3", &t_bz3)]
                ),
            );
            ratios_c.push(mo / median(&t_c));
            ratios_z7.push(mo / median(&t_z7));
            ratios_la.push(mo / median(&t_la));
            if !t_bz3.is_empty() {
                ratios_bz3.push(mo / median(&t_bz3));
            }
        }
        println!(
            "| **geomean** | | | | | | **{:.3}** | **{:.3}** | **{:.3}** | {} |\n",
            geomean(&ratios_c),
            geomean(&ratios_z7),
            geomean(&ratios_la),
            if ratios_bz3.is_empty() {
                "-".to_owned()
            } else {
                format!("**{:.3}**", geomean(&ratios_bz3))
            }
        );
    }
    // ---- decode grid -----------------------------------------------------
    // Canonical stream for the .bz2 decoders: ours at `-6`, byte-identical to
    // the bzip2 C stream (asserted in the encode loop), so all .bz2 decoders
    // get the matched-settings stream. bzip3 decodes its own .bz3 framing.
    header("## decode (same .bz2 stream for ours/C/7zip/libarchive; bzip3 on .bz3)");
    let (mut dr_c, mut dr_z7, mut dr_la, mut dr_bz3) = (vec![], vec![], vec![], vec![]);
    for (name, raw) in &inputs {
        let stream = bzippy2::encode(raw, a.level).unwrap();
        let z3 = if a.skip_bz3 {
            None
        } else {
            Some(competitors::bz3(raw).unwrap())
        };
        let (mut t_ours, mut t_c, mut t_z7, mut t_la, mut t_bz3) =
            (vec![], vec![], vec![], vec![], vec![]);
        for _ in 0..reps {
            let t = Instant::now();
            assert_eq!(bzippy2::decode(&stream).unwrap(), *raw);
            t_ours.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            assert_eq!(decompress(&stream, raw.len()).unwrap(), *raw);
            t_c.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            assert_eq!(
                competitors::z7_decompress(&stream, raw.len()).unwrap(),
                *raw
            );
            t_z7.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            assert_eq!(
                competitors::libarchive_decompress(&stream, raw.len()).unwrap(),
                *raw
            );
            t_la.push(t.elapsed().as_secs_f64() * 1e3);
            if let Some(z3) = &z3 {
                let t = Instant::now();
                assert_eq!(competitors::bz3_decompress(z3, raw.len()).unwrap(), *raw);
                t_bz3.push(t.elapsed().as_secs_f64() * 1e3);
            }
        }
        let mo = median(&t_ours);
        println!(
            "| {name} | {mo:.1} | {} | {} | {} | {} |{}|",
            cell(&t_c),
            cell(&t_z7),
            cell(&t_la),
            cell(&t_bz3),
            ratio_row(
                mo,
                &[("C", &t_c), ("7z", &t_z7), ("la", &t_la), ("bz3", &t_bz3)]
            ),
        );
        dr_c.push(mo / median(&t_c));
        dr_z7.push(mo / median(&t_z7));
        dr_la.push(mo / median(&t_la));
        if !t_bz3.is_empty() {
            dr_bz3.push(mo / median(&t_bz3));
        }
    }
    println!(
        "| **geomean** | | | | | | **{:.3}** | **{:.3}** | **{:.3}** | {} |",
        geomean(&dr_c),
        geomean(&dr_z7),
        geomean(&dr_la),
        if dr_bz3.is_empty() {
            "-".to_owned()
        } else {
            format!("**{:.3}**", geomean(&dr_bz3))
        }
    );
}

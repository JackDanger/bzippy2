//! Encode bench driver: FFI anchor (vendored libbzip2) vs bzippy2 engines on
//! fixed synthetic text buffers. Prints markdown tables.
//!
//! cargo run --release --features ffi-anchor --example bzencode -- \
//!     [--level 6] [--reps 5] [--sizes 1,4,16] [--seeds 5] [--file PATH]...
use std::time::Instant;

use bzippy2::ffi_anchor;

/// Seeded word-salad text with a Zipf-ish vocabulary (the decode bench's
/// generator, widened so blocks look less like a 16-symbol source).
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
        // Skewed index: min of two uniforms.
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

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[v.len() / 2]
}

fn ms(ns: u64) -> f64 {
    ns as f64 / 1e6
}

struct Args {
    level: u32,
    reps: usize,
    sizes: Vec<usize>,
    seeds: u64,
    files: Vec<String>,
    native: bool,
}

fn parse() -> Args {
    let mut a = Args {
        level: 6,
        reps: 5,
        sizes: vec![1, 4, 16],
        seeds: 5,
        files: vec![],
        native: false,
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
            "--native" => a.native = true,
            _ => panic!("unknown arg {k}"),
        }
    }
    a
}

fn main() {
    let a = parse();
    let mut inputs: Vec<(String, Vec<u8>)> = vec![];
    for &mb in &a.sizes {
        for seed in 1..=a.seeds {
            inputs.push((format!("text{mb}M/s{seed}"), text(mb << 20, seed)));
        }
    }
    for f in &a.files {
        let name = std::path::Path::new(f)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        inputs.push((name, std::fs::read(f).unwrap()));
    }

    println!("level {}, median of {} reps\n", a.level, a.reps);
    if a.native {
        native(&inputs, &a);
        return;
    }
    println!("| input | wrapper ms | C ms | wrapper/C | C size | wrapper size |");
    println!("|---|---:|---:|---:|---:|---:|");
    let mut phase_rows = vec![];
    for (name, raw) in &inputs {
        let mut tw = vec![];
        let mut tc = vec![];
        let mut ph: Vec<ffi_anchor::CPhases> = vec![];
        let (mut zw, mut zc) = (vec![], vec![]);
        for _ in 0..a.reps {
            let t = Instant::now();
            zw = bzippy2::encode_wrapper(raw, a.level).unwrap();
            tw.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            zc = ffi_anchor::compress(raw, a.level);
            tc.push(t.elapsed().as_secs_f64() * 1e3);
            ph.push(ffi_anchor::compress_timed(raw, a.level).1);
        }
        assert_eq!(ffi_anchor::decompress(&zw, raw.len()).unwrap(), *raw);
        let (mw, mc) = (median(tw), median(tc));
        println!(
            "| {name} | {mw:.1} | {mc:.1} | {:.2} | {} | {} |",
            mw / mc,
            zc.len(),
            zw.len()
        );
        let col =
            |f: fn(&ffi_anchor::CPhases) -> u64| median(ph.iter().map(|p| ms(f(p))).collect());
        phase_rows.push(format!(
            "| {name} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.2} | {:.1} | {} |",
            col(|p| p.rle1_crc()),
            col(|p| p.bwt),
            col(|p| p.mtf),
            col(|p| p.tables),
            col(|p| p.sel_lens),
            col(|p| p.symbols),
            col(|p| p.total),
            ph[0].fallback_blocks
        ));
    }
    println!("\nC per-section floor (ms, timed run at verbosity 3):\n");
    println!("| input | rle1+crc+io | bwt | mtf+rle2 | huff tables | sel+lens emit | symbol emit | total | fallback blocks |");
    println!("|---|---:|---:|---:|---:|---:|---:|---:|---:|");
    for r in phase_rows {
        println!("{r}");
    }
}

/// Native vs C: whole-call wall, sizes, and the per-section ratio table.
fn native(inputs: &[(String, Vec<u8>)], a: &Args) {
    let d = |x: std::time::Duration| x.as_secs_f64() * 1e3;
    println!(
        "| input | native ms | C ms | native/C | native size | C size | size ratio | bytes == C |"
    );
    println!("|---|---:|---:|---:|---:|---:|---:|---|");
    let mut rows = vec![];
    for (name, raw) in inputs {
        let (mut tn, mut tc) = (vec![], vec![]);
        let (mut pn, mut pc) = (vec![], vec![]);
        let (mut zn, mut zc) = (vec![], vec![]);
        for _ in 0..a.reps {
            let t = Instant::now();
            zn = bzippy2::encode(raw, a.level).unwrap();
            tn.push(t.elapsed().as_secs_f64() * 1e3);
            let t = Instant::now();
            zc = ffi_anchor::compress(raw, a.level);
            tc.push(t.elapsed().as_secs_f64() * 1e3);
            pn.push(bzippy2::encode_with_phase_times(raw, a.level).1);
            pc.push(ffi_anchor::compress_timed(raw, a.level).1);
        }
        assert_eq!(bzippy2::decode(&zn).unwrap(), *raw);
        assert_eq!(ffi_anchor::decompress(&zn, raw.len()).unwrap(), *raw);
        let (mn, mc) = (median(tn), median(tc));
        println!(
            "| {name} | {mn:.1} | {mc:.1} | {:.2} | {} | {} | {:.4} | {} |",
            mn / mc,
            zn.len(),
            zc.len(),
            zn.len() as f64 / zc.len() as f64,
            if zn == zc { "yes" } else { "no" }
        );
        let n = |f: fn(&bzippy2::EncPhaseTimes) -> std::time::Duration| {
            median(pn.iter().map(|p| d(f(p))).collect())
        };
        let c = |f: fn(&ffi_anchor::CPhases) -> u64| median(pc.iter().map(|p| ms(f(p))).collect());
        let cell = |x: f64, y: f64| format!("{x:.2} / {y:.2} ({:.2})", x / y);
        rows.push(format!(
            "| {name} | {} | {} | {} | {} | {} | {} |",
            cell(n(|p| p.rle1_crc), c(|p| p.rle1_crc())),
            cell(n(|p| p.bwt), c(|p| p.bwt)),
            cell(n(|p| p.mtf), c(|p| p.mtf)),
            cell(n(|p| p.tables), c(|p| p.tables)),
            cell(n(|p| p.sel_lens), c(|p| p.sel_lens)),
            cell(n(|p| p.symbols), c(|p| p.symbols)),
        ));
    }
    println!("\nPer section, native / C ms (ratio):\n");
    println!("| input | rle1+crc | bwt | mtf+rle2 | huff tables | sel+lens emit | symbol emit |");
    println!("|---|---:|---:|---:|---:|---:|---:|");
    for r in rows {
        println!("{r}");
    }
}

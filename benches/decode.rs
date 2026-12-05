//! Decode throughput: native `bzippy2::decode` vs the Phase 1 backend
//! (libbz2-rs-sys via the `bzip2` crate) on synthetic text at 10 KiB, 1 MiB
//! and 8 MiB, encoded at level 6 (600k blocks, the 7zippy census setting).
use std::io::Read;

use criterion::{black_box, criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};

fn text(n: usize) -> Vec<u8> {
    let words: &[&[u8]] = &[
        b"block", b"sort", b"huffman", b"the", b"of", b"move", b"to", b"front", b"run", b"\n",
        b"wheeler", b"burrows", b"table", b"symbol", b"stream", b"decode",
    ];
    let mut s: u64 = 1;
    let mut out = Vec::with_capacity(n + 16);
    while out.len() < n {
        s = s
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        out.extend_from_slice(words[(s >> 59) as usize % words.len()]);
        out.push(if s & 0x300 == 0 { b',' } else { b' ' });
    }
    out.truncate(n);
    out
}

fn bench_decode(c: &mut Criterion) {
    let mut group = c.benchmark_group("decode_text");
    for (label, n) in [("10KiB", 10 << 10), ("1MiB", 1 << 20), ("8MiB", 8 << 20)] {
        let raw = text(n);
        let enc = bzippy2::encode(&raw, 6).unwrap();
        assert_eq!(bzippy2::decode(&enc).unwrap(), raw);
        group.throughput(Throughput::Bytes(n as u64));
        if n >= 8 << 20 {
            group.sample_size(10);
        }
        group.bench_with_input(BenchmarkId::new("native", label), &enc, |b, enc| {
            b.iter(|| bzippy2::decode(black_box(enc)).unwrap())
        });
        group.bench_with_input(BenchmarkId::new("backend", label), &enc, |b, enc| {
            b.iter(|| {
                let mut out = Vec::new();
                bzip2::read::BzDecoder::new(black_box(&enc[..]))
                    .read_to_end(&mut out)
                    .unwrap();
                out
            })
        });
    }
    group.finish();
}

criterion_group!(benches, bench_decode);
criterion_main!(benches);

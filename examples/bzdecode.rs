//! Wall-time harness: `bzdecode <file.bz2> [iters] [--phases]` — decodes with
//! `bzippy2::decode` `iters` times and prints the median wall in ms; with
//! `--phases`, also the per-stage split of the median run.
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let path = args
        .first()
        .expect("usage: bzdecode <file.bz2> [iters] [--phases]");
    let iters: usize = args.get(1).map_or(5, |s| s.parse().expect("iters"));
    let phases = args.iter().any(|a| a == "--phases");
    let input = std::fs::read(path).expect("read input");
    let mut runs = Vec::with_capacity(iters);
    let mut out_len = 0;
    for _ in 0..iters {
        let t = Instant::now();
        let (out, pt) = if phases {
            let (r, pt) = bzippy2::decode_with_phase_times(&input);
            (r.expect("decode"), Some(pt))
        } else {
            (bzippy2::decode(&input).expect("decode"), None)
        };
        runs.push((t.elapsed().as_secs_f64() * 1e3, pt));
        out_len = out.len();
        std::hint::black_box(out);
    }
    runs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    let (wall, pt) = runs[iters / 2];
    print!("{wall:.2} ms median of {iters} ({out_len} bytes out)");
    if let Some(p) = pt {
        let ms = |d: std::time::Duration| d.as_secs_f64() * 1e3;
        print!(
            "  huff+mtf {:.1}  bwt_build {:.1}  bwt_walk {:.1}  rle1+crc {:.1}",
            ms(p.huffman_mtf),
            ms(p.bwt_build),
            ms(p.bwt_walk),
            ms(p.rle1_crc)
        );
    }
    println!();
}

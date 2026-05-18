# bzippy2

> **Part of the [7-zippy](https://github.com/JackDanger/7zippy) family** — pure-Rust compression tooling.
> Full suite: `cargo add sevenzippy`  |  This crate: `cargo add bzippy2`

Pure-Rust BZip2 encoder/decoder and drop-in replacement for `bzip2` and `bunzip2`.
Handles `.bz2` files. The `2` is part of the algorithm name (BZip2 superseded
BZip1) — this is not a version number.

Backed by [libbzip2-rs](https://github.com/trifectatechfoundation/libbzip2-rs),
a permanent pure-Rust port of libbz2 (not a temporary Phase 1 wrapper).

## Install

```bash
cargo install bzippy2
```

## Use as a library

```toml
[dependencies]
bzippy2 = "0.0.1"
```

## Build & Test

```sh
cargo build
cargo test
cargo bench --no-run   # verify bench targets compile
```

See [STATUS.md](./STATUS.md) for the current implementation state.

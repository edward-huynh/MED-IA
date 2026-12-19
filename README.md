# med-ia

Image compression for JPEG, PNG, GIF and WebP, written in Rust.

- Keeps the input format by default. JPEG in, JPEG out. Optionally converts
  (`type`) and scales down to a box (`size`).
- Never returns a file larger than the input, unless you ask for a specific
  format or size.
- One control, `level` (5 to 100), drives every lossy decision through a
  quality target measured with SSIM. See [docs/policy.md](docs/policy.md).
- Keeps animation in GIFs.

**Status: early development (v0.0.1).** Tested on synthetic images only. Not
yet validated on real photographs or signage content, see the calibration log
in `docs/policy.md`. Nothing is published to crates.io, npm or Homebrew yet.

## Use

Command line:

```sh
cargo run --release -p med-ia-cli -- photo.jpg                # replace in place
cargo run --release -p med-ia-cli -- -l 60 -r -o out/ images/ # a directory tree
cargo run --release -p med-ia-cli -- --json --dry-run a.png   # report only
cat a.png | cargo run --release -p med-ia-cli -- - > b.png
# convert and scale: Full HD WebP copies in out/, originals untouched
cargo run --release -p med-ia-cli -- --type webp --size fhd -r -o out/ photos/
# convert in place: writes a.webp next to a.png; add --remove-original to delete a.png
cargo run --release -p med-ia-cli -- -t webp a.png
```

Rust:

```rust
use med_ia::{optimize, Level, Options};

let input = std::fs::read("photo.jpg")?;
let opts = Options {
    level: Level::new(40)?,
    target: "webp".parse()?,   // or Target::Keep (default), Target::Smallest
    max_size: Some("fhd".parse()?),
    ..Options::default()
};
let out = optimize(&input, &opts)?;
// out.bytes, out.format, out.width, out.height, out.changed, out.ssim,
// out.larger_than_input
```

## Layout

| Crate | Purpose |
|---|---|
| `crates/med-ia` | The library |
| `crates/med-ia-cli` | `med-ia` command |
| `crates/med-ia-node` | npm package `med-ia` (napi-rs) |
| `crates/med-ia-bench` | Size, SSIM and timing table; `--reference` also runs pngquant, jpegoptim, gifsicle |
| `crates/med-ia-fixtures` | Synthetic test images |

## Roadmap

1. Calibrate `level` on real images. Not done.
2. npm package (napi-rs). Builds and passes its tests on macOS arm64 only; not published, other platforms not built. See [docs/release.md](docs/release.md).
3. Homebrew tap. Formula written; its build and test commands were checked with `cargo install` from a release-style tarball, but `brew install` itself has not run (this machine's Command Line Tools were too old). See [docs/release.md](docs/release.md).
4. Desktop settings app (gpui). Not started.

## Build

Needs Rust 1.88 or newer, a C toolchain and `cmake` (libjpeg-turbo and libwebp
are built from source). The whole workspace (library, CLI, Node addon crate,
all tests) was built and tested on macOS arm64, and on Linux arm64 with glibc
(`rust:1`, Debian) and with musl (`rust:alpine`), both in Docker. Not tested:
Linux or macOS on x86_64, and the npm package on Linux (only the Rust side
builds there so far). The CI file covers more platforms but has never run.

```sh
cargo test --workspace --release
cargo deny check licenses bans sources
```

## Licence

MIT OR Apache-2.0. Provenance rules are in [docs/provenance.md](docs/provenance.md);
third-party licences are in [THIRD_PARTY.md](THIRD_PARTY.md).

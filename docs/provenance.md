# Provenance

This project is licensed `MIT OR Apache-2.0`. This file records where its
design and code come from, so that the licence can be defended.

## Rules

1. No source code from GPL-licensed projects (Clop, pngquant, jpegoptim,
   gifsicle, libimagequant 4.x) is copied or translated into this repository.
2. No numeric constants or parameter curves are taken from the source of those
   projects. Every constant is derived from our own benchmark and recorded in
   `docs/policy.md` together with the measurement that justifies it.
3. Those tools may be run as black boxes (command line, input and output files)
   to produce reference results for comparison. Their output is a benchmark
   reference, not a source of code.
4. Every dependency must be under a licence compatible with `MIT OR Apache-2.0`
   distribution. Checked with `cargo deny` in CI.

## Design inputs

- Goals and philosophy: keep the input format, prefer lossless, never return a
  larger file, one `level` control for every codec, keep animation. These are
  behaviours, not code.
- Public documentation of the codecs and of the crates we depend on.
- Our own measurements (size and SSIM on the benchmark set).

## History

- 2026-12-19: repository created from scratch. An earlier private prototype
  that followed Clop's source was discarded and its git history deleted. None of
  its code is carried over.

## Limits of this record

This is a documented independent design, not a proof of clean-room isolation.
The author of the code has been exposed to descriptions of Clop's behaviour.
Get legal review before relying on this record for a commercial dispute.

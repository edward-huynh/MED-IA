//! med-ia: image compression library for JPEG, PNG, GIF and WebP.
//!
//! The entry point is [`optimize`]. It keeps the input format, never returns
//! a larger file (unless [`Options::keep_if_larger`] is turned off) and drives
//! every lossy decision from a quality target derived from [`Level`]. See
//! `docs/policy.md` for the full policy.
//!
//! ```no_run
//! use med_ia::{optimize, Level, Options};
//!
//! let input = std::fs::read("photo.jpg")?;
//! let opts = Options { level: Level::new(40)?, ..Options::default() };
//! let out = optimize(&input, &opts)?;
//! println!("{} -> {} bytes", input.len(), out.bytes.len());
//! # Ok::<(), Box<dyn std::error::Error>>(())
//! ```

#![allow(clippy::chunks_exact_to_as_chunks)]

mod decode;
mod error;
mod format;
mod gif;
mod icc;
mod jpeg;
mod level;
mod options;
mod png;
mod policy;
mod raster;
mod resize;
mod search;
mod ssim;
mod webp;

pub use error::Error;
pub use format::Format;
pub use level::Level;
pub use options::{parse_color, Options, Output, Size, Target};
pub use policy::{compare, optimize};

//! Node.js binding. All real work happens in the `med-ia` crate; this file
//! converts types and runs the slow calls on the libuv thread pool so the
//! event loop is never blocked.

use std::panic::{catch_unwind, AssertUnwindSafe};

use napi::bindgen_prelude::{AsyncTask, Buffer, Either};
use napi::{Env, Error, Result, Task};
use napi_derive::napi;

/// Options for `optimize`. Every field is optional.
#[napi(object)]
pub struct OptimizeOptions {
    /// Compression strength, 5 to 100. Default 30.
    pub level: Option<u32>,
    /// Never change a pixel.
    pub lossless_only: Option<bool>,
    /// Drop EXIF, ICC profiles and text chunks. Also accepts that a non-sRGB
    /// colour profile is lost when the image is re-encoded.
    pub strip_metadata: Option<bool>,
    /// Output format: "jpeg" (or "jpg"), "png", "webp", "gif", or "auto" for
    /// the smallest. Case does not matter. Default: keep the input format.
    #[napi(js_name = "type")]
    pub target: Option<String>,
    /// Scale down to fit a box, keeping the aspect ratio and never enlarging:
    /// "hd" (1280x720), "fhd" (1920x1080), "2k" (2560x1440), "4k" (3840x2160),
    /// "WIDTHxHEIGHT", or `{ width, height }`. The box ignores orientation, so
    /// portrait images are not squeezed into a landscape box.
    pub size: Option<Either<String, SizeBox>>,
    /// Colour that transparency is flattened onto when the output is JPEG,
    /// as "#rrggbb". Default "#ffffff".
    pub background: Option<String>,
    /// Refuse images with more pixels than this. 0 turns the check off.
    /// Default 50 million.
    pub max_input_pixels: Option<f64>,
}

/// A bounding box in pixels.
#[napi(object)]
pub struct SizeBox {
    pub width: u32,
    pub height: u32,
}

/// What `optimize` returns.
#[napi(object)]
pub struct OptimizeResult {
    /// The optimised image. Equal to the input when `changed` is false.
    pub data: Buffer,
    /// "jpeg", "png", "gif" or "webp". Always the input format.
    pub format: String,
    /// Width in pixels after EXIF orientation.
    pub width: u32,
    /// Height in pixels after EXIF orientation.
    pub height: u32,
    /// False when the input was returned as is.
    pub changed: bool,
    /// Quality score (SSIM, 0 to 1) against the (resized) input. 1 when lossless.
    pub ssim: f64,
    /// True when a format or size was requested and the result is not smaller
    /// than the input.
    pub larger_than_input: bool,
}

fn to_options(o: Option<OptimizeOptions>) -> Result<med_ia::Options> {
    let mut opts = med_ia::Options::default();
    if let Some(o) = o {
        if let Some(l) = o.level {
            let l = u8::try_from(l)
                .map_err(|_| Error::from_reason(format!("level must be in 5..=100, got {l}")))?;
            opts.level = med_ia::Level::new(l).map_err(|e| Error::from_reason(e.to_string()))?;
        }
        opts.lossless_only = o.lossless_only.unwrap_or(false);
        opts.strip_metadata = o.strip_metadata.unwrap_or(false);
        let bad = |e: med_ia::Error| Error::from_reason(e.to_string());
        if let Some(t) = o.target {
            opts.target = t.parse().map_err(bad)?;
        }
        if let Some(size) = o.size {
            opts.max_size = Some(match size {
                Either::A(text) => text.parse().map_err(bad)?,
                Either::B(b) => med_ia::Size::new(b.width, b.height).map_err(bad)?,
            });
        }
        if let Some(c) = o.background {
            opts.background = med_ia::parse_color(&c).map_err(bad)?;
        }
        if let Some(n) = o.max_input_pixels {
            opts.max_input_pixels = if n <= 0.0 { None } else { Some(n as u64) };
        }
    }
    Ok(opts)
}

fn format_name(f: med_ia::Format) -> &'static str {
    match f {
        med_ia::Format::Jpeg => "jpeg",
        med_ia::Format::Png => "png",
        med_ia::Format::Gif => "gif",
        med_ia::Format::Webp => "webp",
    }
}

/// Run the optimiser, turning a panic (a bug) into an ordinary error so it can
/// never take the whole Node process down.
fn run(input: &[u8], opts: &med_ia::Options) -> Result<med_ia::Output> {
    match catch_unwind(AssertUnwindSafe(|| med_ia::optimize(input, opts))) {
        Ok(r) => r.map_err(|e| Error::from_reason(e.to_string())),
        Err(_) => Err(Error::from_reason(
            "internal error while optimising this image",
        )),
    }
}

fn convert(out: med_ia::Output) -> OptimizeResult {
    OptimizeResult {
        data: Buffer::from(out.bytes),
        format: format_name(out.format).to_string(),
        width: out.width,
        height: out.height,
        changed: out.changed,
        ssim: out.ssim,
        larger_than_input: out.larger_than_input,
    }
}

/// Optimise an image, blocking the calling thread. Prefer `optimize`.
#[napi]
pub fn optimize_sync(input: Buffer, options: Option<OptimizeOptions>) -> Result<OptimizeResult> {
    let opts = to_options(options)?;
    run(&input, &opts).map(convert)
}

pub struct OptimizeTask {
    input: Vec<u8>,
    /// Option errors are kept here so they reject the promise like any other
    /// failure, instead of throwing before a promise exists.
    opts: Result<med_ia::Options>,
}

impl Task for OptimizeTask {
    type Output = med_ia::Output;
    type JsValue = OptimizeResult;

    fn compute(&mut self) -> Result<Self::Output> {
        let opts = match &self.opts {
            Ok(o) => o,
            Err(e) => return Err(Error::from_reason(e.reason.clone())),
        };
        run(&self.input, opts)
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(convert(output))
    }
}

/// Optimise an image on the thread pool. Resolves to an `OptimizeResult`.
#[napi(ts_return_type = "Promise<OptimizeResult>")]
pub fn optimize(input: Buffer, options: Option<OptimizeOptions>) -> AsyncTask<OptimizeTask> {
    AsyncTask::new(OptimizeTask {
        input: input.to_vec(),
        opts: to_options(options),
    })
}

/// Quality score (SSIM, 0 to 1) of `candidate` against `reference`.
#[napi]
pub fn compare_sync(reference: Buffer, candidate: Buffer) -> Result<f64> {
    med_ia::compare(&reference, &candidate).map_err(|e| Error::from_reason(e.to_string()))
}

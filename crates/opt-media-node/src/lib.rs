//! Node.js binding. All real work happens in the `opt-media` crate; this file
//! converts types and runs the slow calls on the libuv thread pool so the
//! event loop is never blocked.

use napi::bindgen_prelude::{AsyncTask, Buffer};
use napi::{Env, Error, Result, Task};
use napi_derive::napi;

/// Options for `optimize`. Every field is optional.
#[napi(object)]
pub struct OptimizeOptions {
    /// Compression strength, 5 to 100. Default 30.
    pub level: Option<u32>,
    /// Never change a pixel.
    pub lossless_only: Option<bool>,
    /// Drop EXIF, ICC profiles and text chunks.
    pub strip_metadata: Option<bool>,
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
    /// Quality score (SSIM, 0 to 1) against the input. 1 when lossless.
    pub ssim: f64,
}

fn to_options(o: Option<OptimizeOptions>) -> Result<opt_media::Options> {
    let mut opts = opt_media::Options::default();
    if let Some(o) = o {
        if let Some(l) = o.level {
            let l = u8::try_from(l)
                .map_err(|_| Error::from_reason(format!("level must be in 5..=100, got {l}")))?;
            opts.level = opt_media::Level::new(l).map_err(|e| Error::from_reason(e.to_string()))?;
        }
        opts.lossless_only = o.lossless_only.unwrap_or(false);
        opts.strip_metadata = o.strip_metadata.unwrap_or(false);
    }
    Ok(opts)
}

fn format_name(f: opt_media::Format) -> &'static str {
    match f {
        opt_media::Format::Jpeg => "jpeg",
        opt_media::Format::Png => "png",
        opt_media::Format::Gif => "gif",
        opt_media::Format::Webp => "webp",
    }
}

fn convert(out: opt_media::Output) -> OptimizeResult {
    OptimizeResult {
        data: Buffer::from(out.bytes),
        format: format_name(out.format).to_string(),
        width: out.width,
        height: out.height,
        changed: out.changed,
        ssim: out.ssim,
    }
}

/// Optimise an image, blocking the calling thread. Prefer `optimize`.
#[napi]
pub fn optimize_sync(input: Buffer, options: Option<OptimizeOptions>) -> Result<OptimizeResult> {
    let opts = to_options(options)?;
    opt_media::optimize(&input, &opts)
        .map(convert)
        .map_err(|e| Error::from_reason(e.to_string()))
}

pub struct OptimizeTask {
    input: Vec<u8>,
    opts: opt_media::Options,
}

impl Task for OptimizeTask {
    type Output = opt_media::Output;
    type JsValue = OptimizeResult;

    fn compute(&mut self) -> Result<Self::Output> {
        opt_media::optimize(&self.input, &self.opts).map_err(|e| Error::from_reason(e.to_string()))
    }

    fn resolve(&mut self, _env: Env, output: Self::Output) -> Result<Self::JsValue> {
        Ok(convert(output))
    }
}

/// Optimise an image on the thread pool. Resolves to an `OptimizeResult`.
#[napi(ts_return_type = "Promise<OptimizeResult>")]
pub fn optimize(
    input: Buffer,
    options: Option<OptimizeOptions>,
) -> Result<AsyncTask<OptimizeTask>> {
    let opts = to_options(options)?;
    Ok(AsyncTask::new(OptimizeTask {
        input: input.to_vec(),
        opts,
    }))
}

/// Quality score (SSIM, 0 to 1) of `candidate` against `reference`.
#[napi]
pub fn compare_sync(reference: Buffer, candidate: Buffer) -> Result<f64> {
    opt_media::compare(&reference, &candidate).map_err(|e| Error::from_reason(e.to_string()))
}

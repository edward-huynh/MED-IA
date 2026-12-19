//! `med-ia`: optimise JPEG, PNG, GIF and WebP files.

use std::io::{Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::{Condvar, Mutex};

use clap::Parser;
use med_ia::{optimize, parse_color, Format, Level, Options, Size, Target};
use rayon::prelude::*;
use serde::Serialize;

#[derive(Parser)]
#[command(
    name = "med-ia",
    version,
    about = "Optimise JPEG, PNG, GIF and WebP files; optionally scale them down or change their format"
)]
struct Cli {
    /// Files or directories. Use `-` to read stdin and write stdout.
    #[arg(required = true)]
    paths: Vec<PathBuf>,

    /// Compression strength, 5 to 100 (default 30).
    #[arg(short, long)]
    level: Option<u8>,

    /// Never change a pixel.
    #[arg(long)]
    lossless_only: bool,

    /// Drop EXIF, ICC profiles and text chunks.
    #[arg(long)]
    strip_metadata: bool,

    /// Output format: jpeg, png, webp, gif, or auto (smallest). Default: keep the input format.
    /// When the format changes, the result is a new file with the new extension next to the
    /// input; the original stays unless --remove-original is given.
    #[arg(short = 't', long = "type", value_name = "FORMAT")]
    target: Option<String>,

    /// Scale down to fit hd (1280x720), fhd (1920x1080), 2k (2560x1440), 4k (3840x2160) or
    /// WIDTHxHEIGHT. Keeps the aspect ratio, never enlarges, ignores orientation.
    #[arg(short = 's', long, value_name = "SIZE")]
    size: Option<String>,

    /// Colour for flattening transparency when the output is JPEG, as #rrggbb (default #ffffff).
    #[arg(long, value_name = "COLOR")]
    background: Option<String>,

    /// Refuse images with more pixels than this; 0 turns the check off (default 50000000).
    #[arg(long, value_name = "PIXELS")]
    max_pixels: Option<u64>,

    /// After writing a converted file in place, delete the original.
    #[arg(long)]
    remove_original: bool,

    /// Replace a destination file that already exists (otherwise that file is reported as an error).
    #[arg(long)]
    overwrite: bool,

    /// Write results into this directory instead of replacing the inputs.
    #[arg(short, long)]
    output: Option<PathBuf>,

    /// Descend into directories.
    #[arg(short, long)]
    recursive: bool,

    /// Report what would happen without writing anything.
    #[arg(long)]
    dry_run: bool,

    /// Print one JSON array instead of text.
    #[arg(long)]
    json: bool,

    /// Pixels allowed in flight at once across all workers (default 200000000, roughly 3.6 GB).
    /// Big images wait for their turn instead of running side by side; 0 turns the limit off.
    #[arg(long, value_name = "PIXELS")]
    max_parallel_pixels: Option<u64>,

    /// Number of files processed at once (default: all cores).
    #[arg(short, long)]
    jobs: Option<usize>,

    /// Settings file (default: ~/.config/med-ia/config.toml).
    #[arg(long)]
    config: Option<PathBuf>,
}

#[derive(Serialize)]
struct Report {
    path: String,
    output: Option<String>,
    format: Option<&'static str>,
    width: Option<u32>,
    height: Option<u32>,
    larger_than_input: bool,
    in_bytes: u64,
    out_bytes: u64,
    changed: bool,
    ssim: Option<f64>,
    error: Option<String>,
}

struct Job {
    input: PathBuf,
    /// Where the result goes. `None` means replace the input.
    dest: Option<PathBuf>,
}

fn collect(cli: &Cli, jobs: &mut Vec<Job>, skipped: &mut usize) -> Result<(), String> {
    for p in &cli.paths {
        if p.is_dir() {
            if !cli.recursive {
                return Err(format!("{} is a directory, use -r", p.display()));
            }
            walk(p, p, cli, jobs, skipped)?;
        } else {
            let dest = cli
                .output
                .as_ref()
                .map(|o| o.join(p.file_name().unwrap_or_default()));
            jobs.push(Job {
                input: p.clone(),
                dest,
            });
        }
    }
    Ok(())
}

fn walk(
    root: &Path,
    dir: &Path,
    cli: &Cli,
    jobs: &mut Vec<Job>,
    skipped: &mut usize,
) -> Result<(), String> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .map_err(|e| format!("{}: {e}", dir.display()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            walk(root, &path, cli, jobs, skipped)?;
        } else if has_image_extension(&path) {
            let dest = cli
                .output
                .as_ref()
                .map(|o| o.join(path.strip_prefix(root).unwrap_or(&path)));
            jobs.push(Job { input: path, dest });
        } else {
            *skipped += 1;
        }
    }
    Ok(())
}

fn has_image_extension(p: &Path) -> bool {
    matches!(
        p.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("jpg" | "jpeg" | "png" | "gif" | "webp")
    )
}

/// Write via a temporary file in the same directory, then rename, so an
/// interrupted run never leaves a half-written image behind.
fn write_atomic(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = dest.with_extension(format!("med-ia-tmp-{}", std::process::id()));
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, dest).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Shares a pixel budget between workers. One image needs about 18 bytes per
/// pixel while it is processed, so without this a folder of large images run on
/// many cores can need tens of gigabytes. A single image bigger than the whole
/// budget is let through on its own.
struct Budget {
    total: Option<u64>,
    used: Mutex<u64>,
    freed: Condvar,
}

struct Held<'a>(&'a Budget, u64);

impl Budget {
    fn new(total: Option<u64>) -> Budget {
        Budget {
            total,
            used: Mutex::new(0),
            freed: Condvar::new(),
        }
    }

    fn acquire(&self, pixels: u64) -> Held<'_> {
        let Some(total) = self.total else {
            return Held(self, 0);
        };
        let want = pixels.min(total);
        let mut used = self.used.lock().expect("budget lock");
        while *used + want > total {
            used = self.freed.wait(used).expect("budget wait");
        }
        *used += want;
        Held(self, want)
    }
}

impl Drop for Held<'_> {
    fn drop(&mut self) {
        if self.1 > 0 {
            *self.0.used.lock().expect("budget lock") -= self.1;
            self.0.freed.notify_all();
        }
    }
}

struct WriteFlags {
    dry_run: bool,
    remove_original: bool,
    overwrite: bool,
}

fn process(job: &Job, opts: &Options, flags: &WriteFlags, budget: &Budget) -> Report {
    let path = job.input.display().to_string();
    let fail = |msg: String, in_bytes: u64| Report {
        path: path.clone(),
        output: None,
        format: None,
        width: None,
        height: None,
        larger_than_input: false,
        in_bytes,
        out_bytes: in_bytes,
        changed: false,
        ssim: None,
        error: Some(msg),
    };
    let input = match std::fs::read(&job.input) {
        Ok(b) => b,
        Err(e) => return fail(e.to_string(), 0),
    };
    let in_bytes = input.len() as u64;
    let pixels = med_ia::dimensions(&input).map_or(0, |(w, h)| u64::from(w) * u64::from(h));
    let _held = budget.acquire(pixels);
    // A panic is a bug, but one bad file must not stop a whole batch.
    let out = match catch_unwind(AssertUnwindSafe(|| optimize(&input, opts))) {
        Ok(Ok(o)) => o,
        Ok(Err(e)) => return fail(e.to_string(), in_bytes),
        Err(_) => return fail("internal error while optimising this file".into(), in_bytes),
    };

    // A new format means a new file name.
    let format_changed = Format::detect(&input) != Some(out.format);
    let with_ext = |p: &Path| {
        if format_changed {
            p.with_extension(out.format.extension())
        } else {
            p.to_path_buf()
        }
    };
    let dest = with_ext(job.dest.as_deref().unwrap_or(&job.input));
    let replaces_input = dest == job.input;

    if !flags.dry_run {
        if replaces_input && !out.changed {
            // Nothing smaller was found: leave the file alone.
        } else if !replaces_input && !flags.overwrite && dest.exists() {
            return fail(
                format!("{} already exists, use --overwrite", dest.display()),
                in_bytes,
            );
        } else if let Err(e) = write_atomic(&dest, &out.bytes) {
            return fail(format!("write failed: {e}"), in_bytes);
        } else if flags.remove_original && job.dest.is_none() && !replaces_input {
            if let Err(e) = std::fs::remove_file(&job.input) {
                return fail(
                    format!(
                        "wrote {} but could not remove the original: {e}",
                        dest.display()
                    ),
                    in_bytes,
                );
            }
        }
    }
    Report {
        path,
        output: Some(dest.display().to_string()),
        format: Some(out.format.extension()),
        width: Some(out.width),
        height: Some(out.height),
        larger_than_input: out.larger_than_input,
        in_bytes,
        out_bytes: out.bytes.len() as u64,
        changed: out.changed,
        ssim: Some(out.ssim),
        error: None,
    }
}

fn human(n: u64) -> String {
    if n >= 1 << 20 {
        format!("{:.2} MB", n as f64 / f64::from(1 << 20))
    } else if n >= 1 << 10 {
        format!("{:.1} KB", n as f64 / 1024.0)
    } else {
        format!("{n} B")
    }
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let cfg = match med_ia_config::Config::load(cli.config.as_deref()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: config: {e}");
            return ExitCode::from(2);
        }
    };
    let level_value = cli.level.or(cfg.level).unwrap_or(Level::DEFAULT.get());
    let level = match Level::new(level_value) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let usage = |msg: String| {
        eprintln!("error: {msg}");
        ExitCode::from(2)
    };
    let target = match cli
        .target
        .clone()
        .or(cfg.target.clone())
        .map(|t| t.parse::<Target>())
    {
        Some(Ok(t)) => t,
        Some(Err(e)) => return usage(e.to_string()),
        None => Target::Keep,
    };
    let max_size = match cli
        .size
        .clone()
        .or(cfg.size.clone())
        .map(|s| s.parse::<Size>())
    {
        Some(Ok(s)) => Some(s),
        Some(Err(e)) => return usage(e.to_string()),
        None => None,
    };
    let background = match cli
        .background
        .clone()
        .or(cfg.background.clone())
        .map(|c| parse_color(&c))
    {
        Some(Ok(c)) => c,
        Some(Err(e)) => return usage(e.to_string()),
        None => Options::default().background,
    };
    let max_input_pixels = match cli.max_pixels {
        Some(0) => None,
        Some(n) => Some(n),
        None => Options::default().max_input_pixels,
    };
    if cli.remove_original && cli.output.is_some() {
        return usage("--remove-original cannot be combined with --output".into());
    }
    let opts = Options {
        level,
        lossless_only: cli.lossless_only || cfg.lossless_only.unwrap_or(false),
        strip_metadata: cli.strip_metadata || cfg.strip_metadata.unwrap_or(false),
        target,
        max_size,
        background,
        max_input_pixels,
        ..Options::default()
    };
    let budget = Budget::new(match cli.max_parallel_pixels {
        Some(0) => None,
        Some(n) => Some(n),
        None => Some(200_000_000),
    });
    let flags = WriteFlags {
        dry_run: cli.dry_run,
        remove_original: cli.remove_original,
        overwrite: cli.overwrite,
    };

    if cli.paths.len() == 1 && cli.paths[0].as_os_str() == "-" {
        let mut input = Vec::new();
        if let Err(e) = std::io::stdin().read_to_end(&mut input) {
            eprintln!("error: stdin: {e}");
            return ExitCode::FAILURE;
        }
        return match optimize(&input, &opts) {
            Ok(out) => {
                if std::io::stdout().write_all(&out.bytes).is_err() {
                    return ExitCode::FAILURE;
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("error: {e}");
                ExitCode::FAILURE
            }
        };
    }

    if let Some(n) = cli.jobs {
        if rayon::ThreadPoolBuilder::new()
            .num_threads(n.max(1))
            .build_global()
            .is_err()
        {
            eprintln!("warning: could not set --jobs");
        }
    }

    let (mut jobs, mut skipped) = (Vec::new(), 0usize);
    if let Err(e) = collect(&cli, &mut jobs, &mut skipped) {
        eprintln!("error: {e}");
        return ExitCode::from(2);
    }
    let reports: Vec<Report> = jobs
        .par_iter()
        .map(|j| process(j, &opts, &flags, &budget))
        .collect();

    let failed = reports.iter().filter(|r| r.error.is_some()).count();
    if cli.json {
        println!(
            "{}",
            serde_json::to_string_pretty(&reports).expect("serialise")
        );
    } else {
        let (mut total_in, mut total_out) = (0u64, 0u64);
        for r in &reports {
            match &r.error {
                Some(e) => eprintln!("{}: error: {e}", r.path),
                None => {
                    total_in += r.in_bytes;
                    total_out += r.out_bytes;
                    let pct = if r.in_bytes > 0 {
                        100.0 * (1.0 - r.out_bytes as f64 / r.in_bytes as f64)
                    } else {
                        0.0
                    };
                    let note = if r.changed { "" } else { " (unchanged)" };
                    let larger = if r.larger_than_input {
                        " (larger than the input)"
                    } else {
                        ""
                    };
                    let dest = match &r.output {
                        Some(o) if *o != r.path => format!(" => {o}"),
                        _ => String::new(),
                    };
                    println!(
                        "{}{dest}: {} -> {} ({:+.1}%){note}{larger}",
                        r.path,
                        human(r.in_bytes),
                        human(r.out_bytes),
                        -pct
                    );
                }
            }
        }
        if reports.len() > 1 {
            println!(
                "total: {} -> {}, {} file(s), {} failed, {} skipped",
                human(total_in),
                human(total_out),
                reports.len(),
                failed,
                skipped
            );
        }
    }
    if failed > 0 {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}

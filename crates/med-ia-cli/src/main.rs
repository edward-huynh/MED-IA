//! `med-ia`: optimise JPEG, PNG, GIF and WebP files.

mod config;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::Parser;
use med_ia::{optimize, Level, Options};
use rayon::prelude::*;
use serde::Serialize;

#[derive(Parser)]
#[command(
    name = "med-ia",
    version,
    about = "Optimise JPEG, PNG, GIF and WebP files without changing their format"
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
    format: Option<&'static str>,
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

fn process(job: &Job, opts: &Options, dry_run: bool) -> Report {
    let path = job.input.display().to_string();
    let fail = |msg: String, in_bytes: u64| Report {
        path: path.clone(),
        format: None,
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
    let out = match optimize(&input, opts) {
        Ok(o) => o,
        Err(e) => return fail(e.to_string(), in_bytes),
    };
    if !dry_run {
        let write = match (&job.dest, out.changed) {
            (None, false) => Ok(()), // in place and nothing smaller: leave the file alone
            (None, true) => write_atomic(&job.input, &out.bytes),
            (Some(d), _) => write_atomic(d, &out.bytes),
        };
        if let Err(e) = write {
            return fail(format!("write failed: {e}"), in_bytes);
        }
    }
    Report {
        path,
        format: Some(out.format.extension()),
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
    let cfg = match config::load(cli.config.as_ref()) {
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
    let opts = Options {
        level,
        lossless_only: cli.lossless_only || cfg.lossless_only.unwrap_or(false),
        strip_metadata: cli.strip_metadata || cfg.strip_metadata.unwrap_or(false),
        ..Options::default()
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
        .map(|j| process(j, &opts, cli.dry_run))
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
                    println!(
                        "{}: {} -> {} (-{:.1}%){note}",
                        r.path,
                        human(r.in_bytes),
                        human(r.out_bytes),
                        pct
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

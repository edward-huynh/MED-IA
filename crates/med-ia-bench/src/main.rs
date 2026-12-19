//! Benchmark: med-ia at several levels, optionally next to the stock
//! pngquant / jpegoptim / gifsicle binaries run as black boxes.
//!
//! usage: med-ia-bench [--big] [--dir PATH] [--reference] [--detail] [--levels 5,30,60,100]
//!                     [--against LABEL=DIR ...]
//!
//! `--against` scores files another tool produced: DIR holds one output per
//! input, with the same file name. Output goes in the --detail table format.

use std::io::Write;
use std::process::{Command, Stdio};
use std::time::Instant;

use med_ia::{compare, compare_detailed, optimize, Format, Level, Options};

struct Input {
    name: String,
    bytes: Vec<u8>,
}

fn run_tool(cmd: &str, args: &[&str], input: &[u8]) -> Option<Vec<u8>> {
    let mut child = Command::new(cmd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take()?;
    let data = input.to_vec();
    let writer = std::thread::spawn(move || {
        let _ = stdin.write_all(&data);
    });
    let out = child.wait_with_output().ok()?;
    writer.join().ok()?;
    out.status.success().then_some(out.stdout)
}

fn reference_output(format: Format, input: &[u8]) -> Option<(&'static str, Vec<u8>)> {
    match format {
        Format::Png => run_tool("pngquant", &["--quality=65-90", "--speed", "3", "-"], input)
            .map(|o| ("pngquant 65-90", o)),
        Format::Jpeg => run_tool(
            "jpegoptim",
            &["--max=85", "--strip-none", "--stdin", "--stdout"],
            input,
        )
        .map(|o| ("jpegoptim max85", o)),
        Format::Gif => run_tool("gifsicle", &["-O3"], input).map(|o| ("gifsicle -O3", o)),
        Format::Webp => None,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut big = false;
    let mut reference = false;
    let mut detail = false;
    let mut against: Vec<(String, String)> = Vec::new();
    let mut dir: Option<String> = None;
    let mut levels = vec![5u8, 30, 60, 100];
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--big" => big = true,
            "--reference" => reference = true,
            "--detail" => detail = true,
            "--against" => {
                i += 1;
                let (label, path) = args[i].split_once('=').expect("--against LABEL=DIR");
                against.push((label.to_string(), path.to_string()));
                detail = true;
            }
            "--dir" => {
                i += 1;
                dir = args.get(i).cloned();
            }
            "--levels" => {
                i += 1;
                levels = args[i]
                    .split(',')
                    .map(|s| s.parse().expect("level"))
                    .collect();
            }
            other => panic!("unknown argument {other}"),
        }
        i += 1;
    }

    let inputs: Vec<Input> = match dir {
        Some(d) => {
            let mut v: Vec<Input> = std::fs::read_dir(&d)
                .expect("read dir")
                .filter_map(|e| e.ok())
                .filter_map(|e| {
                    let bytes = std::fs::read(e.path()).ok()?;
                    Format::detect(&bytes)?;
                    Some(Input {
                        name: e.file_name().to_string_lossy().into_owned(),
                        bytes,
                    })
                })
                .collect();
            v.sort_by(|a, b| a.name.cmp(&b.name));
            v
        }
        None => med_ia_fixtures::all(big)
            .into_iter()
            .map(|f| Input {
                name: f.name.to_string(),
                bytes: f.bytes,
            })
            .collect(),
    };

    if detail {
        println!("| file | level | saved | mean ssim | block p5 | worst block | chroma err p95 | chroma err max |");
        println!("|---|---:|---:|---:|---:|---:|---:|---:|");
    } else {
        println!("| file | in bytes | tool | out bytes | saved | ssim | ms |");
        println!("|---|---:|---|---:|---:|---:|---:|");
    }
    for inp in &inputs {
        let format = Format::detect(&inp.bytes).expect("format");
        for &lv in &levels {
            let opts = Options {
                level: Level::new(lv).expect("level"),
                ..Options::default()
            };
            let t = Instant::now();
            let res = optimize(&inp.bytes, &opts);
            let ms = t.elapsed().as_millis();
            match res {
                Ok(o) if detail => {
                    let saved = 100.0 * (1.0 - o.bytes.len() as f64 / inp.bytes.len() as f64);
                    match compare_detailed(&inp.bytes, &o.bytes) {
                        Ok(q) => println!(
                            "| {} | {lv} | {:.1}% | {:.4} | {:.4} | {:.4} at {},{} | {:.2} | {:.2} |",
                            inp.name,
                            saved,
                            q.mean,
                            q.block_p5,
                            q.block_min,
                            q.worst_at.0,
                            q.worst_at.1,
                            q.chroma_p95,
                            q.chroma_max
                        ),
                        Err(e) => println!("| {} | {lv} | error: {e} | | | |", inp.name),
                    }
                }
                Ok(o) => {
                    let saved = 100.0 * (1.0 - o.bytes.len() as f64 / inp.bytes.len() as f64);
                    let q = compare(&inp.bytes, &o.bytes).unwrap_or(f64::NAN);
                    println!(
                        "| {} | {} | med-ia L{lv} | {} | {:.1}% | {:.4} | {} |",
                        inp.name,
                        inp.bytes.len(),
                        o.bytes.len(),
                        saved,
                        q,
                        ms
                    );
                }
                Err(e) => println!(
                    "| {} | {} | med-ia L{lv} | error: {e} | | | {ms} |",
                    inp.name,
                    inp.bytes.len()
                ),
            }
        }
        for (label, dir) in &against {
            let path = std::path::Path::new(dir).join(&inp.name);
            match std::fs::read(&path) {
                Ok(out) => {
                    let saved = 100.0 * (1.0 - out.len() as f64 / inp.bytes.len() as f64);
                    match compare_detailed(&inp.bytes, &out) {
                        Ok(q) => println!(
                            "| {} | {label} | {:.1}% | {:.4} | {:.4} | {:.4} at {},{} | {:.2} | {:.2} |",
                            inp.name, saved, q.mean, q.block_p5, q.block_min, q.worst_at.0, q.worst_at.1, q.chroma_p95, q.chroma_max
                        ),
                        Err(e) => println!("| {} | {label} | error: {e} | | | | | |", inp.name),
                    }
                }
                Err(_) => println!("| {} | {label} | missing | | | | | |", inp.name),
            }
        }
        if reference && !detail {
            let t = Instant::now();
            if let Some((label, out)) = reference_output(format, &inp.bytes) {
                let ms = t.elapsed().as_millis();
                let saved = 100.0 * (1.0 - out.len() as f64 / inp.bytes.len() as f64);
                let q = compare(&inp.bytes, &out).unwrap_or(f64::NAN);
                println!(
                    "| {} | {} | {label} | {} | {:.1}% | {:.4} | {} |",
                    inp.name,
                    inp.bytes.len(),
                    out.len(),
                    saved,
                    q,
                    ms
                );
            }
        }
    }
}

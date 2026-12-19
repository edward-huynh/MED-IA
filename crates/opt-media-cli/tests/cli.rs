use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use opt_media_fixtures as fx;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_opt-media"))
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("opt-media-cli-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn in_place_replaces_file_with_smaller_one() {
    let d = tmp("inplace");
    let orig = fx::encode_jpeg(&fx::photo_like(512, 384, 4), 92);
    let f = d.join("a.jpg");
    std::fs::write(&f, &orig).unwrap();
    let st = bin().arg(&f).status().unwrap();
    assert!(st.success());
    let after = std::fs::read(&f).unwrap();
    assert!(after.len() < orig.len());
    // no temporary files left behind
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
}

#[test]
fn output_dir_leaves_inputs_alone_and_mirrors_tree() {
    let d = tmp("outdir");
    let orig = fx::encode_jpeg(&fx::photo_like(256, 256, 4), 92);
    std::fs::create_dir_all(d.join("in/sub")).unwrap();
    std::fs::write(d.join("in/sub/a.jpg"), &orig).unwrap();
    std::fs::write(d.join("in/readme.txt"), b"skip me").unwrap();
    let st = bin()
        .args(["-r", "-o"])
        .arg(d.join("out"))
        .arg(d.join("in"))
        .status()
        .unwrap();
    assert!(st.success());
    assert_eq!(std::fs::read(d.join("in/sub/a.jpg")).unwrap(), orig);
    assert!(d.join("out/sub/a.jpg").exists());
    assert!(!d.join("out/readme.txt").exists());
}

#[test]
fn directory_without_recursive_is_a_usage_error() {
    let d = tmp("norec");
    let st = bin().arg(&d).output().unwrap();
    assert_eq!(st.status.code(), Some(2));
}

#[test]
fn json_report_and_dry_run() {
    let d = tmp("json");
    let orig = fx::encode_jpeg(&fx::photo_like(256, 256, 4), 92);
    let f = d.join("a.jpg");
    std::fs::write(&f, &orig).unwrap();
    let out = bin()
        .args(["--json", "--dry-run"])
        .arg(&f)
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v[0]["format"], "jpg");
    assert_eq!(v[0]["changed"], true);
    assert_eq!(std::fs::read(&f).unwrap(), orig, "dry run must not write");
}

#[test]
fn stdin_to_stdout() {
    let orig = fx::encode_jpeg(&fx::photo_like(256, 256, 4), 92);
    let mut child = bin()
        .arg("-")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&orig).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert!(out.stdout.len() < orig.len());
    assert!(out.stdout.starts_with(&[0xFF, 0xD8]));
}

#[test]
fn bad_file_fails_the_run_but_good_files_are_still_processed() {
    let d = tmp("bad");
    let orig = fx::encode_jpeg(&fx::photo_like(256, 256, 4), 92);
    std::fs::write(d.join("good.jpg"), &orig).unwrap();
    std::fs::write(d.join("bad.jpg"), b"definitely not a jpeg").unwrap();
    let out = bin()
        .arg(d.join("bad.jpg"))
        .arg(d.join("good.jpg"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert!(std::fs::read(d.join("good.jpg")).unwrap().len() < orig.len());
    assert_eq!(
        std::fs::read(d.join("bad.jpg")).unwrap(),
        b"definitely not a jpeg"
    );
}

#[test]
fn invalid_level_and_config_precedence() {
    let d = tmp("cfg");
    let f = d.join("a.jpg");
    let orig = fx::encode_jpeg(&fx::photo_like(256, 256, 4), 92);
    std::fs::write(&f, &orig).unwrap();
    assert_eq!(
        bin().args(["-l", "3"]).arg(&f).status().unwrap().code(),
        Some(2)
    );

    let cfg = d.join("c.toml");
    std::fs::write(&cfg, "level = 100\n").unwrap();
    let from_cfg = bin()
        .args(["-o"])
        .arg(d.join("o1"))
        .arg("--config")
        .arg(&cfg)
        .arg(&f)
        .status()
        .unwrap();
    let from_flag = bin()
        .args(["-l", "5", "-o"])
        .arg(d.join("o2"))
        .arg("--config")
        .arg(&cfg)
        .arg(&f)
        .status()
        .unwrap();
    assert!(from_cfg.success() && from_flag.success());
    let (a, b) = (
        std::fs::read(d.join("o1/a.jpg")).unwrap(),
        std::fs::read(d.join("o2/a.jpg")).unwrap(),
    );
    assert!(
        a.len() < b.len(),
        "level 100 from config should beat level 5 from flag"
    );

    std::fs::write(&cfg, "bogus = 1\n").unwrap();
    assert_eq!(
        bin()
            .arg("--config")
            .arg(&cfg)
            .arg(&f)
            .status()
            .unwrap()
            .code(),
        Some(2)
    );
}

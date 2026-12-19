use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use med_ia_fixtures as fx;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_med-ia"))
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("med-ia-cli-{}-{name}", std::process::id()));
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

fn dims(path: &std::path::Path) -> (u32, u32) {
    image::image_dimensions(path).unwrap()
}

#[test]
fn type_conversion_writes_a_new_file_and_keeps_the_original() {
    let d = tmp("convert");
    let png = fx::encode_png(&fx::ui_graphic(640, 360).into());
    std::fs::write(d.join("a.png"), &png).unwrap();
    let st = bin()
        .args(["--type", "webp"])
        .arg(d.join("a.png"))
        .status()
        .unwrap();
    assert!(st.success());
    assert_eq!(
        std::fs::read(d.join("a.png")).unwrap(),
        png,
        "original must stay"
    );
    let webp = std::fs::read(d.join("a.webp")).unwrap();
    assert_eq!(&webp[8..12], b"WEBP");
}

#[test]
fn remove_original_deletes_it_only_after_a_conversion() {
    let d = tmp("remove");
    let png = fx::encode_png(&fx::ui_graphic(640, 360).into());
    std::fs::write(d.join("a.png"), &png).unwrap();
    std::fs::write(d.join("b.png"), &png).unwrap();
    let st = bin()
        .args(["-t", "webp", "--remove-original"])
        .arg(d.join("a.png"))
        .status()
        .unwrap();
    assert!(st.success());
    assert!(!d.join("a.png").exists() && d.join("a.webp").exists());
    // Same format: --remove-original must not delete the file it just rewrote.
    let st = bin()
        .arg("--remove-original")
        .arg(d.join("b.png"))
        .status()
        .unwrap();
    assert!(st.success());
    assert!(d.join("b.png").exists());
}

#[test]
fn existing_destination_is_not_overwritten_without_the_flag() {
    let d = tmp("collide");
    let png = fx::encode_png(&fx::ui_graphic(320, 180).into());
    std::fs::write(d.join("a.png"), &png).unwrap();
    std::fs::write(d.join("a.webp"), b"precious").unwrap();
    let out = bin()
        .args(["-t", "webp"])
        .arg(d.join("a.png"))
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(std::fs::read(d.join("a.webp")).unwrap(), b"precious");
    let st = bin()
        .args(["-t", "webp", "--overwrite"])
        .arg(d.join("a.png"))
        .status()
        .unwrap();
    assert!(st.success());
    assert_ne!(std::fs::read(d.join("a.webp")).unwrap(), b"precious");
}

#[test]
fn size_scales_and_output_dir_gets_the_new_extension() {
    let d = tmp("size");
    let jpeg = fx::encode_jpeg(&fx::photo_like(2400, 1350, 5), 85);
    std::fs::create_dir_all(d.join("in")).unwrap();
    std::fs::write(d.join("in/p.jpg"), &jpeg).unwrap();
    let st = bin()
        .args(["-r", "-s", "fhd", "-t", "png", "-o"])
        .arg(d.join("out"))
        .arg(d.join("in"))
        .status()
        .unwrap();
    assert!(st.success());
    assert_eq!(dims(&d.join("out/p.png")), (1920, 1080));
    assert!(!d.join("out/p.jpg").exists());
}

#[test]
fn json_reports_output_format_size_and_larger_flag() {
    let d = tmp("jsonconv");
    let jpeg = fx::encode_jpeg(&fx::photo_like(256, 192, 9), 60);
    std::fs::write(d.join("a.jpg"), &jpeg).unwrap();
    let out = bin()
        .args(["--json", "--dry-run", "-t", "png"])
        .arg(d.join("a.jpg"))
        .output()
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v[0]["format"], "png");
    assert_eq!(v[0]["width"], 256);
    assert_eq!(v[0]["larger_than_input"], true);
    assert!(v[0]["output"].as_str().unwrap().ends_with("a.png"));
    assert!(!d.join("a.png").exists(), "dry run must not write");
}

#[test]
fn bad_type_size_colour_and_flag_combination_are_usage_errors() {
    let d = tmp("usage");
    let f = d.join("a.jpg");
    std::fs::write(&f, fx::encode_jpeg(&fx::photo_like(64, 64, 1), 80)).unwrap();
    for args in [
        vec!["-t", "bmp"],
        vec!["-s", "huge"],
        vec!["-s", "0x10"],
        vec!["--background", "red"],
        vec!["--remove-original", "-o", "/tmp/x"],
    ] {
        let st = bin().args(&args).arg(&f).status().unwrap();
        assert_eq!(st.code(), Some(2), "{args:?}");
    }
}

#[test]
fn type_and_size_can_come_from_the_config_file() {
    let d = tmp("cfgconv");
    let f = d.join("p.jpg");
    std::fs::write(&f, fx::encode_jpeg(&fx::photo_like(1600, 900, 5), 85)).unwrap();
    let cfg = d.join("c.toml");
    std::fs::write(&cfg, "type = \"webp\"\nsize = \"hd\"\n").unwrap();
    let st = bin().arg("--config").arg(&cfg).arg(&f).status().unwrap();
    assert!(st.success());
    assert_eq!(dims(&d.join("p.webp")), (1280, 720));
}

#[test]
fn stdin_conversion_goes_to_stdout() {
    let png = fx::encode_png(&fx::ui_graphic(320, 180).into());
    let mut child = bin()
        .args(["-", "-t", "webp"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&png).unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(out.status.success());
    assert_eq!(&out.stdout[8..12], b"WEBP");
}

#[test]
fn a_tiny_pixel_budget_serialises_work_without_deadlock() {
    let d = tmp("budget");
    for i in 0..6 {
        std::fs::write(
            d.join(format!("{i}.jpg")),
            fx::encode_jpeg(&fx::photo_like(300, 200, i), 90),
        )
        .unwrap();
    }
    // Each image (60 000 pixels) is bigger than the whole budget, so they run one at a time.
    let out = bin()
        .args(["--max-parallel-pixels", "1000", "--json", "--dry-run"])
        .arg(&d)
        .args(["-r"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v.as_array().unwrap().len(), 6);
    assert!(v.as_array().unwrap().iter().all(|r| r["error"].is_null()));
}

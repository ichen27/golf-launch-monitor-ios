//! Exercise the macOS encoder on generated 1080p RGB frames only.
#![cfg(target_os = "macos")]
use lead::venue::flight_study::{digest, movie::audit_movie};
use serde_json::Value;
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
fn finish(mut child: Child) -> Result<ExitStatus> {
    drop(child.stdin.take());
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if start.elapsed() > Duration::from_secs(40) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("encoder timed out".into());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}
fn binary(dir: &Path) -> Result<PathBuf> {
    if let Some(file) = std::env::var_os("DIMPLE_PHONE_MOVIE") {
        return Ok(PathBuf::from(file).canonicalize()?);
    }
    let exe = dir.join("PhoneMovie");
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iOS/Tools/PhoneMovie.swift");
    if !Command::new("xcrun")
        .args(["swiftc", "-O"])
        .arg(source)
        .arg("-o")
        .arg(&exe)
        .status()?
        .success()
    {
        return Err("PhoneMovie build failed".into());
    }
    Ok(exe)
}
#[test]
#[ignore = "requires macOS VideoToolbox, Xcode and ffprobe"]
fn verify_encoded_clocks_and_reject_truncation() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let dir = temp.path();
    let exe = binary(dir)?;
    let clock = dir.join("clock.json");
    let ticks: Vec<i64> = (0..68)
        .map(|i| i * 501 / 2 + 250 * i64::from(i >= 19))
        .collect();
    fs::write(&clock, serde_json::to_vec(&ticks)?)?;
    let red = [255, 0, 0].repeat(1920 * 1080);
    let blue = [0, 0, 255].repeat(1920 * 1080);
    for view in ["behind", "trail", "lead"] {
        let movie = dir.join(format!("{view}.mov"));
        let gray = dir.join(format!("{view}.gray"));
        let mut cmd = Command::new(&exe);
        cmd.arg(view).arg(&clock).arg(&movie);
        if view == "lead" {
            cmd.arg(&gray);
        }
        let mut child = cmd.stdin(Stdio::piped()).spawn()?;
        let pipe = child.stdin.as_mut().unwrap();
        for i in 0..ticks.len() {
            pipe.write_all(if i < 35 { &red } else { &blue })?;
        }
        assert!(finish(child)?.success());
        let report = audit_movie(&movie, view, &ticks)?;
        eprintln!("{view} {report}");
        let output = Command::new("ffprobe")
            .args(["-loglevel", "error", "-show_frames", "-of", "json"])
            .arg(&movie)
            .output()?;
        assert!(output.status.success());
        let probe: Value = serde_json::from_slice(&output.stdout)?;
        let frames = probe["frames"].as_array().ok_or("missing video frames")?;
        assert_eq!(frames.len(), ticks.len());
        assert_eq!(frames[0]["key_frame"], 1);
        assert!(frames[1..61].iter().any(|v| v["key_frame"] == 1));
        for (frame, &tick) in frames.iter().zip(&ticks) {
            assert_eq!(frame["pts"], tick);
            assert_ne!(frame["pict_type"], "B");
        }
        if view == "lead" {
            let mut grayfile = fs::File::open(&gray)?;
            let mut frame = vec![0; 960 * 540];
            assert_eq!(
                grayfile.metadata()?.len(),
                (frame.len() * ticks.len()) as u64
            );
            for i in 0..ticks.len() {
                grayfile.read_exact(&mut frame)?;
                assert!(frame[frame.len() / 2].abs_diff(if i < 35 { 76 } else { 29 }) <= 1);
            }
        }
        let refuse = cmd.stdin(Stdio::null()).stderr(Stdio::piped()).output()?;
        assert!(
            !refuse.status.success()
                && String::from_utf8_lossy(&refuse.stderr).contains("distinct new")
        );
        assert_eq!(report["sha256"], digest(&movie)?);
    }
    for i in 0..3 {
        fs::write(&clock, if i == 0 { "[0,0]" } else { "[0,250]" })?;
        let movie = dir.join("bad.mov");
        let gray = dir.join("bad.gray");
        let mut child = Command::new(&exe)
            .arg("lead")
            .arg(&clock)
            .arg(&movie)
            .arg(&gray)
            .stdin(Stdio::piped())
            .spawn()?;
        let pipe = child.stdin.as_mut().unwrap();
        if i > 0 {
            pipe.write_all(&red)?;
        }
        if i == 2 {
            pipe.write_all(&blue)?;
            pipe.write_all(b"!")?;
        }
        assert!(!finish(child)?.success());
        assert!(!movie.exists() && !gray.exists());
    }
    Ok(())
}

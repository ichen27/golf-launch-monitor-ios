//! Dated impact-panel reproduction only. Keep these deprecated experiments
//! out of production generation and of the current Lead camera profile.
use super::*;
use crate::{
    grain::Grain,
    spin_evidence::dual::{
        engine::render::{appearance, blur},
        scene::{Frame, Renderer},
    },
};
use std::{
    io::{BufRead, Write},
    process::{Command, Stdio},
};

const PREROLL: i32 = 35;
struct Prepared {
    swing: Swing,
    truth: Value,
    camera: Camera,
    config: Value,
    frame: Frame,
    phase: f64,
}
fn prepare(i: u32, placement: [f64; 3], shutter: bool) -> Result<Prepared> {
    let (swing, mut truth) = trial(i)?;
    let seed = truth["seed"].as_u64().ok_or("missing seed")? as u32;
    let mut rng = Rng::new(seed as u64 + 900);
    let (camera, calibration) = setup(placement, &swing, &mut rng)?;
    let phase = rng.uniform();
    let dim = (i / 2) % 2 == 1;
    let long = dim != shutter;
    let exposure = if long {
        0.002 + 0.0018 * rng.uniform()
    } else {
        0.00025 + 0.00075 * rng.uniform()
    };
    let (paint, _) = appearance("white", if dim { "dim" } else { "day" }, &mut rng)?;
    let frame = Frame {
        indoor: true,
        seed,
        exposure,
        samples: if long { 7 } else { 4 },
        marking: 6,
        clutter: ((i / 4) % 3) as i32,
        shaft_length: num(&truth["length"])?,
        appearance: paint,
        ..Frame::default()
    };
    truth["dim"] = json!(dim);
    truth["exposure"] = json!(exposure);
    truth["impact"] = json!((PREROLL as f64 - phase) / 240.);
    let config = json!({"calibration":calibration,"club":if truth["club"]=="Driver"{"Driver"}else{"7 iron"}});
    Ok(Prepared {
        camera,
        config,
        swing,
        frame,
        phase,
        truth,
    })
}

fn movie(renderer: &Renderer, folder: &Path, p: Prepared) -> Result<Value> {
    fs::create_dir(folder).map_err(err)?;
    fs::write(folder.join("setup.json"), p.config.to_string()).map_err(err)?;
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-n",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "-s",
            "1920x1080",
            "-r",
            "240",
            "-i",
            "-",
            "-vf",
            "tpad=stop=30:stop_mode=clone,format=yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-threads",
            "3",
            "-crf",
            "22",
        ])
        .arg(folder.join("swing.mp4"))
        .stdin(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let stream = (|| -> Result<()> {
        let mut pipe = child.stdin.take().ok_or("missing encoder stream")?;
        let mut noise = Grain::new(p.frame.seed);
        let sigma = if p.truth["dim"] == true { 6. } else { 3. };
        for k in -PREROLL..23 {
            let mut rgba =
                renderer.frame(&p.camera, &p.swing, (k as f64 + p.phase) / 240., p.frame)?;
            if rgba.len() != 1920 * 1080 {
                return Err("unexpected image size".into());
            }
            blur(&mut rgba);
            pipe.write_all(&noise.rgb(&rgba, sigma)).map_err(err)?;
        }
        Ok(())
    })();
    if stream.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(err)?;
    stream?;
    if !status.success() {
        return Err(format!("movie encoding failed: {status}"));
    }
    Ok(p.truth)
}

pub fn panel(root: &Path, trials: std::ops::Range<u32>, names: &[&str]) -> Result<()> {
    if trials.is_empty()
        || names.is_empty()
        || names
            .iter()
            .enumerate()
            .any(|(i, n)| !VIEWS.contains(n) || names[..i].contains(n))
    {
        return Err("expected trial range with distinct published placements".into());
    }
    let renderer = Renderer::new(1920, 1080, true)?;
    fs::create_dir_all(root.join("clips")).map_err(err)?;
    fs::create_dir_all(root.join("answers")).map_err(err)?;
    for i in trials {
        for &name in names {
            let key = format!("{i:04}-{name}");
            let answer = root.join("answers").join(format!("{key}.json"));
            if answer.try_exists().map_err(err)? {
                return Err(format!("existing answer for {key}"));
            }
            let truth = movie(
                &renderer,
                &root.join("clips").join(&key),
                prepare(i, mount(name)?, name == "shutter")?,
            )?;
            serde_json::to_writer(fs::File::create_new(answer).map_err(err)?, &truth)
                .map_err(err)?;
        }
    }
    Ok(())
}

/// Keep truth outside the transient directory that the native replay reads.
pub fn replay(binary: &Path) -> Result<Vec<Value>> {
    let renderer = Renderer::new(1920, 1080, true)?;
    let mut child = Command::new(binary.canonicalize().map_err(err)?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let result = (|| -> Result<_> {
        let mut input = child.stdin.take().ok_or("missing replay input")?;
        let mut output = BufReader::new(child.stdout.take().ok_or("missing replay output")?);
        let mut rows = vec![];
        for i in 104..130 {
            let mut truth = Value::Null;
            let mut views = json!({});
            for name in MOUNTS {
                let tmp = tempfile::tempdir().map_err(err)?;
                let path = tmp.path().join("clip");
                let spec = movie(&renderer, &path, prepare(i, mount(name)?, false)?)?;
                if !truth.is_null() && truth != spec {
                    return Err("unpaired shots or exposures".into());
                }
                truth = spec;
                writeln!(input, "{}", path.display())
                    .and_then(|_| input.flush())
                    .map_err(err)?;
                let mut line = String::new();
                output.read_line(&mut line).map_err(err)?;
                views[name] = horizontal::compact(&serde_json::from_str(&line).map_err(err)?)?;
            }
            rows.push(json!({"trial":i,"exposure":truth["exposure"],"views":views}));
        }
        Ok(rows)
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(err)?;
    let rows = result?;
    if !status.success() {
        return Err(format!("native replay failed: {status}"));
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preparation_matches_published_calibration_and_exposures() -> Result<()> {
        let p = prepare(1, mount("range")?, false)?;
        super::super::tests::equal(
            &p.config,
            &super::super::tests::read("sample/0001-range/setup.json")?,
            "setup",
        );
        let rows = super::super::tests::read("rows.json")?;
        for (i, row) in rows.as_array().unwrap().iter().enumerate() {
            for v in VIEWS {
                let p = prepare(i as u32, mount(v)?, v == "shutter")?;
                let actual = num(&p.truth["exposure"])?;
                let expected = num(&row["views"][v]["exposure"])?;
                assert!((actual - expected).abs() < 1e-12);
            }
        }
        Ok(())
    }
    #[test]
    #[ignore = "CGL and FFmpeg archive replay"]
    fn compare_movie() -> Result<()> {
        let tmp = tempfile::tempdir().map_err(err)?;
        panel(tmp.path(), 1..2, &["range"])?;
        let path = tmp.path().join("clips/0001-range/swing.mp4");
        let base = Path::new("../../examples/impact-views/sample/0001-range/swing.mp4");
        for file in [base, path.as_path()] {
            let out = Command::new("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    "v:0",
                    "-show_entries",
                    "stream=width,height,r_frame_rate,nb_frames",
                    "-of",
                    "csv=p=0",
                ])
                .arg(file)
                .output()
                .map_err(err)?;
            assert!(out.status.success());
            assert_eq!(
                String::from_utf8_lossy(&out.stdout).trim(),
                "1920,1080,240/1,88"
            );
        }
        let output = Command::new("ffmpeg")
            .args(["-v", "info", "-i"])
            .arg(base)
            .arg("-i")
            .arg(path)
            .args(["-lavfi", "psnr", "-f", "null", "-"])
            .output()
            .map_err(err)?;
        let log = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{log}");
        let result = log
            .lines()
            .find(|x| x.contains("PSNR y:"))
            .ok_or("missing PSNR")?;
        eprintln!("decoded impact panel vs archived sample {result}");
        let min = result
            .split("min:")
            .nth(1)
            .and_then(|s| s.split_ascii_whitespace().next())
            .ok_or("missing worst frame")?
            .parse::<f64>()
            .map_err(err)?;
        assert!(min > 38., "{result}");
        Ok(())
    }
}

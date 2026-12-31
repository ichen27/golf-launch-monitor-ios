use super::*;
use crate::camera_main::{main_focal, MAIN_FOV};

fn grid(index: usize, second: bool, k: f64) -> Dots {
    let shift = if second {
        DVec2::new(8., -6.)
    } else {
        DVec2::ZERO
    };
    let center = DVec2::from_array(
        [
            [960., 540.],
            [365., 285.],
            [1555., 285.],
            [365., 795.],
            [1555., 795.],
        ][index],
    ) + shift;
    let f = main_focal();
    std::array::from_fn(|i| {
        let x = (i % COLS) as f64 - 4.;
        let y = (i / COLS) as f64 - 3.;
        let p = (center - CENTER + DVec2::new(61. * x - 3. * y, 3. * x + 60. * y))
            / (1. + 0.001 * x - 0.002 * y);
        CENTER + fit::distort(p / f, k) * f
    })
}

fn draw(dots: &Dots) -> Vec<u8> {
    let mut y = vec![215; WIDTH * HEIGHT];
    for c in dots {
        for row in c.y as usize - 14..=c.y as usize + 14 {
            for col in c.x as usize - 14..=c.x as usize + 14 {
                let d = c.distance(DVec2::new(col as f64, row as f64));
                y[row * WIDTH + col] = (25. + 190. * (d - 11.5).clamp(0., 1.)) as u8;
            }
        }
    }
    y
}

#[test]
fn native_subpixel_centers_and_missing_mark() {
    let reference = grid(1, false, -0.035);
    let pixels = draw(&reference);
    let found = detect::detect(&pixels).unwrap();
    for (a, b) in reference.iter().zip(found) {
        assert!(a.distance(b) < 0.18);
    }
    assert!(detect::detect(&draw(&[reference[0]; ROWS * COLS])).is_err());
    assert!(detect::detect(&pixels[..960 * 540]).is_err());
}

#[test]
fn independently_scores_held_out_dots_without_retuning() {
    let views = |second, k| (0..5).map(|i| grid(i, second, k)).collect::<Vec<_>>();
    let fit = views(false, -0.045);
    let test = views(true, -0.045);
    let r = fit::evaluate(&fit, &test, main_focal()).unwrap();
    assert_eq!(r["accepted"], true);
    assert!((r["k1"].as_f64().unwrap() + 0.045).abs() < 1e-5);
    assert_eq!(r["holdout"]["points"], 155);
    assert!(r["holdout"]["rms_px"].as_f64().unwrap() < 1e-6);
    let wrong = fit::evaluate(&fit, &views(true, 0.04), main_focal()).unwrap();
    assert_eq!(wrong["k1"], r["k1"]);
    assert_eq!(wrong["accepted"], false);
    let straight = fit::evaluate(&views(false, 0.), &views(true, 0.), main_focal()).unwrap();
    assert_eq!(straight["accepted"], false);
    assert!(fit::evaluate(&fit, &test[..4], main_focal()).is_err());
}

fn fixture() -> (Value, Value) {
    let config = json!({"width":1920,"height":1080,"fps":240,"lenses":["main"]});
    let take = json!({"configuration":config,"position":"lead","primary":"main"});
    let capture = json!({"portrait":false,"streams":[{"movie":"main.mov","stream":{
        "lens":"main","width":1920,"height":1080,"fps":240,"fieldOfView":MAIN_FOV,
        "zoomFactor":1,"distortionCorrection":true}}]});
    (take, capture)
}

#[test]
fn rejects_cropped_resized_and_uncertain_camera_modes() {
    let (take, meta) = fixture();
    assert!(check_camera(&take, &meta).is_ok());
    for (name, value) in [
        ("lens", json!("ultraWide")),
        ("width", json!(960)),
        ("fps", json!(120)),
        ("distortionCorrection", Value::Null),
        ("zoomFactor", json!(2)),
    ] {
        let mut bad = meta.clone();
        bad["streams"][0]["stream"][name] = value;
        assert!(check_camera(&take, &bad).is_err(), "{name}");
    }
}

#[test]
#[ignore = "requires FFmpeg with libx264 and ffprobe"]
fn two_movies_through_cli() {
    use crate::test_support::Temp;
    use std::process::Stdio;
    let tmp = Temp::new().unwrap();
    let mut plan = json!({"fit":[],"holdout":[]});
    for split in ["fit", "holdout"] {
        let dir = tmp.0.join(split);
        fs::create_dir(&dir).unwrap();
        let movie = dir.join("main.mov");
        let mut encoder = Command::new("ffmpeg")
            .args([
                "-v",
                "error",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "gray",
                "-s",
                "1920x1080",
                "-r",
                "240",
                "-i",
                "pipe:0",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                "libx264",
                "-threads",
                "1",
                "-bf",
                "0",
                "-crf",
                "8",
                "-preset",
                "ultrafast",
            ])
            .arg(&movie)
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let mut pipe = encoder.stdin.take().unwrap();
        for i in 0..5 {
            let image = draw(&grid(i, split == "holdout", -0.045));
            pipe.write_all(&image).unwrap();
            pipe.write_all(&image).unwrap();
            plan[split]
                .as_array_mut()
                .unwrap()
                .push(json!({"take":split,"frame":2*i}));
        }
        drop(pipe);
        assert!(encoder.wait().unwrap().success());
        let (take, mut meta) = fixture();
        meta["streams"][0]["frames"] = json!(10);
        meta["streams"][0]["fps"] = json!(240);
        meta["streams"][0]["bytes"] = json!(movie.metadata().unwrap().len());
        fs::write(dir.join("take.json"), take.to_string()).unwrap();
        fs::write(dir.join("capture.json"), meta.to_string()).unwrap();
    }
    let args =
        ["plan.json", "report.json"].map(|file| tmp.0.join(file).to_str().unwrap().to_owned());
    fs::write(&args[0], plan.to_string()).unwrap();
    run(&args).unwrap();
    let report = metadata(&tmp.0, "report.json").unwrap();
    assert_eq!(report["accepted"], true);
    assert!((report["k1"].as_f64().unwrap() + 0.045).abs() < 0.006);
    assert!(validated_k1(&report).is_ok());
    let mut invalid = report.clone();
    invalid["receipts"][1]["luma_sha256"] = json!("A".repeat(64));
    assert!(validated_k1(&invalid).is_err());
    invalid = report.clone();
    invalid["receipts"][1]["dots_px"][0][0] = json!(-1.);
    assert!(validated_k1(&invalid).is_err());
    let mut changed = report.clone();
    changed["k1"] = json!(0.02);
    assert!(validated_k1(&changed).is_err());
    changed["accepted"] = json!(false);
    assert!(validated_k1(&changed).is_err());
    assert!(run(&args).is_err());
    plan["holdout"] = plan["fit"].clone();
    fs::write(&args[0], plan.to_string()).unwrap();
    assert!(run(&args).unwrap_err().contains("independent recordings"));
}

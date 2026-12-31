use super::*;
use std::fs;
fn clean() -> Profile {
    Profile {
        width: 96,
        height: 54,
        focal_px: 60.,
        readout_s: 0.,
        samples: 1,
        k1: 0.,
        blur_sigma_px: 0.,
        rgb_gain: [1.; 3],
        shot_sigma: 0.,
        read_sigma: 0.,
        ..Default::default()
    }
}
const SIZE: usize = 96 * 54 * 3;
#[test]
fn point_mapping_and_inverse_sampling_agree() -> Result<()> {
    for k1 in [-0.08, 0.1] {
        let mut c = Camera::new(
            Profile {
                k1,
                gamma: 1.,
                ..clean()
            },
            0,
        )?;
        assert_eq!(c.map_points([47.5, 26.5])?, [47.5, 26.5]);
        for (x, y) in [(10, 9), (79, 42)] {
            let mut dot = vec![0; SIZE];
            dot[3 * (96 * y + x)..3 * (96 * y + x + 1)].fill(255);
            let image = c.frame(&[&dot])?;
            let (mut sum, mut sx, mut sy) = (0., 0., 0.);
            for (i, &v) in image.iter().step_by(3).enumerate() {
                sum += v as f64;
                sx += v as f64 * (i % 96) as f64;
                sy += v as f64 * (i / 96) as f64
            }
            let [px, py] = c.map_points([x as f64, y as f64])?;
            assert!((px - sx / sum).abs() < 0.23 && (py - sy / sum).abs() < 0.23)
        }
    }
    assert!(Camera::new(Profile { k1: -1., ..clean() }, 0).is_err());
    Ok(())
}
#[test]
fn moving_bar_follows_sensor_scan_in_both_orientations() -> Result<()> {
    for axis in ["x", "y"] {
        let mut c = Camera::new(
            Profile {
                scan_axis: axis.into(),
                readout_s: 0.0025,
                samples: 8,
                gamma: 1.,
                ..clean()
            },
            0,
        )?;
        let result = c.integrate(|i| {
            let mut frame = vec![0; SIZE];
            let pos = (26. + 10000. * c_offset(i)).round_ties_even() as usize;
            for (j, rgb) in frame.as_chunks_mut::<3>().0.iter_mut().enumerate() {
                if (if axis == "y" { j % 96 } else { j / 96 }) == pos {
                    rgb.fill(255)
                }
            }
            Ok(frame)
        })?;
        let mean = |end: bool| {
            let (mut sum, mut loc) = (0., 0.);
            for (i, &code) in result.iter().step_by(3).enumerate() {
                let (a, b, last) = if axis == "x" {
                    (i % 96, i / 96, 95)
                } else {
                    (i / 96, i % 96, 53)
                };
                if a == if end { last } else { 0 } {
                    sum += code as f64;
                    loc += code as f64 * b as f64
                }
            }
            loc / sum
        };
        assert!(mean(true) - mean(false) > 20.)
    }
    Ok(())
}
fn c_offset(i: usize) -> f64 {
    ((i as f64 + 0.5) / 8. - 0.5) * 0.0035
}
#[test]
fn sensor_response_noise_metadata_and_invalid_input() -> Result<()> {
    let flat = vec![120; SIZE];
    let mut c = Camera::new(clean(), 0)?;
    assert_eq!(c.frame(&[&flat])?, flat);
    assert!(
        c.frame(&[]).is_err()
            && c.frame(&[&flat, &flat]).is_err()
            && c.frame(&[&flat[..9]]).is_err()
    );
    let mut c = Camera::new(
        Profile {
            samples: 2,
            gamma: 2.,
            rgb_gain: [1., 0.5, 0.125],
            ..clean()
        },
        0,
    )?;
    let image = c.frame(&[&vec![0; SIZE], &vec![255; SIZE]])?;
    for (&a, b) in image.iter().zip([180, 128, 64]) {
        assert!(a.abs_diff(b) <= 1)
    }
    let mut c = Camera::new(
        Profile {
            blur_sigma_px: 1.,
            ..clean()
        },
        0,
    )?;
    let mut spot = vec![0; SIZE];
    let k = 3 * (13 * 96 + 41);
    spot[k] = 255;
    let out = c.frame(&[&spot])?;
    assert!(0 < out[k + 3] && out[k + 3] < out[k] && out[k] < 255);
    let noisy = Profile {
        shot_sigma: 0.03,
        read_sigma: 0.001,
        ..clean()
    };
    let mut camera = Camera::new(noisy.clone(), 3)?;
    let a = camera.frame(&[&flat])?;
    assert_eq!(a, Camera::new(noisy, 3)?.frame(&[&flat])?);
    assert_ne!(a, camera.frame(&[&flat])?);
    assert!(Camera::new(
        Profile {
            readout_s: 0.003,
            ..clean()
        },
        0
    )
    .is_err());
    let mut record = json!({"split":"dev","capture":{"width":1920,"height":1080,"fps":240,"iso":200,"exposure":0.001},"calibration":{"focal":675}});
    let p = Profile::from_observations(std::slice::from_ref(&record), 1280, 720)?;
    assert_eq!(p.focal_px, 900.);
    assert_eq!(p.iso, Some(200.));
    assert!(p.sources()["readout_s"]
        .as_str()
        .unwrap()
        .contains("illustrative"));
    for key in ["test", "train", "holdout", "blind"] {
        record["split"] = json!(key);
        assert!(Profile::from_observations(std::slice::from_ref(&record), 1280, 720).is_err())
    }
    Ok(())
}
#[test]
fn h264_and_blind_folder_roundtrip() -> Result<()> {
    if !["ffmpeg", "ffprobe"].iter().all(|s| {
        std::process::Command::new(s)
            .arg("-version")
            .output()
            .is_ok()
    }) {
        return Ok(());
    }
    let clip = [20, 125, 232, 72]
        .into_iter()
        .flat_map(|x| vec![x; SIZE])
        .collect::<Vec<_>>();
    assert!(h264_roundtrip(&clip, 95, 54, 240., 18, None).is_err());
    let decoded = h264_roundtrip(&clip, 96, 54, 240., 18, None)?;
    assert!(
        clip.iter()
            .zip(decoded)
            .map(|(&a, b)| a.abs_diff(b) as usize)
            .sum::<usize>()
            < 4 * clip.len()
    );
    let d = tempfile::tempdir()?;
    let s = d.path();
    let dst = s.join("result");
    let answers = s.join("answers.json");
    fs::write(&answers, r#"{"ball":[[32,73]]}"#)?;
    let profile = Profile {
        width: 960,
        height: 540,
        focal_px: 677.,
        samples: 2,
        k1: -0.01,
        ..clean()
    };
    let mut plan = json!({"phone":profile,"camera":{"width":960,"height":540,"focal":677},"scene":{"seed":177},"frames":[[],[]],"samples":2});
    let write = |p: &Value| fs::write(s.join("plan.json"), p.to_string());
    write(&plan)?;
    assert!(process_folder(s, &dst, 2, 18, None).is_err());
    for i in 0..2 {
        let data = [130 + 80 * i, 40, 20].repeat(960 * 540);
        for k in 0..2 {
            let f = fs::File::create(s.join(format!("sharp-{i:03}-{k:02}.png")))?;
            let mut encoder = png::Encoder::new(f, 960, 540);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(&data)?;
        }
    }
    plan["review_only"] = json!(true);
    write(&plan)?;
    assert!(process_folder(s, &dst, 2, 18, Some(&answers)).is_err());
    plan["review_only"] = json!(false);
    plan["interaction"] = json!({"training_ok":false});
    write(&plan)?;
    assert!(process_folder(s, &dst, 2, 18, None).is_err());
    plan["interaction"]["training_ok"] = json!(true);
    write(&plan)?;
    let report = process_folder(s, &dst, 2, 18, Some(&answers))?;
    assert_eq!(report["stream"]["nb_frames"], "2");
    assert_eq!(report["stream"]["profile"], "High");
    assert!(dst.join("blind.mp4").is_file());
    let file = npyz::NpyFile::new(std::io::BufReader::new(fs::File::open(
        dst.join("decoded.npy"),
    )?))?;
    assert_eq!(file.shape(), [2, 540, 960, 3]);
    let decoded = file.into_vec::<u8>()?;
    for (i, r) in [130, 210].into_iter().enumerate() {
        let n = 3 * (i * 540 * 960 + 50 * 960 + 50);
        for (&actual, expected) in decoded[n..].iter().zip([r, 40, 20]) {
            assert!(actual.abs_diff(expected) <= 5)
        }
    }
    let mapped = dimple_ios_tools::data::load(&dst.join("mapped_answers.json"))?;
    assert_eq!(
        mapped["ball"][0],
        json!(Camera::new(profile, 177)?.map_points([32., 73.])?)
    );
    assert!(process_folder(s, &dst, 2, 18, None).is_err());
    fs::write(s.join("sharp-000-08.png"), [])?;
    assert!(process_folder(s, &s.join("other"), 2, 18, None).is_err());
    Ok(())
}

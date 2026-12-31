//! Controlled framing panels preserve trajectory, sensor draws and tee height.
use super::*;
use crate::{
    impact::contact::random::Rng,
    launch::RADIUS,
    spin_evidence::dual::{self, Camera},
};
use glam::{DMat3, DVec3 as V};

const FRAMINGS: [&str; 6] = [
    "normal",
    "level",
    "high",
    "lower",
    "inward-level",
    "inward-low",
];
fn aim(cam: &mut Camera, yaw: f64, pitch: f64) {
    let front = V::new(yaw.cos(), yaw.sin(), pitch.tan()).normalize();
    let right = V::Z.cross(front).normalize();
    cam.matrix = DMat3::from_cols(right, front.cross(right), front).transpose();
}

pub fn pose(mut cam: Camera, default_tee: f64, seed: u64) -> (Camera, f64) {
    let mut rng = Rng::new(seed);
    let mut back = 1.5 + 2. * rng.uniform();
    let mut across = -1. + 2. * rng.uniform();
    let mut height = 0.5 + 0.8 * rng.uniform();
    if rng.uniform() < 0.35 {
        back = 2.2 + 0.6 * rng.uniform();
        height = 0.8 + 0.2 * rng.uniform();
        across = -0.56 + 0.86 * rng.uniform();
    }
    let yaw = ((-across).atan2(back).to_degrees() - 13. + 26. * rng.uniform())
        .clamp(-35., 35.)
        .to_radians();
    let pitch = (height.atan2(back) - (4. + 16. * rng.uniform()).to_radians()).max(0.);
    cam.eye = V::new(-back, across, height);
    aim(&mut cam, yaw, -pitch);
    let raised = default_tee != 0.;
    let tee = if rng.uniform() < if raised { 0.75 } else { 0.15 } {
        rng.index(if raised { 61 } else { 16 }) as f64 / 1000.
    } else {
        default_tee
    };
    (cam, tee)
}

pub fn frame_pose(mut cam: Camera, tee: f64, framing: &str) -> Result<(Camera, f64)> {
    let f = cam.matrix.row(2);
    let dir = f.truncate().try_normalize().ok_or("vertical camera axis")?;
    let yaw = dir.y.atan2(dir.x);
    let pitch = f.z.atan2(f.truncate().length()) + 3_f64.to_radians();
    let target =
        |ratio: f64, depth: f64| (ratio * 960.).atan2(677.2727) - (0.9 - RADIUS).atan2(depth);
    match framing {
        "normal" => {}
        "high" => cam.eye.z += 0.2,
        "level" | "lower" => aim(
            &mut cam,
            yaw,
            pitch
                + if framing == "level" {
                    0.
                } else {
                    target(0.3, 2.5)
                },
        ),
        "inward-level" | "inward-low" => {
            let angle = 12.1_f64.to_radians();
            cam.eye.x = cam.eye.truncate().dot(dir);
            cam.eye.y = 0.15;
            let extra = if framing == "inward-low" {
                target(0.36, 2.5 * angle.cos() + 0.15 * angle.sin())
            } else {
                0.
            };
            aim(&mut cam, yaw - angle, pitch + extra);
        }
        _ => return Err("unknown framing".into()),
    }
    Ok((cam, tee))
}

pub fn render_archived(
    folder: &Path,
    split: &str,
    count: usize,
    framing: Option<&str>,
) -> Result<()> {
    use std::{
        io::BufRead,
        process::{Command, Stdio},
    };
    if !matches!(split, "train" | "dev" | "test") || !(1..=10000).contains(&count) {
        return Err("invalid station split or count".into());
    }
    if framing.is_some_and(|name| split != "test" || count > 8000 || !FRAMINGS.contains(&name)) {
        return Err("use the separate framing test panels".into());
    }
    let location = folder.join(framing.unwrap_or(split));
    let data = location.join("inputs");
    let truth = location.join("answers");
    fs::create_dir_all(folder).map_err(err)?;
    for dir in [&location, &data, &truth] {
        fs::create_dir(dir).map_err(err)?;
    }
    let renderer = dual::scene::Renderer::new(464, 192, true)?;
    let code = r#"import {stationEvent} from './course/engine/spin-pilot.js';
        for(let i=0;i<Number(process.argv[2]);i++)
        console.log(JSON.stringify(stationEvent(process.argv[1], Number(process.argv[3])+i)));"#;
    let mut process = Command::new("node")
        .args([
            "--input-type=module",
            "-e",
            code,
            split,
            &count.to_string(),
            if framing.is_some() { "2000" } else { "0" },
        ])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .stdout(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let stream = BufReader::new(process.stdout.take().ok_or("no station event stream")?);
    let output = (|| -> Result<()> {
        let mut total = 0;
        for line in stream.lines() {
            let event: Value = serde_json::from_str(&line.map_err(err)?).map_err(err)?;
            let key = event["family"]
                .as_str()
                .and_then(|id| id.get(..12))
                .ok_or("missing station family")?;
            let seed = u64::from_str_radix(key, 16).map_err(err)?;
            if total >= count {
                return Err("unexpected station event".into());
            }
            let mut custom = |c, t| match framing {
                Some(name) => frame_pose(c, t, name),
                None => Ok(pose(c, t, seed)),
            };
            for miss in [false, true]
                .into_iter()
                .take(if total % 10 == 0 { 2 } else { 1 })
            {
                let w = dual::data::render_window(
                    &renderer,
                    &event,
                    "portrait",
                    miss,
                    None,
                    Some(&mut custom),
                    false,
                )?;
                super::training::save_window(&data, &truth, w)?;
            }
            total += 1;
        }
        if total != count {
            return Err("incomplete station events".into());
        }
        Ok(())
    })();
    if output.is_err() {
        let _ = process.kill();
    }
    let status = process.wait().map_err(err)?;
    output?;
    if !status.success() {
        return Err("station engine failed".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn framing_preserves_tee_and_original_jitter() -> Result<()> {
        for (name, extra) in [("inward-level", 0.), ("inward-low", 7.49528628)] {
            let cam = Camera::setup("portrait", 24, 0., None)?;
            let old = cam.matrix.row(2);
            let back = -cam.eye.truncate().dot(old.truncate().normalize());
            let (new, tee) = frame_pose(cam, 0.035, name)?;
            let f = new.matrix.row(2);
            assert!((new.eye.x + back).abs() < 1e-10);
            assert_eq!((new.eye.y, tee), (0.15, 0.035));
            assert!(((f.z.asin() - old.z.asin()).to_degrees() - 3. - extra).abs() < 1e-7);
            assert!(((f.y.atan2(f.x) - old.y.atan2(old.x)).to_degrees() + 12.1).abs() < 1e-8);
        }
        for name in ["normal", "level", "lower", "high"] {
            let mut cam = Camera::setup("portrait", 1, 0., None)?;
            cam.eye = V::new(-2.5, -0.48, 0.90);
            aim(&mut cam, 0., -3_f64.to_radians());
            let (adjusted, tee) = frame_pose(cam, 0.035, name)?;
            let target = match name {
                "level" => 0.,
                "lower" => 3.67,
                _ => -3.,
            };
            assert!((adjusted.matrix.row(2).z.asin().to_degrees() - target).abs() < 0.02);
            assert_eq!(tee, 0.035);
            assert_eq!(adjusted.eye.z, if name == "high" { 1.1 } else { 0.9 });
        }
        Ok(())
    }
    #[test]
    fn seeded_limits_and_lateral_offset() -> Result<()> {
        let base = || Camera::setup("portrait", 33, 0.002, None);
        let offset = Camera::setup("portrait", 33, 0.002, Some(0.21))?;
        assert_eq!(offset.eye.y, -0.21);
        assert_eq!(offset.eye.x, base()?.eye.x);
        assert_eq!(offset.eye.z, base()?.eye.z);
        assert_eq!(offset.matrix, base()?.matrix);
        assert!(Camera::setup("horizontal", 33, 0.002, Some(0.21)).is_err());
        for seed in 0..64 {
            let (cam, t) = pose(base()?, 0.035, seed);
            let (copy, tee) = pose(base()?, 0.035, seed);
            assert_eq!((cam.eye, t), (copy.eye, tee));
            let f = cam.matrix.row(2);
            assert!(
                (1.5..=3.5).contains(&-cam.eye.x)
                    && cam.eye.y.abs() <= 1.
                    && (0.5..=1.3).contains(&cam.eye.z)
            );
            assert!(f.y.atan2(f.x).to_degrees().abs() <= 35.00001 && (0.0..=0.06).contains(&t));
        }
        Ok(())
    }
}

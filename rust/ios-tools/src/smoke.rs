//! Synthetic pinhole controls for the portable Swift audit. The final constant
//! fit exercises JS flight projection, without loading private camera weights.
use super::*;
use crate::shared::swift::{batch, Tools};
use std::process::Command;

const LEAD: [[f64; 3]; 7] = [
    [319.50, 269.50, 17.26],
    [364.02, 264.14, 17.53],
    [449.97, 253.81, 18.14],
    [543.01, 242.66, 18.93],
    [644.03, 230.61, 19.96],
    [754.04, 217.52, 21.29],
    [874.25, 203.26, 22.97],
];
const CLOSE: [[f64; 3]; 5] = [
    [396.033, 330.722, 23.670],
    [483.984, 291.394, 23.225],
    [620.693, 230.300, 22.905],
    [751.772, 171.766, 22.966],
    [877.508, 115.661, 23.269],
];
const SIZE: usize = 960 * 540;
fn disk(mat: &[u8], [x, y, diameter]: [f64; 3]) -> Vec<u8> {
    let mut frame = mat.to_vec();
    let r = diameter * 0.5;
    for v in (y - r - 1.) as usize..=(y + r + 1.) as usize {
        for u in (x - r - 1.) as usize..=(x + r + 1.) as usize {
            let alpha = (r + 0.5 - (u as f64 - x).hypot(v as f64 - y)).clamp(0., 1.);
            let pixel = &mut frame[v * 960 + u];
            *pixel = (*pixel as f64 * (1. - alpha) + 224. * alpha).round_ties_even() as u8;
        }
    }
    frame
}
fn controls(close: bool) -> Vec<u8> {
    let mat: Vec<_> = (0..SIZE)
        .map(|i| 65 + ((7 * (i % 960) + 13 * (i / 960)) % 17) as u8)
        .collect();
    let points: &[_] = if close { &CLOSE } else { &LEAD };
    let first = disk(&mat, points[0]);
    let fov = (2. * (480.0f64 / 750.).atan()).to_degrees();
    let mut header = vec![45., 240., fov];
    if close {
        header.extend([52.38, 400., 335., 1.]);
    } else {
        header.extend([60., 321., 271.]);
    }
    let mut bytes = Vec::with_capacity(2 * (8 * header.len() + 45 * SIZE));
    for moving in [true, false] {
        for n in &header {
            bytes.extend(n.to_le_bytes());
        }
        for frame in 0..45 {
            if !moving || frame <= 22 {
                bytes.extend_from_slice(&first);
            } else if let Some(point) = points.get(frame - 22) {
                bytes.extend_from_slice(&disk(&mat, *point));
            } else {
                bytes.extend_from_slice(&mat);
            }
        }
    }
    bytes
}
fn audit(binary: &Path, close: bool, fit: Option<&Path>) -> Result<()> {
    let mut cmd = Command::new(binary);
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("STRIKE_") || key == "TRAIL_FIT" {
            cmd.env_remove(key);
        }
    }
    cmd.env("HORIZONTAL_CLOSE", if close { "1" } else { "0" });
    if let Some(fit) = fit {
        cmd.env("STRIKE_FIT", fit);
    }
    let bytes = batch(&mut cmd, controls(close))?;
    let rows = std::str::from_utf8(&bytes)?
        .lines()
        .map(serde_json::from_str::<Value>)
        .collect::<serde_json::Result<Vec<_>>>()?;
    let [shot, still] = rows.as_slice() else {
        return Err("expected a moving and a stationary result".into());
    };
    if !data::keys(still, &["processing_ms"])
        || shot["positions"]
            != if close {
                CLOSE.len() - 1
            } else {
                LEAD.len() - 1
            }
        || shot.get("club_mps").is_some()
        || shot.get("optical_rpm").is_some()
    {
        return Err("unexpected synthetic tracking result".into());
    }
    let measure = |key: &str| shot[key].as_f64().ok_or("missing synthetic measurement");
    let (speed, elev, az) = (
        measure("speed_mps")?,
        measure("elevation_deg")?,
        measure("azimuth_deg")?,
    );
    let truth = if close {
        [74., 9., -4.]
    } else {
        [55., 19., 4.]
    };
    if [speed, elev, az]
        .iter()
        .zip(truth)
        .any(|(x, y)| (x - y).abs() > 1.)
    {
        return Err("unexpected synthetic launch".into());
    }
    let carry = if fit.is_none() {
        if shot.get("spin_rpm").is_some() || shot.get("carry_yd").is_some() {
            return Err("expected missing spin and carry".into());
        }
        "unavailable".to_string()
    } else {
        let carry = measure("carry_yd")?;
        if measure("spin_rpm")? != 4000.
            || measure("axis_deg")? != 5.
            || (carry - 190.72).abs() >= 6.
            || (measure("side_yd")? - 19.35).abs() >= 2.
        {
            return Err("unexpected fixed-spin flight".into());
        }
        format!("{carry:.2} yd (fixed spin)")
    };
    println!("Synthetic {} + still control passed. {speed:.2} m/s, {elev:.2}° up, {az:+.2}° azimuth, carry {carry}",if close{"close"}else{"lead"});
    Ok(())
}
pub fn check(binary: &Path) -> Result<()> {
    audit(binary, false, None)?;
    audit(binary, true, None)?;
    let folder = Tools::scratch()?;
    let path = folder.path("StrikeFit.json");
    let fit = json!({"version":1,"branches":[{"count":9,"rpm":[4000,0,0,0,0,0,0,0,0],"axis":[5,0,0,0,0,0,0,0,0]}],"scaleWeights":[],"clubWeights":{}});
    data::write_new(&path, &fit)?;
    audit(binary, false, Some(&path))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fixed_camera_controls_follow_binary_contract() {
        for close in [false, true] {
            let bytes = controls(close);
            let header = if close { 56 } else { 48 };
            let mid = bytes.len() / 2;
            assert_eq!(mid, header + 45 * SIZE);
            assert_eq!(&bytes[..header + SIZE], &bytes[mid..mid + header + SIZE]);
            assert_eq!(&bytes[header..header + SIZE], &bytes[bytes.len() - SIZE..]);
            assert_ne!(
                &bytes[header..header + SIZE],
                &bytes[header + 23 * SIZE..header + 24 * SIZE]
            );
        }
    }
}

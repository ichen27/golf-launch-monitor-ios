//! Review-only captures. A detector may read the NPZ alone. The camera and
//! frame targets stay in a separate, independently hashed sidecar.
use crate::camera::{target, Camera, Exposure};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Cursor, Write};
use std::path::Path;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

pub(crate) const COUNT: usize = 37;
pub(crate) const WIDTH: usize = 960;
pub(crate) const HEIGHT: usize = 540;
pub(crate) const HZ: f64 = 240.0;
pub(crate) const IMPACT: usize = 12;
pub(crate) const SCHEMA: &str = "dimple-lead-physics-review-v1";

pub(crate) fn identifier(field: &Value) -> Result<&str, String> {
    let id = field.as_str().ok_or("missing capture ID")?;
    if !id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    {
        return Err("unsafe capture ID".into());
    }
    Ok(id)
}

pub(crate) fn check_split(motion: &str, split: &Value) -> Result<(), String> {
    let split = split.as_str().ok_or("missing split")?;
    if !matches!(split, "train" | "dev" | "test") {
        return Err("unsupported split".into());
    }
    // Historical bag motions have a fixed split even across venue variants.
    if let Some((number, index)) = motion.strip_prefix('s').and_then(|s| s.split_once('_')) {
        if !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
            let expected = match index {
                "0" | "1" => "train",
                "2" => "dev",
                "3" => "test",
                _ => return Err("unknown bag motion".into()),
            };
            if split != expected {
                return Err("source motion crossed splits".into());
            }
        }
    }
    Ok(())
}

fn check_frames(scene: &Value) -> Result<(bool, f64), String> {
    validate(scene, true)
}

/// The original pilot used finite exposures and fractional trigger phase.
/// The current Storm writer still requires an instantaneous, centered clock.
pub(crate) fn review_frames(scene: &Value) -> Result<(bool, f64), String> {
    validate(scene, false)
}

fn validate(scene: &Value, instantaneous: bool) -> Result<(bool, f64), String> {
    let cam = Camera::new(&scene["camera"])?;
    if scene["camera"]["world_axes"] != json!(["forward_m", "right_m", "up_m"]) {
        return Err("unexpected Lead axes or field of view".into());
    }
    let frames = scene["frames"]
        .as_array()
        .filter(|s| s.len() == COUNT)
        .ok_or("expected 37 frames")?;
    let hit = frames[0]["hit"].as_bool().ok_or("missing shot state")?;
    let wall = &frames[0]["first_contact_s"];
    let readout = frames[0]["readout_s"].as_f64().ok_or("missing readout")?;
    let exposure = frames[0]["exposure_s"].as_f64().ok_or("missing exposure")?;
    let times = frames
        .iter()
        .map(|f| crate::camera::number(&f["time_s"]))
        .collect::<Result<Vec<_>, _>>()?;
    Exposure {
        readout_s: readout,
        exposure_s: exposure,
        hit,
        first_contact_s: serde_json::from_value(wall.clone())
            .map_err(|_| "invalid first contact")?,
    }
    .validate(&times)?;
    if instantaneous && (readout != 0. || exposure != 0.) {
        return Err("expected instantaneous Storm capture".into());
    }
    for (i, (f, &t)) in frames.iter().zip(&times).enumerate() {
        let tick = i as i64 - IMPACT as i64;
        if f["tick"] != tick
            || (instantaneous && (t - tick as f64 / HZ).abs() > 1e-10)
            || f["exposure_s"].as_f64() != Some(exposure)
            || f["readout_s"].as_f64() != Some(readout)
            || f["hit"] != hit
            || f.get("first_contact_s") != Some(wall)
        {
            return Err("expected consecutive consistent 240 Hz exposures".into());
        }
        for (name, n) in [("ball", 3), ("club", 2)] {
            let field = |suffix: &str| {
                f.get(format!("{name}_{suffix}"))
                    .ok_or("missing landmark field")
            };
            let xyz = field("m")?
                .as_array()
                .filter(|p| p.len() == 3)
                .ok_or("invalid landmark position")?;
            let mut pos = [0.; 3];
            for (v, x) in pos.iter_mut().zip(xyz) {
                *v = x.as_f64().ok_or("expected finite world position")?;
            }
            let projection = cam.project(pos);
            let mid =
                t + readout * (((projection[1] + 0.5) / cam.height as f64).clamp(0., 1.) - 0.5);
            let px = field("px")?
                .as_array()
                .filter(|p| p.len() == n)
                .ok_or("invalid landmark pixels")?;
            if !px
                .iter()
                .zip(projection)
                .all(|(q, e)| q.as_f64().is_some_and(|x| (x - e).abs() <= 1e-5))
                || !field("row_s")?
                    .as_f64()
                    .is_some_and(|v| (mid - v).abs() <= 1e-9)
            {
                return Err("landmark projection or clock mismatch".into());
            }
            let inside = (-0.5..cam.width as f64 - 0.5).contains(&projection[0])
                && (-0.5..cam.height as f64 - 0.5).contains(&projection[1]);
            let visible = field("visible")?;
            if field("in_frame")? != inside
                || !(visible.is_boolean() || visible.is_null())
                || (!inside && visible != false)
                || field("target")? != target(f, name)
            {
                return Err("inconsistent visibility or target".into());
            }
        }
    }
    Ok((hit, -times[IMPACT] * HZ))
}

pub(crate) fn npz(luma: &[u8]) -> Result<Vec<u8>, String> {
    write_npz(luma, WIDTH, HEIGHT)
}
pub(crate) fn write_npz(luma: &[u8], width: usize, height: usize) -> Result<Vec<u8>, String> {
    if luma.len() != COUNT * width * height {
        return Err(format!(
            "expected {COUNT} full-range {width} × {height} luma frames"
        ));
    }
    let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(1));
    archive
        .start_file("frames.npy", options)
        .map_err(|e| e.to_string())?;
    // NPY 1.0, little-endian header length, ASCII dictionary, newline padded
    // to a 64-byte boundary. Pixels follow immediately, with x varying fastest.
    let dict = format!(
        "{{'descr': '|u1', 'fortran_order': False, 'shape': ({COUNT}, {height}, {width}), }}"
    );
    let size = (10 + dict.len() + 1).next_multiple_of(64);
    let mut header = Vec::from(*b"\x93NUMPY\x01\x00");
    header.extend_from_slice(&((size - 10) as u16).to_le_bytes());
    header.extend_from_slice(dict.as_bytes());
    header.resize(size - 1, b' ');
    header.push(b'\n');
    archive
        .write_all(&header)
        .and_then(|_| archive.write_all(luma))
        .map_err(|e| e.to_string())?;
    Ok(archive.finish().map_err(|e| e.to_string())?.into_inner())
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Write a fresh, self-contained review directory. The manifest is written last
/// so a partial capture can never be mistaken for a complete one.
pub fn write_clip(root: &Path, scene: &Value, luma: &[u8]) -> Result<(), String> {
    write_review(
        root,
        scene,
        luma,
        "Storm instantaneous",
        check_frames(scene)?,
    )
}

pub(crate) fn write_review<T: serde::Serialize + ?Sized>(
    root: &Path,
    scene: &Value,
    luma: &[u8],
    renderer: &T,
    (hit, tick): (bool, f64),
) -> Result<(), String> {
    let id = identifier(&scene["clip_id"])?;
    let motion = identifier(&scene["motion_id"])?;
    check_split(motion, &scene["split"])?;
    let diagnostic = scene["diagnostic"]
        .as_bool()
        .ok_or("missing diagnostic flag")?
        || id.contains("-Home-");
    let directory = root.join(id);
    if directory.exists() {
        return Err("capture already exists".into());
    }
    let cam = Camera::new(&scene["camera"])?;
    let pixels = write_npz(luma, cam.width, cam.height)?;
    let schema = if scene["camera"]["lens"] == "main" {
        "dimple-lead-main-review-v1"
    } else {
        SCHEMA
    };
    let labels = serde_json::to_vec(&json!({"camera":scene["camera"],"frames":scene["frames"]}))
        .map_err(|e| e.to_string())?;
    let manifest = json!({
        "schema":schema, "review_only":true, "renderer":renderer,
        "clip_id":id,"motion_id":motion,"split":scene["split"],"diagnostic":diagnostic,
        "clock_hz":240,"impact_s":hit.then_some(0.),"impact_tick":hit.then_some(tick),
        "pixels_sha256":digest(&pixels),"targets_sha256":digest(&labels),
    });
    fs::create_dir_all(root)
        .and_then(|_| fs::create_dir(&directory))
        .and_then(|_| fs::write(directory.join("pixels.npz"), pixels))
        .and_then(|_| fs::write(directory.join("targets.json"), labels))
        .and_then(|_| fs::write(directory.join("manifest.json"), manifest.to_string()))
        .map_err(|e| format!("writing {id}: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use zip::ZipArchive;

    fn scene() -> Value {
        let camera = json!({
            "view":"lead","landscape":true,"lens":"ultraWide","sensor_size":[1920,1080],
            "clock_hz":240,"width":960,"height":540,"cx":479.5,"cy":269.5,
            "focal":360.38961669234845,"horizontal_fov_deg":106.20069885253906,
            "eye":[1.,1.,1.],"matrix":[[1.,0.,0.],[0.,-1.,0.],[0.,0.,-1.]],
            "world_axes":["forward_m","right_m","up_m"]
        });
        let frames:Vec<_> = (-12..=24).map(|tick| {
            let t = tick as f64 / HZ;
            json!({
                "tick":tick,"time_s":t,"exposure_s":0.,"readout_s":0.,"hit":true,"first_contact_s":null,
                "club_m":[1.,1.,0.],"club_px":[479.5,269.5],"club_row_s":t,"club_in_frame":true,
                "club_visible":null,"club_target":false,"ball_m":[1.,1.,0.],"ball_row_s":t,
                "ball_px":[479.5,269.5,0.04267 * 360.38961669234845],"ball_in_frame":true,
                "ball_visible":null,"ball_target":false
            })
        }).collect();
        json!({"clip_id":"sample","motion_id":"s00_2","diagnostic":false,
            "split":"dev","camera":camera,"frames":frames})
    }

    fn uncompressed(blob: Vec<u8>) -> Vec<u8> {
        let mut archive = ZipArchive::new(Cursor::new(blob)).unwrap();
        assert_eq!(archive.len(), 1);
        let mut file = archive.by_name("frames.npy").unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        bytes
    }

    #[test]
    fn preserves_row_order_separate_labels_and_hashes() {
        let root = std::env::temp_dir().join(format!(
            "lead-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let mut pixels = vec![0; COUNT * HEIGHT * WIDTH];
        pixels[0] = 1;
        pixels[HEIGHT * WIDTH + 3] = 2;
        *pixels.last_mut().unwrap() = 255;
        let scene = scene();
        write_clip(&root, &scene, &pixels).unwrap();
        assert!(write_clip(&root, &scene, &pixels).is_err());
        let dir = root.join("sample");
        let record: Value =
            serde_json::from_slice(&fs::read(dir.join("manifest.json")).unwrap()).unwrap();
        let labels = fs::read(dir.join("targets.json")).unwrap();
        let image = fs::read(dir.join("pixels.npz")).unwrap();
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(record["review_only"], true);
        assert_eq!(record["split"], "dev");
        assert_eq!(record["targets_sha256"], digest(&labels));
        assert_eq!(record["pixels_sha256"], digest(&image));
        assert_eq!(
            serde_json::from_slice::<Value>(&labels).unwrap()["frames"],
            scene["frames"]
        );
        let bytes = uncompressed(image);
        assert_eq!(&bytes[..10], b"\x93NUMPY\x01\x00\x76\x00");
        assert_eq!(
            std::str::from_utf8(&bytes[10..128]).unwrap().trim(),
            "{'descr': '|u1', 'fortran_order': False, 'shape': (37, 540, 960), }"
        );
        assert_eq!(bytes[127], b'\n');
        assert!(bytes[128..] == pixels);
    }

    #[test]
    fn rejects_invalid_labels_and_source_leakage() {
        assert!(npz(&[]).is_err());
        assert!(identifier(&json!("../other")).is_err());
        assert!(check_split("s00_3", &json!("dev")).is_err());
        assert!(check_split("s06_0", &json!("train")).is_ok());
        for (key, value) in [
            ("club_target", json!(true)),
            ("ball_row_s", json!(1.)),
            ("ball_px", json!([1., 2., 3.])),
            ("exposure_s", json!(0.001)),
            ("tick", json!(9)),
        ] {
            let mut s = scene();
            s["frames"][4][key] = value;
            assert!(check_frames(&s).is_err());
        }
    }

    #[test]
    fn pilot_phase_and_rolling_shutter_are_checked_without_relaxing_the_writer() {
        let mut pilot = scene();
        let readout = 0.003;
        let row = 0.25;
        for f in pilot["frames"].as_array_mut().unwrap() {
            let t = f["time_s"].as_f64().unwrap() - 0.25 / HZ;
            f["time_s"] = json!(t);
            f["exposure_s"] = json!(0.0008);
            f["readout_s"] = json!(readout);
            // The projection moves from the mid-line to the quarter sensor row.
            let dy = (269.5 - (row * HEIGHT as f64 - 0.5)) / 360.38961669234845;
            for name in ["ball", "club"] {
                f[format!("{name}_m")][1] = json!(1. - dy);
                f[format!("{name}_px")][1] = json!(row * HEIGHT as f64 - 0.5);
                f[format!("{name}_row_s")] = json!(t + readout * (row - 0.5));
            }
        }
        assert!(check_frames(&pilot).is_err());
        assert_eq!(review_frames(&pilot).unwrap(), (true, 0.25));
        for (key, value) in [
            ("club_row_s", json!(0.)),
            ("readout_s", json!(0.01)),
            ("time_s", json!(0.01)),
            ("ball_target", json!(true)),
        ] {
            let mut changed = pilot.clone();
            changed["frames"][8][key] = value;
            assert!(review_frames(&changed).is_err());
        }
    }

    #[test]
    #[ignore = "requires private v1 pilot pixels under LEAD_RUNS"]
    fn pilot_format() {
        let root = std::path::PathBuf::from(std::env::var_os("LEAD_RUNS").expect("set LEAD_RUNS"));
        let pilot = root.join("lead-pixels-01/clips");
        let dir = fs::read_dir(pilot)
            .unwrap()
            .map(|p| p.unwrap().path())
            .find(|p| {
                p.is_dir() && p.join("manifest.json").is_file() && {
                    let m: Value =
                        serde_json::from_slice(&fs::read(p.join("manifest.json")).unwrap())
                            .unwrap();
                    m["split"] == "train"
                }
            })
            .unwrap();
        let original = uncompressed(fs::read(dir.join("pixels.npz")).unwrap());
        let encoded = npz(&original[128..]).unwrap();
        assert!(uncompressed(encoded) == original);
    }
}

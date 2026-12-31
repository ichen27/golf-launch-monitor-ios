//! Native Fairway camera windows and separate score labels for one
//! development swing. Never fit a model using this replay.
use super::{
    check, media::Frame, point, positions, read, view_size, Path, Result, Value, IMPACT, RADIUS, V,
    VIEWS,
};
use serde_json::json;
use std::{collections::BTreeMap, fs, path::PathBuf};

pub const START: usize = 322;
pub const COUNT: usize = 27;
pub struct View {
    pub camera: Value,
    pub ticks: [i32; COUNT],
    /// Consecutive 960 x 540 native greyscale observations.
    pub luma: Vec<u8>,
}
pub struct Reference {
    pub views: BTreeMap<String, View>,
    pub positions_m: [V; COUNT],
    pub velocity_mps: V,
}

fn local(path: &Path) -> Result<PathBuf> {
    let absolute = std::path::absolute(path).map_err(|e| e.to_string())?;
    if absolute.canonicalize().as_ref().ok() != Some(&absolute) {
        return Err("expected a direct reference path".into());
    }
    Ok(absolute)
}

fn native(view: &str, mut camera: Value) -> Result<Value> {
    let [width, height] = view_size(view)?;
    if camera["width"] != width || camera["height"] != height {
        return Err("unexpected camera orientation".into());
    }
    if view == "Behind" {
        let [right, up, forward] =
            serde_json::from_value::<[[f64; 3]; 3]>(camera["matrix"].clone())
                .map_err(|e| e.to_string())?;
        camera["width"] = json!(960);
        camera["height"] = json!(540);
        camera["matrix"] = json!([up.map(|x| -x), right, forward]);
    }
    Ok(camera)
}

fn image(frame: &Frame, view: &str) -> Result<Vec<u8>> {
    if frame.size() != view_size(view)? {
        return Err("wrong reference raster".into());
    }
    let mut native = vec![0; frame.pixels.len()];
    for (i, &[r, g, b]) in frame.pixels.iter().enumerate() {
        let k = if view == "Behind" {
            (539 - i % 540) * 960 + i / 540
        } else {
            i
        };
        // Direct PNG grayscale conversion uses fixed point luminance.
        native[k] =
            ((9798 * u32::from(r) + 19235 * u32::from(g) + 3735 * u32::from(b)) >> 15) as u8;
    }
    Ok(native)
}

fn truth(arc: &Value) -> Result<([V; COUNT], V)> {
    if arc["fps"] != 240
        || arc["impact"] != IMPACT
        || arc["position_axes"] != json!(["forward", "right", "up"])
    {
        return Err("unexpected reference axes or timing".into());
    }
    let p = positions(arc)?;
    let offsets = p
        .get(START..START + COUNT)
        .ok_or("truncated reference motion")?;
    let velocity = point(&arc["velocity_mps"])?;
    Ok((
        std::array::from_fn(|i| offsets[i] + RADIUS * V::Z),
        V::new(velocity.x, velocity.z, velocity.y),
    ))
}

fn audit(frames: &Path) -> Result<()> {
    let dir = local(&frames.join("divot"))?;
    local(&dir.join("complete.json"))?;
    let mut files = Vec::new();
    crate::package::files_under(&dir, &mut files, true)?;
    for path in files
        .iter()
        .filter(|p| p.extension().is_some_and(|s| s == "png"))
    {
        let meta = fs::metadata(path).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if meta.nlink() != 1 {
                return Err("expected individual reference files".into());
            }
        }
        if !meta.is_file() {
            return Err("missing reference image".into());
        }
    }
    check::capture(frames, "divot", &Value::Null)
}

pub fn reference(root: &Path, frames: &Path) -> Result<Reference> {
    let root = local(root)?;
    check::preflight(&root)?;
    let source = local(frames)?;
    audit(&source)?;
    let cameras = read(&root.join("venues.json"))?;
    let (positions_m, velocity_mps) = truth(&read(&root.join("physics.json"))?)?;
    let ticks = std::array::from_fn(|i| (START + i) as i32 - IMPACT as i32);
    let mut views = BTreeMap::new();
    for name in VIEWS {
        let mut luma = Vec::with_capacity(COUNT * 960 * 540);
        let folder = source.join("divot").join(format!("Fairway-{name}"));
        for tick in START..START + COUNT {
            let frame = Frame::read(&folder.join(check::frame_name(tick as f64)))?;
            luma.extend(image(&frame, name)?);
        }
        let key = name.to_ascii_lowercase();
        let camera = native(name, cameras["cameras"][&key].clone())?;
        views.insert(
            key,
            View {
                camera,
                ticks,
                luma,
            },
        );
    }
    Ok(Reference {
        views,
        positions_m,
        velocity_mps,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_rotation_and_reference_velocity() {
        let c = native(
            "Behind",
            json!({"width":540,"height":960,"matrix":[[1.,0.,0.],[0.,1.,0.],[0.,0.,1.]]}),
        )
        .unwrap();
        assert_eq!(
            c["matrix"],
            json!([[0., -1., 0.], [1., 0., 0.], [0., 0., 1.]])
        );
        assert!(native("Behind", c.clone()).is_err());
        assert_eq!(native("Lead", c.clone()).unwrap(), c);
        let mut portrait = Frame::blank([540, 960], [0; 3]);
        portrait.pixels[380 * 540 + 54] = [171; 3];
        assert_eq!(
            image(&portrait, "Behind").unwrap()[(539 - 54) * 960 + 380],
            171
        );
        let mut positions = vec![[0.; 3]; 325];
        positions.extend([[1., -0.1, 0.3]; 24]);
        let (p, v) = truth(
            &json!({"fps":240,"impact":324,"position_axes":["forward","right","up"],
            "velocity_mps":[40,13,-1],"positions_m":positions}),
        )
        .unwrap();
        assert_eq!(v, V::new(40., -1., 13.));
        assert_eq!(p[2], V::Z * RADIUS);
        assert_eq!(p[3], V::new(1., -0.1, 0.3 + RADIUS));
    }

    #[cfg(unix)]
    #[test]
    fn reject_indirect_roots_and_files() -> std::io::Result<()> {
        let base = std::env::temp_dir()
            .canonicalize()?
            .join(format!("venue-reference-{}", std::process::id()));
        fs::create_dir(&base)?;
        fs::create_dir(base.join("divot"))?;
        std::os::unix::fs::symlink(base.join("divot"), base.join("alias"))?;
        assert!(local(&base.join("alias")).is_err());
        let path = base.join("divot/322.png");
        fs::write(&path, b"raw")?;
        let hash = || crate::package::fingerprint(&base, vec![path.clone()]);
        let expected = hash().unwrap();
        fs::write(&path, b"review")?;
        assert_ne!(expected, hash().unwrap());
        fs::rename(&path, base.join("real.png"))?;
        std::os::unix::fs::symlink(base.join("real.png"), &path)?;
        assert!(hash().is_err());
        fs::remove_dir_all(base)
    }

    #[test]
    #[ignore = "requires the original divot capture, LEAD_ROOM_FRAMES and LEAD_PACKAGE"]
    fn native_paths_match_usd() -> Result<()> {
        let root = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap()).join("Release");
        let frames = PathBuf::from(std::env::var_os("LEAD_ROOM_FRAMES").unwrap());
        let data = reference(&root, &frames)?;
        let stage = super::super::Stage::open(&root, "Fairway")?;
        for (name, count) in [("Behind", 24), ("Trail", 24), ("Lead", 8)] {
            let view = &data.views[&name.to_ascii_lowercase()];
            assert_eq!(view.luma.len(), COUNT * 960 * 540);
            let cam = &view.camera;
            let eye = point(&cam["eye"])?;
            let axis = serde_json::from_value::<[[f64; 3]; 3]>(cam["matrix"].clone())
                .unwrap()
                .map(V::from_array);
            let focal = cam["focal"].as_f64().unwrap();
            let mut seen = 0;
            for (i, &p) in data.positions_m.iter().enumerate() {
                let tick = START + i;
                assert_eq!(view.ticks[i], tick as i32 - 324);
                let world = stage.ball(tick as f64)?;
                let relative = (world - stage.origin) * V::new(1., -1., 1.) + RADIUS * V::Z;
                assert!(p.distance(relative) < 1e-9);
                let projection = stage.camera(name)?.project(world);
                if tick > IMPACT && projection.inside {
                    seen += 1;
                }
                let [a, b, c] = axis.map(|r| r.dot(p - eye));
                let projected = if name == "Behind" {
                    [projection.pixel.y, 539. - projection.pixel.x]
                } else {
                    projection.pixel.to_array()
                };
                for (x, y) in [479.5 + focal * a / c, 269.5 - focal * b / c]
                    .into_iter()
                    .zip(projected)
                {
                    assert!((x - y).abs() < 1e-5, "{name} {tick} {x} vs {y}");
                }
            }
            assert_eq!(seen, count);
        }
        Ok(())
    }
}

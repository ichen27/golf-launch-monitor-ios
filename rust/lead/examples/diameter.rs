//! Measure the stationary ball independently of the downstream flight fit.
//! Input address and reported diameters use 960×540 pixel centers. The crop
//! and edge search use the original 1920×1080 luma samples, never a JPEG.
use glam::{DVec2, DVec3};
use lead::rest_main::outline::{Shape, LEGACY};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs, io::Write, path::Path, process::Command};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const WIDTH: usize = 80;
const SIZE: usize = WIDTH * WIDTH;
const COUNT: usize = 9;

#[derive(Deserialize)]
struct Setup {
    focal: f64,
    up: [f64; 3],
    rest: [f64; 3],
    height: f64,
}
#[derive(Deserialize)]
struct Record {
    id: String,
    rest: [f64; 3],
    setup: Setup,
}

fn crop(file: &Path, corner: DVec2) -> Result<Vec<f64>> {
    let filter = format!(
        "crop={WIDTH}:{WIDTH}:{}:{},extractplanes=y",
        corner.x as usize, corner.y as usize
    );
    let output = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-nostdin",
            "-xerror",
            "-noautorotate",
            "-threads",
            "1",
            "-i",
        ])
        .arg(file)
        .args([
            "-map",
            "0:v:0",
            "-filter_threads",
            "1",
            "-vf",
            &filter,
            "-frames:v",
            &COUNT.to_string(),
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "-",
        ])
        .output()?;
    if !output.status.success() || output.stdout.len() != SIZE * COUNT {
        return Err(format!(
            "invalid address crop: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    // First nine frames cover about 38 ms, several hundred ms before impact.
    Ok((0..SIZE)
        .map(|i| {
            let mut values: [u8; COUNT] = std::array::from_fn(|t| output.stdout[t * SIZE + i]);
            values.sort_unstable();
            f64::from(values[COUNT / 2])
        })
        .collect())
}
// For a pinhole camera the tangent ellipse's minor diameter d and the
// optical-axis depth Z satisfy d=2fR/sqrt(Z²-R²). The center of its silhouette
// lies slightly farther from the principal point than the ball center.
fn height(shape: &Shape, corner: DVec2, setup: &Setup) -> (f64, DVec2) {
    let f = setup.focal;
    let d = shape.minor / 2.;
    let k = 1. + (d / (2. * f)).powi(2);
    let z = f * 0.04267 / d * k.sqrt();
    let principal = DVec2::new(479.5, 269.5);
    let radial = ((shape.center + corner - DVec2::splat(0.5)) / 2. - principal) / k;
    let point = DVec3::new(radial.x / f, -radial.y / f, 1.) * z;
    let up = DVec3::from_array(setup.up);
    // Preserve just the original ball-center elevation (radius + assumed
    // tee gap), then re-estimate height from the independent silhouette.
    let lift = setup.height + up.dot(DVec3::from_array(setup.rest));
    (lift - up.dot(point), principal + radial)
}

fn observe(root: &Path, record: &Record) -> Result<Value> {
    let [x, y, d] = record.rest;
    if !(30.0..930.).contains(&x)
        || !(30.0..510.).contains(&y)
        || !(10.0..=19.).contains(&d)
        || !(300.0..=500.).contains(&record.setup.focal)
    {
        return Err("invalid Lead address".into());
    }
    let address = DVec2::new(x, y);
    let corner = address.floor() * 2. - DVec2::splat(WIDTH as f64 / 2.);
    let seed = address * 2. + DVec2::splat(0.5) - corner;
    let tile = crop(
        &root.join("windows").join(format!("{}.mov", record.id)),
        corner,
    )?;
    let radial = address - DVec2::new(479.5, 269.5);
    let ratio = 1f64.hypot(radial.length() / record.setup.focal);
    if d * ratio + 8. >= (WIDTH as f64 - 1. - seed.max_element()).min(seed.min_element()) {
        return Err("silhouette search would leave the image patch".into());
    }
    let run = |span| {
        LEGACY.measure(
            &tile,
            seed,
            d,
            radial.try_normalize().unwrap_or(DVec2::X),
            ratio,
            span,
        )
    };
    let Some((shape, sphere)) = run(1.4) else {
        return Ok(json!({"quality":0.,"archived":d}));
    };
    let center = (shape.center + corner - DVec2::splat(0.5)) / 2.;
    let (height_m, sphere_center) = height(&sphere, corner, &record.setup);
    // The tee or the turf can occlude the bottom of the ball. Omit the
    // lower 120° sector in a separate sensitivity check.
    let axis = radial.try_normalize().unwrap_or(DVec2::X);
    let u = DVec3::from_array(record.setup.up);
    let down = (DVec2::new(-u.x, u.y) + radial * u.z / record.setup.focal).normalize_or_zero();
    let rim: Vec<_> = LEGACY
        .edges(&tile, seed, d, axis, ratio, 1.4)
        .into_iter()
        .filter(|e| (e.p - seed).normalize().dot(down) < 0.5)
        .collect();
    let upper = LEGACY.fit(&rim, seed, d, axis, ratio, false);
    let arc_height = upper.as_ref().map(|s| height(s, corner, &record.setup).0);
    let narrow = run(0.9).map(|(p, _)| p.minor / 2.);
    let wide = run(2.1).map(|(p, _)| p.minor / 2.);
    Ok(
        json!({"x":center.x,"y":center.y,"minor":shape.minor/2.,"major":shape.major/2.,
        "archived":d,"quality":shape.quality,"inlier_rms_px":shape.rms/2.,"sphere_minor":sphere.minor/2.,
        "pinhole_aspect":ratio,"depth_ratio":2.*d/shape.minor,"narrow":narrow,"wide":wide,
        "sphere_height_m":height_m,"arc_height_m":arc_height,"sphere_x":sphere_center.x,
        "sphere_y":sphere_center.y,"sphere_quality":sphere.quality,
        "sphere_rms_px":sphere.rms/2.,"arc_minor":upper.map(|s|s.minor/2.)}),
    )
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [root, output] = args.as_slice() else {
        return Err("expected FIELD NEW_DIAMETERS.json".into());
    };
    let root = Path::new(root);
    let camera_bytes = fs::read(root.join("methods/input.json"))?;
    if format!("{:x}", Sha256::digest(&camera_bytes))
        != "0f84aaca37c9943ba4eff3927ae88d12847c905ae0ea16be66abd06c5f3509c5"
    {
        return Err("unexpected archive calibration".into());
    }
    let records: Vec<Record> = serde_json::from_slice(&camera_bytes)?;
    let ids = lead::field::ids(root)?;
    let manifest = fs::read_to_string(root.join("window-sha256.txt"))?;
    let hashes: BTreeMap<_, _> = manifest
        .lines()
        .filter_map(|s| s.split_once("  ").map(|(hash, name)| (name, hash)))
        .collect();
    if !records.iter().map(|r| &r.id).eq(ids.iter()) {
        return Err("missing, duplicate or unordered camera records".into());
    }
    let mut result = BTreeMap::new();
    for r in &records {
        let name = format!("windows/{}.mov", r.id);
        let hash = format!("{:x}", Sha256::digest(fs::read(root.join(&name))?));
        if hashes.get(name.as_str()) != Some(&hash.as_str()) {
            return Err(format!("unexpected camera movie {}", r.id).into());
        }
        result.insert(&r.id, observe(root, r)?);
    }
    fs::File::create_new(output)?.write_all(&serde_json::to_vec_pretty(&result)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recover_off_axis_height_with_tee() {
        let r: f64 = 0.04267 / 2.;
        let f: f64 = 360.;
        let position = DVec3::new(-0.62, -0.22, 1.05);
        let up = DVec3::new(0.08, 0.75, -0.66).normalize();
        let lift = r + 0.035;
        let h = lift - up.dot(position);
        let prior = Setup {
            focal: f,
            up: up.to_array(),
            rest: (position * 1.1).to_array(),
            height: lift - up.dot(position * 1.1),
        };
        let pp = DVec2::new(479.5, 269.5);
        let center = pp + DVec2::new(position.x, -position.y) * f / position.z;
        let k = 1. - (r / position.z).powi(2);
        let ellipse_center = pp + (center - pp) / k;
        let minor = 2. * r * f / (position.z.powi(2) - r * r).sqrt();
        let shape = Shape {
            center: ellipse_center * 2. + DVec2::splat(0.5),
            minor: minor * 2.,
            major: minor * 2. * (1. + (center - pp).length_squared() / f.powi(2) / k).sqrt(),
            quality: 1.,
            rms: 0.,
        };
        let (estimate, projected) = height(&shape, DVec2::ZERO, &prior);
        assert!((estimate - h).abs() < 1e-10);
        assert!(center.distance(projected) < 1e-10);
    }

    #[test]
    fn subpixel_outline_and_partial_occlusion() {
        let seed = DVec2::splat(40.);
        let center = seed + DVec2::new(0.86, -1.15);
        let axis = DVec2::new(-0.8, 0.6);
        let minor = 30.5;
        let ratio = 1.17;
        let tile: Vec<f64> = (0..SIZE)
            .map(|i| {
                let q = DVec2::new((i % WIDTH) as f64, (i / WIDTH) as f64) - center;
                let r = (q.dot(axis) / ratio).hypot(axis.perp_dot(q));
                if q.y > 0. && q.y > 2. * q.x.abs() {
                    return 125.;
                }
                90. + 125. / (1. + ((r - minor / 2.) / 0.7).exp())
            })
            .collect();
        let (shape, sphere) = LEGACY.measure(&tile, seed, 14., axis, ratio, 1.4).unwrap();
        assert!(shape.center.distance(center) < 0.15);
        assert!((shape.minor - minor).abs() < 0.25);
        assert!((shape.major - minor * ratio).abs() < 0.25);
        assert!((sphere.minor - minor).abs() < 0.25);
        assert!(shape.quality > 0.7 && shape.quality < 0.95);
    }
    #[test]
    fn uniform_luma_cannot_calibrate() {
        assert!(LEGACY
            .measure(&vec![80.; SIZE], DVec2::splat(40.), 15., DVec2::X, 1.1, 1.4)
            .is_none());
    }
}

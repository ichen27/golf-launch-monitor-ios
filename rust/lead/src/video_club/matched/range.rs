//! Five lighting conditions and four shutter settings share one underlying
//! 240 Hz shot. The displayed overview is excluded from measurement.
use super::camera::Camera;
use super::*;
use crate::venue::{
    media::Frame,
    omni_stage::phone::{self, Profile},
};
pub const LIGHTS: [&str; 5] = ["sun", "morning", "overcast", "backlit", "shade"];
pub const MODES: [&str; 4] = ["baseline", "short", "long", "rolling"];
const SIZE: [usize; 2] = [960, 540];
pub fn plan_for(source: &Value) -> Result<Value> {
    let c = &source["camera"];
    let p = &source["phone"];
    let lens = Camera::read(c)?;
    let exposure = number(&p["exposure_s"])?;
    if lens.size != SIZE
        || number(&p["fps"])? != 240.
        || lens.eye.z <= 0.
        || lens.focal >= 1e5
        || (lens.focal - number(&p["focal_px"])?).abs() > 1e-8 + 1e-5 * lens.focal
        || exposure <= 0.
        || 2. * exposure > 1. / 240.
    {
        return Err("expected a landscape 240 Hz camera and half-resolution pinhole".into());
    }
    let mut cam = json!({});
    for key in ["width", "height", "eye", "matrix", "focal"] {
        cam[key] = c[key].clone();
    }
    let offsets: Vec<_> = crate::local::schedule(540, 2. * exposure, 0., 8)?
        .into_iter()
        .map(|b| b.offset)
        .collect();
    let lights = json!({"sun":[292,56,1300,640,5550],"morning":[221,22,1650,470,4050],"overcast":[260,58,0,1120,6900],"backlit":[93,29,1950,540,4780],"shade":[115,66,110,710,7200]});
    let mut shutter = json!({});
    for (mode, (e, r)) in MODES
        .into_iter()
        .zip([(1., 0.), (0.5, 0.), (2., 0.), (1., 1.)])
    {
        shutter[mode] = json!({"exposure_s":e*exposure,"readout_s":r*exposure});
    }
    Ok(
        json!({"camera":cam,"fps":240,"frames":25,"impact_index":12,"offsets_s":offsets,"lights":lights,"shutter":shutter}),
    )
}
pub fn requests(plan: &Value, shot: &Value, probe: bool) -> Result<Vec<(String, f64)>> {
    if plan["fps"] != 240
        || shot["fps"] != 240
        || plan["frames"] != 25
        || plan["impact_index"] != 12
    {
        return Err("expected 25 frames centred at impact".into());
    }
    let offsets = parse(&plan["offsets_s"])?;
    labels::clock(offsets)?;
    let hit = number(&shot["impact"])?;
    if probe {
        return Ok([-12, 0, 5]
            .into_iter()
            .map(|i| (format!("check-{i}"), hit + i as f64))
            .collect());
    }
    Ok((0..25)
        .flat_map(|i| {
            offsets
                .into_iter()
                .enumerate()
                .map(move |(j, t)| (format!("{i:02}-{j}"), hit + i as f64 - 12. + t * 240.))
        })
        .collect())
}
pub fn row_weights(
    offsets: [f64; 8],
    height: usize,
    exposure: f64,
    readout: f64,
) -> Result<Vec<[f64; 8]>> {
    let step = offsets[1] - offsets[0];
    if height == 0
        || !exposure.is_finite()
        || exposure <= 0.
        || !readout.is_finite()
        || step <= 0.
        || offsets
            .iter()
            .enumerate()
            .any(|(i, x)| !x.is_finite() || (*x - (i as f64 - 3.5) * step).abs() > 1e-12)
    {
        return Err("expected centered uniform sharp times".into());
    }
    (0..height)
        .map(|i| {
            let center = readout * ((i as f64 + 0.5) / height as f64 - 0.5);
            let weights = offsets.map(|v| {
                let lo = (v - 0.5 * step).max(center - 0.5 * exposure);
                let hi = (v + 0.5 * step).min(center + 0.5 * exposure);
                (hi - lo).max(0.) / exposure
            });
            if (weights.iter().sum::<f64>() - 1.).abs() > 1e-9 {
                return Err("shutter exceeds available render interval".into());
            }
            Ok(weights)
        })
        .collect()
}
pub fn verify_capture(plan: &Value, capture: &Value, light: &str) -> Result<()> {
    if capture["plan"] != *plan
        || capture["probe"] != false
        || !matches!(
            (index(&capture["width"])?, index(&capture["height"])?),
            (960, 540) | (1920, 1080)
        )
        || capture["renderer"] != "PathTracing"
    {
        return Err("expected matching full path-traced capture".into());
    }
    let rows = list(&capture["records"])?;
    let found = rows
        .iter()
        .filter(|r| r["light"] == light && r["overview"] == false)
        .map(|r| Ok((text(&r["sample"])?.to_owned(), number(&r["key"])?)))
        .collect::<Result<Vec<_>>>()?;
    if found != requests(plan, &capture["shot"], false)? {
        return Err(format!("missing or mismatched shutter samples for {light}"));
    }
    Ok(())
}
pub fn check_ball(image: &Frame, c: &Value, shot: &Value, key: f64) -> Result<f64> {
    let origin = vector(&shot["ball_m"])?.with_y(0.);
    let p = render::stage::ball_at(shot, key, Some(0.12))?.ok_or("expected visible checkpoint")?
        - origin;
    let expected = Camera::read(c)?.project(V::new(p.x, p.z, p.y))?;
    let [x, y] = expected.to_array().map(|v| v.round_ties_even() as usize);
    if image.width < 25
        || image.height < 25
        || x < 12
        || y < 12
        || x >= image.width - 12
        || y >= image.height - 12
    {
        return Err("expected an in-frame ball checkpoint".into());
    }
    let mut count = 0;
    let mut center = P::ZERO;
    for j in y - 12..=y + 12 {
        for i in x - 12..=x + 12 {
            let [r, g, b] = image.pixels[j * image.width + i];
            if r.saturating_sub(g.max(b)) > 50 {
                count += 1;
                center += P::new(i as f64, j as f64);
            }
        }
    }
    if count < 15 {
        return Err(format!("no orange ball near projected key {key}"));
    }
    let distance = (center / count as f64).distance(expected);
    if distance > 2. {
        return Err(format!(
            "ball and pose differ by {distance:0.2} px at key {key}"
        ));
    }
    Ok(distance)
}
pub fn half_size(image: &Frame) -> Result<Frame> {
    let [w, h] = image.size();
    if w == 0 || h == 0 || !w.is_multiple_of(2) || !h.is_multiple_of(2) {
        return Err("expected even raster dimensions".into());
    }
    let mut result = Frame::blank([w / 2, h / 2], [0; 3]);
    for (i, px) in result.pixels.iter_mut().enumerate() {
        let j = i / (w / 2) * w * 2 + i % (w / 2) * 2;
        *px = std::array::from_fn(|c| {
            let sum = [j, j + 1, j + w, j + w + 1]
                .into_iter()
                .map(|p| image.pixels[p][c] as u16)
                .sum::<u16>();
            ((sum + 2) / 4) as u8
        })
    }
    Ok(result)
}
pub fn acquire(plan: &Value, source: &Path, dest: &Path, light: &str) -> Result<()> {
    let c = &plan["camera"];
    let prescription = json!({"camera":c,"phone":{"exposure_s":plan["shutter"]["baseline"]["exposure_s"],"focal_px":c["focal"],"fps":240}});
    if *plan != plan_for(&prescription)? {
        return Err("plan and acquisition disagree".into());
    }
    let seed = 7620
        + LIGHTS
            .iter()
            .position(|v| *v == light)
            .ok_or("unknown daylight")? as u64;
    let capture = read(&source.join("complete.json"))?;
    verify_capture(plan, &capture, light)?;
    let shot = &capture["shot"];
    let offsets: [f64; 8] = parse(&plan["offsets_s"])?;
    let mut views = Vec::new();
    for mode in MODES {
        let timing = &plan["shutter"][mode];
        let profile = Profile {
            width: 960,
            height: 540,
            focal_px: number(&c["focal"])?,
            rgb_gain: [1.; 3],
            k1: 0.,
            blur_sigma_px: 0.38,
            exposure_s: number(&timing["exposure_s"])?,
            readout_s: number(&timing["readout_s"])?,
            ..Profile::default()
        };
        let w = row_weights(offsets, 540, profile.exposure_s, profile.readout_s)?;
        let mut camera = phone::Camera::new(profile, seed).map_err(error)?;
        for (j, bin) in camera.bins.iter_mut().enumerate() {
            bin.offset = offsets[j];
            bin.weights = w.iter().map(|row| row[j] as f32).collect();
        }
        views.push((mode, camera, Vec::new()));
    }
    for i in 0..25 {
        let mut frames = Vec::new();
        for (j, offset) in offsets.iter().enumerate() {
            let f =
                Frame::read(&source.join(light).join(format!("{i:02}-{j}.png"))).map_err(error)?;
            if f.size() != SIZE {
                return Err("expected landscape RGB".into());
            }
            if matches!(i, 0 | 17) {
                check_ball(
                    &f,
                    c,
                    shot,
                    number(&shot["impact"])? + i as f64 - 12. + 240. * offset,
                )?;
            }
            frames.push(f);
        }
        let data: Vec<_> = frames.iter().map(|f| f.pixels.as_flattened()).collect();
        for (_, view, rgb) in &mut views {
            rgb.extend(view.frame(&data).map_err(error)?)
        }
    }
    fs::create_dir_all(dest).map_err(error)?;
    for (mode, _, rgb) in views {
        let out = dest.join(format!("{light}-{mode}"));
        fs::create_dir(&out).map_err(error)?;
        let decoded = phone::h264_roundtrip(&rgb, 960, 540, 240., 16, Some(&out.join("clip.mp4")))
            .map_err(error)?;
        if decoded.len() != rgb.len()
            || decoded.chunks(960 * 540 * 3).collect::<BTreeSet<_>>().len() != 25
        {
            return Err("unexpected frame count or duplicate decoded frames".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

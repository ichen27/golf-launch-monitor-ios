//! Development-only sensor controls. Fit on 4..19 and retain 19..34 for
//! within-clip checks. Rendered high-rate files have no high-speed reference.
use super::*;
use crate::{
    impact::contact::random::Rng,
    venue::{media::Frame, omni_stage::phone::h264_roundtrip},
};
use camera::Camera;
use glam::Vec3;
use measure::WEIGHTS;
const CRF: u8 = 14;

pub(super) fn pad(style: &str) -> Result<([f64; 4], &'static [f64])> {
    Ok(match style {
        "daylight" => ([-0.62, 0.73, -0.49, 1.19], &[-0.162]),
        "overcast" => ([-0.60, 0.82, -0.37, 1.23], &[]),
        "olive" => ([-0.52, 0.69, -0.48, 1.53], &[-0.17, 0.18]),
        "dusk" => ([-0.58, 0.39, -0.40, 1.19], &[-0.075]),
        _ => return Err("unknown practice bay".into()),
    })
}
pub(super) fn codec(
    frames: &[Frame],
    fps: usize,
    quality: u8,
    out: Option<&Path>,
) -> Result<Vec<Frame>> {
    let [width, height] = frames.first().ok_or("empty codec input")?.size();
    if frames.iter().any(|f| f.size() != [width, height]) {
        return Err("mismatched frame dimensions".into());
    }
    let bytes = frames
        .iter()
        .flat_map(|f| f.pixels.as_flattened().iter().copied())
        .collect::<Vec<_>>();
    let decoded = h264_roundtrip(&bytes, width, height, fps as f64, quality, out).map_err(error)?;
    Ok(decoded
        .as_chunks::<3>()
        .0
        .chunks(width * height)
        .map(|p| Frame {
            width,
            height,
            pixels: p.to_vec(),
        })
        .collect())
}
fn sample(tile: &[f32], x: f64, y: f64) -> f32 {
    let ix = x.floor() as i64;
    let iy = y.floor() as i64;
    let (a, b) = (x - x.floor(), y - y.floor());
    let t = |u: i64, v: i64| tile[(u.rem_euclid(512) * 512 + v.rem_euclid(512)) as usize] as f64;
    let p = (1. - b) * t(ix, iy) + b * t(ix, iy + 1);
    let q = (1. - b) * t(ix + 1, iy) + b * t(ix + 1, iy + 1);
    ((1. - a) * p + a * q) as f32
}
fn texture(
    c: &Value,
    style: &str,
    seed: u64,
    bounds: Option<[f64; 4]>,
) -> Result<Option<Vec<[f32; 2]>>> {
    let ([lo, hi, left, right], _) = pad(style)?;
    let bounds = bounds.unwrap_or([lo, hi, -right, -left]);
    let [lo, hi, near, far] = bounds;
    let eye = vector(&c["eye"])?;
    let axes = M::from_cols_array_2d(&parse(&c["matrix"])?);
    let focal = number(&c["focal"])?;
    let size = [index(&c["width"])?, index(&c["height"])?];
    let [w, h] = size;
    let center = (P::new(w as f64, h as f64) - P::ONE) / 2.;
    let principal = c.get("principal").map(point).transpose()?.unwrap_or(center);
    if !principal.is_finite()
        || !axes.is_finite()
        || !(axes.transpose() * axes).abs_diff_eq(M::IDENTITY, 1e-5)
        || !eye.is_finite()
        || eye.z <= 0.
        || bounds.iter().any(|v| !v.is_finite())
        || lo >= hi
        || near >= far
        || size.contains(&0)
        || w.checked_mul(h).is_none_or(|n| n > 40_000_000)
    {
        return Err("expected bounded practice mat and above-ground camera".into());
    }
    let mut rng = Rng::new(seed);
    let mut tile = || (0..512 * 512).map(|_| rng.normal_f32()).collect::<Vec<_>>();
    let (fibres, clumps, wear) = (tile(), tile(), tile());
    let mut pixels = vec![[0.; 2]; w * h];
    let mut visible = false;
    for (i, p) in pixels.iter_mut().enumerate() {
        let uv = P::new((i % w) as f64, (i / w) as f64) + (center - principal);
        let v = axes * camera::ray(uv, size, focal)?;
        if v.z >= -1e-6 {
            continue;
        }
        let V { x, y, .. } = eye - v * (eye.z / v.z);
        let distance = (x - lo).min(hi - x).min(y - near).min(far - y);
        if distance <= 0. {
            continue;
        }
        visible = true;
        let a = sample(&fibres, x / 0.004, y / 0.003);
        let b = sample(&clumps, x / 0.016, y / 0.008);
        let c = sample(&wear, x / 0.066, y / 0.043);
        let undulation = (std::f64::consts::TAU * (y / 0.022 + f64::from(0.055 * c))).sin();
        let value = f64::from(1.35 * a + 0.54 * b + 0.25 * c) + 0.12 * undulation;
        *p = [
            value.clamp(-3.25, 3.25) as f32,
            (distance / 0.012).min(1.) as f32,
        ];
    }
    Ok(visible.then_some(pixels))
}
fn kernel(sigma: f64, r: i32) -> Vec<f64> {
    let mut v = (-r..=r)
        .map(|j| (-0.5 * (j as f64 / sigma).powi(2)).exp())
        .collect::<Vec<_>>();
    let sum = v.iter().sum::<f64>();
    for x in &mut v {
        *x /= sum
    }
    v
}
fn blur(input: &mut [Vec3], w: usize, h: usize, sigma: f64) {
    let taps = kernel(sigma, 2)
        .into_iter()
        .map(|v| v as f32)
        .collect::<Vec<_>>();
    let mut temp = vec![Vec3::ZERO; w * h];
    let reflect = |i: isize, n: usize| {
        if n == 1 {
            return 0;
        }
        let period = n * 2 - 2;
        let k = i.rem_euclid(period as isize) as usize;
        k.min(period - k)
    };
    for axis in 0..2 {
        for (i, p) in temp.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let value = |offset: isize| {
                if axis == 0 {
                    input[y * w + reflect(x as isize + offset, w)]
                } else {
                    input[reflect(y as isize + offset, h) * w + x]
                }
            };
            *p = value(0) * taps[2]
                + (value(-1) + value(1)) * taps[1]
                + (value(-2) + value(2)) * taps[0]
        }
        input.copy_from_slice(&temp);
    }
}
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Profile {
    pub mat_rgb: [f64; 3],
    pub adjust_rgb: [f64; 3],
    pub contrast: f64,
    pub noise: f64,
    pub sigma: f64,
}
fn sensor(
    frames: &[Frame],
    texture: Option<&[[f32; 2]]>,
    profile: &Profile,
    seed: u64,
) -> Result<Vec<Frame>> {
    let rgb = V::from_array(profile.mat_rgb).as_vec3();
    let shift = V::from_array(profile.adjust_rgb).as_vec3();
    if !rgb.is_finite()
        || rgb.min_element() < 0.
        || rgb.max_element() > 255.
        || !shift.is_finite()
        || shift.abs().max_element() > 20.
        || !(0.0..=32.).contains(&profile.contrast)
        || !(0.0..=6.).contains(&profile.noise)
        || !(0.1..=1.4).contains(&profile.sigma)
    {
        return Err("invalid response profile".into());
    }
    let mut rng = Rng::new(seed);
    let luma = rgb.as_dvec3().dot(V::from_array(WEIGHTS)).max(50.) as f32;
    let mut out = vec![];
    for frame in frames {
        let mut image = frame
            .pixels
            .iter()
            .map(|p| Vec3::from_array(p.map(f32::from)))
            .collect::<Vec<_>>();
        if let Some(map) = texture {
            if map.len() != image.len() {
                return Err("surface map size mismatch".into());
            }
            for (p, &[field, alpha]) in image.iter_mut().zip(map) {
                if alpha == 0. {
                    continue;
                }
                let scale = (p.element_sum() + 1.) / (rgb.element_sum() + 1.);
                let diff = (*p - scale * rgb).abs().max_element();
                let mask = alpha
                    * ((26. - diff) / 15.).clamp(0., 1.)
                    * ((0.42 - (scale - 1.).abs()) / 0.20).clamp(0., 1.);
                let reflect = field * profile.contrast as f32 / luma;
                *p += mask * (reflect * *p + shift)
            }
        }
        blur(&mut image, frame.width, frame.height, profile.sigma);
        let pixels = image
            .into_iter()
            .map(|mut p| {
                if profile.noise > 0. {
                    let tone = p.dot(Vec3::new(0.299, 0.587, 0.114));
                    p += Vec3::splat(
                        rng.normal_f32()
                            * (0.24 + tone.max(0.) / 140.).sqrt()
                            * profile.noise as f32,
                    )
                }
                p.to_array().map(|x| x.round_ties_even() as u8)
            })
            .collect();
        out.push(Frame {
            pixels,
            width: frame.width,
            height: frame.height,
        })
    }
    Ok(out)
}
pub fn finish(
    frames: &[Frame],
    c: &Value,
    style: &str,
    profile: &Profile,
    seed: u64,
    bounds: Option<[f64; 4]>,
) -> Result<Vec<Frame>> {
    let size = [index(&c["width"])?, index(&c["height"])?];
    if frames.is_empty()
        || frames
            .iter()
            .any(|f| f.size() != size || f.width.checked_mul(f.height) != Some(f.pixels.len()))
    {
        return Err("need camera-aligned RGB8 frames".into());
    }
    let map = texture(c, style, seed, bounds)?;
    sensor(frames, map.as_deref(), profile, seed.wrapping_add(1))
}
#[derive(serde::Serialize)]
pub struct Features {
    pub quiet: f64,
    pub spatial: f64,
    pub temporal: f64,
    pub rgb: [f64; 3],
}
pub fn features(frames: &[Frame], xy: P) -> Result<Features> {
    let [x, y] = xy.to_array().map(|x| x.round_ties_even() as usize);
    if frames.len() < 2
        || !xy.is_finite()
        || x < 42
        || y < 42
        || frames
            .iter()
            .any(|f| x >= f.width.saturating_sub(42) || y >= f.height.saturating_sub(42))
    {
        return Err("expected an interior ball and at least two frames".into());
    }
    let mut rgb: [Vec<f64>; 3] = std::array::from_fn(|_| vec![]);
    let mut previous: Vec<f64> = vec![];
    let mut changes = vec![];
    let mut high = vec![];
    let taps = kernel(1.4, 6);
    let ring: Vec<usize> = (0_i32..85 * 85)
        .filter(|&i| {
            let d = (i % 85_i32 - 42).pow(2) + (i / 85_i32 - 42).pow(2);
            (324..=1296).contains(&d)
        })
        .map(|x| x as usize)
        .collect();
    for f in frames {
        let mut luma = vec![0.; 85 * 85];
        for (i, l) in luma.iter_mut().enumerate() {
            let px = f.pixels[(y + i / 85 - 42) * f.width + x + i % 85 - 42].map(f64::from);
            *l = V::from_array(px).dot(V::from_array(WEIGHTS));
        }
        // The six-pixel kernel fits exactly between the outside of the
        // measurement ring and the edge of this crop. No extrapolation.
        let mut vertical = vec![0.; 85 * 85];
        for i in 6 * 85..79 * 85 {
            vertical[i] = taps
                .iter()
                .enumerate()
                .map(|(k, &a)| a * luma[i + k * 85 - 6 * 85])
                .sum::<f64>()
        }
        let mut delta = 0.;
        for &i in &ring {
            let p = f.pixels[(y + i / 85 - 42) * f.width + x + i % 85 - 42];
            for j in 0..3 {
                rgb[j].push(p[j] as f64)
            }
            let smooth = taps
                .iter()
                .enumerate()
                .map(|(k, &a)| a * vertical[i + k - 6])
                .sum::<f64>();
            high.push((luma[i] - smooth).abs());
            if !previous.is_empty() {
                delta += (luma[i] - previous[i]).abs()
            }
        }
        if !previous.is_empty() {
            changes.push(delta / ring.len() as f64)
        }
        previous = luma;
    }
    let temporal = changes.iter().sum::<f64>() / changes.len() as f64;
    let [r, g, b] = rgb;
    Ok(Features {
        quiet: percentile(changes, 0.1)?,
        spatial: percentile(high, 0.5)?,
        temporal,
        rgb: [
            percentile(r, 0.5)?,
            percentile(g, 0.5)?,
            percentile(b, 0.5)?,
        ],
    })
}
fn fit_with(
    phone: &[Frame],
    render: &[Frame],
    camera: &Value,
    style: &str,
    seed: u64,
    mut encode: impl FnMut(&[Frame]) -> Result<Vec<Frame>>,
) -> Result<Profile> {
    let [w, h] = [index(&camera["width"])?, index(&camera["height"])?];
    let axes = M::from_cols_array_2d(&parse(&camera["matrix"])?);
    let q = axes.transpose() * (V::Z * RADIUS - vector(&camera["eye"])?);
    if !q.is_finite() || q.z <= 0. {
        return Err("expected a ball in front of the camera".into());
    }
    let xy = (P::new(w as f64, h as f64) - P::ONE) * 0.5
        + q.truncate() * P::new(1., -1.) * number(&camera["focal"])? / q.z;
    let select = |f: &[Frame]| {
        if f.len() >= 19 && f[4..19].iter().all(|im| im.size() == [w, h]) {
            Ok(())
        } else {
            Err("expected aligned development frames".to_owned())
        }
    };
    select(phone)?;
    select(render)?;
    let (phone, render) = (&phone[4..19], &render[4..19]);
    let target = features(phone, xy)?;
    let source = features(render, xy)?;
    let [x, y] = xy.to_array().map(|t| t.round_ties_even() as usize);
    if x < 64 || y < 64 || w.saturating_sub(x) < 64 || h.saturating_sub(y) < 64 {
        return Err("need 64px calibration margin".into());
    }
    let map = texture(camera, style, seed, None)?.ok_or("no visible practice mat")?;
    let mask: Vec<_> = (y - 64..y + 64)
        .flat_map(|i| map[i * w + x - 64..i * w + x + 64].iter().copied())
        .collect();
    let patch = render
        .iter()
        .map(|f| pair::crop(f, xy, [128, 128]))
        .collect::<Result<Vec<_>>>()?;
    let diff = target.spatial.powi(2) - source.spatial.powi(2);
    let mut profile = Profile {
        mat_rgb: source.rgb,
        adjust_rgb: std::array::from_fn(|i| (target.rgb[i] - source.rgb[i]).clamp(-14., 14.)),
        contrast: (2.6 * diff.max(0.).sqrt()).min(28.),
        noise: (0.6 + target.quiet).min(2.),
        sigma: if diff < 0. { 0.54 } else { 0.4 },
    };
    let mut best = (f64::INFINITY, profile.clone());
    for _ in 0..8 {
        let trial = sensor(&patch, Some(&mask), &profile, seed.wrapping_add(1))?;
        let stats = features(&encode(&trial)?, P::splat(64.))?;
        let ds = target.spatial - stats.spatial;
        let dt = target.quiet - stats.quiet;
        let loss = ds.abs() + 0.65 * dt.abs();
        if loss < best.0 {
            best = (loss, profile.clone())
        }
        profile.contrast = (profile.contrast + 2. * ds).clamp(0., 28.);
        profile.noise = (profile.noise + 0.7 * dt).clamp(0.25, 4.);
        if profile.contrast == 0. {
            profile.sigma = (profile.sigma - 0.24 * ds).clamp(0.33, 0.72)
        }
    }
    best.1.noise = best.1.noise.min(1.);
    Ok(best.1)
}
pub fn fit(
    phone: &[Frame],
    render: &[Frame],
    camera: &Value,
    style: &str,
    seed: u64,
) -> Result<Profile> {
    fit_with(phone, render, camera, style, seed, |trial| {
        codec(trial, 30, CRF, None)
    })
}
pub fn run(args: &[String]) -> Result<()> {
    let [src, out] = args else {
        return Err("matched-finish STUDY NEW_FOLDER".into());
    };
    let (src, out) = (Path::new(src), Path::new(out));
    let cameras = read(&src.join("cameras.json"))?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(error)?
    }
    fs::create_dir(out).map_err(error)?;
    let mut report = json!({});
    for (index, style) in STYLES.into_iter().enumerate() {
        let c = &cameras[style];
        let cam = Camera::read(c)?;
        let xy = cam.project(V::Z * RADIUS)?;
        let dir = src.join(style);
        let target = out.join(style);
        fs::create_dir(&target).map_err(error)?;
        let seed = 71230 + index as u64;
        let phone = measure::decode(&dir.join("Phone.mp4"), cam, 30)?;
        let render = measure::decode(&dir.join("Render.mp4"), cam, 30)?;
        let profile = fit(&phone, &render, c, style, seed)?;
        let mut result = json!({"profile":profile,"seed":seed,"crf":CRF,"fit_frames":[4,18],"check_frames":[19,33],"phone":features(&phone[19..34],xy)?,"render":features(&render[19..34],xy)?});
        drop(phone);
        let before =
            measure::appearance(&render[19..34], xy, matches!(style, "olive" | "overcast"))?;
        let clean = finish(&render, c, style, &profile, seed, None)?;
        drop(render);
        let dest = target.join("Finished.mp4");
        codec(&clean, 30, CRF, Some(&dest))?;
        drop(clean);
        let stream = measure::decode(&dest, cam, 30)?;
        result["finished"] = json!(features(&stream[19..34], xy)?);
        let after =
            measure::appearance(&stream[19..34], xy, matches!(style, "olive" | "overcast"))?;
        drop(stream);
        let shift = (number(&before["u"])? - number(&after["u"])?)
            .hypot(number(&before["v"])? - number(&after["v"])?);
        result["geometry"] = json!({"before":before,"after":after,"shift_px":shift});
        let fast = measure::decode(&dir.join("Fast.mp4"), cam, 240)?;
        let clean = finish(&fast, c, style, &profile, seed, None)?;
        let dest = target.join("Fast.mp4");
        codec(&clean, 240, CRF, Some(&dest))?;
        measure::decode(&dest, cam, 240)?;
        save_json(&target.join("report.json"), &result)?;
        println!("{style} {result}");
        report[style] = result;
    }
    save_json(&out.join("report.json"), &report)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn lens(w: usize, h: usize) -> Value {
        json!({"width":w,"height":h,"eye":[0,0,1],"matrix":[[1,0,0],[0,1,0],[0,0,-1]],"focal":100})
    }
    fn profile(noise: f64) -> Profile {
        Profile {
            mat_rgb: [80., 120., 100.],
            adjust_rgb: [1., 2., 0.],
            contrast: 14.,
            sigma: 0.4,
            noise,
        }
    }
    #[test]
    fn principal_point_preserves_crop_and_seed() -> Result<()> {
        let c = lens(150, 104);
        let mut crop = lens(100, 76);
        crop["principal"] = json!([37.5, 33.5]);
        let full = texture(&c, "daylight", 0, None)?.unwrap();
        let sub = texture(&crop, "daylight", 0, None)?.unwrap();
        assert_eq!(full, texture(&c, "daylight", 0, None)?.unwrap());
        assert_ne!(full, texture(&c, "daylight", 1, None)?.unwrap());
        for (i, &v) in sub.iter().enumerate() {
            assert_eq!(v, full[(i / 100 + 18) * 150 + i % 100 + 37])
        }
        assert!(full
            .chunks(150)
            .all(|row| row[..11].iter().all(|p| p[1] == 0.)));
        let energy = full
            .iter()
            .map(|v| (v[0] * v[1]).powi(2) as f64)
            .sum::<f64>()
            / full.len() as f64;
        assert!(energy > 0.16);
        for (k, v) in [
            ("principal", json!([0, null])),
            ("matrix", json!([[1, 1, 1], [1, 1, 1], [1, 1, 1]])),
            ("eye", json!([1, 1, -0.2])),
        ] {
            let mut bad = c.clone();
            bad[k] = v;
            assert!(texture(&bad, "daylight", 0, None).is_err())
        }
        let mut sky = c.clone();
        sky["matrix"] = json!(M::IDENTITY.to_cols_array_2d());
        assert!(texture(&sky, "olive", 2, None)?.is_none());
        assert!(texture(&c, "daylight", 2, Some([0., 1., 2., -1.])).is_err());
        Ok(())
    }
    #[test]
    fn stationary_texture_and_passing_motion_are_distinct() -> Result<()> {
        let mut frames = vec![Frame::blank([96; 2], [0; 3]); 3];
        for f in &mut frames {
            for i in (0..96).step_by(2) {
                f.rect(0, i, 96, 1, [100; 3])
            }
        }
        let xy = P::splat(48.);
        let a = features(&frames, xy)?;
        assert!(a.spatial > 40. && a.temporal == 0.);
        for p in frames[1].pixels.as_flattened_mut() {
            *p += 12
        }
        assert!((features(&frames, xy)?.temporal - 12.).abs() < 1e-9);
        let mut pass = vec![Frame::blank([96; 2], [0; 3]); 15];
        for f in &mut pass[3..5] {
            f.pixels.fill([190; 3])
        }
        let v = features(&pass, xy)?;
        assert!(v.quiet == 0. && v.temporal > 20.);
        Ok(())
    }
    #[test]
    fn changing_holdout_cannot_change_fit() -> Result<()> {
        let c = lens(136, 136);
        let mut phone = vec![Frame::blank([136; 2], [80, 120, 100]); 34];
        let mut render = phone.clone();
        let fit = |p: &[Frame], r: &[Frame]| fit_with(p, r, &c, "olive", 12, |f| Ok(f.to_vec()));
        let a = fit(&phone, &render)?;
        for p in &mut phone[19..] {
            p.pixels.fill([255; 3])
        }
        for p in &mut render[19..] {
            p.pixels.fill([0; 3])
        }
        assert_eq!(a, fit(&phone, &render)?);
        Ok(())
    }
    #[test]
    fn ball_shaft_and_random_stream() -> Result<()> {
        let cam = lens(150, 104);
        let mut frames = vec![Frame::blank([150, 104], [80, 120, 100]); 2];
        for f in &mut frames {
            f.rect(42, 30, 4, 34, [140, 153, 160]);
            f.rect(80, 40, 17, 17, [250; 3]);
            f.rect(60, 40, 14, 17, [240, 239, 25]);
        }
        let a = finish(&frames, &cam, "daylight", &profile(0.), 0, None)?;
        assert_eq!(a[0].pixels, a[1].pixels);
        for (x, y) in [(43..45, 32..62), (82..95, 42..55), (62..72, 42..55)] {
            for row in y {
                for col in x.clone() {
                    let i = row * 150 + col;
                    assert_eq!(a[0].pixels[i], frames[0].pixels[i])
                }
            }
        }
        let mut energy = 0.;
        for y in 67..84 {
            for x in 32..62 {
                energy += (a[0].pixels[y * 150 + x][1] as f64 - 122.).powi(2)
            }
        }
        assert!(energy / (17. * 30.) > 36.);
        let b = finish(&frames, &cam, "daylight", &profile(3.), 0, None)?;
        assert_ne!(b[0].pixels, b[1].pixels);
        assert_eq!(
            b[0].pixels,
            finish(&frames, &cam, "daylight", &profile(3.), 0, None)?[0].pixels
        );
        Ok(())
    }
    #[test]
    #[ignore = "private matched programme and archived FFmpeg responses"]
    fn archived_response_fits() -> Result<()> {
        let root = rig::pose::archive()?.0;
        let study = root.with_file_name("range-matched-20261218");
        let report = read(
            &root
                .with_file_name("detection-study-20261218")
                .join("finish/report.json"),
        )?;
        let cameras = read(&study.join("cameras.json"))?;
        for (i, style) in STYLES.into_iter().enumerate() {
            let src = study.join(style);
            let cam = Camera::read(&cameras[style])?;
            let xy = cam.project(V::Z * RADIUS)?;
            let phone = measure::decode(&src.join("Phone.mp4"), cam, 30)?;
            let render = measure::decode(&src.join("Render.mp4"), cam, 30)?;
            for (name, clip) in [("phone", &phone), ("render", &render)] {
                let actual = json!(features(&clip[19..34], xy)?);
                for key in ["spatial", "temporal", "quiet"] {
                    let v = number(&report[style][name][key])?;
                    assert!(
                        (number(&actual[key])? - v).abs() < 1e-7,
                        "{style} {name} {key}"
                    );
                }
            }
            let profile = fit(&phone, &render, &cameras[style], style, 71230 + i as u64)?;
            let expected: Profile = parse(&report[style]["profile"])?;
            eprintln!("{style}: {profile:?} vs {expected:?}");
            assert_eq!(profile.mat_rgb, expected.mat_rgb);
            assert_eq!(profile.adjust_rgb, expected.adjust_rgb);
            assert!((profile.contrast - expected.contrast).abs() < 0.3);
            assert!((profile.noise - expected.noise).abs() < 0.1);
            assert!((profile.sigma - expected.sigma).abs() < 0.05);
        }
        Ok(())
    }
}

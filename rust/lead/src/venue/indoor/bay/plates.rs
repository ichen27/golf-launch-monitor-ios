//! Augmentation on the fixed room bank. Keep the source plate immutable.
use super::*;
fn ball(f: &mut Frame, p: P, r: f64, color: [f64; 3], rng: &mut Rng) {
    let lo = (p - P::new(4., 2.) * r).max(P::ZERO).floor();
    let hi = (p + P::splat(4. * r))
        .min(P::new(f.width as f64, f.height as f64))
        .floor();
    let gain = range(rng, 0.9, 1.09);
    let noise = (0..(hi.x - lo.x) as usize * (hi.y - lo.y) as usize)
        .map(|_| rng.normal() * 0.019)
        .collect::<Vec<_>>();
    let specular = range(rng, 11., 51.);
    let mut samples = noise.into_iter();
    area(f, lo, hi, |q, rgb| {
        let P { x: a, y: b } = (q - p) / r;
        let shadow = (-0.94 * (a + 0.3).powi(2) - 0.77 * (b - 1.30).powi(2)).exp();
        let contact = (-(a * 1.4).powi(2) - ((b - 0.86) * 3.8).powi(2)).exp();
        let dark = 1. - 0.4 * shadow - 0.38 * contact;
        let z = (1. - a * a - b * b).max(0.).sqrt();
        let sun = (-0.24 * a - 0.77 * b + 0.59 * z).max(0.);
        let linear = (0.28 + 0.72 * sun.powf(0.68)) * gain + samples.next().unwrap();
        let glint = sun.powi(38) * specular;
        let alpha = (0.5 + (1. - a.hypot(b)) * r).clamp(0., 1.);
        for (v, tone) in rgb.iter_mut().zip(color) {
            *v = (*v as f64 * dark * (1. - alpha) + (tone * linear + glint) * alpha)
                .round_ties_even() as u8;
        }
    });
}
fn iron(f: &mut Frame, p: P, r: f64, rng: &mut Rng) {
    let center = p + P::new(range(rng, -0.58, 0.58), range(rng, -0.34, 1.54)) * r;
    let angle = range(rng, -0.31, 0.14);
    let point = |a, b| (center + r * P::from_angle(angle).rotate(P::new(a, b))).round();
    let path = [point(-1.4, 0.43), point(-range(rng, 10., 19.), -27.)];
    let steel = (35 + rng.index(105)) as u8;
    line(f, &path, (0.35 * r).round().max(2.), [steel; 3], 1.);
    line(f, &path, 1., [192, 194, 196], 1.);
    for (offset, light) in [(0.29, 0.4), (0.03, 0.78), (0., 1.)] {
        oval(
            f,
            point(0.02, 0.49 + offset),
            (P::new(1.78, 0.55) * r).round(),
            angle,
            [(steel as f64 * light) as u8; 3],
        );
    }
    let glint = (145 + rng.index(101)) as u8;
    line(
        f,
        &[point(-1.48, 0.23), point(1.36, 0.10)],
        (0.17 * r).round().max(1.),
        [glint; 3],
        1.,
    );
}
pub fn sample(plate: &Frame, meta: &Value, seed: u64) -> Result<(motion::Frame, Value)> {
    if plate.size() != [960, 540] || plate.pixels.len() != 960 * 540 || meta["view"] != "trail" {
        return Err("expected 960 by 540 RGB Trail plate".into());
    }
    let mut rng = Rng::new(seed);
    let r = num(&meta["diameter_px"])? * 0.5 * range(&mut rng, 0.88, 1.16);
    let p = P::from(serde_json::from_value::<[f64; 2]>(meta["center"].clone())?)
        + P::new(range(&mut rng, -3., 3.), range(&mut rng, -1.7, 1.7)) * r;
    if !(3. < r
        && r < 23.
        && p.x > 5. * r
        && p.x < 960. - 5. * r
        && p.y > 3. * r
        && p.y < 540. - 3. * r)
    {
        return Err("invalid projection".into());
    }
    let mut f = plate.clone();
    if rng.uniform() < 0.38 {
        let other = P::new(range(&mut rng, 754., 893.), range(&mut rng, 353., 490.));
        ball(&mut f, other, 0.85 * r, [228., 225., 218.], &mut rng);
    }
    let kind = match rng.uniform() {
        x if x < 0.72 => "orange",
        x if x < 0.84 => "white",
        _ => "empty",
    };
    if kind != "empty" {
        let color = if kind == "orange" {
            [235., range(&mut rng, 41., 102.), range(&mut rng, 8., 50.)]
        } else {
            [252., 248., 244.]
        };
        ball(&mut f, p, r, color, &mut rng);
    }
    let covered = rng.uniform() < 0.76;
    if covered {
        iron(&mut f, p, r, &mut rng)
    }
    blur(&mut f, range(&mut rng, 0.39, 1.06));
    let gain = range(&mut rng, 0.81, 1.15) as f32;
    let tint = [(); 3].map(|_| gain * range(&mut rng, 0.96, 1.04) as f32);
    for rgb in &mut f.pixels {
        let noise = (rng.normal() * 1.9) as f32;
        for (v, k) in rgb.iter_mut().zip(tint) {
            *v = (*v as f32 * k + noise) as u8;
        }
    }
    let mut data = vec![];
    let mut encoder = jpeg_encoder::Encoder::new(&mut data, (rng.index(22) + 74) as u8);
    encoder.set_sampling_factor(jpeg_encoder::SamplingFactor::F_2_2);
    encoder.encode(
        f.pixels.as_flattened(),
        960,
        540,
        jpeg_encoder::ColorType::Rgb,
    )?;
    let bytes = zune_jpeg::JpegDecoder::new(std::io::Cursor::new(data))
        .decode()
        .map_err(|e| e.to_string())?;
    let center = (kind != "empty").then(|| p.to_array());
    Ok((
        motion::Frame {
            width: 960,
            height: 540,
            bytes,
        },
        json!({"center":center,"cover":kind,"iron":covered}),
    ))
}
pub fn generate_archived(bank: &Path, out: &Path, per_view: usize) -> Result<()> {
    if !(1..=10000).contains(&per_view) {
        return Err("invalid plate count".into());
    }
    let mut rows = vec![];
    let mut items = vec![];
    mkdir(out)?;
    for (i, meta) in study::collect(bank, &["bank.json"])?.iter().enumerate() {
        let path = safe(bank, text(&meta["file"])?)?;
        let plate = Frame::read(&path)?;
        let sha = digest(&path)?;
        for _ in 0..per_view {
            let seed = 16_500_000 + rows.len() as u64;
            let (f, labels) = sample(&plate, meta, seed)?;
            let stem = format!("room-{seed}");
            let dst = out.join(format!("{stem}.npy"));
            fs::File::create_new(&dst)?.write_all(&study::npy(&f)?)?;
            let hash = digest(&dst)?;
            rows.push(json!({"dataset":"room-plates","version":"v1","modality":"rendered","event_id":stem,"family_id":format!("plate-{i}"),"seed":seed,"view":"trail","split":"train","asset_sha256":hash}));
            items.push(json!({"stem":stem,"event_id":stem,"view":"trail","arm":"room","source":hash,"path":dst,"sha256":hash,"plate":sha,"center":labels["center"],"iron":labels["iron"],"cover":labels["cover"]}));
        }
    }
    splits::save(&out.join("inventory.jsonl"), &rows)?;
    save(&out.join("train.json"), &json!(items))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeatable_cover_under_an_iron() -> Result<()> {
        let f = Frame::blank([960, 540], [135; 3]);
        let mut meta = json!({"diameter_px":17,"view":"trail","center":[505,400]});
        let (a, labels) = sample(&f, &meta, 16_500_128)?;
        assert_eq!(labels["cover"], "orange");
        assert_eq!(labels["iron"], true);
        assert_eq!(a.bytes, sample(&f, &meta, 16_500_128)?.0.bytes);
        assert!(f.pixels.iter().all(|p| *p == [135; 3]));
        let center = P::from(study::center(&labels)?.unwrap());
        let dist = image::extract(&a, "trail", true)?
            .spots
            .into_iter()
            .map(|[x, y, _]| P::new(x, y).distance(center))
            .fold(f64::INFINITY, f64::min);
        assert!(dist < 3., "nearest candidate {dist} px");
        meta["center"] = json!([1, 1]);
        assert!(sample(&f, &meta, 1).is_err());
        Ok(())
    }
    #[test]
    fn frozen_augmentation_geometry() -> Result<()> {
        let Some(root) = std::env::var_os("LEAD_INDOOR_STUDIES").map(PathBuf::from) else {
            return Ok(());
        };
        let root = root.join("trail-orange-20261218");
        let bank = study::collect(&root, &["room/bank.json"])?;
        let records = study::collect(&root, &["aug/train.json"])?;
        for (i, meta) in bank.iter().enumerate() {
            let row = &records[i * 32];
            let plate = Frame::read(&root.join("room").join(text(&meta["file"])?))?;
            let (_, got) = sample(&plate, meta, 16_500_000 + i as u64 * 32)?;
            for field in ["center", "cover", "iron"] {
                assert_eq!(got[field], row[field]);
            }
        }
        Ok(())
    }
}

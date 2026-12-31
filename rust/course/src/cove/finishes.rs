//! Texture generation is independent of the Unity shader. Use the same
//! signed-distance cuts and deterministic PCG64 grain as the published finish.
use super::{
    color,
    placement::noise,
    terrain::{smooth, Ground},
};
use crate::{random::Rng, repo, Result};
use glam::DVec3 as V;
use image::{imageops::FilterType, RgbImage};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use std::{fs, io::BufWriter, path::Path};

pub fn jpeg(path: &Path, img: &RgbImage, quality: u8, full_chroma: bool) -> Result<()> {
    let mut out = Encoder::new(BufWriter::new(fs::File::create(path)?), quality);
    out.set_sampling_factor(if full_chroma {
        SamplingFactor::F_1_1
    } else {
        SamplingFactor::F_2_2
    });
    out.encode(
        img.as_raw(),
        img.width().try_into()?,
        img.height().try_into()?,
        ColorType::Rgb,
    )?;
    Ok(())
}
fn turf(ground: &Ground, x: f64, z: f64, grain: f64) -> [u8; 3] {
    let [mut g, mut s, f, w] = ground.cuts(x, z);
    let wash = noise(x, z);
    let phases = [0.64, 2.4, 4.9, 1.3, 3.2, 5.6, 0.18, 3.8, 2.8, 5.14, 1.62];
    for (&[cx, cz, a, b, _], phase) in ground.bunkers.iter().zip(phases) {
        let (u, v) = ((x - cx) / a, (z - cz) / b);
        let r = u * u + v * v;
        if r >= 2. {
            continue;
        }
        let lip = 0.16 * (4. * u + phase).sin() * (3. * v - phase).cos()
            + 0.055 * (12. * u + 7. * v + 0.34).sin();
        s += lip * (1. - smooth(1., 2., r));
    }
    let mut direction = 0.;
    for (spot, h) in ground.spots.iter().zip([0.9f64, -0.48, 0.56, 1.18, -1.04]) {
        let (u, v) = ((x - spot.x) / spot.w, (z - spot.z) / spot.d);
        let zone = 1. - smooth(1.3, 2.55, u * u + v * v);
        if zone == 0. {
            continue;
        }
        direction += zone * (h.sin() * x + h.cos() * z);
        g += zone * (0.33 * (4. * u + h).sin() * (3. * v).cos() - 0.21 * (2. * v - h).cos());
    }
    g = g.max(0.74 - s);
    let lay = (2.5 * (0.354 * x + 0.163 * z + 0.15 * wash).sin()).tanh();
    let cross = (2.4 * (0.254 * z - 0.12 * x + 0.4).sin()).tanh();
    let rough = 0.48
        + 0.25 * (0.133 * x + 0.05 * z).sin()
        + 0.14 * (0.056 * x - 0.17 * z).cos()
        + 0.32 * wash;
    let c = |key: &str| color(key).as_dvec3();
    let blend = |a: V, b: V, t: f64| a + (b - a) * t;
    let tall = blend(c("536736"), c("c0a768"), rough);
    let first = blend(c("426131"), tall, smooth(0.9, 4.3, f + wash * 0.85));
    let fair = c("638c50") * (1. + 0.055 * lay + 0.025 * cross + 0.062 * wash);
    let mut base = blend(fair, first, smooth(-0.07, 0.15, f));
    let tee = (x.abs() - 2.4).max((z + 0.65).abs() - 2.93);
    base = blend(
        base,
        c("60894a") * (1. + 0.033 * (4.1 * x + 1.3 * z).cos()),
        1. - smooth(-0.1, 0.14, tee),
    );
    let green = c("8eaf5f") * (1. + 0.026 * ((1.82 * direction).sin() * 2.9).tanh());
    base = blend(base, c("708f49"), 1. - smooth(0.53, 0.73, g));
    base = blend(base, green, 1. - smooth(0., 0.1, g));
    base *= 1. - 0.22 * (-((s - 0.15) / 0.24).powi(2)).exp();
    let mut sand = c("e2c897") * (1. + 0.055 * wash + 0.022 * (26. * z + 7. * x + 2. * wash).cos());
    sand = blend(sand, c("947450"), smooth(-0.39, 0.10, s) * 0.82);
    base = blend(base, sand, 1. - smooth(-0.055, 0.05, s + wash * 0.04));
    base = blend(base, c("816e51"), 1. - smooth(0.1, 1.25, w + wash * 0.42));
    (base * (1. + 0.11 * wash + 0.029 * grain) * 255.)
        .to_array()
        .map(|v| v as u8)
}
pub fn generate(path: &Path, res: u32) -> Result<()> {
    if !(1..=64).contains(&res) {
        return Err("Cove finish resolution must be 1 to 64 pixels/yard".into());
    }
    fs::create_dir_all(path)?;
    let sky = image::open(repo().join("Unity/Assets/CoastalKit/SkyDome.jpg"))?
        .resize_exact(4096, 2048, FilterType::Lanczos3)
        .into_rgb8();
    jpeg(&path.join("Sky.jpg"), &sky, 94, false)?;
    let ground = Ground::load()?;
    let mut rng = Rng::new(871);
    let tex = RgbImage::from_fn(200 * res, 360 * res, |i, j| {
        let x = (i as f64 + 0.5) / res as f64 - 100.;
        let z = 340. - (j as f64 + 0.5) / res as f64;
        image::Rgb(turf(&ground, x, z, rng.normal()))
    });
    jpeg(&path.join("Ground.jpg"), &tex, 95, true)
}
#[test]
#[ignore = "Full resolution finish regeneration and JPEG comparison"]
fn published_textures() -> Result<()> {
    use std::io::Read;
    let root = tempfile::tempdir()?;
    generate(root.path(), 14)?;
    let mut archive =
        zip::ZipArchive::new(fs::File::open(repo().join("studies/cove/media/Cove.zip"))?)?;
    for name in ["Ground.jpg", "Sky.jpg"] {
        let mut old = vec![];
        archive
            .by_name(&format!("Cove/{name}"))?
            .read_to_end(&mut old)?;
        let baseline = image::load_from_memory(&old)?.into_rgb8();
        let new = image::open(root.path().join(name))?.into_rgb8();
        assert_eq!(baseline.dimensions(), new.dimensions());
        let mae = baseline
            .as_raw()
            .iter()
            .zip(new.as_raw())
            .map(|(a, b)| a.abs_diff(*b) as usize)
            .sum::<usize>() as f64
            / new.as_raw().len() as f64;
        eprintln!("{name} mean absolute RGB difference {mae}");
        assert!(mae < 2.);
    }
    Ok(())
}

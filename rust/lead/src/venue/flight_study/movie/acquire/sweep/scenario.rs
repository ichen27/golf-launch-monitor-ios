//! Draw one deterministic camera/light/shutter assignment at a time. A
//! resumed process can start at any index without replaying previous RNGs.
use super::*;
use crate::{
    impact::contact::random::Rng,
    venue::flight_study::optics::{self, REST},
};
use glam::DMat3;

pub(super) const LIGHTS: [(&str, f64); 5] = [
    ("bright", 1.55),
    ("day", 1.),
    ("dim", 0.25),
    ("dark", 0.0625),
    ("twilight", 0.115),
];
const EXPOSURES: [f64; 6] = [0.00025, 0.0005, 0.001, 0.0016, 0.002, 0.0035];

fn camera(rng: &mut Rng, i: usize, view: usize, tee: f64) -> Result<Value> {
    for _ in 0..80 {
        let mut camera = optics::random_camera(rng, view);
        if view == 2 && i % 3 == 1 {
            camera.eye.z *= 0.84;
        }
        let (s, c) = (-3. + 6. * rng.uniform()).to_radians().sin_cos();
        let [a, b, f] = camera
            .matrix
            .transpose()
            .to_cols_array_2d()
            .map(V::from_array);
        camera.matrix = DMat3::from_cols(a * c + b * s, b * c - a * s, f).transpose();
        let pixel = camera.project(REST + V::Z * tee).pixel;
        if 40. < pixel.x && pixel.x < 919. && 40. < pixel.y && pixel.y < 499. {
            return Ok(
                json!({"eye":camera.eye.to_array(),"matrix":camera.matrix.transpose().to_cols_array_2d(),"focal":camera.focal,"width":960,"height":540}),
            );
        }
    }
    Err("lost address".into())
}

pub(super) fn draw(venue: &str, i: usize, rows: &[Value]) -> Result<Take> {
    let vi = VENUES
        .iter()
        .position(|&v| v == venue)
        .ok_or("invalid venue")?;
    let pool = rows
        .iter()
        .filter(|r| {
            r["venues"]
                .as_array()
                .is_some_and(|a| a.iter().any(|s| s == venue))
        })
        .collect::<Vec<_>>();
    if pool.is_empty() {
        return Err("no available shots for this venue".into());
    }
    let seed = u32::try_from(i)?
        .checked_mul(4)
        .ok_or("sequence index too large")?
        + vi as u32;
    let n = pool.len();
    let order = Rng::from_words([vi as u32, (i / n) as u32, 520, 0]).permutation(n);
    let row = pool[order[i % n]];
    let tee = number(&row["tee_m"])?;
    let mut rng = Rng::from_words([seed, 20261222, 0, 0]);
    let (light, base) = LIGHTS[(i + vi) % 5];
    let level = base * (0.82 + (1.16 - 0.82) * rng.uniform());
    let exposure = EXPOSURES[(i + 2 * vi) % 6];
    let readout = if (i / 30 + vi).is_multiple_of(2) {
        0.
    } else {
        (1.8 * exposure).min(0.0018)
    };
    let mut cameras = json!({});
    for (view, name) in VIEWS.into_iter().enumerate() {
        cameras[name] = camera(&mut rng, i, view, tee)?;
    }
    let appearance = Appearance {
        stationary: (i + 2 * vi) % 9 == 5,
        tee,
        clutter: (i + vi) % 4,
        outfit: (i >= 16).then(|| rng.index(OUTFITS.len())),
    };
    let mut spec = json!({"venue":venue,"id":row["id"],"club":row["club"],"tee_m":row["tee_m"],
            "seed":seed,"light":light,"level":level,"stationary":appearance.stationary,
            "exposure_s":exposure,"readout_s":readout,"shutter_samples":3,"clutter":appearance.clutter});
    let mut read = 0.;
    if let Some(index) = appearance.outfit {
        read = rng.index(4) as f64 * 0.5 * (1. / level.sqrt().max(0.1)).min(3.);
        spec["outfit"] = json!(index);
        spec["read_noise"] = json!(read);
        spec["shot_noise"] = json!(0.018 * read);
    }
    Ok(Take {
        appearance,
        spec,
        seed,
        cameras,
        read,
    })
}

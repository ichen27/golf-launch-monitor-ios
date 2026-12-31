//! Seeded delivery and camera for the archived Strike study. Ball and club
//! projection use the same continuous pose and per-row sensor clock.
use super::*;
use glam::{DMat3 as M, DVec2 as P, DVec3 as V};
use lead::{
    impact::contact::random::Rng,
    portrait::{clubs, matrix},
    spin_evidence::dual::scene::Swing,
};
use serde::{Deserialize, Serialize};
pub const WIDTH: usize = 960;
pub const HEIGHT: usize = 540;
pub const FRAMES: usize = 60;
pub const LEAD: usize = 34;
pub const FPS: f64 = 240.;
const CENTER: P = P::new(479.5, 269.5);
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shot {
    pub seed: u32,
    pub panel: String,
    pub speed_mps: f64,
    pub elevation_deg: f64,
    pub azimuth_deg: f64,
    pub spin_rpm: f64,
    pub axis_deg: f64,
    pub club_mps: f64,
    pub path_deg: f64,
    pub face_deg: f64,
    pub lateral_mm: f64,
    pub height_mm: f64,
    pub club: String,
    pub name: String,
    pub kind: String,
    pub tee_m: f64,
    pub grams: f64,
    pub marked: bool,
    pub dim: bool,
    pub impact_seconds: f64,
    pub readout: f64,
    pub attack_deg: f64,
    pub loft_deg: f64,
    pub texture_seed: u32,
}
impl Shot {
    pub fn swing(&self) -> Result<Swing> {
        let miss = self.panel == "whiff";
        let length = clubs()
            .into_iter()
            .find(|q| q.0 == self.name)
            .ok_or("unknown club")?
            .1[2];
        // A whiff has zero measured launch. The matrix constructor still
        // validates its unused airborne initializer before freezing the ball.
        let initializer = if miss {
            [1., 0.2, 0., 0., 0.]
        } else {
            [
                self.speed_mps / 0.44704,
                self.elevation_deg,
                self.azimuth_deg,
                self.spin_rpm,
                self.axis_deg,
            ]
        };
        let spec = json!({"seed":self.texture_seed,"club":self.name,"length":length,"loss":1.,"wind":0.,
            "foam":self.panel=="foam","miss":miss,"speed":self.club_mps/0.44704,"path":self.path_deg,"face":self.face_deg,
            "attack":self.attack_deg,"loft":self.loft_deg,"side":self.lateral_mm,"height":self.height_mm,"tee":self.tee_m,
            "grams":self.grams,"shot":initializer});
        Ok(Swing::matrix(&spec)?)
    }
}
fn stream(seed: u32, panel: &str, salt: u32) -> Result<Rng> {
    let k = PANELS
        .iter()
        .position(|&p| p == panel)
        .ok_or("unsupported Strike panel")?;
    Ok(Rng::from_words([seed, k as u32, salt, 0]))
}
pub fn make_shot(seed: u32, panel: &str) -> Result<Shot> {
    let mut rng = stream(seed, panel, 0x5354524b)?;
    let key = 500_000_000 + rng.index(1_500_000_000) as u32;
    let mut name = ["Driver", "Driver", "4i", "6i", "7i", "9i", "PW"][rng.index(7)];
    let mut kind = ["full", "full", "75%", "draw", "fade", "heel", "toe"][rng.index(7)];
    if panel == "stress" {
        (name, kind) = [
            ("Driver", "long-drive"),
            ("Driver", "low-face"),
            ("Driver", "high-face"),
            ("4i", "stinger"),
            ("6i", "pull"),
            ("7i", "push"),
            ("9i", "hook"),
            ("PW", "chip"),
            ("PW", "flop"),
            ("PW", "slice"),
        ][rng.index(10)]
    }
    let miss = panel == "whiff";
    if miss {
        kind = "whiff"
    }
    let foam = panel == "foam";
    let grams = foam.then(|| [4., 7., 9., 13.][rng.index(4)]);
    let data = matrix::sample(name, kind, key as u64, foam, grams, None)?;
    let [mph, elevation_deg, azimuth_deg, spin_rpm, axis_deg] = if miss {
        [0.; 5]
    } else {
        serde_json::from_value(data["shot"].clone())?
    };
    let n = |key: &str| number(&data, key);
    Ok(Shot {
        seed,
        panel: panel.into(),
        speed_mps: mph * 0.44704,
        elevation_deg,
        azimuth_deg,
        spin_rpm,
        axis_deg,
        club_mps: n("speed")? * 0.44704,
        path_deg: n("path")?,
        face_deg: n("face")?,
        lateral_mm: n("side")?,
        height_mm: n("height")?,
        club: if name == "Driver" { "driver" } else { "iron" }.into(),
        name: text(&data, "club")?.into(),
        kind: kind.into(),
        tee_m: n("tee")?,
        grams: n("grams")?,
        marked: rng.uniform() < 0.65,
        dim: rng.index(2) == 1,
        impact_seconds: (LEAD as f64 + rng.uniform()) / FPS,
        readout: 0.0024 + 0.0015 * rng.uniform(),
        attack_deg: n("attack")?,
        loft_deg: n("loft")?,
        texture_seed: key,
    })
}
pub struct Camera {
    pub matrix: M,
    pub focal: f64,
    pub eye: V,
}
impl Camera {
    pub fn new(s: &Swing, tilt: f64, rng: &mut Rng) -> Self {
        let (a, b) = tilt.to_radians().sin_cos();
        let matrix = M::from_cols(V::X, V::new(0., a, -b), V::new(0., -b, -a));
        let focal = 710. + 80. * rng.uniform();
        let eye = s.origin + V::X * (0.33 + 0.14 * rng.uniform())
            - matrix.z_axis * (1.78 + 0.22 * rng.uniform());
        Self { matrix, focal, eye }
    }
    pub fn project(&self, point: V) -> P {
        let q = self.matrix * (point - self.eye);
        CENTER + q.truncate() * (self.focal / q.z.max(0.15))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_seed_space_and_physical_conventions() -> Result<()> {
        for panel in PANELS {
            let shots = (0..48)
                .map(|seed| make_shot(seed, panel))
                .collect::<Result<Vec<_>>>()?;
            assert_eq!(shots[0], make_shot(0, panel)?);
            for yes in [true, false] {
                assert!(shots.iter().any(|q| q.dim == yes));
                assert!(shots.iter().any(|q| q.marked == yes));
                assert!(shots.iter().any(|q| (q.club == "iron") == yes))
            }
            if panel == "foam" {
                for mass in [4., 7., 9., 13.] {
                    assert!(shots.iter().any(|q| q.grams == mass))
                }
            }
            for q in &shots {
                assert!(
                    q.texture_seed > 11_000_000
                        && q.club_mps > 0.
                        && q.readout < 1. / FPS
                        && q.impact_seconds > 0.12
                        && (FRAMES - 1) as f64 / FPS - q.impact_seconds > 0.09
                );
                assert_eq!(q.speed_mps == 0., panel == "whiff")
            }
            let q = &shots[10];
            let swing = q.swing()?;
            let p = swing.pose(0.);
            if panel == "whiff" {
                assert_eq!(swing.pose(0.04).ball, swing.origin);
                assert!(p.head.distance(swing.origin) > 0.08);
                continue;
            }
            assert!((p.face.transpose() * (p.ball - p.head)).abs_diff_eq(
                V::new(swing.radius, q.lateral_mm / 1000., q.height_mm / 1000.),
                1e-9
            ));
            assert!(p.shaft.y < 0. && p.shaft.z > 0.);
            assert!((swing.omega - std::f64::consts::PI * q.spin_rpm / 30.).abs() < 1e-9);
            let (a, b) = q.azimuth_deg.to_radians().sin_cos();
            assert!(
                (-swing.axis.dot(V::new(-a, b, 0.)) - q.axis_deg.to_radians().cos()).abs() < 1e-9
            )
        }
        assert!(make_shot(4, "invalid").is_err());
        Ok(())
    }
}

mod raster;
pub use raster::{render, Burst};

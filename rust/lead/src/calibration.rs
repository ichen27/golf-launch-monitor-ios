//! Recover metric geometry before solving a shot. No TrackMan labels are
//! required for the sphere or the vanishing-point estimates.
use crate::fusion::{Heads, Input, Prediction};
use glam::{DMat3, DVec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
type Result<T> = std::result::Result<T, String>;
pub type Track = Vec<[f64; 5]>;
pub type Launch = [f64; 3];
const R: f64 = 0.04267 / 2.;
#[derive(Debug, Deserialize, Clone)]
pub struct Evidence {
    pub camera: Value,
    pub address: [f64; 3],
    pub ball: Track,
    pub club: Track,
    pub trigger_s: f64,
    pub streak: Track,
}
#[derive(Debug, Deserialize, Clone, Copy)]
pub struct Silhouette {
    pub sphere_x: f64,
    pub sphere_y: f64,
    pub sphere_minor: f64,
    pub sphere_quality: f64,
    pub minor: f64,
    pub archived: f64,
}
#[derive(Debug, Deserialize, Clone, Copy)]
pub struct Mat {
    pub mat_up: [f64; 3],
    pub mat_forward: [f64; 3],
    pub implied_focal: f64,
}
impl Mat {
    fn axes(&self, f: f64) -> Result<DMat3> {
        let up = DVec3::from_array(self.mat_up).normalize();
        let v = DVec3::from_array(self.mat_forward).normalize();
        let x = (v - up * v.dot(up)).normalize();
        let y = up.cross(x);
        if !up.is_finite()
            || !v.is_finite()
            || up.dot(v).abs() > 0.05
            || up.y < 0.25
            || x.x < 0.25
            || !(0.94..=1.06).contains(&(self.implied_focal / f))
        {
            return Err("inconsistent mat axes or focal length".into());
        }
        Ok(DMat3::from_cols(x, y, up))
    }
}
#[derive(Clone, Copy, Default, Serialize, Deserialize, Debug)]
pub enum Mode {
    #[default]
    Frozen,
    Range,
    Mat,
    Ellipse,
    Optical,
    Streak,
}
#[derive(Clone, Copy, Serialize, Deserialize, Debug, Default)]
pub struct Alignment {
    pub log_scale: f64,
    pub pitch_deg: f64,
    pub yaw_deg: f64,
}
pub fn median(mut values: Vec<f64>) -> f64 {
    assert!(!values.is_empty());
    values.sort_by(f64::total_cmp);
    (values[(values.len() - 1) / 2] + values[values.len() / 2]) / 2.
}
impl Alignment {
    /// Only the caller-selected reference subset may enter this function.
    /// Positive pitch corrects an underestimated elevation, positive yaw
    /// rotates a launch toward the right. Apply the same transform to the club.
    pub fn fit(pairs: &[(Launch, Launch)]) -> Result<Self> {
        if pairs.len() < 3
            || pairs
                .iter()
                .any(|(p, t)| p[0] <= 0. || t[0] <= 0. || p.iter().chain(t).any(|x| !x.is_finite()))
        {
            return Err("need three or more valid calibration pairs".into());
        }
        let deltas = |i: usize| median(pairs.iter().map(|(p, t)| t[i] - p[i]).collect());
        Ok(Self {
            log_scale: median(pairs.iter().map(|(p, t)| (t[0] / p[0]).ln()).collect())
                .clamp(-0.18, 0.18),
            pitch_deg: deltas(1).clamp(-6., 6.),
            yaw_deg: deltas(2).clamp(-8., 8.),
        })
    }
    fn rotation(&self) -> DMat3 {
        DMat3::from_rotation_z(self.yaw_deg.to_radians())
            * DMat3::from_rotation_y(-self.pitch_deg.to_radians())
    }
}
#[derive(Clone, Debug)]
pub struct Shot {
    pub observation: Evidence,
    pub sphere: Silhouette,
    pub mat: Mat,
}
#[derive(Serialize)]
pub struct Reading {
    #[serde(flatten)]
    pub prediction: Prediction,
    pub raw: Option<Launch>,
    pub reprojection_px: Option<f64>,
    pub depth_m: f64,
    pub original_depth_m: f64,
    pub points: usize,
    pub refined: bool,
    pub trigger_s: f64,
}
impl Shot {
    pub fn geometry(&self, mode: Mode, adjust: Alignment) -> Result<(Value, [f64; 3], f64, f64)> {
        let obs = &self.observation;
        let mut cam = obs.camera.clone();
        let [x, y, d] = obs.address;
        let f = cam["focal"].as_f64().ok_or("missing focal length")?;
        let original = 2. * R * f / d;
        if !(2.0..80.).contains(&d) || (self.sphere.archived - d).abs() > 1e-6 {
            return Err("address mismatch".into());
        }
        if matches!(mode, Mode::Frozen) {
            return Ok((cam, obs.address, original, original));
        }
        let old: [[f64; 3]; 3] =
            serde_json::from_value(cam["matrix"].clone()).map_err(|e| e.to_string())?;
        let basis = if matches!(mode, Mode::Range | Mode::Ellipse) {
            DMat3::from_cols_array_2d(&old).transpose()
        } else {
            self.mat.axes(f)?
        };
        let axes = basis * adjust.rotation().transpose();
        let (x, y, z) = if matches!(mode, Mode::Mat) {
            (x, y, original)
        } else {
            let s = self.sphere;
            let diameter = if matches!(mode, Mode::Ellipse) {
                s.minor
            } else {
                s.sphere_minor
            };
            if !(5.0..45.).contains(&diameter)
                || !(0.5..=1.).contains(&s.sphere_quality)
                || (s.sphere_x - x).hypot(s.sphere_y - y) > d * 0.3
            {
                return Err("unreliable stationary silhouette".into());
            }
            // A pinhole projection of a sphere is an ellipse with minor
            // diameter 2fR / sqrt(Z^2 - R^2), even well away from the center.
            (s.sphere_x, s.sphere_y, R * (2. * f / diameter).hypot(1.))
        };
        let depth = z * adjust.log_scale.exp();
        let ray = DVec3::new((x - 479.5) / f, (269.5 - y) / f, 1.);
        let eye = -axes.transpose() * (ray * depth);
        if !eye.is_finite() || eye.y <= 0. || eye.z <= 0. {
            return Err("invalid metric camera".into());
        }
        cam["eye"] = json!(eye.to_array());
        cam["matrix"] = json!(axes.transpose().to_cols_array_2d());
        Ok((cam, [x, y, 2. * f * R / depth], depth, original))
    }
    pub fn infer(&self, model: &Heads, mode: Mode, adjust: Alignment) -> Result<Reading> {
        let (cam, a, depth_m, original_depth_m) = self.geometry(mode, adjust)?;
        let obs = &self.observation;
        let support = &obs.streak;
        let refined = matches!(mode, Mode::Streak)
            && support.len() >= 4
            && support.last().unwrap()[0] - support[0][0] >= 0.012;
        let track = if refined { support } else { &obs.ball };
        let r = Input::new(&cam, a, track, &obs.club);
        let mut prediction = model.predict(&r);
        prediction.impact_s = prediction.impact_s.map(|t| t + obs.trigger_s);
        Ok(Reading {
            prediction,
            raw: r.geometry.launch,
            reprojection_px: r.geometry.residual_px,
            depth_m,
            original_depth_m,
            points: track.len(),
            refined,
            trigger_s: obs.trigger_s,
        })
    }
}
pub type Shots = BTreeMap<String, Shot>;
pub type Labels = BTreeMap<String, Launch>;
pub type Readings = BTreeMap<String, Reading>;

/// Split whole windows by the actual presentation time of the automatic
/// trigger, not by club or outcome. All estimates of one shot stay together.
pub fn split(group: &[String], shots: &Shots, fold: Option<usize>) -> (Vec<String>, Vec<String>) {
    let mut ids = group.to_vec();
    ids.sort_by(|a, b| {
        shots[a]
            .observation
            .trigger_s
            .total_cmp(&shots[b].observation.trigger_s)
    });
    partition(ids, fold)
}
fn partition(ids: Vec<String>, fold: Option<usize>) -> (Vec<String>, Vec<String>) {
    let n = ids.len();
    let mut calibration = vec![];
    let mut check = vec![];
    for (i, id) in ids.into_iter().enumerate() {
        if fold.map_or(i < n.div_ceil(3), |k| i * 3 / n != k) {
            calibration.push(id);
        } else {
            check.push(id);
        }
    }
    (calibration, check)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn forward_calibration_precedes_evaluation_and_each_fold_is_disjoint() {
        for n in [52usize, 14] {
            let ids: Vec<_> = (0..n).map(|i| format!("s{i:02}")).collect();
            let (early, later) = partition(ids.clone(), None);
            assert_eq!(early.len(), if n == 52 { 18 } else { 5 });
            assert!(early.last() < later.first());
            let mut covered = vec![];
            for k in 0..3 {
                let (train, test) = partition(ids.clone(), Some(k));
                assert_eq!(train.len() + test.len(), n);
                assert!(test.iter().all(|id| !train.contains(id)));
                covered.extend(test);
            }
            assert_eq!(covered, ids);
        }
    }
    #[test]
    fn known_metric_scale_projected_off_axis() {
        let z = 1.21f64;
        let f = 360.;
        let d = 2. * f * R / (z * z - R * R).sqrt();
        let a = [260., 345., d * 0.9];
        let shot = Shot {
            observation: Evidence {
                camera: json!({"focal":f,"matrix":[[1.,0.,0.],[0.,0.,1.],[0.,-1.,0.]]}),
                address: a,
                ball: vec![],
                club: vec![],
                streak: vec![],
                trigger_s: 0.,
            },
            sphere: Silhouette {
                sphere_x: a[0],
                sphere_y: a[1],
                sphere_minor: d,
                sphere_quality: 1.,
                minor: d,
                archived: a[2],
            },
            mat: Mat {
                mat_up: [0., 1., 0.],
                mat_forward: [1., 0., 0.],
                implied_focal: f,
            },
        };
        let (cam, addr, depth, _) = shot.geometry(Mode::Optical, Alignment::default()).unwrap();
        assert!((depth - z).abs() < 1e-12);
        assert!((addr[2] - 2. * f * R / z).abs() < 1e-12);
        assert!((cam["eye"][1].as_f64().unwrap() - z).abs() < 1e-12);
        let mut bad = shot.clone();
        bad.sphere.sphere_quality = 0.2;
        assert!(bad.geometry(Mode::Optical, Alignment::default()).is_err());
        bad = shot;
        bad.mat.mat_up = bad.mat.mat_forward;
        assert!(bad.geometry(Mode::Optical, Alignment::default()).is_err());
    }
    #[test]
    fn transform_respects_axes_and_resists_one_outlier() {
        let pair = ([100., 0., 0.], [95., 2., -3.]);
        let a = Alignment::fit(&[pair, pair, ([70., -8., 11.], [143., 29., -21.])]).unwrap();
        assert!((a.log_scale.exp() - 0.95).abs() < 1e-10);
        let v = a.rotation() * DVec3::X;
        assert!((v.z.asin().to_degrees() - 2.).abs() < 1e-8);
        assert!((v.y.atan2(v.x).to_degrees() + 3.).abs() < 1e-8);
        assert!(Alignment::fit(&[pair]).is_err());
    }
}

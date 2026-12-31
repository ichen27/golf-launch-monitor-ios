//! Offline flight and rollout correction in the launch frame. Estimate the
//! aerodynamic coefficients and both residual models on earlier dates only.
//! Total distance reflects the reference simulator's surface conventions.
use crate::{
    impact::kernel,
    launch::{self, Air, Coefficients, Shot, HIGH, LOW, OUTPUTS},
};

pub const TARGETS: [&str; 8] = [
    OUTPUTS[0],
    OUTPUTS[1],
    OUTPUTS[2],
    OUTPUTS[3],
    OUTPUTS[4],
    "total_yd",
    "total_side_yd",
    "curve_yd",
];
pub type Target = [f64; TARGETS.len()];
type Features = [f64; 5];
const AIR_GAMMA: f64 = 1.;
const ROLL_GAMMA: f64 = 0.35;
const RIDGE: f64 = 0.02;

struct Input {
    features: Features,
    baseline: [f64; 5],
    air_scale: [f64; 5],
    roll_scale: [f64; 2],
    sign: f64,
    heading: f64,
}

// Rotate a lateral displacement using the positive forward component.
// Use -heading to convert an observed side measurement into curve.
fn rotate(distance: f64, side: f64, heading: f64) -> f64 {
    let forward = (distance * distance - side * side).max(0.).sqrt();
    side * heading.cos() + forward * heading.sin()
}

fn weight(a: &Features, b: &Features, gamma: f64) -> f64 {
    let squared: f64 = a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum();
    (-gamma * squared).exp()
}

fn fit_kernel<const N: usize>(
    centers: &[Features],
    gamma: f64,
    outputs: &mut [[f64; N]],
) -> Result<(), String> {
    // Kernel ridge in dual form. Each training shot is a center, including
    // repeated launches. The diagonal penalty keeps the system definite.
    let gram = centers
        .iter()
        .enumerate()
        .map(|(i, x)| {
            let mut row: Vec<_> = centers[..i].iter().map(|y| weight(x, y, gamma)).collect();
            row.push(1. + RIDGE);
            row
        })
        .collect();
    kernel::solve(gram, outputs)
}

struct Fit {
    centers: Vec<Features>,
    air: Vec<[f64; 5]>,
    roll: Vec<[f64; 2]>,
}

/// Fixed regulation-ball coefficients plus fitted air and rollout kernels.
pub struct FlightTransfer {
    coefficients: Coefficients,
    fit: Option<Fit>,
}

impl FlightTransfer {
    pub fn new(coefficients: Coefficients) -> Result<Self, String> {
        if (0..5).any(|i| !(LOW[i]..=HIGH[i]).contains(&coefficients[i])) {
            return Err("invalid aerodynamic coefficients".into());
        }
        Ok(Self {
            coefficients,
            fit: None,
        })
    }

    fn input(&self, shot: Shot) -> Result<Input, String> {
        if !launch::valid_launch(shot) {
            return Err("expected finite forward airborne launch".into());
        }
        let [speed, up, heading, rpm, tilt] = shot;
        let baseline = launch::simulate(
            [speed, up, 0., rpm, tilt.abs()],
            Air::Regulation(self.coefficients),
            0.015,
            0.,
            None,
        )?
        .landing;
        let angle = tilt.to_radians();
        let bend = angle.sin().abs();
        let scale = (speed / 90.).powi(2).min(3.);
        Ok(Input {
            features: [
                speed / 60.,
                up / 27.,
                rpm / 4000.,
                angle.cos(),
                baseline[4] / 45.,
            ],
            baseline,
            air_scale: [scale, scale * (0.1 + bend), scale, scale, scale],
            roll_scale: [1., 0.05 + bend],
            sign: if rpm == 0. || tilt == 0. || tilt.abs() == 180. {
                0.
            } else {
                tilt.signum()
            },
            heading: heading.to_radians(),
        })
    }

    /// Fit matching launch and reference rows in [TARGETS] order. The last
    /// field (observed curve) is reserved for independent scoring.
    pub fn fit(&mut self, launches: &[Shot], targets: &[Target]) -> Result<&mut Self, String> {
        if launches.is_empty() || launches.len() != targets.len() {
            return Err("expected one target per launch and at least one launch".into());
        }
        let mut centers = Vec::with_capacity(launches.len());
        let mut air = Vec::with_capacity(launches.len());
        let mut roll = Vec::with_capacity(launches.len());
        for (&shot, y) in launches.iter().zip(targets) {
            let [carry, side, peak, hang, landing, total, total_side, _] = *y;
            if !y.iter().all(|x| x.is_finite())
                || side.abs() > carry + 1e-6
                || total_side.abs() > total + 1e-6
                || peak < 0.
                || hang <= 0.
                || !(0.0..=90.).contains(&landing)
            {
                return Err("invalid flight measurements".into());
            }
            let x = self.input(shot)?;
            let curve = rotate(carry, side, -x.heading);
            let end_curve = rotate(total, total_side, -x.heading);
            let measured = [carry, x.sign * curve, peak, hang, landing];
            centers.push(x.features);
            air.push(std::array::from_fn(|j| {
                (measured[j] - x.baseline[j]) / x.air_scale[j]
            }));
            roll.push([
                total - carry,
                x.sign * (end_curve - curve) / x.roll_scale[1],
            ]);
        }
        fit_kernel(&centers, AIR_GAMMA, &mut air)?;
        fit_kernel(&centers, ROLL_GAMMA, &mut roll)?;
        self.fit = Some(Fit { centers, air, roll });
        Ok(self)
    }

    /// Predict [TARGETS] from mph, elevation, direction, rpm and signed tilt.
    pub fn predict(&self, launches: &[Shot]) -> Result<Vec<Target>, String> {
        let fit = self
            .fit
            .as_ref()
            .ok_or("fit the flight estimator before predicting")?;
        if launches.is_empty() {
            return Err("expected at least one launch".into());
        }
        launches
            .iter()
            .map(|&shot| {
                let x = self.input(shot)?;
                let mut air = [0.; 5];
                let mut roll = [0.; 2];
                for ((c, a), r) in fit.centers.iter().zip(&fit.air).zip(&fit.roll) {
                    let wa = weight(&x.features, c, AIR_GAMMA);
                    let wr = weight(&x.features, c, ROLL_GAMMA);
                    for (v, k) in air.iter_mut().zip(a) {
                        *v += wa * k;
                    }
                    for (v, k) in roll.iter_mut().zip(r) {
                        *v += wr * k;
                    }
                }
                for (i, v) in air.iter_mut().enumerate() {
                    *v = x.baseline[i] + *v * x.air_scale[i];
                }
                for (v, s) in roll.iter_mut().zip(x.roll_scale) {
                    *v *= s;
                }
                let carry = air[0].max(0.01);
                let curve = (x.sign * air[1]).clamp(-carry, carry);
                let total = carry + roll[0].max(0.);
                let end_curve = (curve + x.sign * roll[1]).clamp(-total, total);
                let prediction = [
                    carry,
                    rotate(carry, curve, x.heading),
                    air[2].max(0.),
                    air[3].max(0.),
                    air[4].clamp(0., 90.),
                    total,
                    rotate(total, end_curve, x.heading),
                    curve,
                ];
                if !prediction.iter().all(|v| v.is_finite()) {
                    return Err("nonfinite transfer prediction".into());
                }
                Ok(prediction)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;

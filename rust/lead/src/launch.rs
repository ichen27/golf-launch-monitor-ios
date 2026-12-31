//! Flat-ground flight in forward, right, up coordinates. Distances and
//! velocities are SI inside the solver. Practice-ball laws are uncalibrated.
use crate::flight::{air_acceleration, G};
use glam::DVec3 as V;
use std::f64::consts::PI;

mod cli;
pub use cli::run;
#[cfg(test)]
mod tests;

/// Ball speed in mph, elevation and heading in degrees, spin in rpm, tilt in degrees.
pub type Shot = [f64; 5];
pub type Coefficients = [f64; 5];
pub type Trace = Vec<[f64; 4]>;
pub const RADIUS: f64 = 0.021335;
pub const INITIAL: Coefficients = [0.21, 0.18, 0.10, 1.6, 3.];
pub const LOW: Coefficients = [0.12, 0., 0., 0.4, 0.25];
pub const HIGH: Coefficients = [0.38, 0.55, 0.35, 3., 10.];
pub const OUTPUTS: [&str; 5] = [
    "carry_yd",
    "carry_side_yd",
    "max_height_ft",
    "hang_time_s",
    "landing_angle_deg",
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResultAtGround {
    /// Radial carry and side in yards, peak in feet, time in seconds, descent in degrees.
    pub landing: [f64; 5],
    /// Signed downrange yards. A valid launch can land behind the tee.
    pub forward: f64,
    /// Speed at first landing in metres per second.
    pub speed: f64,
}

pub fn valid_launch([speed, up, heading, rpm, tilt]: Shot) -> bool {
    speed > 0.
        && speed <= 230.
        && up > 0.
        && up < 90.
        && heading.abs() < 90.
        && (0.0..=16000.).contains(&rpm)
        && tilt.abs() <= 180.
}

#[derive(Clone, Copy, Debug)]
pub struct Initial {
    pub velocity: V,
    pub axis: V,
    pub rim: f64,
}

pub(crate) fn initial([mph, up, heading, rpm, tilt]: Shot) -> Initial {
    let (sb, cb) = heading.to_radians().sin_cos();
    let (sp, cp) = up.to_radians().sin_cos();
    let forward = V::new(cb * cp, sb * cp, sp);
    let right = V::new(-sb, cb, 0.);
    let (sa, ca) = tilt.to_radians().sin_cos();
    Initial {
        velocity: forward * (mph * 0.44704),
        axis: -ca * right + sa * forward.cross(right),
        rim: rpm / (30. / PI) * RADIUS,
    }
}

#[derive(Clone, Copy, Debug)]
pub struct FoamAir {
    pub grams: f64,
    pub diameter_mm: f64,
    /// Texture ranges from smooth (zero) to textured (one).
    pub surface: f64,
    pub wind_forward: f64,
    pub wind_right: f64,
    pub decay: f64,
}

impl FoamAir {
    pub fn new(grams: f64, diameter_mm: f64) -> Self {
        Self {
            grams,
            diameter_mm,
            surface: 0.5,
            wind_forward: 0.,
            wind_right: 0.,
            decay: 0.24,
        }
    }

    fn valid(self) -> bool {
        (3.0..=14.).contains(&self.grams)
            && (40.0..=45.).contains(&self.diameter_mm)
            && (0.0..=1.).contains(&self.surface)
            && self.wind_forward.abs() <= 20.
            && self.wind_right.abs() <= 20.
            && (0.0..=2.).contains(&self.decay)
    }
}

#[derive(Clone, Copy)]
pub enum Air<'a> {
    Regulation(Coefficients),
    Foam(FoamAir),
    /// Given relative airspeed and spin ratio, return drag and lift coefficients.
    Law(&'a dyn Fn(f64, f64) -> (f64, f64)),
}

impl Default for Air<'_> {
    fn default() -> Self {
        Self::Regulation(INITIAL)
    }
}

pub struct Dynamics<'a> {
    initial: Initial,
    air: Air<'a>,
}

impl<'a> Dynamics<'a> {
    pub fn new(x: Shot, air: Air<'a>) -> Result<Self, String> {
        if !valid_launch(x) {
            return Err("shot outside forward airborne bounds".into());
        }
        let mut initial = initial(x);
        match air {
            Air::Regulation(c) if (0..5).any(|i| !(LOW[i]..=HIGH[i]).contains(&c[i])) => {
                return Err("invalid aerodynamic coefficients".into())
            }
            Air::Foam(f) => {
                if !f.valid() {
                    return Err("invalid practice ball or weather".into());
                }
                initial.rim *= f.diameter_mm / 2000. / RADIUS;
            }
            _ => {}
        }
        Ok(Self { initial, air })
    }

    pub fn initial(&self) -> Initial {
        self.initial
    }

    pub fn acceleration(&self, v: V, t: f64) -> V {
        let (v, decay) = match self.air {
            Air::Foam(f) => (v - V::new(f.wind_forward, f.wind_right, 0.), f.decay),
            _ => (v, 0.04),
        };
        let speed = v.length().max(1e-7);
        let ratio = (self.initial.rim * (-decay * t).exp() / speed).min(0.6);
        let (drag, lift, radius, mass) = match self.air {
            Air::Regulation([a, b, c, d, e]) => {
                return air_acceleration(
                    v,
                    self.initial.axis,
                    [a, b, c, d, e, 0., 0.],
                    [1.; 2],
                    speed,
                    ratio,
                );
            }
            Air::Law(law) => {
                let (drag, lift) = law(speed, ratio);
                (drag, lift, RADIUS, 0.04593)
            }
            Air::Foam(f) => {
                let radius = f.diameter_mm / 2000.;
                let reynolds = speed * 2. * radius / 1.5e-5;
                let transition = 140000. - 85000. * f.surface;
                let drag = 0.48
                    - (0.10 + 0.16 * f.surface) / (1. + (transition / reynolds).powi(4))
                    + 0.08 * ratio;
                let lift = (0.6 + 0.6 * f.surface) * ratio / (1. + 3. * ratio);
                (drag, lift, radius, f.grams / 1000.)
            }
        };
        let scale = 0.5 * 1.184 * PI * radius * radius / mass;
        scale * speed * (lift * self.initial.axis.cross(v) - drag * v) - G * V::Z
    }

    fn validate_step(&self, dt: f64, minimum: f64) -> Result<(), String> {
        let limit = if matches!(self.air, Air::Foam(_)) {
            0.01
        } else {
            0.1
        };
        if !(minimum..=limit).contains(&dt) {
            return Err("invalid integration step".into());
        }
        Ok(())
    }

    /// Advance by one explicit midpoint step. This does not stop at the ground.
    pub fn step(&self, p: V, v: V, t: f64, dt: f64) -> Result<(V, V), String> {
        // A fractional first exposure may be shorter than a full integration step.
        self.validate_step(dt, 0.)?;
        if !p.is_finite() || !v.is_finite() || !t.is_finite() || t < 0. {
            return Err("invalid flight state".into());
        }
        let (q, w) = midpoint(p, v, t, dt, &|v, t| self.acceleration(v, t));
        if !q.is_finite() || !w.is_finite() {
            return Err("nonfinite air response".into());
        }
        Ok((q, w))
    }
}

fn midpoint(p: V, v: V, t: f64, dt: f64, acc: &impl Fn(V, f64) -> V) -> (V, V) {
    let mid = v + (dt * 0.5) * acc(v, t);
    (p + dt * mid, v + dt * acc(mid, t + dt * 0.5))
}

// Shared with the calibrated air studies. Resolve the crossing analytically,
// including flights shorter than a single midpoint step.
pub(crate) fn integrate(
    mut v: V,
    dt: f64,
    tee_m: f64,
    mut trace: Option<&mut Trace>,
    acc: impl Fn(V, f64) -> V,
) -> Result<ResultAtGround, String> {
    let mut p = tee_m * V::Z;
    let mut peak = tee_m;
    if let Some(path) = &mut trace {
        path.push([0., 0., 0., tee_m]);
    }
    for i in 0..(20. / dt).ceil() as usize {
        let t = i as f64 * dt;
        let (q, w) = midpoint(p, v, t, dt, &acc);
        peak = peak.max(q.z);
        if q.z <= 0. {
            let az = (w.z - v.z) / dt;
            let terminal = (v.z * v.z - 2. * az * p.z).max(0.).sqrt();
            let h = if v.z > 0. {
                (v.z + terminal) / (-az).max(1e-10)
            } else {
                2. * p.z / (terminal - v.z).max(1e-10)
            }
            .clamp(0., dt);
            let delta = (h / dt) * (w - v);
            let end = p + h * (v + 0.5 * delta);
            let speed = v + delta;
            if !end.is_finite() || !speed.is_finite() {
                return Err("nonfinite landing".into());
            }
            let horizontal = speed.x.hypot(speed.y);
            if let Some(path) = trace {
                path.push([t + h, end.x, end.y, 0.]);
            }
            return Ok(ResultAtGround {
                landing: [
                    end.x.hypot(end.y) / 0.9144,
                    end.y / 0.9144,
                    peak / 0.3048,
                    t + h,
                    (-speed.z).atan2(horizontal).to_degrees(),
                ],
                forward: end.x / 0.9144,
                speed: horizontal.hypot(speed.z),
            });
        }
        if let Some(path) = &mut trace {
            path.push([t + dt, q.x, q.y, q.z]);
        }
        p = q;
        v = w;
    }
    Err("no aerodynamic landing within twenty seconds".into())
}

pub fn simulate(
    shot: Shot,
    air: Air,
    dt: f64,
    tee_m: f64,
    trace: Option<&mut Trace>,
) -> Result<ResultAtGround, String> {
    if !(0.0..=0.09).contains(&tee_m) {
        return Err("invalid tee height".into());
    }
    let flight = Dynamics::new(shot, air)?;
    flight.validate_step(dt, 0.0001)?;
    integrate(flight.initial.velocity, dt, tee_m, trace, |v, t| {
        flight.acceleration(v, t)
    })
}

/// Provide one shared set of conditions and tee height, or one per shot.
/// Each trajectory stops at its own first landing.
pub fn batch(
    shots: &[Shot],
    air: &[Air],
    dt: f64,
    tee_m: &[f64],
) -> Result<Vec<ResultAtGround>, String> {
    if shots.is_empty()
        || [air.len(), tee_m.len()]
            .into_iter()
            .any(|n| n != 1 && n != shots.len())
    {
        return Err("expected one or more launches and matching conditions".into());
    }
    shots
        .iter()
        .enumerate()
        .map(|(i, &shot)| simulate(shot, air[i % air.len()], dt, tee_m[i % tee_m.len()], None))
        .collect()
}

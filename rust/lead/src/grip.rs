//! Prescribed-grip comparison. An isotropic first bending mode constrains
//! the point mass to a sphere around the grip. No contact or torsion.
use glam::{DQuat as Q, DVec3 as V};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    f64::consts::{PI, TAU},
    path::Path,
};

mod spline;
use spline::Segment;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
/// Time in seconds, XYZ meters, then a grip-to-world quaternion in XYZW order.
pub type Sample = [f64; 8];

#[derive(Clone, Copy, Serialize)]
pub struct Club {
    pub length_m: f64,
    pub head_kg: f64,
    pub loft_deg: f64,
    pub frequency_hz: f64,
    pub damping_ratio: f64,
}

pub const DRIVER: Club = Club {
    length_m: 1.05,
    head_kg: 0.203,
    loft_deg: 15.,
    frequency_hz: 6.,
    damping_ratio: 0.10,
};
pub const IRON: Club = Club {
    length_m: 0.85,
    head_kg: 0.266,
    loft_deg: 25.,
    frequency_hz: 7.5,
    damping_ratio: 0.12,
};
const CLUBS: [(&str, Club); 2] = [("Driver", DRIVER), ("7 Iron", IRON)];
const GRAVITY: V = V::new(0., 0., -9.80665);

#[derive(Clone, Copy)]
pub struct Head {
    pub position_m: V,
    pub velocity_m_s: V,
    pub orientation_xyzw: Q,
}

pub struct Frame {
    pub time_s: f64,
    pub rigid: Head,
    pub flexible: Head,
    pub bend_rad: f64,
    pub strain_j: f64,
}

pub fn synthetic(name: &str) -> Result<Vec<Sample>> {
    let (end, rate): (f64, f64) = match name {
        "Driver" => (-2., 40.),
        "7 Iron" => (4., 38.),
        _ => return Err("Unknown club".into()),
    };
    Ok((0..=110)
        .map(|i| {
            let u = i as f64 / 110.;
            let theta = end.to_radians() + rate * 0.11 * (1.0 - u + (PI * u).sin() / PI);
            let q = Q::from_rotation_y(theta);
            [
                0.22 * u,
                -0.4 * (theta / 3.).sin(),
                0.03 * u.powi(3),
                1.,
                q.x,
                q.y,
                q.z,
                q.w,
            ]
        })
        .collect())
}

struct Mode {
    length: f64,
    stiffness: f64,
    damping: f64,
}

type State = [V; 2];

fn add(a: State, b: State, h: f64) -> State {
    [a[0] + h * b[0], a[1] + h * b[1]]
}

impl Mode {
    fn derivative(&self, s: &Segment, t: f64, [n, dn]: State) -> State {
        let (q, omega, accel) = s.at(t / s.h);
        let drive = (GRAVITY - accel) / self.length + self.stiffness * (q * V::NEG_Z)
            - self.damping * (dn - omega.cross(n));
        [dn, drive - (n.dot(drive) + dn.length_squared()) * n]
    }

    fn step(&self, s: &Segment, t: f64, y: State, h: f64) -> State {
        let a = self.derivative(s, t, y);
        let b = self.derivative(s, t + h / 2., add(y, a, h / 2.));
        let c = self.derivative(s, t + h / 2., add(y, b, h / 2.));
        let d = self.derivative(s, t + h, add(y, c, h));
        add(
            y,
            std::array::from_fn(|i| a[i] + 2. * (b[i] + c[i]) + d[i]),
            h / 6.,
        )
    }

    fn integrate(&self, s: &Segment, mut y: State, max_step: f64) -> Result<State> {
        // End every solve exactly at a measured knot. Step doubling gives
        // an error estimate for each vector and a higher-order correction.
        let mut t = 0.;
        let mut h = max_step.min(s.h);
        while t < s.h {
            h = h.min(s.h - t);
            if t + h <= t || h < 1e-13 {
                return Err("Grip integration step underflow".into());
            }
            let coarse = self.step(s, t, y, h);
            let mid = self.step(s, t, y, h / 2.);
            let fine = self.step(s, t + h / 2., mid, h / 2.);
            let correction: State = std::array::from_fn(|i| (fine[i] - coarse[i]) / 15.);
            let mut error: f64 = 0.;
            for i in 0..2 {
                let scale = 1e-13 + 1e-11 * fine[i].length().max(y[i].length());
                let ratio = correction[i].length() / scale;
                if !ratio.is_finite() {
                    return Err("Nonfinite shaft state".into());
                }
                error = error.max(ratio);
            }
            if error <= 1. {
                y = add(fine, correction, 1.);
                t = if s.h - (t + h) < 1e-13 { s.h } else { t + h };
            }
            h = (h * (0.9 * error.powf(-0.2)).clamp(0.2, 3.)).min(max_step);
        }
        Ok(y)
    }
}

pub fn replay(data: &[Sample], club: Club, max_step: f64) -> Result<Vec<Frame>> {
    if !(club.length_m > 0.
        && club.length_m <= 2.
        && club.head_kg > 0.
        && club.head_kg <= 1.
        && (0.0..90.0).contains(&club.loft_deg)
        && club.frequency_hz > 0.
        && club.frequency_hz <= 200.
        && (0.0..=1.0).contains(&club.damping_ratio))
    {
        return Err("Invalid club or modal parameters".into());
    }
    if !max_step.is_finite() || max_step <= 0. {
        return Err("Expected a positive finite integration step".into());
    }
    if data.len() < 4
        || data.iter().flatten().any(|n| !n.is_finite())
        || data.windows(2).any(|s| s[1][0] <= s[0][0])
        || data[data.len() - 1][0] - data[0][0] > 10.
        || data
            .iter()
            .any(|s| (Q::from_slice(&s[4..]).length() - 1.).abs() > 1.1e-4)
    {
        return Err("Expected at least four finite grip samples, increasing times spanning at most 10 s, and unit quaternions".into());
    }
    let segments = spline::segments(data)?;
    let wn = TAU * club.frequency_hz;
    let mode = Mode {
        length: club.length_m,
        stiffness: wn * wn,
        damping: 2. * club.damping_ratio * wn,
    };
    let (q, omega, _) = segments[0].at(0.);
    let initial = q * V::NEG_Z;
    let mut state = [initial, omega.cross(initial)];
    let mut frames = Vec::with_capacity(data.len());
    for (i, sample) in data.iter().enumerate() {
        let (orientation, omega, velocity) = if i == 0 {
            (q, omega, segments[0].start)
        } else {
            let s = &segments[i - 1];
            state = mode.integrate(s, state, max_step)?;
            let (q, omega, _) = s.at(1.);
            (q, omega, s.end)
        };
        let [n, dn] = state;
        let rest = orientation * V::NEG_Z;
        let alignment = rest.dot(n);
        if !alignment.is_finite()
            || alignment < 30_f64.to_radians().cos()
            || (n.length() - 1.).abs() > 1.1e-5
        {
            return Err("Excessive shaft bend or numerical drift".into());
        }
        let cross = rest.cross(n);
        let bend = Q::from_xyzw(cross.x, cross.y, cross.z, 1. + alignment).normalize();
        let head = |d: V, rate: V, rotation: Q| Head {
            position_m: V::from_slice(&sample[1..4]) + mode.length * d,
            velocity_m_s: velocity + mode.length * rate,
            orientation_xyzw: rotation,
        };
        frames.push(Frame {
            time_s: sample[0] - data[0][0],
            rigid: head(rest, omega.cross(rest), orientation),
            flexible: head(n, dn, bend * orientation),
            bend_rad: 2. * cross.length().atan2(1. + alignment),
            strain_j: club.head_kg * (mode.length * wn).powi(2) * (1. - alignment).max(0.),
        });
    }
    Ok(frames)
}

pub fn delivery(head: Head, club: Club) -> Value {
    let v = head.velocity_m_s;
    let (sin, cos) = club.loft_deg.to_radians().sin_cos();
    let face = head.orientation_xyzw * V::new(cos, 0., sin);
    let azimuth = |a: V| (a.x.hypot(a.y) >= 1e-9).then(|| (-a.y).atan2(a.x).to_degrees());
    let elevation = |a: V| (a.length() >= 1e-9).then(|| a.z.atan2(a.x.hypot(a.y)).to_degrees());
    json!({"speed_m_s":v.length(),"path_deg":azimuth(v),"attack_deg":elevation(v),
        "face_deg":azimuth(face),"dynamic_loft_deg":elevation(face)})
}

pub fn compare(samples: &[Sample], club: Club) -> Result<Value> {
    let trace = replay(samples, club, 0.002)?;
    let end = trace.last().unwrap();
    let bend = trace.iter().map(|f| f.bend_rad).fold(0., f64::max);
    let strain = trace.iter().map(|f| f.strain_j).fold(0., f64::max);
    Ok(json!({"assumed_club":club,"end_time_s":end.time_s,
        "max_bend_deg":bend.to_degrees(),
        "final_offset_mm":1000.*end.flexible.position_m.distance(end.rigid.position_m),
        "peak_strain_j":strain,"rigid":delivery(end.rigid,club),"flexible":delivery(end.flexible,club)}))
}

fn read(path: &Path) -> Result<Vec<Sample>> {
    let mut reader = csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .comment(Some(b'#'))
        .from_path(path)?;
    reader
        .records()
        .map(|record| {
            let record = record?;
            if record.len() != 8 {
                return Err("Expected eight columns per grip sample".into());
            }
            Ok(record.deserialize(None)?)
        })
        .collect()
}

fn report(args: &[String]) -> Result<Value> {
    let mut club = None;
    let mut grip = None;
    let (pairs, remainder) = args.as_chunks::<2>();
    for pair in pairs {
        match pair[0].as_str() {
            "--club" if club.is_none() => club = Some(pair[1].as_str()),
            "--grip" if grip.is_none() => grip = Some(Path::new(&pair[1])),
            _ => return Err("Expected grip [--club Driver|'7 Iron'] [--grip CSV]".into()),
        }
    }
    if !remainder.is_empty() || (grip.is_some() && club.is_none()) {
        return Err("Supply a club with any grip path and a value for each option".into());
    }
    let mut cases = serde_json::Map::new();
    let (mut offset, mut delta) = (0., 0.);
    for (name, c) in CLUBS {
        if club.is_some_and(|n| n != name) {
            continue;
        }
        let samples = if let Some(path) = grip {
            read(path)?
        } else {
            synthetic(name)?
        };
        let case = compare(&samples, c)?;
        offset += case["final_offset_mm"].as_f64().unwrap();
        delta += case["flexible"]["speed_m_s"].as_f64().unwrap()
            - case["rigid"]["speed_m_s"].as_f64().unwrap();
        cases.insert(name.into(), case);
    }
    if cases.is_empty() {
        return Err("Unknown club".into());
    }
    let n = cases.len();
    let source = if grip.is_some() {
        "supplied grip"
    } else {
        "synthetic grip"
    };
    Ok(json!({"source":source,"calibrated":false,"cases":cases,
        "summary":{"paths":n,"mean_offset_mm":offset/n as f64,"mean_speed_delta_m_s":delta/n as f64}}))
}

pub fn run(args: &[String]) -> Result<()> {
    println!("{}", serde_json::to_string_pretty(&report(args)?)?);
    Ok(())
}

#[cfg(test)]
mod tests;

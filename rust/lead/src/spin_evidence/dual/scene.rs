//! Historical calibrated ray tracing. Engine events interpolate their measured
//! route directly. The launch-only demonstration has its own inferred impact arc.
use super::{capture, Camera, Result, Value};
use crate::{
    impact::contact::forest::Mt19937,
    launch::{self, Air, Dynamics, Shot, RADIUS},
    spin_evidence::simulation::direction,
};
use glam::{DMat3 as M, DQuat, DVec3 as V};

pub mod impact;
mod matrix;
mod render;
pub use render::{Appearance, Frame, Renderer};

#[derive(Clone, Copy)]
pub struct Pose {
    pub ball: V,
    pub turn: M,
    pub head: V,
    pub face: M,
    pub shaft: V,
}

enum Arc {
    Matrix {
        rate: f64,
        recoil: V,
        local_center: V,
        downswing: Option<f64>,
        decay: f64,
    },
    Inferred {
        before: f64,
        after: f64,
    },
    Delivery {
        rate: f64,
        recoil: V,
        local_center: V,
    },
}

pub struct Swing {
    pub radius: f64,
    pub twist: V,
    pub net: Option<f64>,
    pub origin: V,
    pub axis: V,
    pub omega: f64,
    pub club: i32,
    center: V,
    basis: M,
    arm: V,
    hinge: V,
    shaft: V,
    texture: M,
    arc: Arc,
    route: Vec<[f64; 4]>,
    miss: bool,
}

fn texture(seed: u32) -> M {
    // The original rotation used the legacy MT Gaussian pair generator.
    let mut rng = Mt19937::new(seed);
    let mut draw = || {
        let a = (rng.draw() >> 5) as u64;
        let b = (rng.draw() >> 6) as u64;
        ((a << 26) | b) as f64 / 9007199254740992.
    };
    let mut pair = || loop {
        let (a, b) = (2. * draw() - 1., 2. * draw() - 1.);
        let n = a * a + b * b;
        if 0. < n && n < 1. {
            let k = (-2. * n.ln() / n).sqrt();
            break [b * k, a * k];
        }
    };
    let [x, y] = pair();
    let [z, w] = pair();
    M::from_quat(DQuat::from_xyzw(x, y, z, w).normalize())
}

pub(super) fn equipment(key: &str) -> Result<(i32, f64, f64)> {
    let kind = if key == "Driver"
        || key.ends_with('W') && key.as_bytes()[0].is_ascii_digit()
        || key.ends_with('H')
    {
        0
    } else if key.ends_with('i') || key == "Putter" {
        1
    } else {
        2
    };
    if let Some((_, [_, _, length, mass])) = crate::portrait::clubs()
        .into_iter()
        .find(|(name, _)| name == key)
    {
        return Ok((kind, length, mass));
    }
    if let Some(n) = key.strip_suffix('W').and_then(|s| s.parse::<f64>().ok()) {
        return Ok((0, 1.092 - 0.008 * (n - 3.), 0.207 + 0.003 * n));
    }
    if let Some(n) = key.strip_suffix('H').and_then(|s| s.parse::<f64>().ok()) {
        return Ok((0, 1.035 - 0.0127 * (n - 2.), 0.225 + 0.004 * n));
    }
    if let Some(n) = key.strip_suffix('°').and_then(|s| {
        s.trim_start_matches(|c: char| c.is_ascii_alphabetic())
            .parse::<f64>()
            .ok()
    }) {
        return Ok((2, 0.908 - 0.0016 * (n - 46.), 0.291));
    }
    Err("unknown engine equipment".into())
}

pub fn event_tee(event: &Value) -> Result<Option<f64>> {
    let declared = event.get("teeMM");
    let configured = event["config"].get("teeMM");
    if declared.is_none() && configured.is_none() {
        return Ok(None);
    }
    let mm = declared
        .and_then(Value::as_u64)
        .filter(|&v| v <= 102)
        .ok_or("expected event tee height in whole mm up to 102")?;
    if configured.is_some_and(|v| v.as_u64() != Some(mm)) {
        return Err("event and flight tee heights disagree".into());
    }
    Ok(Some(mm as f64 / 1000.))
}

pub(super) fn number(d: &Value, key: &str) -> Result<f64> {
    d[key]
        .as_f64()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("invalid {key}"))
}
pub(super) fn shot(event: &Value) -> Result<Shot> {
    let l = &event["launch"];
    Ok([
        number(l, "speed")?,
        number(l, "loft")?,
        number(l, "direction")?,
        number(l, "spin")?,
        number(l, "axis")?,
    ])
}
impl Swing {
    /// Preserve the engine trajectory for a practice swing without contact.
    pub fn disable_recoil(&mut self) {
        if let Arc::Delivery { recoil, .. } = &mut self.arc {
            *recoil = V::ZERO;
        }
    }

    pub fn engine(event: &Value, seed: u32, tee: f64, miss: bool) -> Result<Self> {
        if !tee.is_finite()
            || event_tee(event)?.is_some_and(|declared| (tee - declared).abs() > 1e-9)
        {
            return Err("camera and event tee height mismatch".into());
        }
        let key = capture::club_name(event["club"].as_str().ok_or("missing club")?)?;
        let (club, length, mass) = equipment(&key)?;
        let origin = V::Z * (RADIUS + tee);
        let launch = shot(event)?;
        let d = &event["delivery"];
        let path = number(d, "path")?;
        let speed = number(d, "clubSpeed")?;
        if launch[0] <= 0. || speed <= 0. || launch[3] < 0. {
            return Err("invalid launch or delivery".into());
        }
        let velocity = direction(path, number(d, "attack")?) * speed * 0.44704;
        let face = number(d, "face")?;
        let normal = direction(face, number(d, "dynamicLoft")?);
        let lateral = direction(face + 90., 0.);
        let basis = M::from_cols(normal, lateral, normal.cross(lateral));
        let local_center = if club == 0 {
            V::new(-0.04, 0., 0.)
        } else {
            V::new(-0.008, 0., 0.013)
        };
        let mut contact = origin
            - normal * RADIUS
            - basis * V::new(0., number(d, "side")?, number(d, "height")?) / 1000.;
        if miss {
            contact += V::new(0., 0.16, 0.055);
        }
        let center = contact + basis * local_center;
        let shaft = direction(path - 90., 57. + 10. * (1.15 - length));
        let hinge = velocity
            .cross(shaft)
            .try_normalize()
            .ok_or("invalid swing plane")?;
        let arm = velocity.cross(hinge).normalize() * (length + 0.48);
        let initial = launch::initial(launch);
        let recoil = if miss {
            V::ZERO
        } else {
            -initial.velocity * 0.04593 / mass
        };
        let arc = Arc::Delivery {
            rate: velocity.length() / arm.length(),
            recoil,
            local_center,
        };
        let rows: Vec<[f64; 5]> =
            serde_json::from_value(event["path"].clone()).map_err(|_| "invalid trajectory")?;
        if rows.len() < 2
            || rows[0][..4].iter().any(|v| v.abs() > 1e-8)
            || rows.windows(2).any(|q| q[0][0] >= q[1][0])
        {
            return Err("expected ascending trajectory beginning at impact".into());
        }
        let settings = &event["config"]["settings"];
        let grade = |k| {
            if settings.get(k).is_some() {
                number(settings, k)
            } else {
                Ok(0.)
            }
        };
        let (a, b) = (grade("grade")?, grade("crossGrade")?);
        let route = rows
            .into_iter()
            .map(|[t, x, y, z, _]| [t, x, y, z + (a * x + b * y) / 100.])
            .collect();
        Ok(Self {
            radius: RADIUS,
            twist: V::ZERO,
            net: None,
            origin,
            axis: initial.axis,
            omega: if miss {
                0.
            } else {
                launch[3] * std::f64::consts::PI / 30.
            },
            club,
            center,
            basis,
            arm,
            hinge,
            shaft,
            texture: texture(seed),
            arc,
            route,
            miss,
        })
    }

    /// The launch-only benchmark estimates a possible face normal by inverting
    /// the uniform solid sphere impulse. It has no measured club delivery.
    pub fn inferred(shot: Shot, air: Air<'_>, miss: bool, detailed: bool) -> Result<Self> {
        let physics = Dynamics::new(shot, air)?;
        let initial = physics.initial();
        let mut v = initial.velocity;
        let angle = (0.4 * initial.rim / v.length()).asin();
        if !angle.is_finite() {
            return Err("cannot infer a compatible face normal".into());
        }
        let normal = M::from_axis_angle(initial.axis, angle) * v.normalize();
        let loft = normal.z.asin().to_degrees();
        let club = if loft < 18. {
            0
        } else if loft < 35. {
            1
        } else {
            2
        };
        let origin = V::Z * (RADIUS + if club == 0 { 0.035 } else { 0.002 });
        let lateral = V::Z.cross(normal).normalize();
        let basis = M::from_cols(normal, lateral, normal.cross(lateral));
        let mut center = origin - RADIUS * normal;
        if miss {
            center += V::new(0., 0.18, 0.04);
        }
        let mass = [if detailed { 0.203 } else { 0.2 }, 0.26, 0.295][club];
        let restitution = [0.8, 0.76, 0.72][club];
        let before = v.dot(normal) * (1. + 0.04593 / mass) / ((1. + restitution) * normal.x);
        let after = if miss {
            before
        } else {
            before - 0.04593 * v.x / mass
        };
        let inclination = if detailed {
            [58.5f64, 62., 64.]
        } else {
            [54., 61., 65.]
        }[club]
            .to_radians();
        let radial = V::new(0., inclination.cos(), -inclination.sin());
        let arm = radial * [1.55, 1.42, 1.35][club];
        let mut route = vec![[0.; 4]];
        let mut p = V::ZERO;
        let dt = 1. / 1920.;
        for i in 0..272 {
            (p, v) = physics.step(p, v, i as f64 * dt, dt)?;
            route.push([(i + 1) as f64 * dt, p.x, p.y, p.z]);
        }
        Ok(Self {
            radius: RADIUS,
            twist: V::ZERO,
            net: None,
            origin,
            axis: initial.axis,
            omega: if miss { 0. } else { initial.rim / RADIUS },
            club: club as i32,
            center,
            basis,
            arm,
            hinge: radial.cross(V::X),
            shaft: -radial,
            texture: M::IDENTITY,
            arc: Arc::Inferred { before, after },
            route,
            miss,
        })
    }

    pub fn preroll_limit(&self) -> f64 {
        match self.arc {
            Arc::Inferred { .. } | Arc::Matrix { .. } => f64::INFINITY,
            Arc::Delivery { rate, .. } => 1.8 / rate,
        }
    }

    pub fn last_time(&self) -> f64 {
        self.route[self.route.len() - 1][0]
    }

    pub fn ball(&self, time: f64) -> V {
        if time <= 0. || self.miss {
            return self.origin;
        }
        let time = match self.arc {
            Arc::Inferred { .. } => time.min((self.route.len() as f64 - 1.001) / 1920.),
            Arc::Matrix { .. } => time.min((self.route.len() as f64 - 1.0001) / 960.),
            Arc::Delivery { .. } => time,
        };
        let j = self
            .route
            .partition_point(|r| r[0] < time)
            .clamp(1, self.route.len() - 1);
        let [a, x, y, z] = self.route[j - 1];
        let [b, u, v, w] = self.route[j];
        self.origin + V::new(x, y, z).lerp(V::new(u, v, w), ((time - a) / (b - a)).clamp(0., 1.))
    }

    pub fn pose(&self, time: f64) -> Pose {
        let (angle, recoil, local) = match self.arc {
            Arc::Matrix {
                rate,
                recoil,
                local_center,
                downswing,
                ..
            } => {
                let t = match downswing {
                    Some(duration) if time < 0. => time + 0.25 * time * time / duration,
                    _ => time,
                };
                (rate * t, recoil * t.max(0.), local_center)
            }
            Arc::Inferred { before, after } => (
                (if time < 0. { before } else { after }) * time / self.arm.length(),
                V::ZERO,
                V::ZERO,
            ),
            Arc::Delivery {
                rate,
                recoil,
                local_center,
            } => {
                let t = time.clamp(-1.8 / rate, 1.8 / rate);
                (rate * t, recoil * t.max(0.), local_center)
            }
        };
        let elapsed = time.max(0.);
        let elapsed = match self.arc {
            Arc::Matrix { decay, .. } if decay != 0. => -(-decay * elapsed).exp_m1() / decay,
            _ => elapsed,
        };
        let turn = M::from_axis_angle(self.axis, elapsed * self.omega) * self.texture;
        let orbit = M::from_axis_angle(self.hinge, angle);
        let rotation = if time > 0. && self.twist.length_squared() > 0. {
            let elapsed = -0.008 * (-time / 0.008).exp_m1();
            M::from_axis_angle(self.twist.normalize(), self.twist.length() * elapsed) * orbit
        } else {
            orbit
        };
        let face = rotation * self.basis;
        let head = self.center + (orbit - M::IDENTITY) * self.arm + recoil - face * local;
        Pose {
            ball: self.ball(time),
            turn,
            head,
            face,
            shaft: rotation * self.shaft,
        }
    }

    pub fn head_center(&self, time: f64) -> V {
        let pose = self.pose(time);
        match self.arc {
            Arc::Matrix { local_center, .. } | Arc::Delivery { local_center, .. } => {
                pose.head + pose.face * local_center
            }
            Arc::Inferred { .. } => pose.head,
        }
    }

    pub fn projected_ball(&self, camera: &Camera, time: f64) -> [f64; 3] {
        let mut p = camera.project(self.ball(time));
        if camera.readout != 0. {
            for _ in 0..5 {
                let dt = if camera.height > camera.width {
                    0.5 - (p[0] + 0.5) / camera.width as f64
                } else {
                    (p[1] + 0.5) / camera.height as f64 - 0.5
                };
                p = camera.project(self.ball(time + camera.readout * dt.clamp(-0.5, 0.5)));
            }
        }
        p
    }
}

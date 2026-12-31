//! Lead scene flight and roll, with the frozen force and turf maps described in
//! docs/LEAD-TRAJECTORY.md. Coordinates are forward, right, up in metres.
use crate::launch::{initial, RADIUS as R};
use glam::{DMat3, DVec3 as V};
use serde::Deserialize;
use serde_json::{json, Value};
use std::f64::consts::PI;

mod indoor;
pub use indoor::{material, PilotRooms, HOME_WALL_CENTER, HOME_WALL_SIZE};

pub(crate) const G: f64 = 9.80665;
pub(crate) const K: f64 = 0.4; // inertia / (mass * radius²)
pub(crate) const STICK: f64 = K / (1.0 + K);
const FPS: f64 = 240.0;
type Launch = [f64; 5];

/// Scenario inputs for a trajectory. Wind is forward and right. Slope is
/// downrange rise per metre. The tee gap is measured below the ball.
#[derive(Deserialize)]
pub struct Conditions {
    pub tee_m: f64,
    pub elevation_m: f64,
    pub wind_mps: [f64; 2],
    pub slope: f64,
    pub surface: String,
    pub net_m: Option<f64>,
}

impl Default for Conditions {
    fn default() -> Self {
        Self {
            tee_m: 0.,
            elevation_m: 0.,
            wind_mps: [0.; 2],
            slope: 0.,
            surface: "fairway".into(),
            net_m: None,
        }
    }
}

impl Conditions {
    fn validate(&self) -> Result<(), String> {
        if !(-500.0..=5000.0).contains(&self.elevation_m)
            || !(0.0..=0.09).contains(&self.tee_m)
            || !(-0.08..=0.08).contains(&self.slope)
            || self
                .wind_mps
                .iter()
                .any(|w| !w.is_finite() || w.abs() > 20.0)
            || self.net_m.is_some_and(|n| !(n > R && n <= 500.0))
        {
            return Err("unsupported flight environment".into());
        }
        Ok(())
    }

    fn density_ratio(&self) -> f64 {
        // Standard pressure ratio, fixed temperature at the training density.
        let km = self.elevation_m / 1000.0;
        (1.0 - 6.5 * km / (1.0 + km / 6356.766) / 288.15).powf(34.1631947 / 6.5)
    }

    fn surface_parameters(&self) -> Result<[f64; 4], String> {
        // Arc Lab elasticity, damping, friction and rolling resistance.
        match self.surface.as_str() {
            "fairway" => Ok([0.48, 0.030, 0.36, 1.55]),
            "rough" => Ok([0.22, 0.078, 0.55, 3.8]),
            "green" => Ok([0.40, 0.028, 0.41, 1.22]),
            "mat" => Ok([0.58, 0.018, 0.45, 1.8]),
            _ => Err("unknown turf surface".into()),
        }
    }
}

#[derive(Deserialize)]
struct AirModel {
    name: String,
    profile: [f64; 7],
    #[serde(default)]
    weights: Vec<[f64; 2]>,
}

pub(crate) fn air_features(shot: Launch) -> [f64; 90] {
    // Same feature ordering as the historical hybrid air fit. Nine radial
    // knots per interaction, ordered by increasing log spin ratio.
    let [mph, elevation, _, rpm, axis] = shot;
    let speed = ((mph * 0.44704 - 40.) / 20.).clamp(-1.25, 1.25);
    let up = ((elevation.to_radians().sin() - 0.25) * 3.).clamp(-1., 1.);
    let tilt = if rpm == 0. {
        1.
    } else {
        axis.to_radians().cos()
    };
    let back = ((tilt - 0.9) * 3.).clamp(-1., 1.);
    let side = ((0.95 - tilt * tilt) * 3.).clamp(-1., 1.);
    let terms = [
        1.,
        speed,
        up,
        back,
        side,
        speed * speed,
        up * up,
        speed * up,
        speed * side,
        up * side,
    ];
    let z = (R * PI / 30. * rpm / (mph * 0.44704) / 0.05).ln_1p();
    let step = (2.75 - 0.5) / 8.;
    let hidden: [f64; 9] = std::array::from_fn(|k| {
        let diff = (z - (0.5 + k as f64 * step)) / (0.8 * step);
        (-0.5 * diff * diff).exp()
    });
    std::array::from_fn(|i| terms[i / 9] * hidden[i % 9])
}

impl AirModel {
    fn scales(&self, shot: Launch, density: f64) -> Result<[f64; 2], String> {
        let lo = [0.08, 0., 0., 0.4, 0.25, 0., 0.];
        let hi = [0.38, 1.9, 0.4, 5., 12., 6., 5.75];
        if (0..7).any(|i| !(lo[i]..=hi[i]).contains(&self.profile[i])) {
            return Err("invalid air profile".into());
        }
        if self.name == "physics" {
            return Ok([density; 2]);
        }
        if self.name != "rbf_ridge" || self.weights.len() != 90 {
            return Err("expected a 90 by 2 rbf_ridge air model".into());
        }
        let mut logs = [0.; 2];
        for (term, weights) in air_features(shot).into_iter().zip(&self.weights) {
            logs[0] += term * weights[0];
            logs[1] += term * weights[1];
        }
        if !logs.iter().all(|x| x.is_finite()) {
            return Err("non-finite force correction".into());
        }
        Ok(logs.map(|v| v.clamp(-0.04, 0.04).exp() * density))
    }
}

struct Flight {
    profile: [f64; 7],
    scales: [f64; 2],
    wind: V,
    axis: V,
    rim: f64,
}

pub(crate) fn air_acceleration(
    v: V,
    axis: V,
    profile: [f64; 7],
    scales: [f64; 2],
    speed: f64,
    ratio: f64,
) -> V {
    let [base, spin, slow, slope, limit, saturation, low] = profile;
    let drag = scales[0]
        * (base + spin * ratio / (1. + saturation * ratio) + slow / (1. + (speed / 28.).powi(6)));
    let lift =
        scales[1] * (slope * ratio / (1. + limit * ratio) + low * ratio * (-ratio / 0.018).exp());
    let scale = 0.5 * 1.184 * PI * R * R / 0.04593;
    scale * speed * (lift * axis.cross(v) - drag * v) - G * V::Z
}

impl Flight {
    fn acceleration(&self, v: V, t: f64) -> V {
        let speed = v.length().max(1e-7);
        let ratio = (self.rim * (-0.04 * t).exp() / speed).min(0.6);
        air_acceleration(v, self.axis, self.profile, self.scales, speed, ratio)
    }

    fn step(&self, a: Knot, dt: f64) -> Knot {
        // Explicit midpoint in the air frame with a uniform ground-frame wind.
        let v = a.v - self.wind;
        let mid = v + 0.5 * dt * self.acceleration(v, a.t);
        Knot {
            t: a.t + dt,
            p: a.p + dt * mid + dt * self.wind,
            v: v + dt * self.acceleration(mid, a.t + 0.5 * dt) + self.wind,
            w: self.axis * (self.rim / R) * (-0.04 * (a.t + dt)).exp(),
            phase: "flight",
        }
    }
}

#[derive(Deserialize)]
struct GroundModel {
    name: String,
    weights: Vec<f64>,
    converged: Option<bool>,
}

struct Turf {
    elasticity: f64,
    damping: f64,
    mu: f64,
    a: f64,
    b: f64,
}

impl GroundModel {
    fn evaluate(&self, shot: Launch, t: f64, v: V, surface: [f64; 4]) -> Result<Turf, String> {
        // The learned turf map receives simulated incidence and launch. It
        // has no access to the recorded landing or total distance.
        let angle = (-v.z).atan2(v.x.hypot(v.y)).to_degrees();
        if !(0.0..=90.0).contains(&angle) || t <= 0.0 || t > 20.0 {
            return Err("invalid landing".into());
        }
        let count = match self.name.as_str() {
            "conditioned_turf_soft" => 64,
            "fairway" => 4,
            _ => return Err("unsupported ground model".into()),
        };
        if self.weights.len() != count || self.converged == Some(false) {
            return Err("invalid ground weights or failed ground fit".into());
        }
        let (_, basis) = ground_features(shot, t, angle, v.length());
        let params = ground_parameters(&basis, &self.weights)?;
        Ok(Turf {
            elasticity: surface[0],
            damping: params[0] * surface[1] / GROUND_PRIOR[0],
            mu: params[1] * surface[2] / GROUND_PRIOR[1],
            a: params[2] * surface[3] / GROUND_PRIOR[2],
            b: params[3],
        })
    }
}

pub(crate) const GROUND_PRIOR: [f64; 4] = [0.03, 0.36, 1.55, 0.025];

pub(crate) fn ground_features(shot: Launch, t: f64, angle: f64, terminal: f64) -> (f64, [f64; 20]) {
    let [mph, up, _, rpm, axis] = shot;
    let rim = -rpm * PI / 30. * R * axis.to_radians().cos() * (-0.04 * t).exp();
    let x = (terminal - 26.) / 8.;
    let y = (angle - 30.) / 15.;
    let z = (rim + 7.) / 6.;
    let speed = (mph - 90.) / 40.;
    let elevation = (up - 20.) / 15.;
    let hang = (t - 3.) / 3.;
    let tilt = ((if rpm == 0. { 0. } else { axis.abs() }) - 15.) / 25.;
    let basis = [
        x,
        y,
        z,
        x * x,
        y * y,
        x * y,
        z * y,
        x * z,
        z * z,
        speed,
        elevation,
        hang,
        tilt,
        speed * y,
        elevation * y,
        hang * y,
        tilt * y,
        (-(y + 1.).powi(2)).exp(),
        (-y * y).exp(),
        (-(y - 1.).powi(2)).exp(),
    ];
    (rim, basis.map(|v| v.clamp(-4., 4.)))
}

/// Four logit offsets, optionally followed by the scene's three corrections
/// per feature. Other study models compute their own offsets before calling.
pub(crate) fn ground_parameters(basis: &[f64], weights: &[f64]) -> Result<[f64; 4], String> {
    if weights.len() != 4 && weights.len() != 4 + 3 * basis.len() {
        return Err("invalid ground parameter count".into());
    }
    let prior = GROUND_PRIOR;
    let low = [0.001, 0.15, 0.35, 0.004];
    let high = [0.18, 0.95, 5., 0.095];
    let mut logits: [f64; 4] =
        std::array::from_fn(|i| ((prior[i] - low[i]) / (high[i] - prior[i])).ln() + weights[i]);
    for (feature, row) in basis.iter().zip(weights[4..].as_chunks::<3>().0) {
        for (&weight, i) in row.iter().zip([0, 1, 3]) {
            logits[i] += weight * feature;
        }
    }
    if !logits.iter().all(|v| v.is_finite()) {
        return Err("non-finite ground correction".into());
    }
    let params: [f64; 4] =
        std::array::from_fn(|i| low[i] + (high[i] - low[i]) / (1. + (-logits[i]).exp()));
    Ok(params)
}

fn slip(v: V, w: V) -> V {
    V::new(v.x - R * w.y, v.y + R * w.x, 0.)
}

fn torque(j: V) -> V {
    V::new(j.y, -j.x, 0.) / (K * R)
}

fn rolling_spin(v: V) -> V {
    V::new(-v.y, v.x, 0.) / R
}

impl Turf {
    fn rebound(&self, v: V, w: V) -> (V, V) {
        let down = (-v.z).max(0.);
        let up = self.elasticity * down / (1. + 0.03 * down);
        let keep = 1. / (1. + self.damping * down);
        let slip = slip(v, w);
        // Apply one bounded tangent impulse to both momentum and spin.
        let j = -slip * (STICK * keep).min(self.mu * (down + up) / slip.length().max(1e-15));
        (V::new(keep * v.x, keep * v.y, up) + j, w * keep + torque(j))
    }
}

#[derive(Clone, Copy)]
struct Knot {
    t: f64,
    p: V,
    v: V,
    w: V,
    phase: &'static str,
}

impl Knot {
    /// Cubic Hermite between integration knots. Never interpolate across an impulse.
    fn interpolate(self, b: Self, t: f64) -> Self {
        let h = b.t - self.t;
        let u = (t - self.t) / h;
        let delta = (b.p - self.p) / h;
        let c = 3. * delta - 2. * self.v - b.v;
        let d = self.v + b.v - 2. * delta;
        Self {
            t,
            p: self.p + h * u * (self.v + u * (c + u * d)),
            v: self.v + u * (2. * c + 3. * u * d),
            w: self.w + u * (b.w - self.w),
            phase: self.phase,
        }
    }
}

// The first contact lies between a positive gap and a nonpositive gap.
fn crossing(mut lo: f64, mut hi: f64, gap: impl Fn(f64) -> f64) -> Result<f64, String> {
    if gap(lo) < 0. || gap(hi) > 0. {
        return Err("contact time is outside integration step".into());
    }
    for _ in 0..52 {
        let mid = (lo + hi) * 0.5;
        if gap(mid) > 0. {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Ok(hi)
}

struct Trace {
    slope: f64,
    path: Vec<Knot>,
    events: Vec<Value>,
}

impl Trace {
    fn new(tee: f64, slope: f64) -> Self {
        let rest = Knot {
            t: 0.,
            p: V::Z * (R + tee),
            v: V::ZERO,
            w: V::ZERO,
            phase: "still",
        };
        Self {
            slope,
            path: vec![rest],
            events: Vec::new(),
        }
    }

    fn last(&self) -> Knot {
        *self.path.last().expect("trace starts at address")
    }

    fn support(&self, p: V) -> f64 {
        R + self.slope * p.x
    }

    fn change(&mut self, kind: &str, v: V, w: V, phase: &'static str) {
        let a = self.last();
        self.events.push(json!({
            "kind":kind, "time_s":a.t, "position_m":a.p.to_array(),
            "incoming_mps":a.v.to_array(), "outgoing_mps":v.to_array(),
            "incoming_rad_s":a.w.to_array(), "outgoing_rad_s":w.to_array()
        }));
        self.path.push(Knot { v, w, phase, ..a });
    }

    fn fly(&mut self, shot: Launch, air: &AirModel, env: &Conditions) -> Result<(), String> {
        let [speed, elevation, heading, rpm, tilt] = shot;
        if !shot.iter().all(|x| x.is_finite())
            || speed <= 0.
            || speed > 230.
            || elevation.abs() >= 90.
            || (elevation <= 0. && self.last().p.z <= R)
            || heading.abs() >= 90.
            || !(0.0..=16000.0).contains(&rpm)
            || tilt.abs() > 180.
        {
            return Err("outside forward airborne launch domain".into());
        }
        let start = initial(shot);
        let air_step = Flight {
            profile: air.profile,
            scales: air.scales(shot, env.density_ratio())?,
            wind: V::new(env.wind_mps[0], env.wind_mps[1], 0.),
            axis: start.axis,
            // Preserve the archived scene's exact rpm conversion order.
            rim: rpm * (2. * PI / 60.) * R,
        };
        let v = start.velocity;
        self.change("launch", v, air_step.axis * (air_step.rim / R), "flight");
        if self.last().p.z <= R && v.z <= self.slope * v.x {
            return Err("launch below the terrain tangent".into());
        }
        for _ in 0..2000 {
            let a = self.last();
            let mut b = air_step.step(a, 0.01);
            if b.p.z <= self.support(b.p) {
                // Skip the initial point of contact on unteed shots.
                let lo = if a.t == 0. && a.p.z == R { 1e-10 } else { 0. };
                let h = crossing(lo, 0.01, |dt| {
                    let p = air_step.step(a, dt).p;
                    p.z - self.support(p)
                })?;
                b = air_step.step(a, h);
                b.p.z = self.support(b.p);
                self.path.push(b);
                return Ok(());
            }
            self.path.push(b);
        }
        Err("no landing in 20 seconds".into())
    }

    // An optional absorbing plane for controlled scenarios. Real rooms need
    // their own barrier meshes and cannot be approximated by this plane.
    fn screen(&mut self, net: Option<f64>) -> Result<bool, String> {
        let Some(limit) = net.map(|d| d - R) else {
            return Ok(false);
        };
        let Some(i) = self.path.iter().position(|a| a.p.x >= limit) else {
            return Ok(false);
        };
        let (a, b) = (self.path[i - 1], self.path[i]);
        let t = crossing(a.t, b.t, |x| limit - a.interpolate(b, x).p.x)?;
        let mut contact = a.interpolate(b, t);
        contact.p.x = limit;
        self.path.truncate(i);
        self.path.push(contact);
        self.events
            .retain(|e| e["time_s"].as_f64().is_some_and(|x| x < t));
        self.change("net", V::ZERO, V::ZERO, "drop");
        let mut p = contact.p;
        let z = self.support(p);
        let dt = (2. * (p.z - z).max(0.) / G).sqrt();
        if dt > 0. {
            p.z = z;
            self.path.push(Knot {
                t: t + dt,
                p,
                v: -G * dt * V::Z,
                w: V::ZERO,
                phase: "drop",
            });
        }
        if !self.events.iter().any(|e| e["kind"] == "landing") {
            self.change("landing", V::ZERO, V::ZERO, "rest");
        }
        Ok(true)
    }

    fn ground(
        &mut self,
        shot: Launch,
        model: &GroundModel,
        surface: [f64; 4],
    ) -> Result<(), String> {
        let c = 1. / self.slope.hypot(1.);
        let world = DMat3::from_cols(
            V::new(c, 0., c * self.slope),
            V::Y,
            V::new(-c * self.slope, 0., c),
        );
        let frame = world.transpose();
        let mut gravity = frame * (-G * V::Z);
        let mut v = frame * self.last().v;
        let mut w = frame * self.last().w;
        let turf = model.evaluate(shot, self.last().t, v, surface)?;
        for i in 0..16 {
            (v, w) = turf.rebound(v, w);
            let rolling = v.z * v.z < 0.002 * -gravity.z;
            if rolling {
                v.z = 0.;
            }
            self.change(
                if i == 0 { "landing" } else { "bounce" },
                world * v,
                world * w,
                if rolling { "skid" } else { "bounce" },
            );
            if rolling {
                break;
            }
            if i == 15 {
                return Err("excessive rebounds".into());
            }
            let dt = -2. * v.z / gravity.z;
            let mut p = self.last().p + world * (dt * (v + 0.5 * dt * gravity));
            p.z = self.support(p);
            v += dt * gravity;
            self.path.push(Knot {
                t: self.last().t + dt,
                p,
                v: world * v,
                w: world * w,
                phase: "bounce",
            });
        }

        gravity.z = 0.;
        let friction = turf.mu * c * G;
        for _ in 0..5000 {
            let mut s = slip(v, w);
            if s.length() < 1e-10 {
                break;
            }
            let dt = (STICK * s.length() / friction).min(0.01);
            s += gravity * dt;
            let impulse = -s * STICK.min(friction * dt / s.length().max(1e-15));
            v += gravity * dt + impulse;
            w += torque(impulse);
            self.move_on_surface(dt, world * v, world * w, "skid");
        }
        if slip(v, w).length() >= 1e-10 {
            return Err("excessive skid duration".into());
        }

        // Gravity supplies both translational and rotational acceleration.
        gravity /= 1. + K;
        let Turf { a, b, .. } = turf;
        if gravity.length() >= a {
            return Err("grade exceeds rolling resistance".into());
        }
        self.change("roll", self.last().v, world * rolling_spin(v), "roll");
        let root = (a / b).sqrt();
        let rate = (a * b).sqrt();
        for _ in 0..10000 {
            if v.length() <= 1e-10 {
                return Ok(());
            }
            let mut dt = (v.length() / (a - gravity.length())).min(0.01);
            v += dt * gravity;
            let speed = v.length();
            let remaining = (speed / root).atan() / rate;
            if self.slope == 0. {
                dt = dt.min(remaining);
            }
            let end_speed = root * ((remaining - dt).max(0.) * rate).tan();
            let direction = v / speed.max(1e-15);
            v = direction * end_speed;
            w = rolling_spin(v);
            if self.slope != 0. {
                self.move_on_surface(dt, world * v, world * w, "roll");
            } else {
                // Exact integral for dv/dt = -(a + b v²) on a level surface.
                let distance = (b * (speed * speed - end_speed * end_speed)
                    / (a + b * end_speed * end_speed))
                    .ln_1p()
                    / (2. * b);
                self.path.push(Knot {
                    t: self.last().t + dt,
                    p: self.last().p + direction * distance,
                    v,
                    w,
                    phase: "roll",
                });
            }
        }
        Err("excessive roll duration".into())
    }

    fn move_on_surface(&mut self, dt: f64, v: V, w: V, phase: &'static str) {
        let a = self.last();
        let mut p = a.p + 0.5 * dt * (a.v + v);
        p.z = self.support(p);
        self.path.push(Knot {
            t: a.t + dt,
            p,
            v,
            w,
            phase,
        });
    }

    fn output(mut self, net_hit: bool, environment: Value, fps: u32) -> Result<Value, String> {
        self.change("rest", V::ZERO, V::ZERO, "rest");
        let rest = self.last();
        let frames = (rest.t * f64::from(fps)).ceil() as usize;
        self.path.push(Knot {
            t: (frames + 1) as f64 / f64::from(fps),
            ..rest
        });
        if self
            .path
            .iter()
            .any(|a| !a.t.is_finite() || !a.p.is_finite() || !a.v.is_finite() || !a.w.is_finite())
            || self.path.windows(2).any(|pair| pair[0].t > pair[1].t)
        {
            return Err("invalid trajectory".into());
        }

        let first = self
            .events
            .iter()
            .find(|e| e["kind"] == "landing")
            .ok_or("missing first landing")?;
        let land = vector(&first["position_m"])?;
        let apex = self.path.iter().map(|a| a.p.z).fold(R, f64::max) - R;
        let mut out = json!({
            "fps":fps,
            "summary":{
                "carry_yd":land.x.hypot(land.y)/0.9144,
                "carry_side_yd":land.y/0.9144,
                "landing_m":land.to_array(),
                "hang_s":first["time_s"],
                "apex_m":apex,
                "total_yd":rest.p.x.hypot(rest.p.y)/0.9144,
                "rest_s":rest.t,
                "rest_m":rest.p.to_array(),
                "net_hit":net_hit
            },
            "environment":environment,
        });
        out["events"] = Value::Array(self.events);
        let mut times = Vec::with_capacity(frames + 1);
        let mut positions = Vec::with_capacity(frames + 1);
        let mut velocities = Vec::with_capacity(frames + 1);
        let mut rates = Vec::with_capacity(frames + 1);
        let mut phases = Vec::with_capacity(frames + 1);
        let mut i = 0;
        for frame in 0..=frames {
            let t = frame as f64 / f64::from(fps);
            // Duplicate instants encode pre/post impact. Use the outgoing
            // state for samples falling exactly on an event.
            while self.path[i + 1].t <= t {
                i += 1;
            }
            let a = self.path[i].interpolate(self.path[i + 1], t);
            times.push(Value::from(t));
            positions.push(Value::from(a.p.to_array()));
            velocities.push(Value::from(a.v.to_array()));
            rates.push(Value::from(a.w.to_array()));
            phases.push(Value::from(a.phase));
        }
        out["times_s"] = Value::Array(times);
        out["positions_m"] = Value::Array(positions);
        out["velocities_mps"] = Value::Array(velocities);
        out["angular_rates_rad_s"] = Value::Array(rates);
        out["phases"] = Value::Array(phases);
        Ok(out)
    }
}

/// Generate 240 Hz ball state plus exact event knots for a Lead scene.
/// Launch is speed (mph), elevation and direction (degrees), rpm and tilt (degrees).
/// Nonpositive elevation is an extrapolation for teed diagnostic shots only.
/// Start above the turf and locate the first crossing before applying any bounce.
pub fn simulate(bundle: &Value, scene: &Value, launch: Launch) -> Result<Value, String> {
    let hit = scene["hit"].as_bool().ok_or("missing hit indicator")?;
    if hit && !matches!(scene["venue"].as_str(), Some("Fairway" | "Range")) {
        return Err("outdoor scenes only, indoor hits require venue barrier geometry".into());
    }
    scene_trace(bundle, scene, hit.then_some(launch))
}

fn scene_trace(bundle: &Value, scene: &Value, launch: Option<Launch>) -> Result<Value, String> {
    let env = Conditions::deserialize(&scene["conditions"])
        .map_err(|e| format!("scene conditions: {e}"))?;
    env.validate()?;
    let surface = env.surface_parameters()?;
    let Some(launch) = launch else {
        let rest = [0., 0., R + env.tee_m];
        return Ok(
            json!({"times_s":[0.,0.2],"positions_m":[rest,rest],"events":[],"phases":["still","still"]}),
        );
    };
    track(&bundle["flight"], launch, &env, surface, FPS as u32)
}

/// Isolated airborne experiment at 24–1000 samples/s. Supply the `flight`
/// object of a generation fit or explicitly use None for the unfitted law.
/// Output cadence does not change the physics, event times or scene camera.
pub fn trajectory(
    state: Option<&Value>,
    launch: Launch,
    env: &Conditions,
    fps: u32,
) -> Result<Value, String> {
    if !(24..=1000).contains(&fps) || launch[1] <= 0. {
        return Err("invalid airborne launch or output frequency".into());
    }
    env.validate()?;
    let surface = env.surface_parameters()?;
    if let Some(value) = state {
        return track(value, launch, env, surface, fps);
    }
    let control = json!({
            "air":{"state":crate::impact::air::Model::physics()},
            "ground":{"state":{"name":"fairway","weights":[0.,0.,0.,0.]}}
    });
    track(&control, launch, env, surface, fps)
}

fn track(
    flight: &Value,
    launch: Launch,
    env: &Conditions,
    surface: [f64; 4],
    fps: u32,
) -> Result<Value, String> {
    let air =
        AirModel::deserialize(&flight["air"]["state"]).map_err(|e| format!("air state: {e}"))?;
    let ground = GroundModel::deserialize(&flight["ground"]["state"])
        .map_err(|e| format!("ground state: {e}"))?;
    let mut trace = Trace::new(env.tee_m, env.slope);
    trace.fly(launch, &air, env)?;
    let mut net_hit = trace.screen(env.net_m)?;
    if !net_hit {
        trace.ground(launch, &ground, surface)?;
        net_hit = trace.screen(env.net_m)?;
    }
    trace.output(net_hit,json!({
        "tee_m":env.tee_m, "elevation_m":env.elevation_m, "density_kg_m3":1.184*env.density_ratio(),
        "surface":env.surface,"wind_mps":env.wind_mps, "slope":env.slope, "net_m":env.net_m,
        "air_model":air.name, "ground_model":ground.name
    }), fps)
}

fn vector(x: &Value) -> Result<V, String> {
    <[f64; 3]>::deserialize(x)
        .map(V::from_array)
        .map_err(|e| format!("invalid position: {e}"))
}

/// Sample the linear USD motion keys. Include exact impulse times between
/// adjacent samples and hold the ball fixed before separation.
pub fn position(trace: &Value, t: f64) -> Result<[f64; 3], String> {
    let times = trace["times_s"].as_array().ok_or("missing time samples")?;
    let points = trace["positions_m"].as_array().ok_or("missing positions")?;
    if !t.is_finite() || times.is_empty() || times.len() != points.len() {
        return Err("invalid trajectory clock or positions".into());
    }
    let i = times.partition_point(|x| x.as_f64().is_some_and(|s| s <= t));
    if i == 0 {
        return Ok(vector(&points[0])?.to_array());
    }
    if i == times.len() {
        return Ok(vector(&points[i - 1])?.to_array());
    }
    let mut left = (times[i - 1].as_f64().ok_or("invalid time")?, &points[i - 1]);
    let mut right = (times[i].as_f64().ok_or("invalid time")?, &points[i]);
    for e in trace["events"]
        .as_array()
        .ok_or("missing trajectory events")?
    {
        let event = e["time_s"].as_f64().ok_or("invalid event time")?;
        if event <= t && event >= left.0 {
            left = (event, &e["position_m"]);
        }
        if event > t && event <= right.0 {
            right = (event, &e["position_m"]);
        }
    }
    if right.0 <= left.0 {
        return Err("trajectory times out of order".into());
    }
    let frac = (t - left.0) / (right.0 - left.0);
    Ok(vector(left.1)?.lerp(vector(right.1)?, frac).to_array())
}

#[cfg(test)]
mod tests {
    use super::*;

    const DRIVER: Launch = [158., 12., 0., 2650., 0.];

    fn models() -> Value {
        json!({"flight":{
            "air":{"state":{"name":"physics","profile":[0.21,0.18,0.1,1.6,3.,0.,0.]}},
            "ground":{"state":{"name":"fairway","weights":[0.,0.,0.,0.]}}
        }})
    }
    fn scene() -> Value {
        json!({"venue":"Fairway","hit":true,"conditions":{
            "tee_m":0.02,"surface":"fairway","wind_mps":[0.,0.],"slope":0.,"elevation_m":0.
        }})
    }

    #[test]
    fn flight_and_roll_obey_contact_clock_and_grade() {
        let mut s = scene();
        s["conditions"]["slope"] = json!(-0.02);
        s["conditions"]["wind_mps"] = json!([1., 4.]);
        let t = simulate(&models(), &s, DRIVER).unwrap();
        assert_eq!(position(&t, -0.001).unwrap(), [0., 0., R + 0.02]);
        assert_eq!(t["events"][1]["kind"], "landing");
        assert!(t["summary"]["carry_side_yd"].as_f64().unwrap() > 0.);
        for event in t["events"].as_array().unwrap().iter().skip(1) {
            let p = vector(&event["position_m"]).unwrap();
            assert!((p.z - R + 0.02 * p.x).abs() < 1e-9);
            let exact = position(&t, event["time_s"].as_f64().unwrap()).unwrap();
            assert_eq!(p.to_array(), exact);
            let energy = |kind: &str| {
                let v = vector(&event[format!("{kind}_mps")]).unwrap();
                let w = vector(&event[format!("{kind}_rad_s")]).unwrap();
                v.length_squared() + K * R * R * w.length_squared()
            };
            assert!(energy("outgoing") <= energy("incoming") + 1e-8);
        }
        for (i, p) in t["positions_m"].as_array().unwrap().iter().enumerate() {
            let v = vector(p).unwrap();
            assert!(v.z - R + 0.02 * v.x > -1e-9);
            assert_eq!(t["times_s"][i], i as f64 / 240.);
        }
        assert_eq!(
            position(&t, 100.).unwrap(),
            vector(&t["summary"]["rest_m"]).unwrap().to_array()
        );
        assert_eq!(t["phases"].as_array().unwrap().last().unwrap(), "rest");
    }

    #[test]
    fn teed_downward_launch_can_land_before_the_first_camera_sample() {
        let mut s = scene();
        s["conditions"]["tee_m"] = json!(0.04);
        let shot = [150., -10., 0., 2200., 0.];
        let trace = simulate(&models(), &s, shot).unwrap();
        let landing = &trace["events"][1];
        let time = landing["time_s"].as_f64().unwrap();
        assert_eq!(landing["kind"], "landing");
        assert!(time > 0. && time < 1. / FPS);
        assert!(landing["incoming_mps"][2].as_f64().unwrap() < 0.);
        assert!(landing["outgoing_mps"][2].as_f64().unwrap() > 0.);
        assert_eq!(position(&trace, time).unwrap()[2], R);
        assert!(position(&trace, time * 0.5).unwrap()[2] > R);
        assert!(position(&trace, 1. / FPS).unwrap()[2] > R);
        assert!(simulate(&models(), &s, [150., -90., 0., 2200., 0.]).is_err());
        assert!(simulate(&models(), &s, [150., -5., 110., 2200., 0.]).is_err());
        s["conditions"]["tee_m"] = json!(0.);
        assert!(simulate(&models(), &s, shot).is_err());
    }

    #[test]
    fn a_net_intercepts_airborne_or_rolling_ball() {
        let full = simulate(&models(), &scene(), DRIVER).unwrap();
        let end = full["summary"]["rest_m"][0].as_f64().unwrap();
        for distance in [3.1, end - 1.] {
            let mut s = scene();
            s["conditions"]["net_m"] = json!(distance);
            let t = simulate(&models(), &s, DRIVER).unwrap();
            assert_eq!(t["summary"]["net_hit"], true);
            assert_eq!(t["summary"]["rest_m"][0], distance - R);
            assert_eq!(t["summary"]["rest_m"][2], R);
            assert!(t["positions_m"]
                .as_array()
                .unwrap()
                .iter()
                .all(|p| p[0].as_f64().unwrap() <= distance - R + 1e-9));
        }
    }

    #[test]
    fn invalid_conditions_and_malformed_states_fail_closed() {
        let mut s = scene();
        s["venue"] = json!("Home");
        assert!(simulate(&models(), &s, DRIVER).is_err());
        s["hit"] = json!(false);
        let still = simulate(&models(), &s, [0.; 5]).unwrap();
        assert_eq!(position(&still, 1.).unwrap(), [0., 0., R + 0.02]);
        assert!(position(&still, f64::NAN).is_err());
        assert!(simulate(&models(), &scene(), [0.; 5]).is_err());
        let mut model = models();
        model["flight"]["air"]["state"]["name"] = json!("rbf_ridge");
        assert!(simulate(&model, &scene(), DRIVER).is_err());
        let mut model = models();
        model["flight"]["ground"]["state"]["converged"] = json!(false);
        assert!(simulate(&model, &scene(), DRIVER).is_err());
        let mut model = models();
        model["flight"]["ground"]["state"]["weights"] = json!([2., 1.]);
        assert!(simulate(&model, &scene(), DRIVER).is_err());
    }

    #[test]
    fn zero_adjustment_maps_match_physics_and_altitude_changes_carry() {
        let mut fit = models();
        fit["flight"]["air"]["state"]["name"] = json!("rbf_ridge");
        fit["flight"]["air"]["state"]["weights"] = json!(vec![[0., 0.]; 90]);
        fit["flight"]["ground"]["state"]["name"] = json!("conditioned_turf_soft");
        fit["flight"]["ground"]["state"]["weights"] = json!(vec![0.; 64]);
        let base = simulate(&models(), &scene(), DRIVER).unwrap();
        let neutral = simulate(&fit, &scene(), DRIVER).unwrap();
        assert_eq!(base["summary"], neutral["summary"]);
        let mut high = scene();
        high["conditions"]["elevation_m"] = json!(2000.);
        let distant = simulate(&fit, &high, DRIVER).unwrap();
        assert!(
            distant["summary"]["carry_yd"].as_f64().unwrap()
                > base["summary"]["carry_yd"].as_f64().unwrap()
        );
    }

    #[test]
    #[ignore = "requires private Lead pilot and generation model under LEAD_RUNS"]
    fn pilot_parity() {
        use std::{env, fs, path::PathBuf};
        let runs = PathBuf::from(env::var_os("LEAD_RUNS").expect("set LEAD_RUNS"));
        let read =
            |file: PathBuf| -> Value { serde_json::from_slice(&fs::read(file).unwrap()).unwrap() };
        let fit = read(runs.join("lead-fit-02/fit.json"));
        let pilot = runs.join("lead-scenes-01");
        let mut max_error = [0_f64; 5];
        let mut cases = 0;
        let mut samples = 0;
        for entry in read(pilot.join("collection.json"))["cases"]
            .as_array()
            .unwrap()
        {
            let dir = pilot.join("scenes").join(entry["id"].as_str().unwrap());
            let scene = read(dir.join("scene.json"));
            if scene["hit"] != true || !matches!(scene["venue"].as_str(), Some("Fairway" | "Range"))
            {
                continue;
            }
            let shot =
                Launch::deserialize(&scene["club"]["separation_mph_deg_deg_rpm_deg"]).unwrap();
            let actual = simulate(&fit, &scene, shot).unwrap();
            let expected = read(dir.join("trajectory.json"));
            assert_eq!(actual["phases"], expected["phases"]);
            assert_eq!(actual["times_s"], expected["times_s"]);
            samples += expected["times_s"].as_array().unwrap().len();
            for (i, key) in ["positions_m", "velocities_mps", "angular_rates_rad_s"]
                .iter()
                .enumerate()
            {
                for (a, b) in actual[key]
                    .as_array()
                    .unwrap()
                    .iter()
                    .zip(expected[key].as_array().unwrap())
                {
                    max_error[i] =
                        max_error[i].max(vector(a).unwrap().distance(vector(b).unwrap()));
                }
            }
            let events = expected["events"].as_array().unwrap();
            assert_eq!(events.len(), actual["events"].as_array().unwrap().len());
            for (i, e) in events.iter().enumerate() {
                let a = &actual["events"][i];
                assert_eq!(a["kind"], e["kind"]);
                max_error[3] = max_error[3]
                    .max((a["time_s"].as_f64().unwrap() - e["time_s"].as_f64().unwrap()).abs());
            }
            for frame in scene["frames"].as_array().unwrap() {
                let p = position(&actual, frame["ball_row_s"].as_f64().unwrap()).unwrap();
                max_error[4] =
                    max_error[4].max(V::from_array(p).distance(vector(&frame["ball_m"]).unwrap()));
            }
            cases += 1;
        }
        eprintln!("{cases} outdoor hits, {samples} samples, max error m, m/s, rad/s, event s, row m: {max_error:?}");
        assert_eq!(cases, 13);
        for (e, limit) in max_error.iter().zip([1e-7, 1e-7, 1e-5, 1e-7, 1e-10]) {
            assert!(*e < limit);
        }
    }
}

#[cfg(test)]
mod trajectory_tests;

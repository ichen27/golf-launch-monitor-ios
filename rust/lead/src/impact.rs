//! Frozen Lead contact response. See docs/CLUBHEADS.md and docs/CONTACT-RESPONSE.md.
//! The learned correction and proposed spin pass through the same impulse and
//! recoil bounds as the original fit. Local axes are normal, toe and up.

use glam::{DMat3 as Mat, DVec2 as V2, DVec3 as V3};
use serde::Deserialize;
use serde_json::Value;

const BALL: f64 = 0.04593;
const RADIUS: f64 = 0.021335;
const MPH: f64 = 0.44704;
const RPM: f64 = 30.0 / std::f64::consts::PI;
const EPS: f64 = 1e-12;
type Launch = [f64; 5];
type Delivery = [f64; 7];

struct Head {
    mass_g: f64,
    depth_mm: f64,
    yaw_g_cm2: f64,
    pitch_g_cm2: Option<f64>,
    radii_mm: Option<V2>,
}

impl Head {
    fn from_key(key: &str) -> Result<Self, String> {
        Ok(match key {
            "tsi3" => Self {
                mass_g: 202.5,
                depth_mm: 40.4,
                yaw_g_cm2: 4895.0,
                pitch_g_cm2: Some(3089.0),
                radii_mm: Some(V2::new(295.0, 250.0)),
            },
            "stealth_plus" => Self {
                mass_g: 202.4,
                depth_mm: 38.0,
                yaw_g_cm2: 4364.0,
                pitch_g_cm2: None,
                radii_mm: Some(V2::new(282.0, 380.0)),
            },
            "pro241" => Self {
                mass_g: 265.5,
                depth_mm: 0.8,
                yaw_g_cm2: 2122.0,
                pitch_g_cm2: None,
                radii_mm: None,
            },
            _ => return Err("unknown head scenario".into()),
        })
    }

    // Inverse mass at the strike point in the measured local face frame.
    // Curvature rotates the CG lever only. The delivery already includes face angle.
    fn mobility(&self, offset_mm: V2, fractions: [f64; 2]) -> Mat {
        let p = offset_mm / 1000.;
        let slope = self.radii_mm.map_or(V2::ZERO, |r| offset_mm / r);
        let depth = self.depth_mm / 1000. - 0.5 * p.dot(slope);
        let cosine = 1. / (1. + slope.length_squared()).sqrt();
        let side = slope * cosine;
        let projection = side.dot(p);
        let tangent = p - side * (depth + projection / (1. + cosine));
        let d = depth * cosine + projection;
        let yaw = self.yaw_g_cm2 * 1e-7;
        let pitch = self
            .pitch_g_cm2
            .map_or(yaw * (38_f64 / 50.).powi(2), |x| x * 1e-7);
        let arms = Mat::from_cols(
            V3::new(tangent.x, -d, 0.) * (fractions[0] / yaw).sqrt(),
            V3::new(tangent.y, 0., -d) * (fractions[1] / pitch).sqrt(),
            V3::ZERO,
        );
        Mat::IDENTITY * (1000. / self.mass_g) + arms * arms.transpose()
    }
}

#[derive(Deserialize)]
struct Block {
    centers: Vec<[f64; 12]>,
    coef: Vec<Vec<f64>>,
}

#[derive(Deserialize)]
struct Kernel {
    name: String,
    heads: [Block; 2],
}

impl Kernel {
    fn residual(&self, shot: &Shot, expected: &str) -> Result<Launch, String> {
        if self.name != expected {
            return Err("unexpected impulse kernel".into());
        }
        let [speed, attack, path, face, loft, toe, high] = shot.delivery;
        let mut x = [
            (speed - 75.) / 25.,
            attack / 8.,
            (face - path) / 10.,
            (loft - attack) / 24.,
            toe / 20.,
            high / 15.,
            (loft - 25.) / 18.,
            0.,
            0.,
            0.,
            0.,
            0.,
        ];
        x[if shot.driver { 7 } else { 10 }] = 1.;
        let mut delta = [0.; 5];
        let (velocity, spin) = delta.split_at_mut(3);
        for (block, result) in self.heads.iter().zip([velocity, spin]) {
            if !(1..=384).contains(&block.centers.len()) || block.centers.len() != block.coef.len()
            {
                return Err("invalid contact dictionary length".into());
            }
            for (center, coef) in block.centers.iter().zip(&block.coef) {
                if coef.len() != result.len() {
                    return Err("invalid contact coefficient width".into());
                }
                let distance = center
                    .iter()
                    .zip(x)
                    .map(|(a, b)| (a - b).powi(2))
                    .sum::<f64>()
                    .sqrt();
                let weight = (-distance / 4.).exp();
                for (v, c) in result.iter_mut().zip(coef) {
                    *v += c * weight;
                }
            }
        }
        Ok(delta)
    }
}

#[derive(Deserialize)]
struct Base {
    key: String,
    variant: String,
    fractions: [f64; 2],
    residual: Kernel,
    control: Kernel,
}

#[derive(Deserialize)]
struct Response {
    variant: String,
    base: Base,
    parameters: [f64; 14],
    spin: Option<Kernel>,
}

fn unit(yaw_deg: f64, pitch_deg: f64) -> V3 {
    let (sy, cy) = yaw_deg.to_radians().sin_cos();
    let (sp, cp) = pitch_deg.to_radians().sin_cos();
    V3::new(cy * cp, sy * cp, sp)
}

fn frame(v: V3) -> Mat {
    let u = v / v.length().max(EPS);
    let right = unit(u.y.atan2(u.x).to_degrees() + 90., 0.);
    Mat::from_cols(u, right, u.cross(right))
}

fn cap(t: V3, max_len: f64) -> V3 {
    t * (max_len / t.length().max(EPS)).min(1.)
}

struct Shot {
    delivery: Delivery,
    incoming: V3,
    axes: Mat,
    offset: V2,
    driver: bool,
}

impl Shot {
    fn new(delivery: Delivery, driver: bool) -> Result<Self, String> {
        let [speed, attack, path, face, loft, toe, high] = delivery;
        if !delivery.iter().all(|q| q.is_finite())
            || speed <= 0.
            || speed > 200.
            || delivery[1..5].iter().any(|x| x.abs() >= 90.)
            || toe.abs() >= 1000.
            || high.abs() >= 1000.
        {
            return Err("unsupported delivery".into());
        }
        let incoming = unit(path, attack);
        let n = unit(face, loft);
        if incoming.dot(n) <= 0. {
            return Err("contact is separating".into());
        }
        let right = unit(face + 90., 0.);
        Ok(Self {
            delivery,
            incoming,
            axes: Mat::from_cols(n, right, n.cross(right)),
            offset: V2::new(toe, high),
            driver,
        })
    }

    fn nominal(&self) -> Basis<'_> {
        let mass = if self.driver { 0.203 } else { 0.266 };
        let inverse = (1. + (self.offset / V2::new(50., 38.)).length_squared()) / mass;
        self.basis(Mat::IDENTITY * inverse)
    }

    fn basis(&self, mobility: Mat) -> Basis<'_> {
        let mut rhs = self.axes.transpose() * self.incoming;
        rhs.x *= 1.8;
        let mut lhs = mobility * BALL + Mat::from_diagonal(V3::new(1., 3.5, 3.5));
        lhs.y_axis.y /= 0.78;
        lhs.z_axis.z /= 0.78;
        // The yaw/pitch mobility has zero off-diagonal tangent coupling.
        let impulse = lhs.inverse() * rhs;
        let tangent = cap(V3::new(0., impulse.y, impulse.z), 0.23 * impulse.x.max(0.));
        let prior = self.axes * (V3::X * impulse.x + tangent);
        Basis {
            shot: self,
            prior,
            mobility,
        }
    }

    // Solve normal rebound and the coupled tangential response in one frame.
    fn mechanics(&self, mobility: Mat, p: &[f64; 14]) -> (f64, V2) {
        let u = self.axes.transpose() * self.incoming;
        let load = ((u.x * self.delivery[0] - 80.) / 25.).clamp(-1.5, 1.5);
        let [a, b] = (self.offset / V2::new(20., 15.))
            .clamp(V2::splat(-2.), V2::splat(2.))
            .to_array();
        let design = [1., load, a * a, b * b, a * b, a, b];
        let flex = design
            .iter()
            .zip(&p[5..12])
            .map(|(x, y)| x * y)
            .sum::<f64>()
            .clamp(0., 1.);
        let k = mobility * BALL;
        let direct = 1. + k.x_axis.x;
        let cross = V2::new(k.x_axis.y, k.x_axis.z);
        let inertia = V2::new(3.5 + k.y_axis.y, 3.5 + k.z_axis.z);
        let grip = (V2::new(p[2], p[3]) + load * V2::new(p[12], p[13]))
            .clamp(V2::splat(0.35), V2::splat(1.65));
        let coupling = p[4] / (inertia.x * inertia.y).sqrt();
        let apply = |v: V2| grip / inertia * v + coupling * V2::new(v.y, v.x);
        let slip = V2::new(u.y, u.z);
        let rhs = (1. + flex) * u.x;
        let gain = apply(cross);
        let mut jn = (rhs - slip.dot(gain)) / (direct - cross.dot(gain));
        let mut jt = apply(slip - jn * cross);
        if jt.length() > 0.45 * jn.max(0.) {
            let ray = 0.45 * jt / jt.length().max(EPS);
            jn = rhs / (direct + cross.dot(ray)).max(EPS);
            jt = ray * jn;
        }
        let velocity = self.axes * V3::new(jn, jt.x, jt.y);
        let rot = frame(velocity).transpose() * velocity.cross(self.axes.x_axis);
        (velocity.length(), V2::new(rot.z, -rot.y))
    }
}

struct Basis<'a> {
    shot: &'a Shot,
    prior: V3,
    mobility: Mat,
}

impl Basis<'_> {
    fn prior_spin(&self) -> V3 {
        frame(self.prior).transpose() * self.prior.cross(self.shot.axes.x_axis)
    }

    // Convert launch coordinates into dimensionless impulse residuals.
    fn encode(&self, y: Launch) -> Launch {
        let speed = self.shot.delivery[0];
        let v = unit(y[2], y[1]) * y[0] / speed;
        let d = self.shot.axes.transpose() * (v - self.prior);
        let spin = y[3] * RADIUS / (RPM * 2.5 * speed * MPH);
        let (sin, cos) = y[4].to_radians().sin_cos();
        let w = self.prior_spin();
        [d.x, d.y, d.z, spin * cos + w.y, spin * sin - w.z]
    }

    fn contact(&self, delta: Launch) -> Result<Launch, String> {
        let s = self.shot;
        let proposed = self.prior + s.axes * V3::new(delta[0], delta[1], delta[2]);
        if !proposed.length_squared().is_finite()
            || proposed.length() < 1e-10
            || !delta.iter().all(|x| x.is_finite())
        {
            return Err("invalid impulse".into());
        }
        // Recover a single contact normal from the proposed angular impulse.
        let f = frame(proposed);
        let w = self.prior_spin();
        let omega = f.y_axis * (w.y - delta[3]) + f.z_axis * (w.z + delta[4]);
        let offset = omega.cross(f.x_axis) / proposed.length();
        if !offset.length_squared().is_finite() {
            return Err("invalid angular impulse".into());
        }
        let guess = offset + f.x_axis * (1. - offset.length_squared()).max(0.).sqrt();
        let face = s.axes.x_axis;
        let tangent = cap(guess - guess.dot(face) * face, 7_f64.to_radians().sin());
        let n = face * (1. - tangent.length_squared()).max(0.).sqrt() + tangent;
        let approach = s.incoming.dot(n);
        if approach <= 0. {
            return Err("no closing impulse".into());
        }
        // Bound normal restitution, tangential friction and available work.
        let inv = 1. + BALL * self.mobility.x_axis.x;
        let normal = proposed.dot(n).clamp(approach / inv, 2. * approach / inv);
        let t = proposed - proposed.dot(n) * n;
        let axis = t / t.length().max(EPS);
        let remaining = (2. * approach * normal - inv * normal * normal).max(0.);
        let work = s.incoming.dot(axis);
        let max_t = (work + (work * work + (inv + 2.5) * remaining).sqrt()) / (inv + 2.5);
        let velocity =
            (n * normal + axis * t.length().min(0.45 * normal).min(max_t)) * s.delivery[0] * MPH;
        let omega = velocity.cross(n) * (2.5 / RADIUS);
        let f = frame(velocity);
        let axis_deg = if omega.length() < 1e-8 {
            0.
        } else {
            omega.dot(f.z_axis).atan2(-omega.dot(f.y_axis)).to_degrees()
        };
        Ok([
            velocity.length() / MPH,
            f.x_axis.z.clamp(-1., 1.).asin().to_degrees(),
            f.x_axis.y.atan2(f.x_axis.x).to_degrees(),
            omega.length() * RPM,
            axis_deg,
        ])
    }

    fn corrected(&self, kernel: &Kernel, gear: bool) -> Result<Launch, String> {
        let mut prior = self.contact([0.; 5])?;
        prior[3] = (prior[3] - 17.5 * self.shot.offset.y).max(0.);
        if gear {
            prior[4] -= self.shot.offset.x * if self.shot.driver { 0.25 } else { 0.06 };
        }
        let mut delta = kernel.residual(
            self.shot,
            if gear {
                "contact_gear"
            } else {
                "contact_robust"
            },
        )?;
        for (v, change) in delta.iter_mut().zip(self.encode(prior)) {
            *v += change;
        }
        self.contact(delta)
    }

    // Recoil includes head yaw and pitch. Constrain speed and spin together.
    fn budget(&self, mut y: Launch) -> Result<Launch, String> {
        let s = self.shot;
        let direction = unit(y[2], y[1]);
        let mag = y[0] / s.delivery[0];
        let f = frame(direction);
        let (sin, cos) = y[4].to_radians().sin_cos();
        let spin_speed = y[3] * RADIUS / (RPM * s.delivery[0] * MPH);
        let spin = (sin * f.z_axis - cos * f.y_axis) * spin_speed;
        let offset = spin.cross(direction) / (2.5 * mag.max(EPS));
        let normal = offset + direction * (1. - offset.length_squared()).max(0.).sqrt();
        let v = direction * mag;
        let recoil = BALL * (self.mobility * (s.axes.transpose() * v));
        let change = v + s.axes * recoil;
        let closing = s.incoming.dot(normal);
        let response = change.dot(normal);
        let cost = change.dot(v) + 0.4 * spin_speed.powi(2);
        let low = closing / response.max(EPS);
        let high = (2. * low).min(2. * s.incoming.dot(v) / cost.max(EPS));
        if response <= 0. || closing <= 0. || low > high + 1e-10 {
            return Err("infeasible recoil".into());
        }
        let scale = low.max(1.).min(high);
        y[0] *= scale;
        y[3] *= scale;
        if !y.iter().all(|x| x.is_finite()) || y[0] <= 0. || y[3] < 0. {
            return Err("invalid launch".into());
        }
        Ok(y)
    }
}

impl Response {
    fn predict(&self, shot: Shot, head: Head) -> Result<Launch, String> {
        let p = &self.parameters;
        let bounds = [
            (0., 1.),
            (0., 1.),
            (0.4, 1.6),
            (0.4, 1.6),
            (-0.18, 0.18),
            (0.45, 0.95),
            (-0.18, 0.18),
            (-0.18, 0.18),
            (-0.18, 0.18),
            (-0.18, 0.18),
            (-0.18, 0.18),
            (-0.18, 0.18),
            (-0.3, 0.3),
            (-0.3, 0.3),
        ];
        if self.base.variant != "speed"
            || p.iter()
                .zip(bounds)
                .any(|(x, (lo, hi))| !(lo..=hi).contains(x))
            || self.base.fractions.iter().any(|x| !(0.0..=1.0).contains(x))
        {
            return Err("invalid contact parameters".into());
        }
        let (mix_speed, mix_rate, mix_axis) = match self.variant.as_str() {
            "combined" | "squared" | "load" => (0.15, 0.25, 0.75),
            "axis" => (0., 0., 1.),
            "shrink" => (0., 0., 0.4),
            "joint" => (1., 1., 1.),
            "normal" | "residual" | "residual_load" => (1., 0., 0.),
            "residual_half" => (0.5, 0., 0.),
            _ => return Err("unknown contact response".into()),
        };
        let nominal = shot.nominal();
        let base = shot.basis(head.mobility(shot.offset, self.base.fractions));
        let residual = self.base.residual.residual(&shot, "contact_gear")?;
        let mut target = nominal.corrected(&self.base.control, true)?;
        target[0] = base.budget(base.contact(residual)?)?[0];
        target = base.budget(base.contact(base.encode(target))?)?;
        if self.variant.starts_with("residual") {
            let kernel = self.spin.as_ref().ok_or("missing spin kernel")?;
            let corrected = nominal.corrected(kernel, false)?;
            target[3..].copy_from_slice(&corrected[3..]);
        }
        let mobility = head.mobility(shot.offset, [p[0], p[1]]);
        let (ratio, spin) = shot.mechanics(mobility, p);
        let speed = shot.delivery[0];
        let rate = spin.length();
        let rpm = rate * speed * 2.5 * RPM * MPH / RADIUS;
        let tilt = spin.x.atan2(spin.y).to_degrees();
        let delta = (tilt - target[4] + 180.).rem_euclid(360.) - 180.;
        target[0] += mix_speed * (speed * ratio - target[0]);
        target[3] += mix_rate * (rpm - target[3]);
        target[4] += mix_axis * (rate / 0.01).min(1.) * delta;
        let final_basis = shot.basis(mobility);
        final_basis.budget(final_basis.contact(final_basis.encode(target))?)
    }
}

/// Predict speed (mph), elevation and direction (degrees), spin (rpm) and axis
/// (degrees). Inputs are club mph, attack, path, face and loft in degrees,
/// toe and high strike offsets in mm. Only right-handed head scenarios apply.
/// Verify the model file digest against its receipt before deserializing.
pub fn predict(bundle: &Value, head: &str, delivery: [f64; 7]) -> Result<[f64; 5], String> {
    if bundle["schema"] != "dimple-lead-fit-v1" || bundle["generation_only"] != true {
        return Err("expected a frozen Lead generation model".into());
    }
    let profile = Head::from_key(head)?;
    let shot = Shot::new(delivery, head != "pro241")?;
    let state = Response::deserialize(&bundle["heads"][head])
        .map_err(|e| format!("invalid response: {e}"))?;
    if state.base.key != head || bundle["choices"][head] != state.variant {
        return Err("contact scenario or response mismatch".into());
    }
    state.predict(shot, profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn synthetic(key: &str) -> Value {
        let center = [0.; 12];
        let kernel = json!({"name":"contact_gear","heads":[
            {"centers":[center],"coef":[[0.,0.,0.]]},
            {"centers":[center],"coef":[[0.,0.]]}]});
        json!({"schema":"dimple-lead-fit-v1","generation_only":true,"choices":{key:"combined"},
            "heads":{key:{"variant":"combined",
            "parameters":[0.75,0.75,1.,1.,0.,0.8,0.,0.,0.,0.,0.,0.,0.,0.],
            "base":{"key":key,"variant":"speed","fractions":[0.5,0.5],
            "control":kernel,"residual":kernel}}}})
    }

    #[test]
    fn centered_normal_strike_and_mirrored_misses() {
        let key = "tsi3";
        let b = synthetic(key);
        let centered = predict(&b, key, [100., 0., 0., 0., 0., 0., 0.]).unwrap();
        let expected = 180. / (1. + BALL / 0.2025);
        assert!((centered[0] - expected).abs() < 1e-9);
        assert!(centered[1..].iter().all(|q| q.abs() < 1e-9));
        let strike = |sign: f64| {
            predict(
                &b,
                key,
                [100., 2., sign * 3., sign * 5., 13., sign * 16., 4.],
            )
            .unwrap()
        };
        let a = strike(1.);
        let b = strike(-1.);
        assert!(a[0] < centered[0] && a[3] > 0.);
        for i in [0, 1, 3] {
            assert!((a[i] - b[i]).abs() < 1e-8);
        }
        for i in [2, 4] {
            assert!((a[i] + b[i]).abs() < 1e-8);
        }
    }

    #[test]
    fn joint_response_preserves_work_and_restitution_bounds() {
        for key in ["tsi3", "stealth_plus", "pro241"] {
            let fit = synthetic(key);
            let head = Head::from_key(key).unwrap();
            for toe in [-35., 0., 30.] {
                for high in [-15., 0., 20.] {
                    let delivery = [90., -4., 3., -5., 21., toe, high];
                    let s = Shot::new(delivery, key != "pro241").unwrap();
                    let [mph, pitch, yaw, rpm, axis] = predict(&fit, key, delivery).unwrap();
                    // Reconstruct the ball's impulse, contact normal and head recoil
                    // in SI units directly from the five public outputs.
                    let u = s.incoming * (delivery[0] * MPH);
                    let v = unit(yaw, pitch) * (mph * MPH);
                    let j = BALL * v;
                    let mobility = head.mobility(s.offset, [0.75, 0.75]);
                    let recoil = s.axes * mobility * s.axes.transpose() * j;
                    let (sin, cos) = axis.to_radians().sin_cos();
                    let w = frame(v) * V3::new(0., -cos, sin) * (rpm / RPM);
                    let shift = w.cross(v) * (0.4 * RADIUS / v.length_squared());
                    let normal = shift + (1. - shift.length_squared()).sqrt() * v.normalize();
                    let e = (v + recoil - u).dot(normal) / u.dot(normal);
                    let ball_energy = 0.5
                        * BALL
                        * (v.length_squared() + 0.4 * RADIUS.powi(2) * w.length_squared());
                    let head_loss = j.dot(u - recoil * 0.5);
                    assert!(ball_energy <= head_loss + 1e-8);
                    assert!((-1e-9..=1.000000001).contains(&e));
                    assert!(normal.dot(s.axes.x_axis) >= 7_f64.to_radians().cos() - 1e-10);
                    assert!((j - j.dot(normal) * normal).length() <= 0.45 * j.dot(normal) + 1e-9);
                }
            }
        }
    }

    #[test]
    fn rejects_nonclosing_delivery_and_malformed_fit() {
        let key = "pro241";
        let mut b = synthetic(key);
        let shot = [85., -4., 0., 1., 26., 4., 3.];
        assert!(predict(&b, key, shot).is_ok());
        for bad in [[0.; 7], [f64::NAN; 7], [75., 0., -60., 60., 0., 0., 0.]] {
            assert!(predict(&b, key, bad).is_err());
        }
        assert!(predict(&b, "unknown", shot).is_err());
        b["heads"][key]["base"]["control"]["heads"][0]["coef"] = json!([[0.]]);
        assert!(predict(&b, key, shot).is_err());
    }

    #[test]
    #[ignore = "requires private Lead pilot and generation model under LEAD_RUNS"]
    fn pilot_parity() {
        use std::{env, fs, path::PathBuf};
        let runs = PathBuf::from(env::var_os("LEAD_RUNS").expect("set LEAD_RUNS"));
        let read =
            |path: PathBuf| -> Value { serde_json::from_slice(&fs::read(path).unwrap()).unwrap() };
        let fit = read(runs.join("lead-fit-02/fit.json"));
        let pilot = runs.join("lead-scenes-01");
        let entries = read(pilot.join("collection.json"));
        let mut max_error = [0_f64; 5];
        let mut cases = 0;
        for entry in entries["cases"].as_array().unwrap() {
            let scene = read(
                pilot
                    .join("scenes")
                    .join(entry["id"].as_str().unwrap())
                    .join("scene.json"),
            );
            if scene["hit"] != true {
                continue;
            }
            assert_eq!(scene["impact_mode"], "response");
            let club = &scene["club"];
            let x = [
                "club_mph",
                "attack_deg",
                "path_deg",
                "face_deg",
                "loft_deg",
                "toe_mm",
                "high_mm",
            ]
            .map(|q| club["delivery"][q].as_f64().unwrap());
            let actual = predict(&fit, scene["head"].as_str().unwrap(), x).unwrap();
            for i in 0..5 {
                let expected = club["separation_mph_deg_deg_rpm_deg"][i].as_f64().unwrap();
                max_error[i] = max_error[i].max((actual[i] - expected).abs());
            }
            cases += 1;
        }
        eprintln!("Lead impact parity over {cases} strikes, maximum absolute errors {max_error:?}");
        assert_eq!(cases, 24);
        for (e, limit) in max_error.iter().zip([1e-9, 1e-9, 1e-9, 1e-7, 1e-9]) {
            assert!(*e < limit);
        }
    }
}

//! Lead reconstruction from detections. Right and up are positive in the
//! address frame. Times are frame midpoints in seconds relative to a trigger,
//! which is only a search window, never the assumed time of contact.
mod trajectory;
use glam::{DMat3, DMat4, DVec2, DVec3, DVec4};
use serde_json::Value;
pub use trajectory::{trace, trace_approach};

const MPH: f64 = 0.44704;
const DIAMETER: f64 = 0.04267;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, Default)]
pub struct Estimate {
    /// Ball mph, vertical launch degrees, horizontal launch degrees.
    pub launch: Option<[f64; 3]>,
    pub impact_s: Option<f64>,
    /// Club mph, attack degrees, path degrees. Arc-regularized estimates.
    pub delivery: Option<[f64; 3]>,
    /// RMS reprojection discrepancy of moving ball inliers.
    pub residual_px: Option<f64>,
}

struct Camera {
    axes: DMat3,
    rest: DVec3,
    focal: f64,
    fy: f64,
    center: DVec2,
    scan: f64,
    height: f64,
}

#[derive(Clone, Copy)]
struct Sample {
    t: f64,
    ray: DVec2,
    size: f64,
    w: f64,
}

impl Camera {
    fn parse(camera: &Value, [u, v, _]: [f64; 3]) -> Option<Self> {
        let rows: [[f64; 3]; 3] = serde_json::from_value(camera.get("matrix")?.clone()).ok()?;
        let axes = DMat3::from_cols_array_2d(&rows).transpose();
        let eye = DVec3::from_array(serde_json::from_value(camera.get("eye")?.clone()).ok()?);
        let focal = camera["focal"].as_f64()?;
        let fy = match camera.get("fy") {
            Some(v) => v.as_f64()?,
            None => focal,
        };
        let center = DVec2::new(camera["cx"].as_f64()?, camera["cy"].as_f64()?);
        let height = camera["height"].as_f64().unwrap_or(540.);
        let scan = camera["readout_s"].as_f64().unwrap_or(0.);
        if !eye.is_finite()
            || axes.determinant() <= 0.
            || !(axes * axes.transpose()).abs_diff_eq(DMat3::IDENTITY, 0.01)
            || !(50.0..=6000.).contains(&focal)
            || !(50.0..=6000.).contains(&fy)
            || height < 1.
            || scan.abs() > 0.01
        {
            return None;
        }
        // The world horizontal origin is the ball. Intersect its observed
        // ray with the vertical through that point. This works with ground-
        // relative or ball-relative eye height, without a known tee height.
        let ray = DVec3::new((u - center.x) / focal, (center.y - v) / fy, 1.);
        let xy = (axes.transpose() * ray).truncate();
        let depth = -eye.truncate().dot(xy) / xy.length_squared();
        if !(0.2..15.).contains(&depth) || (eye.truncate() + xy * depth).length() > 0.12 {
            return None;
        }
        Some(Self {
            axes,
            rest: ray * depth,
            focal,
            fy,
            center,
            height,
            scan,
        })
    }

    fn samples(&self, observations: &[[f64; 5]]) -> Vec<Sample> {
        let mut samples = Vec::new();
        for &[time, u, v, d, confidence] in observations {
            let ray = DVec2::new(
                (u - self.center.x) / self.focal,
                (self.center.y - v) / self.fy,
            );
            if !(-0.09..=0.12).contains(&time)
                || !ray.is_finite()
                || ray.length() > 3.0
                || !confidence.is_finite()
                || confidence <= 0.
            {
                continue;
            }
            samples.push(Sample {
                t: time,
                ray,
                size: d,
                w: confidence.min(1.),
            });
        }
        // Two proposals from one exposure are not two observations, even
        // when the rolling shutter gives them different row timestamps.
        samples.sort_by(|a, b| a.t.total_cmp(&b.t).then_with(|| b.w.total_cmp(&a.w)));
        samples.dedup_by(|a, b| (a.t - b.t).abs() < 0.0001);
        for s in &mut samples {
            let v = self.center.y - s.ray.y * self.fy;
            s.t += self.scan * (((v + 0.5) / self.height).clamp(0., 1.) - 0.5);
        }
        samples.sort_by(|a, b| a.t.total_cmp(&b.t));
        samples
    }
}

fn metrics(v: DVec3) -> [f64; 3] {
    [
        v.length() / MPH,
        v.z.atan2(v.x.hypot(v.y)).to_degrees(),
        v.y.atan2(v.x).to_degrees(),
    ]
}

// Short-window Taylor approximation to the flight module, without spin,
// weather or turf inputs. Nominal lift and drag, zero side force. These are
// assumptions, and the early centers cannot determine spin or landing.
fn acceleration(v: DVec3) -> DVec3 {
    let lift = v.cross(DVec3::Z).normalize_or_zero().cross(v);
    let scale = 0.5 * 1.184 * std::f64::consts::PI * (DIAMETER / 2.).powi(2) / 0.04593;
    scale * v.length() * (0.17 * lift - 0.25 * v) - 9.80665 * DVec3::Z
}

struct Fit {
    v: DVec3,
    time: f64,
    cost: f64,
    count: usize,
    span: f64,
    residual: f64,
}

struct Ball<'a> {
    c: &'a Camera,
    data: &'a [Sample],
}

impl Ball<'_> {
    // At fixed contact time, any candidate camera-depth velocity gives
    // transverse velocities b + ray * vz. Two moving centers determine vz.
    fn seed(&self) -> Option<(DVec3, f64)> {
        let mut best = None;
        let mut lowest = f64::INFINITY;
        let n = self.data.len().min(10);
        let mut pairs = [(DVec2::ZERO, DVec2::ZERO); 10];
        let gravity = self.c.axes * (-9.80665 * DVec3::Z);
        let rest = self.c.rest;
        let steps = if n <= 4 { 125 } else { 25 };
        for i in -steps..=steps {
            let time = i as f64 * 0.025 / steps as f64;
            let mut seen = 0;
            for i in 0..n {
                let s = self.data[i * (self.data.len() - 1) / (n - 1)];
                let dt = s.t - time;
                if dt < 0.0004 {
                    continue;
                }
                let p = rest + 0.5 * gravity * dt * dt;
                let b = (s.ray * p.z - p.truncate()) / dt;
                for &(r0, b0) in &pairs[..seen] {
                    let dr = s.ray - r0;
                    if dr.length_squared() < 0.0003 {
                        continue;
                    }
                    let vz = dr.dot(b0 - b) / dr.length_squared();
                    let v = self.c.axes.transpose() * (b + s.ray * vz).extend(vz);
                    if v.x < 1.
                        || v.length_squared() > 115. * 115.
                        || v.y.abs() > v.x
                        || v.z < -0.35 * v.x
                    {
                        continue;
                    }
                    let score = self.fit(v, time, None).cost;
                    if score < lowest {
                        best = Some((v, time));
                        lowest = score;
                    }
                }
                pairs[seen] = (s.ray, b);
                seen += 1;
            }
        }
        best
    }

    // Damped Gauss-Newton in world m/s and milliseconds. A Cauchy loss
    // limits occlusions and the diameter is a weaker cue than the center.
    fn fit(&self, v: DVec3, time: f64, mut eq: Option<&mut Equations>) -> Fit {
        let cam = self.c;
        let a = cam.axes * acceleration(v);
        let cv = cam.axes * v;
        let mut cost = 0.;
        let mut count = 0;
        let mut first = f64::INFINITY;
        let mut last = f64::NEG_INFINITY;
        let mut sum = 0.;
        let sigma = 2.5;
        for s in self.data {
            let dt = (s.t - time).max(0.);
            let p = cam.rest + dt * (cv + 0.5 * dt * a);
            if p.z < DIAMETER {
                cost += 14. * s.w;
                continue;
            }
            let scale = cam.focal / p.z;
            let predicted = p.truncate() / p.z;
            let error = DVec2::new(cam.focal, cam.fy) * (s.ray - predicted);
            let d2 = error.length_squared();
            let r2 = d2 / (sigma * sigma);
            cost += s.w * r2.ln_1p();
            if dt < 0.0002 {
                continue;
            }
            if d2 < 7.5 * 7.5 {
                count += 1;
                first = first.min(s.t);
                last = last.max(s.t);
                sum += d2;
            }
            let jac =
                |j: DVec3| (dt * (cam.axes.transpose() * j)).extend(-0.001 * j.dot(cv + a * dt));
            if let Some(e) = eq.as_deref_mut() {
                let w = s.w / (sigma * sigma + d2);
                e.add(jac(scale * DVec3::new(1., 0., -predicted.x)), error.x, w);
                e.add(
                    jac((cam.fy / p.z) * DVec3::new(0., 1., -predicted.y)),
                    error.y,
                    w,
                );
            }
            if (1.5..100.).contains(&s.size) {
                let size = if cam.focal == cam.fy {
                    scale * DIAMETER
                } else {
                    (cam.focal * cam.fy).sqrt() * DIAMETER / p.z
                };
                let err = s.size - size;
                let var = (0.2 * s.size).max(2.5).powi(2);
                cost += 0.25 * s.w * (err * err / var).ln_1p();
                if let Some(e) = eq.as_deref_mut() {
                    e.add(
                        jac(-size / p.z * DVec3::Z),
                        err,
                        0.25 * s.w / (var + err * err),
                    );
                }
            }
        }
        // Weak directional prior for short, nearly parallel sight lines.
        let sd = (v.x * 0.25).max(2.);
        cost += (v.y / sd).powi(2);
        if let Some(e) = eq {
            e.add(DVec4::Y, -v.y, 1. / (sd * sd));
        }
        Fit {
            v,
            time,
            cost,
            count,
            span: last - first,
            residual: (sum / (count.max(1) as f64)).sqrt(),
        }
    }

    fn estimate(&self) -> Option<Fit> {
        if self.data.len() < 2 {
            return None;
        }
        let (v, t) = self.seed()?;
        let mut best = self.fit(v, t, None);
        let mut damping = 0.001;
        for _ in 0..24 {
            let mut eq = Equations::default();
            self.fit(best.v, best.time, Some(&mut eq));
            let step = eq.step(damping);
            let v = best.v + step.truncate();
            let time = best.time + step.w * 0.001;
            if !step.is_finite() || step.length_squared() < 1e-10 {
                break;
            }
            if time.abs() <= 0.026 && v.x > 1. && v.length() < 115. {
                let next = self.fit(v, time, None);
                if next.cost < best.cost {
                    best = next;
                    damping = (damping / 3.).max(1e-7);
                    continue;
                }
            }
            damping *= 10.;
        }
        let [mph, elevation, dir] = metrics(best.v);
        (best.count >= 2
            && best.count * 2 >= self.data.len()
            && best.span > 0.0025
            && (4.0..245.).contains(&mph)
            && (-15.0..75.).contains(&elevation)
            && dir.abs() < 50.)
            .then_some(best)
    }
}

struct Equations {
    h: DMat4,
    b: DVec4,
}
impl Default for Equations {
    fn default() -> Self {
        Self {
            h: DMat4::ZERO,
            b: DVec4::ZERO,
        }
    }
}
impl Equations {
    fn add(&mut self, j: DVec4, error: f64, w: f64) {
        self.b += j * (error * w);
        self.h += DMat4::from_cols(j * j.x, j * j.y, j * j.z, j * j.w) * w;
    }

    fn step(&self, lambda: f64) -> DVec4 {
        let diag = DVec4::new(
            self.h.x_axis.x,
            self.h.y_axis.y,
            self.h.z_axis.z,
            self.h.w_axis.w,
        );
        (self.h + DMat4::from_diagonal(lambda * diag + DVec4::splat(1e-8))).inverse() * self.b
    }
}

// Extend the previous Lead 1.36 m downswing prior. Solve for the tangent at
// contact and a lateral face offset. One view cannot uniquely infer the swing
// plane, offset and attack simultaneously, so shrink angles and offset
// toward a near-target strike. This is not a measured face pose or strike.
struct Club<'a> {
    c: &'a Camera,
    data: Vec<Sample>,
}
impl<'a> Club<'a> {
    fn approach(c: &'a Camera, club: &[[f64; 5]], impact_s: f64) -> Self {
        let data = c
            .samples(club)
            .into_iter()
            .map(|mut s| {
                s.t -= impact_s;
                s
            })
            .filter(|s| (-0.027..=-0.0008).contains(&s.t))
            .collect();
        Self { c, data }
    }

    fn position(p: DVec4, lag: f64, accel: f64) -> DVec3 {
        let x = p.x * lag / 1.36;
        let bend = 1. - x.cos();
        DVec3::new(
            -0.020 - 1.36 * x.sin() + accel * 1.36 * bend,
            p.w - p.y * lag - 0.56 * bend,
            -0.008 - p.z * lag + 1.14 * bend,
        )
    }

    fn cost(&self, p: DVec4, accel: f64, mut eq: Option<&mut Equations>) -> (f64, usize) {
        let mut cost = (accel / 0.55).powi(2);
        let mut count = 0;
        for sample in &self.data {
            let lag = -sample.t;
            let ray = sample.ray.extend(1.).normalize();
            let reject = |v: DVec3| v - v.dot(ray) * ray;
            let r = reject(self.c.rest + self.c.axes * Self::position(p, lag, accel));
            let sigma = 0.010 + 0.04 * (p.x * lag).powi(2);
            let d2 = r.length_squared();
            let w = sample.w;
            cost += w * (d2 / sigma.powi(2)).ln_1p();
            if d2 < 0.075 * 0.075 {
                count += 1;
            }
            if let Some(e) = eq.as_deref_mut() {
                let a = p.x * lag / 1.36;
                let dx = lag
                    * DVec3::new(
                        -a.cos() + accel * a.sin(),
                        -0.56 * a.sin() / 1.36,
                        1.14 * a.sin() / 1.36,
                    );
                let jx = reject(self.c.axes * dx);
                let jy = reject(self.c.axes.y_axis);
                let jz = reject(self.c.axes.z_axis);
                for i in 0..3 {
                    let j = DVec4::new(jx[i], -lag * jy[i], -lag * jz[i], jy[i]);
                    e.add(j, -r[i], w / (sigma * sigma + d2));
                }
            }
        }
        let scale = p.x.max(9.);
        for (j, sd) in [
            (DVec4::Y, scale * 0.12),
            (DVec4::Z + DVec4::X * 0.04, scale * 0.09),
            (DVec4::W, 0.026),
        ] {
            let error = -p.dot(j);
            cost += (error / sd).powi(2);
            if let Some(e) = eq.as_deref_mut() {
                e.add(j, error, 1. / (sd * sd));
            }
        }
        (cost, count)
    }

    fn fit(&self, accel: f64) -> (f64, DVec4, usize) {
        let mut best = f64::INFINITY;
        let mut p = DVec4::ZERO;
        for speed in 5..=69 {
            let s = speed as f64;
            let candidate = DVec4::new(s, 0., -0.04 * s, 0.);
            let cost = self.cost(candidate, accel, None).0;
            if cost < best {
                best = cost;
                p = candidate;
            }
        }
        let mut damping = 0.001;
        for _ in 0..16 {
            let mut eq = Equations::default();
            self.cost(p, accel, Some(&mut eq));
            let step = eq.step(damping);
            if !step.is_finite() || step.length_squared() < 1e-9 {
                break;
            }
            let next = p + step;
            let cost = self.cost(next, accel, None).0;
            if next.x > 4. && next.x < 70. && cost < best {
                p = next;
                best = cost;
                damping = (damping / 3.).max(1e-7);
            } else {
                damping *= 10.;
            }
        }
        (best, p, self.cost(p, accel, None).1)
    }

    fn estimate(&self) -> Option<ArcFit> {
        if self.data.len() < 2
            || self.data.last()?.t < -0.014
            || self.data.last()?.t - self.data.first()?.t < 0.0025
        {
            return None;
        }
        // Allow tangential acceleration relative to v²/r. The nominal arc
        // has constant speed and remains preferred for sparse observations.
        let (_, p, count, accel) = (-4..=5)
            .map(|i| {
                let accel = i as f64 * 0.2;
                let (loss, p, count) = self.fit(accel);
                (loss, p, count, accel)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))?;
        let result = metrics(p.truncate());
        (count >= 2
            && count * 3 >= 2 * self.data.len()
            && p.x > 5.
            && p.x < 69.
            && result[1].abs() < 30.
            && result[2].abs() < 35.)
            .then_some(ArcFit { p, accel, count })
    }
}
struct ArcFit {
    p: DVec4,
    accel: f64,
    count: usize,
}
struct Reconstruction {
    camera: Camera,
    flight: Fit,
    moving: Vec<Sample>,
    approach: Vec<Sample>,
    arc: Option<ArcFit>,
}

/// Address = [u, v, diameter] at rest. Each detection = [time, u, v, diameter,
/// confidence]. Supply frame times, not already row-corrected timestamps.
pub fn solve(camera: &Value, address: [f64; 3], ball: &[[f64; 5]], club: &[[f64; 5]]) -> Estimate {
    let Some(fit) = reconstruct(camera, address, ball, club) else {
        return Estimate::default();
    };
    Estimate {
        launch: Some(metrics(fit.flight.v)),
        impact_s: Some(fit.flight.time),
        delivery: fit.arc.map(|a| metrics(a.p.truncate())),
        residual_px: Some(fit.flight.residual),
    }
}

fn reconstruct(
    camera: &Value,
    address: [f64; 3],
    ball: &[[f64; 5]],
    club: &[[f64; 5]],
) -> Option<Reconstruction> {
    let c = Camera::parse(camera, address)?;
    let rest = c.rest.truncate() / c.rest.z;
    let moving: Vec<_> = c
        .samples(ball)
        .into_iter()
        .filter(|s| {
            ((s.ray - rest) * DVec2::new(c.focal, c.fy)).length() > 5. && s.t > -0.025 && s.t < 0.1
        })
        .collect();
    let fit = (Ball {
        c: &c,
        data: &moving,
    })
    .estimate()?;
    let model = Club::approach(&c, club, fit.time);
    let arc = model.estimate();
    let approach = model.data;
    Some(Reconstruction {
        camera: c,
        flight: fit,
        moving,
        approach,
        arc,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn camera() -> Value {
        json!({"matrix":[[1.,0.,0.],[0.,-0.8,0.6],[0.,-0.6,-0.8]],
            "eye":[0.5,0.72,0.96],"focal":360.,"cx":479.5,"cy":269.5,"readout_s":0.003})
    }
    const ADDRESS: [f64; 3] = [329.5, 269.5, 12.801];
    const HIT: f64 = -0.00237;
    #[test]
    fn separate_focal_lengths_preserve_rays_and_row_clock() {
        let mut k = camera();
        k["fy"] = json!(365.);
        let camera = Camera::parse(&k, ADDRESS).unwrap();
        let sample = camera.samples(&[[0.01, 365., 233., 12., 1.]])[0];
        assert!((sample.ray.y - 0.1).abs() < 1e-12);
        assert!((sample.t - (0.01 + 0.003 * (233.5 / 540. - 0.5))).abs() < 1e-12);
        k["fy"] = json!(0.);
        assert!(Camera::parse(&k, ADDRESS).is_none());
    }

    fn observation(t: f64, p: DVec3) -> [f64; 5] {
        let depth = 1.2 - 0.6 * p.y - 0.8 * p.z;
        let u = 479.5 + 360. * (p.x - 0.5) / depth;
        let v = 269.5 - 360. * (-0.8 * p.y + 0.6 * p.z) / depth;
        let time = HIT + t - 0.003 * ((v + 0.5) / 540. - 0.5);
        [time, u, v, DIAMETER * 360. / depth, 1.]
    }
    fn flight() -> Vec<[f64; 5]> {
        (1..=8)
            .map(|i| {
                let dt = i as f64 / 240.;
                let p = DVec3::new(38., 2., 12.) * dt - DVec3::Z * 4.903325 * dt * dt;
                observation(dt, p)
            })
            .collect()
    }

    #[test]
    fn estimated_time_with_misses_bad_center_and_rolling_shutter() {
        let mut samples = flight();
        samples.remove(2);
        samples[4][1] += 125.;
        samples[4][2] -= 34.;
        samples[3][3] = 48.;
        samples.push(observation(-0.015, DVec3::ZERO));
        let result = solve(&camera(), ADDRESS, &samples, &[]);
        let launch = result.launch.unwrap();
        let reference = metrics(DVec3::new(38., 2., 12.));
        assert!(
            (result.impact_s.unwrap() - HIT).abs() < 0.0003,
            "{result:?}"
        );
        for i in 0..3 {
            assert!((launch[i] - reference[i]).abs() < 1.5, "{result:?}");
        }
        assert!(result.delivery.is_none());
    }

    #[test]
    fn trace_uses_corrected_times_and_reports_arc_sparsity() {
        let ball = flight();
        let params = DVec4::new(28., 0.7, -1.3, 0.01);
        let club = [0.018, 0.014, 0.010, 0.006, 0.002]
            .map(|lag| observation(-lag, Club::position(params, lag, 0.)));
        let result = solve(&camera(), ADDRESS, &ball, &club);
        let t = trace(&camera(), ADDRESS, &ball, &club);
        let a = result.delivery.unwrap();
        assert_eq!(t["club"]["attack_deg"], a[1]);
        assert_eq!(t["club"]["club_path_deg"], a[2]);
        assert_eq!(t["ball"]["launch_angle_deg"], result.launch.unwrap()[1]);
        assert_eq!(t["club"]["frames"].as_array().unwrap().len(), 5);
        assert_eq!(
            trace_approach(&camera(), ADDRESS, &club, result.impact_s.unwrap()).unwrap(),
            t["club"]
        );
        assert!(trace_approach(&camera(), ADDRESS, &club, f64::NAN).is_none());
        let event = t["ball"]["frames"][0]["row_time_s"].as_f64().unwrap();
        assert!((event - (HIT + 1. / 240.)).abs() < 1e-9);
        assert!(trace(&camera(), ADDRESS, &ball, &club[..1])["club"].is_null());
    }

    #[test]
    fn rejects_no_motion_duplicate_time_and_invalid_geometry() {
        let mut samples = vec![observation(0.001, DVec3::ZERO); 5];
        assert!(solve(&camera(), ADDRESS, &samples, &[]).launch.is_none());
        samples.fill(flight()[0]);
        samples[1][1] += 40.;
        samples[1][2] -= 20.;
        assert!(solve(&camera(), ADDRESS, &samples, &[]).launch.is_none());
        assert!(solve(&Value::Null, ADDRESS, &flight(), &[])
            .launch
            .is_none());
        assert!(solve(&camera(), [f64::NAN; 3], &flight(), &[])
            .launch
            .is_none());
    }

    #[test]
    fn two_frame_speed_and_negative_forward_camera_offset() {
        let mut c = camera();
        c["eye"][0] = json!(-0.1);
        let shift = DVec3::X * 0.6;
        let center = observation(0., shift);
        let pixels = [center[1], center[2], center[3]];
        let v = DVec3::new(60., 0., 10.);
        let ball = [0.0035, 0.00767].map(|dt| observation(dt, shift + dt * v));
        let result = solve(&c, pixels, &ball, &[]);
        assert!(
            (result.launch.unwrap()[0] - metrics(v)[0]).abs() < 2.,
            "{result:?}"
        );
        assert!((result.impact_s.unwrap() - HIT).abs() < 0.0002);
    }

    #[test]
    fn club_uses_only_preimpact_track() {
        let mut track: Vec<_> = (1..=6)
            .map(|i| {
                let lag = i as f64 / 240.;
                let arc = lag * 32. / 1.36;
                let bend = 1. - arc.cos();
                let p = DVec3::new(
                    -0.02 - 1.36 * arc.sin(),
                    -0.56 * bend,
                    -0.008 + 1.28 * lag + 1.14 * bend,
                );
                observation(-lag, p)
            })
            .collect();
        track.push(observation(0.01, DVec3::new(-0.25, 0.07, 0.04)));
        let fit = solve(&camera(), ADDRESS, &flight(), &track);
        let [mph, attack, path] = fit.delivery.unwrap();
        assert!(
            (mph - 32. / MPH).abs() < 2. && (attack + 2.3).abs() < 1. && path.abs() < 1.,
            "{fit:?}"
        );
        assert!(solve(&camera(), ADDRESS, &flight(), &track[..1])
            .delivery
            .is_none());
    }
}

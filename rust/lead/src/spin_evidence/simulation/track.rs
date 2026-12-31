//! The first BallNet studies used one resting center and two different motion
//! gates. Keep this fitter independent of the later dense-tracker contract.
use super::{direction, images::Lens, Result, V};
use crate::{
    impact::{kernel, trust::Bounded},
    launch::RADIUS,
    npz::{Reader, Writer},
    spin_evidence::delivery::median,
};
use std::path::Path;
pub type Detection = [f64; 4];
pub type Point = [f64; 4];
pub type Estimate = [f64; 4];
pub const CAP: [f64; 3] = [6., 1., 1.];
#[cfg(test)]
mod tests;

fn wide_path(rest: V, diameter: f64, frames: &[Vec<Detection>]) -> Vec<Point> {
    let mut paths: Vec<Vec<Point>> = vec![];
    for (i, row) in frames.iter().enumerate() {
        let mut additions = vec![];
        for &[x, y, d, _] in row {
            let dx = x - rest.x;
            let dy = rest.y - y;
            let r = dx.hypot(dy);
            if dy < 0. || r < 7. || d > diameter * 1.42 {
                continue;
            }
            let mut best: &[Point] = &[];
            for path in &paths {
                if path.len() <= best.len() {
                    continue;
                }
                let [j, u, v, diam] = path[path.len() - 1];
                let gap = i as f64 - j;
                if !(1.0..=3.).contains(&gap) || d > diam + 4. {
                    continue;
                }
                let a = u - rest.x;
                let b = rest.y - v;
                if a.hypot(b) + 1.2 > r
                    || (x - u).hypot(y - v) > gap * 170.
                    || y > v + 2.
                    || (a * dy - b * dx).abs() > r * 6.
                    || a * dx + b * dy <= 0.
                {
                    continue;
                }
                if path.len() > 1 {
                    let [k, s, t, _] = path[path.len() - 2];
                    let scale = gap / (j - k);
                    if (x - u - (u - s) * scale).hypot(y - v - (v - t) * scale)
                        > 8_f64.max(0.25 * scale * (u - s).hypot(v - t)) * gap
                    {
                        continue;
                    }
                }
                best = path;
            }
            if !best.is_empty() || r < 280. {
                let mut next = best.to_vec();
                next.push([i as f64, x, y, d]);
                additions.push(next);
            }
        }
        paths.extend(additions);
    }
    paths
        .into_iter()
        .rev()
        .max_by_key(Vec::len)
        .unwrap_or_default()
}
fn rear_path(rest: V, diameter: f64, frames: &[Vec<Detection>]) -> Vec<Point> {
    let mut track: Vec<Point> = vec![];
    for (i, row) in frames.iter().enumerate() {
        for &[x, y, d, _] in row {
            let rise = rest.y - y;
            if rise < 7. || (x - rest.x).abs() > rise * 0.98 + 4. || d > diameter * 1.15 {
                continue;
            }
            if let Some(&[j, u, v, diam]) = track.last() {
                let gap = i as f64 - j;
                if v - y < 1.2 || v - y > gap * 90. || (x - u).abs() > gap * 42. || d > diam + 4. {
                    continue;
                }
                if track.len() > 1 {
                    let [k, a, b, _] = track[track.len() - 2];
                    if (x - (u + gap * (u - a) / (j - k))).hypot(y - (v + gap * (v - b) / (j - k)))
                        > 9_f64.max(6. * gap * gap)
                    {
                        continue;
                    }
                }
            } else if rise > 170. {
                continue;
            }
            track.push([i as f64, x, y, d]);
            break;
        }
    }
    track
}
pub fn associate(cam: &Lens, frames: &[Vec<Detection>], wide: bool) -> (Option<V>, Vec<Point>) {
    let [u, v, d] = cam.project(V::Z * RADIUS);
    let initial: Vec<_> = frames
        .iter()
        .take(5)
        .filter_map(|f| {
            f.iter()
                .find(|p| (p[0] - u).abs() < 12. && (p[1] - v).abs() < 24. && p[2] > d * 0.62)
        })
        .collect();
    if initial.len() < 2 {
        return (None, vec![]);
    }
    let rest = V::from_array(std::array::from_fn(|j| {
        median(initial.iter().map(|p| p[j]).collect()).unwrap()
    }));
    let path = if wide {
        wide_path(rest, d, frames)
    } else {
        rear_path(rest, d, frames)
    };
    (Some(rest), path)
}
fn time(cam: &Lens, [i, _, v, _]: Point) -> f64 {
    i + cam.camera.readout * 240. * ((v + 0.5) / cam.camera.height as f64 - 0.5)
}
pub fn measure(
    cam: &Lens,
    frames: &[Vec<Detection>],
    wide: bool,
    lookback: f64,
) -> Result<(Vec<Point>, Option<Estimate>)> {
    if !lookback.is_finite() || lookback < 1. {
        return Err("allow at least one frame before the track".into());
    }
    let (rest, track) = associate(cam, frames, wide);
    if track.len() < 5 {
        return Ok((track, None));
    }
    let rest = rest.ok_or("missing resting center")?;
    let first = time(cam, track[0]);
    let solver = Bounded {
        low: [15., 0.1, -30., first - lookback, RADIUS],
        high: [205., 60., 30., first, 0.075],
        units: [1.; 5],
        ftol: 1e-8,
        delta: None,
    };
    let residual = |[speed, elevation, heading, impact, z]: [f64; 5]| {
        let velocity = direction(heading, elevation) * 0.44704 * speed;
        let mut residuals = Vec::with_capacity(track.len() * 3 + 2);
        for &p in &track {
            let t = (time(cam, p) - impact) / 240.;
            let travel = t / (1. + 0.0025 * 0.44704 * speed * t);
            let [x, y, d] = cam.project(velocity * travel + V::Z * (z - 4.903325 * t * t));
            residuals.extend([(x - p[1]) / 0.48, (y - p[2]) / 0.48, (d - p[3]) / 0.85]);
        }
        let [u, v, _] = cam.project(V::Z * z);
        residuals.extend([(u - rest.x) / 0.35, (v - rest.y) / 0.35]);
        Ok(residuals)
    };
    let (x, success) = solver.fit_status([95., 19., 0., first - 1., 0.034], 100, residual)?;
    let good = success
        && median(residual(x)?.into_iter().map(f64::abs).collect()).is_some_and(|v| v <= 2.5);
    Ok((track, good.then_some([x[0], x[1], x[2], x[3]])))
}
pub fn descriptors(track: &[Point], [s, a, b, _]: Estimate) -> Result<[f64; 11]> {
    let &[i, u, v, d] = track.first().ok_or("empty track")?;
    let &[j, x, y, e] = track.last().unwrap();
    let dt = (j - i) / 240.;
    Ok([
        s,
        a,
        b,
        dt,
        track.iter().map(|p| p[3]).sum::<f64>() / track.len() as f64,
        d - e,
        x - u,
        v - y,
        s * dt,
        s * s,
        s * a,
    ])
}
pub fn features(cam: &Lens, track: &[Point], [s, a, b, _]: Estimate) -> Result<[f64; 17]> {
    if track.len() < 5
        || track.windows(2).any(|p| p[0][0] >= p[1][0])
        || track
            .iter()
            .any(|p| p[3] <= 0. || p.iter().any(|v| !v.is_finite()))
    {
        return Err("need five ordered detections with positive diameter".into());
    }
    let eye = cam.camera.eye;
    let view = -eye.normalize();
    let cross = view.cross(direction(b, a)).length();
    let first = track[0];
    let last = track[track.len() - 1];
    let span = (last[1] - first[1]).hypot(last[2] - first[2]);
    let mean = track.iter().map(|r| r[3]).sum::<f64>() / track.len() as f64;
    let duration = (time(cam, last) - time(cam, first)) / 240.;
    let x = [
        s,
        a,
        b,
        view.x,
        view.y,
        view.z,
        eye.length(),
        cam.camera.focal,
        cam.camera.readout,
        track.len() as f64,
        duration,
        span,
        mean,
        first[3] - last[3],
        cross,
        1. / cross.max(0.12),
        s / cross.max(0.12),
    ];
    if !x.iter().all(|v| v.is_finite()) {
        return Err("invalid camera or track".into());
    }
    Ok(x)
}

pub fn standardize<const N: usize>(data: &[[f64; N]]) -> Result<([f64; N], [f64; N])> {
    if data.is_empty() || !data.iter().flatten().all(|v| v.is_finite()) {
        return Err("missing or invalid features".into());
    }
    let mean = std::array::from_fn(|j| data.iter().map(|r| r[j]).sum::<f64>() / data.len() as f64);
    let std = std::array::from_fn(|j| {
        (data.iter().map(|r| (r[j] - mean[j]).powi(2)).sum::<f64>() / data.len() as f64)
            .sqrt()
            .max(1e-6)
    });
    Ok((mean, std))
}
fn vector<const N: usize>(r: &mut Reader, k: &str) -> Result<[f64; N]> {
    r.floats(k)?
        .try_into()
        .map_err(|_| format!("invalid {k} size"))
}
pub struct Rear {
    center: [f64; 11],
    scale: [f64; 11],
    weights: [[f64; 11]; 3],
    intercept: [f64; 3],
}
impl Rear {
    pub fn fit(data: &[[f64; 11]], errors: &[[f64; 3]]) -> Result<Self> {
        if data.len() < 12 || data.len() != errors.len() {
            return Err("need at least twelve paired tracks".into());
        }
        let (center, scale) = standardize(data)?;
        let (intercept, _) = standardize(errors)?;
        let mut matrix = vec![vec![0.; 11]; 11];
        let mut rhs = [[0.; 3]; 11];
        for (x, y) in data.iter().zip(errors) {
            let z: [f64; 11] = std::array::from_fn(|i| (x[i] - center[i]) / scale[i]);
            for i in 0..11 {
                for j in 0..11 {
                    matrix[i][j] += z[i] * z[j];
                }
                for k in 0..3 {
                    rhs[i][k] += z[i] * (y[k] - intercept[k]);
                }
            }
        }
        for (i, r) in matrix.iter_mut().enumerate() {
            r[i] += 8.;
        }
        kernel::solve(matrix, &mut rhs)?;
        Ok(Self {
            center,
            scale,
            weights: std::array::from_fn(|k| rhs.map(|r| r[k])),
            intercept,
        })
    }
    pub fn load(path: &Path) -> Result<Self> {
        let mut r = Reader::open(path)?;
        Ok(Self {
            center: vector(&mut r, "center")?,
            scale: vector(&mut r, "scale")?,
            weights: r
                .rows::<11>("weights")?
                .try_into()
                .map_err(|_| "bad rear model shape")?,
            intercept: vector(&mut r, "intercept")?,
        })
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut writer = Writer::create(path)?;
        writer.floats("center", &self.center)?;
        writer.floats("scale", &self.scale)?;
        writer.rows("weights", &self.weights)?;
        writer.floats("intercept", &self.intercept)?;
        writer.finish()
    }
    pub fn correct(&self, track: &[Point], estimate: Option<Estimate>) -> Result<Option<Estimate>> {
        let Some(mut y) = estimate else {
            return Ok(None);
        };
        let x = descriptors(track, y)?;
        for (k, w) in self.weights.iter().enumerate() {
            y[k] += self.intercept[k]
                + (0..11)
                    .map(|i| w[i] * (x[i] - self.center[i]) / self.scale[i])
                    .sum::<f64>();
        }
        if !y.iter().all(|v| v.is_finite()) {
            return Err("invalid rear correction".into());
        }
        Ok(Some(y))
    }
}
pub struct Adjustment {
    pub center: [f64; 17],
    pub scale: [f64; 17],
    pub w1: [[f64; 16]; 17],
    pub b1: [f64; 16],
    pub w2: [[f64; 3]; 16],
    pub b2: [f64; 3],
}
impl Adjustment {
    pub fn load(path: &Path) -> Result<Self> {
        let mut r = Reader::open(path)?;
        Ok(Self {
            center: vector(&mut r, "center")?,
            scale: vector(&mut r, "scale")?,
            w1: r
                .rows::<16>("w1")?
                .try_into()
                .map_err(|_| "bad launch input size")?,
            b1: vector(&mut r, "b1")?,
            w2: r
                .rows::<3>("w2")?
                .try_into()
                .map_err(|_| "bad launch head size")?,
            b2: vector(&mut r, "b2")?,
        })
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut writer = Writer::create(path)?;
        writer.floats("center", &self.center)?;
        writer.floats("scale", &self.scale)?;
        writer.rows("w1", &self.w1)?;
        writer.floats("b1", &self.b1)?;
        writer.rows("w2", &self.w2)?;
        writer.floats("b2", &self.b2)?;
        writer.finish()
    }
    pub fn adjust(&self, x: [f64; 17], mut e: Estimate) -> Result<Estimate> {
        let orig = e;
        let hidden: [f64; 16] = std::array::from_fn(|k| {
            (self.b1[k]
                + (0..17)
                    .map(|i| (x[i] - self.center[i]) / self.scale[i] * self.w1[i][k])
                    .sum::<f64>())
            .tanh()
        });
        for k in 0..3 {
            let v = self.b2[k] + (0..16).map(|j| self.w2[j][k] * hidden[j]).sum::<f64>();
            e[k] += CAP[k] * v.tanh();
        }
        if !e.iter().all(|v| v.is_finite()) {
            return Err("nonfinite launch correction".into());
        }
        Ok(
            if e[0] <= 0. || e[1] <= 0. || e[1] >= 90. || e[2].abs() >= 90. {
                orig
            } else {
                e
            },
        )
    }
}

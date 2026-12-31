//! Independent rigid clumps with drag, gravity and contact on the static
//! post-cut surface. All distances and times here use SI units.
use super::{cut::Fragment, *};
#[derive(Clone, Copy)]
pub struct Parameters {
    pub gravity: f64,
    pub air_density: f64,
    pub drag: f64,
    pub restitution: f64,
    pub friction: f64,
    pub step: f64,
}
impl Default for Parameters {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            air_density: 1.225,
            drag: 0.9,
            restitution: 0.16,
            friction: 0.65,
            step: 0.0005,
        }
    }
}
fn height(f: &impl Fn(f64, f64) -> f64, x: f64, y: f64) -> Result<f64> {
    let z = f(x, y);
    if !z.is_finite() {
        return Err("ground height must be finite".into());
    }
    Ok(z)
}
impl Parameters {
    fn contact(self, ground: &impl Fn(f64, f64) -> f64, p: &mut Fragment) -> Result<bool> {
        let (x, y) = (p.xyz.x, p.xyz.y);
        let floor = height(ground, x, y)? + p.radius;
        if p.xyz.z > floor {
            return Ok(false);
        }
        p.xyz.z = floor;
        let d = p.radius.max(0.00025);
        let dx = height(ground, x + d, y)? - height(ground, x - d, y)?;
        let dy = height(ground, x, y + d)? - height(ground, x, y - d)?;
        let normal = V::new(-dx, -dy, 2. * d).normalize();
        let vn = p.velocity.dot(normal);
        let tangent = p.velocity - vn * normal;
        let vt = tangent.length();
        let mut rebound = if vn < 0. { -self.restitution * vn } else { vn };
        if vn < 0. && rebound <= self.gravity * self.step {
            rebound = 0.;
        }
        let slip = (vt - self.friction * (rebound - vn)).max(0.);
        p.velocity = rebound * normal + tangent * (slip / vt.max(1e-15));
        Ok(dx.hypot(dy) <= self.friction * 2. * d && slip == 0. && rebound == 0.)
    }
    pub fn simulate(
        self,
        times: &[f64],
        initial: &[Fragment],
        ground: impl Fn(f64, f64) -> f64,
    ) -> Result<Vec<Vec<V>>> {
        if times.iter().any(|t| !t.is_finite()) || times.windows(2).any(|w| w[0] >= w[1]) {
            return Err("expected finite increasing sample times".into());
        }
        if [
            self.gravity,
            self.air_density,
            self.drag,
            self.restitution,
            self.friction,
            self.step,
        ]
        .iter()
        .any(|x| !x.is_finite() || *x < 0.)
            || self.restitution > 1.
            || self.step == 0.
            || self.step > 0.001
        {
            return Err("invalid physical parameters or integration step".into());
        }
        let n = initial.len();
        let mut particles = initial.to_vec();
        let mut resistance = Vec::with_capacity(n);
        let mut clock = Vec::with_capacity(n);
        for p in &mut particles {
            if !p.xyz.is_finite()
                || !p.velocity.is_finite()
                || ![p.birth, p.mass, p.area, p.radius]
                    .iter()
                    .all(|x| x.is_finite())
                || p.mass <= 0.
                || p.area < 0.
                || p.radius < 0.
            {
                return Err("invalid fragment inputs".into());
            }
            p.xyz.z = p.xyz.z.max(height(&ground, p.xyz.x, p.xyz.y)? + p.radius);
            resistance.push(0.5 * self.air_density * self.drag * p.area / p.mass);
            clock.push(p.birth);
        }
        let mut out = Vec::with_capacity(times.len());
        let mut resting = vec![false; n];
        let mut dt = vec![0.; n];
        for &t in times {
            let mut longest: f64 = 0.;
            for i in 0..n {
                dt[i] = (t - clock[i]).max(0.);
                clock[i] = clock[i].max(t);
                if !resting[i] {
                    longest = longest.max(dt[i]);
                }
            }
            let count = (longest / self.step).ceil() as usize;
            for (i, p) in particles.iter_mut().enumerate() {
                if resting[i] || dt[i] == 0. {
                    continue;
                }
                let h = dt[i] / count as f64;
                for _ in 0..count {
                    p.velocity.z -= 0.5 * self.gravity * h;
                    let q = resistance[i] * p.velocity.length() * h;
                    let scale = if q > 0. { q.ln_1p() / q } else { 1. };
                    p.xyz += p.velocity * (h * scale);
                    p.velocity /= 1. + q;
                    p.velocity.z -= 0.5 * self.gravity * h;
                    if self.contact(&ground, p)? {
                        resting[i] = true;
                        break;
                    }
                }
            }
            out.push(
                particles
                    .iter()
                    .zip(initial)
                    .map(|(p, q)| if t < p.birth { q.xyz } else { p.xyz })
                    .collect(),
            );
        }
        Ok(out)
    }
}

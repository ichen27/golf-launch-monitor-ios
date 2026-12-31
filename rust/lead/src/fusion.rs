//! Fit contact and fusion independently to noisy synthetic measurements.
//! No dates, equipment identities, absolute clock origins, or result fields
//! are inputs. The geometric solve remains the anchor for the output.
use crate::solve::{self, Estimate};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Regression {
    mean: Vec<f64>,
    scale: Vec<f64>,
    coef: Vec<Vec<f64>>,
}

fn dot(x: &[f64], w: &[f64]) -> f64 {
    x.iter().zip(w).map(|(a, b)| a * b).sum()
}

fn linear(mut a: Vec<Vec<f64>>) -> Result<Vec<f64>, String> {
    let n = a.len();
    for j in 0..n {
        let p = a[j][j];
        if !p.is_finite() || p < 1e-10 {
            return Err("singular regression".into());
        }
        for value in &mut a[j][j..] {
            *value /= p;
        }
        let row = a[j].clone();
        for (i, v) in a.iter_mut().enumerate() {
            if i != j {
                let k = v[j];
                for (x, b) in v[j..].iter_mut().zip(&row[j..]) {
                    *x -= k * b;
                }
            }
        }
    }
    Ok(a.iter().map(|v| v[n]).collect())
}
impl Regression {
    fn normalize(&self, x: &[f64]) -> Vec<f64> {
        std::iter::once(1.)
            .chain(
                x.iter()
                    .zip(&self.mean)
                    .zip(&self.scale)
                    .map(|((&v, m), s)| ((v - m) / s).clamp(-3., 3.)),
            )
            .collect()
    }
    fn predict(&self, x: &[f64]) -> Vec<f64> {
        let v = self.normalize(x);
        self.coef.iter().map(|w| dot(&v, w)).collect()
    }
    // Fixed Huber scales are in the individual output's physical units.
    fn fit(rows: Vec<(Vec<f64>, Vec<f64>)>, huber: &[f64], lambda: f64) -> Result<Self, String> {
        if rows.len() < 12 {
            return Err("insufficient contact/launch examples".into());
        }
        let n = rows.len() as f64;
        let d = rows[0].0.len();
        let mean: Vec<_> = (0..d)
            .map(|j| rows.iter().map(|r| r.0[j]).sum::<f64>() / n)
            .collect();
        let scale = (0..d)
            .map(|j| {
                (rows.iter().map(|r| (r.0[j] - mean[j]).powi(2)).sum::<f64>() / n)
                    .sqrt()
                    .max(1e-5)
            })
            .collect();
        let mut fit = Self {
            mean,
            scale,
            coef: vec![],
        };
        let x: Vec<_> = rows.iter().map(|r| fit.normalize(&r.0)).collect();
        for (j, &threshold) in huber.iter().enumerate() {
            let mut w = vec![0.; d + 1];
            for step in 0..4 {
                let mut a = vec![vec![0.; d + 2]; d + 1];
                for (f, r) in x.iter().zip(&rows) {
                    let y = r.1[j];
                    let wt = if step == 0 {
                        1.
                    } else {
                        threshold / (dot(&w, f) - y).abs().max(threshold)
                    };
                    for (i, &v) in f.iter().enumerate() {
                        for (s, &b) in a[i].iter_mut().zip(f) {
                            *s += wt * v * b;
                        }
                        a[i][d + 1] += wt * v * y;
                    }
                }
                for (i, r) in a.iter_mut().enumerate().skip(1) {
                    r[i] += n * lambda;
                }
                w = linear(a)?;
            }
            fit.coef.push(w);
        }
        Ok(fit)
    }
}
#[derive(Clone, Debug)]
pub struct Input {
    pub geometry: Estimate,
    features: Vec<f64>,
}
impl Input {
    pub fn new(cam: &Value, a: [f64; 3], ball: &[[f64; 5]], club: &[[f64; 5]]) -> Self {
        let geometry = solve::solve(cam, a, ball, club);
        let [v, e, h] = geometry.launch.unwrap_or_default();
        let [s, attack, path] = geometry.delivery.unwrap_or_default();
        let t = geometry.impact_s.unwrap_or_default();
        let first = ball.first().copied().unwrap_or([t, a[0], a[1], a[2], 0.]);
        let last = ball.last().copied().unwrap_or(first);
        let mut features = vec![
            v,
            e,
            h,
            geometry.residual_px.unwrap_or_default(),
            (first[0] - t) * 1000.,
            (last[0] - first[0]) * 1000.,
            last[3] / a[2],
            ball.len() as f64,
            first[4],
            last[4],
            f64::from(geometry.delivery.is_some()),
            s,
            attack,
            path,
            v / s.max(35.),
            club.len() as f64,
        ];
        // Approach to the resting ball, expressed in ball diameters.
        for p in club
            .iter()
            .rev()
            .filter(|p| p[0] < t)
            .map(Some)
            .chain(std::iter::repeat(None))
            .take(2)
        {
            let z = p.copied().unwrap_or([t, a[0], a[1], 0., 0.]);
            features.extend([
                (z[0] - t) * 1000.,
                (z[1] - a[0]) / a[2],
                (z[2] - a[1]) / a[2],
                z[4],
            ]);
        }
        Self { geometry, features }
    }
}
pub struct Example {
    pub input: Input,
    pub delivery: [f64; 7],
    pub launch: [f64; 5],
    pub time: f64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Heads {
    contact: Regression,
    fusion: Regression,
    pub shrink: f64,
}
#[derive(Serialize, Deserialize, Debug, Default)]
pub struct Prediction {
    pub launch: Option<[f64; 3]>,
    pub club: Option<[f64; 7]>,
    pub spin: Option<[f64; 2]>,
    pub impact_s: Option<f64>,
}
impl Heads {
    pub fn train(data: &[Example], penalty: f64) -> Result<Self, String> {
        let rows = data
            .iter()
            .filter_map(|r| {
                let g = &r.input.geometry;
                let [s, a, p] = g.delivery?;
                let [v, attack, path, face, loft, toe, high] = r.delivery;
                Some((
                    r.input.features.clone(),
                    vec![
                        1000. * (r.time - g.impact_s?),
                        v - s,
                        attack - a,
                        path - p,
                        face,
                        loft,
                        toe,
                        high,
                    ],
                ))
            })
            .collect();
        let contact = Regression::fit(rows, &[0.4, 4., 2., 3., 3., 5., 8., 6.], penalty)?;
        // Parallel heads. Fusion uses the same club and ball measurements,
        // not in-sample contact predictions or the true club delivery.
        let rows = data
            .iter()
            .filter_map(|r| {
                let [v, e, h] = r.input.geometry.launch?;
                let [s, loft, az, rate, axis] = r.launch;
                Some((
                    r.input.features.clone(),
                    vec![s - v, loft - e, az - h, rate, axis],
                ))
            })
            .collect();
        let fusion = Regression::fit(rows, &[3., 1.5, 1.5, 800., 8.], penalty)?;
        Ok(Self {
            contact,
            fusion,
            shrink: 1.,
        })
    }
    pub fn predict(&self, r: &Input) -> Prediction {
        let g = &r.geometry;
        let mut out = Prediction::default();
        let (Some([s, e, h]), Some(t)) = (g.launch, g.impact_s) else {
            return out;
        };
        if !(5.0..=225.).contains(&s)
            || !(-12.0..=68.).contains(&e)
            || h.abs() > 42.
            || g.residual_px.is_none_or(|v| v > 6.0)
        {
            return out;
        }
        let y = self.fusion.predict(&r.features);
        let speed = s + self.shrink * y[0].clamp(-6., 6.);
        let elev = e + self.shrink * y[1].clamp(-3., 3.);
        let az = h + self.shrink * y[2].clamp(-3., 3.);
        if !(4.0..=230.).contains(&speed) {
            return out;
        }
        out.launch = Some([speed, elev, az]);
        out.impact_s = Some(t);
        if let Some([v, attack, path]) = g.delivery {
            let c = self.contact.predict(&r.features);
            let club = v + c[1].clamp(-12., 12.);
            out.impact_s = Some(t + c[0].clamp(-1.5, 1.5) / 1000.);
            if (8.0..=160.0).contains(&club) && (0.25..=1.65).contains(&(speed / club)) {
                out.club = Some([
                    club,
                    attack + c[2].clamp(-6., 6.),
                    path + c[3].clamp(-8., 8.),
                    c[4],
                    c[5],
                    c[6],
                    c[7],
                ]);
                // Statistical prior on separation, never a read of ball markings.
                out.spin = Some([y[3].clamp(0., 14000.), y[4].clamp(-90., 90.)]);
            }
        }
        out
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn robust_to_bad_targets() {
        let mut rows: Vec<_> = (0..100)
            .map(|j| (vec![j as f64], vec![3. + 2. * j as f64]))
            .collect();
        rows[8].1[0] = 10000.;
        let model = Regression::fit(rows, &[1.], 0.001).unwrap();
        assert!((model.predict(&[50.])[0] - 103.).abs() < 0.1);
        assert!(Regression::fit(vec![], &[1.], 1.).is_err());
    }
    #[test]
    fn clock_origin_is_irrelevant() {
        let empty = Input::new(&Value::Null, [1., 1., 10.], &[], &[]);
        assert!(empty.geometry.launch.is_none());
        let fit = Regression::fit(vec![(vec![0.], vec![0.]); 20], &[1.], 1.).unwrap();
        let models = Heads {
            contact: fit.clone(),
            fusion: fit,
            shrink: 1.,
        };
        assert!(models.predict(&empty).launch.is_none());
    }
}

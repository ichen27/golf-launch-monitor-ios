use super::{net::Network, Input, Pair, Result};
use crate::{
    impact::{
        contact::forest::{ForestSpec, Regression},
        kernel,
    },
    spin_evidence::{
        boost::{Boost, Params},
        burst::tilt,
    },
};
use std::array::from_fn;

pub(super) type Features = [f64; 15];

pub fn features(x: Input) -> Result<Features> {
    if x.iter().any(|v| !v.is_finite()) || x[0] <= 0. || x[3] <= 0. {
        return Err("expected eight finite inputs with positive speeds".into());
    }
    let [ball, elevation, yaw, club, attack, path, side, height] = x;
    let vertical = club * (elevation - attack).to_radians().sin();
    let lateral = club * attack.to_radians().cos() * (yaw - path).to_radians().sin();
    Ok([
        ball,
        elevation,
        yaw,
        club,
        attack,
        path,
        side,
        height,
        ball / club,
        vertical,
        lateral,
        lateral.abs(),
        side.abs(),
        height.abs(),
        vertical.hypot(lateral),
    ])
}

pub fn components([rpm, axis]: Pair) -> Pair {
    let (s, c) = axis.to_radians().sin_cos();
    [rpm * c, rpm * s]
}

pub fn polar([x, y]: Pair) -> Pair {
    [x.hypot(y), y.atan2(x).to_degrees()]
}

pub fn prior(x: Input) -> Result<Pair> {
    let f = features(x)?;
    let angle = tilt([x[0], x[1], x[2]], x[4], x[5]);
    Ok(components([125. * f[9].hypot(f[10]), angle]))
}

struct Scaler {
    mean: Features,
    scale: Features,
}
impl Scaler {
    fn fit(x: &[Features]) -> Self {
        let n = x.len() as f64;
        let mean = from_fn(|i| x.iter().map(|r| r[i]).sum::<f64>() / n);
        let scale = from_fn(|i| {
            let var = x.iter().map(|r| (r[i] - mean[i]).powi(2)).sum::<f64>() / n;
            if var <= n * f64::EPSILON * var + (n * f64::EPSILON * mean[i]).powi(2) {
                1.
            } else {
                var.sqrt()
            }
        });
        Self { mean, scale }
    }
    fn transform(&self, x: Features) -> Features {
        from_fn(|i| (x[i] - self.mean[i]) / self.scale[i])
    }
}

pub(super) struct Ridge<const N: usize, const M: usize> {
    intercept: [f64; M],
    pub weights: [[f64; M]; N],
}
impl<const N: usize, const M: usize> Ridge<N, M> {
    pub fn fit(x: &[[f64; N]], y: &[[f64; M]], alpha: f64) -> Result<Self> {
        let n = x.len() as f64;
        let xm: [f64; N] = from_fn(|i| x.iter().map(|r| r[i]).sum::<f64>() / n);
        let ym: [f64; M] = from_fn(|i| y.iter().map(|r| r[i]).sum::<f64>() / n);
        let mut gram = vec![vec![0.; N]; N];
        let mut weights = [[0.; M]; N];
        for (r, v) in x.iter().zip(y) {
            for (i, &xi) in r.iter().enumerate() {
                let delta = xi - xm[i];
                for (j, c) in gram[i].iter_mut().enumerate().take(i + 1) {
                    *c += delta * (r[j] - xm[j]);
                }
                for (k, c) in weights[i].iter_mut().enumerate() {
                    *c += delta * (v[k] - ym[k]);
                }
            }
        }
        for (i, row) in gram.iter_mut().enumerate() {
            row[i] += alpha;
        }
        kernel::solve(gram, &mut weights)?;
        let intercept =
            from_fn(|i| ym[i] - xm.iter().zip(&weights).map(|(x, w)| x * w[i]).sum::<f64>());
        Ok(Self { weights, intercept })
    }
    fn predict(&self, x: &[f64; N]) -> [f64; M] {
        from_fn(|i| {
            self.intercept[i]
                + x.iter()
                    .zip(&self.weights)
                    .map(|(x, w)| x * w[i])
                    .sum::<f64>()
        })
    }
}

enum Method {
    Linear(Box<Ridge<15, 2>>),
    Forest(Regression<2>),
    Boost(Box<[Boost<15>; 2]>),
    Neural(Box<Network>),
}

pub struct SpinModel {
    fit: Method,
    residual: bool,
    scaler: Option<Scaler>,
}
impl SpinModel {
    pub fn fit(family: &str, x: &[Input], y: &[Pair], seed: u32) -> Result<Self> {
        if x.is_empty()
            || x.len() != y.len()
            || y.iter()
                .any(|p| p[0] < 0. || p.iter().any(|v| !v.is_finite()))
        {
            return Err("expected paired nonnegative rates and signed axes".into());
        }
        let mut rows = x
            .iter()
            .copied()
            .map(features)
            .collect::<Result<Vec<_>>>()?;
        let residual = family == "residual";
        let mut target = Vec::with_capacity(x.len());
        for (&r, &v) in x.iter().zip(y) {
            let value = components(v);
            let baseline = if residual { prior(r)? } else { [0.; 2] };
            target.push(from_fn(|i| (value[i] - baseline[i]) / 3000.));
        }
        let scaler = matches!(family, "net" | "residual" | "linear").then(|| Scaler::fit(&rows));
        if let Some(scaler) = &scaler {
            for v in &mut rows {
                *v = scaler.transform(*v);
            }
        }
        let fit = match family {
            "linear" => Method::Linear(Box::new(Ridge::fit(&rows, &target, 20.)?)),
            "forest" => Method::Forest(
                ForestSpec {
                    size: 48,
                    seed,
                    leaf_size: 12,
                    depth: x.len(),
                    candidates: 15,
                }
                .fit(&rows, &target)?,
            ),
            "boost" => {
                let params = Params {
                    iterations: 95,
                    leaves: 23,
                    minimum: 20,
                    rate: 0.1,
                    depth: usize::MAX,
                    l2: 3.,
                    seed,
                    early_stopping: false,
                };
                let output = |i: usize| {
                    Boost::regress(
                        &rows,
                        &target.iter().map(|p| p[i]).collect::<Vec<_>>(),
                        params,
                    )
                };
                Method::Boost(Box::new([output(0)?, output(1)?]))
            }
            "net" | "residual" => Method::Neural(Box::new(Network::fit(&rows, &target, seed)?)),
            _ => return Err("unknown spin architecture".into()),
        };
        Ok(Self {
            fit,
            residual,
            scaler,
        })
    }

    pub fn predict(&self, x: &[Input]) -> Result<Vec<Pair>> {
        x.iter()
            .map(|&input| {
                let mut r = features(input)?;
                if let Some(s) = &self.scaler {
                    r = s.transform(r);
                }
                let output = match &self.fit {
                    Method::Linear(f) => f.predict(&r),
                    Method::Forest(f) => f.predict(&r)?,
                    Method::Boost(f) => [f[0].predict(&r), f[1].predict(&r)],
                    Method::Neural(f) => f.predict(&r),
                };
                let offset = if self.residual {
                    prior(input)?
                } else {
                    [0.; 2]
                };
                Ok(polar(from_fn(|i| output[i] * 3000. + offset[i])))
            })
            .collect()
    }
}

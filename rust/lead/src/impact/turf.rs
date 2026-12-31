//! Ground comparison for normalized TrackMan trajectories. Each model changes
//! contact parameters once at first landing. All use the scene solver's bounds,
//! planar rebounds, signed skid and analytic roll to rest.
use super::{
    air,
    contact::random::Rng,
    ground::{self, Contact},
};
use crate::flight::ground_parameters;
use serde::Deserialize;
use serde_json::{json, Value};

mod optimizer;

pub const HYBRID: &[&str] = &[
    "fairway",
    "global_l2",
    "global_robust",
    "conditional",
    "conditional_nonlinear",
    "conditional_joint",
    "conditioned_roll",
    "conditioned_decay",
    "conditioned_turf",
    ground::NAME,
    "conditioned_turf_cauchy",
];
pub const ARCH: &[(&str, bool)] = &[
    ("turf_mlp", false),
    ("turf_experts", true),
    ("turf_kernel", true),
    ("turf_skip", true),
];
const WIDTH: usize = 5;
const MAX_CENTERS: usize = 12;
type Coordinates = [f64; 13];
type Flight = [f64; 11];

fn read(x: &Flight) -> Option<Contact> {
    Contact::new([x[0], x[1], x[2], x[3], x[4]], x[8], x[9], x[10])
}
pub fn supported(x: &Flight) -> bool {
    read(x).is_some()
}

/// Supply a terminal speed for older isolated ten-column experiments only.
/// The shared runner always supplies its own fitted air speed instead.
pub fn with_terminal(inputs: &[[f64; 10]]) -> Result<Vec<Flight>, String> {
    inputs
        .iter()
        .map(|x| {
            let mut v = [0.; 11];
            v[..10].copy_from_slice(x);
            v[10] = air::fallback_speed([x[0], x[1], x[2], x[3], x[4]])?.unwrap_or(f64::NAN);
            Ok(v)
        })
        .collect()
}

// Taper the statistical axis feature below 100 rpm. The physical rim speed
// still uses the original tilt, including in the smoothed reference model.
fn conditioned(c: &Contact, x: &Flight, smooth: bool) -> [f64; 20] {
    let mut f = c.basis;
    if smooth && x[3] < 100. {
        let r = x[3] / 100.;
        let tilt = (x[4].abs() * r * r * (3. - 2. * r) - 15.) / 25.;
        f[12] = tilt.clamp(-4., 4.);
        f[16] = (tilt * f[1]).clamp(-4., 4.);
    }
    f
}

fn coordinates(c: &Contact, x: &Flight) -> Coordinates {
    let f = conditioned(c, x, true);
    let (v, w) = (f[0], f[1]);
    let side = x[4].to_radians().sin().abs() * x[3];
    let ratio = x[10] / (x[0] * super::MPH);
    let vz = x[0] * x[1].to_radians().sin();
    [
        v,
        w,
        f[2],
        f[9],
        f[10],
        f[11],
        f[12],
        (x[3] - 4000.) / 2500.,
        side / 2000.,
        (ratio - 0.6) * 4.,
        vz / 25. - 0.75,
        v * w,
        w * w,
    ]
    .map(|x| x.clamp(-4., 4.))
}

fn squared(a: &Coordinates, b: &Coordinates) -> f64 {
    a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum()
}

// Start at the marginal medians, then take the most distant training example.
// Retain the earliest row on ties so repeated observations are stable.
fn landmarks(z: &[Coordinates]) -> Vec<Coordinates> {
    let n = z.len();
    let median = std::array::from_fn(|j| {
        let mut column: Vec<_> = z.iter().map(|a| a[j]).collect();
        column.sort_unstable_by(f64::total_cmp);
        (column[(n - 1) / 2] + column[n / 2]) * 0.5
    });
    let mut points = vec![median];
    let mut distance = vec![f64::INFINITY; n];
    while points.len() < MAX_CENTERS {
        let last = points.last().unwrap();
        let mut far = 0;
        for (i, x) in z.iter().enumerate() {
            distance[i] = distance[i].min(squared(x, last));
            if distance[i] > distance[far] {
                far = i;
            }
        }
        if distance[far] == 0. {
            break;
        }
        points.push(z[far]);
    }
    points
}

struct Basis<'a> {
    name: &'a str,
    centers: Vec<Coordinates>,
    channels: &'static [usize],
    smooth: bool,
}

impl<'a> Basis<'a> {
    fn new(name: &'a str, centers: Vec<Coordinates>, smooth: bool) -> Result<Self, String> {
        if !HYBRID.contains(&name) && !ARCH.iter().any(|v| v.0 == name) {
            return Err("unknown ground model".into());
        }
        if (name == "turf_kernel") == centers.is_empty()
            || centers.len() > MAX_CENTERS
            || centers.iter().flatten().any(|x| !x.is_finite())
        {
            return Err("invalid ground landmarks".into());
        }
        let channels: &[usize] = match name {
            "conditional_joint" => &[0, 1],
            "conditioned_decay" => &[0, 2],
            "conditioned_roll" => &[0, 3],
            "conditional" | "conditional_nonlinear" => &[0],
            "fairway" | "global_l2" | "global_robust" => &[],
            _ => &[0, 1, 3],
        };
        Ok(Self {
            name,
            centers,
            channels,
            smooth,
        })
    }

    fn features(&self, c: &Contact, x: &Flight) -> Vec<f64> {
        if self.channels.is_empty() {
            return vec![];
        }
        if self.name.starts_with("conditioned_") {
            return conditioned(c, x, self.smooth).to_vec();
        }
        if self.name.starts_with("conditional") {
            let [u, down, rim] = c.landing;
            let (v, w, s) = ((u - 23.) / 8., (down - 13.) / 8., (rim + 7.) / 6.);
            let f = [v, w, s, v * v, w * w, v * w, s * w, v * s, s * s].map(|a| a.clamp(-4., 4.));
            return f[..if self.name == "conditional" { 3 } else { 9 }].to_vec();
        }
        let z = coordinates(c, x);
        let gate = |angle: f64| 1. / (1. + (4. * angle / 1.4_f64.powi(2)).exp());
        let mut f = z.to_vec();
        match self.name {
            "turf_kernel" => f.extend(self.centers.iter().map(|p| (-squared(&z, p) / 15.).exp())),
            "turf_skip" => f.extend(z.map(|a| a * gate(z[1]))),
            "turf_experts" => {
                let g = gate(z[1] + 0.3 * (z[0] + z[2]));
                f.push(1.);
                f = f.into_iter().flat_map(|v| [v * g, v * (1. - g)]).collect();
            }
            "turf_mlp" => f.push(1.),
            _ => unreachable!(),
        }
        f
    }

    fn dimension(&self) -> usize {
        let n = match self.name {
            "conditional" => 3,
            "conditional_joint" | "conditional_nonlinear" => 9,
            "turf_kernel" => 13 + self.centers.len(),
            "turf_skip" => 26,
            "turf_experts" => 28,
            "turf_mlp" => return 4 + (14 + 3) * WIDTH,
            _ => 20,
        };
        4 + n * self.channels.len()
    }

    fn start(&self, seed: u64) -> Vec<f64> {
        let mut w = vec![0.; self.dimension()];
        if self.name == "turf_mlp" {
            let mut rng = Rng::new(seed);
            for a in &mut w[4..4 + 14 * WIDTH] {
                *a = 0.55 * rng.normal();
            }
        }
        w
    }

    fn input(&self, c: &Contact, x: &Flight) -> Input {
        Input {
            landing: c.landing,
            features: self.features(c, x),
        }
    }

    // Only four perturbed rollouts are needed. Chain the sensitivities of
    // those physical channels through each basis and the hidden tanh layer.
    fn model(&self, x: &Input, w: &[f64], jacobian: Option<&mut [f64]>) -> Result<f64, String> {
        let f = &x.features;
        let mut hidden = [0.; WIDTH];
        let mut head = &w[4..];
        let h = if self.name == "turf_mlp" {
            let (layer, output) = head.split_at(f.len() * WIDTH);
            head = output;
            for (feature, row) in f.iter().zip(layer.as_chunks::<WIDTH>().0) {
                for (a, weight) in hidden.iter_mut().zip(row) {
                    *a += feature * weight;
                }
            }
            hidden = hidden.map(f64::tanh);
            hidden.as_slice()
        } else {
            f.as_slice()
        };
        let n = self.channels.len();
        let mut correction = [w[0], w[1], w[2], w[3]];
        for (&a, row) in h.iter().zip(head.chunks_exact(n.max(1))) {
            for (&channel, weight) in self.channels.iter().zip(row) {
                correction[channel] += a * weight;
            }
        }
        let response = |d: &[f64; 4]| ground::rollout(x.landing, ground_parameters(&[], d)?);
        let y = response(&correction)?;
        if !y.is_finite() {
            return Err("nonfinite ground prediction".into());
        }
        if let Some(j) = jacobian {
            for i in 0..4 {
                let mut shifted = correction;
                let delta = if n == 0 {
                    f64::EPSILON.sqrt() * w[i].abs().max(1.).copysign(w[i])
                } else {
                    1e-5
                };
                shifted[i] += delta;
                j[i] = (response(&shifted)? - y) / delta;
            }
            let mut k = 4;
            if self.name == "turf_mlp" {
                for &a in f {
                    for (&v, row) in h.iter().zip(head.chunks_exact(n)) {
                        let slope: f64 =
                            self.channels.iter().zip(row).map(|(&i, b)| j[i] * b).sum();
                        j[k] = a * slope * (1. - v * v);
                        k += 1;
                    }
                }
            }
            for &a in h {
                for &i in self.channels {
                    j[k] = a * j[i];
                    k += 1;
                }
            }
        }
        Ok(y)
    }
}

struct Input {
    landing: [f64; 3],
    features: Vec<f64>,
}

/// Fit within the supplied training partition. Date labels never enter the
/// learned representation, including the kernel's training landmarks.
pub fn fit(
    name: &str,
    seed: u64,
    inputs: &[Flight],
    targets: &[f64],
    dates: &[String],
) -> Result<Value, String> {
    if name == "fairway" {
        return Ok(json!({"name":name,"weights": [0.,0.,0.,0.]}));
    }
    if inputs.len() != targets.len() || inputs.len() != dates.len() {
        return Err("misaligned ground observations".into());
    }
    let valid: Vec<_> = inputs
        .iter()
        .zip(targets)
        .filter_map(|(x, y)| read(x).map(|c| (x, c, *y)))
        .collect();
    if valid.is_empty() || valid.iter().any(|(_, _, y)| !y.is_finite()) {
        return Err("expected finite rollout targets".into());
    }
    let centers = if name == "turf_kernel" {
        landmarks(
            &valid
                .iter()
                .map(|(x, c, _)| coordinates(c, x))
                .collect::<Vec<_>>(),
        )
    } else {
        vec![]
    };
    let basis = Basis::new(name, centers, false)?;
    let rows: Vec<_> = valid
        .iter()
        .map(|(x, c, y)| (basis.input(c, x), *y))
        .collect();
    let mut weights = basis.start(seed);
    let (evaluations, converged) = optimizer::fit(&basis, &rows, &mut weights)?;
    let mut state =
        json!({"name":name,"weights":weights,"evaluations":evaluations,"converged":converged});
    if name.starts_with("turf_") {
        state["centers"] = json!(basis.centers);
    }
    Ok(state)
}

/// Return one signed distance increment in yards, or a no-read, per row.
pub fn predict(
    state: &Value,
    inputs: &[Flight],
    smooth_control: bool,
) -> Result<Vec<Option<f64>>, String> {
    let name = state["name"].as_str().ok_or("missing ground name")?;
    let centers = if name.starts_with("turf_") {
        Vec::<Coordinates>::deserialize(&state["centers"]).map_err(|e| e.to_string())?
    } else {
        vec![]
    };
    let basis = Basis::new(name, centers, smooth_control)?;
    let w = Vec::<f64>::deserialize(&state["weights"]).map_err(|e| e.to_string())?;
    if w.len() != basis.dimension() || w.iter().any(|x| !x.is_finite()) {
        return Err("invalid ground parameters".into());
    }
    inputs
        .iter()
        .map(|x| {
            read(x)
                .map(|c| basis.model(&basis.input(&c, x), &w, None))
                .transpose()
        })
        .collect()
}

#[cfg(test)]
mod tests;

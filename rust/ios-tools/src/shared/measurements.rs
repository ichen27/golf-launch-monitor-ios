//! Reproduce the development cohorts used to check app exports. Node supplies
//! the original paired course contact events. Rust supplies all camera noise,
//! provenance, confidence, and support decisions.
use super::*;
use crate::random::Rng;
const SCALE: [[f64; 10]; 4] = [
    [3.5, 1.2, 0.8, 5.8, 2.7, 2.2, 3., 3.8, 8., 6.],
    [1.6, 0.9, 0.6, 4.5, 2.1, 1.6, 0., 0., 6.5, 5.5],
    [2.5, 0.7, 1.1, 3.8, 2., 0., 3., 0., 6., 0.],
    [2., 0.7, 0.9, 3.4, 1.8, 0., 2.2, 3.2, 4.8, 4.],
];
const FLOOR: [[f64; 10]; 4] = [
    [0.55, 0.55, 0.55, 0.35, 0.65, 0.80, 0.85, 0.80, 0.80, 0.85],
    [0.65, 0.65, 0.65, 0.60, 0.60, 0.60, 1., 1., 0.80, 0.85],
    [0.65, 0.65, 0.65, 0.60, 0.55, 1., 0.75, 1., 0.75, 1.],
    [0.55, 0.55, 0.55, 0.35, 0.55, 1., 0.35, 0.20, 0.45, 0.45],
];
const SOURCE: [[&str; 10]; 4] = [
    ["estimated"; 10],
    [
        "tracked",
        "tracked",
        "tracked",
        "estimated",
        "estimated",
        "estimated",
        "missing",
        "missing",
        "tracked",
        "tracked",
    ],
    [
        "tracked",
        "tracked",
        "tracked",
        "tracked",
        "tracked",
        "missing",
        "projected",
        "missing",
        "projected",
        "missing",
    ],
    [
        "tracked",
        "tracked",
        "tracked",
        "estimated",
        "estimated",
        "missing",
        "estimated",
        "estimated",
        "estimated",
        "estimated",
    ],
];
const PRIOR: [[f64; 10]; 4] = [
    [0.88, 0.82, 0.88, 0.84, 0.68, 0.52, 0.50, 0.58, 0.44, 0.42],
    [0.90, 0.87, 0.82, 0.76, 0.71, 0.65, 0., 0., 0.50, 0.43],
    [0.88, 0.85, 0.82, 0.69, 0.78, 0., 0.74, 0., 0.50, 0.],
    [0.93, 0.91, 0.89, 0.78, 0.79, 0., 0.91, 0.94, 0.81, 0.79],
];
const HALF: [f64; 10] = [3., 1.5, 1.5, 4., 3., 3., 2., 2., 5., 5.];

impl Case {
    pub fn confidence(&self) -> [f64; 10] {
        std::array::from_fn(|i| {
            let mut w = PRIOR[self.view][i];
            if w <= 0. || !self.accepted(i) {
                return f64::NAN;
            }
            if self.sigma[i].is_finite() && self.sigma[i] > 0. {
                w = 1. / (1. + (self.sigma[i] / HALF[i]).powi(2));
            }
            if let Some(q) = self
                .quality
                .map(|v| v[i])
                .filter(|x| (0.0..=1.).contains(x))
            {
                w *= q;
            }
            if self.source[i] == "projected" {
                w *= 0.65;
            }
            w
        })
    }
}

struct Streams {
    whiff: Rng,
    dim: Rng,
    uniform: Rng,
    normal: Rng,
    quality: Rng,
}
impl Streams {
    fn new(seed: u32) -> Self {
        let draw = |i| Rng::from_words([seed, i, 0, 0]);
        Self {
            whiff: draw(0),
            dim: draw(1),
            uniform: draw(2),
            normal: draw(3),
            quality: draw(5),
        }
    }

    fn observe(
        &mut self,
        view: usize,
        club: usize,
        event: &[f64; 19],
        difficulty: f64,
        whiff: bool,
        with_quality: bool,
    ) -> Case {
        let u: [f64; 10] = std::array::from_fn(|_| self.uniform.uniform());
        let difficulty = difficulty + if u[0] < 0.15 { 0.75 } else { 0. };
        let mut scale = SCALE[view].map(|v| v * (0.8 + 0.4 * u[1] + difficulty));
        let quality = with_quality.then(|| {
            let sampled: [[f64; 10]; 3] =
                std::array::from_fn(|_| std::array::from_fn(|_| self.quality.uniform()));
            std::array::from_fn(|i| {
                let strength = (0.58 + 0.56 * sampled[0][i] - 0.42 * difficulty).clamp(0., 1.);
                scale[i] *= 1. - strength.powi(2) * (1. - FLOOR[view][i]);
                if sampled[2][i] < 0.12 {
                    f64::NAN
                } else {
                    (strength + 0.24 * (sampled[1][i] - 0.5)).clamp(0., 1.)
                }
            })
        });
        let z: [f64; 14] = std::array::from_fn(|_| self.normal.normal());
        let mut values: [f64; 10] = std::array::from_fn(|i| {
            let common = [10, 11, 12, 10, 12, 11, 12, 11, 13, 13][i];
            let w: f64 = [0.72, 0.63, 0.8, 0.58, 0.64, 0.55, 0.58, 0.65, 0.52, -0.48][i];
            let noise = z[i] * (1. - w * w).sqrt() + w * z[common];
            event[[9, 10, 11, 2, 6, 4, 5, 3, 7, 8][i]] + scale[i] * noise
        });
        let launch = !whiff && u[2] > 0.035 + 0.16 * difficulty;
        let mut motion = (launch || view == 2) && u[3] > 0.12 + 0.27 * difficulty;
        let mut sigma = [f64::NAN; 10];
        if view == 1 {
            let err = [0, 1, 2].map(|j| scale[j + 3] * (0.6 + 0.4 * u[j + 7]));
            motion &= (18.0..=117.).contains(&values[3])
                && values[4].abs() <= 19.
                && (-10.0..=7.).contains(&values[5])
                && err[0] <= 8f64.min(values[3] / 4.)
                && err[1] <= 5.
                && err[2] <= 3.;
            if motion {
                sigma[3..6].copy_from_slice(&err);
            }
        }
        let edge = u[4] > 0.12 + 0.22 * difficulty;
        let mut source = SOURCE[view];
        let mut quality = quality;
        for i in 0..10 {
            let available = scale[i] > 0.
                && match i {
                    0..=2 => launch,
                    3..=5 => motion,
                    6 | 7 => motion && edge,
                    8 => motion && edge && u[5] > 0.22 + 0.18 * difficulty,
                    _ => motion && edge && u[6] > 0.32 + 0.20 * difficulty,
                };
            if !available {
                source[i] = "missing";
                values[i] = f64::NAN;
                if let Some(q) = quality.as_mut() {
                    q[i] = f64::NAN;
                }
            }
        }
        for (target, angle, track) in [(6, 2, 4), (7, 1, 5)] {
            if launch && motion && source[target] == "missing" && source[track] != "missing" {
                values[target] = (values[angle] - 0.15 * values[track]) / 0.85;
                source[target] = "inferred";
            }
        }
        let mut row = Case {
            club,
            view,
            values,
            sigma,
            source,
            quality,
            weights: [f64::NAN; 10],
        };
        if with_quality {
            row.weights = row.confidence();
        }
        row
    }
}

/// Numeric picker-39 observations. No launch fields or inferred readings
/// may cross from the simulated event into the club-only design matrix.
#[derive(Debug, Clone, Copy)]
pub struct ClubReading {
    pub values: [f64; 7],
    pub sigma: [f64; 7],
    pub quality: [f64; 7],
}

pub fn observe_clubs(seed: u32, deliveries: &[[f64; 7]]) -> Vec<[ClubReading; 3]> {
    let mut rng = Streams::new(seed);
    deliveries
        .iter()
        .map(|delivery| {
            let mut event = [0.; 19];
            for (index, &value) in [2, 6, 4, 5, 3, 7, 8].into_iter().zip(delivery) {
                event[index] = value;
            }
            let difficulty = if rng.dim.uniform() < 0.18 { 0.65 } else { 0. };
            std::array::from_fn(|view| {
                let row = rng.observe(view, 0, &event, difficulty, false, true);
                let project = |v: [f64; 10]| {
                    std::array::from_fn(|j| {
                        if row.accepted(j + 3) {
                            v[j + 3]
                        } else {
                            f64::NAN
                        }
                    })
                };
                ClubReading {
                    values: project(row.values),
                    sigma: project(row.sigma),
                    quality: project(row.quality.unwrap()),
                }
            })
        })
        .collect()
}

pub(super) fn cases(version: u8, count: usize) -> Result<Vec<Case>> {
    if !(1..=100_000).contains(&count) || !matches!(version, 1 | 2) {
        return Err("expected v1 or v2 and 1 through 100000 events".into());
    }
    let seed = if version == 2 {
        137_000_000u32
    } else {
        131_000_000u32
    };
    let mut rows = Vec::with_capacity(count * 4 + 15);
    simulate(
        seed,
        count,
        version == 2,
        |_| Ok(()),
        |_, _, row, _| rows.push(row),
    )?;
    Ok(rows)
}
pub(super) fn simulate(
    seed: u32,
    count: usize,
    with_quality: bool,
    mut contact: impl FnMut(&mut [f64; 19]) -> Result<()>,
    mut collect: impl FnMut(usize, bool, Case, &[f64; 19]),
) -> Result<()> {
    let output = Command::new("node")
        .current_dir(root().join("course"))
        .args(["--input-type=module", "-e", include_str!("events.mjs")])
        .arg(seed.to_string())
        .arg(count.to_string())
        .args(CLUBS)
        .output()?;
    if !output.status.success() || output.stdout.len() != count * 19 * 8 {
        return Err(format!(
            "course event generation failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let mut rng = Streams::new(seed);
    for (i, bytes) in output.stdout.as_chunks::<{ 19 * 8 }>().0.iter().enumerate() {
        let mut event: [f64; 19] = std::array::from_fn(|k| {
            f64::from_ne_bytes(bytes[k * 8..k * 8 + 8].try_into().unwrap())
        });
        if event[0] != (seed as usize + i) as f64
            || event.iter().any(|x| !x.is_finite())
            || !(0.0..13.).contains(&event[1])
            || event[1].fract() != 0.
        {
            return Err("bad paired contact data".into());
        }
        contact(&mut event)?;
        let whiff = rng.whiff.uniform() < 0.06;
        let difficulty = if rng.dim.uniform() < 0.18 { 0.65 } else { 0. };
        let club = event[1] as usize;
        for view in 0..if club < 2 { 4 } else { 3 } {
            let row = rng.observe(view, club, &event, difficulty, whiff, with_quality);
            collect(i, whiff, row, &event);
        }
    }
    Ok(())
}

pub(super) fn probes() -> Vec<Case> {
    let mut rows = vec![];
    let blank = [f64::NAN; 10];
    let mixed = [0., 1., f64::NAN, 0.3, -0.2, 1.2, 0.75, 1., 0., 0.4];
    let errors = [3., 0., -1., 8., 1., 2., 5., f64::NAN, 4., 1.];
    let mut tags = ["estimated"; 10];
    tags[..3].fill("tracked");
    let mut sources = SOURCE[2];
    sources[7] = "inferred";
    let base = Case {
        view: 0,
        club: 1,
        values: [145., 14., 3.8, 102., 3., 2., 2., 14., 8., 7.],
        sigma: blank,
        source: tags,
        quality: None,
        weights: mixed,
    };
    for weights in [blank, mixed, [1.; 10], [0.; 10]] {
        rows.push(Case { weights, ..base });
    }
    let mut inferred = tags;
    inferred[3..].fill("inferred");
    for (view, source) in [(2, sources), (3, inferred), (1, ["missing"; 10])] {
        rows.push(Case {
            view,
            source,
            ..base
        });
    }
    for view in 0..4 {
        for (source, sigma, q) in [(tags, blank, blank), (sources, errors, mixed)] {
            let mut row = Case {
                source,
                sigma,
                view,
                quality: Some(q),
                ..base
            };
            row.weights = row.confidence();
            rows.push(row);
        }
    }
    rows
}

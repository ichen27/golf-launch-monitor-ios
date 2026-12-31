//! Read-only reproduction of picker-39's dated numerical baseline.
//! Never takes frames, ball tracks, family IDs or labels as predictors.
use crate::impact::{contact::random::Rng, kernel};
use dimple_ios_tools::shared::study::{observe_clubs, ClubReading};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};

mod archive;
mod report;
#[cfg(test)]
mod tests;
pub use archive::verify;

use dimple_ios_tools::Result;
type Event = [f64; 13];
type Target = [f64; 3];
const COLUMNS: [&str; 13] = [
    "seed",
    "club",
    "tee_mm",
    "club_mph",
    "path_deg",
    "attack_deg",
    "face_deg",
    "loft_deg",
    "side_mm",
    "height_mm",
    "ball_mph",
    "spin_rpm",
    "carry_yd",
];
const VIEWS: [&str; 3] = ["behind", "trail", "lead"];
const SPLITS: [(&str, u32, usize); 3] = [
    ("train", 820_000_000, 4),
    ("dev", 821_000_000, 1),
    ("test", 822_000_000, 1),
];
const BANDS: [(usize, usize); 6] = [(0, 0), (1, 15), (16, 35), (36, 60), (61, 80), (81, 102)];
const CLUBS: usize = 39;
const HEIGHTS: usize = 103;
const WIDTH: usize = CLUBS * 2 + 3 + 2 + 7 * 5 + 3 + 3 + 3;
const RIDGE: f64 = 12.;

fn schedule(events: &[Event], start: u32, repeats: usize) -> Result<()> {
    if events.len() != CLUBS * HEIGHTS * repeats
        || events.iter().enumerate().any(|(i, row)| {
            row.iter().any(|v| !v.is_finite())
                || row[..3]
                    != [
                        (start as usize + i) as f64,
                        (i / HEIGHTS % CLUBS) as f64,
                        (i % HEIGHTS) as f64,
                    ]
        })
    {
        return Err("bad shot schedule".into());
    }
    Ok(())
}
#[derive(Copy, Clone)]
struct Input {
    club: usize,
    gap: usize,
    view: usize,
    reading: ClubReading,
}

fn observe(start: u32, events: &[Event]) -> Vec<Input> {
    let deliveries: Vec<_> = events
        .iter()
        .map(|e| e[3..10].try_into().unwrap())
        .collect();
    observe_clubs(start, &deliveries)
        .into_iter()
        .zip(events)
        .flat_map(|(readings, event)| {
            readings
                .into_iter()
                .enumerate()
                .map(move |(view, reading)| Input {
                    club: event[1] as usize,
                    gap: event[2] as usize,
                    view,
                    reading,
                })
        })
        .collect()
}

fn design(input: &Input, center: &[f64; 7]) -> [f64; WIDTH] {
    let r = &input.reading;
    let scale = [12., 4., 3., 4., 5., 10., 6.];
    let centered: [f64; 7] = std::array::from_fn(|i| {
        if r.values[i].is_finite() {
            (r.values[i] - center[i]) / scale[i]
        } else {
            0.
        }
    });
    let [speed, _, attack, _, loft, side, height] = centered;
    let trust = r.quality.map(|q| if q.is_finite() { q - 0.5 } else { 0. });
    let gap = input.gap as f64 / 102.;
    let mut x = [0.; WIDTH];
    x[input.club] = 1.;
    x[CLUBS + input.club] = speed;
    x[2 * CLUBS + input.view] = 1.;
    let mut out = x[2 * CLUBS + 3..].iter_mut();
    for feature in [gap, (gap * 4.).min(1.)]
        .into_iter()
        .chain(centered)
        .chain(centered.map(|c| c * c))
        .chain(r.values.map(|v| v.is_finite() as u8 as f64))
        .chain(trust)
        .chain(centered.into_iter().zip(trust).map(|(x, t)| x * t))
        .chain(
            r.sigma[..3]
                .iter()
                .map(|v| if v.is_finite() { v / 5. } else { 0. }),
        )
        .chain([speed * loft, attack * loft, side * height])
    {
        *out.next().unwrap() = feature;
    }
    x[WIDTH - 3 + input.view] = speed;
    x
}

struct Model {
    prior: [Target; CLUBS],
    centers: [[f64; 7]; CLUBS],
    weights: Vec<Target>,
}
fn train(rows: &[Input], targets: &[Target]) -> Result<Model> {
    if rows.len() != targets.len() || targets.iter().flatten().any(|v| !v.is_finite()) {
        return Err("unaligned training targets".into());
    }
    let mut groups: Vec<Vec<usize>> = vec![vec![]; CLUBS];
    for (i, r) in rows.iter().enumerate() {
        groups[r.club].push(i)
    }
    let mut centers = [[0.; 7]; CLUBS];
    let mut prior = [[0.; 3]; CLUBS];
    for (club, ids) in groups.iter().enumerate() {
        if ids.is_empty() {
            return Err("missing training club".into());
        }
        for (j, center) in centers[club].iter_mut().enumerate() {
            let mut n = 0usize;
            for &i in ids {
                let value = rows[i].reading.values[j];
                if value.is_finite() {
                    *center += value;
                    n += 1;
                }
            }
            if n == 0 && j == 0 {
                return Err("a club has no readable training shots".into());
            }
            *center /= n.max(1) as f64;
        }
        for (j, median) in prior[club].iter_mut().enumerate() {
            let mut values: Vec<_> = ids.iter().map(|&i| targets[i][j]).collect();
            values.sort_unstable_by(f64::total_cmp);
            *median = (values[(ids.len() - 1) / 2] + values[ids.len() / 2]) / 2.;
        }
    }
    let mut gram = vec![vec![0.; WIDTH]; WIDTH];
    let mut weights = vec![[0.; 3]; WIDTH];
    for (i, row) in gram.iter_mut().enumerate() {
        row[i] = RIDGE;
    }
    for (r, y) in rows.iter().zip(targets) {
        if !r.reading.values[0].is_finite() {
            continue;
        }
        let x = design(r, &centers[r.club]);
        // Only two of the 78 club-specific columns can be nonzero.
        let nonzero: Vec<_> = x
            .into_iter()
            .enumerate()
            .filter(|(_, v)| *v != 0.)
            .collect();
        for (offset, &(j, v)) in nonzero.iter().enumerate() {
            for &(k, w) in &nonzero[..=offset] {
                gram[j][k] += v * w
            }
            for (i, u) in weights[j].iter_mut().enumerate() {
                *u += v * (y[i] - prior[r.club][i]);
            }
        }
    }
    kernel::solve(gram, &mut weights)?;
    Ok(Model {
        prior,
        centers,
        weights,
    })
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Prediction {
    baseline: Target,
    estimate: Option<Target>,
}
impl Model {
    fn predict(&self, row: &Input) -> Result<Prediction> {
        let baseline = self.prior[row.club];
        let mut estimate = baseline;
        for (x, w) in design(row, &self.centers[row.club])
            .iter()
            .zip(&self.weights)
        {
            for (v, w) in estimate.iter_mut().zip(w) {
                *v += x * w;
            }
        }
        if !estimate.iter().all(|v| v.is_finite()) {
            return Err("invalid prediction".into());
        }
        Ok(Prediction {
            baseline,
            estimate: row.reading.values[0]
                .is_finite()
                .then(|| estimate.map(|v| v.max(0.))),
        })
    }
}

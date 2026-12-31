//! Offline numerical study. The three contact laws receive the same
//! deliveries and evidence draws. Model fitting is supplied by the separate
//! native tensor crate, which has no role in ordinary iOS model validation.
use super::*;
use crate::random::Rng;
use std::collections::BTreeMap;
mod metrics;
#[cfg(test)]
mod tests;
pub mod video;
pub use measurements::{observe_clubs, ClubReading};
pub use metrics::score;

const SPLITS: [&str; 9] = [
    "train", "dev", "test", "train2", "dev2", "test2", "train3", "dev3", "test3",
];
pub fn seed(split: &str) -> Result<u32> {
    let i = SPLITS
        .iter()
        .position(|&s| s == split)
        .ok_or("unknown panel split")?;
    Ok((130 + i as u32) * 1_000_000)
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Law {
    Primary,
    Control,
    Offset,
}

/// A private recording ID or reference spin can never fill a model feature.
pub struct Example {
    pub event: u32,
    pub position: &'static str,
    pub club: &'static str,
    pub truth: Option<[f64; 12]>,
    evidence: Case,
}
impl Example {
    pub fn values(&self) -> [f64; 10] {
        self.evidence.values
    }
    pub fn confidence(&self) -> [f64; 10] {
        self.evidence.confidence()
    }
}
pub fn generate(
    split: &str,
    count: usize,
    laws: &[Law],
    mut offset: impl FnMut(&str, [f64; 7], f64, f64) -> Result<[f64; 5]>,
) -> Result<Vec<Example>> {
    let start = seed(split)?;
    if !(1..=100_000).contains(&count) || laws.is_empty() {
        return Err("expected 1 through 100000 events and a contact law".into());
    }
    let mut select = Rng::new(982);
    let mut physics = Rng::from_words([start, 4, 0, 0]);
    let mut rows = Vec::with_capacity(4 * count);
    let modify = |r: &mut [f64; 19]| -> Result<()> {
        // Draw once per event, even when a different law will be selected.
        let cor = 0.72 + (0.82 - 0.72) * physics.uniform();
        let friction = 0.14 + 0.14 * physics.uniform();
        let law = laws[(select.uniform() * laws.len() as f64) as usize];
        match law {
            Law::Primary => {}
            Law::Control => r.copy_within(14..19, 9),
            Law::Offset => {
                let d = [2, 6, 4, 5, 3, 7, 8].map(|j| r[j]);
                let launch = offset(CLUBS[r[1] as usize], d, cor, friction)?;
                if launch.iter().any(|v| !v.is_finite()) {
                    return Err("nonfinite offset response".into());
                }
                r[9..14].copy_from_slice(&launch);
            }
        }
        Ok(())
    };
    measurements::simulate(
        start,
        count,
        split.ends_with('3'),
        modify,
        |i, whiff, mut evidence, r| {
            evidence.weights = evidence.confidence();
            let truth = (!whiff).then(|| [9, 10, 11, 2, 6, 4, 5, 3, 7, 8, 12, 13].map(|j| r[j]));
            rows.push(Example {
                event: start + i as u32,
                position: VIEWS[evidence.view],
                club: CLUBS[evidence.club],
                truth,
                evidence,
            });
        },
    )?;
    Ok(rows)
}

/// Preserve row alignment, including unsupported profiles and missed contact.
pub fn contact(clubs: &[&str], deliveries: &[[f64; 7]]) -> Result<Vec<[f64; 5]>> {
    if clubs.len() != deliveries.len() {
        return Err("one club per delivery required".into());
    }
    if clubs.is_empty() {
        return Ok(vec![]);
    }
    let mut names = Vec::new();
    let mut mapping = BTreeMap::new();
    let rows = clubs
        .iter()
        .zip(deliveries)
        .map(|(&name, &d)| {
            let idx = *mapping.entry(name).or_insert_with(|| {
                names.push(name);
                names.len() - 1
            });
            (idx, d)
        })
        .collect::<Vec<_>>();
    swift::Tools::compile(&["SharedContact"])?.forward_named(&names, &rows)
}
#[derive(Default)]
pub struct Samples {
    pub x: Vec<Vec<f64>>,
    pub y: Vec<Vec<f64>>,
}
impl Samples {
    fn add(&mut self, x: Vec<f64>, y: Vec<f64>) {
        self.x.push(x);
        self.y.push(y);
    }
}
pub fn recipe(name: &str) -> Result<(&'static str, &'static [Law])> {
    use Law::*;
    match name {
        "primary" => Ok(("train", &[Primary])),
        "paired" => Ok(("train", &[Control, Primary])),
        "varied" => Ok(("train2", &[Control, Offset, Primary])),
        "unweighted" | "confidence" => Ok(("train3", &[Control, Offset, Primary])),
        _ => Err("unsupported historical recipe".into()),
    }
}
type Physical = (Vec<f64>, [f64; 7], [f64; 5]);
fn forward(
    rows: &[Example],
    net: &Net,
    select: impl Fn(&Example) -> bool,
) -> Result<Vec<Option<Physical>>> {
    let mut pending = vec![];
    for (i, row) in rows.iter().enumerate().filter(|(_, r)| select(r)) {
        if let Some((x, d)) = row.evidence.delivery(net) {
            pending.push((i, x, d));
        }
    }
    let clubs = pending
        .iter()
        .map(|(i, _, _)| rows[*i].club)
        .collect::<Vec<_>>();
    let deliveries = pending.iter().map(|(_, _, d)| *d).collect::<Vec<_>>();
    let mut out = vec![None; rows.len()];
    for ((i, x, d), ball) in pending.into_iter().zip(contact(&clubs, &deliveries)?) {
        out[i] = Some((x, d, ball));
    }
    Ok(out)
}
/// Fit on entire 44-event blocks. Both delivery and correction fits see
/// all supported positions of a given strike on one side of the split.
pub fn reproduce(
    name: &str,
    count: usize,
    epochs: usize,
    offset: impl FnMut(&str, [f64; 7], f64, f64) -> Result<[f64; 5]>,
    fit: impl FnMut(&Samples, usize, i64) -> Result<Value>,
) -> Result<(Value, Value)> {
    if !(928..=100_000).contains(&count) || epochs == 0 {
        return Err("expected 928 through 100000 independent events and positive epochs".into());
    }
    let (split, laws) = recipe(name)?;
    let rows = generate(split, count, laws, offset)?;
    let version = if name == "confidence" { 2 } else { 1 };
    let start = seed(split)?;
    let delivery_fold = |r: &Example| ((r.event - start) / 44) % 3 != 2;
    let (model, accepted) = train_examples(&rows, version, epochs, delivery_fold, fit)?;
    let generator = match split {
        "train3" => "shared-measurements-confidence-v2",
        "train2" => "shared-measurements-offset-v1",
        _ => "shared-measurements-v1",
    };
    let report = json!({"recipe":name,"generator":generator,"events":count,"epochs":epochs,"firstEvent":start,"modelID":model["modelID"],"deliveryRows":accepted.delivery.len(),"correctionRows":accepted.correction.len(),"motionFields":FIELDS[3..].to_vec()});
    Ok((model, report))
}
#[derive(Default)]
pub struct Accepted {
    pub delivery: Vec<usize>,
    pub correction: Vec<usize>,
    pub rejected: usize,
    pub invalid: usize,
}
fn train_examples(
    rows: &[Example],
    version: u8,
    epochs: usize,
    delivery_fold: impl Fn(&Example) -> bool,
    mut fit: impl FnMut(&Samples, usize, i64) -> Result<Value>,
) -> Result<(Value, Accepted)> {
    let mut accepted = Accepted::default();
    let mut a = Samples::default();
    for (i, r) in rows.iter().enumerate() {
        let Some(x) = r.evidence.features(version) else {
            accepted.invalid += 1;
            continue;
        };
        if !delivery_fold(r) {
            continue;
        }
        if let Some(truth) = r.truth {
            let base = r.evidence.initial(&x);
            let y = (0..7)
                .map(|j| (truth[3 + j] - base[j]) / DELTA[j])
                .collect();
            a.add(x, y);
            accepted.delivery.push(i);
        }
    }
    let delivery = fit(&a, epochs, 971)?;
    let net = Net {
        version,
        delivery: serde_json::from_value(delivery.clone())?,
        correction: vec![],
    };
    // Validate the intermediate dimensions before any weight reaches inference.
    let width = if version == 1 { 57 } else { 67 };
    schema::network("delivery", &delivery, [width, 64, 48, 7])?;
    let predictions = forward(rows, &net, |r| !delivery_fold(r) && r.truth.is_some())?;
    let mut b = Samples::default();
    for (i, (row, p)) in rows.iter().zip(predictions).enumerate() {
        let (Some(truth), Some((mut x, d, ball))) = (row.truth, p) else {
            continue;
        };
        if let Some([back, side]) = row.evidence.contact(&mut x, d, ball) {
            accepted.correction.push(i);
            let (s, c) = truth[11].to_radians().sin_cos();
            b.add(
                x,
                vec![
                    (truth[10] * c - back) / 1000.,
                    (truth[10] * s - side) / 1000.,
                ],
            );
        } else {
            accepted.rejected += 1;
        }
    }
    let correction = fit(&b, epochs, 973)?;
    let mut model = json!({"delivery":delivery,"correction":correction});
    model["modelID"] = json!(schema::fingerprint(&model));
    model["version"] = json!(version);
    schema::shared(&model)?;
    Ok((model, accepted))
}

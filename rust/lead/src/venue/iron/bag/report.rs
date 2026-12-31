//! Common-read MAEs and intervals resampled by three-view family.
use super::*;

#[derive(Default, Clone, Copy)]
struct Errors {
    attempts: usize,
    reads: usize,
    model: Target,
    same: Target,
    all: Target,
}

impl Errors {
    fn update(&mut self, y: Target, p: Prediction) {
        self.attempts += 1;
        self.reads += p.estimate.is_some() as usize;
        for (i, label) in y.into_iter().enumerate() {
            let prior = (p.baseline[i] - label).abs();
            self.all[i] += prior;
            if let Some(x) = p.estimate {
                self.model[i] += (x[i] - label).abs();
                self.same[i] += prior;
            }
        }
    }
    fn metrics(self) -> Value {
        let n = self.reads;
        let mut out = json!({"attempts":self.attempts,"reads":n,"no_reads":self.attempts-n,
            "coverage_pct":100.*n as f64/self.attempts as f64});
        for (i, key) in COLUMNS[10..].iter().enumerate() {
            for (suffix, sum, count) in [
                ("mae", self.model[i], n),
                ("prior_same_reads_mae", self.same[i], n),
                ("prior_all_mae", self.all[i], self.attempts),
            ] {
                out[format!("{key}_{suffix}")] = json!((count > 0).then(|| sum / count as f64));
            }
        }
        out
    }
}
fn bootstrap(families: &[Errors]) -> Result<Value> {
    let mut rng = Rng::new(703);
    let mut draws = [vec![], vec![], vec![]];
    for _ in 0..500 {
        let mut n = 0;
        let mut sum = [0.; 3];
        for _ in 0..families.len() {
            let f = &families[rng.index(families.len())];
            n += f.reads;
            for (j, total) in sum.iter_mut().enumerate() {
                *total += f.model[j] - f.same[j];
            }
        }
        if n == 0 {
            return Err("no bootstrap reads".into());
        }
        for (values, total) in draws.iter_mut().zip(sum) {
            values.push(total / n as f64)
        }
    }
    let mut ci = json!({});
    for (values, &key) in draws.iter_mut().zip(&COLUMNS[10..]) {
        values.sort_unstable_by(f64::total_cmp);
        ci[key] = json!([0.025, 0.975].map(|q| {
            let pos = q * (values.len() - 1) as f64;
            let i = pos as usize;
            values[i] + (values[i + 1] - values[i]) * pos.fract()
        }));
    }
    Ok(ci)
}

pub(super) fn scores(
    labels: &[String],
    keys: &[Event],
    predictions: &[Prediction],
) -> Result<(Vec<Value>, Value)> {
    if labels.len() != CLUBS || predictions.len() != keys.len() * 3 {
        return Err("misaligned score vectors".into());
    }
    let mut cells = [[[Errors::default(); 7]; CLUBS + 1]; 4];
    let mut families = Vec::with_capacity(keys.len());
    for (event, triple) in keys.iter().zip(predictions.as_chunks::<3>().0) {
        let y: Target = event[10..].try_into().unwrap();
        let club = event[1] as usize;
        let gap = event[2] as usize;
        let band = BANDS
            .iter()
            .position(|&(lo, hi)| (lo..=hi).contains(&gap))
            .ok_or("unknown gap")?;
        let mut family = Errors::default();
        for (v, &p) in triple.iter().enumerate() {
            family.update(y, p);
            for view in [0, v + 1] {
                for label in [0, club + 1] {
                    for height in [0, band + 1] {
                        cells[view][label][height].update(y, p);
                    }
                }
            }
        }
        families.push(family);
    }
    let mut all = vec![];
    let mut panels = vec![];
    for (v, group) in cells.iter().enumerate() {
        for (i, club) in group.iter().enumerate() {
            for (k, cell) in club.iter().enumerate() {
                let (lo, hi) = if k == 0 { (0, 102) } else { BANDS[k - 1] };
                let mut row = cell.metrics();
                row["view"] = json!(if v == 0 { "all" } else { VIEWS[v - 1] });
                row["club"] = json!(if i == 0 {
                    "all"
                } else {
                    labels[i - 1].as_str()
                });
                row["gap_mm"] = json!(format!("{lo}-{hi}"));
                row["families"] = json!(cell.attempts / if v == 0 { 3 } else { 1 });
                if i == 0 && (v == 0 || k == 0) {
                    panels.push(row.clone());
                }
                all.push(row);
            }
        }
    }
    Ok((
        all,
        json!({"panels":panels,"family_bootstrap_95pct_mae_minus_same_reads_prior":bootstrap(&families)?}),
    ))
}
#[test]
fn paired_errors_keep_misses() {
    let mut e = Errors::default();
    e.update(
        [0.; 3],
        Prediction {
            baseline: [101., 102., 103.],
            estimate: None,
        },
    );
    assert!(e.metrics()["spin_rpm_mae"].is_null());
    e.update(
        [0.; 3],
        Prediction {
            baseline: [1., 2., 3.],
            estimate: Some([2., 5., 6.]),
        },
    );
    e.update(
        [0.; 3],
        Prediction {
            baseline: [3., 4., 5.],
            estimate: Some([4., 7., 8.]),
        },
    );
    let m = e.metrics();
    assert_eq!(m["no_reads"], 1);
    assert_eq!(m["ball_mph_mae"], 3.);
    assert_eq!(m["spin_rpm_prior_same_reads_mae"], 3.);
    assert_eq!(m["carry_yd_prior_all_mae"], 37.);
}

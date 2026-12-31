//! Compare only simultaneous returns for differences in delivery or spin.
use super::*;

type Reading = Option<[f64; 9]>;
struct Scored<'a> {
    row: &'a Example,
    eligible: bool,
    club: bool,
    physical: Reading,
    estimate: Reading,
}
fn wrap(x: f64) -> f64 {
    (x + 180.).rem_euclid(360.) - 180.
}
fn mean(sum: f64, n: usize) -> Option<f64> {
    (n > 0).then(|| (sum / n as f64 * 1000.).round_ties_even() / 1000.)
}
fn summary<'a>(rows: impl Iterator<Item = &'a Scored<'a>>, physical: bool) -> Value {
    let (mut strikes, mut returns, mut passed, mut whiffs, mut false_reads) = (0, 0, 0, 0, 0);
    let mut error = [0.; 9];
    for r in rows {
        let y = if physical { r.physical } else { r.estimate };
        let Some(truth) = r.row.truth else {
            whiffs += 1;
            false_reads += usize::from(y.is_some());
            continue;
        };
        strikes += 1;
        if let Some(y) = y {
            let mut diff: [f64; 9] = std::array::from_fn(|i| y[i] - truth[i + 3]);
            diff[8] = wrap(diff[8]);
            for (e, d) in error.iter_mut().zip(diff) {
                *e += d.abs();
            }
            returns += 1;
            passed += usize::from(diff[7].abs() <= 300. && diff[8].abs() <= 5.);
        }
    }
    let mut mae = Value::Null;
    if returns > 0 {
        for (k, e) in FIELDS[3..]
            .iter()
            .copied()
            .chain(["rpm", "axis"])
            .zip(error)
        {
            mae[k] = json!(mean(e, returns));
        }
    }
    json!({"strikes":strikes,"returns":returns,"jointPasses":passed,"whiffs":whiffs,"whiffReturns":false_reads,"mae":mae})
}
fn agreement(rows: &[Scored<'_>]) -> Value {
    let mut groups = BTreeMap::new();
    for r in rows.iter().filter(|r| r.row.truth.is_some()) {
        groups.entry(r.row.event).or_insert([None; 4])[r.row.evidence.view] = Some(r.estimate);
    }
    let mut report = json!({});
    for (i, l) in VIEWS.iter().enumerate() {
        for (j, r) in VIEWS.iter().enumerate().skip(i + 1) {
            let (mut strikes, mut common, mut rpm, mut axis) = (0, 0, 0., 0.);
            for returns in groups.values() {
                if let (Some(a), Some(b)) = (returns[i], returns[j]) {
                    strikes += 1;
                    if let (Some(a), Some(b)) = (a, b) {
                        common += 1;
                        rpm += (a[7] - b[7]).abs();
                        axis += wrap(a[8] - b[8]).abs();
                    }
                }
            }
            report[format!("{l}-{r}")] = json!({"strikes":strikes,"commonReturns":common,
                "meanAbsoluteRpmGap":(common>0).then(||rpm/common as f64),
                "meanAbsoluteAxisGap":(common>0).then(||axis/common as f64)});
        }
    }
    report
}
fn diagnostics(rows: &[&Scored<'_>], report: &mut Value) {
    let (mut n, mut rpm, mut axis) = (0, 0., 0.);
    let mut bins = [[[0.; 4]; 3]; 7];
    for r in rows {
        let Some(truth) = r.row.truth else {
            continue;
        };
        if let Some(y) = r.estimate {
            rpm += y[7] - truth[10];
            axis += wrap(y[8] - truth[11]);
            n += 1;
        }
        let obs = &r.row.evidence;
        for i in 3..10 {
            if !obs.accepted(i) || !(LOW[i]..=HIGH[i]).contains(&obs.values[i]) {
                continue;
            }
            let bin = match obs.weight(i) {
                None => 0,
                Some(w) if w < 0.75 => 1,
                _ => 2,
            };
            let [available, paired, input, model] = &mut bins[i - 3][bin];
            *available += 1.;
            if let Some(y) = r.estimate {
                *paired += 1.;
                *input += (obs.values[i] - truth[i]).abs();
                *model += (y[i - 3] - truth[i]).abs();
            }
        }
    }
    report["spinBias"] = json!({"rpm":mean(rpm,n),"axis":mean(axis,n)});
    for (field, results) in FIELDS[3..].iter().zip(bins) {
        for (key, [available, paired, input, model]) in ["unknown", "below0.75", "atLeast0.75"]
            .into_iter()
            .zip(results)
        {
            report["deliveryByConfidence"][*field][key] = json!({"available":available as usize,"paired":paired as usize,
                "inputMAE":mean(input,paired as usize),"modelMAE":mean(model,paired as usize)});
        }
    }
}
pub fn score(model: &Value, panel: &[Example]) -> Result<(Value, Value)> {
    schema::shared(model)?;
    let net: Net = serde_json::from_value(model.clone())?;
    let predictions = forward(panel, &net, |_| true)?;
    let mut rows = vec![];
    for (r, p) in panel.iter().zip(predictions) {
        let (eligible, club, physical, estimate) = if let Some((mut x, head, ball)) = p {
            let club = x[13..20].contains(&1.);
            let estimate = r.evidence.predict(&net, x.clone(), head, ball);
            let physical = r.evidence.contact(&mut x, head, ball).map(|[back, side]| {
                let mut y = [0.; 9];
                y[..7].copy_from_slice(&head);
                y[7] = back.hypot(side);
                y[8] = side.atan2(back).to_degrees();
                y
            });
            (true, club, physical, estimate)
        } else {
            (false, false, None, None)
        };
        rows.push(Scored {
            row: r,
            eligible,
            club,
            physical,
            estimate,
        });
    }
    let mut reports = json!({});
    for name in VIEWS {
        let group = rows
            .iter()
            .filter(|r| r.row.position == name)
            .collect::<Vec<_>>();
        let subset = |test: fn(&Scored) -> bool, physical| {
            summary(group.iter().copied().filter(|r| test(r)), physical)
        };
        let paired = |s: &Scored| s.estimate.is_some() && s.physical.is_some();
        let mut all = subset(|_| true, false);
        if net.version == 2 {
            diagnostics(&group, &mut all);
        }
        reports[name] = json!({"all":all,"withClub":subset(|s|s.eligible&&s.club,false),
            "launchOnly":subset(|s|s.eligible&&!s.club,false),"pairedPhysics":subset(paired,true),
            "pairedCorrected":subset(paired,false)});
    }
    Ok((reports, agreement(&rows)))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pair_by_event_and_keep_missing_whiffs_and_wrapped_angles() {
        let data = [
            (1, 1, false),
            (2, 2, false),
            (1, 2, false),
            (2, 1, false),
            (3, 2, true),
        ];
        let samples = data.map(|(event, view, whiff)| {
            let mut truth = [0.; 12];
            truth[10] = 4000.;
            truth[11] = 179.;
            Example {
                event,
                position: VIEWS[view],
                club: CLUBS[0],
                truth: (!whiff).then_some(truth),
                evidence: Case {
                    club: 0,
                    view,
                    values: [0.; 10],
                    source: ["missing"; 10],
                    sigma: [f64::NAN; 10],
                    weights: [f64::NAN; 10],
                    quality: None,
                },
            }
        });
        let rows = samples
            .iter()
            .enumerate()
            .map(|(i, row)| {
                let mut y = [0.; 9];
                y[7] = 4100.;
                y[8] = if i == 0 { -179. } else { 179. };
                Scored {
                    row,
                    eligible: true,
                    club: false,
                    physical: None,
                    estimate: (i != 1).then_some(y),
                }
            })
            .collect::<Vec<_>>();
        let report = summary(rows.iter(), false);
        assert_eq!(report["strikes"], 4);
        assert_eq!(report["returns"], 3);
        assert_eq!(report["jointPasses"], 3);
        assert_eq!(report["whiffReturns"], 1);
        assert_eq!(report["mae"]["axis"], json!(0.667));
        let r = agreement(&rows);
        assert_eq!(r["trail-lead"]["strikes"], 2);
        assert_eq!(r["trail-lead"]["commonReturns"], 1);
        assert_eq!(r["trail-lead"]["meanAbsoluteAxisGap"], json!(2.));
    }
}

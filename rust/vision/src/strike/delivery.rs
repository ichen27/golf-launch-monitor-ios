//! Frozen launch corrections and direct versus component spin estimation.
use super::*;
use std::collections::BTreeSet;
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Task {
    Launch,
    Spin,
}
use Task::*;
pub fn features(p: &Value, task: Task) -> Result<Vec<f64>> {
    let [v, e, a] = [
        number(p, "speed_mps")?,
        number(p, "elevation_deg")?,
        number(p, "azimuth_deg")?,
    ];
    let mut x = vec![v / 50., e / 25., a / 10.];
    if task == Launch {
        x.extend(series(p, "scale")?.get(1..5).ok_or("missing scale")?);
        x.push(number(p, "positions")?.min(16.) / 8.);
    } else {
        let (Some(s), Some(path)) = (p["club_mps"].as_f64(), p["path_deg"].as_f64()) else {
            return Err("Missing delivery".into());
        };
        let face = number_or(p, "face_deg", a);
        let contact = number_or(p, "lateral_mm", 0.);
        x.extend([
            s / 40.,
            path / 10.,
            face / 10.,
            (face - path) / 5.,
            (a - path) / 5.,
            (a - face) / 3.,
            contact / 25.,
            contact.abs() / 25.,
            v / s.max(5.),
            flag(p.get("face_deg").is_some()),
            flag(p.get("lateral_mm").is_some()),
            number(p, "headCount")? / 5.,
            e * s / 1000.,
            (a - path) * s / 200.,
            number_or(p, "woodProbability", 0.5),
            number_or(p, "imageConfidence", 0.),
        ]);
    }
    Ok(x)
}
pub(super) fn protocol(
    rows: Vec<Value>,
    split: &str,
    extra: impl Fn(&Value, u32) -> Result<bool>,
) -> Result<Vec<Value>> {
    check_split(split)?;
    let mut seen = BTreeSet::new();
    for r in &rows {
        let id = seed(r)?;
        if r["split"] != split
            || number(r, "tilt")? != 58.
            || number(r, "shutter")? != 6000.
            || !seen.insert(id)
            || !extra(r, id)?
        {
            return Err("invalid or duplicate development/training record".into());
        }
    }
    Ok(rows)
}
pub fn rows_from(path: &Path, split: &str) -> Result<Vec<Value>> {
    let b = base(split)?;
    let range = if split == "train" {
        b + 3000..b + 5000
    } else {
        b..b + 40000
    };
    Ok(
        protocol(read(path)?, split, |_, id| Ok(range.contains(&id)))?
            .into_iter()
            .filter(|r| r["ref"]["panel"] == "core")
            .collect(),
    )
}
struct Data<'a> {
    x: Vec<Vec<f64>>,
    y: Vec<Vec<f64>>,
    rows: Vec<&'a Value>,
}
fn arrays(rows: &[Value], task: Task, dev: bool) -> Result<Data<'_>> {
    let mut d = Data {
        x: vec![],
        y: vec![],
        rows: vec![],
    };
    for r in rows {
        let p = &r["pred"];
        let a = &r["ref"];
        if p.get("speed_mps").is_none()
            || p.get(if task == Launch { "scale" } else { "club_mps" })
                .is_none()
            || (dev && task == Spin && p.get("optical_rpm").is_some())
        {
            continue;
        }
        d.x.push(features(p, task)?);
        d.y.push(if task == Launch {
            vec![number(a, "speed_mps")? - number(p, "speed_mps")?]
        } else {
            vec![number(a, "spin_rpm")?, number(a, "axis_deg")?]
        });
        d.rows.push(r)
    }
    Ok(d)
}
fn accepted(rpm: f64, axis: f64) -> bool {
    (500.0..=13000.).contains(&rpm) && axis.abs() <= 50.
}
fn components(rpm: f64, axis: f64) -> [f64; 2] {
    let (s, c) = axis.to_radians().sin_cos();
    [rpm * c, rpm * s]
}
fn summarize(task: Task, pred: &[Vec<f64>], d: &Data<'_>) -> Result<Value> {
    let n = d.rows.len();
    if n == 0 || pred.len() != n {
        return Err("unmatched or empty delivery guesses".into());
    }
    if task == Launch {
        let (mut mph, mut passes) = (0., 0);
        for ((y, p), r) in d.y.iter().zip(pred).zip(&d.rows) {
            let error = (y[0] - p[0]).abs() / 0.44704;
            mph += error;
            let within = |k| -> Result<bool> {
                Ok((number(&r["pred"], k)? - number(&r["ref"], k)?).abs() <= 1.5)
            };
            if error <= 3. && within("elevation_deg")? && within("azimuth_deg")? {
                passes += 1;
            }
        }
        mph /= n as f64;
        return Ok(
            json!({"n":n,"mph":mph,"passes":passes,"score":mph+3.*(1.-passes as f64/n as f64)}),
        );
    }
    let mut errs: [Vec<f64>; 5] = Default::default();
    let mut score = 0.;
    for ((y, p), r) in d.y.iter().zip(pred).zip(&d.rows) {
        if !accepted(p[0], p[1]) {
            score += 2500.;
            continue;
        }
        let axis = angle_error(p[1] - y[1]);
        let [b, s] = components(p[0], p[1]);
        let [bb, ss] = components(y[0], y[1]);
        let distance = (b - bb).hypot(s - ss);
        errs[0].push((p[0] - y[0]).abs());
        errs[1].push(axis);
        errs[if r["ref"]["club"] == "driver" { 2 } else { 3 }].push(axis);
        errs[4].push(distance);
        score += distance + 15. * axis;
    }
    let [rpm, axis, driver, iron, distance] =
        errs.each_ref().map(|v| (!v.is_empty()).then(|| mean(v)));
    Ok(
        json!({"n":n,"accepted":errs[0].len(),"rpm":rpm,"axis":axis,"driver_axis":driver,"iron_axis":iron,"vector_rpm":distance,"score":score/n as f64}),
    )
}
pub(super) const SEEDS: [i64; 3] = [19, 47, 83];
pub(super) fn rank(scores: &[Value]) -> Result<(usize, f64)> {
    let losses = scores
        .iter()
        .map(|s| number(s, "score"))
        .collect::<Result<Vec<_>>>()?;
    let mut order = [0, 1, 2];
    order.sort_by(|&a, &b| losses[a].total_cmp(&losses[b]));
    Ok((order[1], mean(&losses)))
}
pub fn compare(
    training: &[Value],
    development: &[Value],
    task: Task,
) -> Result<(Value, Option<Value>)> {
    let tr = arrays(training, task, false)?;
    let dev = arrays(development, task, true)?;
    if tr.x.len() < 200 || dev.x.len() < 30 {
        return Err("insufficient usable strikes".into());
    }
    let previous: Vec<_> = dev
        .rows
        .iter()
        .map(|r| {
            if task == Launch {
                vec![0.]
            } else {
                vec![
                    number_or(&r["pred"], "spin_rpm", 0.),
                    number_or(&r["pred"], "axis_deg", 0.),
                ]
            }
        })
        .collect();
    let mut base = summarize(task, &previous, &dev)?;
    base["name"] = json!(if task == Launch {
        "no_delta"
    } else {
        "strike_fit"
    });
    let mut entries = vec![base.clone()];
    let mut best = None;
    let mut best_loss = f64::INFINITY;
    for vector in [false, true] {
        if vector && task == Launch {
            break;
        }
        let y: Vec<_> =
            tr.y.iter()
                .map(|t| {
                    if task == Launch {
                        t.clone()
                    } else if vector {
                        let [b, s] = components(t[0], t[1]);
                        vec![b / 4000., s / 600.]
                    } else {
                        vec![t[0] / 4000., t[1] / 15.]
                    }
                })
                .collect();
        for shape in [&[][..], &[16], &[48, 24], &[96, 48, 24]] {
            let mut name = if shape.is_empty() {
                "linear".to_string()
            } else {
                shape
                    .iter()
                    .map(i64::to_string)
                    .collect::<Vec<_>>()
                    .join("-")
            };
            if task == Spin {
                name.push_str(if vector { "-vector" } else { "-direct" })
            }
            let mut attempts = Vec::new();
            let mut models = Vec::new();
            for seed in SEEDS {
                let model = network::train_archived(&tr.x, &y, shape, seed)?;
                let mut out = model.values(&dev.x)?;
                for (p, prior) in out.iter_mut().zip(&previous) {
                    if task == Spin {
                        if vector {
                            let (b, s) = (p[0] * 4000., p[1] * 600.);
                            *p = vec![b.hypot(s), s.atan2(b).to_degrees()]
                        } else {
                            p[0] *= 4000.;
                            p[1] *= 15.
                        }
                        if !accepted(p[0], p[1]) {
                            p.clone_from(prior)
                        }
                    } else if p[0].abs() > 1.5 {
                        p[0] = 0.
                    }
                }
                let mut a = summarize(task, &out, &dev)?;
                a["seed"] = json!(seed);
                attempts.push(a);
                models.push(model);
            }
            let (mid, score) = rank(&attempts)?;
            let mut e = attempts[mid].clone();
            e["name"] = json!(name);
            e["mean_score"] = json!(score);
            e["seeds"] = json!(attempts);
            e["params"] = json!(models[mid]
                .store
                .trainable_variables()
                .iter()
                .map(tch::Tensor::numel)
                .sum::<usize>());
            if score < best_loss {
                best_loss = score;
                best = Some((models.swap_remove(mid), vector, e.clone()))
            }
            entries.push(e)
        }
    }
    let (model, vector, winner) = best.ok_or("missing finite candidate")?;
    let use_new = best_loss < number(&base, "score")?
        && number(&winner, "score")? < number(&base, "score")?
        && (task != Launch
            || (number(&winner, "passes")? >= number(&base, "passes")?
                && number(&winner, "mph")? < number(&base, "mph")?));
    let export = if use_new {
        let mut m = model.export()?;
        m["encoding"] = json!(if vector { "vector" } else { "direct" });
        Some(m)
    } else {
        None
    };
    Ok((
        json!({"training":tr.x.len(),"development":dev.x.len(),"selected":if use_new{&winner["name"]}else{&base["name"]},"candidates":entries}),
        export,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn masks_separate_observed_zero_from_missing() -> Result<()> {
        let mut p = json!({"speed_mps":44.704,"elevation_deg":20,"azimuth_deg":2,"club_mps":35,"path_deg":-1,"headCount":4});
        let x = features(&p, Spin)?;
        assert_eq!(x.len(), 19);
        assert_eq!(x[12..14], [0., 0.]);
        assert_eq!(x[17..], [0.5, 0.]);
        p["spin_rpm"] = json!(9999);
        p["axis_deg"] = json!(-1);
        assert_eq!(features(&p, Spin)?, x);
        p["face_deg"] = json!(2);
        p["lateral_mm"] = json!(0);
        let y = features(&p, Spin)?;
        assert_eq!(y[6], 0.6);
        assert_eq!(y[12..14], [1., 1.]);
        p.as_object_mut().unwrap().remove("path_deg");
        assert!(features(&p, Spin).is_err());
        assert!(arrays(&[json!({"pred":{"speed_mps":30}})], Launch, false)?
            .x
            .is_empty());
        Ok(())
    }
    #[test]
    fn rejects_count_as_misses() -> Result<()> {
        let row = json!({"ref":{"club":"driver"}});
        let d = Data {
            rows: vec![&row, &row],
            x: vec![],
            y: vec![vec![2400., -5.], vec![4000., 0.]],
        };
        let result = summarize(Spin, &[vec![2400., -5.], vec![100., 0.]], &d)?;
        assert_eq!(result["n"], 2);
        assert_eq!(result["accepted"], 1);
        assert_eq!(result["score"], 1250.);
        assert_eq!(angle_error(-358.), 2.);
        Ok(())
    }
}

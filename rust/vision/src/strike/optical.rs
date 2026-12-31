//! Confidence head with a fixed physical support gate. Each row is an attempt,
//! including when no candidate survives registration.
use super::*;
use network::{Layer, Network};
use std::{
    collections::BTreeSet,
    io::{BufRead, BufReader},
};
use tch::{
    nn::{OptimizerConfig, Sgd},
    Reduction, Tensor,
};
const SEED: i64 = 2718;
const THRESHOLD: f64 = 0.75;
type Diagnostic = [f64; 17];
fn diagnostic(row: &Value) -> Result<Option<Diagnostic>> {
    let v = &row["pred"]["optical_features"];
    if v.is_null() {
        return Ok(None);
    }
    let x: Diagnostic = serde_json::from_value(v.clone())?;
    if !x.iter().all(|v| v.is_finite())
        || x[3..6].iter().any(|&v| v <= 0.)
        || x[14] <= 0.
        || x[15] <= 0.
        || ![0., 1.].contains(&x[2])
    {
        return Err("invalid optical diagnostics".into());
    }
    Ok(Some(x))
}
pub fn load(path: &Path, split: &str, limit: Option<usize>) -> Result<Vec<Value>> {
    check_split(split)?;
    let mut seen = BTreeSet::new();
    let mut found = false;
    let mut rows = vec![];
    for line in BufReader::new(fs::File::open(path)?).lines() {
        let r: Value = serde_json::from_str(&line?)?;
        let panel = text(&r["ref"], "panel")?;
        let b = start(split, panel)?;
        let id = seed(&r)?;
        let key = (
            id,
            number(&r, "tilt")?.to_bits(),
            number(&r, "shutter")?.to_bits(),
        );
        if r["split"] != split
            || !(b..b + 9000).contains(&id)
            || (split == "train" && panel != "core")
            || !seen.insert(key)
        {
            return Err("wrong split, panel, seed or duplicate shot".into());
        }
        found |= diagnostic(&r)?.is_some();
        rows.push(r);
        if limit == Some(rows.len()) {
            break;
        }
    }
    if !found {
        return Err("no optical candidates. Compile with STRIKE_TRAINING".into());
    }
    Ok(rows)
}
pub fn inputs(x: &Diagnostic) -> [f64; 13] {
    [
        x[1].abs() / 45.,
        x[3] / x[5],
        x[4] / x[3],
        x[5] / 32.,
        x[6] / x[14],
        x[7] / x[5],
        x[8],
        x[9] / 7.,
        x[10],
        x[11] / 3.,
        x[12],
        x[13],
        x[16],
    ]
}
pub fn eligible(x: &Diagnostic) -> bool {
    x[0] >= 600.
        && x[0] < 0.47 * x[15]
        && x[1].abs() <= 60.
        && x[3] >= 4.
        && x[6] >= 4.
        && x[7] >= 8_f64.max((x[5] / 2.).floor())
        && x[8] > 0.45
        && x[9] >= 2.
        && (x[10] != 0. || (x[9] >= 4. && x[11] * x[15] / x[0] < 7.5))
        && x[11] >= 1.
        && x[12] < 0.96
        && x[13] < 0.8
}
fn errors(row: &Value, x: &Diagnostic) -> Result<[f64; 2]> {
    Ok([
        (x[0] - number(&row["ref"], "spin_rpm")?).abs(),
        (x[1] - number(&row["ref"], "axis_deg")?).abs(),
    ])
}
fn good(row: &Value, [rpm, axis]: [f64; 2]) -> bool {
    row["ref"]["marked"] == true && rpm <= 250. && axis <= 6.
}
pub fn train_archived(rows: &[Value], hidden: i64) -> Result<Network> {
    if rows.iter().any(|v| v["split"] != "train") {
        return Err("expected training shots only".into());
    }
    let mut xs = vec![];
    let mut ys = vec![];
    for row in rows {
        if let Some(x) = diagnostic(row)? {
            xs.push(inputs(&x).to_vec());
            ys.push(vec![flag(good(row, errors(row, &x)?))]);
        }
    }
    if xs.len() < 60 || ys.iter().all(|y| y == &ys[0]) || !(0..=512).contains(&hidden) {
        return Err("require at least 60 examples and both optical classes".into());
    }
    let x = network::tensor(&xs)?;
    let y = network::tensor(&ys)?;
    tch::manual_seed(SEED);
    let mut model = Network::mlp(
        13,
        if hidden == 0 {
            &[]
        } else {
            std::slice::from_ref(&hidden)
        },
        1,
    );
    let mut opt = Sgd::default().build(&model.store, 0.2)?;
    for _ in 0..450 {
        let loss = model
            .predict(&x)
            .binary_cross_entropy_with_logits::<Tensor>(&y, None, None, Reduction::Mean);
        opt.backward_step(&loss)
    }
    model.layers.push(Layer::Sigmoid);
    Ok(model)
}
fn scores(rows: &[Value], accepted: &[bool], panel: Option<&str>) -> Result<Value> {
    if rows.len() != accepted.len() {
        return Err("mismatched attempts".into());
    }
    let (mut n, mut marked, mut reads, mut precise, mut plain, mut gross) = (0, 0, 0, 0, 0, 0);
    let (mut sums, mut worst) = ([0.; 2], [0_f64; 2]);
    for (r, &ok) in rows.iter().zip(accepted) {
        if panel.is_some_and(|p| r["ref"]["panel"] != p) {
            continue;
        }
        n += 1;
        let is_marked = r["ref"]["marked"].as_bool().ok_or("missing mark flag")?;
        marked += usize::from(is_marked);
        if !ok {
            continue;
        }
        reads += 1;
        plain += usize::from(!is_marked);
        let e = errors(r, &diagnostic(r)?.ok_or("accepted missing fit")?)?;
        precise += usize::from(good(r, e));
        gross += usize::from(e[0] > 500. || e[1] > 12.);
        for (j, v) in e.into_iter().enumerate() {
            sums[j] += v;
            worst[j] = worst[j].max(v)
        }
    }
    Ok(
        json!({"attempts":n,"marked":marked,"reads":reads,"no_read":n-reads,"within_250rpm_6deg":precise,"unmarked_reads":plain,"large_error":gross,"mae_rpm_axis":(reads>0).then(||sums.map(|v|v/reads as f64)),"worst_rpm_axis":(reads>0).then_some(worst)}),
    )
}
pub fn compare(training: &[Value], dev: &[Value]) -> Result<(Value, Option<Value>)> {
    if dev.iter().any(|r| r["split"] != "dev") {
        return Err("expected development shots only".into());
    }
    let vectors: Vec<_> = dev.iter().map(diagnostic).collect::<Result<_>>()?;
    let x = vectors
        .iter()
        .map(|v| v.as_ref().map(inputs).unwrap_or([0.; 13]).to_vec())
        .collect::<Vec<_>>();
    let mut results = json!({});
    let mut selected = None;
    let mut model = None;
    let mut best = Value::Null;
    for name in ["current", "eligible_only", "rule", "linear", "mlp"] {
        let net = match name {
            "linear" => Some(train_archived(training, 0)?),
            "mlp" => Some(train_archived(training, 8)?),
            _ => None,
        };
        let confidence = net.as_ref().map(|m| m.values(&x)).transpose()?;
        let accepted = vectors
            .iter()
            .enumerate()
            .map(|(i, v)| {
                v.as_ref().is_some_and(|x| {
                    x[2] != 0.
                        || eligible(x)
                            && match name {
                                "current" => false,
                                "eligible_only" => true,
                                "rule" => x[12] < 0.8 && x[3] >= 5_f64.max(0.33 * x[5]),
                                _ => confidence.as_ref().unwrap()[i][0] >= THRESHOLD,
                            }
                })
            })
            .collect::<Vec<_>>();
        let mut panels = json!({});
        for p in PANELS {
            let report = scores(dev, &accepted, Some(p))?;
            if report["attempts"] != 0 {
                panels[p] = report
            }
        }
        let s = scores(dev, &accepted, None)?;
        if name == "current" {
            best = s.clone()
        }
        if let Some(net) = net {
            if s["unmarked_reads"] == 0
                && number(&s, "large_error")? <= number(&best, "large_error")?
                && number(&s, "within_250rpm_6deg")? > number(&best, "within_250rpm_6deg")?
            {
                best = s.clone();
                model = Some(net.export()?);
                selected = Some(name)
            }
        }
        results[name] = json!({"overall":s,"panels":panels})
    }
    let candidates = training
        .iter()
        .filter(|r| !r["pred"]["optical_features"].is_null())
        .count();
    Ok((
        json!({"source":"rendered 240 fps training and development only","seed":SEED,"threshold":THRESHOLD,"training_attempts":training.len(),"training_candidates":candidates,"comparison":results,"selected":selected}),
        model,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Value {
        json!({"split":"train","tilt":58,"shutter":6000,"ref":{"panel":"core","seed":30100000,"spin_rpm":3450,"axis_deg":2,"marked":true},"pred":{"optical_features":[3500,5,0,14,12,24,7,21,1.1,4,1,1.4,0.78,0.72,7,14400,0.25]}})
    }
    #[test]
    fn no_label_inputs_and_no_read_count() -> Result<()> {
        let mut r = sample();
        let x = diagnostic(&r)?.unwrap();
        assert_eq!(inputs(&x)[1], 14. / 24.);
        assert!(good(&r, errors(&r, &x)?));
        r["ref"]["marked"] = json!(false);
        r["ref"]["spin_rpm"] = json!(0);
        assert!(!good(&r, errors(&r, &x)?));
        assert_eq!(inputs(&diagnostic(&r)?.unwrap()), inputs(&x));
        let report = scores(&[r.clone(), r], &[true, false], None)?;
        for k in ["unmarked_reads", "large_error", "no_read"] {
            assert_eq!(report[k], 1)
        }
        Ok(())
    }
    #[test]
    fn ambiguous_rotations_require_geometric_support() -> Result<()> {
        let mut x = diagnostic(&sample())?.unwrap();
        assert!(eligible(&x));
        for (i, v) in [
            (0, 7100.),
            (6, 3.),
            (7, 10.),
            (8, 0.4),
            (11, 0.9),
            (13, 0.88),
        ] {
            let mut q = x;
            q[i] = v;
            assert!(!eligible(&q))
        }
        x[10] = 0.;
        assert!(eligible(&x));
        x[9] = 3.;
        assert!(!eligible(&x));
        Ok(())
    }
    #[test]
    fn split_and_duplicate_guards() -> Result<()> {
        let mut row = sample();
        let path = std::env::temp_dir().join(format!("strike-optical-{}", std::process::id()));
        fs::write(&path, format!("{row}\n{row}"))?;
        assert_eq!(load(&path, "train", Some(1))?, vec![row.clone()]);
        assert!(load(&path, "dev", None).is_err());
        assert!(load(&path, "train", None).is_err());
        row["ref"]["seed"] = json!(30200000);
        fs::write(&path, row.to_string())?;
        assert!(load(&path, "train", None).is_err());
        fs::remove_file(path)?;
        row["split"] = json!("dev");
        assert!(train_archived(&[row], 0).is_err());
        Ok(())
    }
}

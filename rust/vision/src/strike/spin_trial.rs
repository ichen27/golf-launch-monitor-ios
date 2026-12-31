//! Calculated-only spin trial. Reference delivery is supervision only.
use super::*;
use delivery::{rank, SEEDS};
type SpinSpec = (&'static str, &'static [i64], bool, bool);
const SPECS: [SpinSpec; 6] = [
    ("static", &[16], false, false),
    ("trajectory-linear", &[], true, false),
    ("trajectory-small", &[16], true, false),
    ("trajectory-medium", &[48, 24], true, false),
    ("joint-small", &[24], true, true),
    ("joint-medium", &[48, 24], true, true),
];
pub fn rows(path: &Path, split: &str) -> Result<Vec<Value>> {
    let span = if split == "train" {
        5000..7400
    } else {
        1000..1480
    };
    let rows = delivery::protocol(read(path)?, split, |r, id| {
        let b = start(split, text(&r["ref"], "panel")?)?;
        Ok(r["optical"] == false && id.checked_sub(b).is_some_and(|k| span.contains(&k)))
    })?;
    Ok(rows
        .into_iter()
        .filter(|r| r["ref"]["panel"] == "core" && r["pred"].get("speed_mps").is_some())
        .collect())
}
pub fn inputs(p: &Value) -> Result<Vec<f64>> {
    if p.get("club_mps").is_some() {
        let mut x = delivery::features(p, delivery::Task::Spin)?;
        x.push(1.);
        x.extend(approach::features(p));
        Ok(x)
    } else {
        let mut x = vec![0.; 28];
        x[0] = number(p, "speed_mps")? / 50.;
        x[1] = number(p, "elevation_deg")? / 25.;
        x[2] = number(p, "azimuth_deg")? / 10.;
        Ok(x)
    }
}
pub fn labels(r: &Value) -> Result<Vec<f64>> {
    let (s, c) = number(r, "axis_deg")?.to_radians().sin_cos();
    let v = number(r, "speed_mps")?;
    if v <= 0. {
        return Err("invalid launch speed".into());
    }
    let rpm = number(r, "spin_rpm")? / v;
    Ok(vec![
        rpm * c / 80.,
        rpm * s / 12.,
        number(r, "attack_deg")? / 12.,
        number(r, "loft_deg")? / 40.,
        number(r, "lateral_mm")? / 35.,
        number(r, "height_mm")? / 16.,
    ])
}
pub fn project(
    raw: &[Vec<f64>],
    baseline: &[[f64; 5]],
    policy: &str,
) -> Result<(Vec<[f64; 5]>, usize)> {
    let (low, cap) = match policy {
        "standard" => (500., 50.),
        "extended" => (250., 75.),
        _ => return Err("unknown policy".into()),
    };
    if raw.len() != baseline.len() || raw.iter().any(|p| p.len() < 2) {
        return Err("unaligned spin outputs".into());
    }
    let mut out = baseline.to_vec();
    let mut used = 0;
    for (p, line) in raw.iter().zip(&mut out) {
        let [mph, e, d, ..] = *line;
        let back = p[0] * 80. * mph * 0.44704;
        let side = p[1] * 12. * mph * 0.44704;
        let rpm = back.hypot(side);
        let axis = side.atan2(back).to_degrees();
        if (25.0..=185.).contains(&mph)
            && (3.0..=45.).contains(&e)
            && d.abs() <= 16.
            && (low..=13000.).contains(&rpm)
            && axis.abs() <= cap
        {
            line[3] = rpm;
            line[4] = axis;
            used += 1
        }
    }
    Ok((out, used))
}
type Groups = BTreeMap<&'static str, Vec<bool>>;
fn measure(
    actual: &[[f64; 5]],
    expected: &[[f64; 2]],
    guess: &[[f64; 5]],
    groups: &Groups,
) -> Result<Value> {
    let mut errors = Vec::new();
    let mut loss = 0.;
    for ((&g, t), l) in guess.iter().zip(actual).zip(expected) {
        if g[3] <= 0. {
            errors.push(None);
            loss += 60.;
            continue;
        }
        let [c, s] = landing(g)?;
        let e = [
            (c - l[0]).abs(),
            (s - l[1]).abs(),
            (g[3] - t[3]).abs(),
            angle_error(g[4] - t[4]),
        ];
        loss += e[0] + e[1] + e[2] / 350. + e[3] / 6.;
        errors.push(Some(e))
    }
    let mut result = json!({"score":loss/guess.len() as f64});
    for (&label, mask) in groups {
        let mut v: [Vec<f64>; 4] = Default::default();
        for (&e, &keep) in errors.iter().zip(mask) {
            if let (Some(e), true) = (e, keep) {
                for (out, x) in v.iter_mut().zip(e) {
                    out.push(x)
                }
            }
        }
        let n = v[0].len();
        result[label] = if n == 0 {
            json!({"n":0})
        } else {
            json!({"n":n,"carry":mean(&v[0]),"side":mean(&v[1]),"rpm":mean(&v[2]),"axis":mean(&v[3]),"p90_carry":quantile(&v[0],0.9)})
        };
    }
    Ok(result)
}
fn improves(loss: f64, c: &Value, prior: &Value) -> Result<bool> {
    if loss >= 0.98 * number(prior, "score")?
        || number(c, "score")? >= number(prior, "score")?
        || number(&c["all"], "n")? < number(&prior["all"], "n")?
    {
        return Ok(false);
    }
    for k in ["plain", "driver", "plain_driver", "all"] {
        if number(&prior[k], "n")? == 0.
            || number(&c[k], "n")? == 0.
            || number(&c[k], "carry")? > number(&prior[k], "carry")?
        {
            return Ok(false);
        }
    }
    Ok(number(&c["all"], "axis")? <= number(&prior["all"], "axis")? + 0.5)
}
pub fn compare(training: &[Value], dev: &[Value]) -> Result<(Value, Option<Value>)> {
    if training.len() < 500 || dev.len() < 150 {
        return Err("insufficient resolved training or development launches".into());
    }
    let x = |rows: &[Value]| {
        rows.iter()
            .map(|r| inputs(&r["pred"]))
            .collect::<Result<Vec<_>>>()
    };
    let tx = x(training)?;
    let xd = x(dev)?;
    let targets = training
        .iter()
        .map(|r| labels(&r["ref"]))
        .collect::<Result<Vec<_>>>()?;
    let positions = |k: &str| {
        dev.iter()
            .map(|r| launch(&r[k]))
            .collect::<Result<Vec<_>>>()
    };
    let actual = positions("ref")?;
    let baseline = positions("pred")?;
    let goal = actual
        .iter()
        .copied()
        .map(landing)
        .collect::<Result<Vec<_>>>()?;
    let mut groups = Groups::new();
    for (i, r) in dev.iter().enumerate() {
        let d = r["ref"]["club"] == "driver";
        let p = r["ref"]["marked"] == false;
        let ok = baseline[i][3] > 0.;
        for (name, keep) in [
            ("all", ok),
            ("driver", ok && d),
            ("irons", ok && !d),
            ("plain", ok && p),
            ("plain_driver", ok && p && d),
            ("no_head", ok && xd[i][19] == 0.),
            ("recovered", !ok),
        ] {
            groups.entry(name).or_default().push(keep)
        }
    }
    let prior = measure(&actual, &goal, &baseline, &groups)?;
    let mut results = vec![];
    let (mut best, mut selected, mut export) = (f64::INFINITY, Value::Null, None);
    let cols = |m: &[Vec<f64>], n| m.iter().map(|r| r[..n].to_vec()).collect::<Vec<_>>();
    for (name, widths, temporal, joint) in SPECS {
        let n = if temporal { 28 } else { 20 };
        let (x, d, y) = (
            cols(&tx, n),
            cols(&xd, n),
            cols(&targets, if joint { 6 } else { 2 }),
        );
        let mut models = vec![];
        let mut outputs = vec![];
        for seed in SEEDS {
            let model = network::train_archived(&x, &y, widths, seed)?;
            outputs.push(model.values(&d)?);
            models.push(model)
        }
        for policy in ["standard", "extended"] {
            let mut runs = vec![];
            for (seed, raw) in SEEDS.into_iter().zip(&outputs) {
                let (guess, used) = project(raw, &baseline, policy)?;
                let mut a = measure(&actual, &goal, &guess, &groups)?;
                a["seed"] = json!(seed);
                a["used"] = json!(used);
                runs.push(a)
            }
            let (mid, loss) = rank(&runs)?;
            if loss < best && improves(loss, &runs[mid], &prior)? {
                let mut model = models[mid].export()?;
                model["encoding"] = json!(policy);
                export = Some(model);
                best = loss;
                selected = json!({"name":name,"policy":policy,"seed":SEEDS[mid]})
            }
            results.push(json!({"name":name,"policy":policy,"mean":loss,"median_seed":SEEDS[mid],"runs":runs}))
        }
    }
    Ok((
        json!({"train_reads":tx.len(),"dev_reads":xd.len(),"baseline":prior,"models":results,"selected":selected}),
        export,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_club_masks_supervision_and_components_roundtrip() -> Result<()> {
        let r = json!({"speed_mps":50,"elevation_deg":22,"azimuth_deg":2,"spin_rpm":4220,"axis_deg":-14,"attack_deg":-4,"loft_deg":23,"lateral_mm":7,"height_mm":-3});
        let v = inputs(&r)?;
        assert_eq!(v[..3], [1., 0.88, 0.2]);
        assert_eq!(v[3..], [0.; 25]);
        let (p, n) = project(
            &[labels(&r)?],
            &[[50. / 0.44704, 22., 2., 6000., 0.]],
            "standard",
        )?;
        assert_eq!(n, 1);
        assert!((p[0][3] - 4220.).abs() < 1e-8 && (p[0][4] + 14.).abs() < 1e-8);
        Ok(())
    }
    #[test]
    fn unsupported_guesses_keep_prior_spin() -> Result<()> {
        let mut base = [[50. / 0.44704, 12., 2., 1500., -5.]; 4];
        base[3][1] = 0.;
        let raw = [vec![0.1, 0.], vec![-1., 0.], vec![4., 1.], vec![1., 0.]];
        assert_eq!(project(&raw, &base, "standard")?, (base.to_vec(), 0));
        let (p, n) = project(&raw, &base, "extended")?;
        assert_eq!(n, 1);
        assert_eq!(&p[1..], &base[1..]);
        assert!((p[0][3] - 400.).abs() < 1e-9 && p[0][4] == 0.);
        Ok(())
    }
    #[test]
    fn recovered_is_separate() -> Result<()> {
        let g = [[110., 17., 2., 4120., -2.]; 2];
        let mut actual = g;
        actual[0][3] = 4000.;
        let report = measure(
            &actual,
            &[[0.; 2]; 2],
            &g,
            &Groups::from([("all", vec![true, false]), ("recovered", vec![false, true])]),
        )?;
        assert_eq!(report["all"]["n"], 1);
        assert_eq!(report["all"]["rpm"], 120.);
        assert_eq!(report["recovered"]["rpm"], 0.);
        Ok(())
    }
    #[test]
    fn blocks_optical_reuse_and_split_leakage() -> Result<()> {
        let mut row = json!({"ref":{"seed":30105000,"panel":"core"},"split":"train","optical":false,"tilt":58,"shutter":6000,"pred":{"speed_mps":50}});
        let p = std::env::temp_dir().join(format!("strike-spin-{}", std::process::id()));
        fs::write(&p, row.to_string())?;
        assert_eq!(rows(&p, "train")?, [row.clone()]);
        for split in ["dev", "test", "confirm", "approach"] {
            assert!(rows(&p, split).is_err())
        }
        fs::write(&p, format!("{row}\n{row}"))?;
        assert!(rows(&p, "train").is_err());
        row["optical"] = json!(true);
        fs::write(&p, row.to_string())?;
        assert!(rows(&p, "train").is_err());
        row["optical"] = json!(false);
        row["ref"]["seed"] = json!(30104999);
        fs::write(&p, row.to_string())?;
        assert!(rows(&p, "train").is_err());
        fs::remove_file(p)?;
        Ok(())
    }
}

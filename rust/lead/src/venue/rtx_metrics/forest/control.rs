//! Metadata-only control for aligned RGB. There is deliberately no video,
//! action, timestamp, camera, family or sensor field in the design matrix.
use super::*;
use dimple_ios_tools::data::keys;
const NAME: &str = "metadata.npz";
struct Control {
    clubs: Vec<String>,
    centers: Vec<f64>,
    baseline: Vec<Target>,
    low: Target,
    high: Target,
    forest: Forest,
}
fn design(r: &Value, clubs: &[String], centers: &[f64]) -> Result<([f64; 2], usize)> {
    if !keys(r, &["club", "teeMM"]) {
        return Err("expected only club and tee clearance".into());
    }
    let i = clubs
        .iter()
        .position(|c| r["club"] == c.as_str())
        .ok_or("unknown selected club")?;
    let gap = r["teeMM"]
        .as_u64()
        .filter(|&v| v <= 102)
        .ok_or("expected integer clearance")? as f64;
    Ok(([gap, (gap - centers[i]) as f32 as f64], i))
}
impl Control {
    fn open(dir: &Path) -> Result<Self> {
        let manifest = load(&dir.join("training.json"))?;
        if manifest["fields"] != json!(FIELDS)
            || digest(&dir.join(NAME))? != manifest["files"][NAME]
        {
            return Err("metadata control weights or fields changed".into());
        }
        let mut r = Reader::open(&dir.join(NAME))?;
        let bounds = |v: Vec<f64>| v.try_into().map_err(|_| "invalid control extrema");
        let m = Self {
            clubs: r.strings("clubs")?,
            centers: r.floats("centers")?,
            baseline: r.rows("baseline")?,
            low: bounds(r.floats("minimum")?)?,
            high: bounds(r.floats("maximum")?)?,
            forest: Forest::read(&mut r)?,
        };
        if m.clubs.len() != 39
            || m.centers.len() != 39
            || m.baseline.len() != 39
            || m.clubs.iter().collect::<BTreeSet<_>>().len() != 39
            || m.forest.feature.iter().any(|&j| j >= 2)
            || m.low
                .iter()
                .zip(m.high)
                .any(|(&a, b)| !a.is_finite() || !b.is_finite() || a > b)
            || m.centers
                .iter()
                .chain(m.baseline.iter().flatten())
                .any(|x| !x.is_finite())
        {
            return Err("malformed metadata model".into());
        }
        Ok(m)
    }
    fn fit(
        truth: &Truth,
        params: &Value,
        fit: impl FnOnce(&[[f64; 2]], &[Target]) -> Result<Forest>,
    ) -> Result<Self> {
        validate(params, truth)?;
        let mut groups = BTreeMap::<_, Vec<_>>::new();
        let mut strikes = vec![];
        let mut low = [f64::INFINITY; 14];
        let mut high = [f64::NEG_INFINITY; 14];
        for (id, label) in truth {
            if label["kind"] != "strike" {
                continue;
            }
            let y = targets(label)?;
            for j in 0..14 {
                low[j] = low[j].min(y[j]);
                high[j] = high[j].max(y[j]);
            }
            groups
                .entry(text(&label["club"])?.to_owned())
                .or_default()
                .push((id, y));
            strikes.push((id, y));
        }
        if groups.len() != 39 || groups.values().any(|g| g.len() != 20) {
            return Err("expected 20 training strikes per club".into());
        }
        let mut centers = vec![];
        let mut baseline: Vec<Target> = vec![];
        for group in groups.values() {
            centers.push(median(
                group
                    .iter()
                    .map(|(id, _)| number(&params[*id]["teeMM"]))
                    .collect::<Result<_>>()?,
            ));
            baseline.push(std::array::from_fn(|j| {
                median(group.iter().map(|(_, y)| y[j]).collect())
            }));
        }
        let clubs: Vec<_> = groups.into_keys().collect();
        let mut x = vec![];
        let mut residuals = vec![];
        for (id, y) in strikes {
            let (features, i) = design(&params[id], &clubs, &centers)?;
            x.push(features);
            residuals.push(std::array::from_fn(|j| y[j] - baseline[i][j]));
        }
        let forest = fit(&x, &residuals)?;
        Ok(Self {
            clubs,
            centers,
            baseline,
            low,
            high,
            forest,
        })
    }
    fn predict(&self, params: &Value) -> Result<Value> {
        let mut outputs = json!({});
        for (id, r) in params.as_object().ok_or("expected settings")? {
            let (x, i) = design(r, &self.clubs, &self.centers)?;
            let y = std::array::from_fn(|j| {
                (self.baseline[i][j] + self.forest.mean(j, &x)).clamp(self.low[j], self.high[j])
            });
            outputs[id] = json!({"club":r["club"],"teeMM":r["teeMM"],"values":values(y)});
        }
        Ok(outputs)
    }
}
pub fn replay(root: &Path) -> Result<Value> {
    Control::open(&root.join("control"))?.predict(&rtx::settings(root, "test")?)
}
pub fn refit(root: &Path) -> Result<Value> {
    let control = Control::fit(
        &rtx::labels(root, "train")?,
        &rtx::settings(root, "train")?,
        Forest::fit,
    )?;
    control.predict(&rtx::settings(root, "test")?)
}
fn paired(truth: &Truth, control: &Value, rgb: &[Value], views: &[&str]) -> Result<Value> {
    let records = control.as_object().ok_or("missing control outputs")?;
    if records.len() != truth.len()
        || truth.iter().any(|(id, r)| {
            control[id]["club"] != r["club"]
                || control[id]["teeMM"] != r["teeMM"]
                || !keys(&control[id]["values"], &FIELDS)
        })
    {
        return Err("control predictions differ from test roster or fields".into());
    }
    let mut rows = rgb.to_vec();
    for r in &mut rows {
        r["baseline"] = control[text(&r["event_id"])?]["values"].clone();
    }
    let mut report = summarize(truth, &rows, views)?;
    report["measurement"]["baseline"] = json!("club-tee-forest");
    report["comparison"]=json!(concat!("Per-camera errors on common strike reads. Positive MAE gain favors RGB plus settings over ",
        "the shared club and tee control. Paired 95% intervals use 2000 family resamples. ",
        "Overall and by_club are descriptive counts with repeated camera views of the same swings."));
    Ok(report)
}
pub fn score(root: &Path) -> Result<Value> {
    let control = root.join("control");
    let rgb = root.join("metrics");
    Control::open(&control)?;
    verify_models(&rgb)?;
    for dir in [&control, &rgb] {
        let receipt = load(&dir.join("receipt.json"))?;
        for k in ["training.json", "predictions.json"] {
            if digest(&dir.join(k))? != receipt[k] {
                return Err("changed frozen control or RGB predictions".into());
            }
        }
    }
    let original = load(&rgb.join("scores.json"))?;
    let result = paired(
        &rtx::labels(root, "test")?,
        &load(&control.join("predictions.json"))?,
        list(&load(&rgb.join("predictions.json"))?)?,
        &VIEWS,
    )?;
    if original["measurement"]["roster_sha256"] != result["measurement"]["roster_sha256"] {
        return Err("RGB and control comparisons have different rosters".into());
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn strike(c: &str, gap: usize) -> Value {
        json!({"kind":"strike","family":format!("{c}/{gap}"),"club":c,"teeMM":gap,
            "event":{"launch":{"speed":100+gap,"loft":15,"direction":0,"spin":5000,"axis":1},
            "delivery":{"club":c,"clubSpeed":80,"path":1,"attack":-2,"face":0,"dynamicLoft":20,"side":1,"height":-5},
            "carry":137,"offline":-4}})
    }
    #[test]
    fn club_and_integer_clearance_only() -> Result<()> {
        let clubs = ["PW".into(), "Driver".into()];
        let input = json!({"club":"Driver","teeMM":17});
        assert_eq!(design(&input, &clubs, &[4., 18.])?, ([17., -1.], 1));
        assert_eq!(
            design(&json!({"club":"PW","teeMM":17}), &clubs, &[4., 18.])?,
            ([17., 13.], 0)
        );
        for (k, v) in [
            ("teeMM", json!(103)),
            ("teeMM", json!(17.5)),
            ("club", json!("3W")),
            ("kind", json!("strike")),
            ("frame", json!(18)),
        ] {
            let mut r = input.clone();
            r[k] = v;
            assert!(design(&r, &clubs, &[4., 18.]).is_err());
        }
        Ok(())
    }
    #[test]
    fn controls_never_enter_the_training_targets() -> Result<()> {
        let mut train = Truth::new();
        for i in 0..39 {
            for j in 0..20 {
                train.insert(format!("{i}-{j}"), strike(&i.to_string(), j));
            }
        }
        train.insert("extra".into(), json!({"club":"0","teeMM":7,"kind":"whiff"}));
        let mut params = json!({});
        for (k, r) in &train {
            params[k] = json!({"club":r["club"],"teeMM":r["teeMM"]});
        }
        let model = Control::fit(&train, &params, |x, y| {
            assert_eq!((x.len(), y.len()), (780, 780));
            assert_eq!(y[0][0], -9.5);
            Ok(Forest {
                roots: vec![vec![0]; 14],
                value: vec![0.],
                ..Default::default()
            })
        })?;
        let r = model.predict(&json!({"p":params["0-0"],"q":params["0-0"]}))?;
        assert_eq!(r["p"], r["q"]);
        assert_eq!(r["p"]["values"]["ball_mph"], 109.5);
        Ok(())
    }
    #[test]
    fn compare_on_common_strikes() -> Result<()> {
        let truth = Truth::from([("a".into(), strike("PW", 2)), ("b".into(), strike("PW", 6))]);
        let estimates = values(targets(&truth["a"])?);
        let mut control = json!({});
        let mut rgb = vec![];
        let views = ["behind", "lead"];
        for (k, r) in &truth {
            control[k] = json!({"club":"PW","teeMM":r["teeMM"],"values":estimates});
            for v in views {
                let mut row = json!({"event_id":k,"view":v,"club":"PW","values":estimates});
                row["values"]["ball_mph"] = json!(103);
                if k == "b" && v == "lead" {
                    row["values"] = Value::Null;
                }
                rgb.push(row);
            }
        }
        let out = paired(&truth, &control, &rgb, &views)?;
        assert_eq!(out["measurement"]["baseline"], "club-tee-forest");
        for (view, n, x, y) in [("behind", 2, 2., 2.), ("lead", 1, 1., 0.)] {
            let p = &out["by_view"][view]["metrics"]["ball_mph"];
            assert_eq!(p["n"], n);
            assert_eq!(p["mae"], x);
            assert_eq!(p["baseline_mae"], y);
        }
        control["a"]["teeMM"] = json!(100);
        assert!(paired(&truth, &control, &rgb, &views).is_err());
        Ok(())
    }
    #[test]
    fn archived_control() -> Result<()> {
        let Some(dir) = std::env::var_os("LEAD_RTX_METRICS") else {
            return Ok(());
        };
        let root = Path::new(&dir);
        let predictions = replay(root)?;
        let report = score(root)?;
        crate::venue::camera_study::compare(
            &predictions,
            &load(&root.join("control/predictions.json"))?,
            "control",
        )?;
        crate::venue::camera_study::compare(
            &report,
            &load(&root.join("control/scores.json"))?,
            "control.scores",
        )?;
        Ok(())
    }
}

//! Frozen shared-impact regression. Keep release-era measurements separate
//! from their reference labels, including whiffs with false triggers.
use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
type Output = [f64; 9];
const MISSING: f64 = f64::NAN;
const FIELDS_OUT: [&str; 9] = [
    "speed_mph",
    "path_deg",
    "attack_deg",
    "face_deg",
    "loft_deg",
    "lateral_mm",
    "height_mm",
    "rpm",
    "axis_deg",
];
#[derive(Clone)]
struct Attempt {
    club: usize,
    inputs: [f64; 10],
    speed_error: f64,
    spin: [f64; 2],
    reference: Option<Output>,
}
impl Attempt {
    fn launch(&self) -> bool {
        self.inputs[..3].iter().all(|v| v.is_finite())
    }
    fn baseline(&self) -> Output {
        let mut v = [MISSING; 9];
        v[..7].copy_from_slice(&self.inputs[3..]);
        v[7..].copy_from_slice(&self.spin);
        v
    }
    fn case(&self, view: usize, version: u8) -> Option<Case> {
        if !self.launch() {
            return None;
        }
        let mut values = self.inputs;
        // The old Trail archive lacks the two required angle uncertainties.
        if view == 1 {
            values[4..6].fill(MISSING);
        }
        let mut sigma = [MISSING; 10];
        sigma[3] = self.speed_error;
        let source = std::array::from_fn(|i| {
            if !values[i].is_finite() {
                "missing"
            } else if i < 3 {
                "tracked"
            } else {
                "estimated"
            }
        });
        let mut case = Case {
            view,
            club: self.club,
            values,
            sigma,
            source,
            weights: [MISSING; 10],
            quality: None,
        };
        if version == 2 {
            case.weights = case.confidence();
        }
        Some(case)
    }
}
type Row = BTreeMap<String, String>;
fn close(row: &Row) -> Result<Attempt> {
    let get = |prefix: &str, name: &str| -> Result<f64> {
        let text = row
            .get(&format!("{prefix}_{name}"))
            .ok_or("missing close column")?;
        if text.is_empty() {
            Ok(MISSING)
        } else {
            Ok(text.parse()?)
        }
    };
    let output = |p: &str| -> Result<Output> {
        Ok([
            get(p, "club_mph")?,
            get(p, "path_deg")?,
            MISSING,
            get(p, "face_deg")?,
            get(p, "loft_deg")?,
            get(p, "lateral_mm")?,
            get(p, "height_mm")?,
            get(p, "spin_rpm")?,
            get(p, "axis_deg")?,
        ])
    };
    let club = match row.get("club").map(String::as_str) {
        Some("Driver") => 1,
        Some("7i") => 0,
        _ => return Err("unknown close club".into()),
    };
    let values = output("read")?;
    let mut inputs = [MISSING; 10];
    inputs[..3].copy_from_slice(&[
        get("read", "ball_mph")?,
        get("read", "elevation_deg")?,
        get("read", "azimuth_deg")?,
    ]);
    inputs[3..].copy_from_slice(&values[..7]);
    let reference = match row.get("whiff").map(String::as_str) {
        Some("0") => Some(output("truth")?),
        Some("1") => None,
        _ => return Err("invalid whiff".into()),
    };
    Ok(Attempt {
        club,
        inputs,
        speed_error: MISSING,
        spin: [values[7], values[8]],
        reference,
    })
}
fn trail(club: &str, view: &Value, truth: &Value) -> Result<Attempt> {
    let mut inputs = [MISSING; 10];
    for (i, key) in FIELDS[..3].iter().enumerate() {
        inputs[i] = view["launch"][key].as_f64().unwrap_or(MISSING);
    }
    let mut speed_error = MISSING;
    if let Some(r) = view.get("club").filter(|v| v.is_object()) {
        let [speed, path, attack, error, count] =
            ["speed", "path", "attack", "speedError", "count"]
                .map(|key| r[key].as_f64().unwrap_or(MISSING));
        if (5.0..=12.).contains(&count)
            && (3.0..=117.).contains(&speed)
            && (speed >= 18. || count >= 8. && error <= 3.)
            && error > 0.
            && error <= 8.0f64.min(speed / 4.)
            && path.abs() <= 19.
            && (-10.0..=7.).contains(&attack)
        {
            inputs[3..6].copy_from_slice(&[speed, path, attack]);
            speed_error = error;
        }
    }
    let spin = ["rpm", "axisDegrees"].map(|k| view["spin"][k].as_f64().unwrap_or(MISSING));
    let reference = if truth["miss"].as_bool().ok_or("missing whiff flag")? {
        None
    } else {
        let mut v = [MISSING; 9];
        for (i, key) in ["speed", "path", "attack", "face", "loft", "side", "height"]
            .iter()
            .enumerate()
        {
            v[i] = truth[key].as_f64().ok_or("invalid trail reference")?;
        }
        v[7] = truth["shot"][3].as_f64().ok_or("missing spin label")?;
        v[8] = truth["shot"][4].as_f64().ok_or("missing axis label")?;
        Some(v)
    };
    Ok(Attempt {
        club: usize::from(club == "Driver"),
        inputs,
        speed_error,
        spin,
        reference,
    })
}
fn archives() -> Result<Vec<(&'static str, usize, Vec<Attempt>)>> {
    let mut rows = Vec::new();
    for (i, r) in csv::Reader::from_path(root().join("examples/trail-impact/trials.csv"))?
        .deserialize::<Row>()
        .enumerate()
    {
        let row = r?;
        if row.get("index").and_then(|s| s.parse::<usize>().ok()) != Some(208 + i) {
            return Err("incomplete or reordered close Trail panel".into());
        }
        rows.push(close(&row)?);
    }
    if rows.len() != 312 {
        return Err("incomplete close Trail panel".into());
    }
    let mut panels = vec![("close", 3, rows)];
    for (name, file, repeat) in [
        ("trail_grid_proxy", "rows", false),
        ("trail_repeat_proxy", "repeat-rows", true),
    ] {
        let panel = crate::replay::panel(file)?;
        let attempts = crate::replay::archive(&panel, repeat)?
            .into_iter()
            .map(|(club, v, t)| trail(club, v, t))
            .collect::<Result<Vec<_>>>()?;
        panels.push((name, 1, attempts));
    }
    Ok(panels)
}
fn infer(
    rows: &[Attempt],
    view: usize,
    version: u8,
    predict: impl FnOnce(&[Case]) -> Result<Vec<Output>>,
) -> Result<Vec<Output>> {
    let cases: Vec<_> = rows.iter().filter_map(|r| r.case(view, version)).collect();
    if cases.is_empty() {
        return Ok(vec![[MISSING; 9]; rows.len()]);
    }
    let predictions = predict(&cases)?;
    if predictions.len() != cases.len() || predictions.iter().flatten().any(|x| x.is_infinite()) {
        return Err("expected nine finite or missing outputs per launch".into());
    }
    let mut results = predictions.into_iter();
    Ok(rows
        .iter()
        .map(|row| {
            if row.launch() {
                results.next().unwrap()
            } else {
                [MISSING; 9]
            }
        })
        .collect())
}
fn rate(n: usize, total: usize) -> Option<f64> {
    (total > 0).then(|| n as f64 / total as f64)
}
#[derive(Default)]
struct Errors {
    n: usize,
    errors: Output,
    passes: usize,
    whiff_returns: usize,
}
impl Errors {
    fn record(
        &mut self,
        truth: Output,
        estimate: Output,
        columns: &[usize],
        limits: Option<[f64; 2]>,
    ) {
        let mut pass = true;
        for (i, &column) in columns.iter().enumerate() {
            let d = estimate[column] - truth[column];
            let e = if column == 8 {
                (d + 180.).rem_euclid(360.) - 180.
            } else {
                d
            }
            .abs();
            self.errors[column] += e;
            if let Some(limits) = limits {
                pass &= e <= limits[i];
            }
        }
        self.n += 1;
        self.passes += usize::from(pass);
    }
    fn report(&self, columns: &[usize], limits: bool, total: Option<(usize, usize)>) -> Value {
        let mut report = json!({"mae":{}});
        for &i in columns {
            report["mae"][FIELDS_OUT[i]] =
                json!((self.n > 0).then(|| self.errors[i] / self.n as f64));
        }
        if limits {
            report["passes"] = json!(self.passes);
            report["pass_rate_on_reads"] = json!(rate(self.passes, self.n));
        }
        if let Some((strikes, whiffs)) = total {
            report["reads"] = json!(self.n);
            report["no_reads"] = json!(strikes - self.n);
            report["return_rate"] = json!(rate(self.n, strikes));
            report["whiff_returns"] = json!(self.whiff_returns);
            report["whiff_return_rate"] = json!(rate(self.whiff_returns, whiffs));
            if limits {
                report["pass_rate"] = json!(rate(self.passes, strikes));
            }
        }
        report
    }
}
fn metrics(
    rows: &[Attempt],
    outputs: &[Output],
    columns: &[usize],
    limits: Option<[f64; 2]>,
    include: impl Fn(&Attempt) -> bool,
) -> Value {
    let mut all = [Errors::default(), Errors::default()];
    let mut common = [Errors::default(), Errors::default()];
    let mut strikes = 0;
    let mut whiffs = 0;
    let valid = |v: &Output| columns.iter().all(|&i| v[i].is_finite());
    for (r, candidate) in rows.iter().zip(outputs) {
        if !include(r) {
            continue;
        }
        let pred = [r.baseline(), *candidate];
        let Some(truth) = r.reference else {
            whiffs += 1;
            for (stat, p) in all.iter_mut().zip(pred) {
                stat.whiff_returns += usize::from(valid(&p));
            }
            continue;
        };
        if !valid(&truth) {
            continue;
        }
        strikes += 1;
        let matched = pred.iter().all(valid);
        for i in 0..2 {
            if valid(&pred[i]) {
                all[i].record(truth, pred[i], columns, limits);
            }
            if matched {
                common[i].record(truth, pred[i], columns, limits);
            }
        }
    }
    let mut result = json!({"strikes":strikes,"whiffs":whiffs,"common":{"reads":common[0].n,"return_rate":rate(common[0].n,strikes)}});
    for (i, name) in ["baseline", "candidate"].iter().enumerate() {
        result[*name] = all[i].report(columns, limits.is_some(), Some((strikes, whiffs)));
        result["common"][*name] = common[i].report(columns, limits.is_some(), None);
    }
    result
}
fn score(rows: &[Attempt], predicted: &[Output]) -> Value {
    let count = |p: fn(&Attempt) -> bool| rows.iter().filter(|r| p(r)).count();
    let spin = Some([300., 5.]);
    let mut report = json!({
        "attempts":rows.len(),
        "whiffs_with_launch":count(|r|r.reference.is_none() && r.launch()),
        "strike_inputs":{"missing_launch":count(|r|r.reference.is_some()&&!r.launch()),
          "launch_only":count(|r|r.reference.is_some()&&r.launch()&&!r.inputs[3].is_finite()),
          "with_club":count(|r|r.reference.is_some()&&r.launch()&&r.inputs[3].is_finite())},
        "spin":metrics(rows,predicted,&[7,8],spin,|_|true),
        "spin_by_club":{},
        "spin_launch_only":metrics(rows,predicted,&[7,8],spin,|r|r.launch()&&!r.inputs[3].is_finite()),
        "contact":metrics(rows,predicted,&[5,6],Some([5.,5.]),|_|true),
        "delivery":{}
    });
    for r in rows {
        let club = CLUBS[r.club];
        if report["spin_by_club"].get(club).is_none() {
            report["spin_by_club"][club] =
                metrics(rows, predicted, &[7, 8], spin, |v| v.club == r.club);
        }
    }
    for (i, &key) in FIELDS_OUT[..7].iter().enumerate() {
        if rows
            .iter()
            .any(|r| r.reference.is_some_and(|v| v[i].is_finite()))
        {
            report["delivery"][key] = metrics(rows, predicted, &[i], None, |_| true);
        }
    }
    report
}
pub fn report(model: &Path) -> Result<Value> {
    let bytes = fs::read(model)?;
    let v = data::decode(&bytes)?;
    schema::shared(&v)?;
    let net: Net = serde_json::from_value(v.clone())?;
    let tools = swift::Tools::compile(&["SharedContact"])?;
    let mut panels = json!({});
    for (name, view, rows) in archives()? {
        let predicted = infer(&rows, view, net.version, |cases| {
            let inputs: Vec<_> = cases.iter().map(|c| c.delivery(&net)).collect();
            let deliveries: Vec<_> = cases
                .iter()
                .zip(&inputs)
                .map(|(c, d)| (c.club, d.as_ref().map_or([MISSING; 7], |d| d.1)))
                .collect();
            let contact = tools.forward(&deliveries)?;
            Ok(cases
                .iter()
                .zip(inputs)
                .zip(contact)
                .map(|((c, x), ball)| {
                    x.and_then(|(v, h)| c.predict(&net, v, h, ball))
                        .unwrap_or([MISSING; 9])
                })
                .collect())
        })?;
        panels[name] = score(&rows, &predicted);
    }
    Ok(json!({
        "model_id":v["modelID"],"model_sha256":format!("{:x}",Sha256::digest(&bytes)),
        "scope":"Synthetic archived measurements with fixed launch. Image detection and device accuracy are outside this check.",
        "denominators":"Return and pass rates include every eligible strike. Whiff rates include all whiffs. Errors use returned readings and common rows use paired readings.",
        "joint_limits":{"spin":{"rpm":300,"axis_deg":5},"contact_mm_per_axis":5},
        "close":"Calibrated Driver and 7 iron estimates. Individual uncertainties and attack are absent.",
        "trail":"The grid and repeat contain nine and three correlated views per swing. Only launch and reliable club speed with its predicted error enter this proxy. Archived spin is the launch prior.",
        "panels":panels
    }))
}
#[cfg(test)]
mod tests;

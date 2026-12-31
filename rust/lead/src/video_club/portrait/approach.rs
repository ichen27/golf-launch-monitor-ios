//! Original five-frame approach regressor. Keep whiffs in the coverage
//! denominator and exclude them from the strike fit.
use super::*;
use crate::impact::contact::forest::{ForestSpec, Regression};
type Input = [f64; 28];
pub type Records = BTreeMap<String, Option<Input>>;
pub fn features(meta: &Value, trace: &Value) -> Result<Input> {
    let d = diameter(meta)?;
    let address = point(&meta["address"])?;
    let pts = trace_points(trace)?.map(|p| (p - address) / d);
    let coeff = quadratic([-6., -5., -4., -3., -2.], pts)?;
    let m: [[f64; 3]; 3] = parse(&meta["matrix"])?;
    let mut out = vec![d];
    out.extend(vector(&meta["eye"])?.to_array());
    out.extend([m[0][0], m[1][0], m[2][0], m[2][1], m[2][2]]);
    for p in pts.into_iter().chain(coeff) {
        out.extend(p.to_array());
    }
    out.extend([
        coeff[0].length(),
        coeff[1].length(),
        number(&trace["rmsPixels"])?,
    ]);
    out.try_into()
        .map_err(|_| "invalid approach features".into())
}
pub fn extract(inputs: &Path, binary: &Path) -> Result<Records> {
    let mut native = replay::Native::open(binary, None)?;
    let mut records = Records::new();
    for key in data::input_ids(inputs)? {
        let (meta, pixels) = crate::portrait::read_window(&inputs.join(format!("{key}.json")))?;
        if meta["mode"] != "portrait" || meta["station"] != "trailArm" {
            return Err("expected upright camera bursts".into());
        }
        let trace = native.measure(&meta, &pixels[..5 * 192 * 464], true)?;
        records.insert(
            key,
            (!trace.is_null())
                .then(|| features(&meta, &trace))
                .transpose()?,
        );
    }
    native.finish()?;
    Ok(records)
}
pub struct Qualified {
    pub input: Vec<Input>,
    pub target: Vec<[f64; 3]>,
    pub counts: Value,
}
pub fn join(records: &Records, answers: &Path, seen: &mut BTreeSet<String>) -> Result<Qualified> {
    if records.is_empty() || !keys(answers, "json")?.iter().eq(records.keys()) {
        return Err("unmatched approach windows and reference files".into());
    }
    let mut families = BTreeSet::new();
    let mut input = vec![];
    let mut target = vec![];
    let (mut strikes, mut whiffs, mut traces) = (0usize, 0usize, 0usize);
    for (id, row) in records {
        let a = read(&answers.join(format!("{id}.json")))?;
        let family = text(&a["family"])?;
        if family.is_empty() || seen.contains(family) {
            return Err("overlapping event families across splits".into());
        }
        families.insert(family.to_owned());
        if miss(&a)? {
            whiffs += 1;
            traces += usize::from(row.is_some());
        } else {
            strikes += 1;
            if let Some(x) = row {
                input.push(*x);
                let v = &a["values"];
                target.push([number(&v[3])?, number(&v[5])?, number(&v[7])?]);
            }
        }
    }
    seen.extend(families);
    let counts =
        json!({"strikes":strikes,"whiffs":whiffs,"whiff_traces":traces,"qualified":input.len()});
    Ok(Qualified {
        input,
        target,
        counts,
    })
}
pub fn evaluate_archived(folder: &Path, binary: &Path) -> Result<Value> {
    let mut seen = BTreeSet::new();
    let mut report = json!({});
    let mut model: Option<Regression<3>> = None;
    for split in ["train", "dev", "test"] {
        let root = folder.join(split);
        let records = extract(&root.join("inputs"), binary)?;
        let Qualified {
            input,
            target,
            mut counts,
        } = join(&records, &root.join("answers"), &mut seen)?;
        if let Some(net) = &model {
            if !input.is_empty() {
                let mut total = [0.; 3];
                for (x, truth) in input.iter().zip(&target) {
                    let y = net.predict(x)?;
                    for i in 0..3 {
                        total[i] += (truth[i] - y[i]).abs()
                    }
                }
                for (key, sum) in ["speed_mph", "path_deg", "attack_deg"]
                    .into_iter()
                    .zip(total)
                {
                    counts["mae"][key] = json!(sum / input.len() as f64);
                }
            }
        } else {
            if input.len() < 20 {
                return Err("too few usable training records".into());
            }
            let spec = ForestSpec {
                size: 125,
                seed: 22,
                leaf_size: 4,
                depth: input.len(),
                candidates: 28,
            };
            model = Some(spec.fit(&input, &target)?);
        }
        report[split] = counts;
    }
    Ok(report)
}

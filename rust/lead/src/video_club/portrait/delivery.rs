//! Five calibrated upright rays to club delivery. Missing reference fields
//! remain unscored, including on valid phone reads.
use super::*;
use serde::{Deserialize, Serialize};
pub type Input = [f64; 25];
pub type Output = [f64; 7];
pub type Reference = [Option<f64>; 7];
pub fn features(m: &Value, trace: &Value) -> Result<Input> {
    let rot = M::from_cols_array_2d(&parse(&m["matrix"])?);
    let eye = vector(&m["eye"])?;
    let points = trace_points(trace)?;
    let focal = number(&m["focal"])?;
    let scan = number(&m["scan"])?;
    let tee = number(&m["teeMM"])?;
    if !(rot * rot.transpose()).abs_diff_eq(M::IDENTITY, 1e-5)
        || focal <= 0.
        || focal >= 1e5
        || !(0.0..=0.01).contains(&scan)
        || !(0.0..=102.).contains(&tee)
    {
        return Err("expected a calibrated upright five-point trace".into());
    }
    let offset = point(&m["offset"])?;
    let address = point(&m["address"])?;
    let ray = |local: P| -> Result<V> {
        let p = local + offset;
        if !(0.0..464.).contains(&local.x)
            || !(0.0..256.).contains(&local.y)
            || !(0.0..540.).contains(&p.x)
            || !(0.0..960.).contains(&p.y)
        {
            return Err("point outside upright image".into());
        }
        Ok(rot * V::new((p.x - 269.5) / focal, (479.5 - p.y) / focal, 1.))
    };
    let view = unit(ray(address)?)?;
    let r = V::Z.cross(view);
    let distance = eye.distance(V::new(0., 0., tee / 1000. + 0.021335));
    if r.length() < 1e-5 || distance <= 0.1 || distance >= 10. {
        return Err("invalid camera projection".into());
    }
    let right = r.normalize();
    let up = view.cross(right);
    let mut xy = [P::ZERO; 5];
    let mut time = [0.; 5];
    for (i, p) in points.into_iter().enumerate() {
        let v = ray(p)?;
        let depth = view.dot(v);
        if depth <= 0.2 {
            return Err("invalid camera depth".into());
        }
        xy[i] = distance * P::new(right.dot(v), up.dot(v)) / depth;
        time[i] = i as f64 - 2. - 240. * scan * (p.x - points[2].x) / 540.;
        if i > 0 && time[i] <= time[i - 1] {
            return Err("reversed sample timing".into());
        }
    }
    let c = quadratic(time, xy)?;
    let residual = xy
        .iter()
        .zip(time)
        .map(|(&p, t)| (p - (t * t * c[0] + t * c[1] + c[2])).length_squared())
        .sum::<f64>()
        .sqrt();
    let mut out = vec![distance, view.x, view.y, view.z, tee];
    for p in c {
        out.extend(p.to_array())
    }
    out.extend(c.map(|v| v.length()));
    out.push(residual);
    for p in xy {
        out.extend(p.to_array())
    }
    out.try_into()
        .map_err(|_| "invalid delivery features".into())
}
type Tracks = BTreeMap<String, Option<Input>>;
pub fn tracks(path: &Path) -> Result<Tracks> {
    rows(path)?
        .into_iter()
        .map(|(key, row)| {
            Ok((
                key,
                (!row["learned"].is_null())
                    .then(|| features(&row["m"], &row["learned"]))
                    .transpose()?,
            ))
        })
        .collect()
}
pub fn labels(folder: &Path, points: &Tracks, seen: &mut BTreeSet<String>) -> Result<Rows> {
    if !keys(folder, "json")?.iter().eq(points.keys()) {
        return Err("unmatched synthetic references".into());
    }
    let mut labels = Rows::new();
    let mut families = BTreeSet::new();
    for id in points.keys() {
        let item = read(&folder.join(format!("{id}.json")))?;
        let family = text(&item["family"])?;
        if family.is_empty() || seen.contains(family) {
            return Err("missing family or overlap across splits".into());
        }
        families.insert(family.to_string());
        let y: Option<Output> = parse(&item["delivery"])?;
        if miss(&item)? != y.is_none() {
            return Err("invalid delivery reference".into());
        }
        labels.insert(id.clone(), item);
    }
    seen.extend(families);
    Ok(labels)
}
fn examples(root: &Path, split: &str, seen: &mut BTreeSet<String>) -> Result<Vec<(Input, Output)>> {
    let pts = tracks(&root.join(format!("{split}.jsonl")))?;
    let answers = labels(
        &root.join("extended").join(split).join("answers"),
        &pts,
        seen,
    )?;
    let mut pairs = vec![];
    for (id, x) in pts {
        if let (Some(x), Some(y)) = (x, parse::<Option<Output>>(&answers[&id]["delivery"])?) {
            pairs.push((x, y));
        }
    }
    if pairs.len() < 20 {
        return Err("insufficient qualified strikes".into());
    }
    Ok(pairs)
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Network {
    pub weights: Vec<Vec<Vec<f64>>>,
    pub biases: Vec<Vec<f64>>,
    pub input_mean: Input,
    pub input_scale: Input,
    pub output_mean: Output,
    pub output_scale: Output,
}
impl Network {
    pub fn predict(&self, x: &Input) -> Result<Output> {
        if self.weights.len() != 3
            || self.biases.len() != 3
            || self
                .input_scale
                .iter()
                .chain(&self.output_scale)
                .any(|v| *v <= 0.)
        {
            return Err("invalid delivery network".into());
        }
        let mut z: Vec<f64> = (0..25)
            .map(|i| (x[i] - self.input_mean[i]) / self.input_scale[i])
            .collect();
        for (i, (w, b)) in self.weights.iter().zip(&self.biases).enumerate() {
            if w.len() != z.len() || b.is_empty() || w.iter().any(|row| row.len() != b.len()) {
                return Err("delivery layer shape mismatch".into());
            }
            let mut next = b.clone();
            for (&x, row) in z.iter().zip(w) {
                for (y, &a) in next.iter_mut().zip(row) {
                    *y += x * a
                }
            }
            if !next.iter().all(|x| x.is_finite()) {
                return Err("nonfinite delivery".into());
            }
            if i < 2 {
                for v in &mut next {
                    *v = v.max(0.);
                }
            }
            z = next;
        }
        if z.len() != 7 {
            return Err("expected seven outputs".into());
        }
        Ok(std::array::from_fn(|i| {
            z[i] * self.output_scale[i] + self.output_mean[i]
        }))
    }
}
pub fn errors(truth: &[Reference], methods: &[(&str, Vec<Output>)]) -> Result<Value> {
    if truth.iter().flatten().flatten().any(|v| !v.is_finite()) {
        return Err("invalid delivery reference".into());
    }
    let labels: [usize; 7] =
        std::array::from_fn(|j| truth.iter().filter(|t| t[j].is_some()).count());
    let mut out = json!({"reads":truth.len(),"labels":labels});
    for (name, pred) in methods {
        if pred.len() != truth.len() || pred.iter().flatten().any(|v| !v.is_finite()) {
            return Err("invalid delivery prediction".into());
        }
        let metrics: [Option<f64>; 7] = std::array::from_fn(|j| {
            (labels[j] > 0).then(|| {
                truth
                    .iter()
                    .zip(pred)
                    .filter_map(|(r, y)| r[j].map(|x| (y[j] - x).abs()))
                    .sum::<f64>()
                    / labels[j] as f64
            })
        });
        out[*name] = json!(metrics);
    }
    Ok(out)
}
pub fn synthetic(root: &Path, net: &Network, info: &Value) -> Result<Value> {
    let pts = tracks(&root.join("test.jsonl"))?;
    // Freeze all test estimates before consulting any reference label.
    let mut pred = BTreeMap::new();
    for (k, x) in &pts {
        if let Some(x) = x {
            pred.insert(k, net.predict(x)?);
        }
    }
    let truth = labels(
        &root.join("extended/test/answers"),
        &pts,
        &mut parse(&info["families"])?,
    )?;
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let (mut whiffs, mut tracks) = (0, 0);
    for (k, row) in &truth {
        let group = groups.entry(text(&row["view"])?.to_string()).or_default();
        if miss(row)? {
            whiffs += 1;
            tracks += i32::from(pred.contains_key(k));
        } else {
            group.push(k.clone());
        }
    }
    let mut out = json!({"whiffs":whiffs,"whiffTracks":tracks});
    let median: Output = parse(&info["median"])?;
    for (view, ids) in groups {
        let mut y = vec![];
        let mut x = vec![];
        for k in &ids {
            if let Some(p) = pred.get(k) {
                y.push(parse(&truth[k]["delivery"])?);
                x.push(*p);
            }
        }
        out[&view] = errors(&y, &[("learned", x), ("median", vec![median; y.len()])])?;
        out[&view]["attempts"] = json!(ids.len());
    }
    Ok(out)
}
#[derive(Clone, Copy)]
pub struct Phone<'a> {
    pub traces: &'a Path,
    pub answers: &'a Path,
    pub current: &'a Path,
    pub centers: &'a Path,
    pub controls: &'a Path,
    pub alternate: Option<&'a Path>,
}
type Predictions = BTreeMap<String, Output>;
pub fn field(net: &Network, files: Phone<'_>) -> Result<Value> {
    let data = rows(files.traces)?;
    let apply = |table: &Rows, method: &str, skip: &Predictions| -> Result<Predictions> {
        let mut result = Predictions::new();
        for (k, row) in table {
            if !skip.contains_key(k) && !row[method].is_null() {
                result.insert(k.clone(), net.predict(&features(&row["m"], &row[method])?)?);
            }
        }
        Ok(result)
    };
    let predicted = apply(&data, "learned", &Predictions::new())?;
    let mut combined = apply(&data, "legacy", &predicted)?;
    combined.extend(predicted.clone());
    let mut other = Predictions::new();
    if let Some(path) = files.alternate {
        let alt = rows(path)?;
        if !alt.keys().eq(data.keys()) || alt.iter().any(|(k, row)| row["m"] != data[k]["m"]) {
            return Err("comparison must use identical clips and cameras".into());
        }
        other = apply(&alt, "learned", &Predictions::new())?;
    }
    let original = rows(files.current)?;
    let manual = score::annotations(files.centers)?;
    let shots = read(files.answers)?;
    let attempts = list(&shots["shots"])?;
    let mut truth = BTreeMap::new();
    for shot in attempts {
        if shot["clip"].is_null() {
            continue;
        }
        let id = format!("{:02}-0", index(&shot["clip"])?);
        let mut y = [None; 7];
        for (label, name) in y.iter_mut().zip(DELIVERY) {
            *label = parse(shot["ref"].get(name).ok_or("missing delivery field")?)?;
        }
        if truth.insert(id, y).is_some() {
            return Err("repeated reference clip".into());
        }
    }
    let extra = score::controls(files.controls)?;
    if !truth.keys().eq(original.keys())
        || !truth.keys().eq(manual.keys())
        || extra.len() + truth.len() != data.len()
        || data
            .keys()
            .any(|k| truth.contains_key(k) == extra.contains(k))
    {
        return Err("unmatched phone predictions, references or controls".into());
    }
    let mut annotated = Predictions::new();
    let mut current = Predictions::new();
    for (k, pts) in manual {
        let trace = json!({"points":pts.map(|p|json!({"x":p.x,"y":p.y}))});
        annotated.insert(k.clone(), net.predict(&features(&data[&k]["m"], &trace)?)?);
        let values = list(&original[&k]["values"])?;
        current.insert(
            k,
            parse(&json!(values
                .get(3..10)
                .ok_or("missing baseline values")?))?,
        );
    }
    let compare = |methods: &[(&str, &Predictions)]| -> Result<Value> {
        let mut all = vec![("current", &current), ("annotated", &annotated)];
        all.extend_from_slice(methods);
        let ids: Vec<_> = truth
            .keys()
            .filter(|k| all.iter().all(|(_, pred)| pred.contains_key(*k)))
            .collect();
        let targets: Vec<_> = ids.iter().map(|k| truth[*k]).collect();
        let outputs: Vec<_> = all
            .into_iter()
            .map(|(name, m)| (name, ids.iter().map(|k| m[*k]).collect()))
            .collect();
        errors(&targets, &outputs)
    };
    let mut out = json!({"attempts":attempts.len(),"missingClip":attempts.len()-truth.len(),"controls":extra.len(),
        "controlTracks":extra.iter().filter(|k|predicted.contains_key(*k)).count(),
        "combinedControlTracks":extra.iter().filter(|k|combined.contains_key(*k)).count(),
        "combined":compare(&[("learnedFirst",&combined)])?,"matched":compare(&[])?, "paired":compare(&[("learned",&predicted)])?});
    if files.alternate.is_some() {
        out["shared"] = compare(&[("learned", &predicted), ("alternate", &other)])?;
    }
    Ok(out)
}
pub fn score(root: &Path, dir: &Path, phone: Option<Phone<'_>>) -> Result<Value> {
    let info = read(&dir.join("fit.json"))?;
    let file = dir.join("ClubDelivery.json");
    if info["sha256"] != rig::pose::digest(&file)? || info["fields"] != json!(DELIVERY) {
        return Err("changed delivery model or output order".into());
    }
    let net: Network = parse(&read(&file)?)?;
    let mut out = json!({"fields":DELIVERY,"synthetic":synthetic(root,&net,&info)?});
    if let Some(files) = phone {
        out["phone"] = field(&net, files)?
    }
    Ok(out)
}
mod train;
pub use train::fit_archived;

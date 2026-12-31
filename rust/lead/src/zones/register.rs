//! Penalized binary classifier. Only training sees labels. Development
//! selects a threshold with a threefold cost for false positives.
use super::*;
use crate::impact::kernel::solve;
pub struct Model {
    mean: Vector,
    scale: Vector,
    weights: [f64; 42],
    threshold: f64,
}
impl Model {
    pub fn load(path: &Path) -> Result<Self> {
        let mut input = Reader::open(path)?;
        let mut read = |key: &str| input.floats(key);
        let model = Self {
            mean: read("mean")?
                .try_into()
                .map_err(|_| "invalid registration means")?,
            scale: read("scale")?
                .try_into()
                .map_err(|_| "invalid registration scales")?,
            weights: read("weights")?
                .try_into()
                .map_err(|_| "invalid registration coefficients")?,
            threshold: if input.contains("threshold") {
                input.scalar("threshold")?
            } else {
                0.5
            },
        };
        if model.scale.iter().any(|s| !s.is_finite() || *s <= 0.)
            || !(0.0..=1.).contains(&model.threshold)
        {
            return Err("invalid registration model".into());
        }
        model.probability(&[0.; 41])?;
        Ok(model)
    }
    pub(crate) fn save(&self, path: &Path) -> Result<()> {
        let mut out = Writer::create(path)?;
        out.scalar("threshold", self.threshold)?;
        out.floats("mean", &self.mean)?;
        out.floats("scale", &self.scale)?;
        out.floats("weights", &self.weights)?;
        Ok(out.finish()?)
    }
    fn row(&self, x: &Vector) -> [f64; 42] {
        std::array::from_fn(|i| {
            if i == 0 {
                1.
            } else {
                (x[i - 1] - self.mean[i - 1]) / self.scale[i - 1]
            }
        })
    }
    pub fn probability(&self, x: &Vector) -> Result<f64> {
        let logit = self
            .row(x)
            .iter()
            .zip(self.weights)
            .map(|(v, w)| v * w)
            .sum::<f64>();
        if !logit.is_finite() {
            return Err("nonfinite registration output".into());
        }
        Ok(1. / (1. + (-logit).exp()))
    }
    pub fn predict(&self, x: &Vector) -> Result<bool> {
        Ok(self.probability(x)? >= self.threshold)
    }
    pub fn paired(pairs: &[[[Vector; 3]; 2]]) -> Result<Self> {
        let y = (0..pairs.len() * 6).map(|i| i % 6 < 3).collect::<Vec<_>>();
        Self::fit(pairs.as_flattened().as_flattened(), &y)
    }
    pub fn fit(features: &[Vector], targets: &[bool]) -> Result<Self> {
        if features.len() != targets.len()
            || !targets.contains(&true)
            || !targets.contains(&false)
            || features.iter().flatten().any(|v| !v.is_finite())
        {
            return Err("expected finite paired strike and control measurements".into());
        }
        let n = features.len() as f64;
        let mean = std::array::from_fn(|k| features.iter().map(|row| row[k]).sum::<f64>() / n);
        let scale = std::array::from_fn(|k| {
            (features
                .iter()
                .map(|row| (row[k] - mean[k]).powi(2))
                .sum::<f64>()
                / n)
                .sqrt()
                .max(0.02)
        });
        let mut model = Self {
            mean,
            scale,
            weights: [0.; 42],
            threshold: 0.5,
        };
        let rows = features.iter().map(|v| model.row(v)).collect::<Vec<_>>();
        for _ in 0..35 {
            let mut h = vec![vec![0.; 42]; 42];
            let mut step = [[0.]; 42];
            for (i, w) in model.weights.iter().enumerate().skip(1) {
                h[i][i] = 4.;
                step[i][0] = 4. * w;
            }
            for (x, &y) in rows.iter().zip(targets) {
                let logit = x
                    .iter()
                    .zip(model.weights)
                    .map(|(v, w)| v * w)
                    .sum::<f64>()
                    .clamp(-30., 30.);
                let p = 1. / (1. + (-logit).exp());
                for (j, &v) in x.iter().enumerate() {
                    step[j][0] += v * (p - u8::from(y) as f64);
                    for (val, b) in h[j][..=j].iter_mut().zip(x) {
                        *val += v * p * (1. - p) * b;
                    }
                }
            }
            solve(h, &mut step)?;
            for (w, [s]) in model.weights.iter_mut().zip(step) {
                *w -= s;
            }
            if step.iter().flatten().map(|x| x * x).sum::<f64>().sqrt() < 1e-7 {
                return Ok(model);
            }
        }
        Err("registration fit did not converge".into())
    }
}
pub fn counts(y: &[bool], pred: &[bool]) -> Result<Value> {
    if y.len() != pred.len() {
        return Err("expected paired binary decisions".into());
    }
    let mut totals = [0; 4];
    for (&a, &b) in y.iter().zip(pred) {
        totals[2 * a as usize + b as usize] += 1;
    }
    let [tn, fp, miss, tp] = totals;
    Ok(json!({"tp":tp,"fn":miss,"fp":fp,"tn":tn}))
}
pub fn choose(y: &[bool], prob: &[f64]) -> Result<(f64, Vec<Value>)> {
    if !y.contains(&true) || !y.contains(&false) || prob.iter().any(|p| !(0.0..=1.).contains(p)) {
        return Err("development needs both strikes and controls".into());
    }
    let mut grid = vec![];
    let mut best = (u64::MAX, 0.);
    for i in (15..=90).step_by(5) {
        let t = i as f64 / 100.;
        let mut row = counts(y, &prob.iter().map(|&p| p >= t).collect::<Vec<_>>())?;
        let loss = row["fn"].as_u64().unwrap() + 3 * row["fp"].as_u64().unwrap();
        if loss <= best.0 {
            best = (loss, t);
        }
        row["threshold"] = json!(t);
        grid.push(row);
    }
    Ok((best.1, grid))
}

type Archive = BTreeMap<String, Value>;
#[derive(Default)]
struct Inputs(BTreeMap<String, BTreeMap<String, Vector>>);
impl Inputs {
    fn insert(&mut self, id: &str, view: &str, vector: Vector) -> Result<()> {
        if !VIEWS.contains(&view)
            || self
                .0
                .entry(view.to_owned())
                .or_default()
                .insert(id.to_owned(), vector)
                .is_some()
        {
            return Err("unexpected view or duplicate sequence".into());
        }
        Ok(())
    }
    fn ids(&self) -> Result<Vec<String>> {
        let first = self.0.get(VIEWS[0]).ok_or("missing first view")?;
        if first.is_empty()
            || VIEWS
                .iter()
                .any(|v| self.0.get(*v).is_none_or(|x| x.keys().ne(first.keys())))
        {
            return Err("unpaired camera sequence".into());
        }
        Ok(first.keys().cloned().collect())
    }
    fn read(root: &Path, split: &str) -> Result<Self> {
        let mut data = Self::default();
        rtx::clips(root, split, |id, v, image| {
            data.insert(id, v, aligned(image, false)?)
        })?;
        data.ids()?;
        Ok(data)
    }
}
fn labels(records: &Archive, ids: &[String]) -> Result<Vec<bool>> {
    if records.len() != ids.len() || ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
        return Err("wrong registration roster".into());
    }
    ids.iter()
        .map(
            |id| match records.get(id).ok_or("missing attempt")?["kind"].as_str() {
                Some("strike") => Ok(true),
                Some("practice" | "whiff") => Ok(false),
                _ => Err("unknown attempt".into()),
            },
        )
        .collect()
}
fn json_file(path: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(path)?)?)
}
fn verify(dir: &Path) -> Result<bool> {
    let training = json_file(&dir.join("training.json"))?;
    let files = training["files"]
        .as_object()
        .ok_or("missing model inventory")?;
    let mut names = VIEWS.map(|v| format!("{v}.npz")).to_vec();
    let prior = files.contains_key("previous.npz");
    if prior {
        names.push("previous.npz".into());
    }
    if files.len() != names.len() {
        return Err("wrong registration model inventory".into());
    }
    for name in names {
        if files.get(&name).and_then(Value::as_str) != Some(&digest(&dir.join(name))?) {
            return Err("registration model changed".into());
        }
    }
    Ok(prior)
}

/// Use a fresh output directory. The baseline file is copied verbatim for
/// provenance, and does not enter the fit or threshold selection.
pub fn reproduce_archived(root: &Path, dir: &Path, baseline: Option<&Path>) -> Result<()> {
    fs::create_dir(dir)?;
    let train = Inputs::read(root, "train")?;
    let dev = Inputs::read(root, "dev")?;
    let ids = train.ids()?;
    let check = dev.ids()?;
    if check.iter().any(|id| ids.binary_search(id).is_ok()) {
        return Err("overlapping train and development attempts".into());
    }
    let mut y = labels(&rtx::labels(root, "train")?, &ids)?;
    let dev_y = labels(&rtx::labels(root, "dev")?, &check)?;
    let mut manifest = json!({"train_attempts":y.len(),"indoor_train_shots":1,"development_attempts":dev_y.len(),"offsets":TICKS,
        "objective":"Minimize development misses + 3 times false positives, higher threshold on ties.","views":{},"files":{}});
    if let Some(src) = baseline {
        let path = dir.join("previous.npz");
        fs::copy(src, &path)?;
        Model::load(&path)?;
        manifest["files"]["previous.npz"] = json!(digest(&path)?);
    }
    y.push(true);
    for view in VIEWS {
        let mut x = train.0[view].values().copied().collect::<Vec<_>>();
        x.push(aligned(&rtx::indoor(root, view)?.rgb, true)?);
        let mut model = Model::fit(&x, &y)?;
        let prob = dev.0[view]
            .values()
            .map(|v| model.probability(v))
            .collect::<Result<Vec<_>>>()?;
        let (threshold, grid) = choose(&dev_y, &prob)?;
        model.threshold = threshold;
        let name = format!("{view}.npz");
        model.save(&dir.join(&name))?;
        manifest["files"][&name] = json!(digest(&dir.join(&name))?);
        manifest["views"][view] = json!({"threshold":threshold,"grid":grid});
    }
    write(&dir.join("training.json"), &manifest)
}

fn infer(data: &Inputs, dir: &Path, prior: bool) -> Result<Value> {
    let mut out = json!({"ids":data.ids()?,"views":{},"prior":{}});
    for v in VIEWS {
        let classify = |name: &str| -> Result<Value> {
            let model = Model::load(&dir.join(name))?;
            Ok(json!(data.0[v]
                .values()
                .map(|x| model.predict(x))
                .collect::<Result<Vec<_>>>()?))
        };
        out["views"][v] = classify(&format!("{v}.npz"))?;
        if prior {
            out["prior"][v] = classify("previous.npz")?;
        }
    }
    Ok(out)
}
pub fn predict(root: &Path, dir: &Path) -> Result<()> {
    let prior = verify(dir)?;
    let out = infer(&Inputs::read(root, "test")?, dir, prior)?;
    write(&dir.join("predictions.json"), &out)?;
    write(
        &dir.join("receipt.json"),
        &json!({"training.json":digest(&dir.join("training.json"))?,
        "predictions.json":digest(&dir.join("predictions.json"))?}),
    )
}
fn verified(dir: &Path) -> Result<(Value, bool)> {
    let prior = verify(dir)?;
    let receipt = json_file(&dir.join("receipt.json"))?;
    for name in ["training.json", "predictions.json"] {
        if receipt[name] != digest(&dir.join(name))? {
            return Err("registration predictions or training record changed".into());
        }
    }
    Ok((json_file(&dir.join("predictions.json"))?, prior))
}
fn summarize(records: &Archive, pred: &Value, prior: bool) -> Result<Value> {
    let ids: Vec<String> = serde_json::from_value(pred["ids"].clone())?;
    let y = labels(records, &ids)?;
    let mut clubs: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, id) in ids.iter().enumerate() {
        clubs
            .entry(records[id]["club"].as_str().ok_or("missing club")?)
            .or_default()
            .push(i);
    }
    let mut result = json!({"attempts_per_view":ids.len(),"inputs":"Seven fixed 240 Hz samples relative to a known nominal contact window.","offsets":TICKS});
    for (arm, prefix) in [("views", ""), ("prior", "baseline_")] {
        if arm == "prior" && !prior {
            continue;
        }
        if pred[arm].as_object().is_none_or(|m| m.len() != 3) {
            return Err("incomplete camera decisions".into());
        }
        for v in VIEWS {
            let guess: Vec<bool> = serde_json::from_value(pred[arm][v].clone())?;
            result[format!("{prefix}views")][v] = counts(&y, &guess)?;
            for (club, idx) in &clubs {
                let select = |x: &[bool]| idx.iter().map(|&k| x[k]).collect::<Vec<_>>();
                result[format!("{prefix}by_club")][*club][v] =
                    counts(&select(&y), &select(&guess))?;
            }
        }
    }
    Ok(result)
}
pub fn score(root: &Path, dir: &Path) -> Result<Value> {
    let (pred, prior) = verified(dir)?;
    summarize(&rtx::labels(root, "test")?, &pred, prior)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_contact_and_fixed_tick_selection() -> Result<()> {
        let mut rgb = vec![0; 27 * SIZE];
        for image in rgb.as_chunks_mut::<SIZE>().0 {
            for y in 101..=115_i32 {
                for x in 85..=99_i32 {
                    if (x - 92).pow(2) + (y - 108).pow(2) < 49 {
                        let at = (y as usize * SIDE + x as usize) * 3;
                        image[at..at + 3].fill(255);
                    }
                }
            }
        }
        let still = aligned(&rgb, false)?;
        let (_, u, v, _) = locate(&rgb[..SIZE])?;
        assert!(u.abs_diff(92) < 2 && v.abs_diff(108) < 2);
        rgb[19 * SIZE..].fill(0);
        let gone = aligned(&rgb, false)?;
        let mut other = vec![0; 176 * SIZE];
        for k in [13, 16, 17, 18, 19, 20, 21] {
            other[(k + 110) * SIZE..(k + 111) * SIZE]
                .copy_from_slice(&rgb[k * SIZE..(k + 1) * SIZE]);
        }
        assert_eq!(gone, aligned(&other, true)?);
        assert!(aligned(&rgb[1..], false).is_err());
        let model = Model::paired(&[[[gone; 3], [still; 3]]; 6])?;
        assert!(!model.predict(&still)? && model.predict(&gone)?);
        let (best, grid) = choose(&[true, false, true, true], &[0.8, 0.6, 0.6, 0.55])?;
        assert_eq!(best, 0.8);
        assert_eq!(grid.len(), 16);
        assert!(choose(&[true; 4], &[1.; 4]).is_err());
        let mut data = Inputs::default();
        data.insert("A", "trail", still)?;
        assert!(data.insert("A", "trail", still).is_err() && data.ids().is_err());
        let tmp = tempfile::tempdir()?;
        let dir = tmp.path();
        let mut manifest = json!({"files":{}});
        let mut all = Inputs::default();
        let mut rows = Archive::new();
        for v in VIEWS {
            let file = format!("{v}.npz");
            model.save(&dir.join(&file))?;
            manifest["files"][&file] = json!(digest(&dir.join(&file))?);
            for (id, vector, kind, club) in [
                ("A", gone, "strike", "driver"),
                ("B", still, "practice", "driver"),
                ("C", gone, "strike", "wedge"),
                ("D", still, "whiff", "wedge"),
            ] {
                all.insert(id, v, vector)?;
                rows.insert(id.into(), json!({"kind":kind,"club":club}));
            }
        }
        let baseline = Model {
            mean: [0.; 41],
            scale: [1.; 41],
            weights: [0.; 42],
            threshold: 0.5,
        };
        baseline.save(&dir.join("previous.npz"))?;
        manifest["files"]["previous.npz"] = json!(digest(&dir.join("previous.npz"))?);
        write(&dir.join("training.json"), &manifest)?;
        let pred = infer(&all, dir, verify(dir)?)?;
        let summary = summarize(&rows, &pred, true)?;
        for v in VIEWS {
            assert_eq!(summary["views"][v], json!({"tp":2,"fn":0,"fp":0,"tn":2}));
            assert_eq!(
                summary["baseline_views"][v],
                json!({"tp":2,"fn":0,"fp":2,"tn":0})
            );
            assert_eq!(summary["by_club"]["driver"][v]["tp"], 1);
            assert_eq!(summary["baseline_by_club"]["wedge"][v]["fp"], 1);
        }
        write(&dir.join("predictions.json"), &pred)?;
        write(
            &dir.join("receipt.json"),
            &json!({"training.json":digest(&dir.join("training.json"))?,"predictions.json":digest(&dir.join("predictions.json"))?}),
        )?;
        verified(dir)?;
        fs::write(dir.join("predictions.json"), " ")?;
        assert!(verified(dir).is_err());
        fs::write(dir.join("lead.npz"), "changed")?;
        assert!(verify(dir).is_err());
        Ok(())
    }

    #[test]
    #[ignore = "original sealed three-view recordings"]
    fn original_replay() -> Result<()> {
        let base = std::env::var("LEAD_RTX")?;
        let root = Path::new(&base);
        let dir = root.join("register");
        assert_eq!(score(root, &dir)?, json_file(&dir.join("scores.json"))?);
        let (expected, prior) = verified(&dir)?;
        let test = Inputs::read(root, "test")?;
        assert_eq!(infer(&test, &dir, prior)?, expected);
        let tmp = tempfile::tempdir()?;
        let fresh = tmp.path().join("register");
        reproduce_archived(root, &fresh, Some(&dir.join("previous.npz")))?;
        let train = json_file(&fresh.join("training.json"))?;
        assert_eq!(
            train["views"],
            json_file(&dir.join("training.json"))?["views"]
        );
        assert_eq!(infer(&test, &fresh, prior)?, expected);
        Ok(())
    }
}

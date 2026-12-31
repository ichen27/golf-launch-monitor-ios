use super::*;
use crate::impact::contact::{forest::Mt19937, random::Rng};
use dimple_ios_tools::data::write_new;
use features::{sample, sensor_floor, STATES};

pub fn target(ticks: &[i64], contact: f64, kind: &str) -> Result<Vec<usize>> {
    if !contact.is_finite() || !matches!(kind, "strike" | "whiff" | "practice") {
        return Err("invalid phase or action".into());
    }
    Ok(ticks
        .iter()
        .enumerate()
        .map(|(i, &tick)| {
            let phase = i as f64 - contact;
            if (1. ..10.).contains(&phase) {
                if kind != "strike" {
                    3
                } else if phase < 6. {
                    4
                } else {
                    5
                }
            } else if (5..=10).contains(&tick) || (-7. ..1.).contains(&phase) {
                2
            } else if tick == 0 {
                1
            } else {
                0
            }
        })
        .collect())
}
pub fn labels(actions: &[Value], panel: &str, path: &Path) -> Result<Vec<usize>> {
    if path
        .parent()
        .and_then(Path::file_name)
        .and_then(|x| x.to_str())
        != Some("train")
        || actions.iter().any(|a| a["split"] != "train")
        || !PANELS.contains(&panel)
    {
        return Err("only train labels may enter a fit".into());
    }
    let (shape, covers) = Reader::open(path)?.int_array("cover")?;
    if shape != [actions.len(), 6] {
        return Err("wrong occlusion count".into());
    }
    let mut states = vec![];
    for (a, cover) in actions.iter().zip(covers.as_chunks::<6>().0) {
        let ticks = list(&a["ticks"])?
            .iter()
            .map(|v| v.as_i64().ok_or("invalid pose"))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if a["frames"].as_u64() != Some(ticks.len() as u64) {
            return Err("invalid frame count".into());
        }
        let contact = number(&a["frame"])?;
        let kind = text(&a["kind"])?;
        let mut y = target(&ticks, contact, kind)?;
        if panel == "covered" {
            let mid = cover[0] as f64 - states.len() as f64;
            let width = cover[3] as f64;
            let after = (contact + 1.).ceil().max(mid + width + 1.);
            for (t, k) in y.iter_mut().enumerate() {
                let t = t as f64;
                if (mid - width..=mid + width).contains(&t) {
                    *k = 2
                } else if (1. ..10.).contains(&(t - contact)) {
                    *k = usize::from(kind != "strike")
                }
                if (after..after + 5.).contains(&t) {
                    *k = if kind == "strike" { 4 } else { 3 }
                }
                if kind == "strike" && (after + 5. ..after + 9.).contains(&t) {
                    *k = 5
                }
            }
        }
        states.append(&mut y)
    }
    Ok(states)
}

// The fitting order differs between the two archives. In the original
// continuous study, perturbations precede sampling, while the RTX replay
// samples first and uses a higher perturbation rate.
#[derive(Default)]
pub struct Training {
    rows: Vec<Window>,
    states: Vec<usize>,
}
impl Training {
    pub fn append(
        &mut self,
        mut raw: Vec<Raw>,
        states: &[usize],
        rng: &mut Rng,
        rtx: bool,
    ) -> Result<()> {
        if raw.len() != states.len() || raw.as_flattened().iter().any(|x| !x.is_finite()) {
            return Err("invalid observations or annotation count".into());
        }
        if !rtx && rng.uniform() < 0.6 {
            sensor_floor(&mut raw, rng)
        }
        let selected = sample(states, rng)?;
        if rtx && rng.uniform() < 0.7 {
            sensor_floor(&mut raw, rng)
        }
        for i in selected {
            self.rows.push(window(&raw, i)?);
            self.states.push(states[i]);
        }
        Ok(())
    }
    pub fn stats(&self) -> Value {
        let mut counts = [0usize; 6];
        for &v in &self.states {
            counts[v] += 1
        }
        let states = STATES.into_iter().zip(counts).collect::<BTreeMap<_, _>>();
        json!({"rows":self.rows.len(),"states":states})
    }
    pub fn export(&self, dir: &Path, rtx: bool) -> Result<Value> {
        let mut stats = self.stats();
        for (name, width) in MODELS.into_iter().zip([33, INPUTS]) {
            let model = Forest::fit(&self.rows, &self.states, width)?;
            let dest = dir.join(format!("{name}.npz"));
            model.save(&dest)?;
            let loaded = Forest::load(&dest)?;
            for row in self.rows.iter().step_by(if rtx { 151 } else { 131 }) {
                if model.predict(&row[..width])? != loaded.predict(&row[..width])? {
                    return Err("forest reload mismatch".into());
                }
            }
            let hash = digest(&dest)?;
            stats[name] = if rtx {
                json!(hash)
            } else {
                json!({"features":width,"sha256":hash,"bytes":fs::metadata(dest)?.len()})
            };
        }
        Ok(stats)
    }
}

pub fn training(root: &Path) -> Result<Training> {
    if load(&root.join("protocol/coverage.json"))?["test_fraction"] != 0.15 {
        return Err("expected verified 15% holdout".into());
    }
    let index = load(&root.join("protocol/streams.json"))?;
    if map(&index)?.len() != 2340 {
        return Err("incomplete feature audit".into());
    }
    let features = load(&root.join("protocol/features.json"))?;
    let mut checked = BTreeMap::new();
    for entry in list(&features)? {
        if entry["split"] != "train" {
            continue;
        }
        let panel = text(&entry["panel"])?;
        let key = (atom(text(&entry["file"])?)?, panel);
        if !PANELS.contains(&panel) || checked.insert(key, text(&entry["features"])?).is_some() {
            return Err("invalid training feature receipt".into());
        }
    }
    let mut rng = Rng::new(3481);
    let mut samples = Training::default();
    let mut streams = map(&index)?.iter().collect::<Vec<_>>();
    streams.sort_unstable_by_key(|(code, _)| *code);
    for (code, s) in streams {
        if s["split"] != "train" {
            continue;
        }
        let code = atom(code)?;
        let path = root.join(format!("streams/train/{code}.npz"));
        let family = atom(text(&s["family"])?)?;
        let actions = load(&root.join(format!("keys/train/{family}.json")))?;
        for panel in PANELS {
            let f = root.join(format!("features/train/{panel}/{code}.npz"));
            if checked.remove(&(code, panel)) != Some(digest(&f)?.as_str()) {
                return Err("training measurements changed".into());
            }
            let raw = Reader::open(&f)?.rows_f32("raw")?;
            samples.append(
                raw,
                &labels(list(&actions)?, panel, &path)?,
                &mut rng,
                false,
            )?;
        }
    }
    if !checked.is_empty() {
        return Err("unused training receipts".into());
    }
    Ok(samples)
}
pub fn fit_archived(root: &Path, output: &Path) -> Result<Value> {
    let samples = training(root)?;
    fs::create_dir(output)?;
    let stats = samples.export(output, false)?;
    write_new(&output.join("training.json"), &stats)?;
    let selected = tune(root, &load_models(output)?)?;
    write_new(&output.join("thresholds.json"), &selected)?;
    Ok(stats)
}

fn signed_seed(rng: &mut Mt19937) -> u32 {
    loop {
        let seed = rng.draw() & 0x7fff_ffff;
        if seed != i32::MAX as u32 {
            return seed;
        }
    }
}
struct Splitter<'a> {
    x: &'a [Window],
    y: &'a [usize],
    seed: u32,
    features: Vec<usize>,
    constants: [usize; INPUTS],
    limit: usize,
    tree: Tree,
}
impl Forest {
    pub fn fit(x: &[Window], y: &[usize], width: usize) -> Result<Self> {
        if !(1..=INPUTS).contains(&width)
            || x.len() != y.len()
            || y.iter().copied().collect::<BTreeSet<_>>() != (0..6).collect()
            || x.iter()
                .any(|row| row[..width].iter().any(|v| !v.is_finite()))
        {
            return Err("missing state or invalid observations".into());
        }
        let mut rng = Mt19937::new(721);
        let mut trees = Vec::with_capacity(COUNT);
        for _ in 0..COUNT {
            let seed = signed_seed(&mut Mt19937::new(signed_seed(&mut rng)));
            let mut split = Splitter {
                x,
                y,
                seed,
                features: (0..width).collect(),
                constants: [0; INPUTS],
                limit: width.isqrt(),
                tree: vec![],
            };
            split.build(&mut (0..x.len()).collect::<Vec<_>>(), 0, 0);
            trees.push(split.tree)
        }
        Self::checked(trees)
    }
}

fn impurity(counts: [usize; 6], n: usize) -> f64 {
    let squares = counts.into_iter().map(|v| (v * v) as f64).sum::<f64>();
    1. - squares / (n as f64 * n as f64)
}
impl Splitter<'_> {
    fn draw(&mut self) -> usize {
        self.seed = self.seed.max(1);
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed & 0x7fff_ffff) as usize
    }
    fn counts(&self, ids: &[usize]) -> [usize; 6] {
        let mut c = [0; 6];
        for &i in ids {
            c[self.y[i]] += 1
        }
        c
    }
    fn build(&mut self, ids: &mut [usize], depth: usize, known: usize) -> usize {
        let n = ids.len();
        let total = self.counts(ids);
        let node = self.tree.len();
        let mut data = [-1.; 10];
        data[2..4].fill(-2.);
        data[4..].copy_from_slice(&total.map(|n_class| n_class as f64 / n as f64));
        self.tree.push(data);
        if depth == DEPTH || n < 6 || total.contains(&n) {
            return node;
        }
        let mut best = None;
        let mut score = f64::NEG_INFINITY;
        let (mut visited, mut drawn, mut constants, mut end) = (0, 0, known, self.features.len());
        // Keep the inherited constant columns at the front. Only nonconstant
        // draws count toward the mandatory first split candidate.
        while end > constants && (visited < self.limit || visited <= drawn + constants - known) {
            visited += 1;
            let mut j = drawn + self.draw() % (end - drawn - (constants - known));
            if j < known {
                self.features.swap(j, drawn);
                drawn += 1;
                continue;
            }
            j += constants - known;
            let k = self.features[j];
            let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
            for &i in ids.iter() {
                lo = lo.min(self.x[i][k]);
                hi = hi.max(self.x[i][k])
            }
            if hi <= lo + 1e-7 {
                self.features.swap(j, constants);
                constants += 1;
                continue;
            }
            end -= 1;
            self.features.swap(j, end);
            let mut cut = f64::from(lo)
                + (f64::from(hi) - f64::from(lo)) * self.draw() as f64 / i32::MAX as f64;
            if cut == f64::from(hi) {
                cut = f64::from(lo)
            }
            let mut left = [0; 6];
            let mut pos = 0;
            for &i in ids.iter() {
                if f64::from(self.x[i][k]) <= cut {
                    left[self.y[i]] += 1;
                    pos += 1
                }
            }
            if pos < 3 || n - pos < 3 {
                continue;
            }
            let right = std::array::from_fn(|c| total[c] - left[c]);
            let value = -(n as f64 - pos as f64) * impurity(right, n - pos)
                - pos as f64 * impurity(left, pos);
            if value > score {
                score = value;
                best = Some((k, cut, pos))
            }
        }
        self.features[..known].copy_from_slice(&self.constants[..known]);
        self.constants[known..constants].copy_from_slice(&self.features[known..constants]);
        if let Some((k, cut, pos)) = best {
            let (mut l, mut r) = (0, n);
            while l < r {
                if f64::from(self.x[ids[l]][k]) <= cut {
                    l += 1
                } else {
                    r -= 1;
                    ids.swap(l, r)
                }
            }
            let left = self.build(&mut ids[..pos], depth + 1, constants);
            let right = self.build(&mut ids[pos..], depth + 1, constants);
            self.tree[node][..4].copy_from_slice(&[left as f64, right as f64, k as f64, cut]);
        }
        node
    }
}

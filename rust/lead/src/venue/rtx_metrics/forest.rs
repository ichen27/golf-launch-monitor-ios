//! Separate scalar ensembles, packed using absolute child indices. A leaf
//! points at itself so all outputs can take exactly the frozen depth.
use super::*;
pub mod control;
pub mod export;
#[derive(Default)]
struct Forest {
    roots: Vec<Vec<usize>>,
    feature: Vec<usize>,
    cut: Vec<f64>,
    left: Vec<usize>,
    right: Vec<usize>,
    value: Vec<f64>,
    depth: usize,
}
impl Forest {
    fn read(r: &mut Reader) -> Result<Self> {
        let index = |n: i64| usize::try_from(n).map_err(|_| "invalid node index");
        let nodes = |r: &mut Reader, k: &str| -> Result<Vec<usize>> {
            Ok(r.integers(k)?
                .into_iter()
                .map(index)
                .collect::<std::result::Result<_, _>>()?)
        };
        let mut roots = vec![];
        for row in r.matrix("roots")? {
            let mut ids = vec![];
            for n in row {
                if n.fract() != 0. || n < 0. {
                    return Err("invalid forest root".into());
                }
                ids.push(n as usize);
            }
            roots.push(ids);
        }
        let forest = Self {
            roots,
            feature: nodes(r, "feature")?,
            cut: r.floats("cut")?,
            left: nodes(r, "left")?,
            right: nodes(r, "right")?,
            value: r.floats("value")?,
            depth: index(r.integer("depth")?)?,
        };
        forest.validate()?;
        Ok(forest)
    }
    fn validate(&self) -> Result<()> {
        let n = self.feature.len();
        if n == 0
            || self.depth != DEPTH
            || self.roots.len() != FIELDS.len()
            || self.roots.iter().any(|r| r.len() != TREES)
            || [
                self.cut.len(),
                self.left.len(),
                self.right.len(),
                self.value.len(),
            ] != [n; 4]
            || self.feature.iter().any(|&j| j >= DESIGN)
            || self.value.iter().chain(&self.cut).any(|x| !x.is_finite())
            || self
                .roots
                .iter()
                .flatten()
                .chain(&self.left)
                .chain(&self.right)
                .any(|&i| i >= n)
        {
            return Err("invalid metric forest".into());
        }
        for i in 0..n {
            if !((self.left[i] == i && self.right[i] == i)
                || (self.left[i] > i && self.right[i] > i))
            {
                return Err("invalid packed child".into());
            }
        }
        Ok(())
    }
    fn mean(&self, field: usize, x: &[f64]) -> f64 {
        let mut sum = 0.;
        for &start in &self.roots[field] {
            let mut node = start;
            for _ in 0..self.depth {
                node = if x[self.feature[node]] <= self.cut[node] {
                    self.left[node]
                } else {
                    self.right[node]
                };
            }
            sum += self.value[node];
        }
        sum / self.roots[field].len() as f64
    }
    fn fit<const N: usize>(x: &[[f64; N]], y: &[Target]) -> Result<Self> {
        let mut packed = Self {
            depth: DEPTH,
            ..Default::default()
        };
        for j in 0..FIELDS.len() {
            let response: Vec<_> = y.iter().map(|v| [v[j]]).collect();
            let spec = ForestSpec {
                size: TREES,
                seed: SEED + j as u32,
                leaf_size: 3,
                depth: DEPTH,
                candidates: ((N as f64 * 0.32) as usize).max(1),
            };
            let forest = spec.fit(x, &response)?;
            let mut starts = vec![];
            for tree in forest.trees() {
                let offset = packed.feature.len();
                starts.push(offset);
                for (i, node) in tree.enumerate() {
                    let child = |v: i32| offset + usize::try_from(v).unwrap_or(i);
                    packed.feature.push(node.feature.max(0) as usize);
                    packed.cut.push(node.threshold);
                    packed.value.push(node.values[0] as f32 as f64);
                    packed.left.push(child(node.left));
                    packed.right.push(child(node.right));
                }
            }
            packed.roots.push(starts);
            for row in x.iter().take(12) {
                let expected = forest.predict(row)?[0];
                if (packed.mean(j, row) - expected).abs() > 0.0002 + 1e-6 * expected.abs() {
                    return Err("packed forest prediction diverged".into());
                }
            }
        }
        packed.validate()?;
        Ok(packed)
    }
}
pub(super) struct Model {
    clubs: Vec<String>,
    centers: Vec<Vector>,
    baseline: Vec<Target>,
    low: Target,
    high: Target,
    forest: Forest,
}
impl Model {
    pub(super) fn load(path: &Path) -> Result<Self> {
        let mut r = Reader::open(path)?;
        let bounds = |v: Vec<f64>| v.try_into().map_err(|_| "invalid prediction extrema");
        let model = Self {
            clubs: r.strings("clubs")?,
            centers: r.rows("centers")?,
            baseline: r.rows("baseline")?,
            low: bounds(r.floats("minimum")?)?,
            high: bounds(r.floats("maximum")?)?,
            forest: Forest::read(&mut r)?,
        };
        if model.clubs.len() != 39
            || model.centers.len() != 39
            || model.baseline.len() != 39
            || model.clubs.iter().collect::<BTreeSet<_>>().len() != 39
            || model
                .low
                .iter()
                .zip(model.high)
                .any(|(&lo, hi)| !lo.is_finite() || !hi.is_finite() || hi < lo)
            || model
                .centers
                .iter()
                .flatten()
                .chain(model.baseline.iter().flatten())
                .any(|x| !x.is_finite())
        {
            return Err("corrupt metric settings".into());
        }
        Ok(model)
    }
    fn design(&self, r: &Value, pixels: &Vector) -> Result<([f64; DESIGN], Target)> {
        let index = self
            .clubs
            .iter()
            .position(|v| r["club"] == v.as_str())
            .ok_or("unknown selected club")?;
        let mut x = [0.; DESIGN];
        x[0] = number(&r["teeMM"])? as f32 as f64;
        for (i, (&v, &c)) in pixels.iter().zip(&self.centers[index]).enumerate() {
            x[i + 1] = v as f32 as f64;
            x[i + 1 + WIDTH] = (v as f32 - c as f32) as f64;
        }
        if !x.iter().all(|v| v.is_finite()) {
            return Err("nonfinite feature or tee setting".into());
        }
        Ok((x, self.baseline[index]))
    }
    pub(super) fn predict(
        &self,
        id: &str,
        view: &str,
        r: &Value,
        pixels: Option<Vector>,
        include_base: bool,
    ) -> Result<Value> {
        let (x, base) = self.design(r, &pixels.unwrap_or([0.; WIDTH]))?;
        let estimate = pixels.map(|_| {
            values(std::array::from_fn(|j| {
                (base[j] + self.forest.mean(j, &x)).clamp(self.low[j], self.high[j])
            }))
        });
        let mut row = json!({"event_id":id,"view":view,"club":r["club"],"values":estimate});
        if include_base {
            row["baseline"] = values(base);
        }
        Ok(row)
    }
    pub(super) fn fit(truth: &Truth, frames: &Pixels, ids: &[&str], full: bool) -> Result<Self> {
        let mut groups = BTreeMap::<String, Vec<&str>>::new();
        let mut targets_by_id = BTreeMap::new();
        let (mut low, mut high) = ([f64::INFINITY; 14], [f64::NEG_INFINITY; 14]);
        for &k in ids {
            let row = truth.get(k).ok_or("missing label")?;
            let y = targets(row)?;
            for j in 0..14 {
                low[j] = low[j].min(y[j]);
                high[j] = high[j].max(y[j]);
            }
            targets_by_id.insert(k, y);
            groups
                .entry(text(&row["club"])?.into())
                .or_default()
                .push(k);
        }
        if groups.len() != 39 || (full && groups.values().any(|g| g.len() != 20)) {
            return Err("missing full training club coverage".into());
        }
        let mut centers = vec![];
        let mut baseline = vec![];
        for group in groups.values() {
            let available: Vec<_> = group
                .iter()
                .filter_map(|&k| frames.get(k)?.as_ref())
                .collect();
            if available.is_empty() {
                return Err("club without readable training strikes".into());
            }
            centers.push(std::array::from_fn(|j| {
                median(available.iter().map(|x| x[j]).collect()) as f32 as f64
            }));
            baseline.push(std::array::from_fn(|j| {
                median(group.iter().map(|&k| targets_by_id[k][j]).collect())
            }));
        }
        let mut model = Self {
            clubs: groups.into_keys().collect(),
            centers,
            baseline,
            low,
            high,
            forest: Forest::default(),
        };
        let mut design = vec![];
        let mut residual = vec![];
        for &k in ids {
            if let Some(p) = frames.get(k).ok_or("missing camera row")? {
                let (x, b) = model.design(&truth[k], p)?;
                design.push(x);
                residual.push(std::array::from_fn(|j| targets_by_id[k][j] - b[j]));
            }
        }
        model.forest = Forest::fit(&design, &residual)?;
        Ok(model)
    }
}
#[test]
fn leaves_are_absorbing() {
    let mut forest = Forest {
        roots: vec![vec![0, 3]],
        depth: 2,
        feature: vec![0; 4],
        cut: vec![1., 0., 0., 0.],
        left: vec![1, 1, 2, 3],
        right: vec![2, 1, 2, 3],
        value: vec![0., 6., 10., 2.],
    };
    assert_eq!(forest.mean(0, &[1.]), 4.);
    assert_eq!(forest.mean(0, &[3.]), 6.);
    forest.left[0] = usize::MAX;
    assert!(forest.validate().is_err());
}

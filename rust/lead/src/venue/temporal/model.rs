//! Six-state probability forests. Store only validated numeric rows in NPZ.
//! A threshold is selected exclusively from the development streams.
use super::*;
use crate::npz::{Reader, Writer};
use features::{peaks, window, Raw, Window, INPUTS, STRIKE};
mod fit;
pub use fit::{fit_archived, labels, target, Training};

pub type Node = [f64; 10];
pub type Tree = Vec<Node>;
const DEPTH: usize = 16;
const COUNT: usize = 48;
pub struct Forest {
    trees: Vec<Tree>,
    width: usize,
}
impl Forest {
    fn checked(trees: Vec<Tree>) -> Result<Self> {
        if trees.is_empty() {
            return Err("empty forest".into());
        }
        let mut width = 1;
        for tree in &trees {
            if tree.is_empty() {
                return Err("empty tree".into());
            }
            let mut depth = vec![0; tree.len()];
            for (i, node) in tree.iter().enumerate() {
                if node.iter().any(|x| !x.is_finite())
                    || node[..3].iter().any(|x| x.fract() != 0.)
                    || depth[i] > DEPTH
                {
                    return Err("invalid trigger nodes".into());
                }
                if node[0] == -1. {
                    if node[1] != -1.
                        || node[4..].iter().any(|&p| p < 0.)
                        || (node[4..].iter().sum::<f64>() - 1.).abs() > 1e-6
                    {
                        return Err("invalid leaf distribution".into());
                    }
                } else {
                    if node[2] < 0. || node[2] >= INPUTS as f64 {
                        return Err("invalid split feature".into());
                    }
                    width = width.max(node[2] as usize + 1);
                    for &child in &node[..2] {
                        if child <= i as f64 || child >= tree.len() as f64 {
                            return Err("invalid tree edge".into());
                        }
                        let j = child as usize;
                        depth[j] = depth[j].max(depth[i] + 1);
                    }
                }
            }
        }
        Ok(Self { trees, width })
    }
    pub fn trees(&self) -> &[Tree] {
        &self.trees
    }
    pub fn load(path: &Path) -> Result<Self> {
        let mut f = Reader::open(path)?;
        let mut trees = vec![];
        while f.contains(&trees.len().to_string()) {
            trees.push(f.rows(&trees.len().to_string())?);
        }
        let keys: Vec<_> = (0..trees.len()).map(|j| j.to_string()).collect();
        if !f.keys_exact(&keys.iter().map(String::as_str).collect::<Vec<_>>()) {
            return Err("unexpected tree names".into());
        }
        Self::checked(trees)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        let mut f = Writer::create(path)?;
        for (i, tree) in self.trees.iter().enumerate() {
            f.rows(&i.to_string(), tree)?;
        }
        Ok(f.finish()?)
    }
    pub fn predict(&self, row: &[f32]) -> Result<[f64; 6]> {
        if row.len() < self.width || row.iter().any(|x| !x.is_finite()) {
            return Err("invalid temporal measurements".into());
        }
        let mut p = [0.; 6];
        for tree in &self.trees {
            let mut node = &tree[0];
            while node[0] != -1. {
                let side = usize::from(f64::from(row[node[2] as usize]) > node[3]);
                node = &tree[node[side] as usize];
            }
            for (v, x) in p.iter_mut().zip(&node[4..]) {
                *v += x
            }
        }
        Ok(p.map(|v| v / self.trees.len() as f64))
    }
    pub fn probabilities(&self, raw: &[Raw], temporal: bool) -> Result<Vec<f64>> {
        (0..raw.len())
            .map(|i| {
                let p = if temporal {
                    self.predict(&window(raw, i)?)?
                } else {
                    self.predict(&raw[i])?
                };
                Ok(p[STRIKE])
            })
            .collect()
    }
}

#[derive(Default)]
pub struct Counts([[i64; 3]; 16]);
impl Counts {
    pub fn update(&mut self, prob: &[f64], truth: &[f64]) -> Result<()> {
        for (i, counts) in self.0.iter_mut().enumerate() {
            let alerts = peaks(prob, threshold(i), 38)?;
            let hits = truth
                .iter()
                .filter(|&&k| {
                    alerts
                        .iter()
                        .any(|&a| (k - 2. ..=k + 32.).contains(&(a as f64)))
                })
                .count() as i64;
            counts[0] += hits;
            counts[1] += truth.len() as i64 - hits;
            counts[2] += alerts.len() as i64 - hits;
        }
        Ok(())
    }
    pub fn selected(&self, include_grid: bool) -> Value {
        let i = choose(&self.0);
        let mut v = json!({"threshold":threshold(i),"counts":self.0,"selected":self.0[i]});
        if include_grid {
            v["grid"] = json!((0..16).map(threshold).collect::<Vec<_>>())
        }
        v
    }
}
fn choose(rows: &[[i64; 3]]) -> usize {
    (0..rows.len())
        .rev()
        .min_by_key(|&i| rows[i][1] + 3 * rows[i][2])
        .unwrap()
}
fn threshold(i: usize) -> f64 {
    (15 + i * 5) as f64 / 100.
}
pub(super) fn contacts<'a>(actions: impl Iterator<Item = &'a Value>) -> Result<Vec<f64>> {
    let mut refs = vec![];
    let mut start = 0.;
    for a in actions {
        if a["kind"] == "strike" {
            refs.push(start + number(&a["frame"])?)
        }
        start += number(&a["frames"])?;
    }
    Ok(refs)
}
pub fn load_models(path: &Path) -> Result<[Forest; 2]> {
    Ok([
        Forest::load(&path.join("single.npz"))?,
        Forest::load(&path.join("temporal.npz"))?,
    ])
}
pub fn tune(root: &Path, models: &[Forest; 2]) -> Result<Value> {
    let index = load(&root.join("protocol/streams.json"))?;
    let mut counts = [Counts::default(), Counts::default()];
    for (code, s) in map(&index)? {
        if s["split"] != "dev" {
            continue;
        }
        let family = atom(text(&s["family"])?)?;
        let actions = load(&root.join(format!("keys/dev/{family}.json")))?;
        let truth = contacts(list(&actions)?.iter())?;
        for panel in PANELS {
            let path = root.join(format!("features/dev/{panel}/{}.npz", atom(code)?));
            let raw = Reader::open(&path)?.rows_f32("raw")?;
            for (j, m) in models.iter().enumerate() {
                counts[j].update(&m.probabilities(&raw, j == 1)?, &truth)?;
            }
        }
    }
    Ok(json!({"single":counts[0].selected(true),"temporal":counts[1].selected(true)}))
}

#[cfg(test)]
mod tests;

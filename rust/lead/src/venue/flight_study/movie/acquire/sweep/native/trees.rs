//! The native detector has two Extra Trees heads. A binary Gini forest
//! scores every candidate, and a three-output squared-error forest learns
//! centre and diameter corrections on the matching disks only.
use super::*;
use crate::impact::contact::forest::Mt19937;
use components::FEATURES as N;
use pack::Row;
const TREES: usize = 28;
const LEAF: usize = 4;
const DEPTH: usize = 11;

#[derive(Default, serde::Serialize)]
struct Tree {
    feature: Vec<i32>,
    left: Vec<i32>,
    right: Vec<i32>,
    threshold: Vec<f64>,
    value: Vec<f64>,
}

#[derive(Default, Clone, Copy)]
struct Sums {
    weight: f64,
    sums: [f64; 3],
}
impl Sums {
    fn add(&mut self, other: Self, sign: f64) {
        self.weight += other.weight * sign;
        for (a, b) in self.sums.iter_mut().zip(other.sums) {
            *a += sign * b;
        }
    }
    fn score(&self, classify: bool) -> f64 {
        if classify {
            let [a, b, _] = self.sums;
            -(1. - (a * a + b * b) / (self.weight * self.weight)) * self.weight
        } else {
            self.sums.iter().map(|v| v * v).sum::<f64>() / self.weight
        }
    }
    fn values(&self, classify: bool) -> [f64; 3] {
        if classify {
            [self.sums[1] / (self.sums[0] + self.sums[1]), 0., 0.]
        } else {
            self.sums.map(|v| v / self.weight)
        }
    }
}
struct Builder<'a, const F: usize, const L: usize, const D: usize> {
    classify: bool,
    rows: &'a [Row],
    y: &'a [Sums],
    rng: u32,
    attributes: [usize; F],
    constants: [usize; F],
    tree: Tree,
}
impl<const F: usize, const L: usize, const D: usize> Builder<'_, F, L, D> {
    fn random(&mut self) -> usize {
        self.rng = self.rng.max(1);
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        (self.rng & 0x7fff_ffff) as usize
    }
    fn total(&self, ids: &[usize]) -> Sums {
        let mut result = Sums::default();
        for &i in ids {
            result.add(self.y[i], 1.);
        }
        result
    }
    fn partition(&self, ids: &mut [usize], column: usize, threshold: f64) -> usize {
        let (mut start, mut end) = (0, ids.len());
        while start < end {
            if self.rows[ids[start]][column + 1] as f64 <= threshold {
                start += 1;
            } else {
                end -= 1;
                ids.swap(start, end);
            }
        }
        start
    }
    fn pure(&self, ids: &[usize], total: Sums, mean: [f64; 3]) -> bool {
        if self.classify {
            return total.sums[..2].contains(&0.);
        }
        let mut error = 0.;
        for &id in ids {
            let target = self.y[id];
            for (sum, m) in target.sums.iter().zip(mean) {
                error += target.weight * (sum / target.weight - m).powi(2);
            }
            if error > 3. * total.weight * f64::EPSILON {
                return false;
            }
        }
        true
    }
    fn build(&mut self, ids: &mut [usize], depth: usize, known: usize) -> i32 {
        let node = self.tree.feature.len();
        self.tree.feature.push(-1);
        self.tree.left.push(-1);
        self.tree.right.push(-1);
        self.tree.threshold.push(0.);
        let width = if self.classify { 1 } else { 3 };
        let n = ids.len();
        let total = self.total(ids);
        let mean = total.values(self.classify);
        let mut selected = None;
        let mut best = f64::NEG_INFINITY;
        let mut last = None;
        let mut constants = known;
        if n >= 2 * L && depth < D && !self.pure(ids, total, mean) {
            // The classifier offers floor(sqrt(F)) features per split.
            // The regressor offers all nonconstant features.
            let cap = if self.classify { F.isqrt() } else { F };
            let (mut end, mut visited, mut drawn) = (F, 0, 0);
            while end > constants && (visited < cap || visited <= drawn + constants - known) {
                visited += 1;
                let mut i = drawn + self.random() % (end - drawn - (constants - known));
                if i < known {
                    self.attributes.swap(i, drawn);
                    drawn += 1;
                    continue;
                }
                i += constants - known;
                let j = self.attributes[i];
                last = Some(j);
                let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
                for &id in ids.iter() {
                    let x = self.rows[id][j + 1];
                    low = low.min(x);
                    high = high.max(x);
                }
                if high <= low + 1e-7 {
                    self.attributes.swap(i, constants);
                    constants += 1;
                    continue;
                }
                end -= 1;
                self.attributes.swap(i, end);
                let mut cut = low as f64
                    + (high as f64 - low as f64) * self.random() as f64 / i32::MAX as f64;
                if cut == high as f64 {
                    cut = low as f64;
                }
                let pivot = self.partition(ids, j, cut);
                if pivot < L || n - pivot < L {
                    continue;
                }
                let left = if pivot <= n - pivot {
                    self.total(&ids[..pivot])
                } else {
                    let mut left = total;
                    for &id in ids[pivot..].iter().rev() {
                        left.add(self.y[id], -1.);
                    }
                    left
                };
                let mut right = total;
                right.add(left, -1.);
                let score = left.score(self.classify) + right.score(self.classify);
                if score > best {
                    selected = Some((j, cut, pivot));
                    best = score;
                }
            }
            self.attributes[..known].copy_from_slice(&self.constants[..known]);
            self.constants[known..constants].copy_from_slice(&self.attributes[known..constants]);
        }
        if let Some((j, cut, pivot)) = selected {
            if last != Some(j) {
                self.partition(ids, j, cut);
            }
            self.tree.value.extend(std::iter::repeat_n(0., width));
            self.tree.feature[node] = j as i32;
            self.tree.threshold[node] = cut;
            self.tree.left[node] = self.build(&mut ids[..pivot], depth + 1, constants);
            self.tree.right[node] = self.build(&mut ids[pivot..], depth + 1, constants);
        } else {
            self.tree.value.extend(
                mean[..width]
                    .iter()
                    .map(|v| (v * 1e8).round_ties_even() / 1e8),
            );
        }
        node as i32
    }
}

fn draw(rng: &mut Mt19937) -> u32 {
    loop {
        let v = rng.draw() & 0x7fff_ffff;
        if v != i32::MAX as u32 {
            return v;
        }
    }
}

fn head(rows: &[Row], weights: Option<&[f64]>, classify: bool) -> Vec<Tree> {
    train::<N, LEAF, DEPTH>(rows, weights, classify, 412, TREES)
}
fn train<const F: usize, const L: usize, const D: usize>(
    rows: &[Row],
    weights: Option<&[f64]>,
    classify: bool,
    seed: u32,
    count: usize,
) -> Vec<Tree> {
    let mut master = Mt19937::new(seed);
    let ids = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| (classify || r[25] != 0.).then_some(i))
        .collect::<Vec<_>>();
    let y = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let weight = weights.map_or(1., |w| w[i]);
            let sums = if classify {
                if row[25] == 0. {
                    [weight, 0., 0.]
                } else {
                    [0., weight, 0.]
                }
            } else {
                std::array::from_fn(|j| row[23 + j] as f64 * weight)
            };
            Sums { weight, sums }
        })
        .collect::<Vec<_>>();
    (0..count)
        .map(|_| {
            let rng = draw(&mut Mt19937::new(draw(&mut master)));
            let mut builder = Builder::<F, L, D> {
                rows,
                y: &y,
                classify,
                rng,
                tree: Tree::default(),
                attributes: std::array::from_fn(|i| i),
                constants: [0; F],
            };
            builder.build(&mut ids.clone(), 0, 0);
            builder.tree
        })
        .collect()
}

pub(super) fn pulse(train_rows: &[[f64; 7]], labels: &[bool], test: &[[f64; 7]]) -> Vec<bool> {
    let rows = train_rows
        .iter()
        .zip(labels)
        .map(|(x, &label)| {
            let mut row = [0.; 26];
            row[1..8].copy_from_slice(&x.map(|v| v as f32));
            row[25] = u8::from(label) as f32;
            row
        })
        .collect::<Vec<_>>();
    let trees = train::<7, 2, { usize::MAX }>(&rows, None, true, 27, 64);
    test.iter()
        .map(|row| {
            trees
                .iter()
                .map(|tree| {
                    let mut node = 0;
                    while tree.feature[node] >= 0 {
                        let f = tree.feature[node] as usize;
                        node = if row[f] as f32 as f64 <= tree.threshold[node] {
                            tree.left[node]
                        } else {
                            tree.right[node]
                        } as usize;
                    }
                    tree.value[node]
                })
                .sum::<f64>()
                > trees.len() as f64 / 2.
        })
        .collect()
}
pub(super) fn component_weights(initial: usize, count: usize, weights: &[f64]) -> Result<Vec<f64>> {
    let sum = weights.iter().sum::<f64>();
    if initial == 0
        || count == 0
        || weights.len() != count
        || weights.iter().any(|&v| !v.is_finite() || v <= 0.)
        || !sum.is_finite()
    {
        return Err("invalid burst weights".into());
    }
    let mut result = vec![1.; initial];
    result.extend(weights.iter().map(|v| v / sum * initial as f64));
    Ok(result)
}
pub(super) fn fit(rows: &[Row], weights: Option<&[f64]>) -> Result<Value> {
    let matched = rows.iter().filter(|r| r[25] != 0.).count();
    if matched.min(rows.len() - matched) < 100
        || rows.iter().flatten().any(|x| !x.is_finite())
        || weights
            .is_some_and(|w| w.len() != rows.len() || w.iter().any(|x| !x.is_finite() || *x <= 0.))
    {
        return Err("expected both moving disks and background components".into());
    }
    Ok(
        json!({"schema":models::NATIVE,"detector":head(rows,weights,true),"refinement":head(rows,weights,false)}),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equal_mass_for_both_heads() -> Result<()> {
        let f = component_weights(30, 7, &[0.2, 0.2, 0.2, 0.2, 0.2, 0.5, 0.5])?;
        assert_eq!(f[..30].iter().sum::<f64>(), 30.);
        assert!((f[30..35].iter().sum::<f64>() - 15.).abs() < 1e-9);
        assert!(component_weights(2, 2, &[0., 1.]).is_err());
        let mut rows = vec![[1.; 26]; 200];
        let mut weights = vec![4.; 200];
        for (i, row) in rows.iter_mut().enumerate() {
            row[23..].copy_from_slice(if i < 100 {
                &[0., 0., 0.]
            } else if i < 150 {
                &[0., 0., 1.]
            } else {
                &[1., 0., 1.]
            });
            if i >= 100 {
                weights[i] = if i < 150 { 1. } else { 3. };
            }
        }
        let result = fit(&rows, Some(&weights))?;
        for tree in list(&result["detector"])? {
            assert_eq!(tree["value"], json!([0.33333333]));
        }
        for tree in list(&result["refinement"])? {
            assert_eq!(tree["value"], json!([0.75, 0., 1.]));
        }
        Ok(())
    }
}

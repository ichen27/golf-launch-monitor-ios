//! Extremely randomized regression trees for velocity and spin. Fit separate
//! heads so a missing spin observation never removes a velocity observation.
use super::*;

#[derive(Deserialize, Serialize, Default)]
pub(super) struct Tree(Vec<i32>, Vec<f64>, Vec<i32>, Vec<i32>, Matrix);
pub(super) type Forest = [Vec<Tree>; 2];
const WIDTH: usize = 18;
const MAX_DEPTH: usize = 8;
const LEAF: usize = 4;
const TREES: usize = 40;

// The historical forest draws one signed 31-bit seed per tree from MT19937,
// then re-seeds that generator to initialize each tree's xorshift splitter.
// The first 227 outputs cover both the 40- and 120-tree studies.
fn seeds(seed: u32) -> impl Iterator<Item = u32> {
    let mut p = [0u32; 624];
    p[0] = seed;
    for i in 1..624 {
        p[i] = (p[i - 1] ^ (p[i - 1] >> 30))
            .wrapping_mul(1812433253)
            .wrapping_add(i as u32);
    }
    (0..227).filter_map(move |i| {
        let pair = (p[i] & 0x80000000) | (p[i + 1] & 0x7fffffff);
        let mut y = p[i + 397] ^ (pair >> 1) ^ if pair & 1 == 0 { 0 } else { 0x9908b0df };
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c5680;
        y ^= (y << 15) & 0xefc60000;
        y ^= y >> 18;
        let v = y & 0x7fffffff;
        (v != i32::MAX as u32).then_some(v)
    })
}

struct Splitter<'a, const N: usize> {
    x: &'a [[f32; N]],
    y: &'a [Launch],
    start: usize,
    cols: usize,
    seed: u32,
    features: [usize; N],
    constants: [usize; N],
    tree: Tree,
    leaf_size: usize,
    depth_limit: usize,
    candidate_count: usize,
}

impl<const N: usize> Splitter<'_, N> {
    fn draw(&mut self) -> usize {
        self.seed = self.seed.max(1);
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        (self.seed & 0x7fffffff) as usize
    }

    fn sum(&self, index: &[usize]) -> [f64; 3] {
        let mut total = [0.; 3];
        for &i in index {
            for (v, t) in total[..self.cols].iter_mut().zip(&self.y[i][self.start..]) {
                *v += t;
            }
        }
        total
    }

    fn build(&mut self, index: &mut [usize], depth: usize, known: usize) -> i32 {
        let n = index.len();
        let node = self.tree.0.len();
        let total = self.sum(index);
        let mean: Vec<_> = total[..self.cols].iter().map(|s| s / n as f64).collect();
        self.tree.0.push(-2);
        self.tree.1.push(-2.);
        self.tree.2.push(-1);
        self.tree.3.push(-1);
        self.tree.4.push(mean);
        if depth == self.depth_limit || n < 2 * self.leaf_size {
            return node as i32;
        }
        // A pure node consumes no splitter draws. This also keeps the
        // sequence for its sibling independent of duplicate labels.
        let variance = index
            .iter()
            .map(|&i| {
                self.tree.4[node]
                    .iter()
                    .zip(&self.y[i][self.start..])
                    .map(|(m, t)| (t - m).powi(2))
                    .sum::<f64>()
            })
            .sum::<f64>()
            / (n * self.cols) as f64;
        if variance <= f64::EPSILON {
            return node as i32;
        }
        let mut best = None;
        let mut last = None;
        let mut score = f64::NEG_INFINITY;
        let mut visited = 0;
        let mut end = N;
        let mut drawn = 0;
        let mut constants = known;
        while end > constants
            && (visited < self.candidate_count || visited <= drawn + constants - known)
        {
            visited += 1;
            let mut i = drawn + self.draw() % (end - drawn - (constants - known));
            if i < known {
                self.features.swap(i, drawn);
                drawn += 1;
                continue;
            }
            i += constants - known;
            let j = self.features[i];
            last = Some(j);
            let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
            for &id in index.iter() {
                low = low.min(self.x[id][j]);
                high = high.max(self.x[id][j]);
            }
            if high <= low + 1e-7 {
                self.features.swap(i, constants);
                constants += 1;
                continue;
            }
            end -= 1;
            self.features.swap(i, end);
            let mut cut =
                low as f64 + (high as f64 - low as f64) * self.draw() as f64 / i32::MAX as f64;
            if cut == high as f64 {
                cut = low as f64;
            }
            let pos = partition(index, |id| self.x[id][j] as f64 <= cut);
            if pos < self.leaf_size || n - pos < self.leaf_size {
                continue;
            }
            // Sum the shorter child, keeping the original traversal for
            // tied partitions of the same examples.
            let left = if pos <= n - pos {
                self.sum(&index[..pos])
            } else {
                let mut sum = total;
                for &id in index[pos..].iter().rev() {
                    for (s, v) in sum[..self.cols].iter_mut().zip(&self.y[id][self.start..]) {
                        *s -= v;
                    }
                }
                sum
            };
            let l = left.iter().map(|v| v * v).sum::<f64>();
            let r = total
                .iter()
                .zip(left)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>();
            let candidate = l / pos as f64 + r / (n - pos) as f64;
            if candidate > score {
                best = Some((j, cut, pos));
                score = candidate;
            }
        }
        self.features[..known].copy_from_slice(&self.constants[..known]);
        self.constants[known..constants].copy_from_slice(&self.features[known..constants]);
        if let Some((j, cut, pos)) = best {
            if last != Some(j) {
                partition(index, |id| self.x[id][j] as f64 <= cut);
            }
            self.tree.0[node] = j as i32;
            self.tree.1[node] = cut;
            self.tree.2[node] = self.build(&mut index[..pos], depth + 1, constants);
            self.tree.3[node] = self.build(&mut index[pos..], depth + 1, constants);
        }
        node as i32
    }
}

fn partition(ids: &mut [usize], accept: impl Fn(usize) -> bool) -> usize {
    let (mut left, mut right) = (0, ids.len());
    while left < right {
        if accept(ids[left]) {
            left += 1;
        } else {
            right -= 1;
            ids.swap(left, right);
        }
    }
    left
}

pub(super) fn fit(x: &[Features], y: &[Launch], seed: u64) -> Result<Forest> {
    let seed = u32::try_from(seed).map_err(|_| "forest seed outside 32-bit range")?;
    let x: Vec<_> = x.iter().map(|a| a.map(|v| v as f32)).collect();
    let mut heads = [Vec::new(), Vec::new()];
    for (trees, (start, cols)) in heads.iter_mut().zip([(0, 3), (3, 2)]) {
        let ids: Vec<_> = (0..x.len())
            .filter(|&i| y[i][start..start + cols].iter().all(|v| v.is_finite()))
            .collect();
        if ids.is_empty() {
            return Err("missing forest labels".into());
        }
        for draw in seeds(seed).take(TREES) {
            let mut tree = Splitter {
                x: &x,
                y,
                start,
                cols,
                seed: seeds(draw).next().unwrap(),
                features: from_fn(|i| i),
                constants: [0; WIDTH],
                tree: Tree::default(),
                leaf_size: LEAF,
                depth_limit: MAX_DEPTH,
                candidate_count: WIDTH * 8 / 10,
            };
            tree.build(&mut ids.clone(), 0, 0);
            trees.push(tree.tree);
        }
    }
    Ok(heads)
}

impl Tree {
    fn leaf(&self, x: &[f64], max_nodes: usize) -> Result<&[f64]> {
        let mut i = 0;
        for _ in 0..self.0.len().min(max_nodes) {
            let left = *self.2.get(i).ok_or("invalid forest node")?;
            if left == -1 {
                return self
                    .4
                    .get(i)
                    .map(Vec::as_slice)
                    .ok_or("missing leaf".into());
            }
            let j = *self.0.get(i).ok_or("missing split")? as usize;
            let v = *x.get(j).ok_or("invalid split feature")? as f32;
            let cut = *self.1.get(i).ok_or("missing split threshold")?;
            i = if v as f64 <= cut {
                left
            } else {
                *self.3.get(i).ok_or("missing branch")?
            } as usize;
        }
        Err("invalid tree depth".into())
    }
}

pub(super) fn predict(model: &Forest, x: &Features) -> Result<Launch> {
    let mut y = [0.; 5];
    let (v, s) = y.split_at_mut(3);
    for (trees, out) in model.iter().zip([v, s]) {
        if trees.len() != TREES {
            return Err("invalid forest size".into());
        }
        for tree in trees {
            let leaf = tree.leaf(x, MAX_DEPTH + 1)?;
            if leaf.len() != out.len() {
                return Err("invalid forest output".into());
            }
            for (z, a) in out.iter_mut().zip(leaf) {
                *z += a;
            }
        }
        for z in out {
            *z /= trees.len() as f64;
        }
    }
    Ok(y)
}

/// Historical launch-only baseline. A tree sees only speed and angles.
/// Regress backspin and sidespin together to preserve the angle wrap.
pub(crate) fn estimate_spin(train: &[Launch], test: &[[f64; 3]]) -> Result<Vec<Launch>> {
    let features: Vec<_> = train.iter().map(|r| [r[0], r[1], r[2]]).collect();
    let targets: Vec<_> = train
        .iter()
        .map(|r| {
            let (s, c) = r[4].to_radians().sin_cos();
            [r[3] * c, r[3] * s]
        })
        .collect();
    let spin = spin_components(&features, &targets, test)?;
    Ok(test
        .iter()
        .zip(spin)
        .map(|(&[s, e, h], [x, y])| [s, e, h, x.hypot(y), y.atan2(x).to_degrees()])
        .collect())
}

pub(crate) fn spin_components<const N: usize>(
    train: &[[f64; N]],
    targets: &[[f64; 2]],
    test: &[[f64; N]],
) -> Result<Vec<[f64; 2]>> {
    if train.is_empty() || train.len() != targets.len() {
        return Err("missing or mismatched spin training rows".into());
    }
    let features: Vec<_> = train.iter().map(|a| a.map(|v| v as f32)).collect();
    let targets: Vec<_> = targets.iter().map(|&[a, b]| [a, b, 0., 0., 0.]).collect();
    const SIZE: usize = 120;
    let mut sums = vec![[0.; 2]; test.len()];
    for seed in seeds(42).take(SIZE) {
        let mut tree = Splitter {
            x: &features,
            y: &targets,
            start: 0,
            cols: 2,
            seed: seeds(seed).next().unwrap(),
            features: from_fn(|i| i),
            constants: [0; N],
            tree: Tree::default(),
            leaf_size: 5,
            depth_limit: train.len(),
            candidate_count: N,
        };
        tree.build(&mut (0..train.len()).collect::<Vec<_>>(), 0, 0);
        for (sum, x) in sums.iter_mut().zip(test) {
            let v = tree.tree.leaf(x, tree.tree.0.len())?;
            sum[0] += v[0];
            sum[1] += v[1];
        }
    }
    Ok(sums
        .into_iter()
        .map(|v| v.map(|n| n / SIZE as f64))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_uses_single_precision_features_and_a_double_precision_threshold() {
        let cut = 1. + f64::from(f32::EPSILON) * 0.75;
        let tree = Tree(
            vec![0, -2, -2],
            vec![cut, -2., -2.],
            vec![1, -1, -1],
            vec![2, -1, -1],
            vec![vec![1.5], vec![1.], vec![2.]],
        );
        // Just below the threshold, conversion to f32 pushes the input
        // above it. Rounding both input and threshold would miss the split.
        assert_eq!(tree.leaf(&[cut - f64::EPSILON], 9).unwrap(), &[2.]);
        assert_eq!(tree.leaf(&[1.], 9).unwrap(), &[1.]);
        assert!(tree.leaf(&[1.], 1).is_err());
        assert!(tree.leaf(&[], 9).is_err());
    }

    #[test]
    fn serialized_forest_preserves_predictions_and_rejects_cycles() {
        assert_eq!(seeds(42).next(), Some(1608637542));
        let mut rng = random::Rng::new(4);
        let x: Vec<Features> = (0..48).map(|_| from_fn(|_| rng.normal())).collect();
        let y: Vec<Launch> = (0..48).map(|_| from_fn(|_| rng.normal())).collect();
        let mut trees = fit(&x, &y, 29).unwrap();
        let restored: Forest = decode(&json!(trees)).unwrap();
        for row in &x {
            assert_eq!(
                predict(&trees, row).unwrap(),
                predict(&restored, row).unwrap()
            );
        }
        let t = &mut trees[0][0];
        t.2.fill(0);
        t.3.fill(0);
        assert!(predict(&trees, &x[0]).is_err());
    }
}

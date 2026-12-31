//! Histogram gradient boosting for archived contact and portrait studies.
//! Continuous finite features only, squared error, absolute error or log loss.
use super::Result;
const BINS: usize = 255;
#[derive(Clone, Copy)]
pub(crate) struct Params {
    pub iterations: usize,
    pub leaves: usize,
    pub minimum: usize,
    pub rate: f64,
    pub depth: usize,
    pub l2: f64,
    pub seed: u32,
    pub early_stopping: bool,
}

use crate::impact::contact::forest::Mt19937;

// The historical validation split and bin subsampling use independent
// generators with the first MT19937 draw from RandomState(42) as their seed.
fn shuffle_rng(seed: u32) -> Mt19937 {
    Mt19937::new(Mt19937::new(seed).draw())
}

fn split(y: &[f64], binary: bool, seed: u32) -> Result<(Vec<usize>, Vec<usize>)> {
    let n = y.len();
    let mut ids = (0..n).collect::<Vec<_>>();
    if n <= 10_000 {
        return Ok((ids, vec![]));
    }
    let mut rng = shuffle_rng(seed);
    let n_test = n.div_ceil(10);
    if !binary {
        rng.permute(&mut ids);
        return Ok((ids.split_off(n_test), ids));
    }
    let (mut zero, mut one): (Vec<_>, Vec<_>) = ids.into_iter().partition(|&i| y[i] == 0.);
    if zero.len().min(one.len()) < 2 {
        return Err("too few examples to stratify".into());
    }
    let n_train = n - n_test;
    let ideal = zero.len() as f64 / n as f64 * n_train as f64;
    let mut n_zero = ideal.round() as usize;
    if ideal.fract() == 0.5 {
        let mut tie = [0, 1];
        rng.permute(&mut tie);
        n_zero = ideal.floor() as usize + usize::from(tie[0] == 0);
    }
    rng.permute(&mut zero);
    rng.permute(&mut one);
    let mut validation = zero.split_off(n_zero);
    validation.extend(one.split_off(n_train - n_zero));
    zero.extend(one);
    rng.permute(&mut zero);
    rng.permute(&mut validation);
    Ok((zero, validation))
}

fn thresholds<const N: usize>(x: &[[f64; N]], ids: &[usize], seed: u32) -> [Vec<f64>; N] {
    let mut selected = ids.to_vec();
    if selected.len() > 200_000 {
        shuffle_rng(seed).permute(&mut selected);
        selected.truncate(200_000);
    }
    std::array::from_fn(|col| {
        let mut values = selected.iter().map(|&id| x[id][col]).collect::<Vec<_>>();
        values.sort_unstable_by(f64::total_cmp);
        let mut unique = values.clone();
        unique.dedup();
        if unique.len() <= BINS {
            unique.windows(2).map(|v| (v[0] + v[1]) * 0.5).collect()
        } else {
            (1..BINS)
                .map(|i| {
                    let k = (values.len() - 1) as f64 * ((i as f64 * (100. / BINS as f64)) / 100.);
                    (values[k.floor() as usize] + values[k.ceil() as usize]) * 0.5
                })
                .collect()
        }
    })
}

#[derive(Clone, Copy, Default)]
struct Stats {
    count: usize,
    gradient: f64,
    hessian: f64,
}

impl Stats {
    fn add(&mut self, b: Self) {
        self.count += b.count;
        self.gradient += b.gradient;
        self.hessian += b.hessian;
    }
    fn minus(self, b: Self) -> Self {
        Self {
            count: self.count - b.count,
            gradient: self.gradient - b.gradient,
            hessian: self.hessian - b.hessian,
        }
    }
    fn value(self, l2: f64) -> f64 {
        -self.gradient / (self.hessian + l2 + 1e-15)
    }
    fn loss(self, l2: f64) -> f64 {
        self.value(l2) * self.gradient
    }
}

struct Split {
    col: usize,
    cut: u8,
    gain: f64,
    left: Stats,
    right: Stats,
}
struct Candidate {
    index: usize,
    depth: usize,
    ids: Vec<usize>,
    hist: Vec<Stats>,
    split: Split,
}

struct Training<'a, const N: usize> {
    bins: &'a [[u8; N]],
    deriv: &'a [Stats],
    params: Params,
}

impl<const N: usize> Training<'_, N> {
    fn histogram(&self, ids: &[usize]) -> Vec<Stats> {
        let mut out = vec![Stats::default(); BINS * N];
        for &i in ids {
            let s = self.deriv[i];
            for (j, &bin) in self.bins[i].iter().enumerate() {
                out[j * BINS + bin as usize].add(s);
            }
        }
        out
    }

    fn candidate(
        &self,
        index: usize,
        ids: Vec<usize>,
        hist: Vec<Stats>,
        total: Stats,
        depth: usize,
    ) -> Option<Candidate> {
        let Params { l2, minimum, .. } = self.params;
        if depth >= self.params.depth || ids.len() < minimum * 2 {
            return None;
        }
        let mut gain = 0.;
        let mut best = None;
        for (col, bins) in hist.as_chunks::<BINS>().0.iter().enumerate() {
            let mut left = Stats::default();
            for (cut, &stats) in bins[..BINS - 1].iter().enumerate() {
                left.add(stats);
                if left.count < minimum || left.hessian < 1e-3 {
                    continue;
                }
                let right = total.minus(left);
                if right.count < minimum || right.hessian < 1e-3 {
                    break;
                }
                let delta = total.loss(l2) - left.loss(l2) - right.loss(l2);
                if delta > gain {
                    gain = delta;
                    best = Some(Split {
                        col,
                        cut: cut as u8,
                        gain,
                        left,
                        right,
                    });
                }
            }
        }
        best.map(|split| Candidate {
            index,
            depth,
            ids,
            hist,
            split,
        })
    }

    fn tree(&self, ids: &[usize], max_leaves: usize) -> Tree {
        let hist = self.histogram(ids);
        let mut root = Stats::default();
        for &s in &hist[..BINS] {
            root.add(s);
        }
        let mut tree = Tree(vec![Node::Leaf(0.)]);
        let mut candidates = self
            .candidate(0, ids.to_vec(), hist, root, 0)
            .into_iter()
            .collect::<Vec<_>>();
        for leaves in 1..max_leaves {
            let Some((best, _)) = candidates
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.split.gain.total_cmp(&b.split.gain))
            else {
                break;
            };
            let Candidate {
                index,
                depth,
                ids,
                mut hist,
                split,
            } = candidates.swap_remove(best);
            let Split {
                col,
                cut,
                left,
                right,
                ..
            } = split;
            let child = tree.0.len();
            tree.0[index] = Node::Branch { col, cut, child };
            tree.0
                .push(Node::Leaf(self.params.rate * left.value(self.params.l2)));
            tree.0
                .push(Node::Leaf(self.params.rate * right.value(self.params.l2)));
            if leaves + 1 == max_leaves {
                break;
            }
            let (a, b): (Vec<_>, Vec<_>) = ids.into_iter().partition(|&i| self.bins[i][col] <= cut);
            let small = self.histogram(if a.len() <= b.len() { &a } else { &b });
            for (s, &r) in hist.iter_mut().zip(&small) {
                *s = s.minus(r);
            }
            let (ha, hb) = if a.len() <= b.len() {
                (small, hist)
            } else {
                (hist, small)
            };
            candidates.extend(self.candidate(child, a, ha, left, depth + 1));
            candidates.extend(self.candidate(child + 1, b, hb, right, depth + 1));
        }
        tree
    }
}

enum Node {
    Branch { col: usize, cut: u8, child: usize },
    Leaf(f64),
}
struct Tree(Vec<Node>);
impl Tree {
    fn leaf(&self, x: &[u8]) -> usize {
        let mut node = 0;
        loop {
            match self.0[node] {
                Node::Leaf(_) => return node,
                Node::Branch { col, cut, child } => node = child + usize::from(x[col] > cut),
            }
        }
    }
    fn predict(&self, x: &[u8]) -> f64 {
        let Node::Leaf(v) = self.0[self.leaf(x)] else {
            unreachable!()
        };
        v
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Loss {
    Squared,
    Absolute,
    Binary,
}

pub(crate) struct Boost<const N: usize> {
    cuts: [Vec<f64>; N],
    initial: f64,
    trees: Vec<Tree>,
}

impl<const N: usize> Boost<N> {
    fn bins(&self, x: &[f64; N]) -> [u8; N] {
        std::array::from_fn(|i| self.cuts[i].partition_point(|&v| v < x[i]) as u8)
    }
    pub(crate) fn predict(&self, x: &[f64; N]) -> f64 {
        let bins = self.bins(x);
        self.trees
            .iter()
            .fold(self.initial, |v, t| v + t.predict(&bins))
    }

    pub(super) fn fit(
        x: &[[f64; N]],
        y: &[f64],
        objective: Loss,
        iterations: usize,
        leaves: usize,
        minimum: usize,
    ) -> Result<Self> {
        Self::train(
            x,
            y,
            objective,
            Params {
                iterations,
                leaves,
                minimum,
                rate: 0.1,
                depth: usize::MAX,
                l2: 0.,
                seed: if objective == Loss::Absolute { 33 } else { 42 },
                early_stopping: true,
            },
        )
    }
    pub(crate) fn regress(x: &[[f64; N]], y: &[f64], params: Params) -> Result<Self> {
        Self::train(x, y, Loss::Squared, params)
    }
    fn train(x: &[[f64; N]], y: &[f64], objective: Loss, params: Params) -> Result<Self> {
        let Params {
            iterations,
            leaves,
            minimum,
            seed,
            ..
        } = params;
        if x.is_empty()
            || N == 0
            || iterations == 0
            || minimum == 0
            || minimum > usize::MAX / 2
            || leaves < 2
            || !(params.rate > 0.
                && params.rate.is_finite()
                && params.depth > 0
                && params.l2.is_finite()
                && params.l2 >= 0.)
            || x.len() != y.len()
            || x.len() > u32::MAX as usize
            || x.iter().flatten().chain(y).any(|v| !v.is_finite())
        {
            return Err("missing or invalid boosting observations".into());
        }
        let binary = objective == Loss::Binary;
        let absolute = objective == Loss::Absolute;
        let (train, validation) = if params.early_stopping {
            split(y, binary, seed)?
        } else {
            ((0..y.len()).collect(), vec![])
        };
        let avg = train.iter().map(|&i| y[i]).sum::<f64>() / train.len() as f64;
        let initial = if binary {
            (avg / (1. - avg)).ln()
        } else if absolute {
            super::delivery::median(train.iter().map(|&i| y[i]).collect()).unwrap()
        } else {
            avg
        };
        if !initial.is_finite() {
            return Err("need examples of both contact types".into());
        }
        let mut model = Self {
            cuts: thresholds(x, &train, seed),
            initial,
            trees: vec![],
        };
        let bins = x.iter().map(|v| model.bins(v)).collect::<Vec<_>>();
        let mut raw = vec![initial; x.len()];
        let mut deriv = vec![Stats::default(); x.len()];
        let loss = |raw: &[f64]| {
            validation
                .iter()
                .map(|&i| {
                    let z = raw[i];
                    if binary {
                        z.max(0.) + (-z.abs()).exp().ln_1p() - y[i] * z
                    } else if absolute {
                        (z - y[i]).abs()
                    } else {
                        0.5 * (z - y[i]).powi(2)
                    }
                })
                .sum::<f64>()
                / validation.len() as f64
        };
        let mut scores = vec![];
        if !validation.is_empty() {
            scores.push(loss(&raw));
        }
        for _ in 0..iterations {
            for &i in &train {
                let (g, h) = if binary {
                    let p = 1. / (1. + (-raw[i]).exp());
                    (p - y[i], p * (1. - p))
                } else if absolute {
                    (if raw[i] > y[i] { 1. } else { -1. }, 1.)
                } else {
                    (raw[i] - y[i], 1.)
                };
                deriv[i] = Stats {
                    count: 1,
                    gradient: g as f32 as f64,
                    hessian: h as f32 as f64,
                };
            }
            let mut tree = Training {
                bins: &bins,
                deriv: &deriv,
                params,
            }
            .tree(&train, leaves);
            if absolute {
                // For absolute loss, the split uses signs and the terminal
                // update is the median residual among that leaf's examples.
                let mut values = vec![Vec::new(); tree.0.len()];
                for &i in &train {
                    values[tree.leaf(&bins[i])].push(y[i] - raw[i]);
                }
                for (node, errors) in tree.0.iter_mut().zip(values) {
                    if let Some(v) = super::delivery::median(errors) {
                        *node = Node::Leaf(params.rate * v);
                    }
                }
            }
            for (v, row) in raw.iter_mut().zip(&bins) {
                *v += tree.predict(row);
            }
            model.trees.push(tree);
            if !validation.is_empty() {
                scores.push(loss(&raw));
                let n = scores.len();
                if n >= 11 && scores[n - 10..].iter().all(|&s| s >= scores[n - 11] - 1e-7) {
                    break;
                }
            }
        }
        Ok(model)
    }
}

/// Swift evaluates a mean of trees in preorder. Convert additive updates to
/// the same mean by repeating the intercept and scaling one column at a time.
pub(crate) fn pack<const N: usize>(models: &[Boost<N>]) -> Result<super::dual::FlatForest> {
    use super::dual::FlatForest;
    let count = models.iter().map(|m| m.trees.len()).sum::<usize>();
    if !(1..=4096).contains(&count) || !matches!(models.len(), 1 | 2) {
        return Err("unsupported number of heads or trees".into());
    }
    let mut out = FlatForest {
        nodes: Vec::new(),
        roots: Vec::with_capacity(count),
    };
    let intercepts = models.iter().map(|m| m.initial).collect::<Vec<_>>();
    for (column, model) in models.iter().enumerate() {
        for tree in &model.trees {
            let root = out.nodes.len();
            out.roots.push(root as i64);
            // Right-child records follow the entire left subtree.
            let mut stack = vec![(0, None, 0)];
            while let Some((index, parent, depth)) = stack.pop() {
                if depth > 14 {
                    return Err("unsupported depth in native portrait tree".into());
                }
                let id = out.nodes.len();
                if let Some(parent) = parent {
                    let branch: &mut Vec<f64> = &mut out.nodes[parent];
                    branch[3] = id as f64;
                }
                let mut node = vec![-1., 0., root as f64, root as f64];
                node.extend(&intercepts);
                match tree.0[index] {
                    Node::Leaf(value) => node[4 + column] += count as f64 * value,
                    Node::Branch { col, cut, child } => {
                        node[0] = col as f64;
                        node[1] = model.cuts[col][cut as usize];
                        node[2] = (id + 1) as f64;
                        stack.push((child + 1, Some(id), depth + 1));
                        stack.push((child, None, depth + 1));
                    }
                }
                out.nodes.push(node);
            }
        }
    }
    Ok(out)
}

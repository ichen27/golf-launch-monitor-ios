//! Source-balanced candidate classification. Training labels influence the
//! weights of examples but are never part of a descriptor.
use super::*;
use crate::impact::contact::forest::{ForestSpec, Regression};
#[derive(Default)]
pub struct Pack<const N: usize> {
    pub x: Vec<[f64; N]>,
    pub labels: Vec<bool>,
}
#[derive(serde::Serialize)]
pub struct Model<const N: usize>(Regression<1>);
impl<const N: usize> Model<N> {
    pub fn predict(&self, x: &[f64; N]) -> Result<f64> {
        Ok(self.0.predict(x)?[0])
    }
}
pub fn learn<const N: usize>(groups: &[(f64, &Pack<N>)], seed: u32) -> Result<Model<N>> {
    if N == 0 || (groups.iter().map(|g| g.0).sum::<f64>() - 1.).abs() > 1.001e-5 {
        return Err("source weights must sum to one".into());
    }
    let mut train = vec![];
    let mut targets = vec![];
    for &(weight, p) in groups {
        if !weight.is_finite() || weight <= 0. || p.labels.len() != p.x.len() {
            return Err("invalid source or weights".into());
        }
        let n = p.labels.iter().filter(|x| **x).count();
        let m = p.labels.len() - n;
        if n == 0 || m == 0 {
            return Err("need both positive and negative proposals".into());
        }
        train.extend_from_slice(&p.x);
        targets.extend(p.labels.iter().map(|&v| {
            (
                v,
                if v {
                    weight * 0.25 / n as f64
                } else {
                    weight * 0.75 / m as f64
                },
            )
        }))
    }
    Ok(Model(
        ForestSpec {
            size: 96,
            seed,
            leaf_size: 2,
            depth: 12,
            candidates: (N as f64).sqrt() as usize,
        }
        .classify(&train, &targets)?,
    ))
}

use image::{Candidates, Spot, BASIC, FULL};
use motion::Frame;
pub type Ensemble<const N: usize> = BTreeMap<String, Vec<Model<N>>>;
pub type Packs<const N: usize> = BTreeMap<String, Pack<N>>;
pub fn fit_archived<const N: usize>(packs: &Packs<N>, trail: bool) -> Result<Ensemble<N>> {
    let groups: Vec<(&str, Vec<(&str, f64)>)> = if N == BASIC {
        vec![
            ("phone", vec![("phone-real", 1.)]),
            (
                "raw",
                vec![("phone-real", 0.5), ("paired-raw", 0.4), ("omni-raw", 0.1)],
            ),
            (
                "finished",
                vec![
                    ("phone-real", 0.5),
                    ("paired-finished", 0.4),
                    ("omni-finished", 0.1),
                ],
            ),
        ]
    } else if trail {
        vec![
            ("base", vec![("real", 0.5), ("indoor", 0.5)]),
            (
                "room",
                vec![("real", 0.5), ("indoor", 0.25), ("room", 0.25)],
            ),
        ]
    } else {
        vec![
            ("real", vec![("real", 1.)]),
            ("simple", vec![("real", 0.5), ("simple", 0.5)]),
            ("indoor", vec![("real", 0.5), ("indoor", 0.5)]),
        ]
    };
    let mut out = Ensemble::new();
    for (name, mix) in groups {
        let weights = mix
            .iter()
            .map(|(k, w)| {
                Ok((
                    *w,
                    packs.get(*k).ok_or_else(|| format!("missing source {k}"))?,
                ))
            })
            .collect::<Result<Vec<_>>>()?;
        let trees = SEEDS
            .iter()
            .map(|&s| learn(&weights, s))
            .collect::<Result<Vec<_>>>()?;
        out.insert(name.to_string(), trees);
    }
    Ok(out)
}
fn location([x, y, r]: Spot, score: f64) -> Value {
    json!({"point":[x,y],"radius":r,"score":score})
}
fn median_prediction<const N: usize>(trees: &[Model<N>], x: &[f64; N]) -> Result<f64> {
    if trees.is_empty() {
        return Err("empty tree ensemble".into());
    }
    let mut values = trees
        .iter()
        .map(|t| t.predict(x))
        .collect::<Result<Vec<_>>>()?;
    Ok(median(&mut values))
}
pub fn detect(f: &Frame, dy: usize, models: &Ensemble<BASIC>) -> Result<Value> {
    let Candidates { spots, rows } = image::basic(f)?;
    let mut out = json!({});
    for (arm, trees) in models {
        if trees.len() != 3 {
            return Err("expected three seeds".into());
        }
        let mut votes = vec![];
        for (seed, model) in SEEDS.into_iter().zip(trees) {
            let (mut best, mut result) = (-1., Value::Null);
            for (&[x, y, r], v) in spots.iter().zip(&rows) {
                let score = model.predict(v)?;
                if score > best {
                    best = score;
                    result = location([x, y + dy as f64, r], score)
                }
            }
            out[format!("{arm}-{seed}")] = result.clone();
            votes.push((best, result))
        }
        votes.sort_by(|a, b| a.0.total_cmp(&b.0));
        out[arm] = votes.swap_remove(1).1
    }
    Ok(out)
}
fn prior(f: &Frame, [x, y, _]: Spot, view: &str) -> f64 {
    let dy = y / f.height as f64 - if view == "behind" { 0.75 } else { 0.55 };
    (-2.8 * (x / f.width as f64 - 0.5).powi(2) - 2.1 * dy * dy).exp()
}
pub fn predict(f: &Frame, view: &str, models: &Ensemble<FULL>) -> Result<Value> {
    let Candidates { spots, rows } = image::extract(f, view, false)?;
    let mut out = json!({});
    for (arm, trees) in models {
        let (mut best, mut result) = (-1., Value::Null);
        for (&p, x) in spots.iter().zip(&rows) {
            let s = median_prediction(trees, x)?;
            let rank = s * prior(f, p, view);
            if rank > best {
                best = rank;
                result = location(p, s)
            }
        }
        out[arm] = result
    }
    Ok(out)
}
pub fn consensus(rows: &[Vec<[f64; 4]>]) -> Value {
    let mut best = Value::Null;
    let mut best_rank = -1.;
    for &[x, y, ..] in rows.iter().flatten() {
        let votes = rows
            .iter()
            .filter_map(|r| {
                r.iter()
                    .filter(|v| (v[0] - x).hypot(v[1] - y) <= 4.)
                    .rev()
                    .max_by(|a, b| a[3].total_cmp(&b[3]))
            })
            .collect::<Vec<_>>();
        let [cx, cy, r]: Spot =
            std::array::from_fn(|k| median(&mut votes.iter().map(|v| v[k]).collect::<Vec<_>>()));
        let peak = votes.iter().map(|v| v[3]).fold(0., f64::max);
        let quality =
            0.65 * peak + 0.35 * votes.iter().map(|v| v[3]).sum::<f64>() / votes.len() as f64;
        let bias = (-7. * ((cx / 960. - 0.5).powi(2) + (cy / 540. - 0.65).powi(2))
            - 0.4 * (r / 8.).ln().powi(2))
        .exp();
        let rank = quality * bias * (0.55 + 0.45 * votes.len() as f64 / rows.len() as f64);
        if rank > best_rank {
            best = location([cx, cy, r], quality);
            best["votes"] = json!(votes.len());
            best["rank"] = json!(rank);
            best_rank = rank;
        }
    }
    if best_rank >= 0.18 && best["score"].as_f64().unwrap_or(0.) >= 0.32 {
        best
    } else {
        Value::Null
    }
}
pub fn cap_support(f: &Frame, p: Spot, orange: bool) -> f64 {
    let mut hits = 0;
    for i in 0..15 {
        let angle = (199. + 142. * i as f64 / 14.).to_radians();
        let a = image::sample(f, p, 0.63, angle);
        let b = image::sample(f, p, 1.3, angle);
        let red = |v: [f64; 3]| v[0] - v[1].max(v[2]);
        let lo = a.into_iter().fold(255., f64::min);
        let hi = a.into_iter().fold(0., f64::max);
        let ok = if orange {
            red(a) > 64. && red(a) - red(b) > 46.
        } else {
            lo > 180. && hi - lo < 35. && a.iter().zip(b).map(|(u, v)| u - v).sum::<f64>() > 54.
        };
        if ok {
            hits += 1
        }
    }
    hits as f64 / 15.
}
pub fn cover(score: f64, white: f64, orange: f64, [_, y, r]: Spot) -> f64 {
    let red = if r >= 4. && y >= 270. {
        ((orange - 0.60) / 0.34).clamp(0., 1.)
    } else {
        0.
    };
    let neutral = if white >= 0.48 && score >= 0.64 {
        score
    } else {
        0.
    };
    neutral.max(if score >= 0.055 && red > 0. {
        score + 0.79 * (1. - score) * red
    } else {
        0.
    })
}
pub fn locate(
    frames: &[&Frame],
    models: &Ensemble<FULL>,
    refine: bool,
    combined: bool,
) -> Result<Value> {
    if frames.len() != 3 || frames.iter().any(|v| (v.width, v.height) != (960, 540)) {
        return Err("need three 960x540 address frames".into());
    }
    let mut observations: BTreeMap<&str, Vec<Vec<[f64; 4]>>> = BTreeMap::new();
    for &f in frames {
        let c = image::extract(f, "trail", true)?;
        let support = c
            .spots
            .iter()
            .map(|&p| {
                (
                    cap_support(f, p, false),
                    if refine { cap_support(f, p, true) } else { 0. },
                )
            })
            .collect::<Vec<_>>();
        for (arm, trees) in models {
            let mut candidates = vec![];
            for ((&p, x), &(white, red)) in c.spots.iter().zip(&c.rows).zip(&support) {
                let mut s = median_prediction(trees, x)?;
                if s >= 0.055 {
                    s += 0.46 * (1. - s) * ((white - 0.75) * 4.).clamp(0., 1.)
                }
                if refine {
                    let v = cover(s, white, red, p);
                    s = if combined { s.max(v) } else { v }
                }
                if s >= 0.12 {
                    candidates.push([p[0], p[1], p[2], s])
                }
            }
            candidates.sort_by(|a, b| b[3].total_cmp(&a[3]));
            candidates.truncate(36);
            observations.entry(arm).or_default().push(candidates)
        }
    }
    let mut out = json!({});
    for (arm, rows) in observations {
        out[arm] = consensus(&rows)
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_bad_weights_and_single_class() -> Result<()> {
        let mut pack = Pack {
            x: vec![[1., 1.]; 4],
            labels: vec![false; 4],
        };
        assert!(learn(&[(1., &pack)], 41).is_err());
        pack.labels[3] = true;
        assert!(learn(&[(0.8, &pack)], 41).is_err());
        let model = learn(&[(0.6, &pack), (0.4, &pack)], 41)?;
        assert!((model.predict(&[1., 1.])? - 0.25).abs() < 1e-12);
        Ok(())
    }
    #[test]
    fn lower_edge_occlusion_and_bright_controls() -> Result<()> {
        let mut f = Frame {
            width: 200,
            height: 140,
            bytes: vec![0; 200 * 140 * 3],
        };
        assert!(image::basic(&f)?.spots.is_empty());
        assert!(image::extract(&f, "above", false).is_err());
        let disc = |f: &mut Frame, x0: usize, y0: usize, r: usize, v: [u8; 3]| {
            for y in y0 - r..=y0 + r {
                for x in x0 - r..=x0 + r {
                    if x.abs_diff(x0).pow(2) + y.abs_diff(y0).pow(2) <= r * r {
                        let k = (y * f.width + x) * 3;
                        f.bytes[k..k + 3].copy_from_slice(&v)
                    }
                }
            }
        };
        disc(&mut f, 50, 40, 6, [250; 3]);
        disc(&mut f, 130, 70, 6, [120; 3]);
        let candidates = image::basic(&f)?;
        let mut pack = Pack::default();
        candidates.examples(&mut pack, Some([50., 40.]));
        assert_eq!(pack.labels.iter().filter(|x| **x).count(), 1);
        assert!(pack.x.len() > 1);
        f.bytes.fill(100);
        disc(&mut f, 110, 94, 9, [248; 3]);
        for y in 96..104 {
            f.bytes[(y * 200 + 90) * 3..(y * 200 + 121) * 3].fill(22)
        }
        let c = image::extract(&f, "behind", false)?;
        assert!(c
            .spots
            .iter()
            .any(|[x, y, _]| (x - 110.).hypot(y - 94.) < 1.5));
        assert_eq!(c.rows.len(), c.spots.len());
        assert!(c.rows.iter().flatten().all(|v| v.is_finite()));
        assert!(prior(&f, [100., 80., 5.], "trail") > prior(&f, [50., 80., 5.], "trail"));
        f.bytes.fill(80);
        disc(&mut f, 110, 94, 9, [242, 60, 33]);
        assert_eq!(cap_support(&f, [110., 94., 9.], true), 1.);
        f.bytes.as_chunks_mut::<3>().0.fill([242, 60, 33]);
        assert_eq!(cap_support(&f, [110., 94., 9.], true), 0.);
        Ok(())
    }
    #[test]
    fn single_frame_glare_gets_one_vote() {
        let glare = [430., 350., 7., 0.81];
        let ball = [480., 350., 8., 0.75];
        let mut a = vec![glare; 15];
        a.push(ball);
        let r = consensus(&[a, vec![ball], vec![ball]]);
        assert_eq!(r["votes"], 3);
        assert_eq!(r["point"], json!([480., 350.]));
        assert_eq!(cover(0.3, 0., 1., [20., 80., 8.]), 0.);
        assert!(cover(0.3, 0., 1., [20., 350., 8.]) > 0.75);
    }
}

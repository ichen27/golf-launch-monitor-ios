use super::{digest, load_frozen, station, FILES};
use crate::{
    impact::contact::forest::{ForestSpec, Mt19937},
    npz::{Reader, Writer},
    spin_evidence::{Pair, Result},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{array::from_fn, collections::BTreeMap, fs, path::Path};

pub const SEED: u32 = 58199;
pub type Features = [f64; 99];
pub type Targets = [f64; 14];

#[derive(Serialize, Deserialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub struct Prediction {
    pub values: Targets,
    pub launch_spin: Pair,
    pub calibrated: Pair,
    pub geometry: [f64; 3],
}

impl Prediction {
    pub fn valid(&self) -> bool {
        self.values
            .iter()
            .chain(&self.calibrated)
            .chain(&self.launch_spin)
            .chain(&self.geometry)
            .all(|v| v.is_finite())
    }
}

pub struct FlatForest {
    pub(crate) nodes: Vec<Vec<f64>>,
    pub(crate) roots: Vec<i64>,
}
impl FlatForest {
    pub fn fit<const N: usize, const M: usize>(
        x: &[[f64; N]],
        y: &[[f64; M]],
        seed: u32,
        leaf_size: usize,
    ) -> Result<Self> {
        let spec = ForestSpec {
            size: 52,
            seed,
            leaf_size,
            depth: 14,
            candidates: ((N as f64 * 0.62) as usize).max(1),
        };
        let fit = spec.fit(x, y)?;
        let mut nodes = vec![];
        let mut roots = vec![];
        for t in fit.trees() {
            let start = nodes.len() as i64;
            roots.push(start);
            for n in t {
                let mut row = vec![
                    n.feature as f64,
                    n.threshold,
                    (start + n.left as i64) as f64,
                    (start + n.right as i64) as f64,
                ];
                row.extend_from_slice(n.values);
                nodes.push(row);
            }
        }
        Ok(Self { nodes, roots })
    }

    fn load(r: &mut Reader, key: &str, width: usize) -> Result<Self> {
        let nodes = r.matrix(&format!("{key}Nodes"))?;
        let roots = r.integers(&format!("{key}Roots"))?;
        if roots.first() != Some(&0)
            || roots.windows(2).any(|pair| pair[0] >= pair[1])
            || roots.last().is_none_or(|&i| i as usize >= nodes.len())
            || nodes.iter().any(|row| {
                row.len() != 4 + width || row.iter().any(|v| !v.is_finite()) || row[0].fract() != 0.
            })
        {
            return Err("invalid frozen tree dimensions".into());
        }
        for (i, &root) in roots.iter().enumerate() {
            let end = roots.get(i + 1).copied().unwrap_or(nodes.len() as i64) as usize;
            for (at, node) in nodes.iter().enumerate().take(end).skip(root as usize) {
                if node[0] >= 0.
                    && node[2..4]
                        .iter()
                        .any(|&j| j.fract() != 0. || j as usize <= at || j as usize >= end)
                {
                    return Err("invalid frozen branch".into());
                }
            }
        }
        Ok(Self { nodes, roots })
    }

    pub fn apply<const M: usize>(&self, x: &[f64]) -> Result<[f64; M]> {
        let mut sums = [0.; M];
        for &start in &self.roots {
            let mut at = start as usize;
            let mut leaf = None;
            for _ in 0..15 {
                let node = self.nodes.get(at).ok_or("invalid branch")?;
                if node[0] < 0. {
                    leaf = Some(node);
                    break;
                }
                let value = *x.get(node[0] as usize).ok_or("missing feature")? as f32;
                at = node[2 + usize::from(value as f64 > node[1])] as usize;
            }
            let values = &leaf.ok_or("tree exceeds model depth")?[4..];
            if values.len() != M {
                return Err("wrong target dimension".into());
            }
            for (s, v) in sums.iter_mut().zip(values) {
                *s += v;
            }
        }
        Ok(sums.map(|v| v / self.roots.len() as f64))
    }
}

pub type Heads = BTreeMap<String, FlatForest>;

pub(crate) fn fit_head(x: &[Features], y: &[Targets]) -> Result<Heads> {
    let mut out = Heads::new();
    let launch = x
        .iter()
        .map(|row| from_fn::<_, 19, _>(|i| row[i]))
        .collect::<Vec<_>>();
    for i in 0..10 {
        let values = y.iter().map(|row| [row[i]]).collect::<Vec<_>>();
        let seed = SEED + i as u32;
        let model = if i < 3 {
            FlatForest::fit(&launch, &values, seed, 4)?
        } else {
            FlatForest::fit(x, &values, seed, 4)?
        };
        out.insert(format!("target{i}"), model);
    }
    Ok(out)
}

pub fn preliminary(models: &Heads, x: &Features) -> Result<[f64; 10]> {
    let mut row = [0.; 10];
    for (i, v) in row.iter_mut().enumerate() {
        *v = models
            .get(&format!("target{i}"))
            .ok_or("missing target")?
            .apply::<1>(x)?[0];
    }
    Ok(row)
}

pub fn spin_input(head: [f64; 10], x: &Features, club: bool) -> Vec<f64> {
    let [speed, loft, direction, v, dynamic, path, face, attack, side, height] = head;
    let mut base = vec![
        speed,
        loft,
        direction,
        x[13],
        speed * loft.to_radians().sin(),
    ];
    if club {
        base.extend([
            v,
            dynamic,
            path,
            face,
            attack,
            side,
            height,
            dynamic - attack,
            face - path,
            v * (dynamic - attack).to_radians().sin(),
            v * (face - path).to_radians().sin(),
            speed / v.max(1.),
            loft - dynamic,
            direction - face,
        ]);
    }
    base
}

fn spin_fits<const N: usize>(
    heads: &mut Heads,
    key: &str,
    x: &[Features],
    y: &[Targets],
    delivered: &[[f64; 10]],
) -> Result<()> {
    let samples = x
        .iter()
        .zip(delivered)
        .map(|(row, &d)| {
            spin_input(d, row, N > 5)
                .try_into()
                .map_err(|_| "wrong spin feature width".to_owned())
        })
        .collect::<Result<Vec<[f64; N]>>>()?;
    let rate = y.iter().map(|r| [r[10]]).collect::<Vec<_>>();
    let axis = y
        .iter()
        .map(|r| {
            let (s, c) = r[11].to_radians().sin_cos();
            [s, c]
        })
        .collect::<Vec<_>>();
    heads.insert(
        format!("{key}Rate"),
        FlatForest::fit(&samples, &rate, SEED + 11, 4)?,
    );
    heads.insert(
        format!("{key}Axis"),
        FlatForest::fit(&samples, &axis, SEED + 12, 4)?,
    );
    Ok(())
}

pub struct Model {
    pub heads: Heads,
    pub blend: [f64; 3],
    pub flight: Value,
}

impl Model {
    pub fn load(dir: &Path, mode: &str) -> Result<Self> {
        let (mut reader, blend, flight) = load_frozen(dir, mode)?;
        let mut heads = Heads::new();
        for k in (0..10)
            .map(|i| format!("target{i}"))
            .chain(["launchRate", "launchAxis", "contactRate", "contactAxis"].map(String::from))
        {
            let width = if k.ends_with("Axis") { 2 } else { 1 };
            heads.insert(k.clone(), FlatForest::load(&mut reader, &k, width)?);
        }
        Ok(Self {
            heads,
            blend,
            flight,
        })
    }

    pub fn save(&self, dir: &Path, mode: &str) -> Result<()> {
        let camera = station(mode)?;
        let mut writer = Writer::create(&dir.join("delivery.npz"))?;
        for (key, tree) in &self.heads {
            writer.matrix(&format!("{key}Nodes"), &tree.nodes)?;
            writer.integers(&format!("{key}Roots"), &tree.roots)?;
        }
        writer.finish()?;
        let mut hashes = json!({});
        for name in FILES {
            hashes[name] = json!(digest(&dir.join(name))?);
        }
        let manifest = json!({"version":1,"mode":mode,"station":camera,"blend":self.blend,"seed":SEED,"flight":self.flight,"sha256":hashes});
        let file = fs::File::create_new(dir.join("frozen.json")).map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(file, &manifest).map_err(|e| e.to_string())
    }

    /// Historical reproduction only. Choose shrinkage on development rows,
    /// then learn spin on out-of-fold predictions of the ten delivery fields.
    pub fn fit_archived(
        x: &[Features],
        y: &[Targets],
        dev: &[Features],
        reference: &[Targets],
        flight: Value,
    ) -> Result<Self> {
        if x.len() < 32
            || x.len() != y.len()
            || dev.is_empty()
            || dev.len() != reference.len()
            || x.iter()
                .chain(dev)
                .flatten()
                .chain(y.iter().chain(reference).flatten())
                .any(|v| !v.is_finite())
        {
            return Err("insufficient or malformed dual observations".into());
        }
        let mut heads = fit_head(x, y)?;
        let held = dev
            .iter()
            .map(|row| preliminary(&heads, row))
            .collect::<Result<Vec<_>>>()?;
        let blend = from_fn(|j| {
            (0..=10)
                .map(|k| k as f64 / 10.)
                .min_by(|&a, &b| {
                    let loss = |w: f64| {
                        dev.iter()
                            .zip(&held)
                            .zip(reference)
                            .map(|((raw, p), r)| (raw[j] + (p[j] - raw[j]) * w - r[j]).abs())
                            .sum::<f64>()
                    };
                    loss(a).total_cmp(&loss(b))
                })
                .unwrap()
        });
        let n = x.len();
        let mut order = (0..n).collect::<Vec<_>>();
        Mt19937::new(SEED).permute(&mut order);
        let mut cross = vec![[0.; 10]; n];
        let mut start = 0;
        for fold in 0..3 {
            let end = start + n / 3 + usize::from(fold < n % 3);
            let mut masked = vec![false; n];
            for &i in &order[start..end] {
                masked[i] = true;
            }
            let (mut a, mut b) = (vec![], vec![]);
            for i in 0..n {
                if !masked[i] {
                    a.push(x[i]);
                    b.push(y[i]);
                }
            }
            let fitted = fit_head(&a, &b)?;
            for &i in &order[start..end] {
                let mut head = preliminary(&fitted, &x[i])?;
                for j in 0..3 {
                    head[j] = x[i][j] + blend[j] * (head[j] - x[i][j]);
                }
                cross[i] = head;
            }
            start = end;
        }
        spin_fits::<5>(&mut heads, "launch", x, y, &cross)?;
        spin_fits::<19>(&mut heads, "contact", x, y, &cross)?;
        Ok(Self {
            heads,
            blend,
            flight,
        })
    }

    pub(crate) fn spin(&self, key: &str, x: &[f64]) -> Result<Pair> {
        let [rpm] = self
            .heads
            .get(&format!("{key}Rate"))
            .ok_or("missing rate")?
            .apply(x)?;
        let [s, c] = self
            .heads
            .get(&format!("{key}Axis"))
            .ok_or("missing axis")?
            .apply(x)?;
        Ok([rpm, s.atan2(c).to_degrees()])
    }

    pub fn estimate(&self, x: &[Features]) -> Result<Vec<Prediction>> {
        if x.is_empty() {
            return Ok(vec![]);
        }
        let mut shots = vec![];
        let mut result = vec![];
        for row in x {
            let mut head = preliminary(&self.heads, row)?;
            for i in 0..3 {
                head[i] = row[i] + self.blend[i] * (head[i] - row[i]);
            }
            let spin = self.spin("contact", &spin_input(head, row, true))?;
            let launch_spin = self.spin("launch", &spin_input(head, row, false))?;
            shots.push([head[0], head[1], head[2], spin[0], spin[1]]);
            let mut values = [0.; 14];
            values[..10].copy_from_slice(&head);
            values[10..12].copy_from_slice(&spin);
            result.push(Prediction {
                values,
                launch_spin,
                calibrated: [0.; 2],
                geometry: [row[0], row[1], row[2]],
            });
        }
        let settings = self.flight.as_object().ok_or("invalid flight settings")?;
        if settings.iter().any(|(k, v)| {
            !matches!(k.as_str(), "drag" | "lift")
                || !v.as_f64().is_some_and(|z| (75.0..=125.).contains(&z))
        }) {
            return Err("invalid drag or lift setting".into());
        }
        let scales = ["drag", "lift"].map(|k| self.flight[k].as_f64().unwrap_or(100.));
        let mut config = vec![[100.; 2]; shots.len()];
        config.extend(vec![scales; shots.len()]);
        shots.extend_from_within(..);
        let solved = crate::flight_calibration::engine(&shots, &config)?;
        for (i, row) in result.iter_mut().enumerate() {
            row.values[12] = solved[i][0];
            row.values[13] = solved[i][2];
            let calibrated = solved[i + x.len()];
            row.calibrated = [calibrated[0], calibrated[2]];
        }
        Ok(result)
    }
}

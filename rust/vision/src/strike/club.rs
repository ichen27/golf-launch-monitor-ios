//! Club proposal review on three aligned luma crops, plus nearby negatives.
use super::*;
use network::{Layer, Network};
use scene::{FPS, FRAMES, HEIGHT, WIDTH};
use tch::{
    nn::{AdamW, OptimizerConfig},
    Device, Kind, Reduction, Tensor,
};
const KEYS: [&str; 4] = ["club_mps", "path_deg", "face_deg", "lateral_mm"];
const SCALES: [f64; 4] = [1.5, 3., 1.5, 6.];
const SIDE: usize = 32;
const COUNT: usize = 3 * SIDE * SIDE;
#[derive(Clone)]
pub struct Example {
    pub head: Vec<u8>,
    pub negative: Vec<u8>,
    pub wood: bool,
    pub residual: [f64; 4],
}
pub struct Data {
    values: Tensor,
    classes: Tensor,
    expected: Tensor,
    mask: Tensor,
}
pub fn validate(row: &Value, split: &str) -> Result<()> {
    check_split(split)?;
    let b = base(split)?;
    if row["split"] != split
        || row["ref"]["panel"] != "core"
        || !(b..b + 9000).contains(&seed(row)?)
        || number(row, "tilt")? != 58.
        || number(row, "shutter")? != 6000.
    {
        return Err("expected disjoint core train/dev seeds at 58 degrees and 1/6000 s".into());
    }
    Ok(())
}
fn crop(frame: &[u8], x: f64, y: f64, d: f64, dst: &mut Vec<u8>) {
    let step = d / 8.;
    for j in 0..SIDE {
        let v = (y + 0.5 + (j as f64 - 15.5) * step)
            .floor()
            .clamp(0., (HEIGHT - 1) as f64) as usize;
        for i in 0..SIDE {
            let u = (x + 0.5 + (i as f64 - 22.5) * step)
                .floor()
                .clamp(0., (WIDTH - 1) as f64) as usize;
            dst.push(frame[v * WIDTH + u])
        }
    }
}
pub fn images(
    p: &Value,
    mut frame: impl FnMut(usize) -> Result<Vec<u8>>,
) -> Result<Option<(Vec<u8>, Vec<u8>)>> {
    let Some(points) = p["clubPoints"].as_array().filter(|v| v.len() >= 3) else {
        return Ok(None);
    };
    let d = p["rest"][2].as_f64().ok_or("missing resting diameter")?;
    if !(13.0..=23.).contains(&d) {
        return Ok(None);
    }
    let mut indices = vec![];
    let mut last = 0;
    for v in &points[points.len() - 3..] {
        let [x, y, t, _]: [f64; 4] = serde_json::from_value(v.clone())?;
        let k = (t * FPS).round_ties_even() as usize;
        if k <= last
            || k >= FRAMES
            || !(0.0..WIDTH as f64).contains(&x)
            || !(0.0..HEIGHT as f64).contains(&y)
        {
            return Ok(None);
        }
        last = k;
        indices.push((k, x, y))
    }
    let (mut head, mut neg) = (Vec::with_capacity(COUNT), Vec::with_capacity(COUNT));
    for (k, x, y) in indices {
        let pixels = frame(k)?;
        if pixels.len() != HEIGHT * WIDTH {
            return Err("incomplete rendered frame".into());
        }
        crop(&pixels, x, y, d, &mut head);
        crop(
            &pixels,
            x,
            y + if y > 6. * d { -5. * d } else { 5. * d },
            d,
            &mut neg,
        )
    }
    Ok(Some((head, neg)))
}
pub fn collect(rows: &[Value], split: &str) -> Result<(Vec<Example>, usize)> {
    let mut seen = std::collections::BTreeSet::new();
    let mut examples = vec![];
    for row in rows {
        if row["ref"]["panel"] != "core" {
            continue;
        }
        validate(row, split)?;
        let id = seed(row)?;
        if !seen.insert(id) {
            return Err("Duplicate seed".into());
        }
        let p = &row["pred"];
        if p["clubPoints"].as_array().is_none_or(Vec::is_empty) {
            continue;
        }
        let b = scene::render(&scene::make_shot(id, "core")?, 58., 1. / 6000.)?;
        let Some((head, negative)) = images(p, |k| b.frame(k))? else {
            continue;
        };
        let mut residual = [0.; 4];
        for (out, k) in residual.iter_mut().zip(KEYS) {
            *out = number(&row["ref"], k)? - number_or(p, k, f64::NAN)
        }
        examples.push(Example {
            head,
            negative,
            wood: row["ref"]["club"] == "driver",
            residual,
        })
    }
    if examples.is_empty() {
        return Err("no eligible tracked club images".into());
    }
    Ok((examples, seen.len()))
}
pub fn tensors(rows: &[Example]) -> Result<Data> {
    let n = rows.len();
    if n == 0
        || rows
            .iter()
            .any(|v| v.head.len() != COUNT || v.negative.len() != COUNT)
    {
        return Err("expected aligned 3x32x32 images".into());
    }
    let data = rows
        .iter()
        .flat_map(|r| &r.head)
        .chain(rows.iter().flat_map(|r| &r.negative))
        .copied()
        .collect::<Vec<_>>();
    let values = Tensor::from_slice(&data)
        .view([2 * n as i64, 3, 32, 32])
        .to_kind(Kind::Float);
    let values = (&values - values.mean_dim(&[2_i64, 3][..], true, Kind::Float)) / 64.;
    let mut y = rows
        .iter()
        .map(|r| 1 + i64::from(r.wood))
        .collect::<Vec<_>>();
    y.resize(2 * n, 0);
    let classes = Tensor::from_slice(&y);
    let mut target = vec![];
    let mut valid = vec![];
    for row in rows {
        for (v, s) in row.residual.into_iter().zip(SCALES) {
            valid.push(v.is_finite());
            target.push(if v.is_finite() {
                (v / s).clamp(-3., 3.) as f32
            } else {
                0.
            })
        }
    }
    Ok(Data {
        values,
        classes,
        expected: Tensor::from_slice(&target).view([n as i64, 4]),
        mask: Tensor::from_slice(&valid).view([n as i64, 4]),
    })
}
pub fn train(data: &Data, large: bool, epochs: usize) -> Result<Network> {
    tch::manual_seed(713);
    let model = Network::club(large);
    let mut opt = AdamW::default().build(&model.store, 0.003)?;
    let n = data.classes.size()[0] / 2;
    for epoch in 0..epochs {
        opt.set_lr(0.0015 * (1. + (std::f64::consts::PI * epoch as f64 / epochs as f64).cos()));
        for pos in Tensor::randperm(n, (Kind::Int64, Device::Cpu)).split(48, 0) {
            let ids = Tensor::cat(&[&pos, &(&pos + n)], 0);
            let x = data.values.index_select(0, &ids);
            let multiplier =
                Tensor::rand([ids.size()[0], 1, 1, 1], (Kind::Float, Device::Cpu)) * 0.4 + 0.8;
            let pred = model.predict(&(&x * multiplier + x.randn_like() * 0.03));
            let class = pred.narrow(1, 0, 3).cross_entropy_loss::<Tensor>(
                &data.classes.index_select(0, &ids),
                None,
                Reduction::Mean,
                -100,
                0.015,
            );
            let delta = pred
                .narrow(0, 0, pos.size()[0])
                .narrow(1, 3, 4)
                .smooth_l1_loss(&data.expected.index_select(0, &pos), Reduction::None, 1.);
            let support = data.mask.index_select(0, &pos);
            let loss = class
                + (delta * &support).sum(Kind::Float) * 2. / support.sum(Kind::Float).clamp_min(1.);
            opt.backward_step(&loss);
        }
    }
    Ok(model)
}
fn score(model: &mut Network, data: &Data, rows: &[Example]) -> Result<Value> {
    let n = rows.len();
    let out = tch::no_grad(|| model.predict(&data.values));
    let p = Vec::<Vec<f32>>::try_from(out.narrow(1, 0, 3).softmax(1, Kind::Float))?;
    let change = Vec::<Vec<f32>>::try_from(out.narrow(0, 0, n as i64).narrow(1, 3, 4))?;
    let yes = p.iter().map(|v| 1. - v[0] >= 0.85).collect::<Vec<_>>();
    let negatives = yes[n..].iter().filter(|&&v| v).count();
    let mut count = [0; 2];
    let mut correct = [0; 2];
    for (i, row) in rows.iter().enumerate() {
        if yes[i] {
            let j = usize::from(row.wood);
            count[j] += 1;
            if (p[i][2] > p[i][1]) == row.wood {
                correct[j] += 1
            }
        }
    }
    let mistakes = n - correct[0] - correct[1] + negatives;
    let mut score = mistakes as f64 / n as f64;
    let mut metrics = json!({});
    let mut gains = [0_f32; 4];
    for (j, key) in KEYS.into_iter().enumerate() {
        let mut before = vec![];
        let mut after = vec![];
        for (i, row) in rows.iter().enumerate() {
            let y = row.residual[j];
            if !y.is_finite() {
                continue;
            }
            let dv = f64::from(change[i][j]) * SCALES[j];
            before.push(y.abs());
            after.push(
                (y - if yes[i] && dv.abs() <= 2. * SCALES[j] {
                    dv
                } else {
                    0.
                })
                .abs(),
            )
        }
        if before.is_empty() {
            continue;
        }
        let (a, b, c, d) = (
            mean(&before),
            mean(&after),
            quantile(&before, 0.9),
            quantile(&after, 0.9),
        );
        let enabled = before.len() >= 40 && b < 0.95 * a && d <= 1.05 * c;
        if enabled {
            gains[j] = SCALES[j] as f32;
            score += (b / a.max(0.001) - 1.) / 4.
        }
        metrics[key] = json!({"readings":before.len(),"baseline_mae":a,"cnn_mae":b,"baseline_p90":c,"cnn_p90":d,"enabled":enabled})
    }
    let Some(Layer::Linear(layer)) = model.layers.last_mut() else {
        return Err("missing club affine head".into());
    };
    tch::no_grad(|| {
        let f = Tensor::from_slice(&gains);
        let mut w = layer.ws.narrow(0, 3, 4);
        let mut b = layer.bs.as_ref().unwrap().narrow(0, 3, 4);
        w.copy_(&(&w * f.unsqueeze(1)));
        b.copy_(&(&b * f));
    });
    let params = model
        .store
        .trainable_variables()
        .iter()
        .map(Tensor::numel)
        .sum::<usize>();
    Ok(
        json!({"parameters":params,"tracked":n,"accepted":count[0]+count[1],"negative_crops_accepted":negatives,"wood":count[1],"wood_correct":correct[1],"iron":count[0],"iron_correct":correct[0],"metrics":metrics,"proposal_errors":mistakes,"score":score}),
    )
}
pub fn compare(
    training: &(Vec<Example>, usize),
    development: &(Vec<Example>, usize),
    epochs: usize,
) -> Result<(Value, Value)> {
    let data = tensors(&training.0)?;
    let dev = tensors(&development.0)?;
    let mut report = json!({"split":"dev","scope":"synthetic core, 58 degrees, 240 fps, 1/6000 s","task":"recheck three aligned crops from existing club tracks","controls":"one nearby off-head stack per track, no full-frame search","selection":"lower score wins, prefer small within 0.01","family_labels":["iron including wedge","driver"],"train_attempts":training.1,"train_tracked":training.0.len(),"dev_attempts":development.1,"epochs":epochs,"candidates":{}});
    let mut best = f64::INFINITY;
    let mut selected = None;
    for name in ["small", "large"] {
        let mut model = train(&data, name == "large", epochs)?;
        let s = score(&mut model, &dev, &development.0)?;
        let cost = number(&s, "score")?;
        if cost < best - 0.01 {
            selected = Some(model.export()?);
            best = cost;
            report["selected"] = json!(name)
        }
        report["candidates"][name] = s
    }
    Ok((report, selected.ok_or("no finite club model")?))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_rolling_frames_follow_edge() -> Result<()> {
        let mut p = json!({"rest":[200,270,16],"clubPoints":(1..5).map(|k|[90.,270.,k as f64/FPS,33.]).collect::<Vec<_>>()});
        let f = |k: usize| Ok((0..WIDTH * HEIGHT).map(|i| (i % WIDTH + k) as u8).collect());
        let (head, neg) = images(&p, f)?.unwrap();
        assert_eq!(head, neg);
        for i in 0..3 {
            assert_eq!(head[(i * 32 + 15) * 32], 47 + i as u8);
            assert_eq!(head[(i * 32 + 30) * 32 + 31], 109 + i as u8)
        }
        p["clubPoints"][3][2] = json!(0);
        assert!(images(&p, f)?.is_none());
        assert!(images(&json!({}), f)?.is_none());
        Ok(())
    }
    #[test]
    fn split_and_duplicates() -> Result<()> {
        let mut r = json!({"ref":{"seed":30100000,"panel":"core"},"split":"train","tilt":58,"shutter":6000,"pred":{}});
        validate(&r, "train")?;
        assert!(collect(&[r.clone(), r.clone()], "train")
            .err()
            .unwrap()
            .to_string()
            .contains("Duplicate"));
        r["split"] = json!("dev");
        assert!(validate(&r, "train").is_err());
        r["ref"]["seed"] = json!(30200000);
        r["split"] = json!("train");
        assert!(validate(&r, "train").is_err());
        Ok(())
    }
    #[test]
    fn only_luma_with_masked_residuals() -> Result<()> {
        let v = (0..COUNT).map(|i| i as u8).collect::<Vec<_>>();
        let row = Example {
            head: v.clone(),
            negative: v,
            wood: true,
            residual: [1., 2., f64::NAN, 4.],
        };
        let data = tensors(&[row])?;
        assert_eq!(Vec::<i64>::try_from(&data.classes)?, [2, 0]);
        assert_eq!(
            Vec::<bool>::try_from(data.mask.view([-1]))?,
            [true, true, false, true]
        );
        assert!(data.values.get(0).equal(&data.values.get(1)));
        assert_eq!(data.values.mean(Kind::Float).double_value(&[]), 0.);
        for large in [false, true] {
            let net = Network::club(large);
            assert_eq!(net.predict(&data.values).size(), [2, 7]);
            let image = net.export()?;
            assert_eq!(image["inputs"], 3072);
            assert_eq!(image["outputs"], 7)
        }
        Ok(())
    }
    #[test]
    fn disable_unsupported_corrections() -> Result<()> {
        let rows = vec![
            Example {
                head: vec![0; COUNT],
                negative: vec![0; COUNT],
                wood: false,
                residual: [1.5, 0., f64::NAN, 0.]
            };
            50
        ];
        let mut net = Network::club(false);
        let Some(Layer::Linear(layer)) = net.layers.last_mut() else {
            unreachable!()
        };
        tch::no_grad(|| {
            let _ = layer.ws.zero_();
            layer
                .bs
                .as_mut()
                .unwrap()
                .copy_(&Tensor::from_slice(&[-4_f32, 4., -4., 1., 1., 1., 1.]));
        });
        let report = score(&mut net, &tensors(&rows)?, &rows)?;
        assert_eq!(report["metrics"]["club_mps"]["enabled"], true);
        assert!(report["metrics"].get("face_deg").is_none());
        let Some(Layer::Linear(layer)) = net.layers.last() else {
            unreachable!()
        };
        assert_eq!(
            Vec::<f32>::try_from(layer.bs.as_ref().unwrap().narrow(0, 3, 4))?,
            [1.5, 0., 0., 0.]
        );
        Ok(())
    }
}

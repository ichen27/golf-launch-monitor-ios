//! Ball proposal calibration. Geometry supplies labels after cropping and
//! calibration folds into the last layer. Inference sees 28x28 luma only.
use super::*;
use glam::DVec2 as P;
use lead::impact::contact::random::Rng;
use network::{Layer, Network};
use scene::{Burst, Shot, FPS, HEIGHT, LEAD, WIDTH};
use tch::{
    nn::{AdamW, OptimizerConfig},
    Device, Kind, Reduction, Tensor,
};
const SIDE: usize = 28;
const PIXELS: usize = SIDE * SIDE;
#[derive(Clone)]
pub struct Example {
    pub pixels: [u8; PIXELS],
    pub target: [f64; 4],
    pub raw: [f64; 4],
}

pub fn crop(frame: &[u8], width: usize, xy: P) -> Option<[u8; PIXELS]> {
    if !xy.is_finite() || width == 0 || !frame.len().is_multiple_of(width) {
        return None;
    }
    let i = (xy.x.floor() as usize).checked_sub(SIDE / 2 - 1)?;
    let j = (xy.y.floor() as usize).checked_sub(SIDE / 2 - 1)?;
    if i.checked_add(SIDE)? > width || j.checked_add(SIDE)? > frame.len() / width {
        return None;
    }
    let mut pixels = [0; PIXELS];
    for (y, row) in pixels.as_chunks_mut::<SIDE>().0.iter_mut().enumerate() {
        let start = width * (y + j) + i;
        row.copy_from_slice(&frame[start..start + SIDE]);
    }
    Some(pixels)
}
fn projection(b: &Burst, i: usize) -> (P, f64) {
    let middle = i as f64 / FPS - b.shot.impact_seconds;
    let mut t = middle;
    let mut xy = P::ZERO;
    let mut depth = 0.;
    for _ in 0..5 {
        let ball = b.swing.pose(t).ball;
        xy = b.camera.project(ball);
        depth = (b.camera.matrix * (ball - b.camera.eye)).z;
        t = middle + (xy.y - 269.5) * b.shot.readout / HEIGHT as f64;
    }
    let radial = (xy - P::new(479.5, 269.5)).length_squared() / b.camera.focal.powi(2);
    (
        xy,
        2. * b.swing.radius * b.camera.focal / depth.max(0.1) * (1. + radial).powf(0.25),
    )
}
pub fn examples(
    shot: &Shot,
    tilt: f64,
    shutter: f64,
    training: bool,
    detections: Option<&BTreeMap<usize, (P, f64)>>,
) -> Result<Vec<Example>> {
    let b = scene::render(shot, tilt, shutter)?;
    let mut rng = Rng::from_words([shot.seed, 108, 0, 0]);
    let mut examples = vec![];
    for k in std::iter::once(LEAD - 10).chain(LEAD - 3..=LEAD + 15) {
        let (xy, d) = projection(&b, k);
        let mut proposals = Vec::new();
        if let Some(v) = detections {
            if let Some(&p) = v.get(&k) {
                proposals.push(p)
            }
        } else if (k == LEAD - 10 || k > LEAD) && d <= 24. {
            for scale in [0.25, 0.83].into_iter().take(if training { 2 } else { 1 }) {
                let jitter = P::new(rng.uniform(), rng.uniform()) * 2. - P::ONE;
                proposals.push((xy + jitter * scale, d))
            }
        }
        // Nearby highlights and the mat must remain hard negatives.
        if (LEAD - 3..=LEAD + 4).contains(&k) {
            let pose = b.swing.pose(k as f64 / FPS - shot.impact_seconds);
            let right = pose.face.y_axis;
            let offsets = [
                right * (0.08 * rng.uniform() - 0.04),
                pose.shaft * 0.16 - 0.04 * right,
            ];
            let center = b.camera.project(pose.head + offsets[k % 2]);
            if center.distance(xy) > 21. {
                proposals.push((center, 0.))
            }
        }
        if k == LEAD - 2 || k == LEAD + 6 {
            let center = if k < LEAD {
                P::new(50. + 850. * rng.uniform(), 437.)
            } else {
                b.camera.project(b.swing.origin)
            };
            if center.distance(xy) > 21. {
                proposals.push((center, 0.))
            }
        }
        if proposals.is_empty() {
            continue;
        }
        let frame = b.frame(k)?;
        for (p, size) in proposals {
            let Some(pixels) = crop(&frame, WIDTH, p) else {
                continue;
            };
            let delta = xy - (p.floor() + P::splat(0.5));
            let diff = p - xy;
            if diff.length() <= 3. && (12.0..=24.).contains(&d) {
                examples.push(Example {
                    pixels,
                    target: [1., delta.x, delta.y, (d - 18.) / 3.],
                    raw: [diff.x, diff.y, size - d, flag(k <= LEAD)],
                })
            } else if diff.length() > 15. {
                examples.push(Example {
                    pixels,
                    target: [0.; 4],
                    raw: [0.; 4],
                })
            }
        }
    }
    Ok(examples)
}
pub fn generate(count: u32) -> Result<Vec<Example>> {
    if !(50..=8000).contains(&count) {
        return Err("expected 50 to 8000 training shots".into());
    }
    let mut out = vec![];
    for i in 0..count {
        let panel = match i % 8 {
            6 => "stress",
            7 => "foam",
            _ => "core",
        };
        let id = start("train", panel)? + i;
        let mut rng = Rng::from_words([id, 32, 0, 0]);
        let tilt = [45., 58.][rng.index(2)];
        let shutter = 1. / [4500., 6000., 6000., 8000.][rng.index(4)];
        out.extend(examples(
            &scene::make_shot(id, panel)?,
            tilt,
            shutter,
            true,
            None,
        )?)
    }
    Ok(out)
}
pub fn calibration() -> Result<Vec<Example>> {
    let mut out = vec![];
    for i in 0..64 {
        let shot = scene::make_shot(base("train")? + 8600 + i, "core")?;
        out.extend(examples(
            &shot,
            if i % 2 == 0 { 45. } else { 58. },
            1. / 6000.,
            false,
            None,
        )?)
    }
    Ok(out)
}
pub fn development(path: &Path) -> Result<(usize, Vec<Example>)> {
    let rows = read(path)?;
    let mut out = vec![];
    for r in &rows {
        let panel = text(&r["ref"], "panel")?;
        let id = seed(r)?;
        let b = start("dev", panel)?;
        if r["split"] != "dev" || !(b..b + 10000).contains(&id) {
            return Err("only development tracker proposals may select a model".into());
        }
        let mut points = BTreeMap::new();
        if let Some(raw) = r["pred"].get("raw_detections") {
            for (j, [x, y, d, t]) in serde_json::from_value::<Vec<[f64; 4]>>(raw.clone())?
                .into_iter()
                .enumerate()
            {
                let k = if j == 0 {
                    LEAD - 10
                } else {
                    (t * FPS).round_ties_even() as usize
                };
                points.insert(k, (P::new(x, y), d));
            }
        }
        out.extend(examples(
            &scene::make_shot(id, panel)?,
            number(r, "tilt")?,
            1. / number(r, "shutter")?,
            false,
            Some(&points),
        )?)
    }
    if !out.iter().any(|r| r.target[0] > 0.) {
        return Err("no development ball candidates".into());
    }
    Ok((rows.len(), out))
}
fn pixels(data: &[Example]) -> Tensor {
    let pixels = data.iter().flat_map(|e| e.pixels).collect::<Vec<_>>();
    Tensor::from_slice(&pixels).view([data.len() as i64, 1, 28, 28])
}
fn predict(model: &Network, data: &[Example]) -> Result<Vec<Vec<f64>>> {
    let mut out = vec![];
    for batch in data.chunks(128) {
        let y = tch::no_grad(|| model.predict(&(pixels(batch).to_kind(Kind::Float) / 128. - 1.)));
        out.extend(Vec::<Vec<f64>>::try_from(y.to_kind(Kind::Double))?)
    }
    Ok(out)
}
fn fit(deep: bool, data: &[Example], epochs: usize) -> Result<Network> {
    if data.is_empty() {
        return Err("no ball training data".into());
    }
    tch::manual_seed(1216);
    let model = Network::ball(deep);
    let x = pixels(data);
    let target = network::tensor(&data.iter().map(|e| e.target.to_vec()).collect::<Vec<_>>())?;
    let mut opt = AdamW::default().build(&model.store, 0.003)?;
    for epoch in 0..epochs {
        opt.set_lr(
            0.00012 + 0.00144 * (1. + (std::f64::consts::PI * epoch as f64 / epochs as f64).cos()),
        );
        for index in Tensor::randperm(x.size()[0], (Kind::Int64, Device::Cpu)).split(160, 0) {
            let b = x.index_select(0, &index).to_kind(Kind::Float) / 128. - 1.;
            let y = target.index_select(0, &index);
            let p = model.predict(&b);
            let positive = y.select(1, 0);
            let score = p.select(1, 0).binary_cross_entropy_with_logits::<Tensor>(
                &positive,
                None,
                None,
                Reduction::Mean,
            );
            let errors =
                p.narrow(1, 1, 3)
                    .smooth_l1_loss(&y.narrow(1, 1, 3), Reduction::None, 0.08);
            let loss = score * 0.18
                + (errors.sum_dim_intlist(&[1_i64][..], false, Kind::Float) * positive)
                    .mean(Kind::Float);
            opt.backward_step(&loss)
        }
    }
    Ok(model)
}
// Logistic calibration with a free intercept and C=0.5.
fn logistic(x: &[Vec<f64>], y: &[Example]) -> Result<(f64, f64)> {
    let n = y.iter().filter(|v| v.target[0] > 0.).count();
    if n == 0 || n == y.len() {
        return Err("calibration requires both classes".into());
    }
    let (mut w, mut b) = (0., 0.);
    for _ in 0..50 {
        let (mut gw, mut gb, mut xx, mut xb, mut bb) = (2. * w, 0., 2., 0., 0.);
        for (v, t) in x.iter().zip(y) {
            let z: f64 = w * v[0] + b;
            let p = 1. / (1. + (-z).exp());
            let h = p * (1. - p);
            let g = p - t.target[0];
            gw += g * v[0];
            gb += g;
            xx += h * v[0] * v[0];
            xb += h * v[0];
            bb += h;
        }
        let det = xx * bb - xb * xb;
        if det <= 0. {
            return Err("degenerate confidence calibration".into());
        }
        let dw = (gw * bb - gb * xb) / det;
        let db = (gb * xx - gw * xb) / det;
        w -= dw;
        b -= db;
        if dw.abs() + db.abs() < 1e-9 {
            break;
        }
    }
    Ok((w, b))
}
fn calibrate(model: &mut Network, rows: &[Example]) -> Result<()> {
    let raw = predict(model, rows)?;
    let mut gains = [0.; 4];
    let mut biases = [0.; 4];
    (gains[0], biases[0]) = logistic(&raw, rows)?;
    for j in 1..4 {
        let mut x = vec![];
        let mut y = vec![];
        for (v, r) in raw.iter().zip(rows) {
            if r.target[0] > 0. {
                x.push(v[j]);
                y.push(r.target[j])
            }
        }
        let a = mean(&x);
        let b = mean(&y);
        let xx = x.iter().map(|v| (v - a).powi(2)).sum::<f64>();
        if xx <= 0. {
            return Err("degenerate regression calibration".into());
        }
        gains[j] = x.iter().zip(y).map(|(v, t)| (v - a) * (t - b)).sum::<f64>() / xx;
        biases[j] = b - a * gains[j];
    }
    let Some(Layer::Linear(m)) = model.layers.last_mut() else {
        return Err("missing calibration layer".into());
    };
    let bias = m.bs.as_mut().ok_or("missing calibration bias")?;
    tch::no_grad(|| {
        let scale = Tensor::from_slice(&gains).to_kind(Kind::Float);
        m.ws.copy_(&(&m.ws * scale.unsqueeze(1)));
        bias.copy_(&(&*bias * scale + Tensor::from_slice(&biases).to_kind(Kind::Float)));
    });
    Ok(())
}
fn metrics(model: &Network, dev: &[Example]) -> Result<Value> {
    let pred = predict(model, dev)?;
    let (mut rest, mut cases, mut false_pos, mut false_neg, mut refined) =
        (vec![], vec![], 0, 0, 0);
    for (r, p) in dev.iter().zip(pred) {
        let good = p[0] >= 2.2;
        if r.target[0] <= 0. {
            false_pos += usize::from(good);
            continue;
        }
        false_neg += usize::from(!good);
        let raw = glam::DVec3::new(r.raw[0], r.raw[1], r.raw[2]);
        let cnn = glam::DVec3::new(
            p[1] - r.target[1],
            p[2] - r.target[2],
            3. * (p[3] - r.target[3]),
        );
        let shift = cnn - raw;
        let use_new = good
            && shift.truncate().length() < 1.25
            && shift.z.abs() < 1.5
            && (13.0..=24.).contains(&(18. + p[3] * 3.));
        refined += usize::from(use_new);
        rest.push(r.raw[3] > 0.);
        cases.push([raw, cnn, if use_new { raw + 0.8 * shift } else { raw }])
    }
    if !rest.contains(&true) || !rest.contains(&false) || rest.len() == dev.len() {
        return Err("need rest, flight and background examples for selection".into());
    }
    let errors = |j: usize| {
        let mut center = vec![];
        let mut diameter = vec![];
        let mut still = vec![];
        let mut moving = vec![];
        for (v, &stationary) in cases.iter().zip(&rest) {
            let c = v[j].truncate().length();
            let d = v[j].z.abs();
            center.push(c);
            diameter.push(d);
            if stationary {
                still.push(d)
            } else {
                moving.push(c)
            }
        }
        json!({"center_mae":mean(&center),"diameter_mae":mean(&diameter),"rest_diameter_mae":mean(&still),"flight_center_mae":mean(&moving)})
    };
    let params = model
        .store
        .trainable_variables()
        .iter()
        .map(Tensor::numel)
        .sum::<usize>();
    Ok(
        json!({"parameters":params,"positive":rest.len(),"negative":dev.len()-rest.len(),"false_positive":false_pos,"false_negative":false_neg,"refined":refined,"tracker":errors(0),"cnn":errors(1),"combined":errors(2)}),
    )
}
pub fn compare(
    training: &[Example],
    count: usize,
    dev_path: &Path,
    epochs: usize,
) -> Result<(Value, Value)> {
    let calibration = calibration()?;
    let (dev_shots, dev) = development(dev_path)?;
    let mut report = json!({"train_shots":count,"train_crops":training.len(),"calibration_shots":64,"epochs":epochs,"dev_shots":dev_shots,"models":{}});
    let mut selected = None;
    let mut best = f64::INFINITY;
    for name in ["light", "deep"] {
        let mut model = fit(name == "deep", training, epochs)?;
        calibrate(&mut model, &calibration)?;
        let m = metrics(&model, &dev)?;
        let e = &m["combined"];
        let cost = number(e, "flight_center_mae")?
            + number(e, "rest_diameter_mae")?
            + 0.25 * number(e, "diameter_mae")?
            + number(&m, "false_positive")? / number(&m, "negative")?;
        if cost < 0.95 * best {
            best = cost;
            selected = Some(model.export()?);
            report["selected"] = json!(name)
        }
        report["models"][name] = m;
    }
    Ok((report, selected.ok_or("no finite ball model")?))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn half_pixel_and_no_padding() {
        let pixels = (0..3000).map(|v| v as u8).collect::<Vec<_>>();
        let a = crop(&pixels, 60, P::new(25.94, 22.01)).unwrap();
        for (j, row) in a.as_chunks::<SIDE>().0.iter().enumerate() {
            assert_eq!(&pixels[(9 + j) * 60 + 12..(9 + j) * 60 + 40], row)
        }
        for p in [P::new(12.99, 20.), P::new(35., 36.)] {
            assert!(crop(&pixels, 60, p).is_none())
        }
    }
    #[test]
    fn reject_mixed_split_or_mislabeled_seed() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("audit.jsonl");
        for (split, id) in [("train", 30200000), ("dev", 30100000)] {
            fs::write(
                &path,
                json!({"split":split,"ref":{"seed":id,"panel":"core"}}).to_string(),
            )?;
            assert!(development(&path)
                .err()
                .unwrap()
                .to_string()
                .contains("development"))
        }
        Ok(())
    }
    #[test]
    fn rendered_targets_and_hard_negatives() -> Result<()> {
        let shot = scene::make_shot(base("train")?, "core")?;
        let rows = examples(&shot, 58., 1. / 6000., true, None)?;
        for label in [0., 1.] {
            assert!(rows.iter().filter(|r| r.target[0] == label).count() > 2)
        }
        for row in rows.iter().filter(|r| r.target[0] > 0.) {
            assert!(row.target[1..3].iter().all(|v| v.abs() < 1.5));
            assert!((12.0..=24.).contains(&(row.target[3] * 3. + 18.)));
            assert!(row.raw[..2].iter().all(|v| v.abs() < 1.))
        }
        let mut model = fit(false, &rows, 1)?;
        calibrate(&mut model, &rows)?;
        let report = metrics(&model, &rows)?;
        assert_eq!(
            report["positive"].as_u64().unwrap() + report["negative"].as_u64().unwrap(),
            rows.len() as u64
        );
        Ok(())
    }
    #[test]
    fn both_cnn_contracts() -> Result<()> {
        let mut first = 0;
        for deep in [false, true] {
            let net = Network::ball(deep);
            let m = net.export()?;
            assert_eq!(m["inputs"], PIXELS);
            assert_eq!(m["outputs"], 4);
            let n = net
                .store
                .trainable_variables()
                .iter()
                .map(Tensor::numel)
                .sum::<usize>();
            assert!(n > first);
            first = n
        }
        Ok(())
    }
}

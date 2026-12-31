//! Address-only crops from the historical three-view RTX study. Locate uses
//! the image alone on both the seated ball and the empty control.
use super::*;
use lead::{
    venue::flight_study::{movie::rtx, write, VIEWS},
    zones::{
        disk::{targets, Dot, Errors, INDOOR},
        locate, SIDE, SIZE,
    },
};
use std::collections::{BTreeMap, BTreeSet};

const EPOCHS: usize = 10;
type Models = BTreeMap<String, Model>;
type Records = BTreeMap<String, Value>;
type Crops = BTreeMap<String, Data<4>>;

fn gray(rgb: &[u8]) -> Result<Vec<u8>> {
    if rgb.len() != SIZE {
        return Err("expected a square RGB zone".into());
    }
    Ok(rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[r, g, b]| {
            ((9798 * r as u32 + 19235 * g as u32 + 3735 * b as u32 + 16384) >> 15) as u8
        })
        .collect())
}
struct Proposal {
    patch: Patch,
    center: Point,
    initial: Value,
}
fn proposal(rgb: &[u8]) -> Result<Proposal> {
    let (score, x, y, r) = locate(rgb)?;
    let (patch, center) = crop_at::<SIDE>(&gray(rgb)?, [x as f64, y as f64])?;
    Ok(Proposal {
        patch,
        center,
        initial: json!([x, y, 2 * r, score]),
    })
}
fn append_zone(
    data: &mut Data<4>,
    image: &[u8],
    dot: Dot,
    rng: &mut Rng,
    empty: Option<&[u8]>,
) -> Result<()> {
    let [x, y, d] = dot;
    if !(x.is_finite() && y.is_finite() && d > 3. && d < 24.) {
        return Err("invalid training disk".into());
    }
    let frame = gray(image)?;
    for [dx, dy] in [
        [rng.normal().clamp(-3., 3.), rng.normal().clamp(-3., 3.)],
        [-6. + 12. * rng.uniform(), -6. + 12. * rng.uniform()],
    ] {
        let (patch, [u, v]) = crop_at::<SIDE>(&frame, [x + dx, y + dy])?;
        data.pairs.extend(patch);
        data.labels.push([
            1.,
            ((x - u) / 4.) as f32,
            ((y - v) / 4.) as f32,
            ((d - 11.) / 6.) as f32,
        ]);
    }
    let r = 25. + d * 0.5;
    let near = distractor::<SIDE>(&frame, [x, y], r, 0.5);
    data.pairs.extend(crop_at::<SIDE>(&frame, near)?.0);
    let negative = match empty {
        Some(rgb) => proposal(rgb)?.patch,
        None => {
            let mut safe = Vec::new();
            for j in 15..176 {
                for i in 15..176 {
                    let p = [i as f64, j as f64];
                    if distance(p.map(|v| v + 0.5), [x, y]) >= r {
                        safe.push(p);
                    }
                }
            }
            crop_at::<SIDE>(&frame, safe[rng.index(safe.len())])?.0
        }
    };
    data.pairs.extend(negative);
    data.labels.extend([[0.; 4]; 2]);
    Ok(())
}
fn seated(row: &Value, v: &str) -> Result<Dot> {
    match targets(&row["shot"], v)?[0] {
        ("setup", Some(dot)) => Ok(dot),
        _ => Err("missing setup ball".into()),
    }
}
fn data(root: &Path) -> Result<(Crops, usize)> {
    let records = rtx::labels(root, "train")?;
    let mut rng = Rng::new(2657);
    let mut output = Crops::new();
    let mut seen = BTreeSet::new();
    rtx::clips(root, "train", |id, view, images| {
        if !VIEWS.contains(&view) || !seen.insert((id.to_owned(), view.to_owned())) {
            return Err("duplicate or unmatched training clip".into());
        }
        let dot = seated(records.get(id).ok_or("unmatched training clip")?, view)?;
        append_zone(
            output.entry(view.to_owned()).or_default(),
            &images[..SIZE],
            dot,
            &mut rng,
            Some(&images[4 * SIZE..5 * SIZE]),
        )
    })?;
    if records.is_empty() || seen.len() != records.len() * 3 {
        return Err("missing training clips".into());
    }
    for v in VIEWS {
        let sample = rtx::indoor(root, v)?;
        for i in INDOOR {
            append_zone(
                output.get_mut(v).ok_or("missing indoor view")?,
                &sample.rgb[i * SIZE..(i + 1) * SIZE],
                [sample.center.x, sample.center.y, 2. * sample.radius],
                &mut rng,
                None,
            )?;
        }
    }
    Ok((output, records.len()))
}

fn run(models: &Models, root: &Path, split: &str) -> Result<Value> {
    let mut batches: BTreeMap<String, Vec<(String, &str, Proposal)>> = BTreeMap::new();
    let mut answers = json!({});
    rtx::clips(root, split, |id, v, images| {
        if answers[id].get(v).is_some() || !models.contains_key(v) {
            return Err("duplicate or unrecognized camera".into());
        }
        answers[id][v] = json!({});
        for (kind, i) in [("seated", 0), ("empty", 4)] {
            let mark = proposal(&images[i * SIZE..(i + 1) * SIZE])?;
            batches
                .entry(v.into())
                .or_default()
                .push((id.into(), kind, mark));
        }
        Ok(())
    })?;
    let _guard = tch::no_grad_guard();
    for (v, rows) in batches {
        for batch in rows.chunks(192) {
            let rgb = batch
                .iter()
                .flat_map(|(_, _, p)| p.patch)
                .collect::<Vec<_>>();
            let pixels = Tensor::from_slice(&rgb).view([-1, 32, 32, 1]);
            let estimates = models[&v].forward(&pixels, false)?.to_device(Device::Cpu);
            let out = Vec::<f32>::try_from(estimates.view([-1]))?;
            if out.len() != batch.len() * 4 {
                return Err("wrong setup head shape".into());
            }
            for ((id, kind, p), &a) in batch.iter().zip(out.as_chunks::<4>().0) {
                let [_, u, w, d] = a.map(f64::from);
                let refined = valid(a.map(f64::from))
                    .then(|| [p.center[0] + 4. * u, p.center[1] + 4. * w, 11. + 6. * d]);
                answers[id][&v][*kind] = json!({"initial":p.initial,"refined":refined});
            }
        }
    }
    Ok(answers)
}

fn evaluate(
    records: &Records,
    pred: &Value,
    views: &[&str],
    truth: impl Fn(&Value, &str) -> Result<Dot>,
) -> Result<Value> {
    if records.is_empty()
        || pred.as_object().is_none_or(|m| m.len() != records.len())
        || records.keys().any(|id| {
            pred[id]
                .as_object()
                .is_none_or(|m| m.len() != views.len() || views.iter().any(|v| !m.contains_key(*v)))
        })
    {
        return Err("incomplete setup roster".into());
    }
    let mut result = json!({});
    for &v in views {
        let [mut initial, mut matched, mut refined] =
            [Errors::default(), Errors::default(), Errors::default()];
        let mut false_on_empty = 0;
        for (id, row) in records {
            let label = truth(row, v)?;
            let data = &pred[id][v];
            let first = &data["seated"];
            let estimate = first.get("refined").ok_or("missing seated decision")?;
            initial.add(label, &first["initial"])?;
            refined.add(label, estimate)?;
            if !estimate.is_null() {
                matched.add(label, &first["initial"])?;
            }
            false_on_empty += usize::from(
                !data["empty"]
                    .get("refined")
                    .ok_or("missing empty decision")?
                    .is_null(),
            );
        }
        result[v] = json!({"events":records.len(),"initial":initial.summarize(true),"initial_on_accepted":matched.summarize(true),
            "refined":refined.summarize(true),"false_on_empty":false_on_empty});
    }
    Ok(result)
}

pub fn reproduce_archived(root: &Path, out: &Path, device: Device) -> Result<()> {
    tch::manual_seed(2657);
    fs::create_dir(out)?;
    let (crops, n) = data(root)?;
    let mut models = Models::new();
    let mut manifest = json!({"device":format!("{device:?}").to_lowercase(),"seed":2657,"epochs":EPOCHS,"events":n,"indoor_frames":INDOOR,"models":{}});
    for v in VIEWS {
        let data = &crops[v];
        let net = Model::new(Architecture::Setup, device);
        let images = Tensor::from_slice(&data.pairs).view([-1, 32, 32, 1]);
        let labels = Tensor::from_slice(data.labels.as_flattened()).view([-1, 4]);
        optimize(&net, &images, &labels, EPOCHS, 0.002)?;
        let file = out.join(format!("{v}.pt"));
        weights::save(&file, net.store.variables().into_iter().collect())?;
        manifest["models"][v] = json!({"samples":data.labels.len(),"positives":data.labels.iter().filter(|y|y[0]==1.).count(),"sha256":digest(&file)?});
        models.insert(v.to_owned(), net);
    }
    let dev = run(&models, root, "dev")?;
    manifest["development"] = evaluate(&rtx::labels(root, "dev")?, &dev, &VIEWS, seated)?;
    write(&out.join("training.json"), &manifest)
}

fn load(dir: &Path, device: Device) -> Result<Models> {
    let log: Value = serde_json::from_slice(&fs::read(dir.join("training.json"))?)?;
    VIEWS
        .into_iter()
        .map(|v| {
            let path = dir.join(format!("{v}.pt"));
            if log["models"][v]["sha256"] != digest(&path)? {
                return Err("changed setup checkpoint".into());
            }
            Ok((
                v.to_owned(),
                Model::load(Architecture::Setup, &path, device)?,
            ))
        })
        .collect()
}
pub fn predict(root: &Path, dir: &Path, device: Device) -> Result<()> {
    let models = load(dir, device)?;
    let file = dir.join("predictions.json");
    let training = digest(&dir.join("training.json"))?;
    write(&file, &run(&models, root, "test")?)?;
    write(
        &dir.join("receipt.json"),
        &json!({"training":training,"predictions":digest(&file)?,"device":format!("{device:?}").to_lowercase()}),
    )
}
pub fn score(root: &Path, dir: &Path) -> Result<Value> {
    let receipt: Value = serde_json::from_slice(&fs::read(dir.join("receipt.json"))?)?;
    for key in ["training", "predictions"] {
        if receipt[key] != digest(&dir.join(format!("{key}.json")))? {
            return Err("changed frozen setup artifact".into());
        }
    }
    let pred = serde_json::from_slice(&fs::read(dir.join("predictions.json"))?)?;
    evaluate(&rtx::labels(root, "test")?, &pred, &VIEWS, seated)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn half_pixel_crops_empty_controls_and_matched_baseline() -> Result<()> {
        let wide = (0..AREA).map(|i| i as u8).collect::<Vec<_>>();
        let square = wide
            .as_chunks::<WIDTH>()
            .0
            .iter()
            .flat_map(|r| r[..SIDE].iter().copied())
            .collect::<Vec<_>>();
        for xy in [[15.2, 15.7], [87., 105.], [175.75, 175.6]] {
            assert_eq!(crop(&wide, xy)?, crop_at::<SIDE>(&square, xy)?);
        }
        assert!(crop_at::<SIDE>(&square, [176., 111.]).is_err());
        let mut rgb = vec![0; SIZE];
        for (i, p) in rgb.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            if (i % SIDE).abs_diff(69).pow(2) + (i / SIDE).abs_diff(74).pow(2) <= 36 {
                p.fill(240);
            }
        }
        let mut examples = Data::default();
        let mut rng = Rng::new(2657);
        append_zone(
            &mut examples,
            &rgb,
            [69., 74., 12.],
            &mut rng,
            Some(&vec![0; SIZE]),
        )?;
        for _ in INDOOR {
            append_zone(&mut examples, &rgb, [69., 74., 12.], &mut rng, None)?;
        }
        assert_eq!(examples.labels.len(), 4 * (1 + INDOOR.len()));
        for (p, l) in examples
            .pairs
            .as_chunks::<1024>()
            .0
            .iter()
            .zip(examples.labels)
        {
            assert_eq!(p.contains(&240), l[0] == 1.);
        }
        let mut results = json!({"A":{"trail":{"seated":{"initial":[101,100,11],"refined":[100,100,12]},"empty":{"refined":null}}},
            "B":{"trail":{"seated":{"initial":[111,100,14],"refined":null},"empty":{"refined":[114,110,10]}}}});
        let keys = Records::from([("A".into(), json!({})), ("B".into(), json!({}))]);
        let report = |pred: &Value| evaluate(&keys, pred, &["trail"], |_, _| Ok([100., 100., 12.]));
        let trail = &report(&results)?["trail"];
        assert_eq!(trail["initial"]["center_error_px"], 6.);
        assert_eq!(trail["initial_on_accepted"]["center_error_px"], 1.);
        assert_eq!(trail["refined"]["center_error_px"], 0.);
        assert_eq!(trail["refined"]["no_read"], 1);
        assert_eq!(trail["refined"]["eligible"], 2);
        assert_eq!(trail["false_on_empty"], 1);
        results.as_object_mut().unwrap().remove("B");
        assert!(report(&results).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "archived three-zone clips, frozen setup weights and labels"]
    fn original_models_on_all_seated_and_empty_windows() -> Result<()> {
        tch::set_num_threads(2);
        let base = std::env::var("LEAD_RTX")?;
        let root = Path::new(&base);
        let dir = root.join("setup");
        let scores: Value = serde_json::from_slice(&fs::read(dir.join("scores.json"))?)?;
        let replay = score(root, &dir)?;
        let expected: Value = serde_json::from_slice(&fs::read(dir.join("predictions.json"))?)?;
        let output = run(&load(&dir, Device::Cpu)?, root, "test")?;
        let mut max = 0_f64;
        for v in VIEWS {
            assert_eq!(replay[v]["events"], 234);
            for key in ["initial", "refined", "initial_on_accepted"] {
                for (k, x) in scores[v][key].as_object().unwrap() {
                    assert!(
                        (x.as_f64().unwrap() - replay[v][key][k].as_f64().unwrap()).abs() < 1e-10,
                        "{v} {key} {k}"
                    );
                }
            }
            assert_eq!(replay[v]["false_on_empty"], scores[v]["false_on_empty"]);
            for (id, row) in expected.as_object().unwrap() {
                for kind in ["seated", "empty"] {
                    let a = &row[v][kind];
                    let b = &output[id][v][kind];
                    for j in 0..3 {
                        assert_eq!(a["initial"][j], b["initial"][j], "{id} {v} {kind}");
                    }
                    assert_eq!(
                        a["refined"].is_null(),
                        b["refined"].is_null(),
                        "{id} {v} {kind}"
                    );
                    if !a["refined"].is_null() {
                        for j in 0..3 {
                            max = max.max(
                                (a["refined"][j].as_f64().unwrap()
                                    - b["refined"][j].as_f64().unwrap())
                                .abs(),
                            );
                        }
                    }
                }
            }
        }
        eprintln!(
            "1404 setup observations, largest CPU-MPS coordinate or diameter deviation {max}"
        );
        assert!(max < 0.01);
        Ok(())
    }
}

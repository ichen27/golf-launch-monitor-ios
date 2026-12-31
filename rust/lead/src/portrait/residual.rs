//! Frozen second-pass corrections. Use only geometry and trajectory inputs
//! for launch and clear the silhouette when the base detector rejected it.
use super::*;
use crate::spin_evidence::{
    boost::Params,
    dual::{FlatForest, METRICS},
};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::io::BufRead;

pub const WIDTH: usize = 128;
pub(super) const LIMITS: [f64; 12] = [12., 5., 3., 12., 7., 6., 5., 5., 8., 8., 1800., 15.];
pub type Station = [f64; WIDTH];

pub struct Dataset {
    x: Vec<Station>,
    y: Vec<[f64; 12]>,
    families: BTreeSet<String>,
}

pub fn dataset(predictions: &Path, answers: &Path) -> Result<Dataset> {
    let mut ids = BTreeSet::new();
    let mut data = Dataset {
        x: Vec::new(),
        y: Vec::new(),
        families: BTreeSet::new(),
    };
    let stream = BufReader::new(fs::File::open(predictions).map_err(err)?);
    for line in stream.lines() {
        let row: Value = serde_json::from_str(&line.map_err(err)?).map_err(err)?;
        let key = row["id"].as_str().ok_or("missing id")?;
        if Path::new(key).file_name().and_then(|s| s.to_str()) != Some(key)
            || !ids.insert(key.to_owned())
        {
            return Err("invalid or duplicate prediction".into());
        }
        let answer: Value =
            serde_json::from_slice(&fs::read(answers.join(format!("{key}.json"))).map_err(err)?)
                .map_err(err)?;
        data.families.insert(
            answer["family"]
                .as_str()
                .ok_or("missing family")?
                .to_owned(),
        );
        if answer["miss"].as_bool().ok_or("missing whiff flag")?
            || row.get("values").ok_or("missing values")?.is_null()
        {
            continue;
        }
        let station: Vec<f64> = serde_json::from_value(row["station"].clone()).map_err(err)?;
        let x: Station = station
            .try_into()
            .map_err(|_| "expected 128 station features")?;
        let base: [f64; 12] = serde_json::from_value(row["values"].clone()).map_err(err)?;
        if x[..12] != base {
            return Err("expected frozen base estimates".into());
        }
        let target: Vec<f64> = serde_json::from_value(answer["values"].clone()).map_err(err)?;
        let y = target
            .get(..12)
            .ok_or("missing answer fields")?
            .try_into()
            .unwrap();
        data.x.push(x);
        data.y.push(y);
    }
    let mut total = 0;
    for entry in fs::read_dir(answers).map_err(err)? {
        if entry
            .map_err(err)?
            .path()
            .extension()
            .is_some_and(|s| s == "json")
        {
            total += 1
        }
    }
    if total != ids.len() {
        return Err("incomplete predictions".into());
    }
    if data.x.len() < 20 {
        return Err("insufficient examples".into());
    }
    Ok(data)
}

fn residual(x: &Station, y: &[f64; 12], i: usize) -> f64 {
    let delta = y[i] - x[i];
    if i == 11 {
        (delta + 180.).rem_euclid(360.) - 180.
    } else {
        delta
    }
}
fn percentile(mut x: Vec<f64>) -> f64 {
    x.sort_by(f64::total_cmp);
    let at = 0.9 * (x.len() - 1) as f64;
    let (low, high) = (x[at.floor() as usize], x[at.ceil() as usize]);
    low + (high - low) * at.fract()
}
pub(super) fn mae(errors: &[f64]) -> f64 {
    errors.iter().map(|x| x.abs()).sum::<f64>() / errors.len() as f64
}
pub(super) fn choose(errors: &[f64], changes: &[f64]) -> f64 {
    let baseline = mae(errors);
    let upper = 1.03 * percentile(errors.iter().map(|v| v.abs()).collect());
    let mut best = baseline;
    let mut weight = 0.;
    for w in [0.25, 0.5, 0.75, 1.] {
        let candidate = errors
            .iter()
            .zip(changes)
            .map(|(e, c)| (e - w * c).abs())
            .collect::<Vec<_>>();
        let mean = mae(&candidate);
        if mean < best && percentile(candidate) <= upper {
            best = mean;
            weight = w;
        }
    }
    if best < 0.99 * baseline {
        weight
    } else {
        0.
    }
}

fn train_head<const N: usize>(
    x: &[Station],
    y: &[[f64; 1]],
    features: [usize; N],
    i: usize,
) -> Result<FlatForest> {
    let rows = x
        .iter()
        .map(|r| features.map(|idx| r[idx]))
        .collect::<Vec<_>>();
    let params = Params {
        iterations: 80,
        leaves: 17,
        minimum: 20,
        rate: 0.075,
        depth: 5,
        l2: 3.,
        seed: 731 + i as u32,
        early_stopping: false,
    };
    let mut model = super::regression::fit(&rows, y, params)?;
    for node in &mut model.nodes {
        if node[0] >= 0. {
            node[0] = features[node[0] as usize] as f64;
        }
    }
    Ok(model)
}

pub fn reproduce_archived(mut train: Dataset, mut dev: Dataset, out: &Path) -> Result<Value> {
    if !train.families.is_disjoint(&dev.families) {
        return Err("development overlaps training".into());
    }
    for x in train.x.iter_mut().chain(&mut dev.x) {
        if x[39] > 0. {
            x[48..].fill(0.);
        }
    }
    let mut study = serde_json::json!({});
    let mut body = vec![];
    let mut payload = b"DTPR0001".to_vec();
    for (i, limit) in LIMITS.into_iter().enumerate() {
        let target = train
            .x
            .iter()
            .zip(&train.y)
            .map(|(x, y)| [residual(x, y, i).clamp(-limit, limit)])
            .collect::<Vec<_>>();
        let mut forest = if i < 3 {
            let features: [usize; 32] = (12..25)
                .chain(28..39)
                .chain(40..48)
                .collect::<Vec<_>>()
                .try_into()
                .unwrap();
            train_head(&train.x, &target, features, i)?
        } else {
            train_head(
                &train.x,
                &target,
                std::array::from_fn::<_, WIDTH, _>(|k| k),
                i,
            )?
        };
        let errors = dev
            .x
            .iter()
            .zip(&dev.y)
            .map(|(x, y)| residual(x, y, i))
            .collect::<Vec<_>>();
        let changes = dev
            .x
            .iter()
            .map(|x| forest.apply::<1>(x).map(|[v]| v.clamp(-limit, limit)))
            .collect::<Result<Vec<_>>>()?;
        let weight = choose(&errors, &changes);
        for row in &mut forest.nodes {
            row[4] *= weight;
        }
        body.extend(export::forest(&forest.nodes, &forest.roots, WIDTH, false)?);
        payload.extend((limit * weight).to_le_bytes());
        let after = errors
            .iter()
            .zip(&changes)
            .map(|(e, c)| e - weight * c)
            .collect::<Vec<_>>();
        study[METRICS[i]] =
            serde_json::json!({"weight":weight,"base":mae(&errors),"updated":mae(&after)});
    }
    payload.extend(body);
    let info = serde_json::json!({"training":train.x.len(),"development":dev.x.len(),"validation":study,"sha256":format!("{:x}",Sha256::digest(&payload))});
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(err)?;
    }
    fs::create_dir(out).map_err(err)?;
    fs::write(out.join("PortraitResidual.bin"), payload).map_err(err)?;
    fs::write(
        out.join("fit.json"),
        serde_json::to_vec_pretty(&info).map_err(err)?,
    )
    .map_err(err)?;
    Ok(info)
}

#[test]
fn conservative_choice_and_wrapped_axes() {
    let mut x = [1.; 128];
    let mut y = [1.; 12];
    for (a, b) in [(179., -179.), (-179., 179.)] {
        x[11] = a;
        y[11] = b;
        assert_eq!(residual(&x, &y, 11), a.signum() * 2.);
    }
    assert_eq!(choose(&[1.; 22], &[0.; 22]), 0.);
    assert_eq!(choose(&[1.; 22], &[2.; 22]), 0.5);
}
#[test]
fn duplicate_and_already_corrected_inputs_fail() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(err)?;
    let input = tmp.path().join("native.jsonl");
    fs::write(
        tmp.path().join("one.json"),
        serde_json::json!({"family":"a","miss":false,"values":vec![0;14]}).to_string(),
    )
    .map_err(err)?;
    let mut row = serde_json::json!({"id":"one","station":vec![0;128],"values":vec![0;12]});
    fs::write(&input, format!("{row}\n{row}")).map_err(err)?;
    assert!(dataset(&input, tmp.path())
        .err()
        .unwrap()
        .contains("duplicate"));
    row["values"][0] = serde_json::json!(1);
    fs::write(&input, row.to_string()).map_err(err)?;
    assert!(dataset(&input, tmp.path())
        .err()
        .unwrap()
        .contains("frozen"));
    Ok(())
}

#[test]
#[ignore = "requires archived native estimates and synthetic answer directories"]
fn compare_fit() -> Result<()> {
    let d = archive_root()?;
    let read = |name: &str| {
        dataset(
            &d.join(format!("{name}.jsonl")),
            &d.join(format!("render/{name}/answers")),
        )
    };
    let tmp = tempfile::tempdir().map_err(err)?;
    let actual = reproduce_archived(read("train")?, read("dev")?, &tmp.path().join("fit"))?;
    let expected: Value =
        serde_json::from_slice(&fs::read(d.join("model/fit.json")).map_err(err)?).map_err(err)?;
    assert_eq!(actual["training"], 2982);
    assert_eq!(actual["development"], 498);
    for &key in &METRICS[..12] {
        let a = &actual["validation"][key];
        let b = &expected["validation"][key];
        eprintln!("{key} residual {a} vs {b}");
        assert_eq!(a["weight"], b["weight"]);
        for tag in ["base", "updated"] {
            assert!(
                (a[tag].as_f64().unwrap() - b[tag].as_f64().unwrap()).abs() < 1e-6,
                "{key} {tag}"
            );
        }
    }
    Ok(())
}

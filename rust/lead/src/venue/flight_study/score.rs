//! Score every expected development attempt once, including controls.
use super::{
    digest, inventory, list, number, optics::Camera, point, read, string, write, BTreeMap, Path,
    Result, Value, ARMS, V,
};
use serde_json::json;
use std::{
    fs::File,
    io::{BufRead, BufReader},
};

pub fn angles(v: V) -> V {
    V::new(
        v.length() / 0.44704,
        v.z.atan2(v.x.hypot(v.y)).to_degrees(),
        v.y.atan2(v.x).to_degrees(),
    )
}

fn index(t: &Value) -> Result<usize> {
    let i = 2. + (number(t)? * 240.).round_ties_even();
    if !(0.0..27.).contains(&i) {
        return Err("sample outside reference window".into());
    }
    Ok(i as usize)
}

#[derive(Clone, Debug)]
struct Outcome {
    status: String,
    control: bool,
    frames: usize,
    hits: usize,
    observations: usize,
    position_cm: Option<f64>,
    native_abs: Option<V>,
    model_abs: Option<V>,
}

fn score(row: &Value, label: &Value) -> Result<Outcome> {
    let request = &row["input"];
    let fit = &row["native"];
    let id = string(&label["id"])?;
    if fit["id"] != id || request["id"] != id {
        return Err("prediction and label do not match".into());
    }
    let control = label["control"].as_bool().ok_or("missing control label")?;
    let camera = Camera::read(&label["camera"])?;
    let pts = list(&label["positions"])?
        .iter()
        .map(point)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if pts.len() != 27 {
        return Err("incomplete camera path".into());
    }
    let projected = pts.iter().map(|&p| camera.project(p)).collect::<Vec<_>>();
    let mut hits = 0;
    let observations = list(&request["observations"])?;
    for obs in observations {
        let [t, x, y, _, _] = list(obs)? else {
            return Err("bad observed pixel".into());
        };
        let p = projected[index(t)?];
        hits +=
            usize::from(p.inside && p.pixel.distance(super::P::new(number(x)?, number(y)?)) <= 2.);
    }
    let end = if label["arm"] == "short" { 19 } else { 27 };
    let frames = projected[3..end].iter().filter(|p| p.inside).count();
    let status = string(&fit["result"])?;
    if !matches!(status, "resolved" | "tentative" | "noFit") {
        return Err("unexpected native track status".into());
    }
    let mut result = Outcome {
        status: status.into(),
        control,
        frames,
        hits,
        observations: observations.len(),
        position_cm: None,
        native_abs: None,
        model_abs: None,
    };
    if status == "noFit" || control {
        return Ok(result);
    }
    let target = angles(point(&label["velocity"])?);
    result.native_abs = Some((angles(point(&fit["velocity"])?) - target).abs());
    if !row["corrected"].is_null() {
        result.model_abs = Some((angles(point(&row["corrected"])?) - target).abs());
    }
    let points = list(&fit["points"])?;
    if points.is_empty() || fit["count"] != points.len() {
        return Err("missing fit positions".into());
    }
    let mut total = 0.;
    for p in points {
        let [t, x, y, z] = list(p)? else {
            return Err("invalid fitted position".into());
        };
        total += pts[index(t)?].distance(V::new(number(x)?, number(y)?, number(z)?));
    }
    result.position_cm = Some(total * 100. / points.len() as f64);
    Ok(result)
}

fn summary(rows: &[Outcome]) -> Value {
    let mut counts = [0usize; 7];
    let mut stats = [0usize; 3];
    let mut position = 0.;
    let mut native = V::ZERO;
    let mut model = V::ZERO;
    for r in rows {
        if r.control {
            counts[4] += 1;
            counts[5] += usize::from(r.status == "resolved");
            counts[6] += usize::from(r.status == "tentative");
            continue;
        }
        counts[0] += 1;
        stats[0] += r.hits;
        stats[1] += r.observations;
        stats[2] += r.frames;
        match r.status.as_str() {
            "resolved" => {
                counts[1] += 1;
                position += r.position_cm.unwrap();
                native += r.native_abs.unwrap();
                if let Some(v) = r.model_abs {
                    model += v;
                }
            }
            "tentative" => counts[2] += 1,
            _ => counts[3] += 1,
        }
    }
    let [attempts, resolved, tentative, no_fit, controls, false_resolved, false_tentative] = counts;
    let [within_2px, proposals, in_frame] = stats;
    let n = rows
        .iter()
        .filter(|r| !r.control && r.status == "resolved" && r.model_abs.is_some())
        .count();
    json!({"attempts":attempts,"resolved":resolved,"tentative":tentative,"no_fit":no_fit,"controls":controls,
        "false_resolved":false_resolved,"false_tentative":false_tentative,"within_2px":within_2px,"proposals":proposals,
        "in_frame":in_frame,"position_mae_cm":(resolved>0).then(||position/resolved as f64),
        "native_mae":(resolved>0).then(||(native/resolved as f64).to_array()),"model_mae":(n>0).then(||(model/n as f64).to_array())})
}

pub fn report(folder: &Path, sensor_only: bool) -> Result<Value> {
    let p = folder.join("predictions.jsonl");
    let meta = read(&folder.join("predictions.json"))?;
    if meta["sha256"] != digest(&p)? {
        return Err("predictions changed".into());
    }
    let mut expected = BTreeMap::new();
    for r in inventory()
        .into_iter()
        .filter(|r| r["split"] == "dev" && (!sensor_only || r["dataset"] == "sensor"))
    {
        for arm in ARMS {
            let id = format!(
                "{}-{}-{}-{arm}",
                string(&r["event_id"])?,
                string(&r["view"])?,
                string(&r["variant"])?
            );
            expected.insert(id, (r.clone(), arm));
        }
    }
    if meta["count"] != expected.len() {
        return Err("incorrect attempt count".into());
    }
    let mut labels = BufReader::new(File::open(folder.join("labels.jsonl"))?).lines();
    let mut groups = BTreeMap::<String, Vec<Outcome>>::new();
    for line in BufReader::new(File::open(p)?).lines() {
        let row: Value = serde_json::from_str(&line?)?;
        let label: Value = serde_json::from_str(&labels.next().ok_or("missing label")??)?;
        let (r, arm) = expected
            .remove(string(&label["id"])?)
            .ok_or("unexpected or duplicate attempt")?;
        if label["arm"] != arm || r.as_object().unwrap().iter().any(|(k, v)| label[k] != *v) {
            return Err("inconsistent attempt metadata".into());
        }
        let result = score(&row, &label)?;
        for view in [string(&r["view"])?, "all"] {
            let key = format!(
                "{}/{}/{view}/{arm}",
                string(&r["dataset"])?,
                string(&r["variant"])?
            );
            groups.entry(key).or_default().push(result.clone());
        }
    }
    if !expected.is_empty() || labels.next().is_some() {
        return Err("missing or extra development attempts".into());
    }
    Ok(groups
        .into_iter()
        .map(|(k, v)| (k, summary(&v)))
        .collect::<serde_json::Map<_, _>>()
        .into())
}

pub fn run(args: &[String]) -> Result<()> {
    let (folder, out) = match args {
        [dir] => (Path::new(dir), Path::new(dir).join("score.json")),
        [dir, out] => (Path::new(dir), Path::new(out).to_owned()),
        _ => return Err("expected flight-score FOLDER [NEW_SCORE.json]".into()),
    };
    write(&out, &report(folder, false)?)
}

#[test]
fn only_resolved_non_control_shots_enter_error_means() -> Result<()> {
    let sample = super::optics::sample(1278, "behind", false)?;
    let camera = &sample.camera;
    let mut label = json!({"id":"a","control":false,"arm":"auto","camera":{"focal":camera.focal,"eye":camera.eye.to_array(),
        "matrix":camera.matrix.transpose().to_cols_array_2d()},"velocity":sample.velocity.to_array(),"positions":sample.shutter.map(|row|row[2].to_array())});
    let item = json!({"input":{"id":"a","observations":[]},"native":{"id":"a","result":"noFit","count":0}});
    let no_read = score(&item, &label)?;
    assert!(summary(std::slice::from_ref(&no_read))["position_mae_cm"].is_null());
    let hit = Outcome {
        status: "resolved".into(),
        native_abs: Some(V::new(1., 2., 3.)),
        model_abs: Some(V::ONE),
        position_cm: Some(1.23),
        ..no_read.clone()
    };
    let tentative = Outcome {
        status: "tentative".into(),
        ..hit.clone()
    };
    let control = Outcome {
        control: true,
        ..hit.clone()
    };
    let panel = summary(&[no_read, hit, tentative, control]);
    assert_eq!(panel["attempts"], 3);
    for k in [
        "resolved",
        "tentative",
        "no_fit",
        "controls",
        "false_resolved",
    ] {
        assert_eq!(panel[k], 1);
    }
    assert_eq!(panel["native_mae"], json!([1., 2., 3.]));
    assert_eq!(angles(V::new(1., -1., 0.)).z, -45.);
    label["id"] = json!("b");
    assert!(score(&item, &label).is_err());
    Ok(())
}

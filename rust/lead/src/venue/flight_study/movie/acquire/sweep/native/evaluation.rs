//! Marker-aligned field replay. Freeze camera and solver output first,
//! then open and pair monitor rows and independently reviewed centres.
use super::*;
use crate::venue::flight_study::{field, geometry};
use glam::DVec2;
use sha2::{Digest, Sha256};

fn provenance(model: &Path, binary: &Path, solver: &Path) -> Result<Value> {
    Ok(json!({"model":digest(model)?,"detector":digest(binary)?,"solver":digest(solver)?}))
}

fn observe(root: &Path, row: &mut Value, bridge: &mut Bridge) -> Result<()> {
    let setup = field::setup(root, row)?;
    row.as_object_mut()
        .ok_or("missing event")?
        .extend(setup.provenance.as_object().unwrap().clone());
    row["pts"] = json!(setup.pts);
    if setup
        .pts
        .windows(2)
        .any(|p| !(125..=375).contains(&(p[1] - p[0])))
    {
        row["native"] = json!({"result":"clockGap"});
        return Ok(());
    }
    let (images, stamps) = field::window(&setup.video, number(&row["marker"])?, &setup.pts, 2)?;
    if stamps != setup.pts {
        return Err("ground-truth and decoded packet clocks disagree".into());
    }
    row["luma_sha256"] = json!(format!("{:x}", Sha256::digest(&images)));
    let id = field::id(row)?.to_string();
    let mut input = field::observed(&setup.camera, number(&row["tee_mm"])?, &setup.pts, &[], &id)?
        ["input"]
        .take();
    let [x, y, z]: [f64; 3] = serde_json::from_value(input["rest"].clone())?;
    if z <= 0. {
        return Err("address behind the camera".into());
    }
    let scale = number(&input["focal"])? / z;
    let rest = [479.5 + scale * x, 269.5 - scale * y, 2. * scale * RADIUS];
    let times = setup.pts.map(|p| p as f64 / field::TIMEBASE);
    let response = bridge.measure(&images, &times, Some(rest), 0.)?;
    let [samples]: [Vec<[f64; 5]>; 1] = serde_json::from_value(response)?;
    let ticks = samples
        .iter()
        .map(|s| {
            let err = |k: usize| (times[k] - s[0]).abs();
            (0..27).min_by(|&a, &b| err(a).total_cmp(&err(b))).unwrap() as i32 - 2
        })
        .collect::<Vec<_>>();
    input["observations"] = json!(samples);
    row["input"] = input;
    row["ticks"] = json!(ticks);
    Ok(())
}

fn evaluate(
    model: &Path,
    detector: &Path,
    solver: &Path,
    out: &Path,
    root: &Path,
    markers: &Path,
) -> Result<()> {
    models::verify_model(model, Some(models::NATIVE))?;
    if out.try_exists()? {
        return Err("expected a new evaluation folder".into());
    }
    let mut frozen = provenance(model, detector, solver)?;
    let mut rows = field::roster(markers)?;
    let mut bridge = Bridge::open(detector, Some(model))?;
    for row in &mut rows {
        observe(root, row, &mut bridge)?;
    }
    bridge.finish()?;
    let active = rows
        .iter()
        .filter(|r| r.get("input").is_some())
        .map(|r| r["input"].clone())
        .collect::<Vec<_>>();
    let outputs = geometry(solver, &active)?;
    for (row, output) in rows
        .iter_mut()
        .filter(|r| r.get("input").is_some())
        .zip(outputs)
    {
        row["native"] = output;
    }
    if frozen != provenance(model, detector, solver)? {
        return Err("detector, model or solver changed during evaluation".into());
    }
    fs::create_dir_all(out)?;
    let path = out.join("predictions.json");
    write(&path, &json!(rows))?;
    frozen["predictions"] = json!(digest(&path)?);
    write(&out.join("freeze.json"), &frozen)
}

fn one(row: &Value, reference: &Value, centers: Option<&BTreeMap<usize, DVec2>>) -> Result<Value> {
    let native = &row["native"];
    let status = string(&native["result"])?;
    let samples = row["input"]
        .get("observations")
        .map(list)
        .transpose()?
        .unwrap_or(&[]);
    let ticks = row.get("ticks").map(list).transpose()?.unwrap_or(&[]);
    if samples.len() != ticks.len() {
        return Err("mismatched timestamps and observations".into());
    }
    let mut hits = 0usize;
    for (t, s) in ticks.iter().zip(samples) {
        let Some(k) = t.as_u64() else {
            continue;
        };
        if let Some(point) = centers.and_then(|m| m.get(&(k as usize))) {
            let projected = DVec2::new(number(&s[1])?, number(&s[2])?);
            hits += usize::from(point.distance(projected) <= 3.);
        }
    }
    let mut detail = json!({"id":field::id(row)?,"view":row["view"],"result":status,"observations":samples.len(),"reviewed":centers.map_or(0,BTreeMap::len),"hits":hits});
    if matches!(status, "resolved" | "tentative") {
        let truth = field::truth(reference)?;
        detail["reference"] = json!(truth);
        detail["native_error"] = field::delta(&native["velocity"], truth)?;
    }
    Ok(detail)
}
fn summary(rows: &[&Value]) -> Result<Value> {
    let resolved = rows
        .iter()
        .copied()
        .filter(|r| r["result"] == "resolved")
        .collect::<Vec<_>>();
    let count = |status: &str| rows.iter().filter(|r| r["result"] == status).count();
    let sum = |key: &str| rows.iter().map(|r| r[key].as_u64().unwrap()).sum::<u64>();
    Ok(
        json!({"attempts":rows.len(),"resolved":resolved.len(),"tentative":count("tentative"),"clock_gap":count("clockGap"),
        "four_observations":rows.iter().filter(|r|r["observations"].as_u64().unwrap()>=4).count(),"reviewed":sum("reviewed"),"hits":sum("hits"),"native":field::errors(&resolved,"native_error")?}),
    )
}

pub fn score(out: &Path, root: &Path) -> Result<(Value, Value)> {
    let path = out.join("predictions.json");
    if digest(&path)? != read(&out.join("freeze.json"))?["predictions"] {
        return Err("changed frozen predictions".into());
    }
    let data = read(&path)?;
    let rows = list(&data)?;
    let matches = field::csv_rows(&root.join("Shot-matches.csv"))?;
    let reviews = field::centers(rows, &root.join("Analysis/centers.csv"))?;
    let mut details = Vec::new();
    for (row, reference) in field::paired(rows, &matches)? {
        details.push(one(row, reference, reviews.get(&field::id(row)?))?);
    }
    let mut scores = json!({});
    for name in VIEWS.into_iter().chain(["all"]) {
        let selected = details
            .iter()
            .filter(|r| name == "all" || r["view"] == name)
            .collect::<Vec<_>>();
        scores[name] = summary(&selected)?;
    }
    scores["unfilmed"] = json!(matches.len() - rows.len());
    Ok((scores, Value::Array(details)))
}

pub fn run(args: &[String]) -> Result<()> {
    const USAGE: &str =
        "usage: lead native-detector-eval MODEL DETECTOR SOLVER OUTPUT --phone RECORDINGS MARKERS";
    let [model, binary, solver, out, flag, root, markers] = args else {
        return Err(USAGE.into());
    };
    if flag != "--phone" {
        return Err(USAGE.into());
    }
    let (root, out) = (Path::new(root), Path::new(out));
    evaluate(
        Path::new(model),
        Path::new(binary),
        Path::new(solver),
        out,
        root,
        Path::new(markers),
    )?;
    let (scores, details) = score(out, root)?;
    write(&out.join("details.json"), &details)?;
    write(&out.join("score.json"), &scores)?;
    println!("{scores}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn gaps_stay_in_the_denominator_and_optical_tests_remain_disabled() -> Result<()> {
        let result = one(
            &json!({"id":1,"view":"trail","native":{"result":"clockGap"}}),
            &json!({}),
            Some(&BTreeMap::from([(1, DVec2::ZERO)])),
        )?;
        let total = summary(&[&result])?;
        assert_eq!(total["attempts"], 1);
        assert_eq!(total["clock_gap"], 1);
        assert_eq!(total["reviewed"], 1);
        assert_eq!(total["resolved"], 0);
        assert!(
            run(&["model", "bridge", "solver", "out", "--sensor", "1"].map(str::to_owned)).is_err()
        );
        Ok(())
    }

    fn compare(a: &Value, b: &Value) {
        match b {
            Value::Object(map) => {
                assert_eq!(a.as_object().unwrap().len(), map.len());
                for (k, v) in map {
                    compare(&a[k], v);
                }
            }
            Value::Array(v) => {
                assert_eq!(a.as_array().unwrap().len(), v.len());
                for (i, b) in v.iter().enumerate() {
                    compare(&a[i], b);
                }
            }
            Value::Number(n) => assert!(
                (a.as_f64().unwrap() - n.as_f64().unwrap()).abs() < 1e-9,
                "{a} {b}"
            ),
            _ => assert_eq!(a, b),
        }
    }
    #[test]
    #[ignore = "requires LEAD_PACKAGE, LEAD_FIELD_STUDY and original coupled-only predictions"]
    fn replay_all_adjudicated_centres_and_recheck_one_native_window() -> Result<()> {
        let package = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
        let base = package.join("../../../coupled-only-1222/verified");
        let out = base.join("MainField");
        let root = std::env::var_os("LEAD_FIELD_STUDY")
            .map(PathBuf::from)
            .unwrap_or_else(|| package.join("../../../TrackMan/2026-12-20"));
        let (score, details) = score(&out, &root)?;
        compare(&score, &read(&out.join("score.json"))?);
        compare(&details, &read(&out.join("details.json"))?);
        let mut row = field::roster(&out.join("predictions.json"))?.remove(0);
        let model = base.join("Main/FlightDetector.json");
        let mut bridge = Bridge::open(&base.join("detector"), Some(&model))?;
        observe(&root, &mut row, &mut bridge)?;
        bridge.finish()?;
        let archived = read(&out.join("predictions.json"))?;
        let expected = &archived[0];
        for k in ["ticks", "input", "luma_sha256", "pts"] {
            compare(&row[k], &expected[k]);
        }
        Ok(())
    }
}

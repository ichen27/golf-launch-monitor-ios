//! Regression reader for the archived 550-event, three-position panel.
//! Collect every runner result before opening any reference file.
use super::*;
use std::collections::BTreeSet;

pub const POSITIONS: [&str; 3] = ["Behind", "Trail", "Lead"];
pub(crate) const COLUMNS: [&str; 12] = [
    "ball_mph",
    "elevation_deg",
    "direction_deg",
    "club_mph",
    "loft_deg",
    "path_deg",
    "face_deg",
    "attack_deg",
    "lateral_mm",
    "height_mm",
    "spin_rpm",
    "axis_deg",
];
pub(crate) fn club_source(view: &str, r: &Value) -> Result<&'static str> {
    if view == "Behind" {
        if r["station"].is_null() {
            return Ok("unknown");
        }
        let station = r["station"]
            .as_array()
            .filter(|a| a.len() == 128)
            .ok_or("invalid Behind station length")?;
        if station[39].as_f64() == Some(1.) {
            return Ok("inferred");
        }
        let mut visible = station[56..].iter().step_by(10);
        if station[39].as_f64() != Some(0.) || visible.clone().any(Value::is_null) {
            return Ok("unknown");
        }
        if !visible.any(|v| v.as_f64().is_some_and(|x| x > 0.)) {
            return Ok("inferred");
        }
    }
    if view == "Trail" {
        let [s, n, e, p, a] = ["speed", "count", "speedError", "path", "attack"]
            .map(|k| r["club"][k].as_f64().unwrap_or(f64::NAN));
        if !((5.0..=12.).contains(&n)
            && (3.0..=117.).contains(&s)
            && (s >= 18. || n >= 8. && e <= 3.)
            && e > 0.
            && e <= 8.0f64.min(s / 4.)
            && p.abs() <= 19.
            && (-10.0..=7.).contains(&a))
        {
            return Ok("unknown");
        }
    }
    Ok("image")
}
pub(crate) fn readings(view: &str, r: &Value) -> Result<[Value; 12]> {
    if !r.is_object() {
        return Err("expected a native result".into());
    }
    let mut read = [const { Value::Null }; 12];
    match view {
        "Behind" => {
            if !r["values"].is_null() {
                read = serde_json::from_value(r["values"].clone())
                    .map_err(|_| "invalid Behind values length")?;
            }
        }
        "Trail" => {
            for (i, section, k) in [
                (0, "launch", "mph"),
                (1, "launch", "elevation"),
                (2, "launch", "direction"),
                (3, "club", "speed"),
                (5, "club", "path"),
                (7, "club", "attack"),
                (10, "spin", "rpm"),
                (11, "spin", "axisDegrees"),
            ] {
                read[i] = r[section][k].clone();
            }
        }
        "Lead" => {
            for (i, k) in [
                (0, "speed_mps"),
                (1, "elevation_deg"),
                (2, "azimuth_deg"),
                (3, "club_mps"),
                (5, "path_deg"),
                (10, "spin_rpm"),
                (11, "axis_deg"),
            ] {
                if let Some(x) = r.get(k) {
                    read[i] = if i == 0 || i == 3 {
                        json!(x.as_f64().ok_or("invalid speed")? / 0.44704)
                    } else {
                        x.clone()
                    };
                }
            }
        }
        _ => return Err("unknown paired camera position".into()),
    }
    if read.iter().any(|v| !v.is_null() && !v.is_number()) {
        return Err("invalid native reading".into());
    }
    Ok(read)
}
pub fn prediction(event: &str, view: &str, r: &Value) -> Result<Value> {
    let read = readings(view, r)?;
    let club = club_source(view, r)?;
    let mut values = json!({});
    for (i, value) in read.iter().enumerate() {
        if value.is_null() {
            continue;
        }
        let source = match i {
            0..=2 => "image",
            10 | 11 if view == "Trail" => match &r["spin"]["source"] {
                Value::Null => "unknown",
                v if v == "estimated" => "inferred",
                v if v == "optical" => "optical",
                _ => return Err("inconsistent Trail spin source".into()),
            },
            10 | 11 => "inferred",
            5 | 7 if view == "Trail" => "unknown",
            _ => club,
        };
        values[COLUMNS[i]] = json!({"value":value,"source":source});
    }
    if view == "Lead" {
        for (field, key) in [
            ("projected_face_deg", "face_deg"),
            ("edge_mm", "lateral_mm"),
        ] {
            if !r[key].is_null() {
                values[field] = json!({"value":r[key],"source":"projected"});
            }
        }
    }
    let mut row = json!({"event_id":event,"view":view.to_ascii_lowercase(),"values":values});
    let missing = read[..3].iter().filter(|x| x.is_null()).count();
    if missing > 0 {
        row["reason"] = json!(if missing == 3 {
            "no saved launch"
        } else {
            "incomplete launch"
        });
    }
    Ok(row)
}
pub fn partition(rows: &[Value]) -> Result<(&str, &str)> {
    if rows.len() != 550 {
        return Err("expected full paired roster".into());
    }
    let mut panels = BTreeSet::new();
    let mut seen = BTreeSet::new();
    let mut controls = 0;
    for row in rows {
        let version = row
            .get("version")
            .map_or(Some("spin-pilot-v1"), Value::as_str)
            .ok_or("invalid version")?;
        let split = row
            .get("split")
            .map_or(Some("dev"), Value::as_str)
            .ok_or("invalid split")?;
        panels.insert((version, split));
        if !seen.insert(row["id"].as_str().ok_or("missing paired event")?) {
            return Err("duplicate paired event".into());
        }
        controls += usize::from(row["group"] == "control");
        if row["grams"].as_f64() != Some(45.93) {
            return Err("expected regulation ball".into());
        }
    }
    if panels.len() != 1 || controls != 50 {
        return Err("mixed or incomplete paired panel".into());
    }
    match panels.into_iter().next().unwrap() {
        p @ (("spin-pilot-v1", "dev") | ("camera-accuracy-v1", "train" | "test")) => Ok(p),
        _ => Err("unknown paired panel".into()),
    }
}
pub(crate) fn reference(c: &Value, t: &Value) -> Result<Value> {
    if t["trial"]["key"] != c["id"] || t["trial"]["family"] != c["family"] {
        return Err("mismatched event".into());
    }
    let spec = &t["spec"];
    let control = c["group"] == "control";
    if spec["miss"].as_bool() != Some(control) {
        return Err("inconsistent strike or control".into());
    }
    let mut reference = json!({});
    if !control {
        let shot = spec["shot"]
            .as_array()
            .filter(|a| a.len() == 5)
            .ok_or("invalid reference shot")?;
        let launch = c["reference"]
            .as_array()
            .filter(|a| a.len() == 3)
            .ok_or("invalid reference launch")?;
        for j in 0..3 {
            if !shot[j].is_number() || shot[j].as_f64() != launch[j].as_f64() {
                return Err("invalid reference launch".into());
            }
            reference[COLUMNS[j]] = shot[j].clone();
        }
        for (j, k) in ["speed", "loft", "path", "face", "attack", "side", "height"]
            .iter()
            .enumerate()
        {
            let value = spec.get(*k).ok_or("missing reference field")?;
            if !value.is_null() {
                reference[COLUMNS[3 + j]] = value.clone();
            }
        }
        for j in 3..5 {
            if !shot[j].is_null() {
                reference[COLUMNS[j + 7]] = shot[j].clone();
            }
        }
    }
    Ok(reference)
}
pub fn documents(
    cases: &Value,
    run: &str,
    results: impl Fn(usize, &str) -> Result<Value>,
    truth: impl Fn(usize) -> Result<Value>,
) -> Result<(Value, Value)> {
    let cases = cases.as_array().ok_or("invalid paired roster")?;
    let (version, split) = partition(cases)?;
    let mut predictions = Vec::with_capacity(1650);
    for (i, c) in cases.iter().enumerate() {
        for view in POSITIONS {
            let raw = results(i, view)?;
            if raw.get("id").is_some_and(|id| id != &format!("{i:03}")) {
                return Err("mismatched native result ID".into());
            }
            predictions.push(prediction(c["id"].as_str().unwrap(), view, &raw)?);
        }
    }
    let mut roster = Vec::with_capacity(1650);
    for (i, c) in cases.iter().enumerate() {
        let t = truth(i)?;
        let reference = reference(c, &t)?;
        let control = c["group"] == "control";
        for view in POSITIONS {
            roster.push(json!({"event_id":c["id"],"family_id":c["family"],"view":view.to_ascii_lowercase(),"ball":"regulation","kind":if control{"control"}else{"strike"},"club":c["club"],"scene":c["environment"],"shape":c["kind"],"reference":reference}));
        }
    }
    let meta = json!({"schema":1,"dataset":"paired","version":version,"mode":"rendered","split":split,"stage":"raw"});
    let mut input = meta.clone();
    let mut output = meta;
    input["rows"] = Value::Array(roster);
    output["rows"] = Value::Array(predictions);
    output["run"] = json!(run);
    Ok((input, output))
}
#[cfg(feature = "archived-fixtures")]
pub fn command(render: &Path, results: &Path, out: &Path, run: &str) -> Result<()> {
    let (roster, predictions) = documents(
        &data::load(&render.join("roster.json"))?,
        run,
        |i, view| data::load(&results.join(format!("{i:03}-{view}.json"))),
        |i| data::load(&render.join(format!("data/{i:03}/truth.json"))),
    )?;
    let score = measurement::score(&roster, &predictions, None, &[])?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::create_dir(out)?;
    for (name, v) in [
        ("roster", roster),
        ("predictions", predictions),
        ("score", score),
    ] {
        data::write_new(&out.join(format!("{name}.json")), &v)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    #[test]
    fn behind_motion_and_fallback() -> Result<()> {
        let mut r = json!({"values":[107,21,1,82,26,4,2,-5,-7,3,6200,-4]});
        let get = |r: &Value| prediction("a", "Behind", r).unwrap()["values"].take();
        assert_eq!(get(&r)["club_mph"]["source"], "unknown");
        r["station"] = json!(vec![0; 128]);
        assert_eq!(
            get(&r)["lateral_mm"],
            json!({"value":-7,"source":"inferred"})
        );
        r["station"][56] = json!(1);
        assert_eq!(get(&r)["loft_deg"]["source"], "image");
        assert_eq!(get(&r)["axis_deg"]["source"], "inferred");
        r["station"][39] = json!(1);
        assert_eq!(get(&r)["height_mm"]["source"], "inferred");
        assert_eq!(get(&r)["ball_mph"]["source"], "image");
        for bad in [json!({"values":[3]}), json!({"station":vec![0;127]})] {
            assert!(prediction("a", "Behind", &bad).is_err());
        }
        Ok(())
    }
    #[test]
    fn trail_raw_readings_angles_and_spin_sources() -> Result<()> {
        let mut r = json!({"launch":{"mph":110,"direction":0,"elevation":17},"club":{"speed":90,"count":8,"speedError":4,"path":0,"attack":-1}});
        let values = prediction("a", "Trail", &r)?["values"].take();
        assert_eq!(values["club_mph"]["source"], "image");
        for k in ["path_deg", "attack_deg"] {
            assert_eq!(values[k]["source"], "unknown");
        }
        for bad in [Value::Null, json!(10)] {
            r["club"]["speedError"] = bad;
            assert_eq!(
                prediction("a", "Trail", &r)?["values"]["club_mph"],
                json!({"value":90,"source":"unknown"})
            );
        }
        for (tag, source) in [
            (Value::Null, "unknown"),
            (json!("estimated"), "inferred"),
            (json!("optical"), "optical"),
        ] {
            let r = json!({"spin":{"rpm":4011,"axisDegrees":12,"source":tag}});
            assert_eq!(
                prediction("b", "Trail", &r)?["values"]["spin_rpm"]["source"],
                source
            );
        }
        assert!(prediction(
            "b",
            "Trail",
            &json!({"spin":{"rpm":4011,"source":"unavailable"}})
        )
        .is_err());
        Ok(())
    }
    #[test]
    fn lead_edge_and_projected_face_never_replace_contact() -> Result<()> {
        let v=prediction("c","Lead",&json!({"speed_mps":44.704,"elevation_deg":16,"azimuth_deg":2,"club_mps":22.352,"path_deg":4,"face_deg":3,"lateral_mm":-7,"spin_rpm":4211}))?["values"].take();
        for k in ["face_deg", "lateral_mm"] {
            assert!(v.get(k).is_none());
        }
        assert_eq!(v["edge_mm"], json!({"value":-7,"source":"projected"}));
        assert_eq!(
            v["projected_face_deg"],
            json!({"value":3,"source":"projected"})
        );
        assert_eq!(v["spin_rpm"]["source"], "inferred");
        assert!((v["ball_mph"]["value"].as_f64().unwrap() - 100.).abs() < 1e-12);
        assert!((v["club_mph"]["value"].as_f64().unwrap() - 50.).abs() < 1e-12);
        for view in POSITIONS {
            let empty = prediction("d", view, &json!({}))?;
            assert!(data::keys(
                &empty,
                &["event_id", "view", "values", "reason"]
            ));
            assert_eq!(
                empty,
                prediction(
                    "d",
                    view,
                    &json!({"reference":[120,16,1],"group":"control"})
                )?
            );
        }
        assert_eq!(
            prediction("d", "Trail", &json!({"launch":{"direction":0}}))?["reason"],
            "incomplete launch"
        );
        Ok(())
    }
    #[test]
    fn all_attempts_are_joined_only_after_predictions() -> Result<()> {
        let cases=Value::Array((0..550).map(|i|json!({"id":format!("e{i}"),"family":format!("f{}",i%500),"grams":45.93,"group":if i<500{"core"}else{"control"},"reference":[110,16,0],"kind":"Stock","club":"7i","environment":"outdoor","exposure_ms":1})).collect());
        let count = Cell::new(0);
        let (r, p) = documents(
            &cases,
            "test",
            |_, _| {
                count.set(count.get() + 1);
                Ok(json!({}))
            },
            |i| {
                assert_eq!(count.get(), 1650);
                Ok(
                    json!({"trial":{"key":format!("e{i}"),"family":format!("f{}",i%500)},"spec":{"miss":i>=500,"shot":[110,16,0,5500,0],"speed":74,"loft":22,"path":0,"face":1,"attack":-4,"side":3,"height":0}}),
                )
            },
        )?;
        assert_eq!(r["rows"].as_array().unwrap().len(), 1650);
        assert_eq!(r["rows"][0]["reference"]["lateral_mm"], 3);
        assert_eq!(r["rows"][1649]["reference"], json!({}));
        assert_eq!(r["rows"][1649]["family_id"], "f49");
        assert_eq!(p["rows"][1649], prediction("e549", "Lead", &json!({}))?);
        let report = measurement::score(&r, &p, None, &[])?;
        assert_eq!(report["panels"].as_array().unwrap().len(), 3);
        for panel in report["panels"].as_array().unwrap() {
            assert_eq!(panel["strikes"], 500);
            assert_eq!(panel["controls"]["n"], 50);
        }
        assert!(partition(&[]).is_err());
        Ok(())
    }
}

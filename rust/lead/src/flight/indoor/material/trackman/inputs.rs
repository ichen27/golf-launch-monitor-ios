//! Pair normalized ball data with raw delivery. Keep every attempt and
//! discard the measurement identifiers after duplicate and correction checks.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
const MPH: f64 = 0.44704;
const YARD: f64 = 0.9144;
const BALL: [(&str, &str, f64); 12] = [
    ("ballSpeed", "ball_speed_mph", MPH),
    ("launchAngle", "launch_angle_deg", 1.),
    ("launchDirection", "launch_direction_deg", 1.),
    ("spinRate", "spin_rate_rpm", 1.),
    ("spinAxis", "spin_axis_deg", 1.),
    ("carry", "carry_yd", YARD),
    ("carrySide", "carry_side_yd", YARD),
    ("maxHeight", "max_height_ft", 0.3048),
    ("hangTime", "hang_time_s", 1.),
    ("landingAngle", "landing_angle_deg", 1.),
    ("total", "total_yd", YARD),
    ("totalSide", "total_side_yd", YARD),
];
const CLUB: [(&str, &str, f64); 9] = [
    ("clubSpeed", "club_speed_mph", MPH),
    ("attackAngle", "attack_angle_deg", 1.),
    ("clubPath", "club_path_deg", 1.),
    ("faceAngle", "face_angle_deg", 1.),
    ("dynamicLoft", "dynamic_loft_deg", 1.),
    ("impactOffset", "impact_offset_mm", 0.001),
    ("impactHeight", "impact_height_mm", 0.001),
    ("dynamicLie", "dynamic_lie_deg", 1.),
    ("swingRadius", "swing_radius_m", 1.),
];
fn club(key: &str) -> Option<&'static str> {
    Some(match key {
        "Driver" => "Driver",
        "4Iron" => "4 Iron",
        "5Iron" => "5 Iron",
        "6Iron" => "6 Iron",
        "7Iron" => "7 Iron",
        "8Iron" => "8 Iron",
        "9Iron" => "9 Iron",
        "3Wood" => "3 Wood",
        "5Wood" => "5 Wood",
        "PitchingWedge" => "Pitching wedge",
        "GapWedge" | "50Wedge" => "Gap wedge",
        "SandWedge" | "54Wedge" | "56Wedge" => "Sand wedge",
        "LobWedge" | "60Wedge" => "Lob wedge",
        _ => return None,
    })
}
fn corrections(path: &Path) -> Result<BTreeMap<String, Value>> {
    let bytes = fs::read(path)?;
    let digest = hash(&bytes);
    let mut csv = csv::Reader::from_reader(bytes.as_slice());
    if csv.headers()?.iter().ne([
        "measurement_id",
        "expected_club",
        "replacement_club",
        "evidence",
    ]) {
        return Err("unexpected club correction columns".into());
    }
    let mut changes = BTreeMap::new();
    for row in csv.records() {
        let row = row?;
        let (id, old, new, evidence) = (&row[0], &row[1], &row[2], &row[3]);
        if id.is_empty() || id.trim() != id || changes.contains_key(id) {
            return Err("expected unique nonempty correction IDs".into());
        }
        if club(old).is_none() || club(new).is_none() || club(old) == club(new) {
            return Err("expected distinct supported clubs".into());
        }
        if !matches!(
            evidence,
            "equipment_log" | "verified_video" | "player_recollection"
        ) {
            return Err("expected independent club evidence".into());
        }
        changes.insert(id.to_owned(),json!({"expected_club":old,"replacement_club":new,"evidence":evidence,"map_sha256":digest}));
    }
    if changes.is_empty() {
        return Err("empty club correction map".into());
    }
    Ok(changes)
}
fn records(path: &Path) -> Result<Vec<(bool, Value)>> {
    if !path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("csv"))
    {
        let mut data = read(path)?;
        let kind = data["kind"].as_str().ok_or("missing activity kind")? == "VIRTUAL_RANGE";
        let Value::Array(rows) = data["strokes"].take() else {
            return Err("expected a TrackMan activity with strokes".into());
        };
        if data
            .get("strokeCount")
            .is_some_and(|v| v.as_u64() != Some(rows.len() as u64))
        {
            return Err("stroke count does not match records".into());
        }
        return Ok(rows.into_iter().map(|v| (kind, v)).collect());
    }
    let mut csv = csv::Reader::from_path(path)?;
    let names = csv.headers()?;
    let fields = names.iter().collect::<BTreeSet<_>>();
    if fields.len() != names.len()
        || [
            "activity",
            "club",
            "measurement_id",
            "normalized_measurement_id",
            "reduced_accuracy",
            "normalized_reduced_accuracy",
            "normalized_ball_speed_mph",
        ]
        .iter()
        .any(|s| !fields.contains(s))
    {
        return Err("expected Trackman-Shots.csv with unique columns".into());
    }
    let mut result = Vec::new();
    for row in csv.deserialize::<BTreeMap<String, String>>() {
        let row = row?;
        let measurement = |spec: &[(&str, &str, f64)], prefix: &str| {
            let mut v = json!({"id":row[&format!("{prefix}measurement_id")],"reducedAccuracy":if matches!(row[&format!("{prefix}reduced_accuracy")].as_str(),""|"[]"){Value::Null}else{json!(true)}});
            for &(k, column, scale) in spec {
                v[k] = json!(row
                    .get(&format!("{prefix}{column}"))
                    .and_then(|text| text.trim().parse::<f64>().ok())
                    .map(|x| x * scale));
            }
            v
        };
        let mut m = measurement(&CLUB, "");
        m["playerDexterity"] = json!(row.get("player_dexterity"));
        result.push((row["activity"]=="Virtual range",json!({"club":row["club"],"measurement":m,"normalizedMeasurement":measurement(&BALL,"normalized_")})));
    }
    Ok(result)
}
fn landing(radial: &Value, side: &Value) -> Option<Value> {
    let (d, y) = (radial.as_f64()?, side.as_f64()?);
    if !(d > 0. && y.abs() < d) {
        return None;
    }
    Some(json!({"forward":d*(1.-(y/d).powi(2)).sqrt(),"right":y}))
}
fn delivery(name: Option<&str>, raw: &Value) -> Option<Value> {
    let name = name?;
    if raw["playerDexterity"] != "Right" {
        return None;
    }
    let mut out = json!({"club":name});
    for (k, source, scale) in [
        ("clubSpeed", "clubSpeed", 1. / MPH),
        ("attack", "attackAngle", 1.),
        ("path", "clubPath", 1.),
        ("face", "faceAngle", 1.),
        ("dynamicLoft", "dynamicLoft", 1.),
        ("side", "impactOffset", 1000.),
        ("height", "impactHeight", 1000.),
    ] {
        let n = raw[source].as_f64()? * scale;
        if !n.is_finite() {
            return None;
        }
        out[k] = json!(n);
    }
    if let (Some(lie), Some(radius)) = (raw["dynamicLie"].as_f64(), raw["swingRadius"].as_f64()) {
        if (20.0..=90.).contains(&lie) && (0.25..=3.).contains(&radius) {
            out["dynamicLie"] = json!(lie);
            out["swingRadius"] = json!(radius);
        }
    }
    Some(out)
}
fn classify(
    row: &mut Value,
    on_range: bool,
    stroke: &Value,
    seen: &mut BTreeSet<String>,
) -> std::result::Result<(), &'static str> {
    if !on_range {
        return Err("other_activity");
    }
    if !stroke.is_object() {
        return Err("invalid_stroke");
    }
    let key = stroke["club"].as_str().unwrap_or("");
    let name = club(key);
    row["club"] = json!(name
        .map(str::to_owned)
        .or_else(|| key
            .strip_suffix("Hybrid")
            .filter(|n| n.len() == 1 && matches!(n.as_bytes()[0], b'1'..=b'9'))
            .map(|n| format!("{n} Hybrid")))
        .unwrap_or_else(|| "Unknown".into()));
    let (raw, norm) = (&stroke["measurement"], &stroke["normalizedMeasurement"]);
    if !raw.is_object() || !norm.is_object() {
        return Err("missing_measurement");
    }
    let id = raw["id"]
        .as_str()
        .filter(|id| !id.trim().is_empty() && norm["id"] == *id)
        .ok_or("unpaired_measurement")?;
    if seen.contains(id) {
        return Err("duplicate");
    }
    if [raw, norm]
        .iter()
        .any(|v| v.get("reducedAccuracy").is_none())
    {
        return Err("unknown_quality");
    }
    if [raw, norm].iter().any(|v| {
        !v["reducedAccuracy"].is_null()
            && !v["reducedAccuracy"].as_array().is_some_and(Vec::is_empty)
    }) {
        return Err("reduced_accuracy");
    }
    let n = |k: &str| norm[k].as_f64().ok_or("incomplete_launch");
    let (speed, loft, direction, spin, axis) = (
        n("ballSpeed")? / MPH,
        n("launchAngle")?,
        n("launchDirection")?,
        n("spinRate")?,
        n("spinAxis")?,
    );
    if !(speed > 0.
        && speed <= 300.
        && loft > 0.
        && loft < 90.
        && direction.abs() < 90.
        && (0.0..=30000.).contains(&spin)
        && axis.abs() <= 180.)
    {
        return Err("invalid_launch");
    }
    let mut target = landing(&norm["carry"], &norm["carrySide"]).ok_or("invalid_landmarks")?;
    for (key, k) in [
        ("peak", "maxHeight"),
        ("hang", "hangTime"),
        ("descent", "landingAngle"),
    ] {
        let x = norm[k]
            .as_f64()
            .filter(|v| *v > 0.)
            .ok_or("invalid_landmarks")?;
        if (key == "hang" && x > 90.) || (key == "descent" && x >= 90.) {
            return Err("invalid_landmarks");
        }
        target[key] = json!(x);
    }
    seen.insert(id.into());
    row["launch"] =
        json!({"speed":speed,"loft":loft,"direction":direction,"spin":spin,"axis":axis});
    row["target"] = target;
    row["total"] = landing(&norm["total"], &norm["totalSide"]).unwrap_or_default();
    row["delivery"] = delivery(name, raw).unwrap_or_default();
    Ok(())
}
pub fn read_exports(paths: &[PathBuf], club_corrections: Option<&Path>) -> Result<Vec<Value>> {
    let changes = club_corrections
        .map(corrections)
        .transpose()?
        .unwrap_or_default();
    let mut seen = BTreeSet::new();
    let mut applied = BTreeSet::new();
    let mut result = Vec::new();
    for (source, path) in paths.iter().enumerate() {
        for (row, (on_range, stroke)) in records(path)?.into_iter().enumerate() {
            let mut record = json!({"shot":result.len()+1,"source":source+1,"row":row+1,"club":"Unknown","launch":null,"target":null,"delivery":null,"total":null});
            let reason = classify(&mut record, on_range, &stroke, &mut seen).err();
            record["reason"] = json!(reason);
            for key in ["measurement", "normalizedMeasurement"] {
                let Some(id) = stroke[key]["id"].as_str() else {
                    continue;
                };
                let Some(change) = changes.get(id) else {
                    continue;
                };
                if !applied.insert(id.to_owned())
                    || reason.is_some()
                    || record["delivery"].is_null()
                {
                    return Err("club correction needs one eligible, complete delivery".into());
                }
                if stroke["club"] != change["expected_club"] {
                    return Err("club correction disagrees with the source selection".into());
                }
                let new = club(change["replacement_club"].as_str().unwrap())
                    .ok_or("invalid club correction")?;
                record["club_correction"] = change.clone();
                record["club"] = json!(new);
                record["delivery"]["club"] = json!(new);
                break;
            }
            result.push(record);
        }
    }
    if applied.len() != changes.len() {
        return Err("club correction references an absent measurement".into());
    }
    Ok(result)
}

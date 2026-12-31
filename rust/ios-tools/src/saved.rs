//! Only saved comparison measurements enter the blind return. Never copy
//! shot UUIDs, trigger claims, reference labels, proposals or optical checks.
use super::*;
use crate::validation::{camera, impact, number, DELIVERY};
use std::collections::BTreeSet;
const LAUNCH: [(&str, &str); 3] = [
    ("ball_mph", "mph"),
    ("elevation_deg", "elevation"),
    ("direction_deg", "direction"),
];

fn text(s: &Value) -> Result<&str> {
    s.as_str()
        .filter(|x| !x.is_empty() && x.trim() == *x)
        .ok_or_else(|| "expected nonblank identifier".into())
}

fn reading(field: &str, value: &Value, source: &str) -> Result<Value> {
    let x = number(field, value.as_f64().ok_or("missing numeric reading")?)?;
    if field == "ball_mph" && x < 0. {
        return Err("invalid ball speed".into());
    }
    Ok(json!({"source":source,"value":x}))
}
fn values(v: &Value, view: &str) -> Result<Value> {
    let mut out = json!({});
    for (key, item) in v["readings"].as_object().ok_or("expected saved readings")? {
        let Some((mut name, _)) = LAUNCH.into_iter().chain(DELIVERY).find(|(_, k)| k == key) else {
            return Err("unknown saved field".into());
        };
        if item.as_object().is_none_or(|m| {
            m.keys()
                .any(|k| !matches!(k.as_str(), "value" | "source" | "confidence" | "errorScale"))
        }) {
            return Err("unexpected reading field".into());
        }
        let launch = LAUNCH.iter().any(|(_, k)| k == key);
        let image = match view {
            "trail" => matches!(
                key.as_str(),
                "speed" | "path" | "attack" | "lateralMM" | "heightMM"
            ),
            "lead" => matches!(key.as_str(), "speed" | "path"),
            "close" => matches!(
                key.as_str(),
                "speed" | "path" | "face" | "loft" | "lateralMM" | "heightMM"
            ),
            _ => false,
        };
        let source = match item["source"].as_str() {
            Some("projected") if view == "lead" && key == "face" => {
                name = "projected_face_deg";
                "projected"
            }
            Some("projected") if view == "lead" && key == "lateralMM" => {
                name = "edge_mm";
                "projected"
            }
            Some("tracked" | "estimated") if launch || image => "image",
            Some("tracked" | "estimated") if view == "behind" => "unknown",
            Some("inferred") if !launch => "inferred",
            _ => return Err("unsupported saved evidence source".into()),
        };
        out[name] = reading(name, &item["value"], source)?;
    }
    let spin = &v["spin"];
    if !spin.is_null() {
        if spin.as_object().is_none_or(|m| {
            m.keys()
                .any(|k| !matches!(k.as_str(), "source" | "rpm" | "axisDegrees" | "reason"))
        }) {
            return Err("unexpected spin field".into());
        }
        let source = match spin["source"].as_str() {
            Some("unavailable") if spin["rpm"].is_null() && spin["axisDegrees"].is_null() => {
                return Ok(out)
            }
            Some("estimated") => "inferred",
            Some("optical") if matches!(view, "lead" | "trail") => "optical",
            _ => return Err("invalid saved spin source".into()),
        };
        out["spin_rpm"] = reading("spin_rpm", &spin["rpm"], source)?;
        out["axis_deg"] = reading("axis_deg", &spin["axisDegrees"], source)?;
    }
    Ok(out)
}

pub fn export(root: &Path, mut index: Value, run: &str) -> Result<Value> {
    if !data::keys(
        &index,
        &[
            "schema", "dataset", "version", "mode", "split", "stage", "rows",
        ],
    ) || index["schema"].as_u64() != Some(1)
        || index["mode"] != "live"
        || index["stage"] != "saved"
        || !matches!(index["split"].as_str(), Some("dev" | "test"))
        || text(&index["dataset"]).is_err()
        || text(&index["version"]).is_err()
        || run.is_empty()
        || run.trim() != run
    {
        return Err("invalid blind capture index or run".into());
    }
    let rows = index["rows"]
        .as_array_mut()
        .filter(|a| !a.is_empty())
        .ok_or("missing attempt roster")?;
    let mut attempts = BTreeSet::new();
    let mut shots = BTreeSet::new();
    for (i, row) in rows.iter_mut().enumerate() {
        let mut parse = || -> Result<Value> {
            if !data::keys(row, &["event_id", "view", "shot_id"]) {
                return Err("expected only event_id, view and shot_id".into());
            }
            let event = text(&row["event_id"])?;
            let view = text(&row["view"])?;
            camera(view)?;
            let id = data::uuid(row["shot_id"].as_str().ok_or("invalid shot ID")?, true)?;
            if !attempts.insert((event.to_owned(), view.to_owned()))
                || !id.is_empty() && !shots.insert(id.clone())
            {
                return Err("duplicate attempt or shot ID".into());
            }
            let shot = if id.is_empty() {
                Value::Null
            } else {
                let shot = data::load(&root.join(&id).join("shot.json"))?;
                if !shot["calibration"].is_object() || !shot["calibration"]["foam"].is_null() {
                    return Err("expected regulation shot".into());
                }
                if !shot["portraitClipID"].is_null() && shot["portraitClipID"] != id {
                    return Err("portrait clip ID mismatch".into());
                }
                shot
            };
            let (record, status) = impact(&shot, &id, view, false)?;
            let mut result = json!({"event_id":event,"view":view,"values":{}});
            if status != "saved" {
                result["reason"] = json!(status);
            } else {
                result["values"] = values(&record, view)?;
                match LAUNCH
                    .iter()
                    .filter(|(name, _)| result["values"].get(name).is_some())
                    .count()
                {
                    3 => (),
                    0 => result["reason"] = json!("missing_launch"),
                    _ => result["reason"] = json!("partial_launch"),
                }
            }
            Ok(result)
        };
        *row = parse().map_err(|e| format!("invalid saved row {}: {e}", i + 1))?;
    }
    index["run"] = json!(run);
    Ok(index)
}

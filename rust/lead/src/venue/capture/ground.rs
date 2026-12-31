//! Validate the sidecar recorded with each original clip. Do not substitute
//! shot metadata when a Behind capture contains placeholder calibration.
use super::*;
use glam::DVec3 as V;
const SIZE: usize = WIDTH + 3;
fn position(v: &str) -> Result<usize> {
    match v {
        "behind" => Ok(0),
        "trail" | "close" => Ok(1),
        "lead" => Ok(2),
        _ => Err("unknown position".into()),
    }
}
pub(super) fn uuid(s: &str) -> Result<String> {
    if s.len() != 36
        || !s.as_bytes().iter().enumerate().all(|(i, v)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                *v == b'-'
            } else {
                v.is_ascii_hexdigit()
            }
        })
    {
        return Err("expected capture UUID".into());
    }
    Ok(s.to_ascii_lowercase())
}
fn key(row: &Value) -> Result<String> {
    uuid(text(&row["id"])?)
}
fn angles(up: V, view: &str) -> Result<(f64, f64)> {
    let tilt = (-up.z).atan2(up.x.hypot(up.y)).to_degrees();
    let roll = if view == "behind" {
        up.y.atan2(-up.x)
    } else {
        up.x.atan2(up.y)
    }
    .to_degrees();
    let ok = match view {
        "behind" => up.x < -0.7 && up.y.abs() < 0.35,
        "trail" => up.y > 0.7,
        "close" => (tilt - 52.38).abs() <= 3.0001 && roll.abs() <= 1.5001,
        "lead" => (44.9999..=75.0001).contains(&tilt) && roll.abs() <= 1.5001,
        _ => false,
    };
    if !ok {
        return Err("mount out of range".into());
    }
    Ok((tilt, roll))
}
fn pose(scan: &Value, view: &str, current: V) -> Result<[f64; 3]> {
    if scan.as_object().is_none_or(|v| v.len() != 10) {
        return Err("malformed scan".into());
    }
    let v = |k: &str| number(&scan[k]);
    let (h, t, r) = (v("scanHeightM")?, v("scanTiltDeg")?, v("scanRollDeg")?);
    let k = position(view)?;
    let range = [0.2987..=1.6003, 0.1005..=1.6003, 0.4998..=2.5];
    let error = v("scanGravityErrorDeg")?;
    let pair = v("scanHasPair")?;
    if v("scanVersion")? != 1.
        || v("scanPosition")? != k as f64
        || pair != 0. && !(k == 0 && pair == 1.)
        || !range[k].contains(&h)
        || !(0.0..2.).contains(&error)
    {
        return Err("invalid scan".into());
    }
    let old = V::new(v("scanUpX")?, v("scanUpY")?, v("scanUpZ")?);
    if (old.length() - 1.).abs() >= 0.0001 || (current.length() - 1.).abs() >= 0.02 {
        return Err("invalid gravity".into());
    }
    let (tilt, roll) = angles(old, view)?;
    let up = current.normalize();
    angles(up, view)?;
    let drift = old.normalize().dot(up).clamp(-1., 1.).acos().to_degrees();
    if (tilt - t).abs() >= 0.0001
        || (roll - r).abs() >= 0.0001
        || drift >= 2.
        || (drift - error).abs() > 0.001
    {
        return Err("inconsistent pose".into());
    }
    Ok([h, t, r])
}
fn sidecar(path: &Path, id: &str, view: &str) -> Result<(&'static str, Option<[f64; 3]>)> {
    let r = parse(&fs::read(path)?)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("invalid name")?;
    if !r.is_object() || r.get("id").is_some() && key(&r)? != id {
        return Err("mismatched id".into());
    }
    let invalid = |v: &Value| {
        ["demo", "mountChanged", "interrupted"]
            .iter()
            .any(|k| v.get(k).is_some_and(|f| f != false))
    };
    if invalid(&r) {
        return Ok(("invalid_capture", None));
    }
    let (capture, actual, up) = if let Some(c) = r.get("capture") {
        if key(&r)? != id || invalid(c) || c["demo"] != false {
            return Ok(("invalid_capture", None));
        }
        if name == "shot.json" {
            if !r["portraitClipID"].is_null() {
                return Ok(("use_original_clip", None));
            }
            let camera = match &r["impactCamera"] {
                Value::Null => "trail",
                v if v == "lead" => "lead",
                v if v == "closeTrail" => "close",
                _ => return Err("unexpected camera".into()),
            };
            (c, camera, V::from(vector(&r["calibration"]["up"])?))
        } else {
            if !r["continuous"]["lastProgressBeforeMountChange"].is_null() {
                return Ok(("invalid_capture", None));
            }
            let camera = if !r["impactPosition"].is_null() {
                if !r["viewpoint"].is_null() {
                    return Err("conflicting cameras".into());
                }
                match text(&r["impactPosition"])? {
                    "Lead side" => "lead",
                    "Trail-side impact" => "close",
                    _ => return Err("unknown impact position".into()),
                }
            } else {
                match text(&r["viewpoint"])? {
                    "trailArm" => "behind",
                    "rear" => "trail",
                    "lead" => "lead",
                    _ => return Err("unknown viewpoint".into()),
                }
            };
            if r["mount"]
                != if camera == "behind" {
                    "portrait"
                } else {
                    "landscape"
                }
            {
                return Err("wrong mount".into());
            }
            (c, camera, V::from(vector(&r["upRaw"])?))
        }
    } else {
        let close = r
            .get("close")
            .map_or(Some(false), Value::as_bool)
            .ok_or("invalid close flag")?;
        if name != "capture.json"
            || r["version"] != 1
            || if close {
                r["cameraModel"] != "horizontalClose"
            } else {
                !r["cameraModel"].is_null()
            }
        {
            return Err("unexpected impact archive".into());
        }
        let tilt = number(&r["downTiltDegrees"])?;
        let bank = number(&r["rollDegrees"])?;
        if tilt.abs() > 90. || bank.abs() > 180. {
            return Err("invalid angles".into());
        }
        let (s, c) = tilt.to_radians().sin_cos();
        let (sr, cr) = bank.to_radians().sin_cos();
        (
            &r,
            if close { "close" } else { "lead" },
            V::new(sr * c, cr * c, -s),
        )
    };
    if actual != view {
        return Ok(("wrong_position", None));
    }
    let Some(scan) = capture.get("groundScan") else {
        return Ok(("missing_scan", None));
    };
    Ok(("paired", Some(pose(scan, view, up)?)))
}
pub fn join(videos: &[Value], paths: &[PathBuf], view: &str) -> Result<Vec<Value>> {
    position(view)?;
    let mut by_id = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for p in paths {
        let folder = p
            .parent()
            .and_then(Path::file_name)
            .and_then(|s| s.to_str())
            .ok_or("expected capture directory")?;
        if !matches!(
            p.file_name().and_then(|s| s.to_str()),
            Some("capture.json" | "shot.json")
        ) || by_id.insert(uuid(folder)?, p).is_some()
        {
            return Err("list one native sidecar per UUID".into());
        }
    }
    let mut out = vec![];
    for v in videos {
        let id = key(v)?;
        if !seen.insert(id.clone())
            || v.get("position").map(text).transpose()?.unwrap_or("behind") != view
        {
            return Err("duplicate video id or wrong position".into());
        }
        let mut row = json!({"id":id,"position":view,"features":null});
        let status = if v["features"].is_null() {
            "missing_video"
        } else if let Some(path) = by_id.get(&id) {
            let paired = || -> Result<_> {
                let x = vector::<WIDTH>(&v["features"])?;
                let (status, pose) = sidecar(path, &id, view)?;
                Ok((x, status, pose))
            };
            match paired() {
                Ok((x, status, pose)) => {
                    if let Some(p) = pose {
                        let mut values = x.to_vec();
                        values.extend(p);
                        row["features"] = json!(values)
                    }
                    status
                }
                Err(_) => "invalid_pair",
            }
        } else {
            "missing_sidecar"
        };
        row["status"] = json!(status);
        out.push(row)
    }
    Ok(out)
}
pub fn fit(rows: &[Value], labels: &[Value], view: &str) -> Result<(Value, Value)> {
    position(view)?;
    let mut y = BTreeMap::new();
    for r in labels {
        if r.as_object()
            .is_none_or(|v| v.len() != 3 || !v.contains_key("strike"))
            || r["split"] != "train"
            || !(r["strike"].is_null() || r["strike"].is_boolean())
            || y.insert(key(r)?, r["strike"].as_bool()).is_some()
        {
            return Err("expected unique training labels".into());
        }
    }
    let mut data = vec![];
    for r in rows {
        if r["position"] != view {
            return Err("unmatched training position".into());
        }
        if let Some(label) = y.remove(&key(r)?).ok_or("unmatched training attempt")? {
            let v = r.get("features").ok_or("missing features key")?;
            if !v.is_null() {
                data.push((vector::<SIZE>(v)?, label))
            }
        }
    }
    if !y.is_empty() {
        return Err("unmatched training labels".into());
    }
    let (mut model, counts) = logistic(&data, rows.len())?;
    model["position"] = json!(view);
    Ok((model, counts))
}
pub fn predict(model: &Value, row: &Value) -> Result<Option<f64>> {
    position(text(&model["position"])?)?;
    if model["version"] != 1 || model["position"] != row["position"] {
        return Err("incompatible model".into());
    }
    let v = row.get("features").ok_or("missing features key")?;
    if v.is_null() {
        return Ok(None);
    }
    Ok(Some(probability::<SIZE>(model, v)?))
}
pub(super) fn run(args: &[String]) -> Result<()> {
    let [view, video, list, flags @ ..] = args else {
        return Err("ground-video POSITION VIDEO.jsonl PATHS.txt [--model MODEL.json | --train LABELS.jsonl --output NEW_MODEL.json]".into());
    };
    let root = Path::new(list)
        .parent()
        .ok_or("missing sidecar directory")?;
    let paths = fs::read_to_string(list)?
        .lines()
        .filter(|s| !s.is_empty())
        .map(|s| root.join(s))
        .collect::<Vec<_>>();
    let attempts = join(&rows(video.as_ref())?, &paths, view)?;
    let mut opts = BTreeMap::new();
    for pair in flags.chunks(2) {
        if pair.len() != 2
            || !matches!(pair[0].as_str(), "--train" | "--model" | "--output")
            || opts.insert(pair[0].as_str(), pair[1].as_str()).is_some()
        {
            return Err("unknown, repeated or incomplete option".into());
        }
    }
    match (
        opts.get("--train"),
        opts.get("--output"),
        opts.get("--model"),
    ) {
        (Some(src), Some(dst), None) => {
            let (model, counts) = fit(&attempts, &rows(Path::new(src))?, view)?;
            write_model(dst, &model)?;
            println!("{counts}")
        }
        (None, None, Some(src)) => {
            let model = parse(&fs::read(src)?)?;
            for r in &attempts {
                println!(
                    "{}",
                    json!({"id":r["id"],"status":r["status"],"score":predict(&model,r)?})
                )
            }
        }
        (None, None, None) => {
            let mut status = BTreeMap::new();
            for r in &attempts {
                *status.entry(text(&r["status"])?).or_insert(0) += 1
            }
            println!("{}", json!({"total":attempts.len(),"status":status}))
        }
        _ => return Err("training requires --output and may not be combined with --model".into()),
    }
    Ok(())
}

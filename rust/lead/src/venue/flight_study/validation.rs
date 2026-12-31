//! Compare independently timed observations with the exact first airborne
//! segment. Only club delivery and conditions cross the simulation boundary.
use super::{json, list, number, point, read, string, Command, Path, Result, Stdio, Value, V};
use serde_json::Map;
use std::{f64::consts::PI, io::Write};

fn fields(v: &Value, allowed: &[&str]) -> Result<()> {
    if v.as_object()
        .is_some_and(|m| m.keys().all(|k| allowed.contains(&k.as_str())))
    {
        Ok(())
    } else {
        Err("unexpected object or keys".into())
    }
}
const LANDMARKS: [&str; 5] = ["forward", "right", "peak", "hang", "descent"];
struct Segment {
    mode: &'static str,
    keys: Vec<(f64, V)>,
    prediction: Value,
}

impl Segment {
    fn first(shot: &Value) -> Result<Self> {
        if shot["engine"] != "arc-lab/materials-v2" || number(&shot["fps"])? != 240. {
            return Err("expected a 240 Hz Arc Lab material simulation".into());
        }
        let events = list(&shot["events"])?;
        if events.is_empty() || !events.iter().all(Value::is_object) {
            return Err("expected contact events".into());
        }
        let club = events[0]["kind"] == "club";
        let hit = events
            .get(usize::from(club))
            .filter(|e| e["kind"] == "ground")
            .ok_or("expected unobstructed flight through first ground contact")?;
        let end = number(&hit["time"])?;
        if end <= 0. || end > 90. {
            return Err("invalid ground time".into());
        }
        let positions = list(&shot["positions_m"])?;
        // Compare seconds directly. end * 240 can round up at an exact tick.
        if positions.len() < 2 || (positions.len() - 1) as f64 / 240. < end {
            return Err("truncated flight".into());
        }
        let mut keys = Vec::new();
        for (i, p) in positions.iter().enumerate() {
            let t = i as f64 / 240.;
            if t >= end {
                break;
            }
            keys.push((t, point(p)?));
        }
        if keys[0].1 != V::ZERO {
            return Err("invalid launch origin".into());
        }
        let landing = point(&hit["position"])?;
        keys.push((end, landing));
        let v = point(&hit["incoming"])?;
        let omega = point(&hit["omegaIn"])?;
        let peak = keys.iter().map(|(_, p)| p.z).fold(0., f64::max);
        let prediction = json!({"forward":landing.x,"right":landing.y,"peak":peak,"hang":end,
            "descent":(-v.z).atan2(v.x.hypot(v.y)).to_degrees(),
            "landingSpeedMps":v.length(),"landingSpinRpm":omega.length()*30./PI});
        Ok(Self {
            mode: if club { "club" } else { "supplied_launch" },
            keys,
            prediction,
        })
    }
    fn timed(&self, track: &Value, observed_end: f64) -> Result<Value> {
        fields(track, &["timeS", "positionsM"])?;
        let times = list(&track["timeS"])?;
        let measured = list(&track["positionsM"])?;
        if times.is_empty() || times.len() != measured.len() {
            return Err("expected paired flight samples".into());
        }
        let mut last = 0.;
        let mut bias = V::ZERO;
        let (mut count, mut sum, mut squares, mut max) = (0usize, 0., 0., 0f64);
        for (time, observation) in times.iter().zip(measured) {
            let t = number(time)?;
            let p = point(observation)?;
            if t <= last || t > observed_end {
                return Err(
                    "timestamps must increase after launch through measured landing".into(),
                );
            }
            last = t;
            let j = self.keys.partition_point(|(x, _)| *x < t);
            if j == self.keys.len() {
                continue;
            }
            let (t0, p0) = self.keys[j - 1];
            let (t1, p1) = self.keys[j];
            let delta = p0.lerp(p1, (t - t0) / (t1 - t0)) - p;
            let distance = delta.length();
            count += 1;
            bias += delta;
            sum += distance;
            squares += distance * distance;
            max = max.max(distance);
        }
        let mut result = json!({"observed":times.len(),"compared":count,"past_simulated_landing":times.len()-count});
        if count > 0 {
            let n = count as f64;
            result["first_s"] = times[0].clone();
            result["last_s"] = times[count - 1].clone();
            result["bias_m"] = json!((bias / n).to_array());
            result["mean_distance_m"] = json!(sum / n);
            result["rms_distance_m"] = json!((squares / n).sqrt());
            result["max_distance_m"] = json!(max);
        }
        Ok(result)
    }
}

/// Signed residuals are simulated minus observed. Unobserved quantities are
/// omitted. A missing lateral or forward measurement leaves the miss unknown.
pub fn compare(shot: &Value, reference: &Value) -> Result<Value> {
    let segment = Segment::first(shot)?;
    fields(reference, &["source", "target", "track"])?;
    let source = string(&reference["source"])?;
    if !matches!(source, "normalized" | "independent" | "synthetic") {
        return Err("declare a normalized, independent or synthetic reference".into());
    }
    let target = reference["target"]
        .as_object()
        .ok_or("expected flight landmarks")?;
    let track = reference.get("track");
    if target.is_empty()
        || (track.is_some() && !target.contains_key("hang"))
        || (source == "normalized"
            && (track.is_some()
                || target.len() != LANDMARKS.len()
                || !LANDMARKS.iter().all(|x| target.contains_key(*x))))
    {
        return Err("flight landmarks inconsistent with source".into());
    }
    let mut errors = Map::new();
    for (key, v) in target {
        let v = number(v)?;
        if !match key.as_str() {
            "right" => true,
            "hang" => v > 0. && v <= 90.,
            "descent" => (-90. ..=90.).contains(&v) && (source != "normalized" || v > 0.),
            "landingSpinRpm" => v >= 0.,
            "peak" | "forward" | "landingSpeedMps" => v > 0.,
            _ => false,
        } {
            return Err(format!("invalid landmark {key}").into());
        }
        errors.insert(key.into(), json!(number(&segment.prediction[key])? - v));
    }
    let miss = match (errors.get("forward"), errors.get("right")) {
        (Some(x), Some(y)) => Some(number(x)?.hypot(number(y)?)),
        _ => None,
    };
    let timed = track
        .map(|t| segment.timed(t, number(&target["hang"])?))
        .transpose()?;
    Ok(
        json!({"mode":segment.mode,"source":source,"landing_miss_m":miss,"signed_errors":errors,"track":timed}),
    )
}

pub fn validate_request(request: &Value) -> Result<()> {
    fields(
        request,
        &[
            "ball",
            "surface",
            "fps",
            "delivery",
            "air",
            "heightM",
            "terrain",
            "golfStudy",
            "golfAero",
            "setupId",
            "faceFrame",
        ],
    )?;
    if request["ball"] != "golf" {
        return Err("expected a golf delivery".into());
    }
    if let Some(frame) = request.get("faceFrame") {
        if !matches!(string(frame)?, "strike" | "center" | "flat") {
            return Err("unknown delivery face frame".into());
        }
    }
    let mut keys = vec![
        "club",
        "clubSpeed",
        "attack",
        "path",
        "face",
        "dynamicLoft",
        "side",
        "height",
    ];
    let delivery = &request["delivery"];
    if !keys.iter().all(|k| delivery.get(*k).is_some()) {
        return Err("expected delivery and strike measurements".into());
    }
    keys.push("headOmegaRadS");
    fields(delivery, &keys)?;
    if let Some(air) = request.get("air") {
        let mut weather = vec!["altitudeM", "pressureHpa", "temperatureC", "humidityPct"];
        if let Some(density) = air.get("density") {
            if number(density)? <= 0. || weather.iter().any(|w| air.get(*w).is_some()) {
                return Err("specify positive air density or weather measurements".into());
            }
        }
        weather.extend(["density", "wind", "shearExponent"]);
        fields(air, &weather)?;
        if let Some(w) = air.get("wind") {
            point(w)?;
        }
    }
    Ok(())
}

const VISION: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../vision/");
fn bridge(name: &str, arc: &Path, request: &Value) -> Result<Value> {
    let mut child = Command::new("node")
        .arg(Path::new(VISION).join(name))
        .arg(arc)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let sent = child
        .stdin
        .take()
        .ok_or("missing simulator input")?
        .write_all(&serde_json::to_vec(request)?);
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(format!(
            "Arc Lab replay failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    sent?;
    Ok(serde_json::from_slice(&output.stdout)?)
}

/// The shared JavaScript engine checks its pinned source before simulating.
pub fn simulate(arc: &Path, request: &Value) -> Result<Value> {
    let result = bridge("material_replay.mjs", arc, request)?;
    if result["review_only"] != true || number(&result["fps"])? != 240. {
        return Err("expected a 240 Hz review from Arc Lab".into());
    }
    Ok(result)
}

pub fn evaluate(arc: &Path, mut request: Value, reference: &Path) -> Result<Value> {
    validate_request(&request)?;
    if request.get("faceFrame").is_none() {
        request["faceFrame"] = json!("flat");
    }
    let shot = simulate(arc, &request)?;
    // Open held-out observations only after the solver has returned.
    let mut report = compare(&shot, &read(reference)?)?;
    report["air"] = shot["properties"]["air"].clone();
    report["face_frame"] = request["faceFrame"].clone();
    report["engine_revision"] = shot["source_sha256"].clone();
    Ok(report)
}

pub fn run(args: &[String]) -> Result<()> {
    let [arc, request, reference] = args else {
        return Err("expected flight-validation ARC REQUEST.json REFERENCE.json".into());
    };
    let result = evaluate(
        Path::new(arc),
        read(Path::new(request))?,
        Path::new(reference),
    )?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use tests::example_equipment;

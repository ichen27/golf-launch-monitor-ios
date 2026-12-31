//! Score only after decoding. Missing and ambiguous detections remain in
//! the denominator whenever their joint projects inside the displayed frame.
use super::*;
use serde_json::json;

pub const JOINTS: [&str; 13] = [
    "nose",
    "leftShoulder",
    "leftElbow",
    "leftWrist",
    "leftHip",
    "leftKnee",
    "leftAnkle",
    "rightShoulder",
    "rightElbow",
    "rightWrist",
    "rightHip",
    "rightKnee",
    "rightAnkle",
];
#[derive(Clone, Copy)]
pub enum Read {
    Missing,
    Low,
    ErrorPx(f64),
}
pub type Observations = BTreeMap<(usize, &'static str), Read>;
pub fn observations(truth: &Value, pose: &Value, confidence: f64) -> Result<Observations> {
    if !(0. < confidence && confidence <= 1.) {
        return Err("Confidence must be in (0, 1]".into());
    }
    let [w, h] = [number(&truth["width"])?, number(&truth["height"])?];
    if w.min(h) <= 0. || w != number(&pose["width"])? || h != number(&pose["height"])? {
        return Err("Displayed frame dimensions do not match".into());
    }
    let key = array(&truth["frames"])?;
    let frames = array(&pose["frames"])?;
    let fps = number(&truth["fps"])?;
    if key.len() != size(&pose["decoded"])? || frames.is_empty() {
        return Err("Missing frames or inconsistent movie length".into());
    }
    let stride = fps as usize / 60;
    if number(&pose["hz"])? != 60.
        || ![60., 120., 240.].contains(&fps)
        || frames.len() != key.len().div_ceil(stride)
    {
        return Err("Expected a complete fixed 60 Hz sample schedule".into());
    }
    let mut obs = Observations::new();
    for (f, i) in frames.iter().zip((0..key.len()).step_by(stride)) {
        if size(&f["frame"])? != i || (number(&f["t"])? - i as f64 / fps).abs() > 0.5 / fps {
            return Err("Sample time disagrees with the fixed-rate answer key".into());
        }
        let measured = f["joints"].as_object().ok_or("missing measured joints")?;
        if size(&f["people"])? != 1 && !measured.is_empty() {
            return Err("Ambiguous or missing person cannot supply joints".into());
        }
        for j in JOINTS {
            let target = key[i]["joints"].get(j).ok_or("Incomplete body truth")?;
            if target.is_null() {
                continue;
            }
            let [x, y]: [f64; 2] = serde_json::from_value(target.clone())?;
            if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
                continue;
            }
            let read = if let Some(coords) = measured.get(j) {
                let [u, v, c]: [f64; 3] = serde_json::from_value(coords.clone())?;
                if [u, v, c].iter().any(|n| !(0.0..=1.).contains(n)) {
                    return Err("Expected normalized landmark coordinates and confidence".into());
                }
                if c >= confidence {
                    Read::ErrorPx((u * w - 0.5 - x).hypot(v * h - 0.5 - y))
                } else {
                    Read::Low
                }
            } else {
                Read::Missing
            };
            obs.insert((i, j), read);
        }
    }
    Ok(obs)
}
fn mean(sum: f64, n: usize) -> Option<f64> {
    (n != 0).then(|| sum / n as f64)
}
fn stats(values: impl Iterator<Item = Read>) -> Value {
    let (mut visible, mut read, mut low, mut sum) = (0, 0, 0, 0.);
    for e in values {
        visible += 1;
        match e {
            Read::ErrorPx(x) => {
                read += 1;
                sum += x;
            }
            Read::Low => low += 1,
            Read::Missing => (),
        }
    }
    json!({"visibleJoints":visible,"readJoints":read,"lowConfidence":low,"meanErrorPx":mean(sum,read)})
}

pub fn score(truth: &Value, pose: &Value, confidence: f64) -> Result<Value> {
    let obs = observations(truth, pose, confidence)?;
    let mut frames = vec![];
    for f in array(&pose["frames"])? {
        let i = size(&f["frame"])?;
        let mut frame = stats(JOINTS.iter().filter_map(|j| obs.get(&(i, j)).copied()));
        for k in ["frame", "t", "people"] {
            frame[k] = f[k].clone();
        }
        frames.push(frame);
    }
    let count = |key: &str, n: usize| frames.iter().filter(|f| f[key] == n).count();
    let full = count("visibleJoints", JOINTS.len());
    let mut report = stats(obs.values().copied());
    report["confidence"] = json!(confidence);
    report["total"] = json!(frames.len());
    report["fullyInFrame"] = json!(full);
    report["truncated"] = json!(frames.len() - full);
    report["noPose"] = json!(count("people", 0));
    report["multiple"] = json!(frames.len() - count("people", 0) - count("people", 1));
    report["noReads"] = json!(count("readJoints", 0));
    report["fullReads"] = json!(count("readJoints", JOINTS.len()));
    for j in JOINTS {
        report["joints"][j] = stats(
            obs.iter()
                .filter_map(|((_, name), v)| (*name == j).then_some(*v)),
        );
    }
    report["frames"] = Value::Array(frames);
    Ok(report)
}

pub fn paired(
    (a, x): (&Value, &Value),
    (b, y): (&Value, &Value),
    confidence: f64,
) -> Result<Value> {
    if a["event"].as_str().is_none_or(str::is_empty)
        || a["event"] != b["event"]
        || a["impact"].as_f64() != b["impact"].as_f64()
        || a["fps"].as_f64() != b["fps"].as_f64()
        || array(&a["frames"])?.len() != array(&b["frames"])?.len()
    {
        return Err("Expected the same swing and capture times".into());
    }
    let x = observations(a, x, confidence)?;
    let y = observations(b, y, confidence)?;
    let common = x
        .iter()
        .filter_map(|(k, &v)| y.get(k).map(|&other| (v, other)))
        .collect::<Vec<_>>();
    let (mut n, mut left, mut right) = (0, 0., 0.);
    for &(u, v) in &common {
        if let (Read::ErrorPx(u), Read::ErrorPx(v)) = (u, v) {
            n += 1;
            left += u;
            right += v;
        }
    }
    Ok(
        json!({"confidence":confidence,"visibleBoth":common.len(),"readBoth":n,
        "first":stats(common.iter().map(|p|p.0)), "second":stats(common.iter().map(|p|p.1)),
        "firstMatchedMeanErrorPx":mean(left,n),"secondMatchedMeanErrorPx":mean(right,n)}),
    )
}
pub fn run(args: &[String]) -> Result<()> {
    let mut filenames = vec![];
    let (mut pair, mut confidence) = (None, 0.5);
    let mut it = args.iter();
    while let Some(x) = it.next() {
        match x.as_str() {
            "--confidence" => confidence = it.next().ok_or("missing threshold")?.parse()?,
            "--pair" if pair.is_none() => {
                pair = Some([
                    it.next().ok_or("missing paired truth")?,
                    it.next().ok_or("missing paired pose")?,
                ])
            }
            _ if !x.starts_with('-') => filenames.push(x),
            _ => return Err(format!("unexpected argument {x}").into()),
        }
    }
    let [truth, pose] = filenames.as_slice() else {
        return Err(
            "usage: lead whole-pose TRUTH POSE [--pair OTHER_TRUTH OTHER_POSE] [--confidence C]"
                .into(),
        );
    };
    let read = |p: &str| -> Result<Value> { Ok(serde_json::from_slice(&fs::read(p)?)?) };
    let (t, p) = (read(truth)?, read(pose)?);
    let report = if let Some([a, b]) = pair {
        paired((&t, &p), (&read(a)?, &read(b)?), confidence)?
    } else {
        score(&t, &p, confidence)?
    };
    println!("{report}");
    Ok(())
}
#[cfg(test)]
mod tests;

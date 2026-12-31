//! Post-replay sensitivity only. Keep the exact automatic tracks fixed.
//! Never use this diagnostic sweep to pick a calibration from the test scores.
use lead::{field, solve};
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[derive(Default)]
struct Errors {
    n: usize,
    signed: [f64; 3],
    absolute: [f64; 3],
    above: usize,
    passed: usize,
}
impl Errors {
    fn add(&mut self, p: [f64; 3], y: [f64; 3]) {
        let d = std::array::from_fn::<_, 3, _>(|i| p[i] - y[i]);
        self.n += 1;
        self.above += usize::from(d[0] > 0.);
        self.passed += usize::from(d[0].abs() <= 3. && d[1].abs() <= 1.5 && d[2].abs() <= 1.5);
        for (i, v) in d.into_iter().enumerate() {
            self.signed[i] += v;
            self.absolute[i] += v.abs();
        }
    }
    fn value(&self) -> Value {
        let avg = |a: [f64; 3]| a.map(|x| (self.n > 0).then(|| x / self.n as f64));
        json!({"n":self.n,"above":self.above,"mae":avg(self.absolute),"bias":avg(self.signed),"passes":self.passed})
    }
}
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let [field_root, run, output] = args.as_slice() else {
        return Err("expected FIELD RUN NEW_OUTPUT".into());
    };
    let folder = Path::new(run);
    let pred = fs::read(folder.join("predictions.json"))?;
    let report: Value = serde_json::from_slice(&fs::read(folder.join("report.json"))?)?;
    use sha2::{Digest, Sha256};
    if format!("{:x}", Sha256::digest(&pred)) != report["predictions_sha256"] {
        return Err("wrong replay".into());
    }
    let predictions: Value = serde_json::from_slice(&pred)?;
    let mut errors = BTreeMap::<String, Errors>::new();
    for id in field::ids(field_root.as_ref())? {
        let p = &predictions["shots"][&id]["auto"];
        if p.is_null() {
            continue;
        }
        let windows = field::load(field_root.as_ref(), &id)?;
        let w = windows
            .iter()
            .find(|w| w.mode == "auto")
            .ok_or("missing auto")?;
        let expected: [f64; 3] = serde_json::from_value(p["raw"].clone())?;
        let ball: Vec<[f64; 5]> = serde_json::from_value(p["ball_track"].clone())?;
        let r = &report["shots"][&id]["reference"];
        let y = serde_json::from_value(json!([
            r["ball_speed_mph"],
            r["launch_deg"],
            r["direction_deg"]
        ]))?;
        for (name, ms, scale, limit) in [
            ("frozen_geometry", 3., 1., 37),
            ("global_shutter", 0., 1., 37),
            ("reverse_readout", -3., 1., 37),
            ("shorter_depth", 3., 0.95, 37),
            ("longer_depth", 3., 1.05, 37),
            ("first_six", 3., 1., 6),
        ] {
            let mut cam = w.camera.clone();
            cam["readout_s"] = json!(ms * 0.001);
            for v in cam["eye"].as_array_mut().ok_or("camera eye")? {
                *v = json!(scale * v.as_f64().ok_or("bad eye")?);
            }
            let g = solve::solve(&cam, w.address, &ball[..limit.min(ball.len())], &[]);
            if name == "frozen_geometry" && g.launch != Some(expected) {
                return Err(format!("reconstruction mismatch {id}").into());
            }
            if let Some(v) = g.launch {
                for key in [name.to_string(), format!("{name}_take_{}", &id[..1])] {
                    errors.entry(key).or_default().add(v, y);
                }
            }
        }
    }
    let result: BTreeMap<_, _> = errors.iter().map(|(k, v)| (k, v.value())).collect();
    use std::io::Write;
    fs::File::create_new(output)?.write_all(&serde_json::to_vec_pretty(&json!({"order":["mph","elevation_deg","direction_deg"],
        "scope":"Diagnostic only. Fixed automatic image tracks, geometry before learned residuals. No calibration adopted.","errors":result}))?)?;
    Ok(())
}

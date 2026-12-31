//! Blind Swift audit transport. Each luma packet contains frame count,
//! camera settings and a noisy rest point, with all reference data omitted.
use super::*;
use scene::{Shot, FPS, FRAMES};
use std::{
    io::{BufRead, BufReader, BufWriter, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
pub struct Audit {
    child: Child,
    input: Option<BufWriter<ChildStdin>>,
    output: BufReader<ChildStdout>,
}
impl Audit {
    pub fn open(
        exe: &Path,
        shutter: f64,
        optical: bool,
        fit: Option<&Path>,
        networks: Option<&Path>,
    ) -> Result<Self> {
        if !(shutter > 0. && shutter <= 1. / FPS) {
            return Err("invalid shutter".into());
        }
        let mut command = Command::new(exe.canonicalize()?);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .env("STRIKE_OPTICAL", if optical { "1" } else { "0" })
            .env("STRIKE_EXPOSURE_SECONDS", shutter.to_string());
        for (name, path) in [("STRIKE_FIT", fit), ("STRIKE_NETWORK_DIR", networks)] {
            command.env_remove(name);
            if let Some(p) = path {
                command.env(name, p.canonicalize()?);
            }
        }
        let mut child = command.spawn()?;
        Ok(Self {
            input: Some(BufWriter::new(child.stdin.take().unwrap())),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        })
    }
    pub fn predict(&mut self, shot: &Shot, tilt: f64, shutter: f64) -> Result<Value> {
        Ok(Self::predict_many(std::slice::from_mut(self), shot, tilt, shutter)?.remove(0))
    }
    pub fn predict_many(
        systems: &mut [Self],
        shot: &Shot,
        tilt: f64,
        shutter: f64,
    ) -> Result<Vec<Value>> {
        let b = scene::render(shot, tilt, shutter)?;
        let mut write = |bytes: &[u8]| -> Result<()> {
            for system in &mut *systems {
                system
                    .input
                    .as_mut()
                    .ok_or("closed audit")?
                    .write_all(bytes)?
            }
            Ok(())
        };
        for v in [FRAMES as f64, FPS, b.fov, tilt, b.tap.x, b.tap.y] {
            write(&v.to_le_bytes())?
        }
        for k in 0..FRAMES {
            write(&b.frame(k)?)?
        }
        systems
            .iter_mut()
            .map(|s| {
                s.input.as_mut().unwrap().flush()?;
                let mut answer = String::new();
                s.output.read_line(&mut answer)?;
                Ok(serde_json::from_str(&answer)?)
            })
            .collect()
    }
    pub fn finish(mut self) -> Result<()> {
        self.input.take();
        if !self.child.wait()?.success() {
            return Err("Strike audit failed".into());
        }
        Ok(())
    }
}
impl Drop for Audit {
    fn drop(&mut self) {
        self.input.take();
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
pub struct Settings<'a> {
    pub exe: &'a Path,
    pub fit: Option<&'a Path>,
    pub networks: Option<&'a Path>,
    pub downstream: bool,
    pub split: &'a str,
    pub offset: u32,
    pub core: u32,
    pub tilt: f64,
    pub shutter: u32,
    pub optical: bool,
}
pub fn stream_archived(options: Settings<'_>, path: &Path) -> Result<()> {
    let Settings {
        exe,
        fit,
        networks,
        downstream,
        split,
        offset,
        core,
        tilt,
        shutter,
        optical,
    } = options;
    if !(1..=9000).contains(&core)
        || offset > 10000 - core
        || !(45.0..=75.).contains(&tilt)
        || shutter == 0
    {
        return Err("invalid panel size, tilt or exposure".into());
    }
    if split == "train" && !downstream && (fit.is_some() || networks.is_some()) {
        return Err("training requires uncorrected detections".into());
    }
    let exposure = 1. / shutter as f64;
    base(split)?;
    let mut audit = Audit::open(exe, exposure, optical, fit, networks)?;
    let mut file = fs::File::create_new(path)?;
    for panel in PANELS {
        if split == "train" && panel != "core" {
            continue;
        }
        let count = if panel == "core" {
            core
        } else {
            (core / 4).max(1)
        };
        for i in 0..count {
            let q = scene::make_shot(start(split, panel)? + offset + i, panel)?;
            let pred = audit.predict(&q, tilt, exposure)?;
            writeln!(
                file,
                "{}",
                json!({"split":split,"tilt":tilt,"shutter":shutter,"optical":optical,"ref":q,"pred":pred})
            )?
        }
    }
    audit.finish()
}
fn club_cues(r: &Value) -> Result<Vec<f64>> {
    let p = &r["pred"];
    let v = number(p, "speed_mps")? / 50.;
    let e = number(p, "elevation_deg")? / 25.;
    let a = number(p, "azimuth_deg")? / 10.;
    let s = number(p, "club_mps")? / 40.;
    let path = number(p, "path_deg")? / 10.;
    let t = (58. - number(r, "tilt")?) / 13.;
    let n = number(p, "headCount")? - 4.;
    Ok(vec![
        1.,
        v,
        e,
        a,
        s,
        path,
        e * e,
        s * e,
        v * s,
        t,
        t * e,
        t * v,
        n,
        n * e,
        n * s,
    ])
}
pub fn fit_archived(rows: &[Value]) -> Result<Value> {
    if rows.is_empty()
        || rows
            .iter()
            .any(|r| r["split"] != "train" || r["ref"]["panel"] != "core")
    {
        return Err("expected synthetic training strikes only".into());
    }
    let scale_rows = rows
        .iter()
        .filter(|r| r["pred"].get("scale").is_some())
        .collect::<Vec<_>>();
    if scale_rows.len() < 60 {
        return Err("insufficient scale samples".into());
    }
    let x = scale_rows
        .iter()
        .map(|r| series(&r["pred"], "scale"))
        .collect::<Result<Vec<_>>>()?;
    let y = scale_rows
        .iter()
        .map(|r| {
            Ok(
                (number(&r["ref"], "speed_mps")? / number(&r["pred"], "speed_mps")? - 1.)
                    .clamp(-0.06, 0.06),
            )
        })
        .collect::<Result<Vec<_>>>()?;
    let scale = ridge(&x, &y, 0.2, false)?;
    let mut branches = Vec::new();
    for count in [19, 17, 14, 9] {
        let subset = rows
            .iter()
            .filter(|r| {
                r["pred"]["features"]
                    .as_array()
                    .is_some_and(|v| v.len() >= count)
            })
            .collect::<Vec<_>>();
        if subset.len() < 60.max(5 * count) {
            continue;
        }
        let mut x = Vec::new();
        for row in &subset {
            let p = &row["pred"];
            let mut features = series(p, "features")?;
            features.truncate(count);
            if p.get("scale").is_some() && (13.0..=23.).contains(&number(p, "ballPx")?) {
                let d = series(p, "scale")?
                    .iter()
                    .zip(&scale)
                    .map(|(a, b)| a * b)
                    .sum::<f64>();
                if d.abs() < 0.06 {
                    for idx in [1, 4, 8, 12, 16, 18] {
                        if idx < count {
                            features[idx] *= 1. + d
                        }
                    }
                    features[6] *= (1. + d).powi(2)
                }
            }
            x.push(features)
        }
        let coef = |key: &str| -> Result<Vec<f64>> {
            let y = subset
                .iter()
                .map(|r| number(&r["ref"], key))
                .collect::<Result<Vec<_>>>()?;
            ridge(&x, &y, 0.2, true)
        };
        branches.push(
            json!({"count":count,"n":x.len(),"rpm":coef("spin_rpm")?,"axis":coef("axis_deg")?}),
        )
    }
    if branches.is_empty() {
        return Err("insufficient training reads".into());
    }
    let mut weights = json!({});
    for k in ["club_mps", "path_deg", "lateral_mm"] {
        let subset = rows
            .iter()
            .filter(|r| r["pred"].get("speed_mps").is_some() && r["pred"].get(k).is_some())
            .collect::<Vec<_>>();
        if subset.len() < 100 {
            continue;
        }
        let x = subset
            .iter()
            .map(|r| club_cues(r))
            .collect::<Result<Vec<_>>>()?;
        let y = subset
            .iter()
            .map(|r| Ok(number(&r["ref"], k)? - number(&r["pred"], k)?))
            .collect::<Result<Vec<_>>>()?;
        weights[k] = json!(ridge(&x, &y, 0.5, false)?)
    }
    Ok(json!({"version":1,"scaleWeights":scale,"branches":branches,"clubWeights":weights}))
}
pub fn passed(r: &Value) -> bool {
    METRICS[..3]
        .iter()
        .zip([3. * 0.44704, 1.5, 1.5])
        .all(|(&k, tol)| error(r, k, k).is_some_and(|e| e <= tol))
}
pub fn error(r: &Value, key: &str, target: &str) -> Option<f64> {
    let d = r["pred"][key].as_f64()? - r["ref"][target].as_f64()?;
    Some(if target == "axis_deg" {
        angle_error(d)
    } else {
        d.abs()
    })
}
pub(super) fn metric(rows: &[&Value], k: &str, target: &str) -> Value {
    let err = rows
        .iter()
        .filter_map(|r| error(r, k, target))
        .collect::<Vec<_>>();
    if err.is_empty() {
        return json!({"n":0});
    }
    json!({"n":err.len(),"mae":round(mean(&err),3),"p90":round(quantile(&err,0.9),3)})
}
pub fn add_landing(row: &mut Value) -> Result<()> {
    let r = &mut row["ref"];
    if matches!(r["panel"].as_str(), Some("core" | "stress")) {
        let x = launch(r)?;
        if lead::launch::valid_launch(x) {
            let [c, s] = landing(x)?;
            r["carry_yd"] = json!(c);
            r["side_yd"] = json!(s)
        }
    }
    Ok(())
}
pub fn scores(rows: &mut [Value]) -> Result<Value> {
    for r in rows.iter_mut() {
        add_landing(r)?
    }
    let mut out = json!({});
    for panel in PANELS {
        let trials = rows
            .iter()
            .filter(|r| r["ref"]["panel"] == panel)
            .collect::<Vec<_>>();
        if trials.is_empty() {
            continue;
        }
        let reads = trials
            .iter()
            .copied()
            .filter(|r| r["pred"].get("speed_mps").is_some())
            .collect::<Vec<_>>();
        let times = trials
            .iter()
            .map(|r| number(&r["pred"], "processing_ms"))
            .collect::<Result<Vec<_>>>()?;
        let events = trials
            .iter()
            .filter(|r| r["pred"].get("positions").is_some())
            .count();
        let mut item = json!({"attempts":trials.len(),"events":events,"reads":reads.len(),"ms_p50_p95":([0.5,0.95]).map(|f|(100.*quantile(&times,f)).round_ties_even()/100.)});
        if panel == "whiff" {
            item["false_launches"] = json!(reads.len());
            out[panel] = item;
            continue;
        }
        item["passes"] = json!(reads.iter().filter(|r| passed(r)).count());
        item["wrong_side"] = json!(reads
            .iter()
            .filter(|r| {
                let a = number_or(&r["ref"], "azimuth_deg", 0.);
                a.abs() >= 1. && a * number_or(&r["pred"], "azimuth_deg", 0.) < 0.
            })
            .count());
        item["marked"] = json!(trials.iter().filter(|r| r["ref"]["marked"] == true).count());
        for k in METRICS {
            let target = match k {
                "optical_rpm" => "spin_rpm",
                "optical_axis" => "axis_deg",
                _ => k,
            };
            let result = metric(&trials, k, target);
            if result["n"] != 0 {
                item[k] = result
            }
        }
        out[panel] = item
    }
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_training_and_measured_cues() -> Result<()> {
        for split in ["dev", "test"] {
            assert!(fit_archived(&[json!({"split":split,"ref":{"panel":"core"}})]).is_err())
        }
        let row = json!({"split":"train","ref":{"panel":"core","speed_mps":50,"spin_rpm":3000,"axis_deg":3},
            "pred":{"scale":[1,1,0,0,0,1],"speed_mps":51,"ballPx":16,"features":[1,1,1,0,1,1,1,0,0]}});
        let result = fit_archived(&vec![row; 100])?;
        assert_eq!(result["branches"][0]["count"], 9);
        assert_eq!(result["clubWeights"], json!({}));
        assert_eq!(result["scaleWeights"].as_array().unwrap().len(), 6);
        Ok(())
    }
    #[test]
    fn all_launch_metrics_and_no_reads_count() -> Result<()> {
        let r = json!({"panel":"foam","speed_mps":45,"elevation_deg":17,"azimuth_deg":-2,"marked":false});
        let mut rows = vec![
            json!({"ref":r,"pred":{"processing_ms":2}}),
            json!({"ref":r,"pred":r}),
            json!({"ref":r,"pred":r}),
            json!({"ref":{"panel":"whiff"},"pred":{"positions":0,"processing_ms":2}}),
        ];
        for row in &mut rows[1..3] {
            row["pred"]["processing_ms"] = json!(2)
        }
        rows[2]["pred"]["azimuth_deg"] = json!(2);
        let report = scores(&mut rows)?;
        for (k, v) in [
            ("attempts", 3),
            ("reads", 2),
            ("passes", 1),
            ("wrong_side", 1),
        ] {
            assert_eq!(report["foam"][k], v)
        }
        assert_eq!(report["whiff"]["false_launches"], 0);
        Ok(())
    }
}

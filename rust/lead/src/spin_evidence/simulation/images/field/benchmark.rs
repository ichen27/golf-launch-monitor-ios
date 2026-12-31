//! Legacy device export and prelogged roster. Compare only explicit
//! references. Missing triggers, no-reads and controls stay in the ledger.
use super::super::{err, Result};
use crate::spin_evidence::dual::study::percentile;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
};

pub const COLUMNS: [&str; 17] = [
    "attempt",
    "split",
    "player",
    "venue",
    "environment",
    "ball",
    "outcome",
    "capture",
    "monitor",
    "mph",
    "elevation",
    "direction",
    "measured_rpm",
    "landing_yd",
    "matched_delivery",
    "surface",
    "roll_yd",
];
const LIMITS: [(&str, Option<f64>); 7] = [
    ("mph", Some(2.)),
    ("elevation", Some(1.)),
    ("direction", Some(1.)),
    ("optical_rpm", Some(300.)),
    ("regulation_carry_yd", Some(5.)),
    ("foam_transfer_yd", Some(10.)),
    ("roll_yd", None),
];

#[derive(Default)]
struct Group {
    strikes: usize,
    untriggered: usize,
    reads: usize,
    paired: usize,
    controls: usize,
    false_triggers: usize,
    false_launches: usize,
    errors: BTreeMap<&'static str, Vec<f64>>,
}
impl Group {
    fn summary(self) -> Result<Value> {
        let mut errors = json!({});
        for (key, limit) in LIMITS {
            errors[key] = Value::Null;
            let Some(delta) = self.errors.get(key) else {
                continue;
            };
            let n = delta.len();
            let bias = delta.iter().sum::<f64>() / n as f64;
            let abs = delta.iter().map(|d| d.abs()).collect::<Vec<_>>();
            let mean = abs.iter().sum::<f64>() / n as f64;
            let worst = abs.iter().copied().fold(0., f64::max);
            errors[key] = json!({"n":n,"bias":bias,"mae":mean,"p90":percentile(abs,0.9)?,"worst":worst,"target":limit,"within_mean_target":limit.map(|t|mean<=t)});
        }
        Ok(
            json!({"strikes":self.strikes,"untriggered":self.untriggered,"reads":self.reads,
            "no_reads":self.strikes-self.reads,"coverage":(self.strikes>0).then(||self.reads as f64/self.strikes as f64),
            "coverage_target":0.98,"paired":self.paired,"controls":self.controls,"false_triggers":self.false_triggers,
            "false_launches":self.false_launches,"errors":errors}),
        )
    }
}
fn present(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::String(s) => !s.is_empty(),
        Value::Object(m) => !m.is_empty(),
        Value::Array(x) => !x.is_empty(),
        Value::Number(n) => n.as_f64() != Some(0.),
    }
}
fn bounded(v: &Value, lo: f64, hi: f64) -> Result<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|x| (lo..=hi).contains(x))
        .ok_or_else(|| "invalid measurement".into())
}
fn one_of<'a>(v: &'a Value, allowed: &[&str]) -> Result<&'a str> {
    v.as_str()
        .filter(|s| allowed.contains(s))
        .ok_or_else(|| "invalid roster category".into())
}

pub fn report(roster: &[Value], records: &BTreeMap<String, Value>) -> Result<Value> {
    if roster.is_empty() {
        return Err("empty attempt log".into());
    }
    let mut seen = BTreeSet::new();
    let mut partitions = BTreeMap::new();
    let mut groups = BTreeMap::<String, Group>::new();
    for row in roster {
        if row.as_object().is_none_or(|m| m.len() != COLUMNS.len())
            || COLUMNS.iter().enumerate().any(|(i, k)| {
                row[*k]
                    .as_str()
                    .is_none_or(|s| s.trim() != s || i < 7 && s.is_empty())
            })
        {
            return Err("check attempt columns and required fields".into());
        }
        let field = |key: &str| row[key].as_str().unwrap();
        for key in ["attempt", "capture", "monitor", "matched_delivery"] {
            if !field(key).is_empty() && !seen.insert((key, field(key))) {
                return Err(format!("duplicate {key}"));
            }
        }
        let split = one_of(&row["split"], &["development", "holdout"])?;
        let env = one_of(&row["environment"], &["indoor", "outdoor"])?;
        let ball = one_of(&row["ball"], &["foam", "regulation"])?;
        let foam = ball == "foam";
        let strike = one_of(&row["outcome"], &["strike", "control"])? == "strike";
        for k in ["player", "venue"] {
            if partitions
                .insert((k, field(k)), split)
                .is_some_and(|prior| prior != split)
            {
                return Err("player or venue crosses development and holdout".into());
            }
        }
        if !strike && COLUMNS[8..].iter().any(|k| !field(k).is_empty()) {
            return Err("controls must have no reference strike".into());
        }
        let captured = !field("capture").is_empty();
        let saved = if captured {
            let s = records.get(field("capture")).ok_or("missing shot export")?;
            if s["capture"]["demo"] != false
                || s["game"].get("source").is_some_and(|g| g != "capture")
            {
                return Err("no replay or virtual shots".into());
            }
            if present(&s["calibration"]["foam"]) != foam {
                return Err("wrong ball profile".into());
            }
            let paired = &s["reference"]["monitorID"];
            if present(paired) && paired != field("monitor") {
                return Err("conflicting monitor reference".into());
            }
            s
        } else {
            &Value::Null
        };
        let analysis = &saved["analysis"];
        let hit = &analysis["launch"];
        let read = present(hit);
        let optional = |key: &str, low: f64, high: f64| {
            (!field(key).is_empty())
                .then(|| bounded(&row[key], low, high))
                .transpose()
        };
        let mut delta = Vec::new();
        let mut paired = true;
        for (k, lo, hi) in [
            ("mph", 0., 230.),
            ("elevation", -30., 90.),
            ("direction", -90., 90.),
            ("measured_rpm", 0., 20000.),
        ] {
            if let Some(reference) = optional(k, lo, hi)? {
                if field("monitor").is_empty() {
                    return Err("missing reference ID".into());
                }
                if read {
                    if k != "measured_rpm" {
                        delta.push((k, bounded(&hit[k], -360., 360.)? - reference));
                    } else if analysis["spin"]["source"] == "optical" {
                        delta.push((
                            "optical_rpm",
                            bounded(&analysis["spin"]["rpm"], 0., 20000.)? - reference,
                        ));
                    }
                }
            } else if k != "measured_rpm" {
                paired = false
            }
        }
        let landing = optional("landing_yd", 0., 600.)?;
        if field("matched_delivery").is_empty() == (foam && landing.is_some()) {
            return Err("foam transfer needs independently matched regulation delivery".into());
        }
        let (kind, flight) = if foam {
            ("foam_transfer_yd", &analysis["regulationProjection"])
        } else {
            ("regulation_carry_yd", &saved["rangeFlight"])
        };
        if let Some(y) = landing.filter(|_| read && present(flight)) {
            delta.push((kind, bounded(&flight["carryYards"], 0., 1000.)? - y));
        }
        let surface = one_of(
            &row["surface"],
            &["", "green", "fairway", "rough", "bunker", "tee"],
        )?;
        if let Some(y) = optional("roll_yd", -100., 200.)? {
            if surface.is_empty() || landing.is_none() || foam {
                return Err("roll requires regulation landing and matched surface".into());
            }
            let g = &saved["game"];
            if read && g["land"] == surface {
                let m = |k: &str| g[k].as_f64().ok_or("missing game distance");
                delta.push(("roll_yd", (m("total")? - m("carry")?) / 0.9144 - y));
            }
        }
        let mut names = vec![split.to_owned(), format!("{split}/{env}/{ball}")];
        if !surface.is_empty() {
            names.push(format!("{split}/surface/{surface}"))
        }
        for name in names {
            let g = groups.entry(name).or_default();
            if strike {
                g.strikes += 1;
                g.untriggered += usize::from(!captured);
                g.reads += usize::from(read);
                g.paired += usize::from(paired && captured);
                for &(k, x) in &delta {
                    g.errors.entry(k).or_default().push(x);
                }
            } else {
                g.controls += 1;
                g.false_triggers += usize::from(captured);
                g.false_launches += usize::from(read);
            }
        }
    }
    if records
        .keys()
        .any(|id| !seen.contains(&("capture", id.as_str())))
    {
        return Err("unmatched exports, include false triggers".into());
    }
    let mut result = json!({});
    for (key, group) in groups {
        result[key] = group.summary()?;
    }
    Ok(result)
}
fn collect(folder: &Path, records: &mut BTreeMap<String, Value>) -> Result<()> {
    for entry in fs::read_dir(folder).map_err(err)? {
        let entry = entry.map_err(err)?;
        let kind = entry.file_type().map_err(err)?;
        if kind.is_dir() {
            collect(&entry.path(), records)?
        } else if entry.file_name() == "shot.json" {
            if !kind.is_file() {
                return Err("expected regular shot export".into());
            }
            let s: Value =
                serde_json::from_slice(&fs::read(entry.path()).map_err(err)?).map_err(err)?;
            let id = s["id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .ok_or("missing shot ID")?
                .to_owned();
            if records.insert(id, s).is_some() {
                return Err("duplicate shot export".into());
            }
        }
    }
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let [roster, folder, output] = args else {
        return Err("field-benchmark ROSTER.csv FOLDER OUTPUT.json".into());
    };
    let mut csv = csv::Reader::from_path(roster).map_err(err)?;
    if csv.headers().map_err(err)?.len() != COLUMNS.len() {
        return Err("expected 17 columns".into());
    }
    let roster = csv
        .deserialize()
        .collect::<std::result::Result<Vec<BTreeMap<String, String>>, _>>()
        .map_err(err)?
        .into_iter()
        .map(|row| json!(row))
        .collect::<Vec<_>>();
    let mut records = BTreeMap::new();
    collect(Path::new(folder), &mut records)?;
    let result = report(&roster, &records)?;
    writeln!(fs::File::create_new(output).map_err(err)?, "{result:#}").map_err(err)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn row(changes: &[(&str, &str)]) -> Value {
        let mut v = json!({});
        for k in COLUMNS {
            v[k] = json!("");
        }
        for &(k, s) in [
            ("attempt", "1"),
            ("split", "holdout"),
            ("player", "p1"),
            ("venue", "v1"),
            ("environment", "indoor"),
            ("ball", "regulation"),
            ("outcome", "strike"),
            ("capture", "a"),
        ]
        .iter()
        .chain(changes)
        {
            v[k] = json!(s);
        }
        v
    }
    fn record() -> Value {
        json!({"id":"a","capture":{"demo":false},"calibration":{},"reference":{},
        "analysis":{"launch":{"mph":102,"elevation":11,"direction":-1},"spin":{"source":"estimated","rpm":7000}},
        "rangeFlight":{"carryYards":150}})
    }
    #[test]
    fn launch_errors_exclude_inferred_spin_and_keep_missing_strikes() -> Result<()> {
        let mut shot = record();
        shot["game"] =
            json!({"source":"capture","land":"fairway","carry":140.*0.9144,"total":145.*0.9144});
        let mut missed = record();
        missed["analysis"] = json!({});
        let rows = [
            row(&[
                ("monitor", "m"),
                ("mph", "99"),
                ("elevation", "10"),
                ("direction", "1"),
                ("measured_rpm", "3000"),
                ("landing_yd", "155"),
                ("roll_yd", "7"),
                ("surface", "fairway"),
            ]),
            row(&[("attempt", "2"), ("capture", "")]),
            row(&[("attempt", "3"), ("capture", "b")]),
            row(&[("attempt", "4"), ("outcome", "control"), ("capture", "c")]),
        ];
        let result = report(
            &rows,
            &BTreeMap::from([
                ("a".into(), shot),
                ("b".into(), missed),
                ("c".into(), record()),
            ]),
        )?;
        let g = &result["holdout"];
        let e = &g["errors"];
        assert_eq!(g["coverage"], 1. / 3.);
        assert_eq!(g["untriggered"], 1);
        assert_eq!(g["no_reads"], 2);
        assert_eq!(g["false_launches"], 1);
        assert_eq!(g["false_triggers"], 1);
        assert_eq!(e["mph"]["mae"], 3.);
        assert_eq!(e["direction"]["bias"], -2.);
        assert_eq!(e["regulation_carry_yd"]["mae"], 5.);
        assert!(
            (result["holdout/surface/fairway"]["errors"]["roll_yd"]["bias"]
                .as_f64()
                .unwrap()
                + 2.)
                .abs()
                < 1e-10
        );
        assert!(e["optical_rpm"].is_null());
        Ok(())
    }
    #[test]
    fn no_duplicate_unpaired_replay_or_cross_split_capture() {
        let records = BTreeMap::from([("a".into(), record())]);
        for rows in [
            vec![row(&[]), row(&[("attempt", "2")])],
            vec![
                row(&[]),
                row(&[
                    ("attempt", "2"),
                    ("capture", ""),
                    ("split", "development"),
                    ("venue", "v2"),
                ]),
            ],
            vec![
                row(&[]),
                row(&[
                    ("attempt", "2"),
                    ("capture", ""),
                    ("split", "development"),
                    ("player", "p2"),
                ]),
            ],
            vec![row(&[("mph", "nan"), ("monitor", "x")])],
            vec![row(&[("capture", "")])],
            vec![row(&[("mph", "90")])],
            vec![row(&[("outcome", "control"), ("monitor", "x")])],
        ] {
            assert!(report(&rows, &records).is_err(), "{rows:?}");
        }
        for (k, meta) in [
            ("capture", json!({"demo":true})),
            ("game", json!({"source":"virtual"})),
            ("reference", json!({"monitorID":"x"})),
        ] {
            let mut shot = record();
            shot[k] = meta;
            assert!(report(&[row(&[])], &BTreeMap::from([("a".into(), shot)])).is_err());
        }
    }
    #[test]
    fn foam_requires_independently_matched_delivery() -> Result<()> {
        let mut shot = record();
        shot["calibration"]["foam"] = json!({"grams":9});
        shot["analysis"]["regulationProjection"] = json!({"carryYards":100});
        let records = BTreeMap::from([("a".into(), shot)]);
        let mut rows = [row(&[("ball", "foam"), ("landing_yd", "112")])];
        assert!(report(&rows, &records).is_err());
        rows[0]["matched_delivery"] = json!("rig1");
        let errors = &report(&rows, &records)?["holdout"]["errors"];
        assert_eq!(errors["foam_transfer_yd"]["mae"], 12.);
        assert!(errors["regulation_carry_yd"].is_null());
        Ok(())
    }
    #[test]
    fn read_roster_bom_and_refuse_overwrite() -> Result<()> {
        let root = tempfile::tempdir().map_err(err)?;
        let root = root.path();
        let roster = root.join("log.csv");
        let result = root.join("report.json");
        let shot = root.join("attempt");
        fs::create_dir(&shot).map_err(err)?;
        fs::write(shot.join("shot.json"), record().to_string()).map_err(err)?;
        let v = row(&[]);
        let fields = COLUMNS.map(|k| v[k].as_str().unwrap());
        fs::write(
            &roster,
            format!("\u{feff}{}\r\n{}\r\n", COLUMNS.join(","), fields.join(",")),
        )
        .map_err(err)?;
        let args = [roster.as_path(), root, result.as_path()].map(|p| p.display().to_string());
        run(&args)?;
        let report: Value = serde_json::from_slice(&fs::read(result).map_err(err)?).map_err(err)?;
        assert_eq!(report["holdout"]["reads"], 1);
        assert!(run(&args).is_err());
        Ok(())
    }
}

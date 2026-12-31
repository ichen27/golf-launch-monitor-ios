//! Offline evaluation only. Never pass evaluation targets back into
//! inference. Reference-assisted calibration uses its own disjoint splits.
#[path = "score_main.rs"]
mod main_camera;
pub use main_camera::score_main;
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};

const CSV_SHA: &str = "5392599b155628a00640348b04b9b213d39a21752b476294048aafd9b8de0e64";
const LANES: [&str; 3] = ["auto", "native", "marked"];
const FIELDS: [&str; 5] = [
    "ball_speed_mph",
    "launch_deg",
    "direction_deg",
    "club_mph",
    "spin_rpm",
];
const LIMIT: [f64; 3] = [3., 1.5, 1.5];

type Measures = [Option<f64>; 5];

fn measures(launch: Option<[f64; 3]>, club: Option<f64>, spin: Option<f64>) -> Measures {
    [
        launch.map(|a| a[0]),
        launch.map(|a| a[1]),
        launch.map(|a| a[2]),
        club,
        spin,
    ]
}

fn named(values: Measures) -> Value {
    json!(FIELDS.into_iter().zip(values).collect::<BTreeMap<_, _>>())
}

fn errors(est: Measures, reference: Measures) -> Measures {
    std::array::from_fn(|i| Some(est[i]? - reference[i]?))
}

fn pass(error: Measures) -> bool {
    LIMIT
        .iter()
        .enumerate()
        .all(|(i, &tol)| error[i].is_some_and(|v| v.abs() <= tol))
}

fn detail(est: Measures, reference: Measures) -> Value {
    let signed = errors(est, reference);
    json!({"estimate":named(est),"error":named(signed),
           "pass":est[0].map(|_|pass(signed))})
}

#[derive(Deserialize)]
struct Prediction {
    launch: Option<[f64; 3]>,
    raw: Option<[f64; 3]>,
    club: Option<[Option<f64>; 7]>,
    spin: Option<[Option<f64>; 2]>,
    trigger_s: f64,
    impact_s: Option<f64>,
    trigger_confidence: Option<f64>,
}

struct Attempt {
    old: Measures,
    new: Measures,
    raw: Measures,
    old_event: bool,
    old_status: String,
    prediction: Option<Prediction>,
}

struct Shot {
    id: String,
    selected: String,
    activity: String,
    reference: Measures,
    departure_s: f64,
    attempts: BTreeMap<&'static str, Attempt>,
}

impl Shot {
    fn detail(&self) -> Value {
        let mut shot = json!({"club_selected":self.selected,"activity":self.activity,
            "reference":named(self.reference),"departure_s":self.departure_s});
        for (lane, a) in &self.attempts {
            let p = a.prediction.as_ref();
            shot[*lane] = json!({
                "old":detail(a.old,self.reference),"new":detail(a.new,self.reference),
                "raw":detail(a.raw,self.reference),"old_event":a.old_event,
                "old_status":a.old_status,"event":p.is_some(),
                "club":p.and_then(|v|v.club),"spin":p.and_then(|v|v.spin),
                "trigger_confidence":p.and_then(|v|v.trigger_confidence),
                "trigger_s":p.map(|v|v.trigger_s),"impact_s":p.and_then(|v|v.impact_s),
                "trigger_minus_departure_ms":p.map(|v|(v.trigger_s-self.departure_s)*1000.),
                "impact_minus_departure_ms":p.and_then(|v|v.impact_s).map(|v|(v-self.departure_s)*1000.)
            });
        }
        shot
    }
}

// The digest-pinned archive is a rectangular, unquoted ASCII/UTF-8 table.
// Refuse other dialects instead of silently shifting measurements.
struct Record<'a>(BTreeMap<&'a str, &'a str>);

impl Record<'_> {
    fn field(&self, k: &str) -> Result<&str, String> {
        self.0
            .get(k)
            .copied()
            .ok_or_else(|| format!("missing column {k}"))
    }
    fn optional(&self, k: &str) -> Result<Option<f64>, String> {
        let s = self.field(k)?;
        if s.is_empty() {
            return Ok(None);
        }
        s.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
            .map(Some)
            .ok_or_else(|| format!("invalid number in {k}"))
    }
    fn required(&self, k: &str) -> Result<f64, String> {
        self.optional(k)?.ok_or_else(|| format!("missing {k}"))
    }
    fn baseline(&self, mode: &str) -> Result<Measures, String> {
        let accepted = match self.field(&format!("{mode}_accepted"))? {
            "True" => true,
            "False" => false,
            _ => return Err("invalid acceptance flag".into()),
        };
        let mut values = [None; 5];
        for i in 0..3 {
            values[i] = self.optional(&format!("{mode}_accepted_{}", FIELDS[i]))?;
            if values[i].is_some() != accepted {
                return Err(format!("inconsistent {mode} baseline"));
            }
        }
        // Historical club speed is an independent research estimate even
        // when no ball fit was accepted. There was no spin estimate.
        values[3] = self.optional(&format!("{mode}_club_mph"))?;
        Ok(values)
    }
    fn shot(&self, pred: &Value) -> Result<Shot, String> {
        let id = self.field("shot")?;
        let lanes = pred
            .get(id)
            .and_then(Value::as_object)
            .ok_or_else(|| format!("missing prediction record {id}"))?;
        let reference = measures(
            Some([
                self.required("tm_ball_speed_mph")?,
                self.required("tm_launch_deg")?,
                self.required("tm_direction_deg")?,
            ]),
            self.optional("tm_club_mph")?,
            self.optional("tm_spin_rpm")?,
        );
        let mut attempts = BTreeMap::new();
        for lane in LANES {
            let mode = baseline_name(lane);
            let prediction: Option<Prediction> =
                serde_json::from_value(lanes.get(lane).cloned().unwrap_or(Value::Null))
                    .map_err(|e| format!("{id} {lane}: {e}"))?;
            let p = prediction.as_ref();
            let new = measures(
                p.and_then(|v| v.launch),
                p.and_then(|v| v.club?[0]),
                p.and_then(|v| v.spin?[0]),
            );
            let raw = measures(p.and_then(|v| v.raw), None, None);
            attempts.insert(
                lane,
                Attempt {
                    old: self.baseline(mode)?,
                    new,
                    raw,
                    prediction,
                    old_event: lane == "marked" || self.field("trigger_count")? == "1",
                    old_status: self.field(&format!("{mode}_status"))?.to_owned(),
                },
            );
        }
        Ok(Shot {
            id: id.to_owned(),
            selected: self.field("club_selected")?.to_owned(),
            activity: self.field("activity")?.to_owned(),
            reference,
            departure_s: self.required("movie_seconds")?,
            attempts,
        })
    }
}

fn baseline_name(lane: &str) -> &'static str {
    if lane == "marked" {
        "marked"
    } else {
        "triggered"
    }
}

fn parse(text: &str, predictions: &Value, n: usize) -> Result<Vec<Shot>, String> {
    if text.contains('"') {
        return Err("unexpected quoted CSV field".into());
    }
    let mut lines = text.lines();
    let keys = lines
        .next()
        .ok_or("missing CSV header")?
        .split(',')
        .collect::<Vec<_>>();
    let pred = predictions
        .get("shots")
        .filter(|v| v.is_object())
        .ok_or("missing shot predictions")?;
    let mut ids = BTreeSet::new();
    let mut measurements = BTreeSet::new();
    let mut shots = Vec::new();
    for line in lines {
        let fields = line.split(',').collect::<Vec<_>>();
        if fields.len() != keys.len() {
            return Err("ragged CSV".into());
        }
        let r = Record(keys.iter().copied().zip(fields).collect());
        let measurement = r.field("measurement_id")?;
        let shot_id = r.field("shot")?;
        if r.0.len() != keys.len()
            || measurement.is_empty()
            || shot_id.is_empty()
            || !measurements.insert(measurement.to_owned())
            || !ids.insert(shot_id.to_owned())
        {
            return Err("invalid or duplicate shot, measurement or column".into());
        }
        shots.push(r.shot(pred)?);
    }
    if shots.len() != n || pred.as_object().map(|p| p.len()) != Some(n) {
        return Err(format!("expected exactly {n} matched shot IDs"));
    }
    Ok(shots)
}

#[derive(Default)]
pub struct Metric {
    labels: usize,
    estimates: usize,
    signed: Vec<f64>,
}

impl Metric {
    pub fn add(&mut self, est: Option<f64>, label: Option<f64>) {
        self.labels += usize::from(label.is_some());
        self.estimates += usize::from(est.is_some());
        if let (Some(v), Some(y)) = (est, label) {
            self.signed.push(v - y);
        }
    }
    pub fn report(&self, tolerance: Option<f64>) -> Value {
        let n = self.signed.len();
        let mut abs: Vec<f64> = self.signed.iter().map(|x| x.abs()).collect();
        abs.sort_by(f64::total_cmp);
        let percentile = |q: f64| {
            (n > 0).then(|| {
                let u = (n - 1) as f64 * q;
                let lo = u.floor() as usize;
                abs[lo] + u.fract() * (abs[u.ceil() as usize] - abs[lo])
            })
        };
        let mut result = json!({
            "n":n,"labels":self.labels,"estimates":self.estimates,
            "mae":(n>0).then(||abs.iter().sum::<f64>()/n as f64),
            "bias":(n>0).then(||self.signed.iter().sum::<f64>()/n as f64),
            "median":percentile(0.5),"p90":percentile(0.9)
        });
        if let Some(t) = tolerance {
            result["within"] = json!(abs.iter().filter(|&&v| v <= t).count());
        }
        result
    }
}

#[derive(Default)]
struct Stats {
    reads: usize,
    passes: usize,
    metrics: [Metric; 5],
}

impl Stats {
    fn add(&mut self, est: Measures, reference: Measures) {
        self.reads += usize::from(est[0].is_some());
        self.passes += usize::from(pass(errors(est, reference)));
        for i in 0..5 {
            self.metrics[i].add(est[i], reference[i]);
        }
    }
    fn report(&self) -> Value {
        let mut result = json!({"reads":self.reads,"pass":self.passes});
        for (i, k) in FIELDS.iter().enumerate() {
            result[*k] = self.metrics[i].report(LIMIT.get(i).copied());
        }
        result
    }
}

fn summary(shots: &[&Shot]) -> Value {
    let mut result = json!({});
    for lane in LANES {
        let mut old = Stats::default();
        let mut new = Stats::default();
        let mut raw = Stats::default();
        let mut paired_old = Stats::default();
        let mut paired_new = Stats::default();
        let mut trigger = Metric::default();
        let mut impact = Metric::default();
        let mut old_events = 0;
        for shot in shots {
            let a = &shot.attempts[lane];
            old_events += usize::from(a.old_event);
            let p = a.prediction.as_ref();
            let marker_ms = Some(shot.departure_s * 1000.);
            trigger.add(p.map(|v| v.trigger_s * 1000.), marker_ms);
            impact.add(p.and_then(|v| v.impact_s).map(|v| v * 1000.), marker_ms);
            old.add(a.old, shot.reference);
            new.add(a.new, shot.reference);
            raw.add(a.raw, shot.reference);
            // Pair each metric only where both methods estimated it. Club
            // speed has its own overlap, independent of ball fit coverage.
            let common: Measures =
                std::array::from_fn(|i| a.old[i].and(a.new[i]).and(shot.reference[i]));
            let restrict = |v: Measures| std::array::from_fn(|i| common[i].and(v[i]));
            paired_old.add(restrict(a.old), common);
            paired_new.add(restrict(a.new), common);
        }
        let before = paired_old.report();
        let after = paired_new.report();
        let mut reductions = json!({});
        for k in FIELDS {
            if let (Some(x), Some(y)) = (before[k]["mae"].as_f64(), after[k]["mae"].as_f64()) {
                reductions[k] = json!(x - y);
            } else {
                reductions[k] = Value::Null;
            }
        }
        result[lane] = json!({
            "baseline":format!("{}_accepted",baseline_name(lane)),
            "attempts":shots.len(),"old_events":old_events,"events":trigger.estimates,
            "old":old.report(),"new":new.report(),"raw":raw.report(),
            "paired":{"old":before,"new":after,"mae_reduction":reductions,
                      "gained":new.reads-paired_new.reads,"lost":old.reads-paired_old.reads,
                      "neither":shots.len()-old.reads-(new.reads-paired_new.reads)},
            "timing":{"trigger_minus_departure_ms":trigger.report(None),"impact_minus_departure_ms":impact.report(None)}
        });
    }
    result
}

fn report(shots: &[Shot]) -> Value {
    let mut groups = BTreeMap::<&str, Vec<&Shot>>::new();
    for shot in shots {
        groups.entry(&shot.selected).or_default().push(shot);
    }
    let mut by_club = json!({});
    for (club, group) in groups {
        by_club[club] = summary(&group);
    }
    let all: Vec<_> = shots.iter().collect();
    let mut details = json!({});
    for s in shots {
        details[&s.id] = s.detail();
    }
    json!({
        "csv_sha256":CSV_SHA,"thresholds":{"ball_speed_mph":LIMIT[0],"launch_deg":LIMIT[1],"direction_deg":LIMIT[2]},
        "units":{"club":["mph","attack_deg","path_deg","face_deg","loft_deg","toe_mm","high_mm"],
                 "spin":["rpm","axis_deg"],"time":"seconds in source take","timing":"ms relative to filmed departure"},
        "definitions":{"error":"estimate minus TrackMan","pass":"accepted launch within all three inclusive limits",
            "paired":"common reads with reference for each metric. MAE reduction is old minus new.",
            "median_p90":"absolute errors with linear interpolation",
            "timing":"The filmed departure is a visual marker. It does not measure physical contact time.",
            "raw":"uncorrected launch only","missing":"null means unavailable"},
        "summary":summary(&all),"by_club":by_club,"shots":details
    })
}

/// Run after writing the frozen predictions. Output includes private per-shot
/// measurements and must remain separate from distributable aggregate results.
pub fn score(csv: &Path, predictions: &Value) -> Result<Value, String> {
    let bytes = fs::read(csv).map_err(|e| e.to_string())?;
    if format!("{:x}", Sha256::digest(&bytes)) != CSV_SHA {
        return Err("expected pinned Lead-05-recorded.csv".into());
    }
    let text = std::str::from_utf8(&bytes).map_err(|e| e.to_string())?;
    Ok(report(&parse(text, predictions, 80)?))
}

const EXTRAS: [&str; 11] = [
    "attack_deg",
    "path_deg",
    "face_deg",
    "loft_deg",
    "toe_mm",
    "high_mm",
    "axis_deg",
    "carry_yd",
    "ball_speed_mph",
    "launch_deg",
    "direction_deg",
];
pub fn extra(p: &Value, reference: &Value, carry: Option<f64>, clean: bool) -> Value {
    let mut out = json!({"unflagged":clean});
    for (i, k) in EXTRAS.iter().enumerate() {
        let v = match i {
            0..6 => p["club"][i + 1].as_f64(),
            6 => p["spin"][1].as_f64(),
            7 => carry,
            _ => p["launch"][i - 8].as_f64(),
        };
        let y = reference[*k].as_f64();
        out[*k] = json!({"estimate":v,"reference":y});
    }
    out
}
pub fn extra_summary(pairs: &BTreeMap<String, Value>) -> Value {
    let mut out = json!({});
    for (i, k) in EXTRAS.iter().enumerate() {
        let mut m = Metric::default();
        for p in pairs.values() {
            if i >= 8 && p["unflagged"] != true {
                continue;
            }
            let v = p[*k]["estimate"].as_f64();
            let y = p[*k]["reference"].as_f64();
            m.add(
                if i == 6 {
                    v.map(|a| {
                        let b = y.unwrap_or(a);
                        b + (a - b + 180.).rem_euclid(360.) - 180.
                    })
                } else {
                    v
                },
                y,
            );
        }
        let name = if i >= 8 {
            format!("unflagged_{k}")
        } else {
            k.to_string()
        };
        out[name] = m.report(None);
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;

    // Deliberately incorrect precomputed errors. Only estimates and labels
    // should influence the new report.
    const FIXTURE: &str = concat!(
        "shot,measurement_id,activity,club_selected,movie_seconds,tm_club_mph,tm_spin_rpm,tm_ball_speed_mph,tm_launch_deg,tm_direction_deg,trigger_count,",
        "triggered_status,triggered_accepted,triggered_accepted_ball_speed_mph,triggered_accepted_launch_deg,triggered_accepted_direction_deg,triggered_club_mph,triggered_accepted_error_ball_speed_mph,",
        "marked_status,marked_accepted,marked_accepted_ball_speed_mph,marked_accepted_launch_deg,marked_accepted_direction_deg,marked_club_mph\r\n",
        "F1,id1,Range,7i,5,80,5000,100,20,1,1,resolved,True,110,21,1,95,900,resolved,True,99,21,2,90\r\n",
        "F2,id2,Range,7i,7,,,100,20,1,0,noTrigger,False,,,,,,noFit,False,,,,\r\n",
        "F3,id3,Course,3w,12,75,4000,100,20,1,1,resolved,True,99,20,1,,900,noFit,False,,,,\r\n",
        "F4,id4,Course,3w,13,,,100,20,1,0,noTrigger,False,,,,,,noFit,False,,,,\r\n",
    );

    fn fake() -> Value {
        json!({"shots":{
            "F1":{
                "auto":{"trigger_s":5.001,"impact_s":4.999,"launch":[103,21.5,-0.5],"raw":[125,22,-1],
                        "club":[82,0,0,0,0,null,null],"spin":[5400,5]},
                "marked":{"trigger_s":5.0,"launch":[100,20,1]}
            },
            "F2":{"auto":{"trigger_s":7.003,"launch":[115,24,0],"club":[130,0,0,0,0,0,0],"spin":[9000,null]}},
            "F3":{},"F4":{}
        }})
    }

    #[test]
    fn compares_matching_reads_and_preserves_misses() {
        let private = report(&parse(FIXTURE, &fake(), 4).unwrap());
        let auto = &private["summary"]["auto"];
        assert_eq!(auto["attempts"], 4);
        assert_eq!(auto["events"], 2);
        assert_eq!(auto["new"]["reads"], 2);
        assert_eq!(auto["new"]["pass"], 1);
        assert_eq!(auto["old"]["ball_speed_mph"]["mae"], 5.5);
        assert_eq!(auto["new"]["ball_speed_mph"]["mae"], 9.);
        assert_eq!(auto["new"]["ball_speed_mph"]["median"], 9.);
        assert!((auto["new"]["ball_speed_mph"]["p90"].as_f64().unwrap() - 13.8).abs() < 1e-9);
        assert_eq!(auto["new"]["ball_speed_mph"]["within"], 1);
        assert_eq!(auto["paired"]["gained"], 1);
        assert_eq!(auto["paired"]["lost"], 1);
        assert_eq!(auto["paired"]["neither"], 1);
        assert_eq!(auto["paired"]["new"]["reads"], 1);
        assert_eq!(auto["paired"]["mae_reduction"]["ball_speed_mph"], 7.);
        assert_eq!(auto["new"]["club_mph"]["n"], 1);
        assert_eq!(auto["new"]["club_mph"]["labels"], 2);
        assert_eq!(auto["new"]["club_mph"]["estimates"], 2);
        assert_eq!(auto["paired"]["mae_reduction"]["club_mph"], 13.);
        assert_eq!(auto["new"]["spin_rpm"]["mae"], 400.);
        assert!(auto["paired"]["old"]["spin_rpm"]["mae"].is_null());
        assert_eq!(auto["raw"]["ball_speed_mph"]["mae"], 25.);
        assert!(
            (auto["timing"]["impact_minus_departure_ms"]["bias"]
                .as_f64()
                .unwrap()
                + 1.)
                .abs()
                < 1e-9
        );
        assert_eq!(private["summary"]["native"]["new"]["reads"], 0);
        assert_eq!(
            private["summary"]["marked"]["old"]["ball_speed_mph"]["bias"],
            -1.
        );
        assert_eq!(
            private["shots"]["F1"]["auto"]["new"]["error"]["direction_deg"],
            -1.5
        );
        assert!(private["shots"]["F2"]["auto"]["new"]["error"]["spin_rpm"].is_null());
        assert_eq!(private["by_club"]["3w"]["auto"]["attempts"], 2);
    }

    #[test]
    fn rejects_misaligned_data() {
        let mut bad = fake();
        bad["shots"]["F2"]["auto"]["launch"] = json!([99, 1]);
        assert!(parse(FIXTURE, &bad, 4).is_err());
        assert!(parse(&FIXTURE.replace("id3", "id1"), &fake(), 4).is_err());
        assert!(parse(&FIXTURE.replace("F2", "F5"), &fake(), 4).is_err());
        assert!(parse(FIXTURE, &fake(), 5).is_err());
        assert!(parse(&FIXTURE.replace("True,110", "False,110"), &fake(), 4).is_err());
        assert!(parse(&FIXTURE.replace("True,110", "True,NaN"), &fake(), 4).is_err());
    }
}

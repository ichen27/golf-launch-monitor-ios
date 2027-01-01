//! Post-prediction only. A missing estimate or reference is never a center hit.
use super::super::{checked, fs, json, save, sha, Path, Result, Value};
use lead::{camera_main::PROFILE, score::Metric};

// These two immutable inputs cover the same reviewed Main windows. The
// earlier Main scorer already checked the two original TrackMan archives.
const TRACKS: &str = "6f4c0c17a0f22480e31a213e46457ec44fc2a4e21b74031252207aa431b0a91a";
const REPORT: &str = "c696c70e23289e3addc3994c659b7b9facc531215092c57b7c1792db51d5e1b5";
type Point = [f64; 2];

fn point(row: &Value, key: &str) -> Result<Option<Point>> {
    // Distinguish an explicit no-read from an incompatible file format.
    let field = row.get(key).ok_or_else(|| format!("missing {key}"))?;
    Ok(serde_json::from_value(field.clone())?)
}

fn error(estimate: Option<Point>, reference: Option<Point>) -> Option<Point> {
    let ([x, y], [a, b]) = (estimate?, reference?);
    Some([x - a, y - b])
}

fn distance([x, y]: Point) -> f64 {
    x.hypot(y)
}

#[derive(Default)]
struct Summary {
    toe: Metric,
    high: Metric,
    radial: Metric,
    within_10: usize,
}

impl Summary {
    fn add(&mut self, delta: Point) {
        self.toe.add(Some(delta[0]), Some(0.));
        self.high.add(Some(delta[1]), Some(0.));
        let radius = distance(delta);
        self.radial.add(Some(radius), Some(0.));
        self.within_10 += usize::from(radius <= 10.);
    }

    fn report(&self) -> Value {
        // Each metric sees only the complete points in this comparison.
        // Report the complete panel's read counts separately under coverage.
        let radial = self.radial.report(Some(5.));
        let axis = |metric: &Metric| {
            let values = metric.report(None);
            json!({"mae":values["mae"], "bias":values["bias"]})
        };
        json!({
            "n":radial["n"], "mean_mm":radial["mae"], "median_mm":radial["median"],
            "p90_mm":radial["p90"], "within_5_mm":radial["within"], "within_10_mm":self.within_10,
            "toe_mm":axis(&self.toe), "high_mm":axis(&self.high)
        })
    }
}

#[derive(Default)]
struct Comparison {
    ids: Vec<String>,
    estimate: Summary,
    baseline: Summary,
    center: Summary,
    better: usize,
    worse: usize,
}

impl Comparison {
    fn add(
        &mut self,
        id: &str,
        estimate: Option<Point>,
        baseline: Option<Point>,
        center: Option<Point>,
    ) {
        // Require both predictions and the same reference before accumulating
        // either method. Include the center on this exact intersection too.
        if let (Some(a), Some(b), Some(c)) = (estimate, baseline, center) {
            self.ids.push(id.to_owned());
            self.estimate.add(a);
            self.baseline.add(b);
            self.center.add(c);
            self.better += usize::from(distance(a) < distance(b));
            self.worse += usize::from(distance(a) > distance(b));
        }
    }

    fn report(&self) -> Value {
        json!({
            "ids":self.ids, "estimate":self.estimate.report(), "baseline":self.baseline.report(),
            "center":self.center.report(), "better":self.better, "worse":self.worse,
            "tied":self.ids.len()-self.better-self.worse
        })
    }
}

fn compare(predictions: &Value, report: &Value) -> Result<Value> {
    let strike = &report["flight_features"]["strike"];
    let axes = json!(["toe", "high"]);
    if predictions["schema"] != "lead-contact-v1"
        || predictions["camera_profile"] != PROFILE
        || predictions["tracks_sha256"] != TRACKS
        || predictions["axes"] != axes
        || report["camera_profile"] != PROFILE
        || strike["schema"] != "lead-strike-comparison-v1"
        || strike["axes"] != axes
    {
        return Err("wrong Main replay, comparison archive or strike axes".into());
    }
    let forecasts = predictions["shots"]
        .as_object()
        .ok_or("missing prediction rows")?;
    let labels = strike["shots"]
        .as_object()
        .ok_or("missing reference rows")?;
    if labels.is_empty()
        || report["attempts"].as_u64() != Some(labels.len() as u64)
        || labels.len() != forecasts.len()
        || !labels.keys().all(|id| forecasts.contains_key(id))
    {
        return Err("expected exactly the same Main shot IDs".into());
    }

    let mut shots = json!({});
    let mut estimates = 0;
    let mut previous_reads = 0;
    let mut prior_reads = 0;
    let mut references = 0;
    let mut center_all = Summary::default();
    let mut vs_previous = Comparison::default();
    let mut vs_prior_track = Comparison::default();
    let mut vs_center = Comparison::default();
    for (id, row) in labels {
        let prediction = &forecasts[id];
        let estimate = point(prediction, "estimate_mm")?;
        let prior = point(prediction, "prior_track_mm")?;
        let previous = point(row, "estimated_mm")?;
        let reference = point(row, "reference_mm")?;
        estimates += usize::from(estimate.is_some());
        previous_reads += usize::from(previous.is_some());
        prior_reads += usize::from(prior.is_some());
        references += usize::from(reference.is_some());

        let delta = error(estimate, reference);
        let old = error(previous, reference);
        let prior_delta = error(prior, reference);
        let center = error(Some([0., 0.]), reference);
        if let Some(c) = center {
            center_all.add(c);
        }
        vs_previous.add(id, delta, old, center);
        vs_prior_track.add(id, delta, prior_delta, center);
        vs_center.add(id, delta, center, center);
        shots[id] = json!({
            "estimate_mm":estimate, "prior_track_mm":prior, "previous_mm":previous,
            "reference_mm":reference, "error_mm":delta, "distance_mm":delta.map(distance),
            "prior_track_distance_mm":prior_delta.map(distance),
            "previous_distance_mm":old.map(distance), "center_distance_mm":center.map(distance)
        });
    }
    Ok(json!({
        "schema":"lead-contact-score-v1", "camera_profile":PROFILE, "axes":axes,
        "coverage":{"attempts":labels.len(),"references":references,"estimates":estimates,
            "prior_track":prior_reads,"previous":previous_reads,"paired":vs_center.ids.len()},
        "overall":vs_center.estimate.report(), "center_all":center_all.report(),
        "vs_previous":vs_previous.report(), "vs_prior_track":vs_prior_track.report(),
        "vs_center":vs_center.report(), "shots":shots
    }))
}

pub fn run(predictions: &Path, report: &Path, out: &Path) -> Result<()> {
    let bytes = fs::read(predictions)?;
    let archive = checked(report, &json!(REPORT))?;
    let mut score = compare(
        &serde_json::from_slice(&bytes)?,
        &serde_json::from_slice(&archive)?,
    )?;
    score["predictions_sha256"] = json!(sha(&bytes));
    score["report_sha256"] = json!(REPORT);
    save(out, &score)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> (Value, Value) {
        let predictions = json!({
            "schema":"lead-contact-v1", "camera_profile":PROFILE, "tracks_sha256":TRACKS,
            "axes":["toe","high"],"shots":{
                "a":{"estimate_mm":[5.,-6.],"prior_track_mm":null},
                "b":{"estimate_mm":[-80.,3.],"prior_track_mm":[-80.,3.]},
                "c":{"estimate_mm":null,"prior_track_mm":[0.,0.]},
                "d":{"estimate_mm":[10.,0.],"prior_track_mm":null}
            }
        });
        let report = json!({"camera_profile":PROFILE,"attempts":4,"flight_features":{"strike":{
            "schema":"lead-strike-comparison-v1", "axes":["toe","high"], "shots":{
                "b":{"reference_mm":[-80.,3.],"estimated_mm":null},
                "a":{"reference_mm":[2.,-2.],"estimated_mm":[2.,-2.]},
                "d":{"reference_mm":null,"estimated_mm":[50.,0.]},
                "c":{"reference_mm":[30.,40.],"estimated_mm":[30.,40.]}
            }
        }}});
        (predictions, report)
    }

    #[test]
    fn compares_only_shared_reads_and_keeps_the_entire_panel() {
        let (p, r) = panel();
        let v = compare(&p, &r).unwrap();
        assert_eq!(
            v["coverage"],
            json!({"attempts":4,"estimates":3,"previous":3,
            "prior_track":2,"references":3,"paired":2})
        );
        assert_eq!(v["shots"]["a"]["error_mm"], json!([3., -4.]));
        assert_eq!(v["shots"]["b"]["distance_mm"], 0.);
        assert_eq!(v["shots"]["c"]["distance_mm"], Value::Null);
        assert_eq!(v["shots"]["d"]["distance_mm"], Value::Null);
        assert_eq!(v["overall"]["median_mm"], 2.5);
        assert_eq!(v["overall"]["within_5_mm"], 2);
        assert_eq!(v["overall"]["high_mm"], json!({"bias":-2.,"mae":2.}));
        assert_eq!(v["center_all"]["n"], 3);
        assert_eq!(v["vs_previous"]["ids"], json!(["a"]));
        assert_eq!(v["vs_previous"]["estimate"]["mean_mm"], 5.);
        assert_eq!(v["vs_previous"]["worse"], 1);
        assert_eq!(v["vs_prior_track"]["ids"], json!(["b"]));
        assert_eq!(v["vs_prior_track"]["tied"], 1);
        assert_eq!(v["vs_center"]["better"], 1);
    }

    #[test]
    fn rejects_mixed_panels_missing_fields_and_partial_points() {
        let (p, r) = panel();
        for (key, bad) in [
            ("axes", json!(["high", "toe"])),
            ("camera_profile", json!("wrong")),
            ("tracks_sha256", json!("other take")),
        ] {
            let mut changed = p.clone();
            changed[key] = bad;
            assert!(compare(&changed, &r).is_err());
        }
        let mut changed = p.clone();
        changed["shots"]["c"]["estimate_mm"] = json!([null, 5.]);
        assert!(compare(&changed, &r).is_err());
        let mut changed = p.clone();
        changed["shots"]["a"]
            .as_object_mut()
            .unwrap()
            .remove("prior_track_mm");
        assert!(compare(&changed, &r).is_err());
        let mut changed = p;
        let row = changed["shots"]
            .as_object_mut()
            .unwrap()
            .remove("a")
            .unwrap();
        assert!(compare(&changed, &r).is_err());
        changed["shots"]["unknown"] = row;
        assert!(compare(&changed, &r).is_err());
    }
}

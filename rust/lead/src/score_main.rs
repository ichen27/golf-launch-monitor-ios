//! Target access is confined to scoring after the Main predictions are saved.
use super::*;
use crate::camera_main::PROFILE;

const MATCHES: &str = "416b00044cfa9aa6a52fc052aa8f6aba1d7014c85f8dab3d436ac4e7df62464c";
const BASELINE: &str = "120be8536490ae4f8434134e32e6269850fd4d9d477d088748fb9a2c1fb0f42f";

#[derive(Deserialize)]
struct Label {
    stroke: usize,
    camera: String,
    reduced_accuracy: String,
    tm_club_mph: Option<f64>,
    tm_spin_rpm: Option<f64>,
    tm_ball_mph: Option<f64>,
    tm_launch_deg: Option<f64>,
    tm_direction_deg: Option<f64>,
    tm_path_deg: Option<f64>,
    tm_attack_deg: Option<f64>,
    tm_face_deg: Option<f64>,
    tm_face_to_path_deg: Option<f64>,
    tm_dynamic_loft_deg: Option<f64>,
    tm_impact_height_mm: Option<f64>,
    tm_impact_offset_mm: Option<f64>,
    tm_spin_axis_deg: Option<f64>,
    tm_smash: Option<f64>,
}
impl Label {
    fn targets(&self) -> [(&'static str, Option<f64>); 14] {
        [
            ("ball_mph", self.tm_ball_mph),
            ("launch_deg", self.tm_launch_deg),
            ("direction_deg", self.tm_direction_deg),
            ("club_mph", self.tm_club_mph),
            ("attack_deg", self.tm_attack_deg),
            ("path_deg", self.tm_path_deg),
            ("face_deg", self.tm_face_deg),
            ("dynamic_loft_deg", self.tm_dynamic_loft_deg),
            ("toe_mm", self.tm_impact_offset_mm),
            ("high_mm", self.tm_impact_height_mm),
            ("spin_rpm", self.tm_spin_rpm),
            ("spin_axis_deg", self.tm_spin_axis_deg),
            ("face_to_path_deg", self.tm_face_to_path_deg),
            ("smash_factor", self.tm_smash),
        ]
    }
}
/// Score the saved predictor arrays. Diagnostic outputs and synthetic pose
/// labels are deliberately ignored here.
fn flight_features(labels: &[Label], predictions: &Value) -> Result<Value, String> {
    let mut location = Metric::default();
    let mut shots = BTreeMap::new();
    let mut xy_counts = [0usize; 2];
    let mut final_stats = BTreeMap::<&str, Metric>::new();
    let mut raw = BTreeMap::<&str, Metric>::new();
    let mut paired_raw = BTreeMap::<&str, Metric>::new();
    let mut paired_final = BTreeMap::<&str, Metric>::new();
    let mut unflagged_spin = BTreeMap::<&str, Metric>::new();
    for v in labels {
        let p = &predictions["shots"][v.stroke.to_string()]["marked"];
        let final_pred: crate::fusion::Prediction =
            serde_json::from_value(p.clone()).map_err(|e| e.to_string())?;
        let named = crate::observations::outputs(&final_pred);
        let reference = v
            .tm_impact_offset_mm
            .zip(v.tm_impact_height_mm)
            .map(|(x, y)| [x, y]);
        let estimated = final_pred.club.map(|c| [c[5], c[6]]);
        let error = reference
            .zip(estimated)
            .map(|([x, y], [u, z])| (x - u).hypot(y - z));
        // The label and estimate counters refer to complete 2D points.
        // Their intersection contributes unsigned distances only.
        xy_counts[0] += usize::from(estimated.is_some());
        xy_counts[1] += usize::from(reference.is_some());
        if let Some(e) = error {
            location.add(Some(e), Some(0.));
        }
        shots.insert(
            v.stroke,
            json!({"reference_mm":reference,"estimated_mm":estimated,
            "distance_mm":error,"surface_reference":null}),
        );
        let g = &p["solve"];
        let motion = [
            &g["launch"][0],
            &g["launch"][1],
            &g["launch"][2],
            &g["delivery"][0],
            &g["delivery"][1],
            &g["delivery"][2],
        ];
        for (i, (key, target)) in v.targets().into_iter().enumerate() {
            let estimate = named[key].as_f64();
            final_stats.entry(key).or_default().add(estimate, target);
            if let Some(z) = motion.get(i) {
                let fitted = z.as_f64();
                raw.entry(key).or_default().add(fitted, target);
                if estimate.is_some() && fitted.is_some() && target.is_some() {
                    paired_raw.entry(key).or_default().add(fitted, target);
                    paired_final.entry(key).or_default().add(estimate, target);
                }
            }
            // Retain all comparisons above. Give the same metric separately
            // without the monitor's property-specific quality warning.
            let flag = match key {
                "spin_rpm" => "SpinRate",
                "spin_axis_deg" => "SpinAxis",
                _ => continue,
            };
            if !v.reduced_accuracy.contains(flag) {
                unflagged_spin.entry(key).or_default().add(estimate, target);
            }
        }
    }
    let mut distance = location.report(Some(5.));
    // Component bias has a sign. A Euclidean distance does not.
    distance["estimates"] = json!(xy_counts[0]);
    distance["labels"] = json!(xy_counts[1]);
    distance.as_object_mut().unwrap().remove("bias");
    let report = |stats: BTreeMap<&str, Metric>| {
        json!(stats
            .into_iter()
            .map(|(k, m)| (k, m.report(None)))
            .collect::<BTreeMap<_, _>>())
    };
    Ok(
        json!({"schema":"lead-main-features-v1","prediction":report(final_stats),"geometry":report(raw),
        "paired_prediction":report(paired_final),"paired_geometry":report(paired_raw),
        "spin_without_flag":report(unflagged_spin),
        "strike":{"schema":"lead-strike-comparison-v1","axes":["toe","high"],"within_radius_mm":5.,
             "distance_mm":distance,"shots":shots}}),
    )
}

#[derive(Deserialize)]
struct Baseline {
    shot_number: usize,
    position: String,
    fps: u32,
    offset: u32,
    dimple_mph: Option<f64>,
    dimple_elevation_deg: Option<f64>,
    dimple_direction_deg: Option<f64>,
}

fn csv_input(path: &Path, expected: &str) -> Result<csv::Reader<std::io::Cursor<Vec<u8>>>, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    if format!("{:x}", Sha256::digest(&bytes)) != expected {
        return Err("unexpected Main scoring archive".into());
    }
    Ok(csv::Reader::from_reader(std::io::Cursor::new(bytes)))
}

pub fn score_main(matches: &Path, baseline: &Path, predictions: &Value) -> Result<Value, String> {
    let mut labels = BTreeMap::new();
    let mut lead = vec![];
    for row in csv_input(matches, MATCHES)?.deserialize::<Label>() {
        let v = row.map_err(|e| e.to_string())?;
        if v.camera == "Lead"
            && labels
                .insert(
                    v.stroke,
                    [
                        v.tm_ball_mph,
                        v.tm_launch_deg,
                        v.tm_direction_deg,
                        v.tm_club_mph,
                        v.tm_spin_rpm,
                    ],
                )
                .is_some()
        {
            return Err("duplicate Main label".into());
        }
        if v.camera == "Lead" {
            lead.push(v);
        }
    }
    let mut old = BTreeMap::new();
    for row in csv_input(baseline, BASELINE)?.deserialize::<Baseline>() {
        let v = row.map_err(|e| e.to_string())?;
        if v.position == "lead"
            && v.fps == 240
            && v.offset == 0
            && old
                .insert(
                    v.shot_number,
                    [
                        v.dimple_mph,
                        v.dimple_elevation_deg,
                        v.dimple_direction_deg,
                        None,
                        None,
                    ],
                )
                .is_some()
        {
            return Err("duplicate Main baseline".into());
        }
    }
    let mut result = compare(labels, old, predictions)?;
    result["flight_features"] = flight_features(&lead, predictions)?;
    Ok(result)
}

fn compare(
    labels: BTreeMap<usize, Measures>,
    prior: BTreeMap<usize, Measures>,
    predictions: &Value,
) -> Result<Value, String> {
    if predictions["camera_profile"] != PROFILE
        || !labels.keys().copied().eq(20..=51)
        || !labels.keys().eq(prior.keys())
        || predictions["shots"].as_object().map(|s| s.len()) != Some(labels.len())
    {
        return Err("expected 32 Main attempts from Dec 20".into());
    }
    let (mut old, mut new, mut paired_old, mut paired_new, mut raw) = (
        Stats::default(),
        Stats::default(),
        Stats::default(),
        Stats::default(),
        Stats::default(),
    );
    let mut shots = BTreeMap::new();
    for (id, reference) in labels {
        let key = id.to_string();
        let p: Prediction = serde_json::from_value(predictions["shots"][&key]["marked"].clone())
            .map_err(|e| format!("Main shot {id}: {e}"))?;
        let est = measures(
            p.launch,
            p.club.and_then(|c| c[0]),
            p.spin.and_then(|s| s[0]),
        );
        let anchor = measures(p.raw, None, None);
        let base = prior[&id];
        new.add(est, reference);
        old.add(base, reference);
        raw.add(anchor, reference);
        if base[0].is_some() && est[0].is_some() {
            paired_old.add(base, reference);
            paired_new.add(est, reference);
        }
        shots.insert(key,json!({"reference":named(reference),"new":detail(est,reference),"old":detail(base,reference),"raw":detail(anchor,reference)}));
    }
    Ok(
        json!({"camera_profile":PROFILE,"scope":"Dec 20 marked windows, one Main take, mount warning, offline",
        "weights_sha256":predictions["weights_sha256"],"attempts":shots.len(),
        "new":new.report(),"previous":old.report(),"raw":raw.report(),
        "paired_new":paired_new.report(),"paired_previous":paired_old.report(),"shots":shots}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn feature_report_uses_signed_arrays_and_ignores_unpaired_labels() {
        let mut labels = vec![Label {
            stroke: 20,
            camera: "Lead".into(),
            reduced_accuracy: "SpinAxis".into(),
            tm_ball_mph: Some(120.),
            tm_launch_deg: Some(16.),
            tm_direction_deg: Some(2.),
            tm_club_mph: Some(80.),
            tm_spin_rpm: None,
            tm_attack_deg: Some(-3.),
            tm_path_deg: Some(4.),
            tm_face_deg: Some(1.),
            tm_dynamic_loft_deg: Some(21.),
            tm_face_to_path_deg: Some(-3.),
            tm_impact_height_mm: None,
            tm_impact_offset_mm: Some(-4.),
            tm_spin_axis_deg: Some(-7.),
            tm_smash: Some(1.5),
        }];
        let input = json!({"shots":{"20":{"marked":{
            "launch":[120.,16.,2.],"club":[80.,-4.,5.,2.,22.,-4.,0.],"spin":[4100.,-5.],
            "solve":{"delivery":[81.,-6.,4.]},
            "observations":{"estimates":{"attack_deg":100.}}
        }}}});
        let s = flight_features(&labels, &input).unwrap();
        assert_eq!(s["strike"]["distance_mm"]["estimates"], 1);
        assert_eq!(s["strike"]["distance_mm"]["n"], 0);
        assert!(s["strike"]["shots"]["20"]["distance_mm"].is_null());
        let pred = &s["prediction"];
        assert_eq!(pred["attack_deg"]["bias"], -1.);
        assert_eq!(pred["path_deg"]["bias"], 1.);
        assert_eq!(pred["face_to_path_deg"]["bias"], 0.);
        assert_eq!(pred["toe_mm"]["mae"], 0.);
        assert_eq!(pred["spin_axis_deg"]["bias"], 2.);
        assert_eq!(pred["spin_rpm"]["estimates"], 1);
        assert_eq!(pred["spin_rpm"]["n"], 0);
        assert!(pred["high_mm"]["mae"].is_null());
        assert_eq!(s["geometry"]["attack_deg"]["bias"], -3.);
        assert_eq!(s["paired_geometry"]["attack_deg"]["bias"], -3.);
        assert_eq!(s["paired_prediction"]["attack_deg"]["bias"], -1.);
        labels[0].tm_impact_offset_mm = Some(-7.);
        labels[0].tm_impact_height_mm = Some(4.);
        let paired = flight_features(&labels, &input).unwrap();
        assert_eq!(paired["strike"]["distance_mm"]["n"], 1);
        assert_eq!(paired["strike"]["distance_mm"]["mae"], 5.);
        assert_eq!(paired["strike"]["distance_mm"]["within"], 1);
        assert!(s["spin_without_flag"]["spin_axis_deg"].is_null());
    }

    #[test]
    fn main_pairs_and_misses_stay_distinct() {
        let labels: BTreeMap<usize, Measures> = (20..=51)
            .map(|id| (id, measures(Some([90., 18., 0.]), None, None)))
            .collect();
        let mut old = labels.clone();
        old.insert(21, [None; 5]);
        let mut p = json!({"camera_profile":PROFILE,"shots":{}});
        for id in 20..=51 {
            p["shots"][id.to_string()] =
                json!({"marked":{"trigger_s":0.,"launch":(id!=20).then_some([92.,18.,1.])}});
        }
        let s = compare(labels.clone(), old.clone(), &p).unwrap();
        assert_eq!(s["attempts"], 32);
        assert_eq!(s["new"]["pass"], 31);
        assert_eq!(s["paired_new"]["reads"], 30);
        assert!(s["new"]["club_mph"]["mae"].is_null());
        p["shots"]["20"] = Value::Null;
        assert!(compare(labels, old, &p).is_err());
    }
}

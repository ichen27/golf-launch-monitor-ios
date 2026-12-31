//! Target access is confined to scoring after the Main predictions are saved.
use super::*;
use crate::camera_main::PROFILE;

const MATCHES: &str = "416b00044cfa9aa6a52fc052aa8f6aba1d7014c85f8dab3d436ac4e7df62464c";
const BASELINE: &str = "120be8536490ae4f8434134e32e6269850fd4d9d477d088748fb9a2c1fb0f42f";

#[derive(Deserialize)]
struct Label {
    stroke: usize,
    camera: String,
    tm_club_mph: Option<f64>,
    tm_spin_rpm: Option<f64>,
    tm_ball_mph: Option<f64>,
    tm_launch_deg: Option<f64>,
    tm_direction_deg: Option<f64>,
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
    compare(labels, old, predictions)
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

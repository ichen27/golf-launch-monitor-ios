use super::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

pub(crate) struct Temp(pub PathBuf);
impl Temp {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let p = std::env::temp_dir().join(format!(
                "ios-tools-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&p) {
                Ok(()) => return Self(p),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn shot(&self, view: &str, mut imp: Value) -> String {
        static ID: AtomicUsize = AtomicUsize::new(1);
        let id = format!(
            "A0000000-1234-1234-1234-{:012X}",
            ID.fetch_add(1, Ordering::Relaxed)
        );
        let dir = self.0.join(&id);
        fs::create_dir(&dir).unwrap();
        if imp.is_object() {
            imp["view"] = json!(view);
        }
        let shot = json!({"id":id,"capture":{"demo":false},"calibration":{"foam":null},"impactCamera":validation::camera(view).unwrap(),"sharedImpact":imp,"reference":{"spin":1200}});
        fs::write(dir.join("shot.json"), shot.to_string()).unwrap();
        id
    }
    fn update(&self, id: &str, edit: impl FnOnce(&mut Value)) {
        let path = self.0.join(id).join("shot.json");
        let mut shot = data::load(&path).unwrap();
        edit(&mut shot);
        fs::write(path, shot.to_string()).unwrap();
    }
    fn score(&self, csv: &str, flight: bool) -> Result<Value> {
        let p = self.0.join("roster.csv");
        fs::write(&p, csv)?;
        validation::evaluate(&self.0, &p, true, flight)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn model(version: u8) -> Value {
    let n = if version == 2 { 67 } else { 57 };
    let layers = |i, o| {
        [(i, 64), (64, 48), (48, o)]
            .map(|(n, m)| json!({"weights":vec![vec![0;n];m],"bias":vec![0;m]}))
    };
    let mut net = json!({"delivery":layers(n,7),"correction":layers(n+12,2)});
    net["modelID"] = json!(schema::fingerprint(&net));
    net["version"] = json!(version);
    net
}

#[test]
fn canonical_floats_and_network_signatures() {
    let v = json!({"version":1,"samples":[1,1.,-0.,0.0001,1e-5,1.234e-7,1e16]});
    assert_eq!(
        schema::fingerprint(&v),
        "34b26386077379a92e4ce8c65b490d7c4aad518f6ea34ceb52aa2486c5b3d4c0"
    );
    for version in [1, 2] {
        let mut valid = model(version);
        schema::shared(&valid).unwrap();
        valid["delivery"][0]["weights"][0][0] = json!(0.1);
        assert!(schema::shared(&valid).is_err());
        for sample in [json!(101), json!(true), Value::Null] {
            valid["delivery"][0]["weights"][0][0] = sample;
            assert!(schema::shared(&valid).is_err());
        }
        let mut wrong = model(version);
        wrong["version"] = json!(3 - version);
        assert!(schema::shared(&wrong).is_err());
    }
    let mut iron = json!({"version":1,"samples":vec![json!([3,6,-4,3,17,0.75,null]);12]});
    iron["modelID"] = json!(schema::fingerprint(&iron));
    schema::iron(&iron).unwrap();
    for (i, value) in [(0, 81.), (5, 1.25), (5, 1. / 1.65), (6, 14.), (6, 0.)] {
        let mut bad = iron.clone();
        bad["samples"][0][i] = json!(value);
        bad["modelID"] = json!(schema::fingerprint(
            &json!({"version":1,"samples":bad["samples"]})
        ));
        assert!(schema::iron(&bad).is_err());
    }
}
#[test]
fn study_export_is_private_bounded_and_never_overwrites() -> Result<()> {
    let t = Temp::new();
    let src = t.0.join("report");
    let dst = t.0.join("out");
    for bad in [
        json!([0.2, true, 0.2, 1, 1]),
        json!([0.2]),
        json!([0.2, 0.1, 0.2, 1, 11]),
    ] {
        fs::write(
            &src,
            json!({"session":{"settings":{"older_refit":bad}}}).to_string(),
        )?;
        assert!(schema::export(&src, &dst).is_err() && !dst.exists());
    }
    let a = json!([0.12, 0.55, 0.35, 0.4, 10]);
    fs::write(
        &src,
        json!({"secret":"ignored","session":{"settings":{"older_refit":a}}}).to_string(),
    )?;
    schema::export(&src, &dst)?;
    assert_eq!(
        data::load(&dst)?,
        json!({"kind":"primary-flight-v1","coefficients":a})
    );
    assert!(schema::export(&src, &dst).is_err());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(dst.metadata()?.permissions().mode() & 0o777, 0o600);
    }
    Ok(())
}

const HEADER: &str = "attempt_id,view,shot_id,spin_rpm,axis_deg";
#[test]
fn no_reads_common_strikes_axis_wrap_and_position_coverage() -> Result<()> {
    let t = Temp::new();
    let gain=t.shot("lead",json!({"modelID":"v1","candidate":{"rpm":2300,"axis":-176,"delivery":{"speed":93,"lateralMM":-1}},"spin":{"source":"estimated","rpm":2301,"axisDegrees":179}})).to_lowercase();
    let loss=t.shot("lead",json!({"modelID":"v1","candidate":{"rpm":1600,"axis":-4,"delivery":{"speed":87}},"spin":{"source":"optical","rpm":1900,"axisDegrees":0}}));
    let none = t.shot("lead", Value::Null);
    let camera = t.shot(
        "lead",
        json!({"spin":{"source":"estimated","rpm":2000,"axisDegrees":0}}),
    );
    let report=t.score(&format!("\u{feff}{HEADER},club_mph,lateral_mm\na,lead,{gain},2000,179,90,3\nb,lead,{loss},2000,0,90,\nc,lead,{none},2000,0,,\nd,lead,{camera},2000,0,,\ne,lead,,2000,0,,\na,trail,,,,,\n"),false)?;
    let lead = &report["views"]["lead"];
    assert_eq!(report["model_id"], "v1");
    assert_eq!(
        lead["status"],
        json!({"saved":3,"no_shot":1,"no_shared_impact":1})
    );
    assert_eq!(lead["recorded"]["reads"], 3);
    assert_eq!(lead["candidate"]["no_reads"], 3);
    assert_eq!(lead["candidate"]["passes_per_strike"], 0.2);
    assert_eq!(lead["candidate"]["return_rate"], 0.4);
    assert_eq!(
        lead["candidate"]["spin_rpm"],
        json!({"pairs":2,"bias":-50.,"mae":350.,"p90_abs":390.})
    );
    assert_eq!(lead["residuals"][0]["candidate"]["axis_deg"], 5.);
    assert_eq!(lead["delivery"]["club_mph"]["bias"], 0.);
    assert_eq!(lead["delivery"]["lateral_mm"]["bias"], -4.);
    assert_eq!(lead["common"]["gained"], 1);
    assert_eq!(lead["common"]["lost"], 1);
    assert!(report["views"]["trail"]["candidate"]["axis_deg"]["mae"].is_null());
    Ok(())
}
#[test]
fn paired_confidence_excludes_inferred_and_projected() -> Result<()> {
    let t = Temp::new();
    let mut roster = format!("{HEADER},club_mph\n");
    for (i, (weight, source, read)) in [
        (json!(0.75), "estimated", true),
        (json!(1), "tracked", false),
        (json!(0), "tracked", true),
        (json!(0.9), "inferred", true),
        (json!(0.9), "projected", true),
        (Value::Null, "tracked", true),
        (json!(1.1), "tracked", true),
    ]
    .into_iter()
    .enumerate()
    {
        let candidate = if read {
            json!({"rpm":2200,"axis":0,"delivery":{"speed":93}})
        } else {
            Value::Null
        };
        let uid=t.shot("lead",json!({"modelID":"v2","candidate":candidate,"readings":{"speed":{"value":if read{92}else{97},"source":source,"confidence":weight}}}));
        if i == 6 {
            let report = t.score(&roster, false)?;
            let groups = &report["views"]["lead"]["confidence_by_field"]["club_mph"];
            let high = &groups["atLeast0.75"];
            assert_eq!(high["observed"]["pairs"], 2);
            assert_eq!(high["observed"]["mae"], 4.5);
            assert_eq!(high["paired_observed"]["mae"], 2.);
            assert_eq!(high["paired_candidate"]["mae"], 3.);
            assert_eq!(groups["below0.75"]["observed"]["pairs"], 1);
        }
        roster.push_str(&format!("{i},lead,{uid},2200,0,90\n"));
    }
    assert!(t.score(&roster, false).is_err());
    Ok(())
}

#[test]
fn selections_fallbacks_and_mismatched_flights() -> Result<()> {
    let t = Temp::new();
    let mut rows = format!("{HEADER}\n");
    let mut ids = vec![];
    for (i, rpm) in [5000, 4600, 0].into_iter().enumerate() {
        let id=t.shot("trail",json!({"modelID":"v2","spin":{"rpm":4600,"axisDegrees":0,"source":"estimated"},
            "readings":{"mph":{"value":110},"elevation":{"value":20},"direction":{"value":0}},"candidate":{"rpm":9000,"axis":0,"delivery":{}}}));
        t.update(&id,|s|{
            if rpm>0{s["rangeFlight"]=json!({"usedOpticalSpin":false,"launch":{"mph":110,"elevation":20,"direction":0,"rpm":rpm,"axis":0}});}
            if i==0{s["sharedImpact"]["selected"]=json!({"calibrationID":"one","prediction":{"rpm":5000,"axis":0,"delivery":{}}});}
        });
        rows.push_str(&format!("{i},trail,{id},5000,0\n"));
        ids.push(id);
    }
    let report = t.score(&rows, true)?;
    assert_eq!(report["calibration_id"], "one");
    let trail = &report["views"]["trail"];
    assert_eq!(
        trail["status"],
        json!({"shared_flight":1,"camera_flight":1,"no_flight":1})
    );
    assert_eq!(trail["common"]["gained"], 1);
    assert_eq!(
        t.score(&rows, false)?["views"]["trail"]["common"]["gained"],
        0
    );
    t.update(&ids[0], |s| s["rangeFlight"]["launch"]["rpm"] = json!(4500));
    assert!(t.score(&rows, true).is_err());
    t.update(&ids[0], |s| s["rangeFlight"] = Value::Null);
    assert!(t.score(&rows, true).is_err());
    Ok(())
}

#[test]
fn partial_references_and_whiffs_keep_their_denominators() -> Result<()> {
    let t = Temp::new();
    let imp = json!({"candidate":{"rpm":4000,"axis":0,"delivery":{}},"modelID":"v2","optical":{"source":"optical","rpm":4000,"axisDegrees":0}});
    let (a, b) = (t.shot("behind", imp.clone()), t.shot("behind", imp));
    let r=t.score(&format!("{HEADER},outcome,club_mph\na,behind,{a},4100,,strike,90\nb,behind,{b},,,whiff,\nc,close,,,,strike,\n"),false)?;
    let v = &r["views"]["behind"];
    assert_eq!(v["strikes"], 1);
    assert_eq!(v["whiffs"]["candidate_reads"], 1);
    assert_eq!(v["recorded"]["reads"], 0);
    assert_eq!(v["candidate"]["spin_rpm"]["bias"], -100.);
    assert_eq!(v["candidate"]["pairs"], 0);
    assert_eq!(v["delivery"]["club_mph"]["pairs"], 0);
    Ok(())
}
#[test]
fn strict_contact_bounds_and_absent_reference() -> Result<()> {
    let t = Temp::new();
    let row = |axis: i32, delivery: Value| {
        t.shot(
            "close",
            json!({"modelID":"v1","candidate":{"rpm":4000,"axis":axis,"delivery":delivery}}),
        )
    };
    let a = row(1, json!({"lateralMM":-5,"heightMM":5}));
    let b = row(0, json!({"lateralMM":6,"heightMM":0}));
    let c = row(0, json!({}));
    let r=t.score(&format!("{HEADER},lateral_mm,height_mm\na,close,{a},4000,0,0,0\nb,close,{b},4099,0,0,0\nc,close,{c},,,,\n"),false)?;
    let v = &r["views"]["close"];
    assert_eq!(v["contact"], json!({"pairs":2,"passes_5mm":1}));
    assert_eq!(v["spin_references"], 2);
    assert_eq!(v["candidate"]["strict_passes"], 1);
    assert_eq!(v["candidate"]["return_rate"], 1.);
    Ok(())
}
#[test]
fn reject_duplicates_bad_labels_and_mixed_builds() {
    let t = Temp::new();
    let a = t.shot("lead", json!({"modelID":"v1"}));
    let b = t.shot("close", json!({"modelID":"v2"}));
    let demo = t.shot("trail", json!({}));
    t.update(&demo, |s| s["capture"]["demo"] = json!(true));
    let unversioned = t.shot(
        "lead",
        json!({"candidate":{"rpm":4000,"axis":0,"delivery":{}}}),
    );
    for s in [
        String::new(),
        "a,lead,,nan,3".into(),
        "a,lead,,1,181".into(),
        "a,lead,,1".into(),
        format!("a,trail,{demo},100,0"),
        format!("a,lead,{unversioned},100,0"),
        format!("a,behind,{a},100,0"),
        format!("a,lead,{a},100,0\nb,lead,{a},100,0"),
        format!("a,lead,{a},100,0\nb,close,{b},100,0"),
        "a,lead,,100,0\na,lead,,100,0".into(),
    ] {
        assert!(t.score(&format!("{HEADER}\n{s}\n"), false).is_err(), "{s}");
    }
}
#[test]
fn legacy_view_comes_from_the_recording() {
    let mut shot = json!({"id":"id","capture":{"demo":false}});
    assert_eq!(
        validation::impact(&shot, "id", "trail", false).unwrap().1,
        "no_shared_impact"
    );
    for v in ["behind", "close", "lead"] {
        assert!(validation::impact(&shot, "id", v, false).is_err());
    }
    shot["portraitClipID"] = json!("clip");
    assert_eq!(
        validation::impact(&shot, "id", "behind", false).unwrap().1,
        "no_shared_impact"
    );
}

fn index(rows: Value) -> Value {
    json!({"schema":1,"dataset":"fixture","version":"1","mode":"live","split":"dev","stage":"saved","rows":rows})
}
fn entry(id: &str, view: &str, k: usize) -> Value {
    json!({"event_id":k.to_string(),"view":view,"shot_id":id})
}

#[test]
fn blind_saved_measurements_exclude_proposals_private_ids_and_trigger_claims() -> Result<()> {
    let t = Temp::new();
    let id=t.shot("lead",json!({"candidate":{"rpm":9999},"spin":{"source":"optical","rpm":3300,"axisDegrees":-10},
        "readings":{"mph":{"source":"tracked","value":110},"elevation":{"source":"tracked","value":13},"direction":{"source":"tracked","value":-2},
            "face":{"source":"projected","value":-2},"lateralMM":{"source":"projected","value":5}}}));
    let none = t.shot("lead", Value::Null);
    let input = index(json!([
        entry(&id.to_lowercase(), "lead", 1),
        entry("", "lead", 2),
        entry(&none, "lead", 3)
    ]));
    let result = saved::export(&t.0, input, "saved-1")?;
    let rows = &result["rows"];
    assert_eq!(rows[1]["reason"], "no_shot");
    assert_eq!(rows[2]["reason"], "no_shared_impact");
    assert_eq!(rows[0]["values"]["projected_face_deg"]["value"], -2.);
    assert_eq!(rows[0]["values"]["edge_mm"]["value"], 5.);
    assert_eq!(rows[0]["values"]["spin_rpm"]["source"], "optical");
    for marker in ["face_deg", "lateral_mm", "club_mph"] {
        assert!(rows[0]["values"].get(marker).is_none());
    }
    for marker in [id.as_str(), "triggered", "9999", "reference"] {
        assert!(!result.to_string().contains(marker));
    }
    let attempts=rows.as_array().unwrap().iter().map(|row|{
        json!({"event_id":row["event_id"],"family_id":row["event_id"],"view":"lead","kind":"strike","ball":"regulation","reference":{}})
    }).collect::<Vec<_>>();
    let roster = index(json!(attempts));
    let report = measurement::score(&roster, &result, None, &[])?;
    assert_eq!(report["panels"][0]["strikes"], 3);
    assert_eq!(report["panels"][0]["strike_triggers"]["known"], 0);
    Ok(())
}
#[test]
fn blind_sources_distinguish_partial_and_absent_launch() -> Result<()> {
    let t = Temp::new();
    let mut entries = vec![];
    for (i, v) in ["behind", "trail", "close"].into_iter().enumerate() {
        let readings = [
            json!({"speed":{"source":"estimated","value":79},"path":{"source":"inferred","value":3}}),
            json!({"mph":{"value":99,"source":"tracked"},"speed":{"value":75,"source":"estimated"},"lateralMM":{"value":-1,"source":"tracked"}}),
            json!({"face":{"value":2,"source":"estimated"},"loft":{"value":18,"source":"inferred"}}),
        ];
        let mut imp = json!({"readings":readings[i]});
        if i == 0 {
            imp["spin"] = json!({"source":"estimated","rpm":4000,"axisDegrees":170});
        }
        let uid = t.shot(v, imp);
        entries.push(entry(&uid, v, 1));
    }
    let r = saved::export(&t.0, index(json!(entries)), "one")?;
    let rows = &r["rows"];
    assert_eq!(rows[0]["values"]["club_mph"]["source"], "unknown");
    assert_eq!(rows[0]["values"]["spin_rpm"]["source"], "inferred");
    assert_eq!(rows[1]["reason"], "partial_launch");
    assert_eq!(rows[1]["values"]["lateral_mm"]["source"], "image");
    assert_eq!(rows[2]["reason"], "missing_launch");
    assert_eq!(rows[2]["values"]["face_deg"]["source"], "image");
    assert_eq!(rows[2]["values"]["loft_deg"]["source"], "inferred");
    Ok(())
}
#[test]
fn invalid_measurement_evidence_and_roster_are_rejected() {
    let t = Temp::new();
    let id = t.shot("lead", Value::Null);
    for rows in [
        json!([]),
        json!([entry("", "lead", 1), entry("", "lead", 1)]),
        json!([entry(&id, "lead", 1), entry(&id.to_lowercase(), "lead", 2)]),
        json!([entry("../path", "lead", 1)]),
        json!([entry("", "side", 1)]),
        json!([{"event_id":"a","view":"lead","shot_id":"","reference":{}}]),
    ] {
        assert!(saved::export(&t.0, index(rows), "r").is_err());
    }
    for (key, val) in [
        ("mode", json!("replay")),
        ("split", json!("train")),
        ("schema", json!(true)),
        ("labels", json!([])),
    ] {
        let mut x = index(json!([entry("", "lead", 1)]));
        x[key] = val;
        assert!(saved::export(&t.0, x, "r").is_err());
    }
    for (view, impact) in [
        (
            "lead",
            json!({"readings":{"mph":{"value":true,"source":"tracked"}}}),
        ),
        (
            "trail",
            json!({"readings":{"face":{"value":2,"source":"projected"}}}),
        ),
        (
            "close",
            json!({"readings":{},"spin":{"source":"optical","rpm":2,"axisDegrees":1}}),
        ),
        (
            "lead",
            json!({"readings":{},"spin":{"source":"estimated","rpm":3}}),
        ),
        ("lead", json!({"readings":{"face":{"value":2}}})),
    ] {
        let uid = t.shot(view, impact);
        assert!(saved::export(&t.0, index(json!([entry(&uid, view, 1)])), "r").is_err());
    }
    t.update(&id, |s| s["calibration"]["foam"] = json!({}));
    assert!(saved::export(&t.0, index(json!([entry(&id, "lead", 1)])), "r").is_err());
    let path = t.0.join("duplicate.json");
    fs::write(&path, r#"{"shot_id":"","shot_id":"other"}"#).unwrap();
    assert!(data::load(&path).is_err());
}

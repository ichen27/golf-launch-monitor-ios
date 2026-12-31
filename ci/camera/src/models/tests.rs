use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        loop {
            let root = std::env::temp_dir().join(format!(
                "dimple-receipts-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            match fs::create_dir(&root) {
                Ok(()) => {
                    fs::create_dir(root.join("Fixtures")).unwrap();
                    return Self(root);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("{e}"),
            }
        }
    }
    fn app(&self) -> PathBuf {
        self.0.join("Dimple.app")
    }
    fn stage(&self, env: &Settings) -> Result<()> {
        stage(&self.0, &self.app(), env)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn save(path: &Path, v: &Value) -> Result<()> {
    Ok(fs::write(path, serde_json::to_vec(v)?)?)
}
fn private(root: &Path, lead: bool) -> Result<(PathBuf, PathBuf, Value)> {
    let path = root.join(if lead {
        "private-lead.json"
    } else {
        "private-detector.json"
    });
    let file = root.join(if lead { LEAD_RECEIPT } else { DETECTOR_RECEIPT });
    let mut model = if lead {
        json!({"schema":LEAD,"mean":vec![0;103],"scale":vec![1;103],"ballThreshold":0.5,"clubThreshold":0.9})
    } else {
        json!({"schema":NATIVE,"detector":[1],"refinement":[1]})
    };
    if lead {
        for (key, width, count) in [
            ("temporal", 45, 12),
            ("first", 64, 48),
            ("second", 48, 32),
            ("output", 32, 8),
        ] {
            model[key] = json!({"weights":vec![0;width*count],"bias":vec![0;count]});
        }
    }
    save(&path, &model)?;
    let mut r = if lead {
        provenance(&BAG)
    } else {
        provenance(&[EXPANSION, SWEEP])
    };
    r["private_metadata"] = json!("never ship");
    if lead {
        r["model"] = json!(hash(&fs::read(&path)?));
        r["detector"] = json!("a".repeat(64));
        r["training_rows"] = json!(12);
        r["development_rows"] = json!(8);
        r["audit"] = json!({"plans":r["plans"],"render_sha256":"b".repeat(64)});
    } else {
        r["schema"] = json!(NATIVE);
        r["detector"] = json!(hash(&fs::read(&path)?));
        r["manifests"] = json!(["a".repeat(64)]);
        r["bridge"] = json!("b".repeat(64));
        r["trainer"] = json!("c".repeat(64));
        r["components"] = json!(40);
        r["matched"] = json!(13);
        r["sweep_components"] = json!(2);
    }
    save(&file, &r)?;
    Ok((path, file, r))
}
#[test]
fn swift_and_rust_pin_the_same_release() -> Result<()> {
    let src = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iOS/Core/FlightDetector.swift"),
    )?;
    let header = src.split("struct FlightDetector {").next().unwrap();
    for token in [SOURCE, RELEASE, RIG, EXPANSION]
        .into_iter()
        .chain(BAG)
        .chain(COMPONENTS.map(|(_, digest)| digest))
    {
        assert!(
            header.contains(&format!("\"{token}\"")),
            "missing Swift model source pin {token}"
        );
    }
    Ok(())
}
#[test]
fn matching_camera_assets_and_private_receipts() -> Result<()> {
    let tmp = Scratch::new();
    let (detector, path, original) = private(&tmp.0, false)?;
    assert_eq!(verify_model(&detector, Some(NATIVE))?, original);
    assert!(verify_model(&detector, Some(LEAD)).is_err());
    let mut env = Settings::from([("DIMPLE_FLIGHT_DETECTOR".into(), detector.clone())]);
    tmp.stage(&env)?;
    assert_eq!(
        fs::read(tmp.app().join("FlightDetector.json"))?,
        fs::read(&detector)?
    );
    let stamp = json_reader::decode(&fs::read(tmp.app().join(DETECTOR_RECEIPT))?)?;
    assert!(exact(
        &stamp,
        &["training_source", "detector", "scene", "plans"]
    ));
    for (key, bad) in [
        ("scene", json!(null)),
        ("schema", json!("old")),
        ("optical_seeds", json!([])),
        ("augmentation_components", json!(0)),
        ("trainer", json!(null)),
        ("bridge", json!("wrong")),
        ("matched", json!(40)),
        ("components", json!(0)),
        ("sweep_components", json!(-1)),
        ("manifests", json!(["a".repeat(64), "a".repeat(64)])),
        ("plans", json!([EXPANSION])),
        ("training_source", json!("mixed")),
        ("detector", json!("1".repeat(64))),
    ] {
        let mut r = original.clone();
        r[key] = bad;
        save(&path, &r)?;
        assert!(verify_model(&detector, None).is_err(), "{key}");
    }
    let mut changed = original.clone();
    changed["scene"]["components"]["Home"] = json!("1".repeat(64));
    save(&path, &changed)?;
    assert!(verify_model(&detector, None).is_err());
    fs::remove_file(&path)?;
    assert!(tmp.stage(&env).is_err());
    assert!(!tmp.app().join("FlightDetector.json").exists());
    save(&path, &original)?;
    env.insert("DIMPLE_LEAD_TEMPORAL".into(), tmp.0.join("missing"));
    assert!(tmp.stage(&env).is_err());
    assert!(!tmp.app().join("FlightDetector.json").exists());
    let mut bytes = fs::read(&detector)?;
    bytes.push(b' ');
    fs::write(&detector, bytes)?;
    assert!(verify_model(&detector, None).is_err());
    Ok(())
}
#[test]
fn lead_provenance_and_weight_shape() -> Result<()> {
    let tmp = Scratch::new();
    let (weights, path, original) = private(&tmp.0, true)?;
    let env = Settings::from([("DIMPLE_LEAD_TEMPORAL".into(), weights.clone())]);
    tmp.stage(&env)?;
    let stamp = json_reader::decode(&fs::read(tmp.app().join(LEAD_RECEIPT))?)?;
    assert!(exact(
        &stamp,
        &["training_source", "model", "scene", "plans"]
    ));
    for (key, bad) in [
        ("training_rows", json!(0)),
        ("development_rows", json!(true)),
        ("detector", json!("old")),
        ("audit", json!({"plans":original["plans"]})),
        ("plans", json!([BAG[0]])),
        ("scene", json!(null)),
    ] {
        let mut r = original.clone();
        r[key] = bad;
        save(&path, &r)?;
        assert!(verify_model(&weights, Some(LEAD)).is_err(), "{key}");
    }
    for plans in [
        json!([EXPANSION]),
        json!([BAG[0], BAG[0]]),
        json!([BAG[1], BAG[0]]),
    ] {
        let mut r = original.clone();
        r["audit"]["plans"] = plans.clone();
        r["plans"] = plans;
        save(&path, &r)?;
        assert!(verify_model(&weights, Some(LEAD)).is_err());
    }
    save(&path, &original)?;
    let mut net = json_reader::decode(&fs::read(weights)?)?;
    check_lead(&net)?;
    net["first"]["weights"][0] = json!(true);
    assert!(check_lead(&net).is_err());
    net["first"]["weights"][0] = json!(1);
    net["scale"][4] = json!(0);
    assert!(check_lead(&net).is_err());
    Ok(())
}
#[test]
fn real_only_spin_tree_receipt_and_date_boundary() -> Result<()> {
    let tmp = Scratch::new();
    let weights = tmp.0.join("prior.json");
    let receipt = tmp.0.join("spin-receipt.json");
    let leaf = json!({"feature":-2,"left":-1,"right":-1,"threshold":0,"back":2000,"side":1});
    let branch = json!({"feature":0,"left":1,"right":2,"threshold":120,"back":1500,"side":0});
    let m = json!({"version":2,"training_source":SPIN_SOURCE,"lower":[45,0,-2],"upper":[140,20,4],"trees":vec![json!([branch,leaf,leaf]);120]});
    save(&weights, &m)?;
    let r = json!({"training_source":SPIN_SOURCE,"sha256":hash(&fs::read(&weights)?),"records_sha256":"0".repeat(64),"train_counts":{"2024-02-29":1,"2026-01-02":8},"holdout":"2026-01-03","holdout_rows":4});
    save(&receipt, &r)?;
    assert_eq!(verify_spin(&weights)?, m);
    let env = Settings::from([("DIMPLE_SPIN_MODEL".into(), weights.clone())]);
    tmp.stage(&env)?;
    assert!(tmp.app().join("Fixtures/SpinModels.json").is_file());
    assert!(!tmp.app().join("Fixtures/spin-receipt.json").exists());
    for (key, bad) in [
        ("holdout", json!("2026-01-02")),
        ("holdout", json!("2026-02-29")),
        ("holdout_rows", json!(true)),
        ("records_sha256", json!("x")),
        ("private", json!(0)),
        ("train_counts", json!({"2024-01-01":1})),
    ] {
        let mut bad_receipt = r.clone();
        bad_receipt[key] = bad;
        save(&receipt, &bad_receipt)?;
        assert!(verify_spin(&weights).is_err(), "{key}");
    }
    save(&receipt, &r)?;
    for (key, bad) in [
        ("version", json!(1)),
        ("optical", json!({})),
        ("training_source", json!("mixed")),
        ("upper", json!([143, 20, 4])),
    ] {
        let mut bad_model = m.clone();
        bad_model[key] = bad;
        save(&weights, &bad_model)?;
        assert!(verify_spin(&weights).is_err(), "{key}");
    }
    for (id, key, value) in [
        (0, "left", 0),
        (0, "right", 1),
        (1, "left", 2),
        (2, "feature", 0),
    ] {
        let mut bad = m.clone();
        bad["trees"][1][id][key] = json!(value);
        save(&weights, &bad)?;
        assert!(verify_spin(&weights)
            .unwrap_err()
            .to_string()
            .contains("invalid prior tree"));
    }
    save(&weights, &m)?;
    fs::remove_file(receipt)?;
    assert!(verify_spin(&weights).is_err());
    Ok(())
}
#[test]
fn only_approved_resources_and_prompt_stems() -> Result<()> {
    let tmp = Scratch::new();
    let profile = tmp.0.join("Fixtures/FlightProfile.json");
    fs::write(&profile, "[1,2,3,4,5]")?;
    let voice = tmp.0.join("audio");
    fs::create_dir(&voice)?;
    for name in ["log.json", "state.ready.mp3", "test.mp3"] {
        fs::write(voice.join(name), name)?;
    }
    let env = Settings::from([("DIMPLE_VOICE_DIR".into(), voice)]);
    tmp.stage(&env)?;
    assert_eq!(
        fs::read(tmp.app().join("Fixtures/FlightProfile.json"))?,
        fs::read(profile)?
    );
    assert_eq!(fs::read_dir(tmp.app().join("DimpleVoice"))?.count(), 1);
    for name in [
        "SpinModels.json",
        "BallNet.bin",
        "FoamModel.json",
        "LeadTemporal.json",
    ] {
        let path = tmp.0.join("Fixtures").join(name);
        fs::write(&path, "old")?;
        assert!(tmp.stage(&env).is_err());
        fs::remove_file(path)?;
    }
    assert!(!tmp.app().join("DimpleVoice").exists());
    assert!(json_reader::decode(br#"{"name":1,"name":2}"#).is_err());
    Ok(())
}
#[test]
fn stale_models_never_survive_an_incremental_build() -> Result<()> {
    let tmp = Scratch::new();
    let names = [
        "Experimental/Strike/club.json",
        "Portrait/PortraitZone.bin",
        "RTX/joint.bin",
        "FlightDetector.json",
        "LeadTemporal.json",
        "Fixtures/SpinModels.json",
        "Fixtures/BallNet.bin",
        "Fixtures/DenseBall.bin",
        "Fixtures/PrecisionNet.bin",
        "Fixtures/FoamModel.json",
        "Fixtures/FoamExtended.json",
        LEAD_RECEIPT,
        DETECTOR_RECEIPT,
    ];
    for name in names {
        let path = tmp.app().join(name);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(path, "old")?;
    }
    tmp.stage(&Settings::from([
        ("DIMPLE_STUDY".into(), "NO".into()),
        ("SWINGSCOPE_EXPERIMENTS".into(), "FALSE".into()),
    ]))?;
    assert!(names.iter().all(|n| !tmp.app().join(n).exists()));
    for key in stage::DEPRECATED
        .into_iter()
        .chain(["DIMPLE_STUDY", "SWINGSCOPE_EXPERIMENTS"])
    {
        assert!(
            tmp.stage(&Settings::from([(key.into(), "YES".into())]))
                .is_err(),
            "{key}"
        );
    }
    Ok(())
}
#[test]
fn catalyst_staging_is_confined_to_bundle_resources() -> Result<()> {
    let tmp = Scratch::new();
    let resources = tmp.app().join("Contents/Resources");
    fs::create_dir_all(&resources)?;
    fs::write(resources.join("FlightDetector.json"), "obsolete")?;
    fs::write(tmp.app().join("FlightDetector.json"), "outside")?;
    stage(&tmp.0, &resources, &Settings::new())?;
    assert!(resources.join("Fixtures").is_dir());
    assert!(!resources.join("FlightDetector.json").exists());
    assert_eq!(fs::read(tmp.app().join("FlightDetector.json"))?, b"outside");
    for path in [
        "Contents/Resources",
        "Dimple.app/Resources",
        "Data/Contents/Resources",
    ] {
        assert!(stage(&tmp.0, &tmp.0.join(path), &Settings::new()).is_err());
    }
    Ok(())
}

#[test]
#[cfg(unix)]
fn catalyst_staging_rejects_redirected_bundle_and_contents() -> Result<()> {
    let tmp = Scratch::new();
    for folder in ["Redirect.app", "Other.app/Contents"] {
        let link = tmp.0.join(folder);
        fs::create_dir_all(link.parent().unwrap())?;
        std::os::unix::fs::symlink(&tmp.0, link)?;
        let resources = tmp
            .0
            .join(folder.split('/').next().unwrap())
            .join("Contents/Resources");
        assert!(stage(&tmp.0, &resources, &Settings::new()).is_err());
    }
    assert!(!tmp.0.join("Resources").exists());
    assert!(!tmp.0.join("Contents").exists());
    Ok(())
}

#[test]
#[cfg(unix)]
fn fixture_links_rejected_without_touching_sources() -> Result<()> {
    let tmp = Scratch::new();
    fs::create_dir(tmp.app())?;
    std::os::unix::fs::symlink(tmp.0.join("Fixtures"), tmp.app().join("Fixtures"))?;
    let file = tmp.0.join("Fixtures/SpinModels.json");
    fs::write(&file, "retain")?;
    assert!(tmp.stage(&Settings::new()).is_err());
    assert!(file.exists());
    Ok(())
}

#[test]
fn archived_detector_lead_and_spin_bytes() -> Result<()> {
    let Some(path) = std::env::var_os("DIMPLE_VERIFIED_MODELS") else {
        return Ok(());
    };
    let root = Path::new(&path);
    let expected = root.join("test/Dimple.app");
    let tmp = Scratch::new();
    tmp.stage(&Settings::from([
        (
            "DIMPLE_FLIGHT_DETECTOR".into(),
            root.join("verified/Main/FlightDetector.json"),
        ),
        (
            "DIMPLE_LEAD_TEMPORAL".into(),
            root.join("verified/Lead/LeadTemporal.json"),
        ),
        (
            "DIMPLE_SPIN_MODEL".into(),
            root.join("Spin/SpinModels.json"),
        ),
    ]))?;
    for name in [
        "FlightDetector.json",
        "LeadTemporal.json",
        "Fixtures/SpinModels.json",
        LEAD_RECEIPT,
        DETECTOR_RECEIPT,
    ] {
        let bytes = fs::read(tmp.app().join(name))?;
        assert_eq!(
            hash(&bytes),
            hash(&fs::read(expected.join(name))?),
            "archived bytes for {name}"
        );
        eprintln!("matched {name} ({} bytes)", bytes.len());
    }
    Ok(())
}

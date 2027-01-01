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
    fn stage_fixture(&self, env: &Settings, pins: &[String; 2]) -> Result<()> {
        stage::stage_with_pins(&self.0, &self.app(), env, [&pins[0], &pins[1]])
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
    let tracker = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iOS/App/LeadPlayTracker.swift"),
    )?;
    assert!(tracker.contains(&format!("\"{}\"", stage::MAIN_BALL)));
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
fn spin_prior(weights: &Path) -> Result<(Value, Value)> {
    let leaf = json!({"feature":-2,"left":-1,"right":-1,"threshold":0,"back":2000,"side":1});
    let branch = json!({"feature":0,"left":1,"right":2,"threshold":120,"back":1500,"side":0});
    let m = json!({"version":2,"training_source":SPIN_SOURCE,"lower":[45,0,-2],"upper":[140,20,4],"trees":vec![json!([branch,leaf,leaf]);120]});
    save(weights, &m)?;
    let r = json!({"training_source":SPIN_SOURCE,"sha256":hash(&fs::read(weights)?),"records_sha256":"0".repeat(64),"train_counts":{"2024-02-29":1,"2026-01-02":8},"holdout":"2026-01-03","holdout_rows":4});
    save(&weights.with_file_name(spin::RECEIPT), &r)?;
    Ok((m, r))
}
#[test]
fn real_only_spin_tree_receipt_and_date_boundary() -> Result<()> {
    let tmp = Scratch::new();
    let weights = tmp.0.join("prior.json");
    let receipt = tmp.0.join(spin::RECEIPT);
    let (m, r) = spin_prior(&weights)?;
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

fn field_settings(folder: &Path) -> Result<(Settings, [String; 2])> {
    let main = folder.join("current/Main");
    fs::create_dir_all(&main)?;
    let (weights, _, _) = private(&main, false)?;
    fs::rename(weights, main.join("FlightDetector.json"))?;
    fs::create_dir_all(folder.join("Spin"))?;
    spin_prior(&folder.join("Spin/SpinModels.json"))?;
    let freeze = folder.join("freeze");
    fs::create_dir(&freeze)?;
    // This fraction changes by one ULP without serde_json/float_roundtrip.
    let ball = json!({"weights":vec![1.0 / 11.0; 27], "offset":vec![vec![0.0;27];2],
                      "positives":12, "negatives":10});
    let weights = json!({"schema":"lead-four-main-1080-v1", "collection":"private",
        "tracker":{"native":true, "ball":ball, "club":{"private":true}}, "heads":{"private":true}});
    let model = serde_json::to_vec(&weights)?;
    let receipt = serde_json::to_vec(&json!({
        "sha256":hash(&model),"camera_profile":"lead-main-1080-v1",
        "physics_sha256":stage::MAIN_PHYSICS,"train_groups":12
    }))?;
    fs::write(freeze.join("weights.json"), &model)?;
    fs::write(freeze.join("training.json"), &receipt)?;
    let settings = Settings::from([
        ("DIMPLE_PLAY_MODELS".into(), folder.to_owned()),
        ("DIMPLE_PLAY_TRACKER".into(), freeze),
        ("PLATFORM_NAME".into(), "iphoneos".into()),
        ("SWIFT_OPTIMIZATION_LEVEL".into(), "-O".into()),
    ]);
    Ok((settings, [hash(&model), hash(&receipt)]))
}

#[test]
fn play_requires_all_models_and_original_receipts_before_staging() -> Result<()> {
    let source = Scratch::new();
    let models = Scratch::new();
    let (env, pins) = field_settings(&models.0)?;
    let paths = [
        ("current/Main/FlightDetector.json", "FlightDetector.json"),
        ("Spin/SpinModels.json", "Fixtures/SpinModels.json"),
    ];
    // A self-consistent fixture is not the release accepted by production.
    assert!(source.stage(&env).is_err());
    source.stage_fixture(&env, &pins)?;
    let payload = source.app().join("LeadPlayTracker.json");
    let bytes = fs::read(&payload)?;
    let compact = json_reader::decode(&bytes)?;
    assert!(exact(&compact, &["native", "ball"]));
    assert_eq!(compact["native"], true);
    let input = json_reader::decode(&fs::read(models.0.join("freeze/weights.json"))?)?;
    assert_eq!(compact["ball"], input["tracker"]["ball"]);
    assert_eq!(compact["ball"]["weights"][0], 1.0 / 11.0);
    assert!(bytes.starts_with(br#"{"ball":{"negatives":"#));
    assert!(!bytes.contains(&b'\n'));
    for (input, output) in paths {
        assert_eq!(
            fs::read(source.app().join(output))?,
            fs::read(models.0.join(input))?
        );
    }
    let receipt = json_reader::decode(&fs::read(source.app().join(DETECTOR_RECEIPT))?)?;
    assert!(exact(
        &receipt,
        &["training_source", "detector", "scene", "plans"]
    ));
    for excluded in [
        "LeadTemporal.json",
        "training.json",
        "weights.json",
        LEAD_RECEIPT,
        "Fixtures/spin-receipt.json",
    ] {
        assert!(!source.app().join(excluded).exists());
    }
    for input in [
        paths[0].0,
        paths[1].0,
        "current/Main/flight-detector-receipt.json",
        "Spin/spin-receipt.json",
        "freeze/weights.json",
        "freeze/training.json",
    ] {
        let file = models.0.join(input);
        let bytes = fs::read(&file)?;
        fs::remove_file(&file)?;
        assert!(
            source.stage_fixture(&env, &pins).is_err(),
            "accepted missing {input}"
        );
        assert!(!payload.exists());
        fs::write(&file, b"{}")?;
        assert!(
            source.stage_fixture(&env, &pins).is_err(),
            "accepted mismatched {input}"
        );
        assert!(!source.app().join(DETECTOR_RECEIPT).exists());
        assert!(!payload.exists());
        assert!(paths
            .iter()
            .all(|(_, output)| !source.app().join(output).exists()));
        fs::write(&file, bytes)?;
        source.stage_fixture(&env, &pins)?;
    }
    source.stage(&Settings::new())?;
    assert!(!payload.exists());
    assert!(paths
        .iter()
        .all(|(_, output)| !source.app().join(output).exists()));
    Ok(())
}

#[test]
fn play_checks_the_tracker_profile_and_binding_in_addition_to_both_pins() -> Result<()> {
    let source = Scratch::new();
    let models = Scratch::new();
    let (env, pins) = field_settings(&models.0)?;
    let model = models.0.join("freeze/weights.json");
    let report = models.0.join("freeze/training.json");
    let weights = json_reader::decode(&fs::read(&model)?)?;
    let receipt = json_reader::decode(&fs::read(&report)?)?;
    for (field, bad) in [
        ("camera_profile", json!("other")),
        ("physics_sha256", json!("a".repeat(64))),
        ("sha256", json!("b".repeat(64))),
    ] {
        let mut altered = receipt.clone();
        altered[field] = bad;
        save(&report, &altered)?;
        let test_pins = [pins[0].clone(), hash(&fs::read(&report)?)];
        assert!(source.stage_fixture(&env, &test_pins).is_err(), "{field}");
    }
    for (path, bad) in [
        ("/schema", json!("other")),
        ("/tracker/native", json!(false)),
        ("/tracker/ball/weights", json!([0.0])),
        ("/tracker/ball/offset", json!([])),
    ] {
        let mut altered = weights.clone();
        *altered.pointer_mut(path).unwrap() = bad;
        save(&model, &altered)?;
        let mut bound = receipt.clone();
        bound["sha256"] = json!(hash(&fs::read(&model)?));
        save(&report, &bound)?;
        let test_pins = [hash(&fs::read(&model)?), hash(&fs::read(&report)?)];
        assert!(source.stage_fixture(&env, &test_pins).is_err(), "{path}");
    }
    Ok(())
}

#[test]
fn play_rejects_mixed_inputs_and_unoptimized_device_builds() -> Result<()> {
    let source = Scratch::new();
    let models = Scratch::new();
    let (env, pins) = field_settings(&models.0)?;
    for key in ["DIMPLE_PLAY_TRACKER", "DIMPLE_PLAY_MODELS"] {
        let mut only_one = env.clone();
        only_one.remove(key);
        assert!(source.stage_fixture(&only_one, &pins).is_err());
    }
    for (key, value) in [
        ("DIMPLE_PLAY_MODELS", ""),
        ("DIMPLE_PLAY_MODELS", "relative"),
        ("DIMPLE_PLAY_TRACKER", ""),
        ("DIMPLE_PLAY_TRACKER", "relative"),
        ("DIMPLE_CI_TOOLS", "/usr/bin/true"),
        ("DIMPLE_FLIGHT_DETECTOR", "current/Main/FlightDetector.json"),
        ("DIMPLE_SPIN_MODEL", "Spin/SpinModels.json"),
        ("DIMPLE_LEAD_TEMPORAL", "LeadTemporal.json"),
        ("SWIFT_OPTIMIZATION_LEVEL", "-Onone"),
    ] {
        let mut mixed = env.clone();
        mixed.insert(key.into(), value.into());
        let error = source.stage_fixture(&mixed, &pins).unwrap_err().to_string();
        assert!(error.contains(key), "{error}");
    }
    let mut sim = env.clone();
    sim.insert("PLATFORM_NAME".into(), "iphonesimulator".into());
    source.stage_fixture(&sim, &pins)?;
    fs::write(
        source.0.join("Fixtures/FlightProfile.json"),
        "[0.21,0.18,0.1,1.6,3]",
    )?;
    assert!(source.stage_fixture(&env, &pins).is_err());
    assert!(!source.app().join("FlightDetector.json").exists());
    assert!(!source.app().join("Fixtures/SpinModels.json").exists());
    assert!(!source.app().join("LeadPlayTracker.json").exists());
    Ok(())
}

#[test]
#[cfg(unix)]
fn play_rejects_redirected_exports_and_older_pinned_tools() -> Result<()> {
    let source = Scratch::new();
    let models = Scratch::new();
    let (env, pins) = field_settings(&models.0)?;
    let weights = models.0.join("freeze/weights.json");
    let redirected = models.0.join("model.json");
    fs::rename(&weights, &redirected)?;
    std::os::unix::fs::symlink(&redirected, &weights)?;
    assert!(source.stage_fixture(&env, &pins).is_err());
    fs::remove_file(&weights)?;
    fs::rename(redirected, weights)?;
    fs::rename(models.0.join("Spin"), source.0.join("Spin"))?;
    std::os::unix::fs::symlink(source.0.join("Spin"), models.0.join("Spin"))?;
    assert!(source.stage_fixture(&env, &pins).is_err());

    // A pinned executable that silently ignores the new setting must never
    // let Xcode declare a successful field build.
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../iOS/Tools/stage-models.sh");
    for key in ["DIMPLE_PLAY_MODELS", "DIMPLE_PLAY_TRACKER"] {
        let output = std::process::Command::new("/bin/bash")
            .arg(&script)
            .env_clear()
            .env(key, &env[key])
            .env("DIMPLE_CI_TOOLS", "/usr/bin/true")
            .env("TARGET_BUILD_DIR", &source.0)
            .env("UNLOCALIZED_RESOURCES_FOLDER_PATH", "Dimple.app")
            .env("SRCROOT", &source.0)
            .output()?;
        assert!(!output.status.success(), "{key}");
        assert!(String::from_utf8_lossy(&output.stderr).contains("DIMPLE_CI_TOOLS"));
    }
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

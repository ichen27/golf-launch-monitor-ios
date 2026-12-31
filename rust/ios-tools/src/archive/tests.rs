use super::*;
use crate::tests::{model, Temp};

fn spin() -> Value {
    let layers = [14, 1, 1].map(|n| json!({"weights":[vec![1;n]],"bias":[0]}));
    let tree = json!([{"feature":-2,"threshold":0,"left":-1,"right":-1,"back":1,"side":0}]);
    json!({"version":1,"lower":[0,0,0],"upper":[1,1,1],"optical":{"mean":vec![0;14],"scale":vec![1;14],"layers":layers},"trees":vec![tree;120]})
}
fn setup() -> Result<(Temp, Settings, PathBuf)> {
    let tmp = Temp::new();
    let root = &tmp.0;
    let pack = root.join("Horizontal Exports");
    fs::create_dir(root.join("Fixtures"))?;
    fs::create_dir(&pack)?;
    for name in horizontal::DETECTORS.into_iter().chain(["Delivery.bin"]) {
        let (input, shape) = horizontal::signature(name).unwrap();
        let label: &[u8] = if name == "Delivery.bin" {
            b"delivery"
        } else {
            b"result"
        };
        fs::write(
            pack.join(name),
            [&b"\x08\x04"[..], input, shape, label].concat(),
        )?;
    }
    fs::write(pack.join("SpinModels.json"), spin().to_string())?;
    let env = test_settings(root);
    Ok((tmp, env, pack))
}
#[test]
fn isolated_fixture_only() -> Result<()> {
    let (tmp, mut env, _) = setup()?;
    for (key, value) in [
        ("PLATFORM_NAME", "iphoneos"),
        ("XCODE_PRODUCT_BUILD_VERSION", "1"),
        ("DIMPLE_PARSER_FIXTURE_ROOT", ""),
        ("UNLOCALIZED_RESOURCES_FOLDER_PATH", "../app"),
        ("TARGET_BUILD_DIR", "/"),
        ("SWINGSCOPE_EXPERIMENTS", "invalid"),
    ] {
        let mut rejected = env.clone();
        rejected.insert(key.into(), value.into());
        assert!(stage(&rejected).is_err(), "{key}");
    }
    let illegal = tmp.0.join("Fixtures/unrelated.bin");
    fs::write(&illegal, "private")?;
    assert!(stage(&env).is_err());
    fs::remove_file(illegal)?;
    fs::create_dir(tmp.0.join("SwingScope.xcodeproj"))?;
    assert!(stage(&env).is_err());
    env.remove("SRCROOT");
    assert!(stage(&env).is_err());
    Ok(())
}
#[test]
fn pack_allowlist_and_incremental_cleanup() -> Result<()> {
    let (tmp, mut env, pack) = setup()?;
    let app = tmp.0.join("App");
    let delivery = app.join("Experimental/Delivery.bin");
    for name in ["secrets.csv", "StudySpin.json", "raw.pt", "Fusion.json"] {
        fs::write(pack.join(name), "do not stage")?;
    }
    env.insert("DIMPLE_HORIZONTAL_DIR".into(), pack.clone());
    stage(&env)?;
    assert!(delivery.exists());
    assert_eq!(fs::read_dir(app.join("Experimental"))?.count(), 1);
    assert_eq!(fs::read_dir(app.join("Fixtures"))?.count(), 4);
    let external = tmp.0.join("Club Export");
    fs::create_dir(&external)?;
    fs::rename(pack.join("Delivery.bin"), external.join("Delivery.bin"))?;
    let mut legacy = fs::read(pack.join("BallNet.bin"))?;
    legacy.extend_from_slice(b"legacy");
    fs::write(tmp.0.join("Fixtures/BallNet.bin"), &legacy)?;
    env.insert("CLUB_MODEL_DIR".into(), external);
    env.insert("SWINGSCOPE_EXPERIMENTS".into(), "NO".into());
    stage(&env)?;
    assert!(delivery.exists());
    assert_ne!(fs::read(app.join("Fixtures/BallNet.bin"))?, legacy);
    env.remove("DIMPLE_HORIZONTAL_DIR");
    stage(&env)?;
    assert_eq!(fs::read(app.join("Fixtures/BallNet.bin"))?, legacy);
    assert!(!delivery.exists());
    env.remove("SWINGSCOPE_EXPERIMENTS");
    stage(&env)?;
    assert!(delivery.exists());
    fs::rename(
        pack.join("DenseBall.bin"),
        tmp.0.join("Fixtures/DenseBall.bin"),
    )?;
    assert!(stage(&env)
        .unwrap_err()
        .to_string()
        .contains("PrecisionNet.bin"));
    Ok(())
}
#[test]
fn incomplete_pack_bad_trees_and_swapped_detectors() -> Result<()> {
    let (_tmp, mut env, pack) = setup()?;
    env.insert("DIMPLE_HORIZONTAL_DIR".into(), pack.clone());
    for item in fs::read_dir(&pack)? {
        let path = item?.path();
        let old = fs::read(&path)?;
        fs::remove_file(&path)?;
        assert!(stage(&env).is_err());
        fs::write(&path, r#"{"version":0}"#)?;
        assert!(stage(&env).is_err());
        fs::write(&path, old)?;
    }
    let mut prior = spin();
    prior["trees"][0][0]["feature"] = json!(0);
    fs::write(pack.join("SpinModels.json"), prior.to_string())?;
    assert!(stage(&env)
        .unwrap_err()
        .to_string()
        .contains("invalid prior tree"));
    fs::copy(pack.join("PrecisionNet.bin"), pack.join("DenseBall.bin"))?;
    assert!(stage(&env)
        .unwrap_err()
        .to_string()
        .contains("DenseBall.bin"));
    Ok(())
}
#[test]
fn strike_fit_networks_and_companions() -> Result<()> {
    let (tmp, mut env, pack) = setup()?;
    let fit = pack.join("StrikeFit.json");
    fs::write(&fit,json!({"version":1,"scaleWeights":vec![0;6],"clubWeights":{},"branches":[{"count":9,"rpm":vec![0;9],"axis":vec![0;9]}]}).to_string())?;
    env.insert("STRIKE_NETWORK_DIR".into(), pack.clone());
    assert!(stage(&env).unwrap_err().to_string().contains("STRIKE_FIT"));
    env.insert("STRIKE_FIT".into(), fit);
    for (name, input, side, output) in [
        ("ball", 784, 28, 4),
        ("club", 3072, 32, 7),
        ("optical", 13, 0, 1),
        ("approach", 28, 0, 6),
        ("launch", 8, 0, 1),
        ("spin", 19, 0, 2),
    ] {
        if name == "approach" {
            stage(&env)?;
        } else {
            assert!(stage(&env).unwrap_err().to_string().contains(name));
        }
        let network = json!({"version":1,"inputs":input,"side":side,"outputs":output,"encoding":if name=="spin"{"vector"}else{"standard"},"layers":[{"op":"dense","weights":vec![0;input*output],"bias":vec![0;output]}]});
        fs::write(pack.join(format!("{name}.json")), network.to_string())?;
    }
    stage(&env)?;
    let path = pack.join("spin.json");
    let mut bad = data::load(&path)?;
    bad["encoding"] = json!("unknown");
    fs::write(path, bad.to_string())?;
    assert!(stage(&env).is_err());
    fs::write(pack.join("ball.json"), bad.to_string())?;
    assert!(stage(&env).unwrap_err().to_string().contains("ball.json"));
    stage(&test_settings(&tmp.0))?;
    assert_eq!(
        fs::read_dir(tmp.0.join("App/Experimental/Strike"))?.count(),
        0
    );
    Ok(())
}
#[test]
fn convolution_shape_and_pool_bounds() {
    let mut network = json!({"version":1,"inputs":784,"side":28,"outputs":4,"layers":[
        {"op":"conv","kernel":3,"stride":1,"pad":1,"bias":[0],"weights":vec![0;9]},
        {"op":"relu"},{"op":"avg"},{"op":"dense","bias":[0,0,0,0],"weights":vec![0;14*14*4]}
    ]});
    let valid = |n: &Value| horizontal::check("ball.json", n.to_string().as_bytes()).is_ok();
    assert!(valid(&network));
    network["layers"][0]["stride"] = json!(2);
    assert!(!valid(&network));
    network["layers"][0]["stride"] = json!(0);
    assert!(!valid(&network));
}
#[test]
fn shared_upgrade_rollback_and_iron_export() -> Result<()> {
    let (tmp, mut env, pack) = setup()?;
    let shared = pack.join("SharedImpact.json");
    let staged = tmp.0.join("App/Experimental/SharedImpact.json");
    env.insert("DIMPLE_SHARED_IMPACT".into(), shared.clone());
    for version in [1, 2, 1] {
        fs::write(&shared, model(version).to_string())?;
        stage(&env)?;
        assert_eq!(fs::read(&staged)?, fs::read(&shared)?);
    }
    let original = fs::read(&staged)?;
    for (version, d, c) in [(2, 1, 2), (2, 2, 1), (1, 2, 2), (3, 2, 2)] {
        let mut v = json!({"delivery":model(d)["delivery"],"correction":model(c)["correction"]});
        v["modelID"] = json!(schema::fingerprint(&v));
        v["version"] = json!(version);
        fs::write(&shared, v.to_string())?;
        assert!(stage(&env)
            .unwrap_err()
            .to_string()
            .contains("SharedImpact.json"));
        assert_eq!(fs::read(&staged)?, original);
    }
    env.remove("DIMPLE_SHARED_IMPACT");
    let iron = pack.join("IronCalibration.json");
    let mut v = json!({"version":1,"samples":vec![json!([3,6,-4,3,17,null,null]);12]});
    v["modelID"] = json!(schema::fingerprint(&v));
    fs::write(&iron, v.to_string())?;
    env.insert("DIMPLE_IRON_CALIBRATION".into(), iron.clone());
    stage(&env)?;
    assert!(!staged.exists());
    assert_eq!(
        fs::read(tmp.0.join("App/Experimental/IronCalibration.json"))?,
        fs::read(&iron)?
    );
    v["samples"][0][0] = json!(80);
    fs::write(&iron, v.to_string())?;
    assert!(stage(&env).is_err());
    Ok(())
}
#[test]
fn legacy_foam_trail_and_study_explicit_opt_in() -> Result<()> {
    let (tmp, mut env, pack) = setup()?;
    let app = tmp.0.join("App");
    let target = app.join("Experimental");
    fs::create_dir_all(&target)?;
    fs::create_dir_all(app.join("Fixtures"))?;
    for name in [
        "Experimental/Fusion.json",
        "Fixtures/FoamModel.json",
        "Fixtures/FoamExtended.json",
    ] {
        fs::write(app.join(name), "stale")?;
    }
    let profile = json!([0.21, 0.18, 0.1, 1.6, 3.0]);
    fs::write(
        tmp.0.join("Fixtures/FoamModel.json"),
        json!({"coefficients":profile,"layers":["retired"]}).to_string(),
    )?;
    let r = json!({"vector":true,"columns":[0,3],"center":[0,0],"scale":[1,1],"bias":vec![0;8],"weights":vec![[0,1];8]});
    let f = json!({"simple":r,"motion":r,"use":vec![false;8],"speedScale":1.});
    let fit = pack.join("TrailFit.json");
    let mut v = json!({"version":2,"driver":f,"iron":f});
    fs::write(&fit, v.to_string())?;
    env.insert("TRAIL_FIT".into(), fit.clone());
    stage(&env)?;
    assert_eq!(fs::read_dir(app.join("Fixtures"))?.count(), 1);
    assert_eq!(
        data::load(&app.join("Fixtures/FlightProfile.json"))?,
        profile
    );
    assert_eq!(fs::read(target.join("TrailFit.json"))?, fs::read(&fit)?);
    env.remove("TRAIL_FIT");
    stage(&env)?;
    assert!(!target.join("TrailFit.json").exists());
    env.insert("TRAIL_FIT".into(), pack.join("Missing.json"));
    assert!(stage(&env).is_err());
    env.insert("TRAIL_FIT".into(), fit.clone());
    fs::write(&fit, r#"{"version":2}"#)?;
    assert!(stage(&env).is_err());
    v["version"] = json!(1);
    fs::write(&fit, v.to_string())?;
    assert!(stage(&env).is_err());
    v["version"] = json!(2);
    v["driver"]["simple"]["columns"] = json!([0, 0]);
    fs::write(fit, v.to_string())?;
    assert!(stage(&env).is_err());
    env.remove("TRAIL_FIT");
    for name in STUDY.into_iter().chain(["dense.pt", "private.csv"]) {
        fs::write(pack.join(name), name)?;
    }
    env.insert("CLUB_MODEL_DIR".into(), pack.clone());
    env.insert("DIMPLE_STUDY_DIR".into(), pack.clone());
    env.insert("DIMPLE_STUDY".into(), "YES".into());
    assert!(stage(&env).is_err());
    env.insert("SWINGSCOPE_EXPERIMENTS".into(), "NO".into());
    assert!(stage(&env).is_err());
    env.insert("SWINGSCOPE_EXPERIMENTS".into(), "YES".into());
    stage(&env)?;
    assert_eq!(fs::read_dir(&target)?.count(), 7);
    for name in STUDY.into_iter().chain(["Delivery.bin"]) {
        assert_eq!(fs::read(target.join(name))?, fs::read(pack.join(name))?);
    }
    env.insert("DIMPLE_STUDY".into(), "NO".into());
    stage(&env)?;
    assert_eq!(fs::read_dir(&target)?.count(), 1);
    assert!(target.join("Delivery.bin").is_file());
    fs::remove_file(pack.join("StudyFlight.json"))?;
    env.insert("DIMPLE_STUDY".into(), "YES".into());
    assert!(stage(&env).is_err());
    assert_eq!(fs::read_dir(&target)?.count(), 1);
    assert!(target.join("Delivery.bin").is_file());
    Ok(())
}
#[test]
fn portrait_heads_and_private_metadata() -> Result<()> {
    let (tmp, mut env, pack) = setup()?;
    for name in PORTRAIT
        .into_iter()
        .chain(["PortraitShadow.bin", "ClubDelivery.json"])
    {
        fs::write(pack.join(name), name)?;
    }
    env.insert("PORTRAIT_MODEL_DIR".into(), pack.clone());
    let head = json!({"version":1,"mean":vec![0;8],"scale":vec![1;8],"weights":vec![0;8],"bias":0});
    let good = json!({"crop":head,"fusion":head});
    let path = pack.join("BehindVideo.json");
    let portrait = tmp.0.join("App/Portrait");
    let staged = portrait.join("BehindVideo.json");
    for (head, key, bad) in [
        ("crop", "version", json!(2)),
        ("crop", "scale", json!(vec![0; 8])),
        ("fusion", "bias", json!(null)),
        ("fusion", "weights", json!([1])),
    ] {
        let mut v = good.clone();
        v[head][key] = bad;
        fs::write(&path, v.to_string())?;
        assert!(stage(&env).is_err());
        assert!(!staged.exists());
    }
    for v in [
        json!({"crop":head}),
        json!({"crop":head,"fusion":head,"training":["private"]}),
    ] {
        fs::write(&path, v.to_string())?;
        assert!(stage(&env).is_err());
    }
    fs::write(&path, good.to_string())?;
    stage(&env)?;
    assert_eq!(fs::read(&staged)?, fs::read(path)?);
    assert!(!portrait.join("PortraitShadow.bin").exists());
    fs::write(pack.join("PortraitZone.bin"), "zone")?;
    stage(&env)?;
    assert!(portrait.join("PortraitShadow.bin").exists());
    assert!(portrait.join("ClubDelivery.json").exists());
    Ok(())
}

#[test]
fn historical_stage_script_rejects_app_builds_before_running_cargo() -> Result<()> {
    use std::process::Command;
    let script =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/archived-stage-fixtures.sh");
    assert!(Command::new("bash")
        .arg("-n")
        .arg(&script)
        .status()?
        .success());
    let (tmp, env, _) = setup()?;
    for key in ["PLATFORM_NAME", "XCODE_PRODUCT_BUILD_VERSION", "project"] {
        let mut runner = Command::new("bash");
        runner.arg(&script).env_clear().envs(&env);
        if key == "project" {
            fs::create_dir(tmp.0.join("SwingScope.xcodeproj"))?;
        } else {
            runner.env(key, "1");
        }
        let result = runner.output()?;
        assert!(!result.status.success());
        assert!(String::from_utf8_lossy(&result.stderr).contains("cannot be used for an app build"));
        assert!(!tmp.0.join("App").exists());
    }
    Ok(())
}

#[test]
fn legacy_standalone_delivery_never_installs_private_checkpoints() -> Result<()> {
    let (tmp, mut env, pack) = setup()?;
    let fixtures = tmp.0.join("Fixtures");
    let target = tmp.0.join("App/Experimental");
    let bundle = tmp.0.join("App/Fixtures");
    fs::create_dir_all(&target)?;
    fs::create_dir_all(&bundle)?;
    for name in ["Fusion.json", "tcn.pt"] {
        fs::write(pack.join(name), name)?;
    }
    fs::write(target.join("Fusion.json"), "stale")?;
    for name in ["FoamModel.json", "FoamExtended.json"] {
        fs::write(bundle.join(name), "stale")?;
    }
    let profile = json!([0.21, 0.18, 0.10, 1.6, 3.]);
    let old = fixtures.join("FoamModel.json");
    fs::write(
        &old,
        json!({"coefficients":profile,"layers":["retired"]}).to_string(),
    )?;
    env.insert("CLUB_MODEL_DIR".into(), pack.clone());
    env.insert("SWINGSCOPE_EXPERIMENTS".into(), "YES".into());
    stage(&env)?;
    assert_eq!(fs::read_dir(&bundle)?.count(), 1);
    assert_eq!(data::load(&bundle.join("FlightProfile.json"))?, profile);
    fs::remove_file(old)?;
    fs::remove_file(pack.join("Fusion.json"))?;
    stage(&env)?;
    assert_eq!(fs::read_dir(&target)?.count(), 1);
    assert_eq!(
        fs::read(target.join("Delivery.bin"))?,
        fs::read(pack.join("Delivery.bin"))?
    );
    env.insert("SWINGSCOPE_EXPERIMENTS".into(), "NO".into());
    stage(&env)?;
    assert_eq!(fs::read_dir(&bundle)?.count(), 0);
    assert_eq!(fs::read_dir(&target)?.count(), 0);
    let unapproved = fixtures.join("experiment.pt");
    fs::write(&unapproved, b"unapproved")?;
    assert!(stage(&env).is_err());
    fs::remove_file(unapproved)?;
    fs::remove_file(pack.join("Delivery.bin"))?;
    env.insert("SWINGSCOPE_EXPERIMENTS".into(), "YES".into());
    assert!(stage(&env).is_err());
    assert_eq!(fs::read_dir(&target)?.count(), 0);
    Ok(())
}

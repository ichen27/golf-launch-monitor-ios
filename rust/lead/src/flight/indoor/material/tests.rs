use super::*;
pub(super) fn driver_record(row: usize) -> Value {
    json!({"shot":row,"source":1,"row":row,"reason":null,"club":"Driver",
        "launch":{"speed":130,"loft":14,"direction":2,"spin":3000,"axis":1},
        "delivery":{"club":"Driver","clubSpeed":92,"attack":2,"path":0,"face":0,"dynamicLoft":14,"side":13,"height":-2},
        "target":{"forward":195,"right":8,"peak":24,"hang":5.7,"descent":34},"total":null})
}
#[test]
fn subframe_contacts_and_incoming_section() -> Result<()> {
    let mut shot = json!({"positions_m":[[0,0,0],[1,2,3],[2,3,4]],"events":[{"time":0.5/240.,"position":[2,1,3]}],"summary":{"restS":1.5/240.}});
    let origin = V::new(0.2, -1., 0.1);
    let samples = keys(&shot, origin)?;
    assert_eq!(
        samples.iter().map(|k| k.0).collect::<Vec<_>>(),
        [324., 324.5, 325., 325.5]
    );
    assert_eq!(samples[0].1, origin);
    assert_eq!(samples[1].1, V::new(2.2, -2., 3.1));
    assert_eq!(samples[3].1, V::new(2.2, -4., 4.1));
    shot["summary"]["restS"] = json!(2.5 / 240.);
    assert!(keys(&shot, origin).is_err());
    for y in [-1, 0, 1] {
        let shot = json!({"positions_m":[[0,0,0],[1,0.2,1],[2,y,0.3]],"events":[{"kind":"ground","time":1.5/240.,"position":[1.5,0.3,0],"incoming":[5,1,-2]}]});
        let x = [0., 1., 2., 3.5];
        assert!(terrain::flight_line(&shot, &x)?
            .into_iter()
            .zip(x)
            .all(|(y, x)| (y - x / 5.).abs() < 1e-14))
    }
    Ok(())
}
#[test]
fn edge_is_not_rest() {
    let mut shot = json!({"positions_m":[[0,0,0],[1,0,0],[2,0,0]],"events":[{"time":1./240.,"position":[1,0,0]},{"time":1.6/240.}],"summary":{"hangS":1./240.,"restS":2./240.,"totalM":2}});
    assert!(terrain::at_edge(&mut shot, 0.9).is_err());
    terrain::at_edge(&mut shot, 1.8).unwrap();
    assert_eq!(shot["events"].as_array().unwrap().len(), 1);
    assert!(shot["summary"]["restS"].is_null() && shot["summary"]["totalM"].is_null());
    assert_eq!(keys(&shot, V::ZERO).unwrap().last().unwrap().0, 325.);
}
#[test]
fn private_calibration_and_tee_scope() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let path = temp.path().join("profile.json");
    fs::write(&path, r#"{"a":{"one":1,"one":2}}"#)?;
    assert!(read_calibration(&path).is_err());
    let raw = r#"{"impact":{"wood":{}},"tee":{}}"#;
    fs::write(&path, raw)?;
    let mut req = json!({"ball":"golf"});
    assert_eq!(calibration(&mut req, None, None)?["kind"], "engine-default");
    assert!(calibration(&mut req, Some(&path), Some(&path)).is_err());
    assert!(calibration(&mut json!({"ball":"foam"}), Some(&path), None).is_err());
    let source = calibration(&mut req, None, Some(&path))?;
    assert_eq!(source["sha256"], hash(raw.as_bytes()));
    let mut props = json!({"ground":{"material":{"teeResponse":{}}},"club":{}});
    let selected = provenance(&req, source.clone(), &props, &Value::Null)?;
    assert_eq!(
        selected["study_source"]["requested_stages"],
        json!(["impact", "tee"])
    );
    assert_eq!(selected["study_source"]["stages"], json!(["tee"]));
    assert_eq!(selected["aero_source"]["kind"], "engine-default");
    assert_eq!(selected["study_source"]["tee_substitution"], true);
    props["club"]["rotation"] = json!({});
    assert_eq!(
        provenance(&req, source.clone(), &props, &Value::Null)?["study_source"]["stages"],
        json!(["impact", "tee"])
    );
    req["golfStudy"]["ballProperties"] = json!({"radiusM":0.0214});
    props["ball"] = json!({"radiusM":0.021335,"material":{}});
    assert!(provenance(&req, source, &props, &Value::Null).is_err());
    Ok(())
}
fn setup(id: &str) -> Value {
    json!({"id":id,"club":"Driver","headId":id,"head":{},"ballId":"ball","ball":{"radiusM":0.021335},"shaftId":"shaft","evidence":{"head":"illustrative","face":"illustrative","shaft":"illustrative","ball":"illustrative"}})
}
#[test]
fn equipment_map_is_unique_and_preimpact_only() -> Result<()> {
    use equipment::{assign, registry};
    let temp = tempfile::tempdir()?;
    let map = temp.path().join("map.csv");
    let row = json!({"source":1,"row":1,"club":"Driver","delivery":{"club":"Driver"},"launch":{"speed":127.}});
    let rows = [row.clone()];
    let study = json!({"setups":[setup("a"),setup("b")]});
    let setups = registry(&study)?.unwrap();
    assert!(registry(&json!({"setups":[setup("a"),setup("a")]})).is_err());
    assert!(registry(&json!({"setups":[]})).is_err());
    assert!(assign(&rows, Some(&setups), None, false).is_err());
    assert!(assign(&rows, None, Some(&map), false).is_err());
    let header = "source,row,setup_id,normal_rad_s,toe_rad_s,up_rad_s";
    fs::write(&map, format!("{header}\n1,1,b,0,-12,35\n"))?;
    let (out, digest) = assign(&rows, Some(&setups), Some(&map), false)?;
    assert_eq!(digest.unwrap(), hash(&fs::read(&map)?));
    assert_eq!(out[0]["setupId"], "b");
    assert_eq!(out[0]["delivery"]["headOmegaRadS"], json!([0., -12., 35.]));
    assert_eq!(row, rows[0]);
    let req = json!({"golfStudy":study,"delivery":row["delivery"],"setupId":"b"});
    let props = json!({"ball":{"radiusM":0.021335,"material":{}},"club":{"rotation":{}}});
    assert!(provenance(&req, json!({}), &props, &json!("a")).is_err());
    assert!(provenance(&req, json!({}), &props, &json!("z")).is_err());
    let info = provenance(&req, json!({}), &props, &json!("b"))?;
    assert_eq!(info["study_source"]["equipment"]["id"], "b");
    assert_eq!(
        info["study_source"]["stages"],
        json!(["impact", "ballProperties"])
    );
    for entry in [
        "0,1,b,,,",
        "1,1,b,0,,0",
        "1,1,b,501,0,0",
        "1,1,b,NaN,0,0",
        "1,1,b,,,\n1,1,a,,,",
        "2,1,a,,,",
        "1,1,c,,,",
    ] {
        fs::write(&map, format!("{header}\n{entry}\n"))?;
        assert!(
            assign(&rows, Some(&setups), Some(&map), false).is_err(),
            "{entry}"
        );
    }
    fs::write(&map, "source,row,setup_id,ball_speed\n1,1,a,90\n")?;
    assert!(assign(&rows, Some(&setups), Some(&map), false).is_err());
    Ok(())
}

#[test]
fn flat_scene_verifies_native_clock_ball_size_positions_and_subframes() -> Result<()> {
    let src = r#"#usda 1.0
(
    framesPerSecond = 240
    timeCodesPerSecond = 240
)
def Xform "World"
{
    def Sphere "ShotBall"
    {
        double radius = 0.021335
        float3[] extent = [(-0.021335, -0.021335, -0.021335), (0.021335, 0.021335, 0.021335)]
        double3 xformOp:translate.timeSamples = {
            0: (0, 0, 0),
            324.5: (1, -2, 3),
        }
    }
}
"#;
    let track = [(0., V::ZERO), (324.5, V::new(1., -2., 3.))];
    scene::verify_layer(src, &track, R)?;
    for (before, after) in [
        ("324.5:", "324.4:"),
        ("240", "60"),
        ("-2, 3", "-2, 3.1"),
        ("radius = 0.021335", "radius = 0.0214"),
        ("(-0.021335", "(-0.02"),
    ] {
        assert!(scene::verify_layer(&src.replace(before, after), &track, R).is_err());
    }
    let tmp = tempfile::tempdir()?;
    assert!(destination(&tmp.path().join("in-place"), tmp.path()).is_err());
    Ok(())
}

#[test]
#[ignore = "requires native OpenUSD composition with usdcat"]
fn composed_scene_detects_edited_timing_or_positions() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let base = tmp.path().join("base.usda");
    fs::write(&base,"#usda 1.0\ndef Xform \"World\" {\n    def Sphere \"ShotBall\" {\n        uniform token[] xformOpOrder = [\"xformOp:translate\"]\n    }\n}\n")?;
    let shot = json!({"positions_m":[[0,0,0],[1,2,3],[2,3,4]],"events":[{"time":0.5/240.,"position":[2,1,3]}],"summary":{"restS":1.5/240.},"properties":{"ball":{"radiusM":R}}});
    let path = tmp.path().join("motion.usda");
    assert_eq!(
        scene::overlay(&base, &path, V::ZERO, &shot, false, &json!({}))?,
        5
    );
    let mut track = keys(&shot, V::ZERO)?;
    track.insert(0, (0., V::ZERO));
    let orig = fs::read_to_string(&path)?;
    for bad in ["325.1: (1, -2, 3)", "325: (1, -2, 3.1)"] {
        fs::write(&path, orig.replace("325: (1, -2, 3)", bad))?;
        assert!(scene::verify(&path, &track, R).is_err());
    }
    assert!(destination(&tmp.path().join("in-place"), tmp.path()).is_err());
    Ok(())
}

#[test]
#[ignore = "needs LEAD_PACKAGE, ARC_MATERIAL_CHECKOUT, native OpenUSD and Node"]
fn detached_iron_materials_cover_all_sites_and_outdoor_only_overrides() -> Result<()> {
    let release = PathBuf::from(std::env::var("LEAD_PACKAGE")?).join("Release");
    let arc = PathBuf::from(std::env::var("ARC_MATERIAL_CHECKOUT")?);
    let receipt = preflight(&release)?;
    let temp = tempfile::tempdir()?;
    for ball in ["golf", "foam"] {
        let dest = temp.path().join(ball);
        let report = export(
            &release,
            &arc,
            &dest,
            &Profile {
                ball,
                ..Default::default()
            },
        )?;
        assert_eq!(report["engine"], "arc-lab/materials-v2");
        assert_eq!(report["source"], receipt);
        for name in VENUES {
            let row = &report["venues"][name];
            assert!(row["verified_keys"].as_u64().unwrap() > 2);
            assert_eq!(
                row["events"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|e| e["kind"] == "barrier"),
                matches!(name, "Home" | "Bay")
            );
            let src = usdcat(&dest.join(format!("{name}.usda")), Some("/World/ShotBall"))?;
            assert!(src.contains("dimple:physics") && src.contains("arc-lab/materials-v2"));
        }
    }
    let tee = json!({"restitution":0.45,"ratePerMps":0.03,"rollLossPerMps":0.04,"friction":0.4,"tangentialRestitution":0.1,"slipLossPerMps":0.01,"pitchPerMps":0.01});
    let wood = json!({"depthM":0.03,"centerToeM":0,"centerUpM":0,"inertiaKgM2":[0.0003,0.00034,0.00048],"stiffnessNPerM":1e7});
    let ball = json!({"massKg":0.0457,"radiusM":0.0214,"inertiaFactor":0.4,"friction":0.44,"stiffnessNPerM":2e6,"restitution":0.88,"ratePerMps":0.003});
    for (label, v) in [
        ("tee", json!({"impact":{"wood":wood},"tee":tee})),
        ("ballProperties", json!({"ballProperties":ball})),
    ] {
        let path = temp.path().join(format!("{label}.json"));
        write(&path, &v)?;
        let dest = temp.path().join(label);
        let report = export(
            &release,
            &arc,
            &dest,
            &Profile {
                study: Some(&path),
                ..Default::default()
            },
        )?;
        assert_eq!(report["study_source"]["stages"], json!([label]));
        assert_eq!(report["venues"].as_object().unwrap().len(), 2);
        assert!(!dest.join("Home.usda").exists());
        assert_eq!(report["study_source"]["tee_substitution"], label == "tee");
    }
    assert_eq!(preflight(&release)?, receipt);
    Ok(())
}

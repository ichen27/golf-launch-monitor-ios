use super::*;
use crate::venue::{omni_stage::tests::sample, temporal::plan::rig};
fn shot(study: Study) -> Value {
    json!({"id":"000000000000000000000fff","tee_mm":35,"ball":"yellow","light":0.83,"frames":vec![sample();study.frames()],"miss_offset":-0.13,"cameras":rig(49)})
}
fn tile(value: u8) -> Vec<u8> {
    [value, 19, 180].repeat(SIDE * SIDE)
}
#[test]
fn practice_reorders_render_passes_but_retains_anonymous_bank_shape() -> Result<()> {
    let mut plan = shot(Study::Tee);
    plan["frames"][6]["ball"][0] = json!(0.26);
    let s = sequence(&plan, Study::Tee, true)?;
    assert_eq!(s.slots, (7..14).chain(0..7).collect::<Vec<_>>());
    assert_eq!(s.poses[6].1["ball"], plan["frames"][0]["ball"]);
    assert_ne!(s.poses[6].1["head"], plan["frames"][6]["head"]);
    assert_eq!(s.poses[13].1["ball"], plan["frames"][6]["ball"]);
    let panel = consume(&s, Study::Tee, |v, k| Ok(tile((10 * k + v) as u8)))?;
    assert_eq!(panel.len(), 2 * 7 * 3 * SIZE);
    assert_eq!(panel[2 * SIZE], 82);
    assert_eq!(panel[7 * 3 * SIZE], 10);
    plan["tee_mm"] = json!(19);
    assert!(sequence(&plan, Study::Tee, false).is_err());
    Ok(())
}
#[test]
fn hold_back_repeated_observations_and_reject_stale_or_blank_products() -> Result<()> {
    let data = shot(Study::Chronological);
    let s = sequence(&data, Study::Chronological, true)?;
    assert_eq!(s.slots.len(), 30);
    assert_eq!(
        s.slots
            .windows(2)
            .filter(|w| w[0] == w[1])
            .map(|w| w[0])
            .collect::<Vec<_>>(),
        vec![1, 4, 18]
    );
    let got = consume(&s, Study::Chronological, |v, k| Ok(tile((k + v) as u8)))?;
    assert_eq!(got.len(), 27 * 3 * SIZE);
    assert_eq!(got[3 * SIZE], 2);
    assert!(consume(&s, Study::Chronological, |_, k| Ok(tile(if k == 3 {
        70
    } else {
        0
    })))
    .is_err());
    assert!(consume(&s, Study::Chronological, |_, _| Ok(vec![42; SIZE])).is_err());
    assert!(consume(&s, Study::Chronological, |_, _| Ok(vec![48; SIZE - 1])).is_err());
    assert_eq!(
        sequence(&data, Study::Chronological, false)?.slots.len(),
        27
    );
    Ok(())
}
#[test]
fn path_tracing_requests_and_composed_camera_motion_stay_local() -> dimple_ios_tools::Result<()> {
    let mut data = shot(Study::Chronological);
    data["tee_mm"] = json!(0);
    data["frames"][0]["ball"][2] = json!(RADIUS);
    data["target"] = json!(982334);
    let s = sequence(&data, Study::Chronological, true)?;
    let plan = json!({"scene":{"lighting":"sun"},"club":"Driver"});
    let src = overlay(&plan, &data, &s.poses)?;
    for field in [
        text(&data["id"])?,
        "982334",
        "split",
        "delivery",
        "target",
        "kind",
        "practice",
        "miss_offset",
    ] {
        assert!(!src.contains(field));
    }
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("private test");
    fs::create_dir(&dir)?;
    let base = crate::venue::omni_stage::tests::scene();
    write(&tmp.path().join("base.usda"), &build_stage(&base)?)?;
    write(&dir.join("scene.usda"), &src)?;
    let mut layers = vec![src];
    if crate::venue::omni_stage::tests::has_usd() {
        layers.push(crate::pilot::tool::usdcat(
            &dir.join("scene.usda"),
            Some("/World/Tee,/World/Head,/World/lead,/World/behind,/World/trail"),
        )?);
    }
    for v in VIEWS {
        let req = request(&dir, v, s.slots.len(), 4)?;
        assert!(req["usd_file"]
            .as_str()
            .unwrap()
            .ends_with("private%20test/scene.usda"));
        assert_eq!(req["render_settings"]["camera"], format!("/World/{v}"));
        assert_eq!(req["render_settings"]["end_frame"], 30);
        assert_eq!(req["render_settings"]["ptmb_fsc"], 0.);
    }
    for layer in layers {
        for v in VIEWS {
            assert!(layer.contains(&format!("def Camera \"{v}\"")));
        }
        assert!(layer.contains("token visibility = \"invisible\""));
        assert!(layer.contains("xformOp:transform.timeSamples"));
    }
    Ok(())
}
#[test]
fn original_club_panels_preserve_all_visible_clearances() -> dimple_ios_tools::Result<()> {
    for (env, study) in [
        ("LEAD_TEMPORAL", Study::Chronological),
        ("LEAD_TEE", Study::Tee),
    ] {
        let Some(root) = std::env::var_os(env) else {
            continue;
        };
        let mut ids = BTreeSet::new();
        for i in 0..39 {
            let data = load(&Path::new(&root).join(format!("plans/club{i:02}.json")))?;
            for id in validate(&data, study)? {
                assert!(ids.insert(id))
            }
        }
        assert_eq!(ids.len(), 39 * study.panel());
        eprintln!(
            "checked all {} archived {study:?} shots in three cameras",
            ids.len()
        );
    }
    Ok(())
}

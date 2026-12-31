use super::*;
use crate::{npz::Writer, venue::Stage};

#[test]
fn fractional_contact_inside_exposure() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let anchor = V::new(0.2, -0.8, 0.021335);
    let mut points = vec![anchor.to_array(); 500];
    points[325] = (anchor + V::new(1., -0.1, 0.3)).to_array();
    points[326..].fill((anchor + V::new(0.9, -0.11, 0.31)).to_array());
    let hit = anchor + V::new(1.05, -0.1, 0.3);
    let data =
        json!({"contacts":[{"tick":325.2,"position_m":hit.to_array()}],"positions_m":points});
    write(&tmp.path().join("iron_a-Bay.json"), &data)?;
    let motion = Motion::open(tmp.path(), "Bay", "iron_a", anchor)?;
    assert_eq!(motion.room, Some(data));
    assert!((motion.contact.unwrap() - 1.2).abs() < 1e-10);
    assert!(motion.at(325.2).abs_diff_eq(hit, 1e-10));
    assert!(motion
        .at(325.6)
        .abs_diff_eq(anchor + V::new(0.975, -0.105, 0.305), 1e-10));
    for id in IDS {
        let levels = VENUES.map(|v| lighting(id, v).unwrap());
        assert_eq!(
            levels.into_iter().collect::<BTreeSet<_>>(),
            BTreeSet::from(["day", "dim", "dark"])
        );
    }
    Ok(())
}

fn clip() -> Value {
    let mut centers = vec![REST.to_array(); 27];
    for (i, p) in centers.iter_mut().enumerate().skip(3) {
        p[0] = i as f64 * 0.1;
    }
    json!({"id":"iron_a","club":"7i","venue":"Bay","view":"trail","light":"day","file":"Bay-iron_a-trail.npz","sha256":"unknown",
        "camera":{"width":960,"height":540,"eye":[-2,0,0.5],"matrix":[[0,1,0],[0,0,1],[1,0,0]],"focal":700},
        "centers_m":centers,"first_contact_tick":2.11})
}
#[test]
fn reject_guides_tampering_and_partial_exposure() -> Result<()> {
    let c = clip();
    validate(&c)?;
    for (k, v) in [
        ("guide", json!(true)),
        ("file", json!("../Review.mp4")),
        ("club", json!("PW")),
        ("id", json!("original")),
        ("first_contact_tick", json!(0)),
    ] {
        let mut bad = c.clone();
        bad[k] = v;
        assert!(validate(&bad).is_err());
    }
    let cam = Camera::read(&c["camera"])?;
    let mut offers = Vec::new();
    for tick in 1..4 {
        let p = cam.project(point(&c["centers_m"][tick + 2])?);
        for i in 0..9 {
            offers.push((
                tick,
                optics::Proposal {
                    pixel: p.pixel + super::super::P::X * 50. * i as f64,
                    diameter: 2. * p.radius,
                    features: [tick as f64; 17],
                },
            ));
        }
    }
    let rows = label(&c, &cam, offers)?;
    assert_eq!(rows.len(), 5);
    assert_eq!(rows.iter().filter(|r| r.1.is_some()).count(), 1);
    assert!(rows.iter().all(|r| r.0[0] == 1.));
    Ok(())
}
#[test]
fn raw_frames_are_single_array_native_and_consecutive() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut c = clip();
    let p = tmp.path().join(string(&c["file"])?);
    for extra in [true, false] {
        let mut out = Writer::create(&p)?;
        out.bytes("frames", &[27, 3, 4], &[0; 27 * 3 * 4])?;
        if extra {
            out.bytes("overlay", &[1], &[0])?;
        }
        out.finish()?;
        c["sha256"] = json!(digest(&p)?);
        assert!(frames(tmp.path(), &c).is_err());
        fs::remove_file(&p)?;
    }
    let mut pixels = vec![0; 27 * NPIXELS];
    for (i, f) in pixels.as_chunks_mut::<NPIXELS>().0.iter_mut().enumerate() {
        f.fill(i as u8);
    }
    for valid in [true, false] {
        if !valid {
            pixels[15 * NPIXELS..16 * NPIXELS].fill(14);
        }
        let mut out = Writer::create(&p)?;
        out.bytes("frames", &[27, 540, 960], &pixels)?;
        out.finish()?;
        c["sha256"] = json!(digest(&p)?);
        assert_eq!(frames(tmp.path(), &c).is_ok(), valid);
        fs::remove_file(&p)?;
    }
    fs::write(&p, b"substitution")?;
    assert!(frames(tmp.path(), &c).is_err());
    Ok(())
}
#[test]
fn matching_attempt_count_does_not_prove_pairing() -> Result<()> {
    let input = || report::Panel {
        rows: vec![json!({"id":1,"view":"trail","luma_sha256":"a"})],
        score: json!({"matches":"m","centers":"c","attempts":1,"unfilmed":0}),
        details: vec![
            json!({"id":1,"view":"trail","result":"noFit","arm":"day","observations":0,"reviewed":0,"hits":0}),
        ],
    };
    let left = input();
    let mut right = input();
    assert_eq!(
        report::paired(&left, &right)?["all"]["common"][0]["attempts"],
        0
    );
    right.rows[0]["luma_sha256"] = json!("b");
    assert!(report::paired(&left, &right).is_err());
    let mut right = input();
    right.score["matches"] = json!("bad");
    assert!(report::paired(&left, &right).is_err());
    Ok(())
}
#[test]
#[ignore = "requires LEAD_PACKAGE and the original four-motion comparison"]
fn frozen_motion_training_pixels_and_field_pairing() -> Result<()> {
    let root = super::super::tests::expansion();
    let scene = root.join("Scene");
    let captures = load_renders(&scene, &report::manifests(&root)?)?;
    let report = report::summary(&root, &root.join("Baseline"), &captures)?;
    super::super::compare(&report, &read(&root.join("Report/summary.json"))?, "report");
    let (_, audit) = inventory(&captures, &root.join("Field/inventory.jsonl"))?;
    assert_eq!(audit["three_view_groups"], 16);
    for v in VENUES {
        let stage = Stage::open(&scene.join("Release"), v)?;
        for id in IDS {
            let mo = Motion::open(&scene.join("Variants"), v, id, stage.origin)?;
            for (folder, c) in captures
                .iter()
                .filter(|(_, c)| c["venue"] == v && c["id"] == id)
            {
                for (t, p) in optics::CLOCK.zip(list(&c["centers_m"])?) {
                    assert!(mo.center(t as f64 + 324.).abs_diff_eq(point(p)?, 1e-7));
                }
                assert_eq!(frames(folder, c)?.len(), 27 * NPIXELS);
            }
        }
    }
    Ok(())
}

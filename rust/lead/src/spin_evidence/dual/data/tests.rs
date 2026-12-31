use super::*;
use glam::DVec3 as V;

fn example() -> Value {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/engine-video/event.jsonl");
    read_events(&path).unwrap().remove(0)
}

#[test]
fn foam_colors_span_hues_and_dark_and_bright_neutrals() {
    let (mut colors, mut ground, mut shade) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    let (mut dark, mut bright) = (false, false);
    for i in 0..128 {
        let a = foam_appearance(&i.to_string());
        assert_eq!(a, foam_appearance(&i.to_string()));
        let [r, g, b] = a.paint;
        let v = r.max(g).max(b);
        let lo = r.min(g).min(b);
        assert!(lo > 0. && v <= 1.);
        let d = v - lo;
        if d / v > 0.4 {
            let hue = if v == r {
                ((g - b) / d).rem_euclid(6.)
            } else if v == g {
                2. + (b - r) / d
            } else {
                4. + (r - g) / d
            };
            colors.insert(hue as u32);
        }
        dark |= d / v < 0.1 && v < 0.3;
        bright |= d / v < 0.1 && v > 0.85;
        ground.insert(a.surface_kind);
        shade.insert(a.shade_edge > 0.);
    }
    assert!(dark && bright);
    assert_eq!(colors, BTreeSet::from([0, 1, 2, 3, 4, 5]));
    assert_eq!(ground, BTreeSet::from([0, 2, 4, 5]));
    assert_eq!(shade.len(), 2);
}

#[test]
fn engine_interpolates_route_slope_and_clock() {
    let mut event = example();
    let t = event["path"][1][0].as_f64().unwrap();
    let swing = Swing::engine(&event, 41, 0., false).unwrap();
    let [x, y, z] = (swing.ball(t) - swing.origin).to_array();
    let launch = scene::shot(&event).unwrap();
    assert!((z.atan2(x.hypot(y)).to_degrees() - launch[1]).abs() < 0.1);
    assert!((V::new(x, y, z).length() / t / 0.44704 - launch[0]).abs() < 0.15);
    event["path"] = json!([[0, 0, 0, 0, 50], [0.02, 1, 0.15, 0.4, 49]]);
    event["config"] = json!({});
    let swing = Swing::engine(&event, 41, 0., false).unwrap();
    assert!(
        swing
            .pose(0.01)
            .ball
            .distance(swing.origin + V::new(0.5, 0.075, 0.2))
            < 1e-12
    );
    event["config"]["settings"] = json!({"grade":2,"crossGrade":-4});
    let swing = Swing::engine(&event, 41, 0., false).unwrap();
    assert!(
        swing
            .pose(0.01)
            .ball
            .distance(swing.origin + V::new(0.5, 0.075, 0.207))
            < 1e-12
    );
    let miss = Swing::engine(&event, 41, 0., true).unwrap();
    assert_eq!(miss.pose(0.01).ball, miss.origin);
    assert_eq!(miss.pose(0.01).turn, miss.pose(0.).turn);
    event["teeMM"] = json!(35);
    assert!(Swing::engine(&event, 41, 0., false).is_err());
    event["config"]["teeMM"] = json!(34);
    assert!(Swing::engine(&event, 41, 0.035, false).is_err());
}

#[test]
fn spin_sign_and_missed_shots() {
    for (tilt, p, target) in [(0, V::Z, -V::X), (90, V::X, V::Y)] {
        let mut e = example();
        e["launch"] = json!({"direction":0,"loft":0,"speed":120,"spin":3000,"axis":tilt});
        let s = Swing::engine(&e, 42, 0., false).unwrap();
        let turn = s.pose(0.005).turn * s.pose(0.).turn.transpose();
        assert!((turn * p).distance(target) < 1e-9);
    }
    for miss in [false, true] {
        let s = Swing::inferred(
            [120., 15., 4., 4000., -9.],
            crate::launch::Air::default(),
            miss,
            true,
        )
        .unwrap();
        assert_eq!(s.pose(-0.005).ball, s.origin);
        assert_eq!(s.pose(0.005).ball == s.origin, miss);
        assert!((s.pose(0.005).face.determinant() - 1.).abs() < 1e-12);
    }
}

#[test]
fn preflight_rejects_duplicate_ids_and_strikes_across_splits() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("events.jsonl");
    let mut a = example();
    let mut b = a.clone();
    b["id"] = json!("holdout");
    b["split"] = json!("test");
    let bad = |first: &Value, second: &Value| {
        fs::write(&path, format!("{first}\n{second}\n")).unwrap();
        assert!(read_events(&path).is_err());
    };
    bad(&a, &a);
    bad(&a, &b);
    b["delivery"]["face"] = json!(2.);
    a["family"] = json!("X");
    b["family"] = json!("X");
    bad(&a, &b);
    a["path"] = json!([[0, 0, 0, 0, 1], [0, 0, 0, 0, 2]]);
    fs::write(&path, a.to_string()).unwrap();
    assert!(read_events(&path).is_err());
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "requires macOS CGL and archived shaders"]
fn training_only_randomization_and_archive_isolation() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path();
    let plain = source.join("plain");
    let foam = source.join("foam");
    let mut event = example();
    for key in ["carry", "offline"] {
        event[key] = json!(0);
    }
    event["shape"] = json!("Straight");
    for split in ["train", "dev", "test"] {
        event["split"] = json!(split);
        event["family"] = json!(split);
        fs::write(source.join(format!("{split}.jsonl")), event.to_string()).unwrap();
    }
    for (root, colors) in [(&plain, false), (&foam, true)] {
        materialize(source, root, "portrait", 0, 1, 1, colors)?;
        assert!(materialize(source, root, "portrait", 0, 1, 1, !colors).is_err());
    }
    assert!(materialize(source, &foam, "horizontal", 0, 1, 1, true).is_err());
    for split in ["train", "dev", "test"] {
        event["family"] = json!(split);
        for miss in [false, true] {
            let key = identifiers(&event, miss)?;
            let meta = format!("portrait/inputs/{split}/{key}.json");
            let (m, a) = crate::portrait::read_window(&plain.join(&meta))?;
            let (n, b) = crate::portrait::read_window(&foam.join(&meta))?;
            assert_eq!(m, n);
            assert_eq!(a == b, split != "train");
            let truth = format!("portrait/answers/{split}/{key}.json");
            let mut t = super::super::session::read(&foam.join(&truth))?;
            if split == "train" {
                assert_eq!(
                    t.as_object_mut().unwrap().remove("foamAppearance"),
                    Some(json!(foam_appearance(&key)))
                );
            }
            assert_eq!(t, super::super::session::read(&plain.join(truth))?);
        }
    }
    Ok(())
}

use super::*;
use crate::venue::flight_study::optics::{Camera, REST};

const CLUBS: [&str; 13] = [
    "Driver", "3W", "5W", "4i", "5i", "6i", "7i", "8i", "9i", "PW", "GW", "SW", "LW",
];
fn family() -> Vec<Value> {
    let mut shots = Vec::new();
    for (i, club) in CLUBS.into_iter().enumerate() {
        let tee = match club {
            "Driver" => 0.020,
            "3W" => 0.014,
            "5W" => 0.016,
            "SW" => 0.009,
            "LW" => 0.012,
            _ => 0.,
        };
        for j in 0..4 {
            shots.push(json!({"club":club,"id":format!("s{i:02}_{j}"),"tee_m":tee,"venues":if i==0 {&VENUES[..2]} else {&VENUES[..]}}));
        }
    }
    shots
}

#[test]
fn complete_cycles_restart_and_exclude_rejected_indoor_trajectories() -> Result<()> {
    let rows = family();
    let mut seeds = BTreeSet::new();
    for venue in VENUES {
        let mut shots = BTreeSet::new();
        let mut timings = BTreeSet::new();
        let mut stationary = BTreeSet::new();
        for i in 0..if matches!(venue, "Bay" | "Home") {
            48
        } else {
            52
        } {
            let take = scenario::draw(venue, i, &rows)?;
            let spec = &take.spec;
            assert!(seeds.insert(take.seed));
            assert!(shots.insert(string(&spec["id"])?.to_owned()));
            if matches!(venue, "Bay" | "Home") {
                assert_ne!(spec["club"], "Driver");
            }
            stationary.insert(take.appearance.stationary);
            assert_eq!(take.appearance.outfit.is_some(), i >= 16);
            timings.insert((spec["light"].to_string(), spec["exposure_s"].to_string()));
            for view in VIEWS {
                let c = Camera::read(&take.cameras[view])?;
                let q = c.project(REST + V::Z * take.appearance.tee);
                assert!(
                    40. < q.pixel.x
                        && q.pixel.x < 919.
                        && 40. < q.pixel.y
                        && q.pixel.y < 499.
                        && q.radius > 0.
                );
            }
            let bins = take.bins()?;
            assert!((0..540)
                .all(|y| (bins.iter().map(|b| b.weights[y]).sum::<f32>() - 1.).abs() < 1e-6));
        }
        assert_eq!(timings.len(), 30);
        assert_eq!(stationary.len(), 2);
    }
    let prior = scenario("Range", 122, &rows)?;
    let _ = scenario("Bay", 23, &rows)?;
    assert_eq!(prior, scenario("Range", 122, &rows)?);
    assert!(scenario("Unknown", 0, &rows).is_err());
    assert!(scenario("Bay", usize::MAX, &rows).is_err());
    assert!(scenario("Home", 0, &[]).is_err());
    Ok(())
}

#[test]
fn seeded_sensor_uses_native_signed_tick_and_view_slot() {
    // The accumulator stores light, prior to the final square-root response.
    let uniform = vec![[100f32.powi(2); 3]; 4096];
    let draw = |view, tick| local::sensor_codes(&uniform, [31, view, tick, 722], 2., 0.03);
    assert_eq!(
        local::sensor_codes(&uniform, [0; 4], 0., 0.),
        vec![100; 4096]
    );
    let frame = draw(2, 0);
    let mean = frame.iter().map(|&p| p as f64).sum::<f64>() / 4096.;
    assert!((mean - 100.).abs() < 0.2);
    assert!(
        frame
            .iter()
            .map(|&p| (p as f64 - mean).powi(2))
            .sum::<f64>()
            / 4096.
            > 1.5f64.powi(2)
    );
    assert_eq!(frame, draw(2, 0));
    assert_ne!(frame, draw(2, 1));
    assert_ne!(frame, draw(1, 0));
}

#[test]
fn batch_bounds_and_explicit_capture_mode() {
    for flags in [
        "Bay",
        "Bay --groups 0 --prepare",
        "Home --size 0 --prepare",
        "Other --prepare",
        "Bay --start -1 --prepare",
        "Range --prepare --check-only",
    ] {
        let args = format!("missing out {flags}")
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        assert!(run(&args).unwrap_err().to_string().contains("usage:"));
    }
}

#[test]
#[ignore = "requires LEAD_PACKAGE, enrollment receipts and NativeSweep/data"]
fn every_archived_sweep_camera_and_flight_sample() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
    let (hash, plan) = checked(&root, false)?;
    let rows = list(&plan["shots"])?;
    let mut count = 0;
    let data = root.join("../data");
    let mut anchors = std::collections::BTreeMap::new();
    for venue in VENUES {
        anchors.insert(venue, Stage::open(&root.join("Release"), venue)?.origin);
    }
    for entry in fs::read_dir(&data)? {
        let dir = entry?.path();
        if !dir.is_dir() {
            continue;
        }
        let (venue, first) = dir
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .split_once('-')
            .unwrap();
        let start = first.parse::<usize>()?;
        let manifest = read(&dir.join("complete.json"))?;
        assert_eq!(manifest["expansion_sha256"], hash);
        assert_eq!(manifest["scene"], plan["scene"]);
        assert_eq!(manifest["schema"], SCHEMA);
        assert_eq!(manifest["probe"], false);
        let clips = list(&manifest["clips"])?;
        assert_eq!(clips.len(), 12);
        for (i, group) in clips.as_chunks::<3>().0.iter().enumerate() {
            let take = scenario::draw(venue, start + i, rows)?;
            let id = string(&take.spec["id"])?;
            let motion = Motion::sweep(
                &root.join("Variants"),
                venue,
                id,
                anchors[venue] + V::Z * take.appearance.tee,
            )?;
            let receipt = take.receipt(&plan["scene"], &motion, false)?;
            for (view, expected) in VIEWS.into_iter().zip(group) {
                let clip = take.clip(&receipt, view)?;
                let msg = format!("{} {view}", take.name()?);
                for (key, val) in clip.as_object().unwrap() {
                    match key.as_str() {
                        "camera" => {
                            let a = Camera::read(val)?;
                            let b = Camera::read(&expected[key])?;
                            assert!(
                                a.eye.abs_diff_eq(b.eye, 1e-13)
                                    && a.matrix.abs_diff_eq(b.matrix, 1e-13)
                                    && (a.focal - b.focal).abs() < 1e-12,
                                "{msg}"
                            );
                        }
                        "level" | "read_noise" | "shot_noise" => assert!(
                            (number(val)? - number(&expected[key])?).abs() <= 1e-14,
                            "{msg} {key}"
                        ),
                        "centers_m" => {
                            let p: Vec<[f64; 3]> = serde_json::from_value(val.clone())?;
                            let q: Vec<[f64; 3]> = serde_json::from_value(expected[key].clone())?;
                            assert_eq!(q.len(), 27);
                            for (j, (a, b)) in p.into_iter().zip(q).enumerate() {
                                assert!(
                                    V::from_array(a).abs_diff_eq(V::from_array(b), 1e-8),
                                    "{msg} {j} {a:?} {b:?}"
                                );
                            }
                        }
                        "sha256" => assert_eq!(string(&expected[key])?.len(), 64),
                        _ => assert_eq!(val, &expected[key], "{msg} {key}"),
                    }
                }
                count += 1;
            }
        }
    }
    assert_eq!(count, 2832);
    Ok(())
}

#[test]
fn actual_readout_row_in_world_space() -> Result<()> {
    let camera = Camera {
        eye: V::ZERO,
        matrix: glam::DMat3::IDENTITY,
        focal: 700.,
    };
    let xyz = (-2..25)
        .map(|i| V::new(0.06 * i as f64, 0.24 + 0.006 * i as f64, 2.))
        .collect::<Vec<_>>();
    let rolling = pack::targets(&camera, &xyz, 0.002)?;
    let reference = pack::targets(&camera, &xyz, 0.)?;
    for (&[x, y, r], &p) in rolling.iter().zip(&xyz) {
        let dt = 0.002 * 240. * ((y + 0.5) / 540. - 0.5);
        let target = camera.project(p + V::new(0.06, 0.006, 0.) * dt);
        assert!(
            (target.pixel.x - x).abs() < 1e-6
                && (target.pixel.y - y).abs() < 1e-6
                && (target.radius * 2. - r).abs() < 1e-6
        );
    }
    assert!((rolling[12][0] - reference[12][0]).abs() > 1.);
    assert!(pack::targets(&camera, &xyz, 0.1).is_err());
    Ok(())
}
#[test]
fn all_matches_and_a_bounded_negative_pool() -> Result<()> {
    let mut rng = crate::impact::contact::random::Rng::new(11);
    let mut candidates = vec![[1.; 25]; 13];
    candidates[0][..3].copy_from_slice(&[47., 52., 15.]);
    let rows = pack::examples(&candidates, Some([47., 52., 15.]), 3, 8, &mut rng)?;
    assert_eq!(rows.len(), 9);
    assert_eq!(rows[0][23..], [0., 0., 1.]);
    assert!(rows[1..].iter().all(|r| r[23..] == [0.; 3]));
    candidates[0][2] = 0.;
    assert!(pack::examples(&candidates, None, 3, 8, &mut rng).is_err());
    Ok(())
}

#[test]
#[ignore = "requires FLIGHT_DETECTOR Swift camera bridge"]
fn swift_component_order_and_precision() -> Result<()> {
    let binary = PathBuf::from(std::env::var_os("FLIGHT_DETECTOR").unwrap());
    let mut detector = native::Bridge::open(&binary, None)?;
    let mut seen = 0;
    for seed in crate::venue::flight_study::DETECTOR.take(20) {
        let Some(pair) = crate::venue::flight_study::optics::local_pair(seed, "trail", 5, "day")?
        else {
            continue;
        };
        let raw = components::Background::new(&pair.base, 80)?.proposals(&pair.frame)?;
        let response = detector.measure(
            &[pair.base, pair.frame].concat(),
            &[-0.008, 0.004],
            None,
            0.,
        )?;
        let expected: Vec<components::Candidate> = serde_json::from_value(response[0].clone())?;
        assert_eq!(raw.len(), expected.len(), "{seed}");
        for (a, b) in raw.iter().zip(expected) {
            assert!(
                a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-7),
                "{seed} {a:?} {b:?}"
            );
            seen += 1;
        }
    }
    assert!(seen > 40);
    detector.finish()
}

#[test]
#[ignore = "requires LEAD_PACKAGE, NativeSweep/raw, NativeSweep/data"]
fn reconstruct_all_available_raw_training_rows() -> Result<()> {
    let root = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap()).join("..");
    let temp = tempfile::tempdir()?;
    let mut n = 0;
    for venue in VENUES {
        let group = format!("{venue}-000000");
        let src = root.join("raw").join(&group).join("complete.json");
        let dst = temp.path().join(format!("{venue}.npz"));
        n += pack::pack(&src, &dst)?;
        let mut actual = crate::npz::Reader::open(&dst)?;
        let mut archived =
            crate::npz::Reader::open(&root.join("data").join(&group).join("rows.npz"))?;
        assert!(actual.keys_exact(&["schema", "manifest", "rows", "offsets"]));
        assert_eq!(actual.string("schema")?, pack::ROW_SCHEMA);
        assert_eq!(actual.string("manifest")?, archived.string("manifest")?);
        assert_eq!(actual.ints32("offsets")?, archived.ints32("offsets")?);
        let a = actual.rows_f32::<26>("rows")?;
        let b = archived.rows_f32::<26>("rows")?;
        assert_eq!(a.len(), b.len(), "{venue}");
        for (i, (x, y)) in a.iter().zip(b).enumerate() {
            assert!(
                x.iter().zip(y).all(|(l, r)| (l - r).abs() < 1e-6),
                "{venue} {i} {x:?} {y:?}"
            );
        }
    }
    assert!(n > 1000);
    Ok(())
}

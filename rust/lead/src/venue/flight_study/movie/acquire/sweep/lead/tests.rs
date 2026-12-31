use super::*;
use crate::venue::variants::{strike_heights, Tee, CLUBS};
#[test]
fn checked_batches_and_disjoint_seed_ranges() -> Result<()> {
    let [base, raised, high, driver] = check::BAG_OFFSETS.map(|(k, _)| k);
    assert_eq!(
        batches(raised, None, 10000, None, 2)?,
        [10000..10002, 10002..10004]
    );
    assert_eq!(batches(driver, None, 30000, Some(1), 1)?[0], 30000..30001);
    for indices in ["20387,20303", "[20387, 20303]"] {
        assert_eq!(
            batches(high, Some(indices), 0, None, 1)?,
            [20387..20388, 20303..20304]
        );
    }
    for bad in ["", "[]", "0,0", "5.0", "[true]", "-1", "10000", "[0,20000]"] {
        assert!(batches(base, Some(bad), 0, None, 1).is_err());
    }
    assert!(batches(base, Some("1,2"), 0, Some(2), 1).is_err());
    assert!(batches(high, None, 29999, Some(2), 1).is_err());
    assert!(batches("unknown", None, 0, None, 1).is_err());
    Ok(())
}
#[test]
fn restartable_balanced_cycles_and_dense_exposure_schedule() -> Result<()> {
    let mut rows = Vec::new();
    for (i, club) in CLUBS.iter().enumerate() {
        for k in 0..4 {
            let venues = if k == 0 && i == 0 {
                &VENUES[..2]
            } else {
                VENUES.as_slice()
            };
            rows.push(json!({"id":format!("s{i:02}_{k}"),"club":club,"tee_m":strike_heights(club,k,Tee::Original)?.0,"venues":venues}));
        }
    }
    let mut seeds = BTreeSet::new();
    for name in VENUES {
        let mut seen = BTreeSet::new();
        let n = rows
            .iter()
            .filter(|v| v["venues"].as_array().unwrap().iter().any(|k| k == name))
            .count();
        for i in 0..n {
            let setup = scenario(name, i, &rows, false)?;
            let mut dense = scenario(name, i, &rows, true)?;
            assert_eq!(scenario(name, i, &rows, false)?, setup);
            assert!(seeds.insert(setup["seed"].as_u64().unwrap()));
            assert!(seen.insert(string(&setup["id"])?.to_string()));
            let total = number(&dense["exposure_s"])? + number(&dense["readout_s"])?;
            assert!(total / number(&dense["shutter_samples"])? <= 0.00025 + 1e-10);
            dense["shutter_samples"] = setup["shutter_samples"].clone();
            assert_eq!(setup, dense);
            let [x, y, d] = ultrawide::rest(&setup)?;
            assert!(
                (240.0..=420.).contains(&x)
                    && (200.0..=365.).contains(&y)
                    && (7.0..=16.).contains(&d)
            );
        }
    }
    Ok(())
}
#[test]
fn reference_points_and_rolling_row_times() -> Result<()> {
    let table = face_table()?;
    for club in CLUBS {
        let p = crate::venue::point(&table[club])?;
        let expected = crate::video_club::assets::sweet_spot(club, false)?;
        assert!(p.abs_diff_eq(expected, 1e-9), "{club}");
    }
    let c = Camera::read(&camera(&mut Rng::new(44), 0.)?)?;
    for r in [0., 0.003, -0.003] {
        let path = |t: f64| Ok(REST + t * V::new(0.14, 0.005, 0.032));
        let (p, xy, mid) = at_row(&c, 2., r, path)?;
        assert!(p.abs_diff_eq(path(mid)?, 1e-10));
        assert!((mid - (2. + 240. * r * ((xy[1] + 0.5) / 540. - 0.5))).abs() < 1e-6);
    }
    let (_, p, _) = at_row(&c, 2., 0., |_| Ok(c.eye - c.matrix.row(2)))?;
    assert_eq!(p, [-10000.; 3]);
    let mut rgb = [[143; 3]; 24];
    assert_eq!(chroma(&rgb, 6)?, [128; 12]);
    for i in [0, 1, 6, 7] {
        rgb[i] = [255, 0, 0];
    }
    assert_eq!(chroma(&rgb, 6)?[..2], [85, 255]);
    Ok(())
}

#[test]
#[ignore = "requires LEAD_PACKAGE and archived 0.5x batches"]
fn approved_base_shots_match_cameras_and_rolling_labels() -> Result<()> {
    let package = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
    let (hash, plan) = checked(&package, true)?;
    let root = package.join("../../../coupled-only-1222/LeadBatches");
    let mut shots = 0;
    let mut venues = BTreeSet::new();
    for home in [false, true] {
        let data = ultrawide::inventory(&root, home)?;
        for e in data.entries {
            let c = &e.clip;
            if read(&e.path.with_file_name("manifest.json"))?["expansion_sha256"] != hash {
                continue;
            }
            let venue = string(&c["venue"])?;
            let seed = c["seed"].as_u64().unwrap() as usize;
            let spec = scenario(venue, seed / 4, list(&plan["shots"])?, false)?;
            for key in [
                "id",
                "club",
                "stationary",
                "ball_color",
                "light",
                "clutter",
                "outfit",
                "split",
            ] {
                assert_eq!(spec[key], c[key], "{seed} {key}");
            }
            for key in [
                "seed",
                "level",
                "impact_tick",
                "readout_s",
                "exposure_s",
                "read_noise",
                "tee_m",
            ] {
                assert!(
                    (number(&spec[key])? - number(&c[key])?).abs() < 1e-9,
                    "{seed} {key}"
                );
            }
            let camera = Camera::read(&spec["camera"])?;
            let expected = Camera::read(&c["camera"])?;
            assert!(
                camera.eye.abs_diff_eq(expected.eye, 1e-9)
                    && camera.matrix.abs_diff_eq(expected.matrix, 1e-9)
            );
            if venues.insert(venue.to_string()) {
                let anchor = Stage::open(&package.join("Release"), venue)?.origin;
                let path = Motion::sweep(
                    &package.join("Variants"),
                    venue,
                    string(&c["id"])?,
                    anchor + number(&c["tee_m"])? * V::Z,
                )?;
                let labels = annotations(&package, &spec, &path, anchor, &ultrawide::ticks())?;
                for i in 0..37 {
                    for k in ["club_m", "centers_m"] {
                        let delta = crate::venue::point(&labels[k][i])?
                            .distance(crate::venue::point(&c[k][i])?);
                        assert!(delta < 5e-6, "{venue} {k} {i} {delta}");
                    }
                }
            }
            shots += 1;
        }
    }
    assert!(shots > 0);
    Ok(())
}

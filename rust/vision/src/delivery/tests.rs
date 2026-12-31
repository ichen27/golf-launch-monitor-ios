use super::*;
use std::path::PathBuf;
fn root() -> Result<PathBuf> {
    Ok(PathBuf::from(std::env::var("LEAD_DELIVERY")?))
}
fn report(name: &str) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/club-lab")
            .join(name),
    )?)?)
}
#[test]
fn features_are_paired_masked_and_entirely_preimpact() -> Result<()> {
    tch::set_num_threads(1);
    let data = Panel::data(128, 71402)?;
    assert_eq!(data.tracks, Panel::data(128, 71402)?.tracks);
    let x = data.input();
    assert_eq!(x.size(), [128, 12, 9]);
    for track in data.tracks {
        assert!(track.iter().filter(|row| row[8] > 0.).count() >= 5);
        for row in track {
            if row[8] > 0. {
                assert!(row[4] < 0.)
            } else {
                assert_eq!(row, [0.; 9]);
            }
        }
    }
    for kind in [Head::Tcn, Head::Transformer] {
        let model = Model::new(kind);
        let pred = model.predict(&x)?;
        assert_eq!(pred.size(), [128, 6]);
        assert!(f32::try_from(pred.narrow(1, 3, 3).min())? > 0.);
    }
    let first = generate(
        64,
        71234,
        Options {
            extended: true,
            allow_partial: true,
            ..Default::default()
        },
    )?;
    let other = generate(
        64,
        71234,
        Options {
            extended: true,
            allow_partial: true,
            ..Default::default()
        },
    )?;
    for (a, b) in first.iter().zip(other) {
        assert_eq!(b.delivery(), [b.speed * b.loss, b.path, b.attack]);
        assert_eq!(
            (
                a.observation,
                a.regulation,
                a.grams,
                a.diameter,
                a.assignment.material
            ),
            (
                b.observation,
                b.regulation,
                b.grams,
                b.diameter,
                b.assignment.material
            )
        );
    }
    Ok(())
}
#[test]
fn reject_missing_tee_ranges_and_chips() -> Result<()> {
    let mut rows = Panel::split("delivery-dev")?.rows;
    let g = audit::groups(&rows, &vec![0.; rows.len()])?;
    let woods = g["woods-ground"]
        .iter()
        .chain(&g["woods-tee"])
        .map(|&i| rows[i].assignment.club)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(woods, (1..8).collect());
    assert!(rows.iter().all(|r| r.backswing <= 1.));
    for name in ["Driver", "6W", "8W"] {
        let mut altered = rows.clone();
        for r in &mut altered {
            if NAMES[r.assignment.club] == name {
                r.tee = 0.01;
            }
        }
        assert!(validate_short_game(&altered)
            .unwrap_err()
            .to_string()
            .contains("tee heights"));
    }
    for r in &mut rows {
        if r.assignment.kind == "chip" {
            r.speed = 24.
        }
    }
    assert!(validate_short_game(&rows)
        .unwrap_err()
        .to_string()
        .contains("chip speeds"));
    Ok(())
}
#[test]
fn both_heads_update_round_trip_and_reject_unmarked_weights() -> Result<()> {
    let temp = tempfile::tempdir()?;
    tch::set_num_threads(1);
    let p = Panel::split("delivery-dev")?;
    let x = p.input().narrow(0, 0, 512);
    let y = Tensor::from_slice(p.targets[..512].as_flattened()).view([-1, 3]);
    for kind in [Head::Tcn, Head::Transformer] {
        let m = Model::new(kind);
        let initial = m.predict(&x)?;
        fit(&m.store, &x, &y, 1, true, |v| m.forward(v))?;
        let next = m.predict(&x)?;
        assert!(!initial.equal(&next));
        let file = temp.path().join(format!("{}.pt", kind.name()));
        weights::save(&file, m.store.variables().into_iter().collect())?;
        assert!(next.equal(&Model::load_file(&file, kind)?.predict(&x)?));
        fs::write(
            temp.path().join("club.json"),
            json!({"selected":kind.name()}).to_string(),
        )?;
        assert!(Model::selected(temp.path()).is_err());
    }
    Ok(())
}

#[test]
#[ignore = "both original 2026 short-game checkpoints"]
fn frozen_development_and_test_panels() -> Result<()> {
    tch::set_num_threads(2);
    let dir = PathBuf::from(std::env::var("LEAD_CLUB_LAB")?);
    let mut models = vec![];
    for kind in [Head::Tcn, Head::Transformer] {
        models.push(Model::load_file(
            &dir.join(format!("{}.pt", kind.name())),
            kind,
        )?);
    }
    let actual = score_archived(&models)?;
    let expected = report("short-game.json")?;
    eprintln!("paired delivery {actual}");
    assert_eq!(actual["selected"], expected["selected"]);
    for split in ["dev", "test"] {
        for name in ["tcn", "transformer", "constant_direction"] {
            let a = &actual[name][split];
            let b = &expected[name][split];
            assert_eq!(a["within3"], b["within3"], "{name} {split}");
            if name == "constant_direction" {
                assert!(
                    (a["speed_mae"].as_f64().unwrap() - b["speed_mae"].as_f64().unwrap()).abs()
                        < 1e-5
                );
            } else {
                for field in ["mae", "predicted_mae"] {
                    for i in 0..3 {
                        assert!(
                            (a[field][i].as_f64().unwrap() - b[field][i].as_f64().unwrap()).abs()
                                < 1e-5,
                            "{a} vs {b}"
                        );
                    }
                }
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "43500-event flight panel and two private macOS Swift binaries"]
fn both_native_delivery_audits() -> Result<()> {
    tch::set_num_threads(3);
    let r = root()?;
    let actual = audit::audit_with_groups(
        &r.join("candidate"),
        &r.join("audit"),
        Some((&r.join("incumbent/tcn.pt"), &r.join("previous"))),
        audit::Grouping::PublishedSuffix,
    )?;
    let expected = report("delivery-audit.json")?;
    for name in ["selected", "incumbent"] {
        let groups = actual[name].as_object().unwrap();
        assert_eq!(groups.len(), expected[name].as_object().unwrap().len());
        for (key, row) in groups {
            assert_eq!(row, &expected[name][key], "{name} {key}")
        }
    }
    Ok(())
}

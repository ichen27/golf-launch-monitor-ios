use super::*;
fn numeric(i: u32, split: &str) -> Value {
    json!({"dataset":"sim","version":"v1","modality":"numeric","event_id":format!("e{i}"),
        "family_id":format!("f{i}"),"split":split,"seed":i})
}
fn phone(i: u32, split: &str) -> Value {
    json!({"dataset":"phone","version":"v1","modality":"phone","event_id":format!("p{i}"),
        "family_id":format!("f{i}"),"split":split,"day":format!("2026-03-{i:02}"),"view":"close",
        "participant_id":format!("p{i}"),"session_id":format!("s{i}"),"venue_id":format!("v{i}")})
}
fn audit(rows: &[Value]) -> Result<Value> {
    check(rows, &Options::default())
}

#[test]
fn variants_stay_in_one_event_and_order_changes_the_hash() -> Result<()> {
    let plain = numeric(1, "train");
    let mut clip = plain.clone();
    clip["modality"] = json!("rendered");
    clip["view"] = json!("lead");
    clip["asset_sha256"] = json!("f".repeat(64));
    let mut jitter = plain.clone();
    jitter["variant"] = json!("jitter");
    let mut rows = [plain, clip, jitter];
    let r = audit(&rows)?;
    assert_eq!(r["events"], 1);
    assert_eq!(r["families"], 1);
    assert_eq!(r["hashed_assets"], 1);
    rows.reverse();
    assert_ne!(r["manifest_sha256"], audit(&rows)?["manifest_sha256"]);
    let mut other = numeric(2, "dev");
    for key in ["family_id", "event_id", "seed", "asset_sha256"] {
        other[key] = rows[1][key].clone();
        assert!(audit(&[rows[1].clone(), other]).is_err());
        other = numeric(2, "dev");
    }
    Ok(())
}

#[test]
fn reject_invalid_metadata_dates_duplicate_fields_and_reserved_seeds() {
    for (mut row, k, v) in [
        (numeric(0, "train"), "version", json!(" ")),
        (numeric(0, "test"), "seed", json!(true)),
        (numeric(0, "train"), "asset_sha256", json!("bad")),
        (numeric(0, "train"), "reference", json!(3)),
        (numeric(0, "train"), "split", json!("tune")),
        (numeric(0, "train"), "modality", json!("rendered")),
        (phone(1, "dev"), "view", json!("side")),
        (phone(1, "dev"), "day", json!("2026-02-29")),
        (phone(1, "dev"), "day", json!("20260301")),
        (phone(1, "dev"), "seed", json!(100)),
    ] {
        row[k] = v;
        assert!(audit(&[row]).is_err(), "{k}");
    }
    assert!(audit(&[]).is_err());
    assert!(parse(br#"{"seed":1,"seed":2}"#).is_err());
    for (n, split) in [(8_000_000, "dev"), (10_000_000, "test")] {
        for seed in [n, n + 999_999] {
            assert!(audit(&[numeric(seed, split)]).is_ok());
            assert!(audit(&[numeric(seed, "train")]).is_err());
        }
        assert!(audit(&[numeric(n - 1, "train"), numeric(n + 1_000_000, "train")]).is_ok());
    }
}

#[test]
fn held_recording_ids_and_days_apply_to_all_monitor_and_phone_rows() -> Result<()> {
    let first = phone(1, "dev");
    let mut monitor = first.clone();
    monitor["modality"] = json!("monitor");
    monitor.as_object_mut().unwrap().remove("view");
    let result = audit(&[first.clone(), monitor.clone(), phone(2, "test")])?;
    assert_eq!(result["events"], 2);
    for k in ["phone_holdouts", "monitor_holdouts"] {
        assert_eq!(result[k], json!(["day", "participant_id", "venue_id"]));
    }
    for key in IDS {
        let mut other = phone(2, "train");
        other[key] = first[key].clone();
        let mut rows = vec![first.clone(), other];
        audit(&rows)?;
        let opts = Options {
            holdouts: BTreeSet::from([key]),
            ..Default::default()
        };
        assert!(check(&rows, &opts).is_err());
        rows.push(phone(3, "test"));
        assert_eq!(audit(&rows).is_ok(), key == "session_id");
    }
    monitor.as_object_mut().unwrap().remove("participant_id");
    assert!(audit(&[monitor, phone(2, "test")]).is_err());
    let mut other = phone(3, "train");
    other["day"] = first["day"].clone();
    assert!(audit(&[first, other]).is_err());
    Ok(())
}

#[test]
fn holdout_is_by_family_in_one_cohort() -> Result<()> {
    let opts = Options {
        check_holdout: true,
        ..Default::default()
    };
    for count in [4, 5, 10, 11] {
        let mut rows = (1..count - 1)
            .map(|i| numeric(i, "train"))
            .collect::<Vec<_>>();
        rows.push(numeric(count - 1, "dev"));
        rows.push(numeric(count, "test"));
        let mut duplicate = numeric(count, "test");
        duplicate["variant"] = json!("crop");
        rows.push(duplicate);
        let mut related = numeric(23, "test");
        related["family_id"] = json!(format!("f{count}"));
        rows.push(related);
        if matches!(count, 4 | 11) {
            assert!(check(&rows, &opts).is_err());
            continue;
        }
        let report = check(&rows, &opts)?;
        assert_eq!(report["test_fraction"], 1. / count as f64);
        assert_eq!(
            report["family_splits"],
            json!({"train":count-2,"dev":1,"test":1})
        );
        assert_eq!(report["splits"]["test"], 3);
        rows[1]["version"] = json!("other");
        assert!(check(&rows, &opts).is_err());
    }
    Ok(())
}

#[test]
fn three_views_are_required_per_variant_and_paired_roster_stays_together() -> Result<()> {
    let roster=(0..550).map(|i|json!({"id":format!("e{i}"),"family":format!("f{}",i%500),"seed":i,"reference":[1]})).collect::<Vec<_>>();
    let mut rows = paired_rows(&json!(roster), None)?;
    assert!(rows[0].get("reference").is_none());
    let opts = Options {
        three_views: true,
        ..Default::default()
    };
    let r = check(&rows, &opts)?;
    assert_eq!(r["splits"]["dev"], 1650);
    assert_eq!(r["events"], 550);
    assert_eq!(r["families"], 500);
    rows[0]["variant"] = json!("crop");
    assert!(check(&rows, &opts).is_err());
    assert!(paired_rows(&json!([]), None).is_err());
    assert!(run(&["--paired-assets".into()]).is_err());
    Ok(())
}

#[test]
fn exposed_or_incomplete_sources_are_never_a_blind_test() -> Result<()> {
    let mut test = numeric(1, "test");
    test["asset_sha256"] = json!("f".repeat(64));
    let mut dev = numeric(2, "dev");
    dev["asset_sha256"] = json!("e".repeat(64));
    let current = [test.clone(), dev.clone()];
    let opts = |v| Options {
        require_hashes: true,
        exposed: Some(v),
        ..Default::default()
    };
    let ok = check(&current, &opts(vec![dev.clone()]))?;
    assert_eq!(ok["exposed_rows"], 1);
    for key in ["seed", "family_id", "event_id", "asset_sha256"] {
        let mut exposed = dev.clone();
        exposed[key] = test[key].clone();
        assert!(check(&current, &opts(vec![exposed])).is_err());
    }
    assert!(check(&current, &opts(vec![])).is_err());
    assert!(check(&current, &opts(vec![numeric(3, "dev")])).is_err());
    assert!(check(&[dev.clone()], &opts(vec![dev])).is_err());
    let mut historical = phone(2, "dev");
    historical.as_object_mut().unwrap().remove("venue_id");
    assert!(check(
        &[phone(1, "test")],
        &Options {
            exposed: Some(vec![historical]),
            ..Default::default()
        }
    )
    .is_err());
    Ok(())
}

#[test]
fn detector_manifest_requires_the_exact_panel_and_supplements() -> Result<()> {
    let folder = std::env::temp_dir().join(format!("flight-panel-{}", std::process::id()));
    fs::create_dir(&folder)?;
    let a = folder.join("panel.npz");
    let b = folder.join("extra.npz");
    fs::write(&a, b"main")?;
    fs::write(&b, b"supplement")?;
    let mut rows = [numeric(1, "train"), numeric(2, "train")];
    rows[0]["asset_sha256"] = json!(digest(&a)?);
    rows[1]["asset_sha256"] = json!(digest(&b)?);
    let mut options = Options {
        detector_train: Some(vec![a.clone(), b.clone()]),
        ..Default::default()
    };
    check(&rows, &options)?;
    assert!(check(&rows[..1], &options).is_err());
    fs::write(&b, b"main")?;
    assert!(check(&rows, &options).is_err());
    options.detector_train = Some(vec![a]);
    assert!(check(&rows, &options).is_err());
    fs::remove_dir_all(folder)?;
    Ok(())
}

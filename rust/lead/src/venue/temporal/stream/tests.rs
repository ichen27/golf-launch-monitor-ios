use super::*;
#[test]
fn grouped_unseen() -> Result<()> {
    let clubs = (0..39).map(|i| format!("club{i}")).collect::<Vec<_>>();
    let rows = schedule(&clubs, "unseen")?;
    assert_eq!(schedule(&clubs, "unseen")?, rows);
    let other = schedule(&clubs, "other")?;
    let seeds = other
        .iter()
        .map(|r| r["seed"].as_u64().unwrap())
        .collect::<BTreeSet<_>>();
    assert!(rows
        .iter()
        .all(|r| !seeds.contains(&r["seed"].as_u64().unwrap())));
    let mut inventory = vec![];
    for r in &rows {
        for view in VIEWS {
            inventory.push(json!({"dataset":"temporal","version":"1","seed":r["seed"],"modality":"rendered","family_id":r["family"],"event_id":r["id"],"split":r["split"],"view":view}))
        }
    }
    let opts = splits::Options {
        three_views: true,
        check_holdout: true,
        ..Default::default()
    };
    let result = splits::check(&inventory, &opts)?;
    assert_eq!(
        result["family_splits"],
        json!({"train":585,"dev":78,"test":117})
    );
    assert_eq!(result["test_fraction"], 0.15);
    for club in &clubs {
        for split in ["train", "test"] {
            let levels = rows
                .iter()
                .filter(|r| r["club"] == *club && r["kind"] == "strike" && r["split"] == split)
                .map(|r| r["teeMM"].as_u64().unwrap())
                .collect::<BTreeSet<_>>();
            assert!(levels.contains(&0));
            assert_eq!(
                levels
                    .into_iter()
                    .filter(|&h| h > 0)
                    .map(|h| (h - 1) / 34)
                    .collect::<BTreeSet<_>>(),
                [0, 1, 2].into()
            );
        }
    }
    inventory[2]["split"] = json!("test");
    assert!(splits::check(&inventory, &opts).is_err());
    assert!(schedule(&clubs[..10], "bad").is_err());
    Ok(())
}
#[test]
fn playback_is_repeatable_and_stress_is_separate() -> Result<()> {
    let d = tempfile::tempdir()?;
    let file = d.path().join("bank.npz");
    let mut f = Writer::create(&file)?;
    f.bytes("bank", &[54, 192, 192, 3], &vec![75; 54 * SIZE])?;
    f.bytes("index", &[90], &[0; 90])?;
    f.integer("sensor", 15)?;
    f.int_array("cover", &[1, 6], &[44, 95, 95, 4, 195, -1])?;
    f.finish()?;
    let mut rgb = decode(&file, false)?;
    let stress = decode(&file, true)?;
    assert!(rgb[..31 * SIZE] == stress[..31 * SIZE]);
    assert!(rgb[44 * SIZE..45 * SIZE] != stress[44 * SIZE..45 * SIZE]);
    assert!(rgb == decode(&file, false)?);
    occlude(&mut rgb, [0, -450, -450, 3, 32, 1])?;
    assert!(playback([&rgb[..27 * SIZE]; 2], [&[27]; 2], "1234567890abcdef").is_err());
    Ok(())
}
#[test]
fn archived_paired_playback_and_features() -> Result<()> {
    let Some(path) = std::env::var_os("LEAD_TEMPORAL_MODELS") else {
        return Ok(());
    };
    let root = Path::new(&path);
    let receipt = load(&root.join("audit/club00.json"))?;
    for m in list(&receipt)?.iter().take(2) {
        let split = text(&m["split"])?;
        let name = format!("{}.npz", atom(text(&m["file"])?)?);
        let panel = text(&m["panel"])?;
        let rgb = decode(
            &root.join("streams").join(split).join(&name),
            panel == "covered",
        )?;
        assert_eq!(hash(&rgb), m["pixels"]);
        let mut stored = Reader::open(&root.join("features").join(split).join(panel).join(&name))?;
        let raw = stored.rows_f32::<33>("raw")?;
        let anchors = stored.rows_f32::<5>("anchor")?;
        let (actual, locked) = features::signals(&rgb)?;
        assert_eq!(actual.len(), raw.len());
        let check = |x: &[f32], y: &[f32], width: usize| {
            let (i, delta) = x
                .iter()
                .zip(y)
                .map(|(a, b)| (a - b).abs())
                .enumerate()
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap();
            assert!(
                delta < 2e-6,
                "{} / {}: {} vs {}",
                i / width,
                i % width,
                x[i],
                y[i]
            );
            eprintln!(
                "{} rows of {width} values, max error {delta:e}",
                x.len() / width
            );
        };
        check(locked.as_flattened(), anchors.as_flattened(), 5);
        check(actual.as_flattened(), raw.as_flattened(), 33);
    }
    Ok(())
}

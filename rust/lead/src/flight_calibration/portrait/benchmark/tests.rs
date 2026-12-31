use super::*;
use crate::test_support::Temp;

fn native(id: &str) -> Value {
    let x = [100., 20., 3., 84., 24., -2., 1., -3., 0., 0., 4000., -179.];
    let mut station = x.to_vec();
    station.resize(128, 0.);
    json!({"id":id,"station":station,"values":x})
}
fn archive(dir: &Path, key: &str, family: &str, miss: bool) -> Result<()> {
    let mut ans = json!({"family":family,"miss":miss});
    if !miss {
        ans["values"] = json!([100, 20, 3, 84, 24, -2, 1, -3, 0, 0, 4000, 179, 150, -12]);
    }
    fs::write(dir.join(format!("{key}.json")), ans.to_string()).map_err(err)
}
#[test]
fn compare_both_profiles_and_wrap_axis() -> Result<()> {
    let tmp = Temp::new().map_err(err)?;
    let dir = &tmp.0;
    archive(dir, "a", "family", false)?;
    let input = dir.join("native.jsonl");
    let profile = dir.join("flight");
    fs::write(&profile, r#"{"drag":110,"lift":80}"#).map_err(err)?;
    let mut a = native("a");
    a["station"][0] = json!(104);
    fs::write(&input, a.to_string()).map_err(err)?;
    let result = score(&input, dir, &profile, &[])?;
    assert_eq!(result["paired95"], json!([1., 1.]));
    for (name, speed) in [("baseline", 104.), ("current", 100.)] {
        let row = &result[name]["mae"];
        assert_eq!(row["axis"], 2.);
        let r = launch::simulate(
            [speed, 20., 3., 4000., -179.],
            launch::Air::Regulation([0.231, 0.198, 0.11, 1.28, 3.]),
            0.01,
            0.,
            None,
        )?;
        for (key, v) in [
            ("carry", (r.landing[0] - 150.).abs()),
            ("offline", (r.landing[1] + 12.).abs()),
            (
                "landingYards",
                (r.forward - 22356_f64.sqrt()).hypot(r.landing[1] + 12.),
            ),
        ] {
            assert!((row[key].as_f64().unwrap() - v).abs() < 1e-9, "{key}");
        }
    }
    assert!(score(&input, dir, &profile, &[dir]).is_err());
    assert!(score(&input, dir, &profile, &[&dir.join("absent")]).is_err());
    fs::write(&profile, r#"{"drag":101,"lift":128}"#).map_err(err)?;
    assert!(score(&input, dir, &profile, &[]).is_err());
    Ok(())
}
#[test]
fn complete_ledger_and_missing_pairs() -> Result<()> {
    let tmp = Temp::new().map_err(err)?;
    let dir = &tmp.0;
    archive(dir, "a", "family", false)?;
    let truth = references(dir, &mut BTreeSet::new())?;
    let miss = json!({"id":"a","station":null,"values":null});
    let (empty, _) = panel(
        &truth,
        &pair(&miss.to_string(), &truth)?,
        0,
        launch::Air::default(),
    )?;
    assert_eq!(empty["mae"], json!({}));
    let a = native("a");
    for s in [
        String::new(),
        format!("{a}\n{a}"),
        native("other").to_string(),
        json!({"id":"a"}).to_string(),
    ] {
        assert!(pair(&s, &truth).is_err());
    }
    for (key, v) in [
        ("station", Value::Null),
        ("station", a["values"].clone()),
        ("values", json!(vec![true; 12])),
    ] {
        let mut row = a.clone();
        row[key] = v;
        assert!(pair(&row.to_string(), &truth).is_err());
    }
    let mut row = a.clone();
    row["values"] = json!(vec![0; 12]);
    assert!(panel(
        &truth,
        &pair(&row.to_string(), &truth)?,
        1,
        launch::Air::default()
    )
    .is_err());
    archive(dir, "practice", "family", true)?;
    archive(dir, "b", "second", false)?;
    archive(dir, "c", "third", false)?;
    let truth = references(dir, &mut BTreeSet::new())?;
    let mut a = a;
    a["station"][0] = json!(104);
    for (i, x) in [103., 21.5, 1.5].into_iter().enumerate() {
        a["values"][i] = json!(x);
    }
    let mut b = native("b");
    b["values"][1] = json!(21.51);
    let input = [
        a,
        b,
        native("practice"),
        json!({"id":"c","station":null,"values":null}),
    ]
    .map(|v| v.to_string())
    .join("\n");
    let reads = pair(&input, &truth)?;
    for (which, key) in ["b", "a"].into_iter().enumerate() {
        let (panel, hits) = panel(&truth, &reads, which, launch::Air::default())?;
        assert_eq!(hits, BTreeSet::from([key.to_owned()]));
        for (name, count) in [
            ("attempts", 3),
            ("reads", 2),
            ("noReads", 1),
            ("whiffs", 1),
            ("falseLaunches", 1),
        ] {
            assert_eq!(panel[name], count);
        }
        assert_eq!(panel["passRate"], 1. / 3.);
    }
    archive(dir, "another", "second", false)?;
    assert!(references(dir, &mut BTreeSet::new()).is_err());
    Ok(())
}

#[test]
#[ignore = "requires three archived synthetic portrait panels"]
fn reproduce_published_scores() -> Result<()> {
    let d = crate::portrait::archive_root()?;
    let profile = d.join("field/Portrait/Flight.json");
    for (name, answers, report) in [
        ("test", "render/test/answers", "benchmark"),
        (
            "standard",
            "../../models/dimple-portrait-v2/fresh/answers/test",
            "standard-benchmark",
        ),
        (
            "zone",
            "../vertical-accuracy-1215/zone-held/answers",
            "zone-benchmark",
        ),
    ] {
        let expected: Value =
            serde_json::from_slice(&fs::read(d.join(format!("club/{report}.json"))).map_err(err)?)
                .map_err(err)?;
        let mut actual = score(
            &d.join(format!("{name}.jsonl")),
            &d.join(answers),
            &profile,
            &[],
        )?;
        for key in ["baseline", "current"] {
            for col in FIELDS {
                let a = actual[key]["mae"][col].as_f64().unwrap();
                let b = expected[key]["mae"][col].as_f64().unwrap();
                assert!((a - b).abs() < 1e-9, "{report} {key} {col}: {a} vs {b}");
            }
            actual[key]["mae"] = expected[key]["mae"].clone();
        }
        assert_eq!(actual, expected, "{report}");
    }
    Ok(())
}

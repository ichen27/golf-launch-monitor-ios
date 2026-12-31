use super::*;
use crate::venue::camera_study::compare;
#[test]
fn full_bag_seed_uniqueness_and_assignment() -> Result<()> {
    let labels: Vec<String> = serde_json::from_value(engine(None)?)?;
    let mut rows = schedule(&labels, "test-key")?;
    let other = schedule(&labels, "different-key")?;
    let seeds = other
        .iter()
        .map(|r| r["seed"].as_u64().unwrap())
        .collect::<BTreeSet<_>>();
    assert!(rows
        .iter()
        .all(|r| !seeds.contains(&r["seed"].as_u64().unwrap())));
    assert_eq!(rows.iter().filter(|r| r["split"] == "test").count(), 156);
    for (field, value) in [
        ("id", rows[1]["id"].clone()),
        ("seed", rows[1]["seed"].clone()),
        ("club", json!("unknown")),
        ("split", json!("test")),
    ] {
        let original = std::mem::replace(&mut rows[0][field], value);
        assert!(verify_design(&labels, &rows).is_err());
        rows[0][field] = original;
    }
    Ok(())
}
#[test]
fn all_thirty_nine_clubs_at_ground_and_high_clearance() -> Result<()> {
    let labels: Vec<String> = serde_json::from_value(engine(None)?)?;
    let mut cases = vec![];
    let rows = schedule(&labels, "test-key")?;
    for club in &labels {
        for h in [0, 102] {
            cases.push(
                rows.iter()
                    .find(|r| r["club"] == *club && r["split"] == "train" && r["teeMM"] == h)
                    .unwrap()
                    .clone(),
            );
        }
    }
    let events = engine(Some(&cases))?;
    for (row, e) in cases.iter().zip(list(&events)?) {
        let (shot, uv) = poses(row, e)?;
        assert_eq!(map(&uv)?.len(), 3);
        let rest = &shot["frames"][0];
        let last = &shot["frames"][6];
        assert!(
            (number(&rest["ball"][2])? - 0.021335 - number(&row["teeMM"])? / 1000.).abs() < 1e-8
        );
        assert!(number(&last["ball"][0])? > 0.);
        let miss = control(last, rest, number(&shot["miss_offset"])?)?;
        assert_eq!(miss["ball"], rest["ball"]);
        assert_ne!(miss["head"], last["head"]);
        assert!(number(&last["ball"][0])? > 0.);
    }
    Ok(())
}
#[test]
fn chronological_plans_and_keys() -> Result<()> {
    let Some(root) = std::env::var_os("LEAD_TEMPORAL") else {
        return Ok(());
    };
    let root = Path::new(&root);
    let labels: Vec<String> = serde_json::from_value(engine(None)?)?;
    let rows = stream::schedule(&labels, text(&load(&root.join("keys/salt.json"))?)?)?;
    if json!(inventory(&rows, true)) != load(&root.join("keys/inventory.json"))? {
        return Err("archived allocation differs".into());
    }
    for i in [0, 8, 16, 27, 38] {
        let mut group = rows
            .iter()
            .filter(|r| r["club"] == labels[i])
            .cloned()
            .collect::<Vec<_>>();
        group.sort_by_key(|r| r["family"].to_string());
        let events = engine(Some(&group[..2]))?;
        let (shots, records) = author_pair(&group[..2], list(&events)?)?;
        let frozen = load(&root.join(format!("plans/club{i:02}.json")))?;
        let family = text(&group[0]["family"])?;
        let split = text(&group[0]["split"])?;
        let keys = load(&root.join(format!("keys/{split}/{family}.json")))?;
        compare(&json!(records), &keys, "records")?;
        compare(
            &json!(shots),
            &json!(&list(&frozen["shots"])?[..2]),
            "poses",
        )?;
        compare(
            &base_plan(&labels[i], 81_000_000 + i, &shots[0]["cameras"]["trail"])?,
            &frozen["plan"],
            "plan",
        )?;
    }
    Ok(())
}

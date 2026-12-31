use super::*;
fn row(seed: usize, view: &str, split: &str) -> Value {
    json!({"dataset":"continuous","version":"refit","modality":"rendered","family_id":format!("family{seed}"),"event_id":format!("event{seed}"),"split":split,"view":view,"seed":seed,"asset_sha256":hash(format!("{seed}/{view}").as_bytes())})
}
struct Example {
    tmp: tempfile::TempDir,
    extra: [PathBuf; 1],
    inventory: Vec<Value>,
}
const COUNTS: [(&str, usize); 3] = [("train", 15), ("dev", 2), ("test", 3)];
impl Example {
    fn new() -> Result<Self> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let previous = root.join("old");
        save(
            root,
            "protocol/sources.json",
            &json!({"previous":previous,"phone":"pilot"}),
        )?;
        let mut seed = 0;
        let mut inventory = vec![];
        for (split, n) in COUNTS {
            let mut entries = vec![];
            for _ in 0..n {
                seed += 1;
                for v in VIEWS {
                    let mut r = row(seed, v, split);
                    entries.push(json!([r["event_id"], v, r["asset_sha256"]]));
                    if split == "test" {
                        r.as_object_mut().unwrap().remove("asset_sha256");
                    }
                    inventory.push(r);
                }
            }
            let dir = root.join("video").join(split);
            fs::create_dir_all(&dir)?;
            let path = dir.join("club00.mp4");
            fs::write(&path, split)?;
            write_new(
                &path.with_extension("json"),
                &json!({"sha256":digest(&path)?,"entries":entries}),
            )?;
        }
        let mut old: Vec<_> = inventory
            .iter()
            .filter(|v| v["split"] != "test")
            .cloned()
            .collect();
        old.push(row(300, "lead", "test"));
        save(&previous, "protocol/assets.json", &json!(old))?;
        save(root, "protocol/inventory.json", &json!(inventory))?;
        let supplement = VIEWS.map(|v| row(401, v, "train"));
        save(root, "protocol/supplement.json", &json!(supplement))?;
        let extra = root.join("extra.jsonl");
        let other = row(402, "behind", "train");
        fs::write(&extra, format!("{other}\n"))?;
        old.push(other);
        save(
            root,
            "protocol/design.json",
            &design(&inventory, &supplement, old)?,
        )?;
        Ok(Self {
            tmp,
            extra: [extra],
            inventory,
        })
    }
    fn audit(&self, full: bool) -> Result<Value> {
        audit::run(self.tmp.path(), full, &self.extra, &[], 1, COUNTS)
    }
}
#[test]
fn fit_then_full_without_reference_keys() -> Result<()> {
    let fixture = Example::new()?;
    let dir = fixture.tmp.path();
    let test = dir.join("video/test");
    let closed = dir.join("sealed");
    fs::rename(&test, &closed)?;
    let fit = fixture.audit(false)?;
    assert_eq!(fit["main"]["hashed_assets"], 51);
    assert_eq!(fit["combined"]["hashed_assets"], 54);
    assert!(!dir.join("protocol/assets.json").exists());
    fs::rename(closed, test)?;
    let full = fixture.audit(true)?;
    assert_eq!(full["main"]["test_fraction"], 0.15);
    assert_eq!(full["main"]["hashed_assets"], 60);
    assert_eq!(full["main"]["exposed_rows"], 53);
    assert_eq!(full["combined"]["hashed_assets"], 63);
    assert_eq!(load(&dir.join("protocol/verified-full.json"))?, full);
    assert!(rows(&dir.join("protocol/assets.json"))?
        .iter()
        .all(|v| v.get("asset_sha256").is_some()));
    assert_eq!(
        rows(&dir.join("protocol/inventory.json"))?,
        fixture.inventory
    );
    Ok(())
}
#[test]
fn changed_video_bytes_roster_or_fit_receipt() -> Result<()> {
    let fixture = Example::new()?;
    let folder = fixture.tmp.path().join("video/dev");
    let extra = folder.join("club01.json");
    write_new(&extra, &json!({}))?;
    assert!(fixture
        .audit(false)
        .unwrap_err()
        .to_string()
        .contains("roster"));
    fs::remove_file(extra)?;
    let file = folder.join("club00.mp4");
    fs::write(&file, "changed")?;
    assert!(fixture
        .audit(false)
        .unwrap_err()
        .to_string()
        .contains("video changed"));
    fs::write(file, "dev")?;
    fixture.audit(false)?;
    fs::OpenOptions::new()
        .append(true)
        .open(folder.join("club00.json"))?
        .write_all(b" ")?;
    assert!(fixture
        .audit(true)
        .unwrap_err()
        .to_string()
        .contains("changed after verification"));
    Ok(())
}
#[test]
fn reject_mixed_split_camera_order_repeat_or_rgb_change() -> Result<()> {
    let fixture = Example::new()?;
    let file = fixture.tmp.path().join("video/dev/club00.json");
    let original = load(&file)?;
    for i in 0..4 {
        let mut info = original.clone();
        let rows = info["entries"].as_array_mut().unwrap();
        match i {
            0 => {
                for r in &mut rows[..3] {
                    r[0] = fixture.inventory[0]["event_id"].clone()
                }
            }
            1 => {
                for j in 0..3 {
                    rows[j] = rows[j + 3].clone()
                }
            }
            2 => rows.swap(0, 1),
            _ => rows[0][2] = json!(hash(b"changed")),
        }
        fs::write(&file, serde_json::to_vec(&info)?)?;
        assert!(fixture.audit(false).is_err());
    }
    Ok(())
}
#[test]
fn unlisted_or_reused_exposures_and_variant_completeness() -> Result<()> {
    let fixture = Example::new()?;
    let root = fixture.tmp.path();
    assert!(audit::run(root, true, &[], &[], 1, COUNTS)
        .unwrap_err()
        .to_string()
        .contains("exposure history"));
    let file = root.join("video/test/club00.json");
    let mut info = load(&file)?;
    for item in [
        row(300, "lead", "test"),
        row(402, "behind", "train"),
        row(401, "behind", "train"),
    ] {
        info["entries"][0][2] = item["asset_sha256"].clone();
        fs::write(&file, serde_json::to_vec(&info)?)?;
        assert!(fixture.audit(true).is_err());
        assert!(!root.join("protocol/verified-full.json").exists());
    }
    let mut item = row(402, "behind", "train");
    let variants = ["strike", "control"].map(|v| {
        let mut r = item.clone();
        r["variant"] = json!(v);
        r
    });
    item.as_object_mut().unwrap().remove("asset_sha256");
    let old = [item, json!({"modality":"numeric"})];
    assert!(camera_history(&old, &[]).is_err());
    assert_eq!(camera_history(&old, &variants)?, variants);
    Ok(())
}
#[test]
fn original_video_receipts_without_labels() -> Result<()> {
    let Some(root) = std::env::var_os("LEAD_RTX_METRICS") else {
        return Ok(());
    };
    let root = Path::new(&root);
    let mut rows = rows(&root.join("protocol/inventory.json"))?;
    let mut files = json!({});
    for (role, n) in video::COUNTS {
        audit::inspect(root, role, &mut rows, 39, n, &mut files)?
    }
    assert_eq!(
        files,
        load(&root.join("protocol/verified-full.json"))?["files"]
    );
    if json!(rows) != load(&root.join("protocol/assets.json"))? {
        return Err("changed event-to-video association".into());
    }
    Ok(())
}

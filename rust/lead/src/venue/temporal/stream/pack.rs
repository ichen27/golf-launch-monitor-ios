use super::*;
use crate::zones::disk::projection;
use glam::DVec3;
fn store(root: &Path, path: &str, value: &Value) -> Result<()> {
    let file = root.join(path);
    fs::create_dir_all(file.parent().ok_or("missing output folder")?)?;
    write_new(&file, value)
}
fn role(v: &Value) -> Result<&str> {
    match text(v)? {
        s @ ("train" | "dev" | "test") => Ok(s),
        _ => Err("unknown split".into()),
    }
}
fn pose_bank(
    root: &Path,
    shots: &[Value],
    actions: &[Value],
    view: &str,
    bank: &[u8],
) -> Result<Value> {
    let first = actions.first().ok_or("missing action")?;
    let split = role(&first["split"])?;
    let family = atom(text(&first["family"])?)?;
    let code = opaque(family, view);
    let mut rng = rng_from_key(&code)?;
    let order = rng.permutation(54);
    let mut inverse = [0u8; 54];
    let mut pixels = Vec::with_capacity(bank.len());
    for (i, &j) in order.iter().enumerate() {
        inverse[j] = i as u8;
        pixels.extend_from_slice(&bank[j * SIZE..][..SIZE])
    }
    let mut events = vec![];
    let mut covers = vec![];
    let mut index = vec![];
    for (j, (shot, a)) in shots.iter().zip(actions).enumerate() {
        if a["id"] != shot["id"] || a["split"] != split || a["family"] != family {
            return Err("mixed families".into());
        }
        let ball: DVec3 =
            DVec3::from_array(serde_json::from_value(shot["frames"][0]["ball"].clone())?);
        let (uv, _, z) = projection(shot, view)?(ball);
        if !uv.is_finite() || z <= 0. {
            return Err("invalid tape position".into());
        }
        let radius = [2, 4, 8, 12][rng.index(4)];
        let shift = (rng.index(3) as i64 - 1) * (radius as f64 * 0.65).round_ties_even() as i64;
        let mid = number(&a["frame"])?.round_ties_even() as i64 + index.len() as i64 + shift;
        covers.extend([
            mid,
            uv.x.round_ties_even() as i64,
            uv.y.round_ties_even() as i64,
            radius,
            [32, 195][rng.index(2)],
            [-1, 1][rng.index(2)],
        ]);
        let ticks = list(&a["ticks"])?;
        if a["frames"] != ticks.len() {
            return Err("incorrect frame count".into());
        }
        for tick in ticks {
            let k = tick.as_u64().filter(|&i| i < 27).ok_or("invalid pose")?;
            index.push(inverse[27 * j + k as usize])
        }
        events.push(json!({"id":a["id"],"asset_sha256":hash(&bank[j*27*SIZE..][..27*SIZE])}));
    }
    let path = root.join(format!("streams/{split}/{code}.npz"));
    fs::create_dir_all(path.parent().unwrap())?;
    let mut f = Writer::create(&path)?;
    f.bytes("bank", &[54, 192, 192, 3], &pixels)?;
    f.bytes("index", &[index.len()], &index)?;
    f.integer("sensor", rng.index(1 << 31) as i64)?;
    f.int_array("cover", &[2, 6], &covers)?;
    f.finish()?;
    Ok(
        json!({"file":code,"split":split,"view":view,"family":family,"frames":index.len(),"sha256":digest(&path)?,"events":events}),
    )
}
pub fn pack(root: &Path, number: usize) -> Result<()> {
    let name = format!("club{number:02}");
    let roster = load(&root.join("keys/inventory.json"))?;
    let mut lookup = BTreeMap::new();
    for r in list(&roster)? {
        lookup.insert(text(&r["event_id"])?, r);
    }
    let source = root.join(format!("captures/{name}.npz"));
    let plan = load(&root.join(format!("plans/{name}.json")))?;
    let shots = list(&plan["shots"])?;
    let mut capture = Reader::open(&source)?;
    let ids = capture.strings("ids")?;
    if ids.len() != 40 || shots.len() != 40 || ids.iter().zip(shots).any(|(id, s)| s["id"] != *id) {
        return Err("incorrect render order".into());
    }
    let (shape, pixels) = capture.bytes("pixels")?;
    if shape != [40, 27, 3, 192, 192, 3] {
        return Err("incomplete three-view capture".into());
    }
    let mut streams = vec![];
    for (pair, shots) in shots.as_chunks::<2>().0.iter().enumerate() {
        let entry = lookup.get(text(&shots[0]["id"])?).ok_or("missing event")?;
        let split = role(&entry["split"])?;
        let family = atom(text(&entry["family_id"])?)?;
        let actions = load(&root.join(format!("keys/{split}/{family}.json")))?;
        let actions = list(&actions)?;
        if actions.len() != 2 || actions[0]["family"] != family || actions[0]["split"] != split {
            return Err("broken pair".into());
        }
        for (col, view) in VIEWS.iter().enumerate() {
            let mut bank = Vec::with_capacity(54 * SIZE);
            for tick in 0..54 {
                let offset = ((pair * 54 + tick) * 3 + col) * SIZE;
                bank.extend_from_slice(&pixels[offset..offset + SIZE])
            }
            streams.push(pose_bank(root, shots, actions, view, &bank)?)
        }
    }
    store(
        root,
        &format!("receipts/{name}.json"),
        &json!({"source":digest(&source)?,"streams":streams}),
    )
}
pub fn prepare(root: &Path, number: usize) -> Result<()> {
    let name = format!("club{number:02}.json");
    let receipt = root.join("receipts").join(&name);
    if !receipt.exists() {
        pack(root, number)?
    }
    let mut audit = vec![];
    for s in list(&load(&receipt)?["streams"])? {
        let code = atom(text(&s["file"])?)?;
        let split = role(&s["split"])?;
        let src = root.join(format!("streams/{split}/{code}.npz"));
        if digest(&src)? != text(&s["sha256"])? {
            return Err("playback input changed".into());
        }
        for panel in PANELS {
            let dest = root.join(format!("features/{split}/{panel}/{code}.npz"));
            fs::create_dir_all(dest.parent().unwrap())?;
            let rgb = decode(&src, panel == "covered")?;
            let (raw, anchor) = features::signals(&rgb)?;
            let mut w = Writer::create(&dest)?;
            w.rows_f32("raw", &raw)?;
            w.rows_f32("anchor", &anchor)?;
            w.finish()?;
            audit.push(json!({"file":code,"panel":panel,"split":split,"pixels":hash(&rgb),"features":digest(&dest)?}))
        }
    }
    store(root, &format!("audit/{name}"), &json!(audit))
}
/// Bind reference bytes to the study while retaining the keys separately.
pub fn seal_keys(root: &Path, phone: Option<&Path>) -> Result<()> {
    let mut keys = BTreeMap::new();
    for split in ["train", "dev", "test"] {
        for entry in fs::read_dir(root.join("keys").join(split))? {
            let f = entry?.path();
            if f.extension().is_some_and(|s| s == "json") {
                keys.insert(f.strip_prefix(root)?.to_owned(), digest(&f)?);
            }
        }
    }
    if keys.len() != 780 {
        return Err("expected 780 reference files".into());
    }
    store(
        root,
        "protocol/references.json",
        &json!({"keys":keys,"phone":phone.map(digest).transpose()?}),
    )
}
pub fn audit(root: &Path) -> Result<Value> {
    let mut rows = load(&root.join("keys/inventory.json"))?;
    let mut inputs = BTreeMap::new();
    let mut assets = BTreeMap::new();
    let mut hashes = BTreeSet::new();
    let mut pairs = BTreeSet::new();
    let mut manifest = vec![];
    for i in 0..39 {
        let receipt = load(&root.join(format!("receipts/club{i:02}.json")))?;
        if receipt["source"] != digest(&root.join(format!("captures/club{i:02}.npz")))? {
            return Err("panel digest mismatch".into());
        }
        for s in list(&receipt["streams"])? {
            let code = atom(text(&s["file"])?)?;
            let split = role(&s["split"])?;
            if inputs.insert(code.to_owned(), s.clone()).is_some()
                || s["sha256"] != digest(&root.join(format!("streams/{split}/{code}.npz")))?
            {
                return Err("stream missing, duplicate or changed".into());
            }
            for e in list(&s["events"])? {
                let k = (text(&e["id"])?.to_owned(), text(&s["view"])?.to_owned());
                let v = (
                    e["asset_sha256"].clone(),
                    s["split"].clone(),
                    s["family"].clone(),
                );
                if assets.insert(k, v).is_some() {
                    return Err("repeated event/view".into());
                }
            }
        }
        for m in list(&load(&root.join(format!("audit/club{i:02}.json")))?)? {
            let code = atom(text(&m["file"])?)?;
            let split = role(&m["split"])?;
            let panel = text(&m["panel"])?;
            if !PANELS.contains(&panel)
                || !pairs.insert((code.to_owned(), panel.to_owned()))
                || !hashes.insert(text(&m["pixels"])?.to_owned())
            {
                return Err("invalid or repeated video".into());
            }
            let s = inputs.get(code).ok_or("unknown stream")?;
            if s["split"] != split
                || m["features"]
                    != digest(&root.join(format!("features/{split}/{panel}/{code}.npz")))?
            {
                return Err("feature mismatch".into());
            }
            manifest.push(m.clone())
        }
    }
    if inputs.len() != 2340 || assets.len() != list(&rows)?.len() || hashes.len() != 4680 {
        return Err("incomplete paired study".into());
    }
    for r in rows.as_array_mut().ok_or("missing inventory")? {
        let k = (
            text(&r["event_id"])?.to_owned(),
            text(&r["view"])?.to_owned(),
        );
        let (sha, split, family) = assets.remove(&k).ok_or("missing event/view")?;
        if r["split"] != split || r["family_id"] != family {
            return Err("group reassignment".into());
        }
        r["asset_sha256"] = sha
    }
    let mut summary = splits::check(
        list(&rows)?,
        &splits::Options {
            three_views: true,
            check_holdout: true,
            require_hashes: true,
            ..Default::default()
        },
    )?;
    if summary["test_fraction"] != 0.15 {
        return Err("unexpected split fraction".into());
    }
    summary["unique_streams"] = json!(hashes.len());
    store(root, "protocol/assets.json", &rows)?;
    store(root, "protocol/streams.json", &json!(inputs))?;
    store(root, "protocol/features.json", &json!(manifest))?;
    store(root, "protocol/coverage.json", &summary)?;
    Ok(summary)
}

//! Held-out registration study. The candidate never receives the position
//! in a strike/practice pair. Only the scorer uses that ordering.
use super::*;
use crate::{
    npz::{Reader, Writer},
    zones::{register::Model, Vector},
};
type Pair = [[Vector; 3]; 2];
type Decision = [[bool; 3]; 2];
const ROLES: [(&str, usize); 3] = [("train", 624), ("dev", 78), ("test", 156)];
fn measurements(f: &mut Reader, n: usize) -> Result<Vec<Pair>> {
    let (shape, values) = f.float_array("values")?;
    if shape != [n, 2, 3, 41] || values.iter().any(|x| !x.is_finite()) {
        return Err("incomplete measurements".into());
    }
    let rows = values
        .as_chunks::<41>()
        .0
        .as_chunks::<3>()
        .0
        .as_chunks::<2>()
        .0;
    Ok(rows.to_vec())
}
pub fn prepare(root: &Path) -> Result<Value> {
    let labels: Vec<String> = serde_json::from_value(engine(None)?)?;
    let records = load(&root.join("keys/allocation.json"))?;
    verify_design(&labels, list(&records)?)?;
    let mut lookup = BTreeMap::new();
    for r in list(&records)? {
        lookup.insert(text(&r["id"])?, r);
    }
    let mut pairs: BTreeMap<_, _> = ROLES.map(|(k, _)| (k, BTreeMap::new())).into();
    let mut index = vec![];
    for i in 0..39 {
        let name = format!("club{i:02}.npz");
        let mut f = Reader::open(&root.join("measurements").join(&name))?;
        if f.string("source")? != digest(&root.join("captures").join(name))? {
            return Err("capture changed after measurement".into());
        }
        let ids = f.strings("ids")?;
        let values = measurements(&mut f, 22)?;
        let (shape, hashes) = f.string_array("asset_hashes")?;
        if shape != [22, 2, 3] || ids.len() != 22 {
            return Err("invalid camera receipt".into());
        }
        for (j, id) in ids.iter().enumerate() {
            let r = lookup
                .remove(id.as_str())
                .ok_or("repeated or unknown capture")?;
            let role = text(&r["split"])?;
            pairs
                .get_mut(role)
                .ok_or("invalid split")?
                .insert(id.clone(), values[j]);
            for (k, variant) in ["strike", "practice"].into_iter().enumerate() {
                for (v, view) in VIEWS.into_iter().enumerate() {
                    index.push(json!({"modality":"rendered","dataset":"bag-camera","version":"1","event_id":id,"family_id":id,"view":view,"seed":r["seed"],"split":role,"variant":variant,"asset_sha256":hashes[j*6+k*3+v]}))
                }
            }
        }
    }
    if !lookup.is_empty() {
        return Err("missing physical families".into());
    }
    let report = splits::check(
        &index,
        &splits::Options {
            three_views: true,
            check_holdout: true,
            require_hashes: true,
            ..Default::default()
        },
    )?;
    save(root, "audit/streams.json", &json!(index))?;
    save(root, "audit/preflight.json", &report)?;
    let mut files = json!({});
    for (role, rows) in pairs {
        let (ids, x): (Vec<_>, Vec<_>) = rows.into_iter().unzip();
        let path = root.join(role).join("features.npz");
        fs::create_dir_all(root.join(role))?;
        let mut w = Writer::create(&path)?;
        w.strings("ids", &ids)?;
        w.float_array(
            "values",
            &[ids.len(), 2, 3, 41],
            x.as_flattened().as_flattened().as_flattened(),
        )?;
        w.finish()?;
        files[role] = json!(digest(&path)?);
    }
    save(root, "audit/features.json", &files)?;
    Ok(report)
}
fn read_verified(root: &Path, role: &str, hashes: &Value) -> Result<(Vec<String>, Vec<Pair>)> {
    let (_, n) = ROLES
        .iter()
        .find(|(s, _)| *s == role)
        .ok_or("unknown split")?;
    let file = root.join(role).join("features.npz");
    if hashes[role] != digest(&file)? {
        return Err("changed measurements".into());
    }
    let mut f = Reader::open(&file)?;
    let ids = f.strings("ids")?;
    if ids.len() != *n || ids.iter().collect::<BTreeSet<_>>().len() != *n {
        return Err("incomplete panel".into());
    }
    Ok((ids, measurements(&mut f, *n)?))
}
fn source() -> Result<Value> {
    Ok(json!({"rust_executable_sha256":digest(&std::env::current_exe()?)?}))
}
pub fn freeze(root: &Path) -> Result<()> {
    let hashes = load(&root.join("audit/features.json"))?;
    let (_, train) = read_verified(root, "train", &hashes)?;
    let model = Model::paired(&train)?;
    let target = root.join("candidate.npz");
    model.save(&target)?;
    save(
        root,
        "audit/frozen.json",
        &json!({"model":digest(&target)?,"features":hashes,"source":source()?,"allocation":digest(&root.join("keys/allocation.json"))?,"threshold":0,"outcome":"A positive is a registered strike. Report misses and practice-pass false triggers separately."}),
    )
}
fn tally(pred: &[Decision], ix: &[usize], view: Option<usize>) -> Value {
    let mut registered = 0;
    let mut controls = 0;
    let mut attempts = 0;
    for &i in ix {
        for (v, _) in VIEWS.iter().enumerate() {
            if view.is_some_and(|k| k != v) {
                continue;
            }
            registered += usize::from(pred[i][0][v]);
            controls += usize::from(pred[i][1][v]);
            attempts += 1;
        }
    }
    json!({"attempts":attempts,"registered":registered,"missed":attempts-registered,"practice_false":controls})
}
pub fn stats(labels: &[Value], pred: &[Decision]) -> Result<Value> {
    if labels.len() != pred.len() {
        return Err("wrong prediction count".into());
    }
    let ix = (0..pred.len()).collect::<Vec<_>>();
    let mut out = json!({"families":pred.len(),"total":tally(pred,&ix,None)});
    for (j, v) in VIEWS.into_iter().enumerate() {
        out["views"][v] = tally(pred, &ix, Some(j))
    }
    for field in ["club", "height"] {
        let mut groups = BTreeMap::<&str, Vec<_>>::new();
        for (i, r) in labels.iter().enumerate() {
            let band = match r["teeMM"].as_u64().ok_or("missing clearance")? {
                0 => "ground",
                1..=34 => "1-34",
                35..=68 => "35-68",
                69..=102 => "69-102",
                _ => return Err("invalid clearance".into()),
            };
            let group = if field == "club" {
                text(&r["club"])?
            } else {
                band
            };
            groups.entry(group).or_default().push(i);
        }
        for (key, rows) in groups {
            out[field][key]["total"] = tally(pred, &rows, None);
            for (j, v) in VIEWS.into_iter().enumerate() {
                out[field][key][v] = tally(pred, &rows, Some(j))
            }
        }
    }
    Ok(out)
}
fn blind(model: &Model, values: &[Pair]) -> Result<Vec<Decision>> {
    let mut pred = vec![[[false; 3]; 2]; values.len()];
    let x = values.as_flattened().as_flattened();
    let dst = pred.as_flattened_mut().as_flattened_mut();
    for j in Rng::new(4298).permutation(x.len()) {
        dst[j] = model.predict(&x[j])?
    }
    Ok(pred)
}
fn score(
    root: &Path,
    role: &str,
    ids: &[String],
    pred: &[Decision],
    frozen: &Value,
) -> Result<Value> {
    let path = root.join("keys/allocation.json");
    if digest(&path)? != frozen["allocation"] {
        return Err("changed allocation".into());
    }
    let mut labels = BTreeMap::new();
    for r in list(&load(&path)?)?.iter().filter(|r| r["split"] == role) {
        if labels
            .insert(text(&r["id"])?.to_owned(), r.clone())
            .is_some()
        {
            return Err("duplicate allocation".into());
        }
    }
    let ordered = ids
        .iter()
        .map(|id| labels.remove(id).ok_or("incorrect role"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if !labels.is_empty() {
        return Err("unaccounted labels".into());
    }
    let mut report = stats(&ordered, pred)?;
    report["split"] = json!(role);
    report["model"] = frozen["model"].clone();
    report["predictions"] = json!(digest(&root.join(role).join("predictions.npz"))?);
    Ok(report)
}
pub fn evaluate(root: &Path, role: &str) -> Result<Value> {
    if !matches!(role, "dev" | "test") {
        return Err("expected a held-out role".into());
    }
    let frozen = load(&root.join("audit/frozen.json"))?;
    let path = root.join("candidate.npz");
    if frozen["source"] != source()? || digest(&path)? != frozen["model"] {
        return Err("changed model or code".into());
    }
    let (ids, values) = read_verified(root, role, &frozen["features"])?;
    let pred = blind(&Model::load(&path)?, &values)?;
    let mut w = Writer::create(&root.join(role).join("predictions.npz"))?;
    w.strings("ids", &ids)?;
    w.bool_array(
        "decisions",
        &[ids.len(), 2, 3],
        pred.as_flattened().as_flattened(),
    )?;
    w.finish()?;
    let report = score(root, role, &ids, &pred, &frozen)?;
    save(root, &format!("{role}/result.json"), &report)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_every_miss_and_practice_false() -> Result<()> {
        let labels = [
            json!({"club":"driver","teeMM":0}),
            json!({"club":"iron","teeMM":102}),
        ];
        let mut pred = [[[false; 3]; 2]; 2];
        pred[0][0][0] = true;
        pred[1][1][2] = true;
        let report = stats(&labels, &pred)?;
        assert_eq!(
            report["total"],
            json!({"attempts":6,"registered":1,"missed":5,"practice_false":1})
        );
        assert_eq!(report["club"]["iron"]["lead"]["practice_false"], 1);
        assert_eq!(report["height"]["ground"]["behind"]["registered"], 1);
        let d = tempfile::tempdir()?;
        let f = d.path().join("pred.npz");
        let mut w = Writer::create(&f)?;
        w.bool_array("decisions", &[2, 2, 3], pred.as_flattened().as_flattened())?;
        assert!(w.bool_array("bad", &[4], &[true, false]).is_err());
        w.string_array("labels", &[1, 2], &["a".to_string(), "b".to_string()])?;
        w.finish()?;
        let mut reader = Reader::open(&f)?;
        let (shape, stored) = reader.bool_array("decisions")?;
        assert_eq!(shape, [2, 2, 3]);
        assert_eq!(stored, pred.as_flattened().as_flattened());
        assert_eq!(reader.string_array("labels")?.1, ["a", "b"]);
        assert!(reader.string_array("decisions").is_err() && reader.bool_array("labels").is_err());
        Ok(())
    }
    #[test]
    fn archived_registration_and_design() -> Result<()> {
        let Some(base) = std::env::var_os("LEAD_TEE") else {
            return Ok(());
        };
        let root = Path::new(&base);
        let labels: Vec<String> = serde_json::from_value(engine(None)?)?;
        let saved = load(&root.join("keys/allocation.json"))?;
        let roster = schedule(&labels, text(&load(&root.join("keys/entropy.json"))?)?)?;
        if json!(roster) != saved {
            return Err("archived assignment mismatch".into());
        }
        let frozen = load(&root.join("audit/frozen.json"))?;
        let path = root.join("candidate.npz");
        if frozen["model"] != digest(&path)? {
            return Err("changed model".into());
        }
        let trained = Model::paired(&read_verified(root, "train", &frozen["features"])?.1)?;
        let original = Model::load(&path)?;
        for role in ["dev", "test"] {
            let (ids, x) = read_verified(root, role, &frozen["features"])?;
            let pred = blind(&original, &x)?;
            assert_eq!(blind(&trained, &x)?, pred);
            let mut response = Reader::open(&root.join(role).join("predictions.npz"))?;
            assert_eq!(response.strings("ids")?, ids);
            let (shape, values) = response.bool_array("decisions")?;
            assert_eq!(shape, [ids.len(), 2, 3]);
            assert_eq!(pred.as_flattened().as_flattened(), values);
            assert_eq!(
                score(root, role, &ids, &pred, &frozen)?,
                load(&root.join(role).join("result.json"))?
            );
            eprintln!(
                "matched {} {role} decisions from both loaded and retrained classifiers",
                values.len()
            );
        }
        Ok(())
    }
}

use super::*;
use std::collections::BTreeMap;
const CLUBS: [&str; 4] = ["Driver", "5 hybrid", "7 iron", "PW"];
fn phone_rows(root: &Path) -> Result<Value> {
    let old = rtx::sources(root)?.0.join("provenance/real");
    let recipes = load(&old.join("recipe.json"))?;
    let truth = load(&old.join("truth.json"))?;
    let mut index = BTreeMap::new();
    for row in recipes.as_array().ok_or("missing phone recipe")? {
        if index
            .insert(row["file"].as_str().ok_or("missing movie")?, row)
            .is_some()
        {
            return Err("duplicate phone movie".into());
        }
    }
    let mut items = vec![];
    for event in truth.as_array().ok_or("missing phone ledger")? {
        if !event["strike"].as_bool().ok_or("missing strike flag")? {
            continue;
        }
        let r = index
            .get(event["file"].as_str().ok_or("missing movie key")?)
            .ok_or("missing movie recipe")?;
        let time = |key: &str| -> Result<f64> {
            let i = event[key].as_u64().ok_or("missing contact frame")? as usize;
            Ok(r["times"][i].as_f64().ok_or("missing contact time")?)
        };
        let mid = (time("last_rest")? + time("first_departure")?) / 2.;
        items.push(json!({"movie":r["path"],"view":event["view"],"club":event["club"],"tee":r["tee_mm"],"anchor":r["setup"],"impact":mid}));
    }
    Ok(Value::Array(items))
}

/// The optional movie references are private. Only development clips
/// enter this panel. Launch values exercise persistence after inference.
pub fn prepare(root: &Path, output: &Path, phone: bool) -> Result<()> {
    if output.try_exists()? {
        return Err("choose a new fixture directory".into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let temp = tempfile::tempdir_in(parent)?;
    let setup = rtx::settings(root, "dev")?;
    let labels = rtx::labels(root, "dev")?;
    let mut rows = vec![];
    rtx::clips(root, "dev", |id, view, images| {
        let mut row = setup.get(id).ok_or("missing development settings")?.clone();
        if !CLUBS.contains(&row["club"].as_str().ok_or("missing selected club")?) {
            return Ok(());
        }
        let shot = labels.get(id).ok_or("missing development event")?;
        if shot["split"] != "dev" || id.is_empty() || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("invalid development event".into());
        }
        let kind = shot["kind"].as_str().ok_or("missing action")?;
        let name = format!("{id}-{view}.rgb");
        fs::write(temp.path().join(&name), images)?;
        row["name"] = json!(name);
        row["kind"] = json!(kind);
        row["view"] = json!(view);
        let launch = if kind == "strike" {
            shot["event"]["launch"].clone()
        } else {
            json!({"speed":0,"loft":0,"direction":0,"spin":0,"axis":0})
        };
        row.as_object_mut().ok_or("expected settings")?.extend(
            launch
                .as_object()
                .ok_or("missing reference launch")?
                .clone(),
        );
        rows.push(row);
        Ok(())
    })?;
    if rows.len() != 48 || rows.iter().filter(|row| row["kind"] == "strike").count() != 24 {
        return Err("incomplete development panel".into());
    }
    rows.sort_by(|a, b| a["view"].as_str().cmp(&b["view"].as_str()));
    write(&temp.path().join("manifest.json"), &Value::Array(rows))?;
    if phone {
        write(&temp.path().join("replay.json"), &phone_rows(root)?)?;
    }
    fs::rename(temp.path(), output)?;
    Ok(())
}

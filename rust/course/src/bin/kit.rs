//! Resolve the Unity library and build a single, portable offline gallery.
use base64::{engine::general_purpose::STANDARD, Engine};
use dimple_course::{repo, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
};

const PREFABS: &str = "CoastalKit/Generated/Prefabs";
const SCRIPT: &str = r#"<script src="catalog.js"></script>"#;
const SOURCE: &str = r#"const sourceRef = "main";"#;
const REFRESH: &str =
    "cargo run --locked --manifest-path rust/course/Cargo.toml --bin kit -- --update";
type Index = HashMap<String, String>;

fn member(base: &Path, rel: &str) -> Result<PathBuf> {
    let path = base
        .join(rel)
        .canonicalize()
        .ok()
        .filter(|p| p.is_file() && p.starts_with(base));
    path.ok_or_else(|| format!("Missing or invalid library file: {rel}").into())
}

fn guids(text: &str) -> impl Iterator<Item = &str> {
    text.match_indices("guid: ").filter_map(move |(i, _)| {
        if i != 0
            && (text.as_bytes()[i - 1].is_ascii_alphanumeric() || text.as_bytes()[i - 1] == b'_')
        {
            return None;
        }
        let v = text.get(i + 6..i + 38)?;
        v.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
            .then_some(v)
    })
}

struct Gallery {
    root: PathBuf,
    assets: PathBuf,
    paths: Index,
    assigned: HashSet<String>,
}
impl Gallery {
    fn new() -> Result<Self> {
        let root = repo().join("examples").canonicalize()?;
        let assets = repo().join("Unity/Assets").canonicalize()?;
        let mut paths = Index::new();
        let mut pending = vec![assets.join("CoastalKit")];
        while let Some(dir) = pending.pop() {
            for file in fs::read_dir(dir)? {
                let file = file?;
                let path = file.path();
                if file.file_type()?.is_dir() {
                    pending.push(path);
                    continue;
                }
                if !path.extension().is_some_and(|s| s == "meta") {
                    continue;
                }
                let name = path
                    .strip_prefix(&assets)?
                    .to_str()
                    .ok_or("Invalid Unity filename")?;
                let meta = fs::read_to_string(member(&assets, name)?)?;
                let guid = guids(&meta)
                    .next()
                    .ok_or_else(|| format!("Missing Unity GUID in {name}"))?;
                if paths
                    .insert(guid.into(), name.trim_end_matches(".meta").into())
                    .is_some()
                {
                    return Err(format!("Duplicate Unity GUID in {name}").into());
                }
            }
        }
        let assigned = guids(&fs::read_to_string(member(
            &assets,
            "CoastalKit/Generated/Coastal Library.asset",
        )?)?)
        .map(str::to_owned)
        .collect();
        Ok(Self {
            root,
            assets,
            paths,
            assigned,
        })
    }
    fn dependencies(&self, source: &str) -> Result<BTreeSet<String>> {
        let mut found = BTreeSet::new();
        let mut pending = vec![source.to_owned()];
        while let Some(item) = pending.pop() {
            if !found.insert(item.clone()) {
                continue;
            }
            let file = member(&self.assets, &item)?;
            if !matches!(
                file.extension().and_then(|v| v.to_str()),
                Some("prefab" | "mat" | "asset")
            ) {
                continue;
            }
            for id in guids(&fs::read_to_string(file)?) {
                if matches!(
                    id,
                    "00000000000000000000000000000000"
                        | "0000000000000000e000000000000000"
                        | "0000000000000000f000000000000000"
                ) {
                    continue;
                }
                pending.push(
                    self.paths
                        .get(id)
                        .ok_or_else(|| format!("{item} references missing kit asset {id}"))?
                        .clone(),
                );
            }
        }
        found.remove(source);
        Ok(found)
    }
    fn spec(&self) -> Result<Value> {
        Ok(serde_json::from_slice(&fs::read(
            self.root.join("kit/catalog.json"),
        )?)?)
    }
    fn build(&self, spec: &Value) -> Result<Vec<Value>> {
        let mut actual = BTreeSet::new();
        for item in fs::read_dir(self.assets.join(PREFABS))? {
            let path = item?.path();
            if path.extension().is_some_and(|p| p == "prefab") {
                actual.insert(path.file_stem().unwrap().to_string_lossy().into_owned());
            }
        }
        let listed = spec["prefabs"]
            .as_array()
            .ok_or("Missing prefabs")?
            .iter()
            .map(|p| p["name"].as_str().unwrap_or_default().to_owned())
            .collect();
        if actual != listed {
            return Err(format!(
                "Prefab catalog mismatch: {:?}",
                actual.symmetric_difference(&listed)
            )
            .into());
        }
        let mut entries = vec![];
        let mut names = HashSet::new();
        let mut tracked = HashSet::new();
        for (kind, key) in [("Prefab", "prefabs"), ("Component", "components")] {
            for item in spec[key].as_array().ok_or("Missing entry list")? {
                let name = item["name"].as_str().ok_or("Missing name")?;
                if ["name", "category", "description", "use"]
                    .iter()
                    .any(|field| item[field].as_str().unwrap_or_default().trim().is_empty())
                {
                    return Err(format!("Incomplete entry: {name}").into());
                }
                if !names.insert(name.to_lowercase()) {
                    return Err(format!("Duplicate entry: {name}").into());
                }
                let mut e = item.clone();
                e["kind"] = json!(kind);
                if kind == "Prefab" {
                    let source = format!("{PREFABS}/{name}.prefab");
                    e["source"] = json!(source);
                    let views =
                        |prefix: &str| [0, 1].map(|i| format!("kit/views/{prefix}{name}-{i}.jpg"));
                    e["views"] = json!(views(""));
                    if item["baseline"].as_bool() == Some(true) {
                        e["previous"] = json!(views("previous/"));
                    }
                    let builder = item["builder"].as_str().ok_or("Missing builder")?;
                    e.as_object_mut().unwrap().shift_remove("builder");
                    let mut related = vec![format!("CoastalKit/Editor/{builder}.cs")];
                    if builder == "Trees" {
                        related.push("CoastalKit/Editor/Foliage.cs".into())
                    }
                    e["related"] = json!(related);
                    e["dependencies"] = json!(self.dependencies(&source)?);
                }
                for key in ["views", "previous"] {
                    if key == "previous" && e.get(key).is_none() {
                        continue;
                    }
                    let views = e[key].as_array().ok_or("Missing views")?;
                    if views.len() != 2 || views[0] == views[1] {
                        return Err(format!("Two distinct {key} images required for {name}").into());
                    }
                    for view in views {
                        member(&self.root, view.as_str().ok_or("Invalid view")?)?;
                    }
                }
                let source = e["source"].as_str().ok_or("Missing source")?;
                let mut hash = Sha256::new();
                let related = e["related"].as_array().ok_or("Missing related assets")?;
                let mut files = vec![source];
                for rel in related {
                    files.push(rel.as_str().ok_or("Invalid asset link")?);
                }
                tracked.extend(files.iter().map(|p| p.to_string()));
                if let Some(deps) = e["dependencies"].as_array() {
                    for dep in deps {
                        files.push(dep.as_str().ok_or("Invalid asset link")?);
                    }
                }
                for path in files {
                    for filename in [path.to_owned(), format!("{path}.meta")] {
                        hash.update(filename.as_bytes());
                        hash.update(fs::read(member(&self.assets, &filename)?)?);
                    }
                }
                let meta = fs::read_to_string(member(&self.assets, &format!("{source}.meta"))?)?;
                let id = guids(&meta).next().ok_or("Missing source GUID")?;
                if kind == "Prefab" && !self.assigned.contains(id) {
                    return Err(format!("Unassigned prefab: {name}").into());
                }
                e["revision"] = json!(&format!("{:x}", hash.finalize())[..12]);
                e["guid"] = json!(id);
                entries.push(e);
            }
        }
        for path in ["CloseGrass.cs", "TurfSurface.cs"] {
            if !entries.iter().any(|e| e["source"] == path) {
                return Err(format!("Unlisted rendering component: {path}").into());
            }
        }
        for (dir, ext) in [
            ("Tour", &["cs", "shader", "asset"][..]),
            ("Resources", &["bytes"][..]),
        ] {
            for file in fs::read_dir(self.assets.join(dir))? {
                let path = file?.path();
                let rel = path
                    .strip_prefix(&self.assets)?
                    .to_str()
                    .ok_or("Invalid filename")?;
                if rel.starts_with(&format!("{dir}/Links"))
                    && ext.contains(
                        &path
                            .extension()
                            .and_then(|e| e.to_str())
                            .unwrap_or_default(),
                    )
                    && !tracked.contains(rel)
                {
                    return Err(format!("Unlisted rendering component: {rel}").into());
                }
            }
        }
        Ok(entries)
    }
    fn offline(&self, entries: &[Value], revision: Option<&str>) -> Result<String> {
        let mut html = fs::read_to_string(self.root.join("kit/index.html"))?;
        for marker in [SCRIPT, "const images = {};", SOURCE] {
            if html.matches(marker).count() != 1 {
                return Err(
                    format!("Missing or duplicate gallery template marker: {marker}").into(),
                );
            }
        }
        if let Some(id) = revision {
            if id.len() != 40
                || !id
                    .bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            {
                return Err("Expected a full Git commit SHA".into());
            }
            html = html.replace(SOURCE, &format!(r#"const sourceRef = "{id}";"#));
        }
        let mut images = json!({});
        for item in entries {
            for view in ["views", "previous"]
                .iter()
                .filter_map(|k| item[k].as_array())
                .flatten()
            {
                let name = view.as_str().ok_or("Invalid preview")?;
                if images.get(name).is_some() {
                    continue;
                }
                let data = fs::read(member(&self.root, name)?)?;
                let mime = if name.ends_with(".png") {
                    "png"
                } else {
                    "jpeg"
                };
                images[name] = json!(format!(
                    "data:image/{mime};base64,{}",
                    STANDARD.encode(data)
                ));
            }
        }
        Ok(html
            .replace(
                "const images = {};",
                &format!(
                    "const images = {};",
                    images.to_string().replace('<', "\\u003c")
                ),
            )
            .replace(SCRIPT, &format!("<script>{}</script>", script(entries)?)))
    }
}

fn script(entries: &[Value]) -> Result<String> {
    Ok(format!(
        "// Refresh with {REFRESH}\nconst pieces = {};\n",
        serde_json::to_string_pretty(entries)?.replace('<', "\\u003c")
    ))
}
fn main() -> Result<()> {
    let gallery = Gallery::new()?;
    let entries = gallery.build(&gallery.spec()?)?;
    let data = gallery.root.join("kit/catalog.js");
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [mode] if mode == "--update" => fs::write(data, script(&entries)?)?,
        [mode] if mode == "--check" => {
            if fs::read_to_string(data)? != script(&entries)? {
                return Err(format!("Stale asset index. Run {REFRESH}").into());
            }
            println!("Verified {} library entries", entries.len())
        }
        [mode] if mode == "--json" => println!("{}", serde_json::to_string_pretty(&entries)?),
        [] => println!("{}", gallery.offline(&entries, None)?),
        [mode, id] if mode == "--source-ref" => {
            println!("{}", gallery.offline(&entries, Some(id))?)
        }
        _ => return Err("kit [--update | --check | --json | --source-ref SHA]".into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_dependencies_and_offline_gallery() -> Result<()> {
        let mut gallery = Gallery::new()?;
        let entries = gallery.build(&gallery.spec()?)?;
        let js = fs::read_to_string(gallery.root.join("kit/catalog.js"))?;
        assert_eq!(
            script(&entries)?,
            js,
            "Refresh the asset library using {REFRESH}"
        );
        let tree = entries
            .iter()
            .find(|e| e["name"] == "Wind Cypress")
            .unwrap();
        let deps = tree["dependencies"].as_array().unwrap();
        assert!(deps.contains(&json!("CoastalKit/Grove.shader")));
        assert!(deps.contains(&json!("CoastalKit/Generated/Textures/Cypress sprig.png")));
        assert_eq!(tree["previous"].as_array().unwrap().len(), 2);
        gallery.paths.retain(|_, v| !v.ends_with(".mat"));
        assert!(gallery
            .dependencies(tree["source"].as_str().unwrap())
            .unwrap_err()
            .to_string()
            .contains("missing kit asset"));

        let id = "0123456789abcdef0123456789abcdef01234567";
        let html = gallery.offline(&entries, Some(id))?;
        assert!(html.contains(&format!(r#"const sourceRef = "{id}";"#)));
        assert!(html.contains(&js));
        assert!(html.contains("data:image/jpeg;base64,"));
        assert!(
            !html.contains(SCRIPT)
                && !html.contains(SOURCE)
                && !html.contains("const images = {};")
        );
        assert!(gallery.offline(&[], None)?.contains(SOURCE));
        assert!(gallery.offline(&[], Some("main\";")).is_err());
        Ok(())
    }
    #[test]
    fn reject_stale_incomplete_and_external_catalogs() -> Result<()> {
        let gallery = Gallery::new()?;
        let spec = gallery.spec()?;
        let reject = |spec: &Value, reason: &str| {
            let err = gallery.build(spec).unwrap_err().to_string();
            assert!(err.contains(reason), "{err}");
        };
        for path in ["TurfSurface.cs", "CloseGrass.cs"] {
            let mut trial = spec.clone();
            trial["components"]
                .as_array_mut()
                .unwrap()
                .retain(|e| e["source"] != path);
            reject(&trial, "Unlisted rendering component");
        }
        let mut trial = spec.clone();
        let entry = trial["components"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|e| e.get("previous").is_some())
            .unwrap();
        entry["previous"].as_array_mut().unwrap().pop();
        reject(&trial, "Two distinct previous images");
        let mut trial = spec.clone();
        let entry = trial["prefabs"].as_array_mut().unwrap().pop().unwrap();
        reject(&trial, "Prefab catalog mismatch");
        trial["prefabs"]
            .as_array_mut()
            .unwrap()
            .extend([entry.clone(), entry]);
        reject(&trial, "Duplicate entry");
        for invalid in ["missing.jpg", "../README.md"] {
            let mut trial = spec.clone();
            trial["components"][0]["views"][0] = json!(invalid);
            reject(&trial, "invalid library file");
        }
        Ok(())
    }
}

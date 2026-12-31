//! The two original rooms were evaluated at frame four. Their modifiers
//! cannot be reconstructed from a different Blender file or another set.
use super::*;
const ORIGINAL: &str = "78419e6b155dcc1fdd7372529683c4802302179502f4d7afac9a527dc9b7c139";
const EVALUATED: [(&str, &str, usize); 2] = [
    (
        "82822bdc769235c931b854c613e7e0f0c87f5bb492cb0f82c6f6448c9150142e",
        "7d6c3c8707ff5834773bacb29b36dbc3a3ab2a7ad5ae2649c8647bd1ded18bfa",
        390,
    ),
    (
        "ccc4af94ae51f809123f2ea9e74943d456818c250866521b165f4abe94050dc8",
        "bb0b48d9b33d318efbc36a234730526874b67ba5c5b3e132b1070b5a9855e3bc",
        90,
    ),
];
fn names(folder: &Path) -> Result<BTreeSet<String>> {
    let mut all = BTreeSet::new();
    for entry in fs::read_dir(folder)? {
        let e = entry?;
        if !e.file_type()?.is_file() {
            return Err("expected only local textures".into());
        }
        all.insert(
            e.file_name()
                .into_string()
                .map_err(|_| "invalid map name")?,
        );
    }
    Ok(all)
}
fn verify(src: &Path, i: usize) -> Result<PathBuf> {
    let folder = safe(src, SETS[i])?;
    let file = safe(&folder, "Set.usdc")?;
    let maps = safe(&folder, "maps")?;
    let (layer_sha, map_sha, _) = EVALUATED[i];
    let mut hash = Sha256::new();
    for name in names(&maps)? {
        hash.update(name.as_bytes());
        hash.update(digest(&maps.join(name))?);
        hash.update(b"\n");
    }
    if digest(&file)? != layer_sha || format!("{:x}", hash.finalize()) != map_sha {
        return Err("evaluated room or texture digest differs from the Blender baseline".into());
    }
    Ok(file)
}
fn assets(s: &str) -> Result<BTreeSet<&str>> {
    let mut out = BTreeSet::new();
    for line in s.lines() {
        let mut tail = line;
        while let Some((_, rest)) = tail.split_once('@') {
            let (file, end) = rest.split_once('@').ok_or("invalid embedded asset")?;
            if file.is_empty() || file.contains(['#', '?', '\\']) {
                return Err("invalid embedded asset path".into());
            }
            out.insert(file);
            tail = end;
        }
    }
    Ok(out)
}
pub(in crate::venue::indoor) fn validate(dir: &Path, count: usize) -> Result<()> {
    let source = usdcat(&dir.join("Set.usdc"), None)?;
    let mut refs = BTreeSet::new();
    for asset in assets(&source)? {
        let rel = asset.strip_prefix("./").unwrap_or(asset);
        let path = safe(dir, rel)?;
        if !path.is_file() {
            return Err("missing room asset".into());
        }
        refs.insert(
            rel.strip_prefix("maps/")
                .ok_or("unexpected set asset")?
                .to_owned(),
        );
    }
    if refs != names(&dir.join("maps"))?
        || !source.contains("defaultPrim = \"Set\"")
        || !source.contains("upAxis = \"Z\"")
        || !source.contains("metersPerUnit = 1\n")
        || source.matches("def Mesh \"").count() != count
        || count == 0
    {
        return Err("missing mesh, incompatible stage units, or unbound map".into());
    }
    Ok(())
}
fn portable_asset(dir: &Path, file: &str) -> Result<PathBuf> {
    let path = safe(dir, file.trim_start_matches("./"))?;
    if !matches!(
        path.extension()
            .and_then(|x| x.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "tif" | "tiff" | "exr" | "hdr" | "webp" | "tx")
    ) {
        return Err("expected static export with local image assets only".into());
    }
    Ok(path)
}
fn texture_paths(dir: &Path, maps: &Path, source: String) -> Result<String> {
    let files = assets(&source)?;
    let mut pairs = vec![];
    let mut used = BTreeSet::new();
    for file in files {
        let original = portable_asset(dir, file)?;
        let name = original
            .file_name()
            .and_then(|x| x.to_str())
            .ok_or("non-UTF8 map name")?;
        if !used.insert(name.to_ascii_lowercase()) {
            return Err("room images must have distinct filenames".into());
        }
        fs::copy(&original, maps.join(name))?;
        pairs.push((format!("@{file}@"), format!("@maps/{name}@")));
    }
    let mut out = source;
    for (src, dst) in pairs {
        out = out.replace(&src, &dst)
    }
    Ok(out)
}
fn static_stage(source: &str) -> Result<usize> {
    for k in [
        ".timeSamples =",
        "def Camera ",
        "def SkelRoot ",
        "def Skeleton ",
        "def PointInstancer ",
        "def BasisCurves ",
        "def Volume ",
        "def Clip ",
        "payload =",
        "references =",
        "subLayers =",
        "\"Player_and_cameras\"",
        "\"Home_ball\"",
        "\"Bay_ball\"",
    ] {
        if source.contains(k) {
            return Err(format!("expected evaluated static room only, found {k}").into());
        }
    }
    if !source.contains("upAxis = \"Z\"") || !source.contains("metersPerUnit = 1\n") {
        return Err("export a Z-up room in metres".into());
    }
    let n = source.matches("def Mesh \"").count();
    if n == 0 {
        return Err("no static meshes in export".into());
    }
    Ok(n)
}
fn rebase(source: &str) -> Result<String> {
    if source.contains("defaultPrim = \"Set\"") && source.contains("def Xform \"Set\"") {
        return Ok(source.to_owned());
    }
    let offset = source.find("\ndef ").ok_or("no top level definitions")?;
    let body = source[offset..].replace("</", "</Set/Objects/");
    Ok(format!(
        "{HEADER}def Scope \"Objects\" {{\n{body}\n}}\n}}\n"
    ))
}
fn adjust(layer: &str, gain: f64, projector: f64) -> Result<String> {
    let mut result = String::new();
    let mut projector_shader = false;
    let mut has_scale = false;
    let mut screen = false;
    let mut illuminated = false;
    for line in layer.lines() {
        let s = line.trim();
        if s.starts_with("def Material ") {
            screen = s.contains("\"Woven_impact_screen\"");
        }
        if s.starts_with("def Shader ") {
            projector_shader = screen && s.contains("\"Color\"");
            has_scale = false;
        }
        if s.starts_with("def ") && s.contains("Light \"") {
            illuminated = true;
        }
        if let Some(x) = s.strip_prefix("float inputs:intensity = ") {
            let factor = x.parse::<f64>()? * gain;
            if !factor.is_finite() {
                return Err("invalid lamp intensity".into());
            }
            writeln!(result, "float inputs:intensity = {factor}")?;
            continue;
        }
        if projector_shader && s.starts_with("float4 inputs:scale = ") {
            writeln!(
                result,
                "float4 inputs:scale = ({projector}, {projector}, {projector}, 1)"
            )?;
            has_scale = true;
            continue;
        }
        if projector_shader && s == "}" {
            if !has_scale {
                writeln!(
                    result,
                    "float4 inputs:scale = ({projector}, {projector}, {projector}, 1)"
                )?;
            }
            projector_shader = false;
        }
        writeln!(result, "{line}")?;
    }
    if !illuminated && gain != 1. {
        return Err("no static lights to scale; set gain to one for unlit exports".into());
    }
    Ok(result)
}
fn copy_layer(
    file: &Path,
    dest: &Path,
    index: usize,
    gain: f64,
    projector: f64,
    historical: bool,
) -> Result<()> {
    let dir = file.parent().ok_or("missing layer parent")?;
    let out = dest.join(SETS[index]);
    let src = usdcat(file, None)?;
    let count = static_stage(&src)?;
    if historical && count != EVALUATED[index].2 {
        return Err("missing evaluated mesh".into());
    }
    let maps = out.join("maps");
    fs::create_dir(&out)?;
    fs::create_dir(&maps)?;
    let source = texture_paths(dir, &maps, src)?;
    let baseline = [3.5, 5.][index];
    let exact = historical && gain == baseline && projector == 1.2;
    let dst = out.join("Set.usdc");
    if exact {
        fs::copy(file, dst)?;
    } else {
        let gain = if historical { gain / baseline } else { gain };
        let layer = adjust(&rebase(&source)?, gain, projector)?;
        export::save(&dst, &layer)?;
    }
    validate(&out, count)
}
/// Import the original evaluated set, a neutral two-scene USD export, or
/// extracted world-space meshes. Stage both rooms before publishing either.
pub fn install(
    src: &Path,
    dest: &Path,
    evaluated: Option<&Path>,
    gains: [f64; 2],
    projector: f64,
) -> Result<()> {
    let historical = src.extension().is_some_and(|s| s == "blend");
    if historical && digest(src)? != ORIGINAL {
        return Err("a changed Blender file needs a fresh static export of both rooms".into());
    }
    if !historical && evaluated.is_some() {
        return Err("--evaluated applies only to the original Indoor.blend".into());
    }
    for (name, gain) in SETS.into_iter().zip(gains) {
        valid(name, gain, projector)?;
        if dest.join(name).symlink_metadata().is_ok() {
            return Err(format!("room already exists: {name}").into());
        }
    }
    fs::create_dir_all(dest)?;
    let tmp = tempfile::tempdir_in(dest)?;
    for (i, (name, gain)) in SETS.into_iter().zip(gains).enumerate() {
        if historical {
            let file = verify(
                evaluated.ok_or("provide matching original scenes with --evaluated")?,
                i,
            )?;
            copy_layer(&file, tmp.path(), i, gain, projector, true)?;
        } else if src.join(format!("{name}.json")).is_file() {
            author(src, tmp.path(), name, gain, projector)?;
        } else {
            let mut paths = vec![];
            for path in [
                format!("{name}.usda"),
                format!("{name}.usdc"),
                format!("{name}.usd"),
                format!("{name}/Set.usdc"),
            ] {
                let file = safe(src, &path)?;
                if file.is_file() {
                    paths.push(file)
                }
            }
            let [file] = paths.as_slice() else {
                return Err(format!("expected exactly one static USD for {name}").into());
            };
            copy_layer(file, tmp.path(), i, gain, projector, false)?;
        }
    }
    for name in SETS {
        fs::rename(tmp.path().join(name), dest.join(name))?
    }
    Ok(())
}

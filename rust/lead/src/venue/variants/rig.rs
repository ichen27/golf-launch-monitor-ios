//! Portable right-handed seven iron. Only the reviewed daylight revision can be exported.
use super::*;
use crate::{
    local::geometry::{prims, vector, Prim},
    package::verify_rig,
    pilot::tool::usdcat,
};
use glam::DMat4;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};

const PINS: [(&str, &str); 4] = [
    (
        "assets/blue_R.usdc",
        "191ad5da4e4a44697d36181386e447ab8caf6ba18cd1cb8d5a430980036dbf3c",
    ),
    (
        "assets/7i_R.usdc",
        "4d1158e4872902f046d0595af1c8f9e3f66fbe5a8978b53dfada00d95dd92449",
    ),
    (
        "animated/Iron.usdc",
        "c69594cdb0358cfc96a64daa436884f1d0e6d83e7120fc98c2d30ec3ecac2f97",
    ),
    (
        "shot.json",
        "16d18cc7da72b896d8d590b470260e184f6c94dc4153c62e713e313341bc68fb",
    ),
];

fn actor(shot: &Value) -> Result<String> {
    let [x, _, z] = serde_json::from_value::<[f64; 3]>(shot["ball_m"].clone())?;
    Ok(format!(
        r#"#usda 1.0
(
    defaultPrim = "PlayerIron"
    startTimeCode = 0
    endTimeCode = 592
    framesPerSecond = 240
    timeCodesPerSecond = 240
    metersPerUnit = 1
    upAxis = "Z"
)

def Xform "PlayerIron"
{{
    matrix4d xformOp:transform = ((0,1,0,0), (0,0,1,0), (1,0,0,0), ({},{},0,1))
    uniform token[] xformOpOrder = ["xformOp:transform"]

    def "Golfer" (prepend references = @./animated/Iron.usdc@</Golfer>) {{}}
    def "Equipment" (prepend references = @./animated/Iron.usdc@</Equipment>) {{
        def Xform "Hands" {{}}
        def Xform "Head" {{}}
        def Xform "Shaft" {{}}
    }}
}}
"#,
        -z, -x
    ))
}

fn inputs(src: &Path) -> Result<Vec<(&'static str, Vec<u8>)>> {
    PINS.iter()
        .map(|&(name, digest)| {
            let path = if name == "shot.json" {
                src.join(name)
            } else {
                src.join("Scene").join(name)
            };
            let data = fs::read(path)?;
            if format!("{:x}", Sha256::digest(&data)) != digest {
                return Err(format!("unexpected range source {name}").into());
            }
            Ok((name, data))
        })
        .collect()
}

pub fn verify(root: &Path) -> Result<Value> {
    let root = root.canonicalize()?;
    verify_rig(&root, &json!(check::RIG))?;
    Ok(read(&root.join("manifest.json"))?)
}

fn lookup<'a>(nodes: &'a [Prim<'a>], path: &str, kind: &str) -> Result<&'a Prim<'a>> {
    nodes
        .iter()
        .find(|p| p.path == path && p.kind == kind)
        .ok_or_else(|| format!("missing {kind} {path}").into())
}
fn ticks(data: &str) -> Result<()> {
    let mut count = 0;
    for line in data.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if line
            .split_once(':')
            .ok_or("invalid key")?
            .0
            .parse::<usize>()?
            != count
        {
            return Err("nonsequential animation keys".into());
        }
        count += 1;
    }
    if count != 593 {
        return Err("missing animation keys".into());
    }
    Ok(())
}
pub(crate) fn audit(path: &Path) -> Result<()> {
    // All four USD layers are hash-pinned. Open the composition as well so
    // unavailable layers or incomplete skeleton and equipment clocks fail.
    let flat = usdcat(path, Some("/PlayerIron"))?;
    let nodes = prims(&flat)?;
    for (suffix, kind) in [
        ("Golfer", "SkelRoot"),
        ("Golfer/Skeleton", "Skeleton"),
        ("Equipment/Hands", "Xform"),
        ("Equipment/Head", "Xform"),
        ("Equipment/Shaft", "Xform"),
        ("Equipment/Hands/Lead", "Mesh"),
        ("Equipment/Hands/Trail", "Mesh"),
        ("Equipment/Shaft/Grip", "Mesh"),
        ("Equipment/Shaft/Tube", "Mesh"),
        ("Equipment/Head/Blade", "Mesh"),
    ] {
        lookup(&nodes, &format!("/PlayerIron/{suffix}"), kind)?;
    }
    for (suffix, kind, fields) in [
        (
            "Golfer/ClubAnimation",
            "SkelAnimation",
            ["rotations", "translations"],
        ),
        (
            "Equipment",
            "Xform",
            ["xformOp:orient", "xformOp:translate"],
        ),
    ] {
        let node = lookup(&nodes, &format!("/PlayerIron/{suffix}"), kind)?;
        for field in fields {
            ticks(
                node.samples
                    .get(format!("{field}.timeSamples").as_str())
                    .ok_or("missing animation channel")?,
            )?;
        }
    }
    Ok(())
}

pub fn export(outdoor: &Path, output: &Path) -> Result<Value> {
    let files = inputs(outdoor)?;
    let shot: Value = serde_json::from_slice(&files[3].1)?;
    let layer = actor(&shot)?;
    let mut pins: BTreeMap<_, _> = PINS.into_iter().map(|(k, v)| (k, v.to_owned())).collect();
    pins.insert("Actor.usda", format!("{:x}", Sha256::digest(&layer)));
    if let Some(dir) = output.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::create_dir(output)?;
    for (name, data) in files {
        let path = output.join(name);
        fs::create_dir_all(path.parent().ok_or("missing asset parent")?)?;
        fs::write(path, data)?;
    }
    fs::write(output.join("Actor.usda"), layer)?;
    write(
        &output.join("manifest.json"),
        &json!({"id":check::RIG,"files":pins,"frames":593,"fps":240,"impact":shot["impact"],"ball_center_m":[0,0,shot["ball_m"][1]]}),
    )?;
    let result = verify(output)?;
    audit(&output.join("Actor.usda"))?;
    Ok(result)
}

fn placement(node: &Prim<'_>) -> Result<DMat4> {
    if !node.samples.is_empty() {
        return Err("unexpected time-varying placement".into());
    }
    if node.fields.get("xformOpOrder") == Some(&r#"["xformOp:rotateX"]"#) {
        return Ok(DMat4::from_rotation_x(
            vector::<1>(node.get("xformOp:rotateX")?)?[0].to_radians(),
        ));
    }
    Ok(node.transform()?)
}
pub(crate) fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let out = dst.join(entry.file_name());
        let ty = entry.file_type()?;
        if ty.is_dir() {
            copy_tree(&entry.path(), &out)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), out)?;
        } else {
            return Err("indirect venue file".into());
        }
    }
    Ok(())
}
fn maps(layer: &str, base: &Path, reference: &str) -> Result<BTreeSet<PathBuf>> {
    let mut paths = BTreeSet::new();
    let mut has_reference = false;
    for asset in layer.split('@').skip(1).step_by(2) {
        if asset == reference {
            has_reference = true;
            continue;
        }
        let root = base.join("venue").canonicalize()?;
        let file = base.join(asset).canonicalize()?;
        if !file.is_file() {
            return Err("missing venue map".into());
        }
        paths.insert(file.strip_prefix(root)?.to_owned());
    }
    if !has_reference {
        return Err("missing actor reference".into());
    }
    Ok(paths)
}
fn matrix(m: DMat4) -> String {
    let rows = m
        .to_cols_array_2d()
        .map(|[x, y, z, w]| format!("({x}, {y}, {z}, {w})"));
    format!("({})", rows.join(", "))
}
fn verify_motion(before: &[Prim<'_>], after: &[Prim<'_>]) -> Result<()> {
    let expected = placement(lookup(before, "/World/PlayerIron", "Xform")?)?;
    let actual = placement(lookup(after, "/World/PlayerIron", "Xform")?)?
        * placement(lookup(after, "/World/PlayerIron/Actor", "Xform")?)?;
    if !actual.abs_diff_eq(expected, 1e-9) {
        return Err("range placement changed".into());
    }
    // The rigid correction cancels at the parent. Check every local
    // transform channel, including all authored samples below that frame.
    for old in before
        .iter()
        .filter(|p| p.path.starts_with("/World/PlayerIron/"))
    {
        let path = old.path.replacen("/PlayerIron/", "/PlayerIron/Actor/", 1);
        // The portable actor explicitly types the three formerly untyped
        // equipment groups so importers preserve their parenting.
        let kind = match old.path.as_str() {
            "/World/PlayerIron/Equipment/Hands"
            | "/World/PlayerIron/Equipment/Head"
            | "/World/PlayerIron/Equipment/Shaft" => "Xform",
            _ => old.kind,
        };
        let new = lookup(after, &path, kind)?;
        // Nesting under Actor adds one indentation level in native USDA.
        if old.samples.len() != new.samples.len()
            || old.samples.iter().any(|(channel, data)| {
                new.samples
                    .get(channel)
                    .is_none_or(|other| data.split_whitespace().ne(other.split_whitespace()))
            })
            || old
                .fields
                .iter()
                .filter(|(k, _)| k.starts_with("xformOp"))
                .ne(new.fields.iter().filter(|(k, _)| k.starts_with("xformOp")))
        {
            return Err(format!("range motion changed for {path}").into());
        }
    }
    Ok(())
}

pub fn assemble_range(outdoor: &Path, rig: &Path, dest: &Path) -> Result<PathBuf> {
    let src = outdoor.canonicalize()?.join("Scene");
    let rig = rig.canonicalize()?;
    let parent = dest.parent().ok_or("missing range parent")?;
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    }
    .canonicalize()?;
    let dest = parent.join(dest.file_name().ok_or("missing range name")?);
    if Some(parent.as_path()) != rig.parent() || rig == dest {
        return Err("range and rig folders must be siblings".into());
    }
    verify(&rig)?;
    inputs(outdoor)?;
    let views = fs::read_to_string(src.join("Views.usda"))?;
    if !views.split('@').skip(1).step_by(2).eq(["./daylight.usdc"]) {
        return Err("unexpected range dependency".into());
    }
    let original = usdcat(&src.join("Views.usda"), Some("/World/PlayerIron"))?;
    let before = prims(&original)?;
    let frame = placement(lookup(&before, "/World/PlayerIron", "Xform")?)?;
    let actor = usdcat(&rig.join("Actor.usda"), None)?;
    let transform = placement(lookup(&prims(&actor)?, "/PlayerIron", "Xform")?)?;
    let placement = matrix(frame * transform.inverse());
    let source = usdcat(&src.join("daylight.usdc"), None)?;
    let source_maps = maps(&source, &src, "./animated/Iron.usdc")?;
    let (prefix, rest) = source
        .split_once("    def Xform \"PlayerIron\"")
        .ok_or("missing original actor")?;
    let (_, suffix) = rest.split_once("\n    }\n").ok_or("unterminated actor")?;
    let reference = format!(
        "../{}/Actor.usda",
        rig.file_name()
            .and_then(|s| s.to_str())
            .ok_or("invalid rig name")?
    );
    if reference.contains(['@', '\r', '\n']) {
        return Err("unsafe rig reference".into());
    }
    let revised = format!(
        r#"{prefix}    def Xform "PlayerIron"
    {{
        matrix4d xformOp:transform = {placement}
        uniform token[] xformOpOrder = ["xformOp:transform"]

        def "Actor" (prepend references = @{reference}@) {{}}
    }}
{suffix}"#
    );
    fs::create_dir(&dest)?;
    let path = dest.join("Views.usda");
    fs::write(&path, views)?;
    copy_tree(&src.join("venue"), &dest.join("venue"))?;
    let daylight = dest.join("daylight.usdc");
    export::save(&daylight, &revised)?;
    if maps(&usdcat(&daylight, None)?, &dest, &reference)? != source_maps {
        return Err("range maps changed".into());
    }
    let flat = usdcat(&path, Some("/World/PlayerIron"))?;
    verify_motion(&before, &prims(&flat)?)?;
    Ok(path)
}

pub fn run(args: &[String]) -> Result<()> {
    let [src, dest, flags @ ..] = args else {
        return Err("expected shared-rig OUTDOOR OUTPUT [--range RANGE]".into());
    };
    let range = match flags {
        [] => None,
        [key, path] if key == "--range" => Some(path),
        _ => return Err("expected --range RANGE".into()),
    };
    let result = export(Path::new(src), Path::new(dest))?;
    println!("{}", result["id"].as_str().ok_or("missing actor identity")?);
    if let Some(path) = range {
        println!(
            "{}",
            assemble_range(Path::new(src), Path::new(dest), Path::new(path))?.display()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pinned_frame_and_clocks() {
        let layer =
            actor(&json!({"ball_m":[0.020930126425969996,0.021335,0.7954875427481813]})).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&layer)),
            "0bb71105ffdd6e1f6c73d8726cb6fe26056ccf147bd041baaba6d343ae3292d7"
        );
        let data = (0..593).map(|i| format!("{i}: 0,\n")).collect::<String>();
        assert!(ticks(&data).is_ok());
        assert!(ticks(&data.replace("324:", "325:")).is_err());
        assert!(ticks(&data.replace("592: 0,", "")).is_err());
    }

    #[test]
    fn edited_source_fails_before_writing() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let asset = temp.path().join("Scene").join(PINS[0].0);
        fs::create_dir_all(asset.parent().unwrap())?;
        fs::write(asset, "changed")?;
        let out = temp.path().join("Rig");
        assert!(export(temp.path(), &out).is_err());
        assert!(!out.exists());
        Ok(())
    }

    #[test]
    #[ignore = "requires DIMPLE_RANGE and native OpenUSD"]
    fn original_daylight_transfer_and_relocation() -> Result<()> {
        let src = std::env::var_os("DIMPLE_RANGE")
            .map(PathBuf::from)
            .or_else(|| {
                let study = PathBuf::from(std::env::var_os("DIMPLE_FOUR")?);
                Some(
                    study
                        .parent()?
                        .parent()?
                        .join("trail-orange-20261218/outdoor"),
                )
            })
            .ok_or("missing DIMPLE_RANGE")?;
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("Rig");
        let manifest = export(&src, &path)?;
        let rig = temp.path().join("Relocated");
        fs::rename(path, &rig)?;
        assert_eq!(verify(&rig)?, manifest);
        assert!(assemble_range(&src, &rig, &temp.path().join("other/Range")).is_err());
        let views = assemble_range(&src, &rig, &temp.path().join("Range"))?;
        assert!(views.is_file());
        for name in PINS
            .iter()
            .map(|p| p.0)
            .chain(["Actor.usda", "manifest.json"])
        {
            let file = rig.join(name);
            let original = fs::read(&file)?;
            fs::write(&file, "changed")?;
            assert!(verify(&rig).is_err());
            fs::write(file, original)?;
        }
        #[cfg(unix)]
        {
            let file = rig.join("Actor.usda");
            let copy = rig.join("copy.usda");
            fs::rename(&file, &copy)?;
            std::os::unix::fs::symlink(copy, file)?;
            assert!(verify(&rig).is_err());
        }
        Ok(())
    }
}

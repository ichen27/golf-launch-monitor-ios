//! Character overlay that reuses joint rotations and rescales root motion
//! by the average leg length. Never modify the source model or clip.
use super::*;
use crate::{
    local::geometry::{numbers, prims, Prim},
    pilot::tool::usdcat,
};

fn transforms(src: &str) -> Result<Body> {
    let values = numbers::<f64>(src)?;
    if values.len() != 16 * 21 || values.iter().any(|v| !v.is_finite()) {
        return Err("invalid rest or bind transforms".into());
    }
    let mut out = [V::ZERO; 21];
    for (i, m) in values.as_chunks::<16>().0.iter().enumerate() {
        for (j, &x) in m.iter().enumerate() {
            if !(12..15).contains(&j) && (x - f64::from(u8::from(j % 5 == 0))).abs() > 1e-6 {
                return Err("incompatible rest rotations, scale or shear".into());
            }
        }
        out[i] = V::from_slice(&m[12..]);
    }
    Ok(out)
}
fn compatible(v: &Prim<'_>) -> Result<bool> {
    Ok(v.get("joints")?
        .split('"')
        .skip(1)
        .step_by(2)
        .eq(joints().iter().map(String::as_str)))
}
pub fn rest(sk: &Prim<'_>) -> Result<Body> {
    if sk.kind != "Skeleton" || !compatible(sk)? {
        return Err("incompatible joint topology".into());
    }
    let rest = transforms(sk.get("restTransforms")?)?;
    let bind = transforms(sk.get("bindTransforms")?)?;
    let mut expected = rest;
    let axis = offsets();
    for i in 1..21 {
        expected[i] += expected[PARENT[i]];
        if !unit(rest[i])?.abs_diff_eq(axis[i].normalize(), 1e-5) {
            return Err("incompatible T-pose directions".into());
        }
    }
    if expected
        .iter()
        .zip(bind)
        .any(|(p, q)| !p.abs_diff_eq(q, 1e-5))
    {
        return Err("bind hierarchy differs from rest".into());
    }
    Ok(rest)
}
fn legs(p: &Body) -> f64 {
    [14, 15, 18, 19].iter().map(|&i| p[i].length()).sum::<f64>() / 2.
}
fn metadata<'a>(src: &'a str, key: &str) -> Option<&'a str> {
    src.lines()
        .find_map(|s| s.trim().strip_prefix(&format!("{key} = ")))
}
pub(super) fn overlay(model: &str, source: &str, relative: &str) -> Result<(String, Value)> {
    for src in [model, source] {
        if metadata(src, "upAxis") != Some("\"Y\"")
            || metadata(src, "metersPerUnit").and_then(|s| s.parse::<f64>().ok()) != Some(1.)
        {
            return Err("both stages must use Y-up metres".into());
        }
    }
    let objects = prims(model)?;
    let mut targets = objects.iter().filter(|p| p.kind == "Skeleton");
    let sk = targets.next().ok_or("missing target skeleton")?;
    let path = &sk.path;
    if targets.next().is_some()
        || !objects
            .iter()
            .any(|p| p.kind == "SkelRoot" && path.starts_with(&format!("{}/", p.path)))
    {
        return Err("expected one skeleton under a SkelRoot".into());
    }
    let target = rest(sk)?;
    let (parent, name) = path.rsplit_once('/').ok_or("invalid skeleton path")?;
    let animation = format!("{parent}/DimpleSwingAnimation");
    if objects.iter().any(|v| v.path == animation) {
        return Err("target already has animation".into());
    }
    let source_nodes = prims(source)?;
    let rig = source_nodes
        .iter()
        .find(|p| p.path == "/Swing/Skeleton")
        .ok_or("missing source skeleton")?;
    let initial = rest(rig)?;
    let clip = source_nodes
        .iter()
        .find(|p| p.path == "/Swing/Animation" && p.kind == "SkelAnimation")
        .ok_or("missing motion")?;
    if !compatible(clip)?
        || initial
            .iter()
            .zip(offsets())
            .any(|(v, p)| !v.abs_diff_eq(p, 1e-6))
    {
        return Err("expected exported Dimple skeleton".into());
    }
    if clip.samples.contains_key("scales.timeSamples")
        || numbers::<f64>(clip.get("scales")?)? != [1.; 63]
    {
        return Err("expected constant unit scales".into());
    }
    let count = |k: &str| {
        clip.samples
            .get(k)
            .map(|v| v.lines().filter(|l| l.contains(':')).count())
    };
    let n = count("translations.timeSamples").ok_or("no translation samples")?;
    if n < 2 || count("rotations.timeSamples") != Some(n) {
        return Err("expected matching translations and rotations".into());
    }
    let mut roots = vec![];
    let mut local = vec![];
    let ratio = legs(&target) / legs(&initial);
    for frame in crate::motion::read_body_range(source, 0, n)? {
        if frame
            .iter()
            .zip(initial)
            .skip(1)
            .any(|(sample, p)| !sample.p.abs_diff_eq(p, 1e-6))
        {
            return Err("animated bone translation".into());
        }
        roots.push(ratio * frame[0].p);
        local.push(frame.map(|value| M::from_quat(value.q)));
    }
    for line in clip.samples["rotations.timeSamples"]
        .lines()
        .filter_map(|l| l.split_once(':').map(|v| v.1))
    {
        let raw = numbers::<f64>(line)?;
        if raw
            .as_chunks::<4>()
            .0
            .iter()
            .any(|v| (Q::from_array(*v).length() - 1.).abs() > 1e-5)
        {
            return Err("nonunit rotation sample".into());
        }
    }
    let fps = metadata(source, "framesPerSecond")
        .and_then(|v| v.parse::<f64>().ok())
        .ok_or("missing frame rate")?;
    let clock = metadata(source, "timeCodesPerSecond")
        .and_then(|v| v.parse::<f64>().ok())
        .ok_or("missing clock")?;
    let default = metadata(model, "defaultPrim")
        .map(|name| format!("    defaultPrim = {name}\n"))
        .unwrap_or_default();
    let animation_src = output::anim("DimpleSwingAnimation", &local, &roots, target)?;
    let last = n - 1;
    let mut data = format!(
        r#"#usda 1.0
(
{default}    endTimeCode = {last}
    framesPerSecond = {fps}
    metersPerUnit = 1
    startTimeCode = 0
    subLayers = [@{relative}@]
    timeCodesPerSecond = {clock}
    upAxis = "Y"
)
"#
    );
    let components: Vec<_> = parent.trim_start_matches('/').split('/').collect();
    for key in &components {
        data += &format!("over \"{key}\"\n{{\n");
    }
    data += &animation_src;
    data += &format!(
        r#"    over "{name}" (
        prepend apiSchemas = ["SkelBindingAPI"]
    )
    {{
        rel skel:animationSource = <{animation}>
    }}
"#
    );
    data += &"}\n".repeat(components.len());
    Ok((data, json!({"frames":n,"skeleton":path,"root_scale":ratio})))
}

pub fn bind_clip(character: &Path, motion: &Path, out: &Path) -> Result<Value> {
    if out.exists() || out.is_symlink() {
        return Err("refusing to overwrite character, motion or output".into());
    }
    let parent = out.parent().ok_or("missing output parent")?;
    fs::create_dir_all(parent).map_err(error)?;
    let model = usdcat(character, None)?;
    let source = usdcat(motion, None)?;
    let (data, report) = overlay(&model, &source, &export::relative(character, parent)?)?;
    export::save(out, &data)?;
    Ok(report)
}
pub fn run(args: &[String]) -> Result<()> {
    let [character, motion, out] = args else {
        return Err("video-swing-bind CHARACTER MOTION OUTPUT".into());
    };
    println!(
        "{}",
        bind_clip(Path::new(character), Path::new(motion), Path::new(out))?
    );
    Ok(())
}

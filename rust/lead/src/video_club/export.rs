//! Native OpenUSD layer interchange. Compose the model and equipment by
//! relative reference, leaving the shared rig, materials and hands untouched.
use super::*;
use crate::{
    local::geometry::{numbers, prims},
    motion::{fk, read_body_range},
    pilot::tool::usdcat,
};
use std::{fmt::Write, process::Command};

pub fn read_body(path: &Path) -> Result<(Vec<Body>, Vec<World>)> {
    let source = usdcat(path, None)?;
    let n = source
        .lines()
        .find_map(|line| line.trim().strip_prefix("endTimeCode = "))
        .and_then(|v| v.parse::<usize>().ok())
        .and_then(|v| v.checked_add(1))
        .ok_or("missing body clock")?;
    let full = joints();
    let ids = source
        .lines()
        .find(|line| line.contains("token[] joints = "))
        .ok_or("missing joints")?;
    if !ids
        .split('"')
        .skip(1)
        .step_by(2)
        .eq(full.iter().map(String::as_str))
    {
        return Err("unexpected skeleton".into());
    }
    Ok(read_body_range(&source, 0, n)?
        .iter()
        .map(|local| {
            let frame = fk(local);
            (frame.map(|x| x.p), frame.map(|x| M::from_quat(x.q)))
        })
        .unzip())
}
pub fn head_vertices(path: &Path) -> Result<Vec<V>> {
    let source = usdcat(path, Some("/Equipment/Head"))?;
    let mut vertices = vec![];
    for prim in prims(&source)? {
        if prim.kind == "Mesh" && prim.path.starts_with("/Equipment/Head/") {
            let data = numbers::<f64>(prim.get("points")?)?;
            let (points, remainder) = data.as_chunks::<3>();
            if !remainder.is_empty() || data.iter().any(|v| !v.is_finite()) {
                return Err("invalid club vertices".into());
            }
            vertices.extend(points.iter().copied().map(V::from_array));
        }
    }
    if vertices.is_empty() {
        return Err("missing head meshes".into());
    }
    Ok(vertices)
}

pub(crate) fn save(path: &Path, source: &str) -> Result<()> {
    let dir = path.parent().ok_or("missing USD parent")?;
    fs::create_dir_all(dir).map_err(error)?;
    match path.extension().and_then(|s| s.to_str()) {
        Some("usda") => fs::write(path, source).map_err(error),
        Some("usd" | "usdc") => {
            let tmp = tempfile::Builder::new()
                .prefix("rig-")
                .suffix(".usda")
                .tempfile_in(dir)
                .map_err(error)?;
            fs::write(tmp.path(), source).map_err(error)?;
            let result = Command::new("usdcat")
                .arg(tmp.path())
                .arg("-o")
                .arg(path)
                .output()
                .map_err(error)?;
            if !result.status.success() {
                return Err(format!(
                    "USD export failed: {}",
                    String::from_utf8_lossy(&result.stderr)
                ));
            }
            Ok(())
        }
        _ => Err("expected usd, usdc or usda output".into()),
    }
}
pub(crate) fn relative(path: &Path, dir: &Path) -> Result<String> {
    let absolute = path.canonicalize().map_err(error)?;
    let root = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    }
    .canonicalize()
    .map_err(error)?;
    let n = absolute
        .components()
        .zip(root.components())
        .take_while(|(x, y)| x == y)
        .count();
    let mut result = std::path::PathBuf::new();
    for _ in root.components().skip(n) {
        result.push("..");
    }
    result.extend(absolute.components().skip(n));
    result
        .to_str()
        .filter(|s| !s.contains(['@', '\n', '\r']))
        .map(str::to_owned)
        .ok_or_else(|| "unsupported USD reference".to_owned())
}
pub(super) fn orient(matrix: M, previous: &mut Q) -> Result<String> {
    if !matrix.is_finite()
        || (matrix.determinant() - 1.).abs() > 1e-4
        || !(matrix.transpose() * matrix).abs_diff_eq(M::IDENTITY, 1e-4)
    {
        return Err("expected a proper rotation basis".into());
    }
    let mut q = Q::from_mat3(&matrix).normalize();
    if previous.dot(q) < 0. {
        q = -q;
    }
    *previous = q;
    let [x, y, z, w] = q.as_quat().to_array();
    Ok(format!("({w}, {x}, {y}, {z})"))
}
pub(crate) fn vec3(v: V) -> String {
    let [x, y, z] = v.as_vec3().to_array();
    format!("({x}, {y}, {z})")
}

#[allow(clippy::too_many_arguments)]
pub fn write(
    path: &Path,
    model: &Path,
    tool: &Path,
    fps: f64,
    body: &[Body],
    world: &[World],
    center: &[V],
    axes: &[M],
) -> Result<()> {
    let n = body.len();
    if n == 0
        || !fps.is_finite()
        || fps <= 0.
        || [world.len(), center.len(), axes.len()]
            .iter()
            .any(|&k| k != n)
        || body.iter().flatten().chain(center).any(|p| !p.is_finite())
    {
        return Err("invalid animated rig".into());
    }
    let dir = path.parent().ok_or("missing output directory")?;
    fs::create_dir_all(dir).map_err(error)?;
    let golfer = relative(model, dir)?;
    let equipment = relative(tool, dir)?;
    let mut skin = String::new();
    if usdcat(model, None)?
        .lines()
        .any(|l| l.contains("inputs:file = @") && l.contains("coral.png@"))
    {
        if !usdcat(tool, None)?.contains("inputs:diffuseColor") {
            return Err("missing trail hand material".into());
        }
        let value =
            V::from_array([101_f64, 62., 42.].map(|v| ((v / 255. + 0.055) / 1.055).powf(2.4)))
                * V::new(1.24, 1.18, 1.10);
        skin=format!("    over \"Looks\" {{\n        over \"Skin\" {{\n            over \"Surface\" {{\n                color3f inputs:diffuseColor = {}\n            }}\n        }}\n    }}",vec3(value));
    }
    let mut previous = [Q::IDENTITY; 21];
    let mut tool_q = Q::IDENTITY;
    let mut rotations = String::new();
    let mut translations = String::new();
    let mut grips = String::new();
    let mut clubs = String::new();
    let mut tr = offsets();
    for i in 0..n {
        let mut local = world[i];
        for j in 1..21 {
            local[j] = world[i][PARENT[j]].transpose() * world[i][j];
        }
        let values = local
            .iter()
            .zip(&mut previous)
            .map(|(&m, p)| orient(m, p))
            .collect::<Result<Vec<_>>>()?;
        tr[0] = body[i][0];
        writeln!(rotations, "            {i}: [{}],", values.join(", ")).unwrap();
        writeln!(
            translations,
            "            {i}: [{}],",
            tr.map(vec3).join(", ")
        )
        .unwrap();
        let [x, y, z] = center[i].to_array();
        writeln!(grips, "        {i}: ({x}, {y}, {z}),").unwrap();
        writeln!(clubs, "        {i}: {},", orient(axes[i], &mut tool_q)?).unwrap();
    }
    let last = n - 1;
    let names = joints();
    let scales = ["(1, 1, 1)"; 21].join(", ");
    let source = format!(
        r#"#usda 1.0
(
    endTimeCode = {last}
    framesPerSecond = {fps}
    metersPerUnit = 1
    startTimeCode = 0
    timeCodesPerSecond = {fps}
    upAxis = "Y"
)
def SkelRoot "Golfer" (
    prepend references = @{golfer}@
)
{{
    def SkelAnimation "ClubAnimation"
    {{
        uniform token[] joints = {names:?}
        quatf[] rotations.timeSamples = {{
{rotations}        }}
        half3[] scales = [{scales}]
        float3[] translations.timeSamples = {{
{translations}        }}
    }}
    over "Skeleton" (
        prepend apiSchemas = ["SkelBindingAPI"]
    )
    {{
        rel skel:animationSource = </Golfer/ClubAnimation>
    }}
}}
def Xform "Equipment" (
    prepend references = @{equipment}@
)
{{
    quatf xformOp:orient.timeSamples = {{
{clubs}    }}
    double3 xformOp:translate.timeSamples = {{
{grips}    }}
    uniform token[] xformOpOrder = ["xformOp:translate", "xformOp:orient"]
{skin}
}}
"#
    );
    save(path, &source)
}
fn keys(data: &Value, key: &str) -> Result<Vec<usize>> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(vec![]),
        Some(Value::String(s)) => s
            .split_whitespace()
            .map(|x| x.parse().map_err(error))
            .collect(),
        Some(v) => parse(v),
    }
}
fn verify(rows: &[Value]) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    if rows.is_empty() {
        return Err("empty selection".into());
    }
    for r in rows {
        let k = text(&r["id"])?;
        if !seen.insert(k) {
            return Err("repeated selection".into());
        }
        if !safe_id(k) || !matches!(k.len(), 4 | 5) || !k.starts_with(['G', 'H']) {
            return Err("invalid motion ID".into());
        }
    }
    Ok(())
}
pub(super) fn fit_row(
    motions: &Path,
    r: &Value,
    cameras: &Value,
    rays: &Value,
    folder: &Path,
    heads: &mut std::collections::BTreeMap<std::path::PathBuf, Vec<V>>,
) -> Result<motion::Solution> {
    let k = text(&r["id"])?;
    let side = text(&r["hand"])?;
    let club = text(&r["model"])?;
    let variant = text(&r["variant"])?;
    if !matches!(club, "7i" | "Driver" | "PW" | "3W")
        || !matches!(side, "L" | "R")
        || !matches!(variant, "pine" | "coral" | "blue")
    {
        return Err("unknown asset".into());
    }
    let model = folder.join(format!("assets/{variant}_{side}.usdc"));
    let tool = folder.join(format!("assets/{club}_{side}.usdc"));
    if !heads.contains_key(&tool) {
        heads.insert(tool.clone(), head_vertices(&tool)?);
    }
    let (body, world) = read_body(&motions.join(format!("{k}.usdc")))?;
    if body.len() != index(&r["frames"])? {
        return Err("wrong frame count".into());
    }
    let settings = |key: &str| r.get(key).map_or(Ok(0.), number);
    let ev = keys(r, "events")?;
    let events = if ev.is_empty() {
        None
    } else {
        Some(
            ev.try_into()
                .map_err(|_| "expected four intermediate events")?,
        )
    };
    let cfg = motion::Settings {
        top: index(&r["top_key"])?,
        hit: index(&r["impact_key"])?,
        fps: number(&r["fps"])?,
        club,
        lefty: side == "L",
        events,
        review_keys: &keys(r, "review_keys")?,
        recheck_keys: &keys(r, "recheck_keys")?,
        detail_keys: &keys(r, "detail_keys")?,
        detail_asset: Some(&model),
        smooth: settings("smooth")?,
        elbow_smooth: settings("elbow_smooth")?,
        address_backoff_mm: settings("address_backoff_mm")?,
    };
    let fit = motion::solve(
        &body,
        &world,
        &cfg,
        &cameras[k],
        list(&rays[k])?,
        &heads[&tool],
    )?;
    if fit.axes.iter().any(|m| !m.is_finite()) || number(&fit.stats["max_grip_gap_mm"])? > 0.1 {
        return Err(format!("invalid grip for {k}"));
    }
    Ok(fit)
}
pub fn build(
    motions: &Path,
    labels: &[Value],
    cameras: &Value,
    rays: &Value,
    output: &Path,
) -> Result<Vec<Value>> {
    verify(labels)?;
    let mut heads = std::collections::BTreeMap::new();
    let mut rows = vec![];
    for r in labels {
        let k = text(&r["id"])?;
        let fit = fit_row(motions, r, cameras, rays, output, &mut heads)
            .map_err(|e| format!("{k}: {e}"))?;
        let side = text(&r["hand"])?;
        let asset = |key: &str| -> Result<_> {
            Ok(output.join(format!("assets/{}_{side}.usdc", text(&r[key])?)))
        };
        write(
            &output.join(format!("animated/{k}.usdc")),
            &asset("variant")?,
            &asset("model")?,
            number(&r["fps"])?,
            &fit.body,
            &fit.world,
            &fit.center,
            &fit.axes,
        )?;
        let mut info = r.clone();
        info.as_object_mut()
            .unwrap()
            .extend(fit.stats.as_object().unwrap().clone());
        info["clearance"] = json!("private_review");
        rows.push(info);
    }
    let fields: Vec<_> = rows[0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    let mut csv = csv::Writer::from_path(output.join("index.csv")).map_err(error)?;
    csv.write_record(&fields).map_err(error)?;
    for r in &rows {
        csv.write_record(fields.iter().map(|&k| match &r[k] {
            Value::Null => String::new(),
            Value::Bool(b) => {
                if *b {
                    "True".into()
                } else {
                    "False".into()
                }
            }
            Value::String(s) => s.clone(),
            v => v.to_string(),
        }))
        .map_err(error)?;
    }
    csv.flush().map_err(error)?;
    Ok(rows)
}
pub fn run(args: &[String]) -> Result<()> {
    let [motions, labels, cameras, observations, output] = args else {
        return Err("video-club-export MOTIONS LABELS CAMERAS OBSERVATIONS OUTPUT".into());
    };
    let rows = build(
        Path::new(motions),
        &read_csv(Path::new(labels))?,
        &read(Path::new(cameras))?,
        &read(Path::new(observations))?,
        Path::new(output),
    )?;
    println!("{}", rows.len());
    Ok(())
}

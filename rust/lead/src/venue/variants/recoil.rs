//! Review-only range composition. The archived path stops 100 ms after contact.
//! Never use these layers as training pixels or as a landing simulation.
use super::*;
use glam::DMat4;
use response::precise;
use std::fmt::Write;

pub(super) mod inspect;
const END: usize = IMPACT + 24;
const HIT: f64 = IMPACT as f64;
const SIGNS: V = V::new(1., -1., 1.);
fn stage(v: V) -> V {
    V::new(v.x, -v.z, v.y)
}

pub fn ball_keys(origin: V, shot: &Value) -> Result<Vec<V>> {
    let positions = shot["positions_m"]
        .as_array()
        .and_then(|v| v.get(..=END))
        .ok_or("unexpected archived flight length")?;
    if !origin.is_finite()
        || shot["fps"] != 240
        || shot["impact"] != IMPACT
        || shot["position_axes"] != json!(["forward", "right", "up"])
        || shot["model"]["radius_m"] != RADIUS
    {
        return Err("unexpected archived flight or timing".into());
    }
    positions
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let p = point(v)?;
            if !p.is_finite() || (i <= IMPACT && p != V::ZERO) || (i == IMPACT + 1 && p.x <= 0.) {
                return Err("unexpected archived flight or timing".into());
            }
            Ok(origin + p * SIGNS)
        })
        .collect()
}

fn stage_file(path: &Path, source: &Path, row: &Value, keys: &[V], hash: &str) -> Result<()> {
    let source = export::relative(source, path.parent().ok_or("missing output parent")?)?;
    let id = row["id"].as_str().ok_or("missing motion id")?;
    if !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("invalid motion id".into());
    }
    let mut dst = format!(
        r#"#usda 1.0
(
    customLayerData = {{
        bool reviewOnly = true
        string replayMode = "VariantRecoil"
        string sourcePlan = "{hash}"
        string motionId = "{id}"
    }}
    subLayers = [@{source}@]
    defaultPrim = "World"
    framesPerSecond = 240
    timeCodesPerSecond = 240
    startTimeCode = 0
    endTimeCode = {END}
    metersPerUnit = 1
    upAxis = "Z"
)
over "World"
{{
    over "Actor" (
        active = false
    )
    {{
    }}
    def Xform "Variant"
    {{
        float xformOp:rotateX = 90
        uniform token[] xformOpOrder = ["xformOp:rotateX"]
        def "Golfer" (
            references = @./{id}-swing.usdc@</Golfer>
        )
        {{
        }}
        def "Equipment" (
            references = @./{id}-swing.usdc@</Equipment>
        )
        {{
        }}
    }}
    over "ShotBall"
    {{
        token visibility = "inherited"
        double3 xformOp:translate = {}
        double3 xformOp:translate.timeSamples = {{
"#,
        precise(keys[0])
    );
    for (t, &p) in keys.iter().enumerate() {
        writeln!(dst, "            {t}: {},", precise(p))?;
    }
    dst.push_str("        }\n    }\n");
    let tee = row.get("tee_m").map(number).transpose()?.unwrap_or(0.);
    if tee > 0. {
        writeln!(
            dst,
            r#"    def Cylinder "Tee"
    {{
        double height = {tee}
        double radius = 0.003
        double3 xformOp:translate = {}
        uniform token[] xformOpOrder = ["xformOp:translate"]
    }}"#,
            precise(keys[0] - V::Z * (RADIUS + tee / 2.))
        )?;
    }
    let camera = DMat4::look_at_rh(
        keys[0] + V::new(0.03, -0.63, 0.16),
        keys[0] + V::Z * 0.055,
        V::Z,
    )
    .inverse()
    .to_cols_array_2d()
    .map(|[x, y, z, w]| format!("({x}, {y}, {z}, {w})"))
    .join(", ");
    writeln!(
        dst,
        r#"    def Camera "Impact"
    {{
        float horizontalAperture = 36
        float verticalAperture = 20.25
        float focalLength = 38
        float2 clippingRange = (0.03, 500)
        matrix4d xformOp:transform = ({camera})
        uniform token[] xformOpOrder = ["xformOp:transform"]
    }}
}}"#
    )?;
    export::save(path, &dst)?;
    Ok(())
}

fn publish<T>(dest: &Path, write: impl FnOnce(&Path) -> Result<T>) -> Result<T> {
    if dest.try_exists()? || dest.is_symlink() {
        return Err("choose a fresh review folder".into());
    }
    let stage = tempfile::Builder::new()
        .prefix(".review-")
        .tempdir_in(dest.parent().ok_or("missing review folder")?)?;
    let result = write(stage.path())?;
    if dest.try_exists()? || dest.is_symlink() {
        return Err("review output already exists".into());
    }
    fs::rename(stage.path(), dest)?;
    Ok(result)
}

pub fn review(package: &Path, output: &Path, id: Option<&str>) -> Result<Value> {
    let package = package.canonicalize()?;
    let output = std::path::absolute(output)?;
    let enclosing = output
        .ancestors()
        .find(|p| p.exists())
        .ok_or("missing review parent")?
        .canonicalize()?;
    if output.try_exists()?
        || output.is_symlink()
        || enclosing.starts_with(&package)
        || output
            .components()
            .any(|p| p == std::path::Component::ParentDir)
    {
        return Err("choose a fresh review folder outside the input package".into());
    }
    let family = if crate::venue::flight_study::digest(&package.join("Variants/plan.json"))?
        == check::EXPANSION_PLAN
    {
        check::Collection::Expansion
    } else {
        check::Collection::Sweep
    };
    let (hash, plan) = check::checked_plan(&package, family)?;
    let rows = plan["shots"]
        .as_array()
        .ok_or("missing shots")?
        .iter()
        .filter(|row| id.is_none_or(|key| row["id"] == key))
        .collect::<Vec<_>>();
    if rows.is_empty() || (id.is_some() && rows.len() != 1) {
        return Err("motion ID not in verified plan".into());
    }
    let source = package.join("Release");
    let variants = package.join("Variants");
    let ball = stage(point(&read(&source.join("Rig/shot.json"))?["ball_m"])?);
    fs::create_dir_all(output.parent().ok_or("missing parent")?)?;
    publish(&output, |dir| {
        let mut entries = Vec::new();
        for row in rows {
            let id = row["id"].as_str().ok_or("missing id")?;
            let club = row["club"].as_str().ok_or("missing club")?;
            let motion = variants.join(format!("{id}.usdc"));
            let shot = read(&variants.join(format!("{id}-flight.json")))?;
            let origin = ball + V::Z * row.get("tee_m").map(number).transpose()?.unwrap_or(0.);
            let keys = ball_keys(origin, &shot)?;
            let before = inspect::inspect(&motion, row, &shot, None)?;
            let swing = dir.join(format!("{id}-swing.usdc"));
            let reaction =
                response::write_swing(&motion, &swing, &shot, 78., 0., 0.004, Some(club))?;
            let path = dir.join(format!("{id}.usdc"));
            stage_file(&path, &source.join("Range/Views.usda"), row, &keys, &hash)?;
            let after = inspect::inspect(&path, row, &shot, Some((&keys, &hash)))?;
            entries.push(
                json!({"id":id,"club":club,"before":before,"after":after,"response":reaction}),
            );
        }
        let report = json!({"review_only":true,"source":plan["scene"],"plan_sha256":hash,"fps":240,"impact":IMPACT,"end":END,"results":entries});
        write(&dir.join("Review.json"), &report)?;
        Ok(report)
    })
}

pub fn run(args: &[String]) -> Result<()> {
    let [package, output, flags @ ..] = args else {
        return Err("expected variant-recoil PACKAGE OUTPUT [--shot ID]".into());
    };
    let id = match flags {
        [] => None,
        [flag, id] if flag == "--shot" => Some(id.as_str()),
        _ => return Err("expected --shot ID".into()),
    };
    let result = review(Path::new(package), Path::new(output), id)?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}
#[cfg(test)]
mod tests;

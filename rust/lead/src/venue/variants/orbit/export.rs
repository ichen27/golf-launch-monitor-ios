//! Sample an approved Y-up swing into the original offline WebGL package.
use super::{measures, phases, Value, V};
use crate::{
    local::geometry::{numbers, prims, Prim},
    motion::{fk, read_body_range, PARENT},
    pilot::tool::{channel, usdcat},
    video_club::{joints, NAMES},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use glam::{DMat4, DQuat};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{fs, io::Write, path::Path};
type Result<T> = super::super::Result<T>;
#[path = "hands.rs"]
mod hands;
pub use hands::hand_frame;

const SCRIPT: &str = "170c6789f43217c96b3170f4b42fafe135de7f7cd48497a4218f9757ee1d49fa";
const LICENSE: &str = "852e0e8699169bf9f6fdc6bda3e682d078dcbc738b5d33e74df594721bff271d";

fn packed<T: Into<f64>>(values: impl IntoIterator<Item = T>) -> String {
    let raw = values
        .into_iter()
        .flat_map(|v| (v.into() as f32).to_le_bytes())
        .collect::<Vec<_>>();
    STANDARD.encode(raw)
}
fn meshes(prims: &[Prim<'_>]) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    for p in prims.iter().filter(|p| p.kind == "Mesh") {
        if p.fields
            .get("xformOpOrder")
            .is_some_and(|s| s.trim() != "[]")
            || p.samples.contains_key("points.timeSamples")
        {
            return Err("expected static root-space geometry".into());
        }
        let (points, indices) = p.shape()?;
        if points.is_empty()
            || indices.is_empty()
            || points.iter().flatten().any(|v| !v.is_finite())
        {
            return Err("invalid mesh".into());
        }
        let bytes = if points.len() > 65535 {
            indices
                .into_iter()
                .flat_map(u32::to_le_bytes)
                .collect::<Vec<_>>()
        } else {
            indices
                .into_iter()
                .flat_map(|x| (x as u16).to_le_bytes())
                .collect::<Vec<_>>()
        };
        let mut row = json!({"name":p.path,"points":packed(points.iter().flatten().copied()),"faces":STANDARD.encode(bytes)});
        if p.path.starts_with("/Golfer/") {
            let skin = p.skin(points.len())?;
            if skin
                .iter()
                .any(|v| (v.weights[0] + v.weights[1] - 1.).abs() > 1.001e-5)
            {
                return Err("non-normalized skin weights".into());
            }
            row["joints"] = json!(STANDARD.encode(
                skin.iter()
                    .flat_map(|s| s.ids.map(|x| x as u8))
                    .collect::<Vec<_>>()
            ));
            row["weights"] = json!(packed(skin.iter().flat_map(|s| s.weights)));
        } else if p.path.starts_with("/Equipment/Hands/") {
            if let Some(raw) = p.fields.get("normals") {
                let normals = numbers::<f32>(raw)?;
                if normals.len() == points.len() * 3 && normals.iter().all(|x| x.is_finite()) {
                    row["normals"] = json!(packed(normals));
                }
            }
        } else if !p.path.starts_with("/Equipment/") {
            return Err("unexpected mesh outside paired animation".into());
        }
        rows.push(row);
    }
    Ok(rows)
}

pub(super) fn equipment(src: &str, n: usize) -> Result<(Vec<DMat4>, Vec<[f64; 4]>)> {
    let pos = channel::<3>(src, "translate")?;
    let rot = channel::<4>(src, "orient")?;
    if pos.len() != n || rot.len() != n {
        return Err("equipment and skeleton clocks disagree".into());
    }
    let mut transforms = Vec::with_capacity(n);
    let mut rotations = Vec::new();
    let mut prev = DQuat::IDENTITY;
    for (k, ((t, p), (s, q))) in pos.into_iter().zip(rot).enumerate() {
        let [w, x, y, z] = q.map(|v| v as f32 as f64);
        if t != k as f64 || s != t || (DQuat::from_xyzw(x, y, z, w).length() - 1.).abs() > 1e-4 {
            return Err("invalid club time or rotation".into());
        }
        let mut r = V::new(x, y, z)
            .try_normalize()
            .map_or(DQuat::IDENTITY, |axis| {
                DQuat::from_axis_angle(axis, 2. * w.clamp(-1., 1.).acos())
            });
        if r.dot(prev) < 0. {
            r = -r;
        }
        transforms.push(DMat4::from_rotation_translation(r, V::from_array(p)));
        rotations.push(r.to_array());
        prev = r;
    }
    Ok((transforms, rotations))
}

pub fn sample(
    path: &Path,
    events: &Value,
    shot: Option<&Value>,
    hands: Option<&Value>,
) -> Result<Value> {
    let source = usdcat(path, Some("/Golfer,/Equipment"))?;
    let field = |key: &str| {
        source
            .lines()
            .take(35)
            .find_map(|l| {
                l.trim()
                    .split_once(" = ")
                    .filter(|(k, _)| *k == key)
                    .map(|(_, v)| v)
            })
            .ok_or_else(|| format!("missing stage field {key}"))
    };
    let fps = field("timeCodesPerSecond")?.parse::<f64>()?;
    let n = field("endTimeCode")?
        .parse::<usize>()?
        .checked_add(1)
        .ok_or("clock overflow")?;
    if !(10..=5000).contains(&n)
        || !(fps > 0. && fps <= 2000.)
        || field("framesPerSecond")?.parse::<f64>()? != fps
        || field("startTimeCode")?.parse::<f64>()? != 0.
        || field("metersPerUnit")?.parse::<f64>()? != 1.
        || field("upAxis")? != "\"Y\""
    {
        return Err("expected a Y-up metre-scale clip starting at zero".into());
    }
    let keys = phases(events, n)?;
    let parsed = prims(&source)?;
    let get = |path: &str| {
        parsed
            .iter()
            .find(|p| p.path == path)
            .ok_or_else(|| format!("missing USD prim {path}"))
    };
    let sk = get("/Golfer/Skeleton")?;
    if !sk
        .get("joints")?
        .split('"')
        .skip(1)
        .step_by(2)
        .eq(joints().iter().map(String::as_str))
    {
        return Err("unexpected joint hierarchy".into());
    }
    let matrices = numbers::<f64>(sk.get("bindTransforms")?)?;
    if matrices.len() != 21 * 16 {
        return Err("expected 21 bind transforms".into());
    }
    let mut inverse = Vec::new();
    for m in matrices.as_chunks::<16>().0 {
        let inv = DMat4::from_cols_array(m).inverse();
        if !inv.is_finite() {
            return Err("singular bind pose".into());
        }
        inverse.extend(inv.to_cols_array());
    }
    let local = read_body_range(&source, 0, n)?;
    let body = local
        .iter()
        .map(|pose| fk(pose).map(|j| j.p))
        .collect::<Vec<_>>();
    let (matrices, rotations) = equipment(&source, n)?;
    let points = |name: &str| -> Result<Vec<V>> {
        let p = numbers::<f64>(get(&format!("/Equipment/{name}"))?.get("points")?)?;
        let (rows, tail) = p.as_chunks::<3>();
        if rows.is_empty() || !tail.is_empty() || p.iter().any(|x| !x.is_finite()) {
            return Err("invalid tool mesh".into());
        }
        Ok(rows.iter().copied().map(V::from_array).collect())
    };
    let face = points("Head/Grooves")?;
    let spot = face.iter().sum::<V>() / (face.len() as f64);
    let limits = [
        points("Shaft/Butt")?
            .iter()
            .map(|v| v.z)
            .fold(f64::NEG_INFINITY, f64::max),
        points("Shaft/Hosel")?
            .iter()
            .map(|v| v.z)
            .fold(f64::INFINITY, f64::min),
    ];
    let head = matrices
        .iter()
        .map(|m| m.transform_point3(spot))
        .collect::<Vec<_>>();
    let shaft = matrices
        .iter()
        .map(|m| m.z_axis.truncate())
        .collect::<Vec<_>>();
    let centers = matrices
        .iter()
        .map(|m| m.w_axis.truncate())
        .collect::<Vec<_>>();
    let guide = measures(&body, &shaft, &head, keys[0], keys[6])?;
    let roots = body.iter().flat_map(|j| j[0].to_array());
    let poses = local.iter().flatten().flat_map(|j| j.q.to_array());
    let mut columns = [
        "pelvis_deg",
        "shoulders_deg",
        "spine_deg",
        "lead_deg",
        "trail_deg",
        "shaft_deg",
        "plane_cm",
        "shift_cm",
    ]
    .map(str::to_owned)
    .to_vec();
    let mut tracks = Vec::new();
    for k in 0..n {
        for key in &columns {
            tracks.push(guide.series[key.as_str()][k]);
        }
        for p in body[k].iter().chain([&head[k], &centers[k]]) {
            tracks.extend(p.to_array());
        }
    }
    for name in NAMES.into_iter().chain(["Clubhead", "Grip"]) {
        for axis in ["x", "y", "z"] {
            columns.push(format!("{name}_{axis}_m"));
        }
    }
    if tracks.iter().any(|v| !v.is_finite()) {
        return Err("nonfinite motion".into());
    }
    let ball = if let Some(s) = shot {
        if s.get("impact")
            .is_some_and(|x| x.as_u64() != Some(keys[6] as u64))
            || s.get("fps").is_some_and(|x| x.as_f64() != Some(fps))
        {
            return Err("shot timing disagrees with swing".into());
        }
        let pair: [V; 2] = [
            super::super::point(&s["ball_m"])?,
            super::super::point(&s["velocity_mps"])?,
        ];
        json!(pair.map(|v| v.to_array()))
    } else {
        Value::Null
    };
    let hands = hands
        .map(|frame| {
            hand_frame(
                frame,
                &matrices,
                &body.iter().map(|p| [p[8], p[12]]).collect::<Vec<_>>(),
            )
        })
        .transpose()?;
    let mut parents = PARENT.map(|i| i as i32);
    parents[0] = -1;
    Ok(
        json!({"events":keys,"n":n,"fps":fps,"parents":parents,"joints":NAMES,"hands":hands,
        "rests":local[0].map(|j|j.p.to_array()),"inverseBind":packed(inverse),"roots":packed(roots),"poses":packed(poses),
        "grip":packed(centers.iter().flat_map(|p|p.to_array())),"rotation":packed(rotations.into_iter().flatten()),
        "face":spot.to_array(),"limits":limits,"head":packed(head.iter().flat_map(|p|p.to_array())),
        "guide":{"normal":guide.normal,"angle":guide.angle,"origin":guide.origin},
        "ball":ball,"columns":columns,"data":packed(tracks),"meshes":meshes(&parsed)?}),
    )
}

fn verified(path: &Path, hash: &str) -> Result<String> {
    let data = fs::read_to_string(path)?;
    if format!("{:x}", Sha256::digest(data.as_bytes())) != hash {
        return Err("expected unmodified three@0.160.0".into());
    }
    Ok(data)
}
fn html(library: &str, license: &str, report: &Value) -> Result<String> {
    let payload = serde_json::to_string(report)?.replace('<', "\\u003c");
    Ok(include_str!("../../../../../../vision/swing_orbit.html")
        .replace("/*LIBRARY*/", library)
        .replace("/*NOTICE*/", license)
        .replace("/*MOTION*/", &payload))
}
pub fn run(args: &[String]) -> Result<()> {
    let [source, events, three, output, options @ ..] = args else {
        return Err("usage: lead swing-orbit SWING.usdc EVENTS.json THREE NEW.html [--shot SHOT.json] [--hands HANDS.json]".into());
    };
    let (mut shot, mut hands) = (None, None);
    let (flags, tail) = options.as_chunks::<2>();
    for pair in flags {
        let dst = match pair[0].as_str() {
            "--shot" => &mut shot,
            "--hands" => &mut hands,
            _ => return Err("unknown swing-orbit option".into()),
        };
        if dst.replace(Path::new(&pair[1])).is_some() {
            return Err("repeated swing-orbit option".into());
        }
    }
    if !tail.is_empty() {
        return Err("missing option value".into());
    }
    let three = Path::new(three);
    let script = verified(&three.join("build/three.min.js"), SCRIPT)?;
    let license = verified(&three.join("LICENSE"), LICENSE)?;
    let frame = Path::new(events).with_file_name("hand_frame.json");
    let hands = hands.or_else(|| frame.is_file().then_some(&frame));
    let read = super::super::read;
    let report = sample(
        Path::new(source),
        &read(Path::new(events))?,
        shot.map(read).transpose()?.as_ref(),
        hands.map(read).transpose()?.as_ref(),
    )?;
    let content = html(&script, &license, &report)?;
    let mut opts = fs::File::options();
    opts.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    opts.open(output)?.write_all(content.as_bytes())?;
    Ok(())
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;

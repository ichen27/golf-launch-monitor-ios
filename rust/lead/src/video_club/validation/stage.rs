//! Decode authored channels without interpolating sparse times. Compare
//! normalized-quaternion FK against a separate matrix hierarchy using the
//! exact single-precision rotation and translation samples in the USD layer.
use super::*;
use crate::local::geometry::{numbers, prims};
pub(super) struct BodyTrack {
    pub points: Vec<Body>,
    pub world: Vec<World>,
    pub local: Vec<World>,
    pub error: f64,
    pub residual: f64,
}
fn magnitude(m: M) -> f64 {
    m.to_cols_array().iter().map(|x| x.abs()).fold(0., f64::max)
}
pub(super) fn rigid(m: M) -> Result<f64> {
    let err = magnitude(m * m.transpose() - M::IDENTITY).max((m.determinant() - 1.).abs());
    if !m.is_finite() || err >= 6e-6 {
        return Err("scale, shear, reflection or nonrigid transform".into());
    }
    Ok(err)
}
fn clock(source: &str, row: &Value) -> Result<usize> {
    let field = |key: &str| {
        source
            .lines()
            .find_map(|line| line.trim().strip_prefix(&format!("{key} = ")))
    };
    let value = |key: &str| field(key).and_then(|s| s.parse::<f64>().ok());
    let n = index(&row["frames"])?;
    let fps = number(&row["fps"])?;
    let top = index(&row["top_key"])?;
    let hit = index(&row["impact_key"])?;
    if fps <= 0.
        || value("framesPerSecond") != Some(fps)
        || value("timeCodesPerSecond") != Some(fps)
    {
        return Err("invalid playback rate".into());
    }
    if value("metersPerUnit") != Some(1.) || field("upAxis") != Some("\"Y\"") {
        return Err("expected Y-up metres".into());
    }
    if n < 3
        || value("startTimeCode") != Some(0.)
        || value("endTimeCode") != Some((n - 1) as f64)
        || index(&row["source_end"])?.checked_sub(index(&row["source_start"])?) != Some(n - 1)
    {
        return Err("invalid source clock".into());
    }
    if !(top > 0 && top < hit && hit < n) {
        return Err("invalid event order".into());
    }
    Ok(n)
}
pub(super) fn decode(source: &str, row: &Value, club: bool) -> Result<BodyTrack> {
    let n = clock(source, row)?;
    let (root, animation) = if club {
        ("/Golfer", "ClubAnimation")
    } else {
        ("/Swing", "Animation")
    };
    let nodes = prims(source)?;
    let find = |path: &str, kind: &str| {
        nodes
            .iter()
            .find(|v| v.path == path && v.kind == kind)
            .ok_or_else(|| format!("missing {path}"))
    };
    let root_prim = find(root, "SkelRoot")?;
    if root_prim.fields.contains_key("xformOpOrder") {
        return Err("unexpected golfer transform".into());
    }
    let skel = find(&format!("{root}/Skeleton"), "Skeleton")?;
    let track = find(&format!("{root}/{animation}"), "SkelAnimation")?;
    let rest = rig::bind::rest(skel)?;
    let names = skel.get("jointNames")?.split('"').skip(1).step_by(2);
    if !names.eq(NAMES)
        || track.get("joints")? != skel.get("joints")?
        || skel.get("skel:animationSource")? != format!("<{root}/{animation}>")
    {
        return Err("incorrect animation binding or order".into());
    }
    if track.samples.contains_key("scales.timeSamples")
        || numbers::<f64>(track.get("scales")?)? != [1.; 63]
    {
        return Err("animated scale".into());
    }
    for key in ["translations.timeSamples", "rotations.timeSamples"] {
        let keys = track
            .samples
            .get(key)
            .ok_or("missing skeleton samples")?
            .lines()
            .filter_map(|s| {
                s.split_once(':')
                    .and_then(|(i, _)| i.trim().parse::<usize>().ok())
            });
        if !keys.eq(0..n) {
            return Err("sparse skeleton channel".into());
        }
    }
    let frames = crate::motion::read_body_range(source, 0, n)?;
    let mut out = BodyTrack {
        points: vec![],
        world: vec![],
        local: vec![],
        error: 0.,
        residual: 0.,
    };
    let mut previous = [Q::IDENTITY; 21];
    let samples = track.samples["rotations.timeSamples"]
        .lines()
        .filter_map(|line| line.split_once(':').map(|v| v.1));
    for (i, (frame, line)) in frames.iter().zip(samples).enumerate() {
        let parsed = numbers::<f32>(line)?;
        let quats = parsed.as_chunks::<4>().0;
        let expected = crate::motion::fk(frame);
        let mut world = [M::IDENTITY; 21];
        let mut positions = [V::ZERO; 21];
        for (j, &[w, x, y, z]) in quats.iter().enumerate() {
            let q = glam::Quat::from_xyzw(x, y, z, w);
            if (q.length() - 1.).abs() >= 1e-6 || i > 0 && q.as_dquat().dot(previous[j]) < -1e-7 {
                return Err("quaternion length or sign".into());
            }
            previous[j] = q.as_dquat();
            let r = glam::Mat3::from_quat(q).as_dmat3();
            let p = frame[j].p.as_vec3().as_dvec3();
            if j == 0 {
                positions[j] = p;
                world[j] = r;
            } else {
                if !p.abs_diff_eq(rest[j], 1e-6) {
                    return Err("animated bone translation".into());
                }
                let k = PARENT[j];
                world[j] = world[k] * r;
                positions[j] = positions[k] + world[k] * p;
            }
            out.residual = out.residual.max(rigid(world[j])?);
            out.error = out.error.max(positions[j].distance(expected[j].p));
            if out.error >= 4e-6 || magnitude(world[j] - M::from_quat(expected[j].q)) >= 4e-6 {
                return Err("independent joint reconstruction mismatch".into());
            }
        }
        out.points.push(positions);
        out.world.push(world);
        out.local.push(frame.map(|p| M::from_quat(p.q)));
    }
    Ok(out)
}
pub(super) struct Track {
    pub rig: BodyTrack,
    pub tool: Vec<(V, M)>,
}
pub(super) fn read(folder: &Path, r: &Value) -> Result<Track> {
    let id = text(&r["id"])?;
    let file = folder.join(format!("animated/{id}.usdc"));
    let raw = usdcat(&file, None)?;
    let refs: Vec<_> = raw
        .lines()
        .filter_map(|l| l.trim().strip_prefix("prepend references = "))
        .collect();
    let side = text(&r["hand"])?;
    if !matches!(side, "L" | "R") {
        return Err("invalid hand".into());
    }
    let names = [text(&r["variant"])?, text(&r["model"])?];
    if refs.len() != 2
        || names.iter().zip(refs).any(|(name, path)| {
            name.contains(['/', '\\'])
                || path != format!("@../assets/{name}_{side}.usdc@")
                || !folder.join(format!("assets/{name}_{side}.usdc")).is_file()
        })
    {
        return Err("reference mismatch".into());
    }
    if !raw.contains(r#"["xformOp:translate", "xformOp:orient"]"#) {
        return Err("invalid equipment motion channels".into());
    }
    let combined = usdcat(&file, Some("/Golfer/Skeleton,/Golfer/ClubAnimation"))?;
    let rig = decode(&combined, r, true)?;
    let tool = projection::transforms(&file)?;
    if tool.len() != rig.points.len() {
        return Err("sparse equipment motion".into());
    }
    for (_, m) in &tool {
        rigid(*m)?;
    }
    Ok(Track { rig, tool })
}
pub(super) struct Tool {
    pub meshes: BTreeMap<String, Vec<V>>,
    pub face: V,
    pub head: Vec<V>,
}
impl Tool {
    pub fn open(folder: &Path, r: &Value) -> Result<Self> {
        let name = text(&r["model"])?;
        let hand = text(&r["hand"])?;
        if !matches!(name, "3W" | "Driver" | "7i" | "PW") || !matches!(hand, "L" | "R") {
            return Err("unsupported tool".into());
        }
        let data = usdcat(&folder.join(format!("assets/{name}_{hand}.usdc")), None)?;
        let mut meshes = BTreeMap::new();
        let mut head = vec![];
        for p in prims(&data)? {
            if p.path != "/Equipment" && p.fields.contains_key("xformOpOrder") {
                return Err("nested equipment transform".into());
            }
            if p.kind != "Mesh" {
                continue;
            }
            if p.samples.contains_key("points.timeSamples") {
                return Err("animated grip geometry".into());
            }
            let key = p
                .path
                .strip_prefix("/Equipment/")
                .ok_or("unexpected mesh")?
                .to_owned();
            let points: Vec<_> = p
                .shape()?
                .0
                .into_iter()
                .map(|x| V::from_array(x.map(f64::from)))
                .collect();
            if points.is_empty() {
                return Err("empty equipment mesh".into());
            }
            if key.starts_with("Head/") {
                head.extend_from_slice(&points);
            }
            meshes.insert(key, points);
        }
        for k in [
            "Shaft/Butt",
            "Shaft/Hosel",
            "Shaft/Grip",
            "Head/Grooves",
            "Hands/Lead",
            "Hands/Trail",
        ] {
            if !meshes.contains_key(k) {
                return Err(format!("missing {k}"));
            }
        }
        let grooves = &meshes["Head/Grooves"];
        let face = grooves.iter().sum::<V>() / grooves.len() as f64;
        Ok(Self { face, head, meshes })
    }
}

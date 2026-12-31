//! Verify the composed USD, not just the values recorded by its author.
//! OpenUSD resolves asset references, transforms and layers with usdcat.
//! Only the approved rig's channel layouts are accepted here.
use super::*;
use crate::{
    camera::{number, xyz, SIGN},
    launch::RADIUS,
    pilot::{
        tool::{channel, usdcat, Tool},
        FACES, FACE_SHA,
    },
};
use glam::{DMat4, DVec3 as V};

const MASK:&str="/World/Lead,/World/ShotBall,/World/PlayerClip/Equipment,/World/PlayerClip/Golfer/Skeleton,/World/PlayerClip/Golfer/ClubAnimation";

fn prim<'a>(usda: &'a str, depth: usize, kind: &str, name: &str) -> Result<&'a str> {
    // usdcat writes canonical USDA with four spaces per nesting level.
    let pad = "    ".repeat(depth);
    let prefix = format!("\n{pad}def {kind} \"{name}\"");
    let body = usda
        .split_once(&prefix)
        .ok_or_else(|| format!("missing USD prim {name}"))?
        .1;
    let body = body
        .split_once(&format!("\n{pad}}}"))
        .ok_or("incomplete USD prim")?
        .0;
    if body
        .lines()
        .take_while(|l| l.trim() != "{")
        .any(|l| l.trim() == "active = false")
    {
        return Err(format!("inactive USD prim {name}"));
    }
    Ok(body)
}

fn value<'a>(s: &'a str, key: &str) -> Result<&'a str> {
    let prefix = format!("{key} = ");
    s.lines()
        .find_map(|l| l.trim().strip_prefix(&prefix))
        .ok_or_else(|| format!("missing USD {key}"))
}

fn scalar(s: &str, key: &str) -> Result<f64> {
    value(s, key)?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| format!("invalid USD {key}"))
}

fn matrix(body: &str) -> Result<DMat4> {
    if value(body, "uniform token[] xformOpOrder")? != r#"["xformOp:transform"]"#
        || body.contains("xformOp:transform.timeSamples")
    {
        return Err("expected a fixed mount matrix".into());
    }
    let flat = value(body, "matrix4d xformOp:transform")?.replace(['(', ')'], "");
    let entries = flat
        .split(',')
        .map(|x| x.trim().parse::<f64>())
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(err)?;
    let matrix = DMat4::from_cols_array(&entries.try_into().map_err(|_| "expected a 4x4 mount")?);
    if !matrix.is_finite() {
        return Err("invalid mount".into());
    }
    Ok(matrix)
}

fn position(track: &[(f64, [f64; 3])], t: f64) -> V {
    let hi = track.partition_point(|(tick, _)| *tick < t);
    if hi == 0 {
        return V::from_array(track[0].1);
    }
    if hi == track.len() {
        return V::from_array(track[hi - 1].1);
    }
    let (a, p) = track[hi - 1];
    let (b, q) = track[hi];
    V::from_array(p).lerp(V::from_array(q), (t - a) / (b - a))
}

pub(crate) fn validate_stage(path: &Path, spec: &Value) -> Result<()> {
    archive::review_frames(spec)?;
    let flat = usdcat(path, Some(MASK))?;
    validate(&flat, spec)
}

fn validate(flat: &str, spec: &Value) -> Result<()> {
    let world = prim(flat, 0, "Xform", "World")?;
    let meta = flat.split_once("\ndef ").ok_or("missing stage metadata")?.0;
    if scalar(meta, "framesPerSecond")? != HZ
        || scalar(meta, "timeCodesPerSecond")? != HZ
        || scalar(meta, "startTimeCode")? != START
        || scalar(meta, "endTimeCode")? != END
        || scalar(meta, "metersPerUnit")? != 1.
        || value(meta, "upAxis")? != r#""Z""#
        || world
            .lines()
            .any(|l| l.starts_with("    uniform token[] xformOpOrder"))
    {
        return Err("incompatible animation clock, units or world transform".into());
    }
    let actor = prim(world, 1, "Xform", "PlayerClip")?;
    let rig = prim(actor, 2, "SkelRoot", "Golfer")?;
    let skeleton = prim(rig, 3, "Skeleton", "Skeleton")?;
    let animation = prim(rig, 3, "SkelAnimation", "ClubAnimation")?;
    if !skeleton.contains("uniform matrix4d[] bindTransforms = [")
        || !skeleton.contains("uniform token[] joints = [")
        || !animation.contains("rotations.timeSamples = {")
        || value(skeleton, "rel skel:animationSource")?
            != "</World/PlayerClip/Golfer/ClubAnimation>"
    {
        return Err("missing articulated Lead player".into());
    }
    let mount = matrix(actor)?;
    prim(actor, 2, "Xform", "Equipment")?;
    let tool = Tool::parse(actor)?;
    let sphere = prim(world, 1, "Sphere", "ShotBall")?;
    if (scalar(sphere, "double radius")? - RADIUS).abs() > 1e-8
        || value(sphere, "uniform token[] xformOpOrder")? != r#"["xformOp:translate"]"#
    {
        return Err("incompatible ball radius or transform".into());
    }
    let track = channel::<3>(sphere, "translate")?;
    if track.first().is_none_or(|k| k.0 > START) || track.last().is_none_or(|k| k.0 < END) {
        return Err("incomplete ball timeline".into());
    }
    let frames = spec["frames"].as_array().ok_or("missing frame labels")?;
    let origin = position(&track, START) - SIGN * xyz(&frames[0]["ball_m"])?;
    let cam = &spec["camera"];
    let axes = &cam["matrix"];
    let expected = DMat4::from_cols(
        (SIGN * xyz(&axes[0])?).extend(0.),
        (SIGN * xyz(&axes[1])?).extend(0.),
        (-SIGN * xyz(&axes[2])?).extend(0.),
        (SIGN * xyz(&cam["eye"])? + origin.with_z(0.)).extend(1.),
    );
    let view = prim(world, 1, "Camera", "Lead")?;
    let focal = 36. * number(&cam["focal"])? / 960.;
    if origin.z.abs() > 1e-6
        || !matrix(view)?.abs_diff_eq(expected, 1e-6)
        || (scalar(view, "float focalLength")? - focal).abs() > focal * 1e-5 + 1e-8
        || scalar(view, "float horizontalAperture")? != 36.
        || scalar(view, "float verticalAperture")? != 20.25
    {
        return Err("USD camera differs from Lead calibration".into());
    }
    if digest(FACES) != FACE_SHA {
        return Err("unexpected face lookup table".into());
    }
    let faces: Value = serde_json::from_slice(FACES).map_err(err)?;
    let key = match spec["head"].as_str() {
        Some("tsi3" | "stealth_plus") => "Driver",
        Some("pro241") => "7i",
        _ => return Err("unknown clubhead".into()),
    };
    let point = xyz(&faces[key])?;
    for f in frames {
        let tick = IMPACT + HZ * number(&f["club_row_s"])?;
        let club = (mount * tool.at(tick)?).transform_point3(point);
        let ball = position(&track, IMPACT + HZ * number(&f["ball_row_s"])?);
        let club_error = club.distance(origin + SIGN * xyz(&f["club_m"])?);
        let ball_error = ball.distance(origin + SIGN * xyz(&f["ball_m"])?);
        if club_error > 1e-6 || ball_error > 1e-6 {
            return Err(format!(
                "USD landmark differs at tick {} (club {club_error} m, ball {ball_error} m)",
                f["tick"]
            ));
        }
    }
    Ok(())
}

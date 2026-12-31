//! Damped shaft and swing-phase response projected onto the measured joint velocities.
//! Segment masses are assumptions. Individual torques cannot be identified from this rig.
use super::*;
use crate::{
    local::geometry::{numbers, prims},
    motion::{Body, Pose, PARENT},
    pilot::tool::usdcat,
    video_club::NAMES,
};
use glam::DQuat as Q;
use motion::{Source, N};
use std::{collections::BTreeMap, fmt::Write};
const HIT: f64 = IMPACT as f64;
type Energy = BTreeMap<&'static str, f64>;

pub fn segment_energy(velocity: &[V; 21], kg: f64) -> Result<Energy> {
    if !kg.is_finite() || kg <= 0. || !velocity.iter().all(|v| v.is_finite()) {
        return Err("need positive mass and finite velocities".into());
    }
    let mut parts = Energy::new();
    let mut segment = |a: usize, b: usize, m: f64, u: f64| {
        let delta = velocity[b] - velocity[a];
        let mut ms = (velocity[a] + u * delta).length_squared() + delta.length_squared() / 12.;
        if a == 0 {
            ms += ((velocity[6] - velocity[10]).length_squared()
                + (velocity[13] - velocity[17]).length_squared())
                / 24.;
        }
        parts.insert(NAMES[a], 0.5 * kg * m * ms);
    };
    segments(&mut segment);
    Ok(parts)
}

/// Approximate adult segment mass and proximal-to-distal centre fraction.
pub(super) fn segments(mut segment: impl FnMut(usize, usize, f64, f64)) {
    segment(0, 3, 0.497, 0.50);
    segment(3, 4, 0.081, 0.80);
    for i in [0, 4] {
        segment(6 + i, 7 + i, 0.028, 0.436);
        segment(7 + i, 8 + i, 0.016, 0.43);
        segment(8 + i, 8 + i, 0.006, 0.);
        segment(13 + i, 14 + i, 0.100, 0.433);
        segment(14 + i, 15 + i, 0.0465, 0.433);
        segment(15 + i, 16 + i, 0.0145, 0.50);
    }
}

#[derive(Clone, Copy)]
pub struct Reaction {
    pub body_j: f64,
    pub work_j: f64,
    pub soil_at: f64,
    pub coupling_s: f64,
    pub recovery_s: f64,
}
fn to_rig(v: V) -> V {
    V::new(v.x, v.z, v.y)
}
impl Reaction {
    /// Returns the time lag in seconds and the free-head displacement in Y-up rig metres.
    pub fn at(self, t: f64, event: &Value) -> Result<(f64, V)> {
        let Self {
            body_j,
            work_j,
            soil_at,
            coupling_s,
            recovery_s,
        } = self;
        let v = point(&event["pre_club_velocity_mps"])?;
        let u = point(&event["post_club_velocity_mps"])?;
        let mass = number(&event["effective_mass_kg"])?;
        let post = number(&event["post_club_j"])?;
        if ![body_j, work_j, soil_at, coupling_s, recovery_s, t]
            .iter()
            .all(|n| n.is_finite())
            || !(0.0..post).contains(&work_j)
            || mass <= 0.
            || body_j <= 0.
            || soil_at < 0.
            || coupling_s <= 0.
            || recovery_s <= 0.
        {
            return Err("invalid post-impact work or inertia".into());
        }
        let short = 1. / (1. / coupling_s + 1. / recovery_s);
        let mut lag = 0.;
        let mut flex = V::ZERO;
        for (start, dv) in [
            (0., u - v),
            (soil_at, u * ((1. - work_j / post).sqrt() - 1.)),
        ] {
            let age = (t - start).max(0.);
            let shift = mass * v.dot(dv) / (2. * body_j + mass * v.length_squared());
            lag -= shift
                * (-recovery_s * (-age / recovery_s).exp_m1() + short * (-age / short).exp_m1());
            flex += age * (-age / coupling_s).exp() * dv;
        }
        Ok((lag, to_rig(flex)))
    }
}

/// Build on a 1/128-frame integer grid so existing keys and one-sided
/// tangent probes survive deduplication exactly.
pub(super) fn clock(variant: bool) -> Vec<f64> {
    let mut ticks = (0..N).map(|i| i as i32 * 128).collect::<Vec<_>>();
    let i = IMPACT as i32 * 128;
    ticks.extend([i - 1, i + 1]);
    if variant {
        for (a, b, step) in [(-1, 1, 8), (1, 5, 16), (5, 10, 64)] {
            ticks.extend((i + a * 128..i + b * 128).step_by(step));
        }
    } else {
        ticks.extend((i - 128..i + 1280).step_by(4));
    }
    ticks.sort_unstable();
    ticks.dedup();
    ticks.into_iter().map(|i| i as f64 / 128.).collect()
}

#[derive(Clone, Copy)]
struct Sample {
    tick: f64,
    grip: Pose,
    local: Body,
    flex: V,
}

pub(super) fn patch(row: &Value, club: &str) -> Result<(V, V)> {
    let (center, b) = face(club, false)?;
    let d = &row["delivery"];
    Ok((
        center + (b.row(2) * number(&d["high_mm"])? - b.row(1) * number(&d["toe_mm"])?) / 1000.,
        b.row(0),
    ))
}
fn tangents(samples: &mut [Sample], arc: &Value, club: &str) -> Result<()> {
    let (contact, _) = patch(arc, club)?;
    let k = samples.partition_point(|s| s.tick < HIT);
    let at = |s: Sample| s.grip.point(contact) + s.flex;
    let h = 1. / 128.;
    for (side, index, key) in [
        (-1., k - 1, "pre_club_velocity_mps"),
        (1., k + 1, "post_club_velocity_mps"),
    ] {
        let target = to_rig(point(&arc["impact_result"][key])?);
        let delta = at(samples[k]) + target * (side * h / FPS) - at(samples[index]);
        let weight = |u: f64| u * (1. - u).powi(2);
        for s in samples.iter_mut() {
            let u = ((s.tick - HIT) * side).clamp(0., 1.);
            s.flex += weight(u) / weight(h) * delta;
        }
    }
    Ok(())
}
fn orientation(q: Q) -> String {
    let [x, y, z, w] = q.as_quat().to_array();
    format!("({w}, {x}, {y}, {z})")
}
pub(super) fn precise(v: V) -> String {
    let [x, y, z] = v.to_array();
    format!("({x}, {y}, {z})")
}
fn channels(dst: &mut String, samples: &[Sample]) -> Result<()> {
    writeln!(
        dst,
        "over \"Golfer\"\n{{\n    over \"ClubAnimation\"\n    {{"
    )?;
    for (attribute, rotation) in [
        ("quatf[] rotations", true),
        ("float3[] translations", false),
    ] {
        writeln!(dst, "        {attribute}.timeSamples = {{")?;
        for s in samples {
            let values = s
                .local
                .iter()
                .map(|pose| {
                    if rotation {
                        orientation(pose.q)
                    } else {
                        export::vec3(pose.p)
                    }
                })
                .collect::<Vec<_>>();
            writeln!(dst, "            {}: [{}],", s.tick, values.join(", "))?;
        }
        writeln!(dst, "        }}")?;
    }
    writeln!(dst, "    }}\n}}\nover \"Equipment\"\n{{")?;
    for (attribute, rotation) in [
        ("quatf xformOp:orient", true),
        ("double3 xformOp:translate", false),
    ] {
        writeln!(dst, "    {attribute}.timeSamples = {{")?;
        for s in samples {
            let v = if rotation {
                orientation(s.grip.q)
            } else {
                precise(s.grip.p)
            };
            writeln!(dst, "        {}: {v},", s.tick)?;
        }
        writeln!(dst, "    }}")?;
    }
    Ok(())
}

fn meshes(original: &Path) -> Result<BTreeMap<String, Vec<V>>> {
    let src = usdcat(original, Some("/Equipment/Head,/Equipment/Shaft"))?;
    let mut parts = BTreeMap::new();
    for p in prims(&src)? {
        let name = p.path.rsplit('/').next().ok_or("missing mesh name")?;
        if p.kind != "Mesh"
            || (!p.path.starts_with("/Equipment/Head/")
                && !matches!(name, "Tube" | "Ferrule" | "Hosel" | "Band"))
        {
            continue;
        }
        let coords = numbers::<f32>(p.get("points")?)?;
        let (xyz, tail) = coords.as_chunks::<3>();
        if !tail.is_empty() || xyz.is_empty() || !coords.iter().all(|v| v.is_finite()) {
            return Err("invalid shaft or head geometry".into());
        }
        parts.insert(
            p.path,
            xyz.iter()
                .map(|v| V::from_array(v.map(f64::from)))
                .collect(),
        );
    }
    Ok(parts)
}

fn geometry(
    dst: &mut String,
    parts: &BTreeMap<String, Vec<V>>,
    keys: &[(f64, V)],
    span: f64,
) -> Result<()> {
    for group in ["Shaft", "Head"] {
        writeln!(dst, "    over \"{group}\"\n    {{")?;
        let prefix = format!("/Equipment/{group}/");
        for (path, vertices) in parts {
            let Some(name) = path.strip_prefix(&prefix) else {
                continue;
            };
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                return Err("unexpected mesh name".into());
            }
            let weights = vertices
                .iter()
                .map(|v| {
                    if name == "Tube" {
                        let q = ((-v.z - 0.141) / span).clamp(0., 1.);
                        q * q * (3. - 2. * q)
                    } else {
                        1.
                    }
                })
                .collect::<Vec<_>>();
            writeln!(dst,"        over \"{name}\"\n        {{\n            point3f[] points.timeSamples = {{")?;
            let mut extent = String::new();
            for &(tick, shift) in keys {
                let mut min = V::splat(f64::INFINITY);
                let mut max = V::splat(f64::NEG_INFINITY);
                write!(dst, "                {tick}: [")?;
                for (i, (&p, &w)) in vertices.iter().zip(&weights).enumerate() {
                    let pos = p + w * shift;
                    min = min.min(pos);
                    max = max.max(pos);
                    if i != 0 {
                        dst.push_str(", ");
                    }
                    dst.push_str(&export::vec3(pos));
                }
                writeln!(dst, "],")?;
                writeln!(
                    extent,
                    "                {tick}: [{}, {}],",
                    export::vec3(min),
                    export::vec3(max)
                )?;
            }
            writeln!(dst,"            }}\n            float3[] extent.timeSamples = {{\n{extent}            }}\n        }}")?;
        }
        writeln!(dst, "    }}")?;
    }
    writeln!(dst, "}}")?;
    Ok(())
}

pub fn write_swing(
    original: &Path,
    output: &Path,
    arc: &Value,
    kg: f64,
    work: f64,
    soil_at: f64,
    variant: Option<&str>,
) -> Result<Value> {
    if arc["impact"] != IMPACT || number(&arc["fps"])? != FPS || output.exists() {
        return Err("expected a fresh file and 240 Hz iron swing".into());
    }
    let src = Source::read(original)?;
    let parts = meshes(original)?;
    let span = parts
        .get("/Equipment/Shaft/Tube")
        .ok_or("missing shaft tube")?
        .iter()
        .map(|p| -p.z)
        .fold(0.0, f64::max)
        - 0.18;
    if span <= 0. || !parts.keys().any(|k| k.starts_with("/Equipment/Head/")) {
        return Err("missing head or invalid shaft span".into());
    }
    let a = src.sample(HIT - 1.)?.body;
    let b = src.sample(HIT + 1.)?.body;
    let energy = segment_energy(&std::array::from_fn(|i| (b[i].p - a[i].p) * (FPS / 2.)), kg)?;
    let body_j = energy.values().sum::<f64>();
    let coupling = if variant.is_some() { 0.001 } else { 0.004 };
    let reaction = Reaction {
        body_j,
        work_j: work,
        soil_at,
        coupling_s: coupling,
        recovery_s: 0.065,
    };
    let mut samples = Vec::new();
    let mut last = -1.;
    for tick in clock(variant.is_some()) {
        let (lag, flex) = reaction.at((tick - HIT) / FPS, &arc["impact_result"])?;
        let t = tick - lag * FPS;
        if t <= last {
            return Err("non-monotone swing response".into());
        }
        last = t;
        samples.push(Sample {
            tick,
            grip: src.sample(t)?.grip,
            local: src.local(t)?,
            flex,
        });
    }
    tangents(&mut samples, arc, variant.unwrap_or("7i"))?;
    let mut keys = Vec::new();
    let mut peak = 0.0f64;
    let mut handle = 0.0f64;
    for sample in &mut samples {
        if !(HIT - 1.0..=HIT + 19.).contains(&sample.tick) {
            continue;
        }
        let mut shift = sample.grip.q.conjugate() * sample.flex;
        let shorten = 0.6 * shift.truncate().length_squared() / span;
        let movement = sample.grip.q * V::Z * (shift.z - shorten);
        sample.grip.p += movement;
        let world = crate::motion::fk(&sample.local);
        for j in [5usize, 9] {
            sample.local[j].p += world[PARENT[j]].q.conjugate() * movement;
        }
        shift.z = shorten;
        keys.push((sample.tick, shift));
        peak = peak.max(shift.length());
        handle = handle.max(movement.length());
    }
    let relative = if variant.is_some() {
        export::relative(original, output.parent().ok_or("missing output folder")?)?
    } else {
        "../Rig/animated/Iron.usdc".to_owned()
    };
    let metadata = if variant.is_some() {
        "    customLayerData = {\n        bool reviewOnly = true\n    }\n"
    } else {
        ""
    };
    let mut dst=format!("#usda 1.0\n(\n{metadata}    subLayers = [@{relative}@]\n    startTimeCode = 0\n    endTimeCode = 592\n    framesPerSecond = 240\n    timeCodesPerSecond = 240\n    metersPerUnit = 1\n    upAxis = \"Y\"\n)\n");
    channels(&mut dst, &samples)?;
    geometry(&mut dst, &parts, &keys, span)?;
    export::save(output, &dst)?;
    Ok(
        json!({"body_mass_kg":kg,"body_segments_j":energy,"body_kinetic_j":body_j,
        "phase_lag_ms":(592.-last)*1000./FPS,"peak_tip_mm":peak*1000.,"peak_handle_mm":handle*1000.,
        "coupling_ms":(coupling*1000.).round() as u64,"recovery_ms":65,"soil_at_ms":soil_at*1000.,"soil_work_j":work,
        "head_after_cut_j":number(&arc["impact_result"]["post_club_j"])?-work}),
    )
}

#[cfg(test)]
mod tests;

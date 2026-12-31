//! Pack only the model inputs and supervised offsets, preserving clip
//! boundaries, event clocks and the parent renderer manifest digest.
use super::*;
use crate::{
    impact::contact::random::Rng,
    venue::flight_study::{
        expansion::native_frames,
        optics::{Camera, CLOCK, NPIXELS},
    },
};
use components::{Background, Candidate};
use sha2::{Digest, Sha256};

pub const ROW_SCHEMA: &str = "dimple-flight-rows-1";
pub type Row = [f32; 26];

fn project(camera: &Camera, p: V) -> [f64; 3] {
    let ray = camera.matrix * (p - camera.eye);
    let scale = camera.focal / ray.z.max(1e-6);
    [
        479.5 + ray.x * scale,
        269.5 - ray.y * scale,
        2. * RADIUS * scale,
    ]
}

/// World-space fixed point, including extrapolation for the last row of
/// the last exposure. The solver always starts at centre-of-frame time.
pub fn targets(camera: &Camera, xyz: &[V], readout: f64) -> Result<Vec<[f64; 3]>> {
    if !readout.is_finite()
        || readout.abs() > 1. / 240.
        || xyz.len() < 2
        || xyz.iter().any(|p| !p.is_finite())
    {
        return Err("invalid projection clock or trajectory".into());
    }
    Ok(xyz
        .iter()
        .enumerate()
        .map(|(i, &p)| {
            let mut target = project(camera, p);
            if readout != 0. {
                for _ in 0..5 {
                    let offset = 240. * readout * ((target[1].clamp(0., 539.) + 0.5) / 540. - 0.5);
                    let j = if offset >= 0. {
                        i.min(xyz.len() - 2)
                    } else {
                        i.saturating_sub(1)
                    };
                    target = project(camera, p + (xyz[j + 1] - xyz[j]) * offset);
                }
            }
            target
        })
        .collect())
}

pub(super) fn examples(
    candidates: &[Candidate],
    target: Option<[f64; 3]>,
    tick: i32,
    limit: usize,
    rng: &mut Rng,
) -> Result<Vec<Row>> {
    let (mut positives, mut negatives) = (Vec::new(), Vec::new());
    for disk in candidates {
        let (x, y, d) = (disk[0], disk[1], disk[2]);
        if d <= 0. || disk.iter().any(|x| !x.is_finite()) {
            return Err("invalid observation candidate".into());
        }
        let mut row = [0f32; 26];
        row[0] = tick as f32;
        for (v, f) in row[1..23].iter_mut().zip(&disk[3..]) {
            *v = *f as f32;
        }
        if let Some([u, v, diameter]) = target {
            let (dx, dy, scale) = (u - x, v - y, diameter / d);
            if dx.hypot(dy) <= (0.31 * diameter).min(3.) && scale > 0.38 && scale < 2.6 {
                row[23..].copy_from_slice(&[dx as f32, dy as f32, scale as f32]);
                positives.push(row);
                continue;
            }
        }
        negatives.push(row);
    }
    if negatives.len() > limit {
        positives.extend(
            rng.sample(negatives.len(), limit)?
                .into_iter()
                .map(|i| negatives[i]),
        );
    } else {
        positives.extend(negatives);
    }
    Ok(positives)
}

pub(super) fn readout(clip: &Value) -> Result<f64> {
    clip.get("readout_s")
        .map(number)
        .transpose()
        .map(|r| r.unwrap_or(0.))
}
pub(super) fn half(exposure: f64, readout: f64) -> f64 {
    (120. * (exposure + readout.abs())).max(if readout == 0. { 0. } else { 1. })
}
pub(super) fn seed(clip: &Value) -> Result<Rng> {
    let id = string(&clip["sha256"])?
        .get(..8)
        .ok_or("invalid image digest")?;
    Ok(Rng::new(u64::from_str_radix(id, 16)?))
}

pub fn training_rows(clip: &Value, frames: &[u8], exposure: f64) -> Result<Vec<Row>> {
    let xyz = list(&clip["centers_m"])?
        .iter()
        .map(crate::venue::point)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let camera = &clip["camera"];
    let stationary = clip["stationary"] == true;
    if xyz.len() != 27
        || camera["width"] != 960
        || camera["height"] != 540
        || !(exposure > 0. && exposure <= 1. / 240.)
        || !xyz
            .iter()
            .take(if stationary { 27 } else { 2 })
            .all(|p| p.abs_diff_eq(xyz[0], 1e-5))
        || frames.len() != 27 * NPIXELS
    {
        return Err("invalid flight, clock or luma dimensions".into());
    }
    let readout = readout(clip)?;
    let targets = targets(&Camera::read(camera)?, &xyz, readout)?;
    let [rx, ry, rd] = targets[0];
    let stop = if clip["first_contact_tick"].is_null() {
        None
    } else {
        let t = number(&clip["first_contact_tick"])?;
        if !(t > 0. && t < 240.) {
            return Err("invalid barrier time".into());
        }
        Some(t)
    };
    let mut rng = seed(clip)?;
    let frames = frames.as_chunks::<NPIXELS>().0;
    let base = Background::new(&frames[0], 960)?;
    let mut rows = Vec::new();
    for ((tick, goal), frame) in CLOCK.zip(targets).zip(frames).skip(1) {
        if tick == 0 || stop.is_some_and(|s| tick as f64 + half(exposure, readout) >= s) {
            continue;
        }
        let rest = stationary || tick < 0;
        let [x, y, _] = goal;
        if !rest && (x - rx).hypot(y - ry) < 0.45 * rd {
            continue;
        }
        let moving = !rest && (0.0..960.).contains(&x) && (0.0..540.).contains(&y);
        rows.extend(examples(
            &base.proposals(frame)?,
            moving.then_some(goal),
            tick,
            if rest { 4 } else { 3 },
            &mut rng,
        )?);
    }
    Ok(rows)
}

pub(super) fn enrolled(data: &Value) -> Result<()> {
    check::require_receipt(&data["scene"])?;
    let signature = match string(&data["schema"])? {
        SCHEMA => crate::package::PLAN_SHA256,
        "dimple-rtx-expansion-v1" => check::EXPANSION_PLAN,
        _ => return Err("unexpected native batch kind".into()),
    };
    if data["expansion_sha256"] != signature
        || data["probe"] != false
        || data["renderer"] != "PathTracing"
        || data["clock_hz"] != 240
        || list(&data["clips"])?.is_empty()
    {
        return Err("expected enrolled native training renders".into());
    }
    Ok(())
}

pub fn pack(manifest: &Path, out: &Path) -> Result<usize> {
    let raw = fs::read(manifest)?;
    let data: Value = serde_json::from_slice(&raw)?;
    enrolled(&data)?;
    let mut offsets = vec![0i32];
    let mut rows = Vec::new();
    let dir = manifest.parent().ok_or("expected capture folder")?;
    for clip in list(&data["clips"])? {
        let frames = native_frames(dir, clip)?;
        let exposure = number(clip.get("exposure_s").unwrap_or(&data["exposure_s"]))?;
        rows.extend(training_rows(clip, &frames, exposure)?);
        offsets.push(i32::try_from(rows.len())?);
    }
    if rows.iter().flatten().any(|v| !v.is_finite()) {
        return Err("invalid native features".into());
    }
    let mut writer = Writer::create(out)?;
    writer.string("schema", ROW_SCHEMA)?;
    writer.string("manifest", &format!("{:x}", Sha256::digest(&raw)))?;
    writer.ints32("offsets", &offsets)?;
    writer.rows_f32("rows", &rows)?;
    writer.finish()?;
    println!(
        "{} clips {} samples {} bytes",
        offsets.len() - 1,
        rows.len(),
        out.metadata()?.len()
    );
    Ok(rows.len())
}
pub fn run(args: &[String]) -> Result<()> {
    let [manifest, file] = args else {
        return Err("usage: lead native-detector-pack MANIFEST OUTPUT.npz".into());
    };
    pack(Path::new(manifest), Path::new(file))?;
    Ok(())
}

//! Historical four-motion, four-venue RTX study. Authenticate its inputs and
//! pair the two frozen field runs without training a replacement detector.
use super::{
    digest, field, fs, json, list, number,
    optics::{self, Camera, NPIXELS, REST},
    point, read, splits, string, write, BTreeMap, BTreeSet, Path, Result, Value, V, VIEWS,
};
use crate::{
    npz::Reader,
    venue::{check, keyed_centers, positions, IMPACT, VENUES},
};
use std::path::PathBuf;
mod report;
pub use report::{build, run};
#[cfg(test)]
mod tests;

pub const IDS: [&str; 4] = ["iron_a", "iron_b", "wedge_a", "wedge_b"];
const CLUBS: [&str; 4] = ["7i", "7i", "PW", "PW"];
const LIGHTS: [&str; 4] = ["day", "dim", "dark", "day"];
const HALF_SHUTTER: f64 = 0.12;
const SIGN: V = V::new(1., -1., 1.);

fn index(keys: &[&str], name: &str) -> Result<usize> {
    keys.iter()
        .position(|&k| k == name)
        .ok_or_else(|| format!("unexpected expansion key {name}").into())
}
pub fn lighting(id: &str, venue: &str) -> Result<&'static str> {
    Ok(LIGHTS[(index(&IDS, id)? + index(&VENUES, venue)?) % 4])
}

pub struct Motion {
    keys: Vec<(f64, V)>,
    anchor: V,
    pub contact: Option<f64>,
    pub room: Option<Value>,
}
impl Motion {
    pub fn open(variants: &Path, venue: &str, id: &str, anchor: V) -> Result<Self> {
        index(&IDS, id)?;
        Self::read_motion(variants, venue, id, anchor)
    }
    pub fn sweep(variants: &Path, venue: &str, id: &str, anchor: V) -> Result<Self> {
        if !matches!(
            id.as_bytes(),
            [b's', b'0', b'0'..=b'9', b'_', b'0'..=b'3']
                | [b's', b'1', b'0'..=b'2', b'_', b'0'..=b'3']
        ) {
            return Err("invalid sweep id".into());
        }
        Self::read_motion(variants, venue, id, anchor)
    }
    fn read_motion(variants: &Path, venue: &str, id: &str, anchor: V) -> Result<Self> {
        index(&VENUES, venue)?;
        let (keys, contact, room) = if matches!(venue, "Home" | "Bay") {
            let data = read(&variants.join(format!("{id}-{venue}.json")))?;
            let contact = number(&data["contacts"][0]["tick"])? - IMPACT as f64;
            let keys = keyed_centers(&data)?
                .into_iter()
                .map(|(t, p)| (t, V::from_array(p)))
                .collect::<Vec<_>>();
            (keys, Some(contact), Some(data))
        } else {
            let data = read(&variants.join(format!("{id}-flight.json")))?;
            let keys = positions(&data)?
                .into_iter()
                .enumerate()
                .map(|(i, p)| (i as f64, anchor + p * SIGN))
                .collect();
            (keys, None, None)
        };
        if keys.first().is_none_or(|p| p.0 > 320.)
            || keys.last().is_none_or(|p| p.0 <= 349.)
            || keys.windows(2).any(|p| p[0].0 >= p[1].0)
        {
            return Err("incomplete or nonmonotone trajectory".into());
        }
        let motion = Self {
            keys,
            anchor,
            contact,
            room,
        };
        if motion.at(IMPACT as f64).distance(anchor) > 1e-7 {
            return Err("ball at contact disagrees with player".into());
        }
        Ok(motion)
    }
    pub fn at(&self, t: f64) -> V {
        let i = self.keys.partition_point(|(tick, _)| *tick < t);
        if i == 0 {
            return self.keys[0].1;
        }
        let (a, p) = self.keys[i - 1];
        let Some(&(b, q)) = self.keys.get(i) else {
            return p;
        };
        p.lerp(q, (t - a) / (b - a))
    }
    pub fn center(&self, t: f64) -> V {
        (self.at(t) - self.anchor) * SIGN + REST
    }
}
pub fn inputs(root: &Path) -> Result<(Value, Value)> {
    let (_, plan) = check::checked_plan(root, check::Collection::Expansion)?;
    let shots = list(&plan["shots"])?;
    if shots.len() != 4
        || shots
            .iter()
            .enumerate()
            .any(|(i, row)| row["id"] != IDS[i] || row["club"] != CLUBS[i])
    {
        return Err("wrong motion family or club".into());
    }
    let mut cameras = read(&root.join("Release/venues.json"))?["cameras"].take();
    let c = &mut cameras["behind"];
    let [right, up, forward]: [Value; 3] = serde_json::from_value(c["matrix"].clone())?;
    c["matrix"] = json!([(-point(&up)?).to_array(), right, forward]);
    c["width"] = json!(960);
    c["height"] = json!(540);
    Ok((plan, cameras))
}

pub fn validate(clip: &Value) -> Result<()> {
    let keys = [
        "id",
        "club",
        "venue",
        "view",
        "light",
        "file",
        "sha256",
        "camera",
        "centers_m",
        "first_contact_tick",
    ];
    let id = string(&clip["id"])?;
    let view = string(&clip["view"])?;
    let venue = string(&clip["venue"])?;
    let cam = &clip["camera"];
    if clip
        .as_object()
        .is_none_or(|c| c.len() != keys.len() || keys.iter().any(|&k| !c.contains_key(k)))
        || !VIEWS.contains(&view)
        || clip["club"] != CLUBS[index(&IDS, id)?]
        || clip["light"] != lighting(id, venue)?
        || clip["file"] != format!("{venue}-{id}-{view}.npz")
    {
        return Err("unexpected RTX capture identity or file".into());
    }
    let camera = Camera::read(cam)?;
    if cam["width"] != 960
        || cam["height"] != 540
        || camera.focal >= 5000.
        || !camera.project(REST).inside
    {
        return Err("expected native camera at visible address".into());
    }
    let path = list(&clip["centers_m"])?
        .iter()
        .map(point)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let tick = &clip["first_contact_tick"];
    if path.len() != 27
        || path[..3].iter().any(|p| !p.abs_diff_eq(REST, 1e-6))
        || path[3].x <= 0.
        || matches!(venue, "Home" | "Bay") == tick.is_null()
        || (!tick.is_null() && !(number(tick)? > 1. && number(tick)? < 240.))
    {
        return Err("unexpected launch geometry or contact timing".into());
    }
    Ok(())
}
fn check_path(clip: &Value, variants: &Path, plan: &Value) -> Result<()> {
    let id = string(&clip["id"])?;
    let shot = &plan["shots"][index(&IDS, id)?];
    let tick = clip["first_contact_tick"].as_f64();
    if let Some(t) = tick {
        let wall_ms = number(&shot["indoor"][string(&clip["venue"])?]["wall_ms"])?;
        if (t - wall_ms * 0.24).abs() > 1e-5 {
            return Err("indoor contact disagrees with the plan".into());
        }
    }
    let arc = read(&variants.join(format!("{id}-flight.json")))?;
    for (t, p) in optics::CLOCK.zip(list(&clip["centers_m"])?) {
        if tick.is_some_and(|stop| t as f64 + HALF_SHUTTER >= stop) {
            break;
        }
        let reference = REST + point(&arc["positions_m"][(IMPACT as i32 + t) as usize])?;
        if !point(p)?.abs_diff_eq(reference, 1e-6) {
            return Err("flight centers disagree with plan".into());
        }
    }
    Ok(())
}

pub(super) fn verified(path: &Path, expected: &Value) -> Result<()> {
    if path.canonicalize().as_deref().ok() != Some(path)
        || !path.is_file()
        || digest(path)? != *expected
    {
        return Err(format!("missing, indirect or changed input {}", path.display()).into());
    }
    Ok(())
}
/// Read only independent luma exposures. Exclude overlays and held replays.
pub fn frames(folder: &Path, clip: &Value) -> Result<Vec<u8>> {
    validate(clip)?;
    native_frames(folder, clip)
}
pub(super) fn native_frames(folder: &Path, clip: &Value) -> Result<Vec<u8>> {
    let file = string(&clip["file"])?;
    if Path::new(file).file_name().and_then(|s| s.to_str()) != Some(file) || !file.ends_with(".npz")
    {
        return Err("expected local NPZ frame archive".into());
    }
    let path = folder.canonicalize()?.join(file);
    verified(&path, &clip["sha256"])?;
    let mut reader = Reader::open(&path)?;
    if !reader.only("frames") {
        return Err("expected a single luma array".into());
    }
    let (shape, raw) = reader.bytes("frames")?;
    if shape != [27, 540, 960] {
        return Err("expected 27 native 8-bit exposures".into());
    }
    if raw
        .as_chunks::<NPIXELS>()
        .0
        .windows(2)
        .any(|pair| pair[0] == pair[1])
    {
        return Err("repeated frame in RTX capture".into());
    }
    Ok(raw)
}
pub fn load_renders(root: &Path, renders: &[(PathBuf, String)]) -> Result<Vec<(PathBuf, Value)>> {
    let (plan, cameras) = inputs(root)?;
    let mut clips = Vec::new();
    let mut seen = BTreeSet::new();
    for (folder, sha) in renders {
        let folder = folder.canonicalize()?;
        let path = folder.join("complete.json");
        verified(&path, &json!(sha))?;
        let manifest = read(&path)?;
        check::require_receipt(&manifest["scene"])?;
        let rows = list(&manifest["clips"])?;
        if manifest["schema"] != "dimple-rtx-expansion-v1"
            || manifest["expansion_sha256"] != check::EXPANSION_PLAN
            || manifest["probe"] != false
            || manifest["renderer"] != "PathTracing"
            || !(1.0..=128.0).contains(&number(&manifest["spp"])?)
            || number(&manifest["clock_hz"])? != 240.
            || number(&manifest["exposure_s"])? != 0.001
            || number(&manifest["readout_s"])? != 0.
            || manifest["shutter_samples"] != 3
            || rows.is_empty()
        {
            return Err("expected complete expansion exposures".into());
        }
        for clip in rows {
            validate(clip)?;
            if clip["camera"] != cameras[string(&clip["view"])?] {
                return Err("capture camera differs from release".into());
            }
            check_path(clip, &root.join("Variants"), &plan)?;
            if !seen.insert(string(&clip["file"])?.to_owned()) {
                return Err("duplicate expansion clip".into());
            }
            clips.push((folder.clone(), clip.clone()));
        }
    }
    if VENUES
        .iter()
        .any(|&v| !clips.iter().any(|(_, c)| c["venue"] == v))
        || ["7i", "PW"]
            .iter()
            .any(|&v| !clips.iter().any(|(_, c)| c["club"] == v))
        || clips
            .iter()
            .map(|(_, c)| c["light"].as_str())
            .collect::<BTreeSet<_>>()
            .len()
            < 2
    {
        return Err("expected all venues, both clubs and varied lighting".into());
    }
    Ok(clips)
}

fn seed(clip: &Value) -> Result<u32> {
    Ok(24_506_000 + index(&IDS, string(&clip["id"])?)? as u32)
}

pub fn inventory(clips: &[(PathBuf, Value)], field_path: &Path) -> Result<(Vec<Value>, Value)> {
    let mut rows = Vec::new();
    for (_, clip) in clips {
        rows.push(
            json!({"dataset":"rtx-expansion","version":"v1","family_id":super::RELEASE,
            "event_id":format!("expansion-{}", string(&clip["id"])?), "seed":seed(clip)?,
            "modality":"rendered","view":clip["view"],"split":"train",
            "variant":format!("{}-{}",string(&clip["venue"])?,string(&clip["light"])?),
            "asset_sha256":clip["sha256"]}),
        );
    }
    let rendered = splits::check(
        &rows,
        &splits::Options {
            three_views: true,
            ..Default::default()
        },
    )?;
    let field = splits::read_rows(field_path)?;
    if !field.iter().any(|r| r["modality"] == "phone")
        || field.iter().any(|r| {
            r["split"] != "dev" || (r["modality"] != "phone" && r["modality"] != "monitor")
        })
    {
        return Err("only field development inventories are allowed".into());
    }
    rows.extend(field);
    let mut audit = splits::check(&rows, &splits::Options::default())?;
    audit["three_view_groups"] = rendered["three_view_groups"].clone();
    Ok((rows, audit))
}

fn label(
    clip: &Value,
    camera: &Camera,
    candidates: optics::Candidates,
) -> Result<Vec<optics::Example>> {
    let stop = clip["first_contact_tick"].as_f64();
    let mut examples = Vec::new();
    let mut negatives = BTreeMap::<usize, Vec<_>>::new();
    for (tick, item) in candidates {
        if stop.is_some_and(|t| tick as f64 + HALF_SHUTTER >= t) {
            continue;
        }
        let p = camera.project(point(&clip["centers_m"][tick + 2])?);
        let error = p.pixel.distance(item.pixel);
        let size = 2. * p.radius;
        if error <= 3f64.min(0.29 * size)
            && p.pixel.min_element() >= 0.
            && p.pixel.x < 960.
            && p.pixel.y < 540.
        {
            let d = p.pixel - item.pixel;
            examples.push((item.features, Some([d.x, d.y, size / item.diameter])));
        } else if error > 0.75 * size {
            negatives
                .entry(tick)
                .or_default()
                .push((item.features, None));
        }
    }
    let mut rng = crate::impact::contact::random::Rng::from_words([
        seed(clip)?,
        index(&VIEWS, string(&clip["view"])?)? as u32,
        index(&VENUES, string(&clip["venue"])?)? as u32,
        index(&LIGHTS, string(&clip["light"])?)? as u32,
    ]);
    for pool in negatives.values() {
        examples.extend(
            rng.permutation(pool.len())
                .into_iter()
                .take(4)
                .map(|i| pool[i]),
        );
    }
    Ok(examples)
}
/// Project the labelled trajectory only after the optical detector has seen
/// the entire exposure. Drop any shutter overlapping the indoor collision.
pub fn examples(clip: &Value, pixels: &[u8]) -> Result<(&'static str, Vec<optics::Example>)> {
    validate(clip)?;
    if pixels.len() != 27 * NPIXELS {
        return Err("wrong capture geometry".into());
    }
    let camera = Camera::read(&clip["camera"])?;
    let (offers, arm) = optics::candidates(
        &camera,
        &optics::CLOCK.collect::<Vec<_>>(),
        pixels.as_chunks::<NPIXELS>().0.iter(),
    )?;
    Ok((arm, label(clip, &camera, offers)?))
}

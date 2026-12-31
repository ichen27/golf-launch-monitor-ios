//! Paired synthetic windows. Paint randomization has an independent seed and
//! can only apply to portrait training windows in a separately marked archive.
use super::{
    capture, identifiers,
    scene::{self, Appearance, Frame, Renderer, Swing},
    station, Camera, Digest, Path, Result, Sha256, Value, METRICS,
};
use crate::impact::contact::random::Rng;
use jpeg_encoder::{ColorType, Encoder};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader},
};

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}

pub fn foam_appearance(key: &str) -> Appearance {
    let digest = Sha256::digest(format!("portrait-foam-v1/{key}").as_bytes());
    let mut rng = Rng::new(u64::from_be_bytes(digest[..8].try_into().unwrap()));
    let (s, v) = if rng.uniform() < 0.75 {
        (0.45 + 0.53 * rng.uniform(), 0.6 + 0.4 * rng.uniform())
    } else {
        (
            0.08 * rng.uniform(),
            if rng.uniform() < 0.5 {
                0.06 + 0.24 * rng.uniform()
            } else {
                0.85 + 0.15 * rng.uniform()
            },
        )
    };
    let warmth = -0.2 + 0.4 * rng.uniform();
    let gain = 0.58 + 0.64 * rng.uniform();
    let h = rng.uniform() * 6.;
    let f = h.fract();
    let (p, q, t) = (v * (1. - s), v * (1. - s * f), v * (1. - s * (1. - f)));
    let paint = match h as usize {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    };
    Appearance {
        paint,
        illuminant: [gain * (1. + warmth), gain, gain * (1. - warmth)],
        shade_edge: if rng.uniform() < 0.25 {
            0.06 + 0.84 * rng.uniform()
        } else {
            0.
        },
        surface_kind: [0, 0, 0, 2, 4, 5][rng.index(6)],
        mat_gain: std::array::from_fn(|_| 0.65 + 0.65 * rng.uniform()),
    }
}

pub fn read_events(path: &Path) -> Result<Vec<Value>> {
    let mut ids = BTreeSet::new();
    let mut families = BTreeMap::new();
    let mut strikes = BTreeMap::new();
    let mut events = vec![];
    let reader = BufReader::new(fs::File::open(path).map_err(error)?);
    for line in reader.lines() {
        let e = crate::impact::evidence::parse(line.map_err(error)?.as_bytes())?;
        let split = e["split"]
            .as_str()
            .filter(|v| matches!(*v, "train" | "dev" | "test"))
            .ok_or("unknown event split")?;
        let id = e["id"]
            .as_str()
            .filter(|v| !v.is_empty())
            .ok_or("invalid event ID")?;
        if !ids.insert(id.to_owned()) {
            return Err("duplicate event ID".into());
        }
        let family = e["family"].as_str().unwrap_or(id).to_owned();
        let key = capture::club_name(e["club"].as_str().ok_or("missing club")?)?;
        let tee = scene::event_tee(&e)?.unwrap_or(0.);
        Swing::engine(&e, 0, tee, false)?;
        let mut strike = vec![key];
        for k in &METRICS[3..10] {
            strike.push(format!("{:.7}", scene::number(&e["delivery"], k)?));
        }
        for x in scene::shot(&e)? {
            strike.push(format!("{x:.7}"));
        }
        for token in &mut strike {
            if token == "-0.0000000" {
                *token = "0.0000000".into();
            }
        }
        if families
            .insert(family, split.to_string())
            .is_some_and(|s| s != split)
            || strikes
                .insert(strike, split.to_string())
                .is_some_and(|s| s != split)
        {
            return Err(format!("shot family crosses splits at {id}"));
        }
        events.push(e);
    }
    if events.is_empty() {
        return Err("no engine events".into());
    }
    Ok(events)
}

pub struct Window {
    pub key: String,
    pub meta: Value,
    pub jpeg: Vec<u8>,
    pub answer: Value,
}
pub type StationOverride<'a> = dyn FnMut(Camera, f64) -> Result<(Camera, f64)> + 'a;

pub fn render_window(
    renderer: &Renderer,
    event: &Value,
    mode: &str,
    miss: bool,
    lateral: Option<f64>,
    custom: Option<&mut StationOverride<'_>>,
    foam_colors: bool,
) -> Result<Window> {
    let viewpoint = station(mode)?;
    if foam_colors && (mode != "portrait" || event["split"] != "train") {
        return Err("foam colors are for portrait training only".into());
    }
    let key = identifiers(event, miss)?;
    let mut rng = Rng::new(u64::from_str_radix(&key[..15], 16).map_err(error)?);
    let scan = 0.00415 * rng.uniform();
    let mut camera = Camera::draw(mode, &mut rng, scan, lateral)?;
    let indoor = rng.index(2) != 0;
    let exposure = 0.00028 + ((if indoor { 0.0026 } else { 0.0012 }) - 0.00028) * rng.uniform();
    let phase = -1. + 2. * rng.uniform();
    let mut tee = if event["club"] == "Driver" { 0.035 } else { 0. };
    let override_tee = custom.is_some();
    if let Some(change) = custom {
        if mode != "portrait" || lateral.is_some() {
            return Err("station override requires an upright camera".into());
        }
        (camera, tee) = change(camera, tee)?;
    }
    let seed = 10000 + rng.index(890000) as u32;
    let swing = Swing::engine(event, seed, tee, miss)?;
    let [x, y, _] = camera.project(swing.origin);
    let address = [x + 0.85 * rng.normal(), y + 0.85 * rng.normal()];
    let [left, top] = camera.crop_at(address);
    let offset = [left as usize, top as usize];
    let appearance = if foam_colors {
        foam_appearance(&key)
    } else {
        Appearance::default()
    };
    let frame = Frame {
        indoor,
        seed,
        exposure,
        crop: Some(offset),
        marking: if foam_colors { 5 } else { 4 },
        venue: if indoor { 2 } else { 0 },
        clutter: 1,
        sideways: mode == "portrait",
        appearance,
        ..Frame::default()
    };
    let mut pixels = Vec::with_capacity(16 * 192 * 464);
    let mut dots = vec![];
    for i in -6..10 {
        let t = (i as f64 + phase) / 240.;
        let rgba = renderer.frame(&camera, &swing, t, frame)?;
        if rgba.len() != 464 * 192 {
            return Err("expected 464 by 192 crops".into());
        }
        pixels.extend(rgba.into_iter().map(|[r, g, b, _]| {
            ((9798 * r as u32 + 19235 * g as u32 + 3735 * b as u32 + 16384) >> 15) as u8
        }));
        let [u, v, diameter] = swing.projected_ball(&camera, t);
        dots.push([u - left, v - top, diameter]);
    }
    let mut jpeg = vec![];
    Encoder::new(&mut jpeg, 88)
        .encode(&pixels, 464, 192 * 16, ColorType::Luma)
        .map_err(error)?;
    let club = capture::club_name(event["club"].as_str().ok_or("missing club")?)?;
    let mut meta = json!({"mode":mode,"station":viewpoint,"club":club,"eye":camera.eye.to_array(),
        "matrix":camera.matrix.transpose().to_cols_array_2d(),"focal":camera.focal,"offset":offset,
        "address":[address[0]-left,address[1]-top],"scan":scan,"exposure":exposure});
    if override_tee {
        meta["teeMM"] = json!((tee * 1000.).round_ties_even() as i32);
    }
    let mut labels = vec![];
    for (i, key) in METRICS.iter().enumerate() {
        let d = match i {
            3..10 => &event["delivery"],
            12.. => event,
            _ => &event["launch"],
        };
        labels.push(scene::number(d, key)?);
    }
    let mut answer = json!({"family":event["family"],"shape":event["shape"],"indoor":indoor,"miss":miss,"dots":dots,
        "phase":phase,"values":(!miss).then_some(labels)});
    if foam_colors {
        answer["foamAppearance"] = json!(appearance);
    }
    Ok(Window {
        key,
        meta,
        jpeg,
        answer,
    })
}

pub fn materialize(
    source: &Path,
    root: &Path,
    mode: &str,
    start: usize,
    step: usize,
    limit: usize,
    foam_colors: bool,
) -> Result<()> {
    station(mode)?;
    if start >= step || limit == 0 {
        return Err("expected nonnegative shard below step and positive event limit".into());
    }
    if foam_colors && mode != "portrait" {
        return Err("foam colors are for portrait training only".into());
    }
    let root = root.join(mode);
    let marker = root.join("foam-colors-v1");
    if marker.exists() != foam_colors {
        if !foam_colors || root.join("inputs/train").exists() {
            return Err("use a separate output directory for foam colors".into());
        }
        fs::create_dir_all(&root).map_err(error)?;
        fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(&marker)
            .map_err(error)?;
    }
    let renderer = Renderer::new(464, 192, true)?;
    for split in ["train", "dev", "test"] {
        let inputs = root.join("inputs").join(split);
        let answers = root.join("answers").join(split);
        let events = read_events(&source.join(format!("{split}.jsonl")))?;
        fs::create_dir_all(&inputs).map_err(error)?;
        fs::create_dir_all(&answers).map_err(error)?;
        for i in (start..events.len().min(limit)).step_by(step) {
            let event = &events[i];
            if event["split"] != split {
                return Err("inconsistent event split".into());
            }
            for miss in [false, true]
                .into_iter()
                .take(if i % 10 == 0 { 2 } else { 1 })
            {
                let key = identifiers(event, miss)?;
                let truth = answers.join(format!("{key}.json"));
                let image = inputs.join(format!("{key}.jpg"));
                let meta = inputs.join(format!("{key}.json"));
                if truth.exists() {
                    if !image.is_file() || !meta.is_file() {
                        return Err("incomplete paired camera window".into());
                    }
                    continue;
                }
                let window = render_window(
                    &renderer,
                    event,
                    mode,
                    miss,
                    None,
                    None,
                    foam_colors && split == "train",
                )?;
                fs::write(image, window.jpeg).map_err(error)?;
                fs::write(meta, window.meta.to_string()).map_err(error)?;
                fs::write(truth, window.answer.to_string()).map_err(error)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;

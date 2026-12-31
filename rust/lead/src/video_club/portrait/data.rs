//! Five-frame upright camera crops. Labels stay outside the input tree.
use super::*;
use crate::{
    impact::contact::random::Rng,
    portrait::stations,
    spin_evidence::dual::{
        identifiers,
        scene::{Frame, Renderer, Swing},
        Camera,
    },
};
use jpeg_encoder::{ColorType, Encoder};
use std::{
    fs::File,
    process::{Command, Stdio},
};
pub const H: usize = 88;
pub const W: usize = 160;
const WIDTH: usize = 464;
const HEIGHT: usize = 256;
pub fn visible_center(mask: &[u8], width: usize) -> Option<[f64; 2]> {
    if width == 0 || mask.is_empty() || !mask.len().is_multiple_of(width) {
        return None;
    }
    let (mut mass, mut x, mut y) = (0u64, 0u64, 0u64);
    for (i, &v) in mask.iter().enumerate() {
        if v == 0 {
            continue;
        }
        let u = i % width;
        if i < width || i >= mask.len() - width || u == 0 || u == width - 1 {
            return None;
        }
        let a = v as u64;
        mass += a;
        x += a * u as u64;
        y += a * (i / width) as u64;
    }
    (mass >= 255 * 25).then(|| [x as f64 / mass as f64, y as f64 / mass as f64])
}
pub fn patch(pixels: &[u8], address: [f64; 2]) -> Result<(Vec<u8>, [usize; 2])> {
    if pixels.len() != 5 * WIDTH * HEIGHT || address.iter().any(|x| !x.is_finite()) {
        return Err("expected five extended portrait frames".into());
    }
    let left = (address[0].floor() - 176.).clamp(0., (WIDTH - 2 * W) as f64) as usize;
    let top = (address[1].floor() - 66.).clamp(0., (HEIGHT - 2 * H) as f64) as usize;
    let mut out = Vec::with_capacity(5 * W * H);
    for frame in pixels.as_chunks::<{ WIDTH * HEIGHT }>().0 {
        for i in 0..H {
            let row = (top + 2 * i) * WIDTH + left;
            for j in 0..W {
                let p = row + 2 * j;
                let sum = [p, p + 1, p + WIDTH, p + WIDTH + 1]
                    .map(|k| u16::from(frame[k]))
                    .iter()
                    .sum::<u16>();
                out.push(((sum + 2) / 4) as u8);
            }
        }
    }
    Ok((out, [left, top]))
}
pub fn read_input(path: &Path) -> Result<(Value, Vec<u8>)> {
    use zune_core::{colorspace::ColorSpace, options::DecoderOptions};
    use zune_jpeg::JpegDecoder;
    let file = path.with_extension("jpg");
    let pixels = if file.exists() {
        let options = DecoderOptions::default()
            .set_max_width(WIDTH)
            .set_max_height(5 * HEIGHT)
            .jpeg_set_out_colorspace(ColorSpace::Luma);
        let mut decoder = JpegDecoder::new_with_options(
            BufReader::new(File::open(file).map_err(error)?),
            options,
        );
        decoder.decode_headers().map_err(error)?;
        if decoder.dimensions() != Some((WIDTH, 5 * HEIGHT)) {
            return Err("invalid upright JPEG dimensions".into());
        }
        decoder.decode().map_err(error)?
    } else {
        fs::read(path.with_extension("gray")).map_err(error)?
    };
    if pixels.len() != 5 * HEIGHT * WIDTH {
        return Err("incomplete five-frame luma input".into());
    }
    Ok((read(path)?, pixels))
}
pub fn input_ids(folder: &Path) -> Result<Vec<String>> {
    Ok(keys(folder, "json")?.into_iter().collect())
}
pub fn partition<T: Ord + Clone>(keys: &[T], fold: usize) -> Vec<T> {
    let mut keys = keys.to_vec();
    keys.sort();
    keys.into_iter()
        .enumerate()
        .filter_map(|(i, k)| (i % 4 == fold).then_some(k))
        .collect()
}
pub struct TrainingSet {
    pub pixels: Vec<u8>,
    pub centers: Vec<[[f32; 2]; 5]>,
}
pub fn training_set(folder: &Path, seen: &mut BTreeSet<String>) -> Result<TrainingSet> {
    let inputs = folder.join("inputs");
    let answers = folder.join("answers");
    let ids = keys(&answers, "json")?;
    if ids.is_empty() || ids != keys(&inputs, "json")? || ids != keys(&inputs, "jpg")? {
        return Err("unpaired images and labels".into());
    }
    let mut groups = BTreeSet::new();
    let mut pixels = Vec::with_capacity(ids.len() * 5 * H * W);
    let mut targets = Vec::with_capacity(ids.len());
    for id in ids {
        let label = read(&answers.join(format!("{id}.json")))?;
        let family = text(&label["family"])?;
        if family.is_empty() || seen.contains(family) {
            return Err("shot family reused across datasets".into());
        }
        groups.insert(family.to_owned());
        let (meta, frames) = read_input(&inputs.join(format!("{id}.json")))?;
        let (crop, [x, y]) = patch(&frames, parse(&meta["address"])?)?;
        pixels.extend(crop);
        let pts = centers(&label, P::splat(-999.))?;
        targets.push(pts.map(|p| [(p.x - x as f64) as f32, (p.y - y as f64) as f32]));
    }
    seen.extend(groups);
    Ok(TrainingSet {
        pixels,
        centers: targets,
    })
}
pub struct Sample {
    pub id: String,
    pub jpeg: Vec<u8>,
    pub meta: Value,
    pub label: Value,
}
const VIEWS: [&str; 4] = ["inward-low", "inward-level", "normal", "varied"];
fn draw(renderer: &Renderer, event: &Value, view: &str, miss: bool) -> Result<Sample> {
    let id = identifiers(event, miss)?;
    let mut rng = Rng::new(u64::from_str_radix(&id[..15], 16).map_err(error)?);
    let scan = 0.00415 * rng.uniform();
    let cam = Camera::draw("portrait", &mut rng, scan, None)?;
    let indoor = rng.index(2) != 0;
    let exposure = 0.00028 + ((if indoor { 0.0026 } else { 0.0012 }) - 0.00028) * rng.uniform();
    let phase = -1. + 2. * rng.uniform();
    let tee = if event["club"] == "Driver" { 0.035 } else { 0. };
    let family = text(&event["family"])?;
    let (cam, tee) = if view == "varied" {
        stations::pose(
            cam,
            tee,
            u64::from_str_radix(family.get(..12).ok_or("station family")?, 16).map_err(error)?,
        )
    } else {
        stations::frame_pose(cam, tee, view)?
    };
    let seed = 10000 + rng.index(890000) as u32;
    let swing = Swing::engine(event, seed, tee, miss)?;
    let [x, y, _] = cam.project(swing.origin);
    let address = [x + 0.85 * rng.normal(), y + 0.85 * rng.normal()];
    let [left, top] = cam.crop_at(address);
    let offset = [left as usize, top as usize];
    let frame = Frame {
        indoor,
        seed,
        exposure,
        crop: Some(offset),
        marking: 4,
        venue: if indoor { 2 } else { 0 },
        clutter: 1,
        sideways: true,
        label_head: true,
        ..Default::default()
    };
    let mut pixels = Vec::with_capacity(5 * WIDTH * HEIGHT);
    let height = HEIGHT.min(cam.height - offset[1]);
    let mut centers = vec![];
    for t in -6..=-2 {
        let rgba = renderer.frame(&cam, &swing, (t as f64 + phase) / 240., frame)?;
        if rgba.len() != HEIGHT * WIDTH {
            return Err("expected 464 by 256 crops".into());
        }
        let mask: Vec<_> = rgba[..height * WIDTH].iter().map(|p| p[3]).collect();
        centers.push(visible_center(&mask, WIDTH));
        for i in 0..HEIGHT {
            let start = i.min(height - 1) * WIDTH;
            pixels.extend(rgba[start..start + WIDTH].iter().map(|&[r, g, b, _]| {
                ((9798 * r as u32 + 19235 * g as u32 + 3735 * b as u32 + 16384) >> 15) as u8
            }));
        }
    }
    let mut jpeg = Vec::new();
    Encoder::new(&mut jpeg, 88)
        .encode(&pixels, WIDTH as u16, (5 * HEIGHT) as u16, ColorType::Luma)
        .map_err(error)?;
    let meta = json!({"address":[address[0]-left,address[1]-top],"eye":cam.eye.to_array(),"matrix":cam.matrix.transpose().to_cols_array_2d(),"focal":cam.focal,"scan":scan,"offset":offset,"exposure":exposure,"teeMM":(tee*1000.).round_ties_even() as i64});
    let delivery = if miss {
        None
    } else {
        Some(
            DELIVERY
                .iter()
                .map(|k| number(&event["delivery"][k]))
                .collect::<Result<Vec<_>>>()?,
        )
    };
    let label = json!({"family":family,"miss":miss,"club":event["club"],"view":view,"centers":centers,"delivery":delivery});
    Ok(Sample {
        id,
        jpeg,
        meta,
        label,
    })
}
pub fn generate_archived(
    root: &Path,
    split: &str,
    count: usize,
    paired: bool,
    start: usize,
) -> Result<()> {
    if !matches!(split, "train" | "dev" | "test")
        || !(4000..10000).contains(&start)
        || !(1..=10000 - start).contains(&count)
        || paired && split != "test"
    {
        return Err("invalid station split".into());
    }
    let folder = root.join(split);
    if folder.exists() {
        return Err("station output exists".into());
    }
    let renderer = Renderer::new(WIDTH, HEIGHT, true)?;
    fs::create_dir_all(root).map_err(error)?;
    let tmp = tempfile::tempdir_in(root).map_err(error)?;
    let inputs = tmp.path().join("inputs");
    let answers = tmp.path().join("answers");
    for dir in [&inputs, &answers] {
        fs::create_dir(dir).map_err(error)?
    }
    let code = r#"import {stationEvent} from './course/engine/spin-pilot.js';
        for(let i=0;i<Number(process.argv[2]);i++)
        console.log(JSON.stringify(stationEvent(process.argv[1], Number(process.argv[3])+i)));"#;
    let mut child = Command::new("node")
        .args([
            "--input-type=module",
            "-e",
            code,
            split,
            &count.to_string(),
            &start.to_string(),
        ])
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .stdout(Stdio::piped())
        .spawn()
        .map_err(error)?;
    let lines = BufReader::new(child.stdout.take().ok_or("station stream")?).lines();
    let check = (|| -> Result<()> {
        let mut n = 0;
        for (i, line) in lines.enumerate() {
            let event: Value = serde_json::from_str(&line.map_err(error)?).map_err(error)?;
            let family = text(&event["family"])?;
            let select = usize::from_str_radix(
                family
                    .get(family.len().saturating_sub(4)..)
                    .ok_or("bad family")?,
                16,
            )
            .map_err(error)?
                % 4;
            for (j, view) in VIEWS.into_iter().enumerate() {
                if !paired && j != select {
                    continue;
                }
                for miss in [false, true]
                    .into_iter()
                    .take(if i % 10 == 0 { 2 } else { 1 })
                {
                    let s = draw(&renderer, &event, view, miss)?;
                    let key = format!("{}-{j}", s.id);
                    fs::write(inputs.join(format!("{key}.jpg")), s.jpeg).map_err(error)?;
                    save_json(&inputs.join(format!("{key}.json")), &s.meta)?;
                    save_json(&answers.join(format!("{key}.json")), &s.label)?;
                }
            }
            n += 1;
        }
        if n != count {
            return Err("incomplete station split".into());
        }
        Ok(())
    })();
    if check.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(error)?;
    check?;
    if !status.success() {
        return Err("station event generator failed".into());
    }
    fs::rename(tmp.path(), folder).map_err(error)
}

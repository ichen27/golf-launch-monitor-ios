//! Archived 192 px calibration studies. Write each panel from validated Kit
//! renders only. The renderer receives an anonymous scene with camera poses,
//! never the event dictionary, role allocation, delivery or reference tracks.
use super::*;
use crate::{
    npz::Writer,
    rtx::kit::Service,
    venue::temporal::{plan::control, stream::VIEWS},
    zones::{self, SIDE, SIZE},
};
use dimple_ios_tools::data::{load, write_new};
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs::{self, File},
    io::{BufReader, Write as IoWrite},
};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Study {
    Tee,
    Chronological,
}
impl Study {
    fn frames(self) -> usize {
        if self == Self::Tee {
            7
        } else {
            27
        }
    }
    fn panel(self) -> usize {
        if self == Self::Tee {
            22
        } else {
            40
        }
    }
    fn shape(self) -> Vec<usize> {
        if self == Self::Tee {
            vec![22, 2, 7, 3, SIDE, SIDE, 3]
        } else {
            vec![40, 27, 3, SIDE, SIDE, 3]
        }
    }
    fn stride(self) -> usize {
        if self == Self::Tee {
            6
        } else {
            8
        }
    }
}
struct Schedule {
    poses: Vec<(f64, Value)>,
    slots: Vec<usize>,
    direct: usize,
}
fn sequence(shot: &Value, study: Study, first: bool) -> Result<Schedule> {
    let id = text(&shot["id"])?;
    if id.len() != 24 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("expected a 24 digit opaque token".into());
    }
    let frames = shot["frames"]
        .as_array()
        .filter(|v| v.len() == study.frames())
        .ok_or("incomplete shot bank")?;
    let height = tee_height("", shot)?;
    if shot.get("tee_mm").is_none() || (point(&frames[0]["ball"])?.z - RADIUS - height).abs() > 1e-7
    {
        return Err("inconsistent visible clearance".into());
    }
    if !matches!(text(&shot["ball"])?, "white" | "orange" | "yellow")
        || value(&shot["light"])? <= 0.
    {
        return Err("invalid lighting or cover".into());
    }
    for view in VIEWS {
        camera(view, &shot["cameras"][view], true, 500.)?;
    }
    let mut poses = Vec::new();
    let mut slots = Vec::new();
    let mut push = |pose: Value, slot: usize| {
        poses.push(((poses.len() + 1) as f64, pose));
        slots.push(slot);
    };
    if study == Study::Tee {
        let reverse = u128::from_str_radix(id, 16).map_err(|e| e.to_string())? % 2 == 1;
        let offset = value(&shot["miss_offset"])?;
        for miss in [reverse, !reverse] {
            for (j, p) in frames.iter().enumerate() {
                let frame = if miss {
                    control(p, &frames[0], offset).map_err(|e| e.to_string())?
                } else {
                    p.clone()
                };
                push(frame, j + usize::from(miss) * 7);
            }
        }
    } else {
        for (j, p) in frames.iter().enumerate() {
            push(p.clone(), j);
            if first && matches!(j, 1 | 4 | 18) {
                push(p.clone(), j)
            }
        }
    }
    Ok(Schedule {
        poses,
        slots,
        direct: if study == Study::Tee { 14 } else { 27 },
    })
}
fn overlay(plan: &Value, shot: &Value, samples: &[(f64, Value)]) -> Result<String> {
    let h = tee_height("", shot)?;
    let visible = if h == 0. { "invisible" } else { "inherited" };
    let color = tuple(cover(text(&shot["ball"])?, false)?);
    let (gain, _, _) = background::radiance(text(&plan["scene"]["lighting"])?)?;
    let power = (gain as f32) as f64 * 850. * value(&shot["light"])?;
    let mut layer = format!(
        r#"#usda 1.0
(
    subLayers = [@../base.usda@]
    defaultPrim = "World"
    startTimeCode = 1
    endTimeCode = {}
    framesPerSecond = 240
    timeCodesPerSecond = 240
    metersPerUnit = 1
    upAxis = "Z"
)
over "World" {{
    over "Tee" {{
        double height = {}
        double3 xformOp:translate = (0, 0, {})
        token visibility = "{visible}"
    }}
    over "Sky" {{
        float inputs:intensity = {power}
    }}
    over "Looks" {{
        over "Cover" {{
            over "Surface" {{
                color3f inputs:diffuseColor = {color}
            }}
        }}
    }}
"#,
        samples.len(),
        h.max(0.0001),
        h / 2.
    );
    for view in VIEWS {
        layer.push_str(&camera(view, &shot["cameras"][view], true, 500.)?)
    }
    let wood = equipment::scale(text(&plan["club"])?).is_some();
    for (name, ops) in ["Ball", "Head", "Shaft"]
        .into_iter()
        .zip(motion(samples, wood)?)
    {
        writeln!(layer, "over \"{name}\" {{\n{ops}\n}}").unwrap();
    }
    layer.push_str("}\n");
    Ok(layer)
}
fn classify(rgb: &[u8], stride: usize) -> Result<()> {
    if rgb.len() != SIZE {
        return Err("incomplete camera product".into());
    }
    let (mut sum, mut squares, mut n) = (0., 0., 0.);
    for y in (0..SIDE).step_by(stride) {
        for x in (0..SIDE).step_by(stride) {
            let i = (y * SIDE + x) * 3;
            for &v in &rgb[i..i + 3] {
                let q = f64::from(v);
                sum += q;
                squares += q * q;
                n += 1.;
            }
        }
    }
    if squares / n - (sum / n) * (sum / n) <= 4. {
        return Err("blank camera product".into());
    }
    Ok(())
}
fn consume(
    seq: &Schedule,
    study: Study,
    mut read: impl FnMut(usize, usize) -> Result<Vec<u8>>,
) -> Result<Vec<u8>> {
    let mut bytes = vec![0; seq.direct * 3 * SIZE];
    let mut seen = vec![false; seq.direct];
    for (frame, &slot) in seq.slots.iter().enumerate() {
        for view in 0..3 {
            let image = read(view, frame + 1)?;
            classify(&image, study.stride())?;
            let index = (slot * 3 + view) * SIZE;
            let target = &mut bytes[index..index + SIZE];
            if seen[slot] {
                let delta = image
                    .iter()
                    .zip(target.iter())
                    .map(|(a, b)| usize::from(a.abs_diff(*b)))
                    .sum::<usize>();
                if delta > 12 * SIZE {
                    return Err("unsettled render product".into());
                }
            } else {
                target.copy_from_slice(&image)
            }
        }
        seen[slot] = true;
    }
    if seen.contains(&false) {
        return Err("missing pose".into());
    }
    Ok(bytes)
}
fn read_png(path: &Path) -> Result<Vec<u8>> {
    let info = path.symlink_metadata().map_err(|e| e.to_string())?;
    if !info.is_file() || info.len() > 8 * (SIDE * SIDE) as u64 {
        return Err("expected bounded regular PNG".into());
    }
    let mut reader =
        png::Decoder::new(BufReader::new(File::open(path).map_err(|e| e.to_string())?))
            .read_info()
            .map_err(|e| e.to_string())?;
    let meta = reader.info();
    if meta.width != SIDE as u32
        || meta.height != SIDE as u32
        || meta.bit_depth != png::BitDepth::Eight
        || !matches!(meta.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
        || meta.animation_control.is_some()
    {
        return Err("expected 192x192 RGB or RGBA PNG".into());
    }
    let mut raw = vec![0; reader.output_buffer_size().ok_or("oversized PNG")?];
    let output = reader.next_frame(&mut raw).map_err(|e| e.to_string())?;
    Ok(raw[..output.buffer_size()]
        .chunks_exact(output.color_type.samples())
        .flat_map(|p| p[..3].iter().copied())
        .collect())
}
fn request(dir: &Path, view: &str, n: usize, spp: usize) -> Result<Value> {
    let input = dir
        .to_str()
        .filter(|s| !s.contains(['\n', '\r', '\\', '@']))
        .ok_or("unsupported capture path")?;
    let url = input
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'/' | b'.' | b'-' | b'~') {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect::<String>();
    Ok(
        json!({"usd_file":format!("file:{url}/scene.usda"),"render_settings":{
        "camera":format!("/World/{view}"),"range_type":0,"fps":240,"start_frame":1,"end_frame":n,"capture_every_nth_frames":1,
        "res_width":SIDE,"res_height":SIDE,"spp_per_iteration":spp,"path_trace_spp":spp,
        "ptmb_subframes_per_frame":1,"ptmb_fso":0.,"ptmb_fsc":0.,
        "output_folder":format!("{input}/{view}"),"file_name":"sharp","file_name_num_pattern":".####",
        "file_type":".png","save_alpha":false,"hdr_output":false,"overwrite_existing_frames":false
    },"render_start_delay":3,"bad_frame_size_threshold":0,"max_bad_frame_threshold":0}),
    )
}
fn write(path: &Path, contents: &str) -> Result<()> {
    File::create_new(path)
        .and_then(|mut file| file.write_all(contents.as_bytes()))
        .map_err(|e| e.to_string())
}
fn validate(data: &Value, study: Study) -> Result<Vec<String>> {
    let plan = &data["plan"];
    if plan["venue"] != "photographic-v1"
        || plan["scene"]["environment"] != "range"
        || value(&plan["tee"])? <= 0.
    {
        return Err("expected a range with a tee prim".into());
    }
    let shots = data["shots"]
        .as_array()
        .filter(|v| v.len() == study.panel())
        .ok_or("wrong panel size")?;
    let mut ids = Vec::new();
    for (i, shot) in shots.iter().enumerate() {
        let seq = sequence(shot, study, i == 0)?;
        let _ = motion(&seq.poses, equipment::scale(text(&plan["club"])?).is_some())?;
        ids.push(text(&shot["id"])?.to_owned())
    }
    if ids.iter().collect::<BTreeSet<_>>().len() != ids.len() {
        return Err("duplicate camera token".into());
    }
    Ok(ids)
}
fn panel(
    data: &Value,
    dest: &Path,
    study: Study,
    spp: usize,
    submit: impl Fn(&Value) -> Result<()>,
) -> dimple_ios_tools::Result<()> {
    let ids = validate(data, study)?;
    let plan = &data["plan"];
    let parent = dest.parent().ok_or("missing destination parent")?;
    let tmp = tempfile::tempdir_in(parent)?;
    let workspace = tmp.path().canonicalize()?;
    stage_maps(&workspace)?;
    write(&workspace.join("base.usda"), &build_stage(plan)?)?;
    let mut pixels = Vec::with_capacity(study.shape().iter().product());
    for (i, shot) in data["shots"].as_array().unwrap().iter().enumerate() {
        let dir = tempfile::tempdir_in(&workspace)?;
        let seq = sequence(shot, study, i == 0)?;
        write(
            &dir.path().join("scene.usda"),
            &overlay(plan, shot, &seq.poses)?,
        )?;
        for view in VIEWS {
            fs::create_dir(dir.path().join(view))?;
            submit(&request(dir.path(), view, seq.slots.len(), spp)?)?;
        }
        pixels.extend(consume(&seq, study, |v, k| {
            read_png(&dir.path().join(VIEWS[v]).join(format!("sharp.{k:04}.png")))
        })?);
    }
    let file = workspace.join("capture.npz");
    let mut w = Writer::create(&file)?;
    w.bytes("pixels", &study.shape(), &pixels)?;
    w.strings("ids", &ids)?;
    w.finish()?;
    drop(pixels);
    if study == Study::Tee {
        let feature = parent.join(format!(
            "{}-features.npz",
            dest.file_stem()
                .and_then(|v| v.to_str())
                .ok_or("invalid filename")?
        ));
        zones::features(&file, &feature)?;
    }
    fs::hard_link(file, dest)?;
    Ok(())
}
/// Explicit loopback-only Kit route for reproducing the archived study.
/// No external scheduler, rented host or implicit capture is started here.
pub fn capture(
    plans: &Path,
    out: &Path,
    study: Study,
    spp: usize,
    port: u16,
) -> dimple_ios_tools::Result<()> {
    if spp == 0 || port == 0 {
        return Err("expected explicit Kit port and positive path trace sample count".into());
    }
    let files = (0..39)
        .map(|i| format!("club{i:02}.json"))
        .collect::<BTreeSet<_>>();
    let actual = fs::read_dir(plans)?
        .map(|e| e.map(|f| f.file_name().to_string_lossy().into_owned()))
        .collect::<std::io::Result<Vec<_>>>()?
        .into_iter()
        .filter(|v| v.starts_with("club") && v.ends_with(".json"))
        .collect::<BTreeSet<_>>();
    if actual != files {
        return Err("incomplete club inventory".into());
    }
    let mut known = BTreeSet::new();
    let mut panels = Vec::new();
    for name in files {
        let data = load(&plans.join(&name))?;
        for id in validate(&data, study)? {
            if !known.insert(id) {
                return Err("repeated shot token".into());
            }
        }
        panels.push((name, data));
    }
    fs::create_dir(out)?;
    let kit = Service::connect(port)?;
    for (name, data) in panels {
        panel(
            &data,
            &out.join(name).with_extension("npz"),
            study,
            spp,
            |request| kit.run(request),
        )?;
    }
    write_new(
        &out.join("complete.json"),
        &json!({"renderer":"PathTracing","spp":spp,"panels":39,"views":VIEWS,"fps":240}),
    )
}

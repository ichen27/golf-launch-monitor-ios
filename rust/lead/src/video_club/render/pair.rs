//! Private comparison clock, native crop and report assembly. All selection
//! is by the presentation order of the original full 1080p recording.
use super::*;
use crate::venue::media::{poster, Fonts, Frame, Rgb, BG, GREY, MINT, WHITE};
use std::{
    io::Read,
    process::{Command, Stdio},
};
pub const NATIVE: [usize; 2] = [1920, 1080];
pub const CROP: [usize; 2] = [1280, 1080];
pub const PANEL: [usize; 2] = [928, 783];
const ANCHOR: usize = 432;
const SKY: Rgb = [132, 199, 255];
pub fn ticks() -> impl Iterator<Item = usize> {
    (72..416).step_by(2).chain(416..449)
}

fn nearest(pts: &[f64], time: f64) -> Result<(usize, f64)> {
    let i = pts.partition_point(|t| *t < time);
    let j = if i > 0 && (i == pts.len() || time - pts[i - 1] <= pts[i] - time) {
        i - 1
    } else {
        i
    };
    let delta = 1000. * (pts[j] - time);
    if delta.abs() > 2.1 {
        return Err(format!("no matching phone frame at {time} s"));
    }
    Ok((j, delta))
}
pub fn correspondence(device: &Value, pts: &[f64]) -> Result<Vec<Value>> {
    let timing = &device["timing"];
    if number(&device["phone"]["fps"])? != 240.
        || ["camera", "phone"]
            .into_iter()
            .any(|k| device[k]["width"] != 960 || device[k]["height"] != 540)
    {
        return Err("expected a 960 x 540 prescription for a 240 fps source".into());
    }
    let anchor = index(&timing["anchor_frame"])?;
    let start = number(&timing["anchor_pts_s"])?;
    let impact = number(&timing["app_impact_s"])?;
    let offsets: [f64; 16] = parse(&timing["times_from_impact_s"])?;
    if pts.len() != index(&timing["frame_count"])?
        || pts.iter().any(|t| !t.is_finite())
        || pts.windows(2).any(|w| w[0] >= w[1])
        || anchor < 6
        || pts.len().saturating_sub(anchor) < 10
        || (pts[anchor] - start).abs() > 1. / 60000.
        || offsets
            .iter()
            .enumerate()
            .any(|(j, t)| (pts[anchor - 6 + j] - impact - t).abs() > 1. / 60000.)
    {
        return Err("movie presentation timestamps disagree with the prescription".into());
    }
    let mut prev = None;
    ticks()
        .map(|tick| {
            let (i, delta) = nearest(pts, start + (tick as f64 - ANCHOR as f64) / 240.)?;
            if prev.is_some_and(|j| i <= j)
                || (426..=441).contains(&tick) && i != anchor + tick - ANCHOR
            {
                return Err(format!("duplicate or mistimed tick {tick}"));
            }
            prev = Some(i);
            Ok(json!({"tick":tick,"real_frame":i,"real_pts_s":pts[i],"delta_ms":delta}))
        })
        .collect()
}
pub fn align(
    pts: &[f64],
    device: &Value,
    first: usize,
    hit: usize,
    last: usize,
    fps: f64,
) -> Result<Vec<Value>> {
    correspondence(device, pts)?;
    if !(first < hit && hit < last && fps.is_finite() && fps > 0.) || last - first >= pts.len() {
        return Err("invalid comparison window".into());
    }
    let start = number(&device["timing"]["anchor_pts_s"])?;
    let mut prev = None;
    (first..=last).map(|tick|{
        let t=(tick as f64-hit as f64)/fps;
        let (i,delta)=nearest(pts,start+t)?;
        if prev.is_some_and(|j|i<=j){return Err(format!("unavailable phone sample at key {tick}"));}
        prev=Some(i);
        Ok(json!({"tick":tick,"real_frame":i,"real_pts_s":pts[i],"delta_ms":delta,"offset_ms":t*1000.}))
    }).collect()
}

pub fn frame_times(movie: &Path) -> Result<Vec<f64>> {
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-threads",
            "1",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height,time_base:frame=pts",
            "-of",
            "json",
        ])
        .arg(movie)
        .output()
        .map_err(error)?;
    if !out.status.success() {
        return Err("video probe failed".into());
    }
    let meta: Value = serde_json::from_slice(&out.stdout).map_err(error)?;
    let stream = &meta["streams"][0];
    if stream["width"] != 1920 || stream["height"] != 1080 {
        return Err("phone crop requires a landscape 1080p recording".into());
    }
    let (n, d) = text(&stream["time_base"])?
        .split_once('/')
        .ok_or("invalid time base")?;
    let (n, d) = (
        n.parse::<u32>().map_err(error)?,
        d.parse::<u32>().map_err(error)?,
    );
    if n == 0 || d == 0 {
        return Err("invalid time base".into());
    }
    list(&meta["frames"])?
        .iter()
        .map(|row| Ok(number(&row["pts"])? * n as f64 / d as f64))
        .collect()
}

pub fn recorded(
    movie: &Path,
    rows: &[Value],
    size: [usize; 2],
    mut visit: impl FnMut(usize, Frame) -> Result<()>,
) -> Result<()> {
    let select = rows
        .iter()
        .map(|v| Ok(format!("eq(n,{})", index(&v["real_frame"])?)))
        .collect::<Result<Vec<_>>>()?
        .join("+");
    let filter = format!(
        "select='{select}',crop=1280:1080:0:0,scale={}:{}:flags=lanczos",
        size[0], size[1]
    );
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-threads",
            "2",
            "-filter_threads",
            "1",
            "-i",
        ])
        .arg(movie)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            &filter,
            "-frames:v",
            &rows.len().to_string(),
            "-fps_mode",
            "passthrough",
            "-an",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(error)?;
    let mut pipe = child.stdout.take().ok_or("phone decoder pipe")?;
    let result = rows.iter().try_for_each(|row| {
        let mut frame = Frame::blank(size, BG);
        pipe.read_exact(frame.pixels.as_flattened_mut())
            .map_err(error)?;
        visit(index(&row["tick"])?, frame)
    });
    drop(pipe);
    let status = child.wait().map_err(error)?;
    result?;
    if !status.success() {
        return Err("failed phone decode".into());
    }
    Ok(())
}
pub fn montage(movie: &Path, rows: &[Value], dest: &Path) -> Result<()> {
    let fonts = Fonts::load()?;
    let mut frame = Frame::blank([192 * 8, 183 * rows.len().div_ceil(8)], BG);
    let mut i = 0;
    recorded(movie, rows, [192, 162], |key, image| {
        let (x, y) = (i % 8 * 192, i / 8 * 183);
        frame.paste(&image, x, y);
        fonts.write(
            &mut frame,
            (x + 3, y + 172),
            &format!("{key:03}  /  {:03}", index(&rows[i]["real_frame"])?),
            (13, 0, GREY),
            false,
        );
        i += 1;
        Ok(())
    })?;
    poster(&dest.join("crop-check.jpg"), &frame)
}

pub type Event = (usize, &'static str, bool, usize);
pub fn playlist() -> Vec<Event> {
    let mut out = vec![(72, "Address", false, 33)];
    out.extend((72..448).step_by(8).map(|i| (i, "1× speed", false, 1)));
    out.extend([(448, "After impact", false, 10), (72, "Address", false, 15)]);
    out.extend((72..448).step_by(2).map(|i| (i, "¼ speed", false, 1)));
    out.push((448, "After impact", false, 10));
    out.extend((416..449).map(|i| {
        if i == 432 {
            (i, "Impact", true, 50)
        } else {
            (i, "1/16 speed", true, 2)
        }
    }));
    out.push((448, "After impact", true, 14));
    out
}

pub(super) fn period(key: usize, hit: usize, fps: f64) -> String {
    let ms = ((key as f64 - hit as f64) * 1000. / fps).round_ties_even() as i64;
    let sign = if ms < 0 {
        "−"
    } else if ms > 0 {
        "+"
    } else {
        ""
    };
    let v = ms.abs();
    if v >= 1000 {
        format!("{sign}{},{:03} ms", v / 1000, v % 1000)
    } else {
        format!("{sign}{v} ms")
    }
}

pub(super) fn crop(frame: Frame) -> Frame {
    let width = frame.width * 2 / 3;
    let pixels = frame
        .pixels
        .chunks_exact(frame.width)
        .flat_map(|p| p[..width].iter().copied())
        .collect();
    Frame {
        width,
        height: frame.height,
        pixels,
    }
}
pub(crate) fn png(path: &Path, f: &Frame) -> Result<()> {
    let file = fs::File::create(path).map_err(error)?;
    let mut enc = png::Encoder::new(
        std::io::BufWriter::new(file),
        f.width as u32,
        f.height as u32,
    );
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut out = enc.write_header().map_err(error)?;
    out.write_image_data(f.pixels.as_flattened())
        .map_err(error)?;
    out.finish().map_err(error)
}
pub(super) struct Burst {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) pixels: Vec<u8>,
}
impl Burst {
    pub(super) fn open(file: &Path) -> Result<Self> {
        let reader = std::io::BufReader::new(fs::File::open(file).map_err(error)?);
        let npy = npyz::NpyFile::new(reader).map_err(error)?;
        if npy.order() != npyz::Order::C
            || !matches!(npy.shape(), [16, 540, 960, 3] | [16, 1080, 1920, 3])
        {
            return Err("expected 16 RGB uint8 frames at 960×540 or 1920×1080".into());
        }
        Ok(Self {
            width: npy.shape()[2] as usize,
            height: npy.shape()[1] as usize,
            pixels: npy.into_vec().map_err(error)?,
        })
    }
}
pub(super) fn panel(key: usize, folder: &Path, burst: Option<&Burst>) -> Result<Frame> {
    if let Some(b) = burst.filter(|_| (426..=441).contains(&key)) {
        let n = b.width * b.height * 3;
        let start = (key - 426) * n;
        let mut f = Frame::blank([b.width, b.height], BG);
        f.pixels
            .as_flattened_mut()
            .copy_from_slice(&b.pixels[start..start + n]);
        return Ok(crop(f));
    }
    let file = folder.join(format!("sharp-{key:03}-00.png"));
    let mut rdr = png::Decoder::new(std::io::BufReader::new(
        fs::File::open(file).map_err(error)?,
    ))
    .read_info()
    .map_err(error)?;
    let info = rdr.info();
    if info.width != 1920
        || info.height != 1080
        || info.bit_depth != png::BitDepth::Eight
        || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
    {
        return Err("expected a native RGB render".into());
    }
    let mut f = Frame::blank(NATIVE, BG);
    if info.color_type == png::ColorType::Rgba {
        let mut rgba = vec![[0u8; 4]; f.pixels.len()];
        rdr.next_frame(rgba.as_flattened_mut()).map_err(error)?;
        for (p, [r, g, b, a]) in f.pixels.iter_mut().zip(rgba) {
            if a != 255 {
                return Err(format!("transparent render at tick {key}"));
            }
            *p = [r, g, b];
        }
    } else {
        rdr.next_frame(f.pixels.as_flattened_mut()).map_err(error)?;
    }
    Ok(crop(f))
}

pub fn linear(code: f64) -> f64 {
    let x = code / 255.;
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
pub fn display(x: f64) -> u8 {
    let v = if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    };
    (255. * v).round_ties_even() as u8
}
pub(super) fn luma([r, g, b]: Rgb) -> f64 {
    (r as f32 * 0.2126 + g as f32 * 0.7152 + b as f32 * 0.0722) as f64
}
pub(super) fn soften(image: &Frame, sigma: f64) -> Frame {
    if sigma > 0. {
        crate::venue::flight_study::response::apply::softened(image.clone(), sigma)
    } else {
        image.clone()
    }
}
pub fn edge_widths(y: &[f64], w: usize, h: usize) -> Result<Vec<f64>> {
    if w.checked_mul(h) != Some(y.len()) || w < 14 || h < 14 {
        return Err("expected a full luminance raster".into());
    }
    let mut out = vec![];
    for (rows, cols, stride, step) in [(h, w, w, 1), (w, h, 1, w)] {
        for row in (0..rows).step_by(4) {
            let line = |i: usize| y[row * stride + i * step];
            let slope = |i: usize| (line(i + 1) - line(i)).abs();
            for m in 6..cols - 7 {
                let d = slope(m);
                if d < 8. || d <= slope(m - 1) || d < slope(m + 1) {
                    continue;
                }
                let p: [f64; 14] = std::array::from_fn(|i| line(m - 6 + i));
                let plateau = |v: &[f64]| -> Option<f64> {
                    let lo = v.iter().copied().fold(f64::INFINITY, f64::min);
                    let hi = v.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    (hi - lo <= 8.).then(|| v.iter().sum::<f64>() / 3.)
                };
                let (Some(a), Some(b)) = (plateau(&p[..3]), plateau(&p[11..])) else {
                    continue;
                };
                if (a - b).abs() < 40. {
                    continue;
                }
                let p = p.map(|v| (v - a) / (b - a));
                if p[6] > 0.5
                    || p[7] < 0.5
                    || p[0] >= 0.1
                    || p[13] <= 0.9
                    || p.windows(2).any(|q| q[1] - q[0] < -0.1)
                {
                    continue;
                }
                let cross = |level: f64| {
                    let i = p.iter().position(|&x| x >= level).unwrap() - 1;
                    i as f64 + (level - p[i]) / (p[i + 1] - p[i])
                };
                out.push(cross(0.9) - cross(0.1));
            }
        }
    }
    Ok(out)
}
fn edge_stats(f: &Frame) -> Result<Value> {
    let y = f.pixels.iter().copied().map(luma).collect::<Vec<_>>();
    let widths = edge_widths(&y, f.width, f.height)?;
    if widths.len() < 100 {
        return Err("too few isolated edges to estimate relative sharpness".into());
    }
    Ok(json!({"count":widths.len(),"median_px":percentile(widths,0.5)?}))
}
pub fn fit_edges(reference: &Frame, candidate: &Frame, sigma: Option<f64>) -> Result<Value> {
    if reference.size() != candidate.size() {
        return Err("expected equal-size RGB crops".into());
    }
    let observed = edge_stats(reference)?;
    let raw = edge_stats(candidate)?;
    let (sigma, matched) = if let Some(s) = sigma {
        if !(0.0..=1.5).contains(&s) {
            return Err("invalid edge softness".into());
        }
        (s, edge_stats(&soften(candidate, s))?)
    } else {
        let target = number(&observed["median_px"])?;
        let mut best = (0., raw.clone(), (target - number(&raw["median_px"])?).abs());
        for k in 8..=30 {
            let s = k as f64 / 20.;
            let m = edge_stats(&soften(candidate, s))?;
            let d = (target - number(&m["median_px"])?).abs();
            if d < best.2 {
                best = (s, m, d);
            }
        }
        (best.0, best.1)
    };
    Ok(json!({"sigma_px":sigma,"recorded":observed,"rendered":raw,"matched":matched}))
}
pub(super) struct Layout<'a> {
    pub fonts: &'a Fonts,
    pub camera: &'a str,
    pub matched: bool,
    pub phone: bool,
    pub hit: usize,
    pub fps: f64,
}
type Panels = (Frame, Frame);
impl Layout<'_> {
    fn heading(&self, f: &mut Frame) {
        for (x, color, tag, title, sub) in [
            (
                24,
                MINT,
                "RECORDED",
                self.camera,
                if self.phone {
                    "Indoor iron   /   240 fps"
                } else {
                    "7-iron   ·   Indoors"
                },
            ),
            (
                968,
                SKY,
                if self.phone {
                    "SYNTHETIC"
                } else if self.matched {
                    "RENDERED   ·   EDGE SOFTNESS MATCHED AT ADDRESS"
                } else {
                    "RENDERED"
                },
                if self.phone {
                    "Omniverse RTX"
                } else {
                    "NVIDIA Omniverse"
                },
                if self.phone {
                    "7-iron proxy   /   29.97 fps"
                } else {
                    "7-iron   ·   Indoors"
                },
            ),
        ] {
            compare::dot(f, x + 21, 34, 7, color);
            self.fonts
                .write(f, (x + 43, 35), tag, (20, 1, color), false);
            self.fonts
                .write(f, (x + 12, 82), title, (47, 1, WHITE), false);
            self.fonts.write(f, (x + 912, 84), sub, (26, 0, GREY), true);
        }
    }
    pub fn compose(&self, (a, b): &Panels, (k, label, detail, _): Event) -> Frame {
        let mut f = Frame::blank(NATIVE, BG);
        self.heading(&mut f);
        f.paste(a, 24, 128);
        f.paste(b, 968, 128);
        let mut write = |x, y, s: &str, size, weight, color, right| {
            self.fonts
                .write(&mut f, (x, y), s, (size, weight, color), right)
        };
        write(38, 971, label, 36, 1, WHITE, false);
        write(
            1880,
            973,
            &period(k, self.hit, self.fps),
            38,
            0,
            WHITE,
            true,
        );
        let (start, end) = match (self.phone, detail) {
            (false, false) => (72, 448),
            (false, true) => (416, 448),
            (true, true) => (self.hit - 5, self.hit + 2),
            (true, false) => (self.hit - 45, self.hit + 2),
        };
        let loc = |i: usize| {
            420 + ((i - start) as f64 / (end - start) as f64 * 1080.).round_ties_even() as usize
        };
        let (pos, mark) = (loc(k), loc(self.hit));
        f.rect(420, 976, 1080, 7, [49, 68, 75]);
        f.rect(420, 976, pos - 420, 7, MINT);
        for i in 0..17 {
            f.rect(420 + i * 1080 / 16, 988, 2, 7, [92, 118, 126]);
        }
        f.rect(mark - 1, 963, 3, 31, WHITE);
        self.fonts.write(
            &mut f,
            (mark - 34, 947),
            if self.phone { "STRIKE" } else { "IMPACT" },
            (19, 1, MINT),
            false,
        );
        compare::dot(&mut f, pos, 979, 10, BG);
        compare::dot(&mut f, pos, 979, 7, WHITE);
        let (x, label) = if self.phone {
            (
                520,
                "Different swings aligned at estimated strike   ·   Same camera framing",
            )
        } else {
            (644, "Different golfers and swings, aligned at impact.")
        };
        self.fonts
            .write(&mut f, (x, 1039), label, (28, 0, GREY), false);
        f
    }
}
fn validate_video(file: &Path, count: usize) -> Result<Value> {
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height,pix_fmt,avg_frame_rate,nb_frames,duration",
            "-of",
            "json",
        ])
        .arg(file)
        .output()
        .map_err(error)?;
    let v: Value = serde_json::from_slice(&output.stdout).map_err(error)?;
    let s = &v["streams"][0];
    if !output.status.success()
        || list(&v["streams"])?.len() != 1
        || s["width"] != 1920
        || s["height"] != 1080
        || s["codec_type"] != "video"
        || s["codec_name"] != "h264"
        || s["pix_fmt"] != "yuv420p"
        || s["avg_frame_rate"] != "30/1"
        || index(&s["nb_frames"])? != count
        || fs::metadata(file).map_err(error)?.len() >= 40_000_000
    {
        return Err("unexpected output stream or size".into());
    }
    Ok(s.clone())
}
pub(super) fn publish(dest: &Path, build: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    if dest.exists() {
        return Err("choose a fresh private destination".into());
    }
    let dir = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(error)?;
    let staging = tempfile::tempdir_in(dir).map_err(error)?;
    build(staging.path())?;
    if dest.exists() {
        return Err("destination created during review".into());
    }
    fs::rename(staging.path(), dest).map_err(error)
}

pub fn run(args: &[String]) -> Result<()> {
    let [device, movie, dest, tail @ ..] = args else {
        return Err("omni-pair DEVICE MOVIE DEST [--folder DIR] [--burst NPY] [--match-edges] [--camera-name NAME] [--crop-check|--stills-only]".into());
    };
    let has = |s: &str| tail.iter().any(|v| v == s);
    let extra = tail
        .iter()
        .filter(|v| {
            !matches!(
                v.as_str(),
                "--match-edges" | "--crop-check" | "--stills-only"
            )
        })
        .cloned()
        .collect::<Vec<_>>();
    let opts = flags(&extra, &["--folder", "--burst", "--camera-name"])?;
    let movie = Path::new(movie);
    let rows = correspondence(&read(Path::new(device))?, &frame_times(movie)?)?;
    let camera = opts.get("--camera-name").copied().unwrap_or("iPhone");
    let stills = has("--stills-only");
    if camera.trim().is_empty()
        || camera.contains(['\n', '\r'])
        || camera.chars().count() > 23
        || has("--crop-check") && stills
    {
        return Err("invalid comparison mode or camera label".into());
    }
    publish(Path::new(dest), |out| {
        if has("--crop-check") {
            return montage(movie, &rows, out);
        }
        let folder = Path::new(opts.get("--folder").ok_or("--folder required")?);
        let burst = opts
            .get("--burst")
            .map(|path| Burst::open(Path::new(path)))
            .transpose()?;
        let mut sigma = None;
        let mut edges = Value::Null;
        if has("--match-edges") {
            let pair = rows
                .iter()
                .filter(|r| r["tick"] == 72 || r["tick"] == ANCHOR)
                .cloned()
                .collect::<Vec<_>>();
            recorded(movie, &pair, CROP, |k, real| {
                let stats = fit_edges(&real, &panel(k, folder, burst.as_ref())?, sigma)?;
                sigma = Some(number(&stats["sigma_px"])?);
                edges[if k == 72 { "address" } else { "contact" }] = stats;
                Ok(())
            })?;
        }
        let selected = rows
            .iter()
            .filter(|r| !stills || r["tick"] == 72 || r["tick"] == ANCHOR)
            .cloned()
            .collect::<Vec<_>>();
        let tmp = tempfile::tempdir_in(out).map_err(error)?;
        recorded(movie, &selected, PANEL, |k, frame| {
            fs::write(tmp.path().join(k.to_string()), frame.pixels.as_flattened()).map_err(error)
        })?;
        let load = |k: usize| -> Result<Panels> {
            let mut real = Frame::blank(PANEL, BG);
            fs::File::open(tmp.path().join(k.to_string()))
                .map_err(error)?
                .read_exact(real.pixels.as_flattened_mut())
                .map_err(error)?;
            let rendered = panel(k, folder, burst.as_ref())?;
            Ok((real, soften(&rendered, sigma.unwrap_or(0.)).resize(PANEL)))
        };
        let fonts = Fonts::load()?;
        let layout = Layout {
            fonts: &fonts,
            camera,
            matched: sigma.unwrap_or(0.) > 0.,
            phone: false,
            hit: ANCHOR,
            fps: 240.,
        };
        let mut still = Frame::blank([1920, 1940], BG);
        layout.heading(&mut still);
        for (k, label, y) in [(72, "Address", 128), (ANCHOR, "Impact", 985)] {
            let pair = load(k)?;
            png(
                &out.join(format!("{}.png", label.to_ascii_lowercase())),
                &layout.compose(&pair, (k, label, false, 1)),
            )?;
            still.paste(&pair.0, 24, y);
            still.paste(&pair.1, 968, y);
            let h = y + 818;
            for x in [24, 1202] {
                still.rect(x, h, 694, 2, [49, 68, 75]);
            }
            fonts.write(&mut still, (934, h), label, (32, 1, WHITE), true);
            fonts.write(
                &mut still,
                (973, h + 1),
                &period(k, ANCHOR, 240.),
                (27, 0, MINT),
                false,
            );
        }
        fonts.write(
            &mut still,
            (644, 1892),
            "Different golfers and swings, aligned at impact.",
            (30, 0, GREY),
            false,
        );
        png(&out.join("comparison.png"), &still)?;
        let max = rows
            .iter()
            .map(|r| r["delta_ms"].as_f64().unwrap().abs())
            .fold(0., f64::max);
        let mut report = json!({"anchor_tick":ANCHOR,"frame_pairs":rows,"display_edge_fit":edges,"max_pair_error_ms":max,
            "synthetic_burst_ticks":burst.as_ref().map(|_|[426,441]),"crop_xywh":[0,0,1280,1080]});
        if !stills {
            let events = playlist();
            let path = out.join("comparison.mp4");
            compare::encode(&path, [30, 1], NATIVE, |sink| {
                for &event in &events {
                    let f = layout.compose(&load(event.0)?, event);
                    for _ in 0..event.3 {
                        sink.write_all(f.pixels.as_flattened()).map_err(error)?;
                    }
                }
                Ok(())
            })?;
            report["stream"] = validate_video(&path, events.iter().map(|v| v.3).sum())?;
            report["playback"] = json!(events
                .iter()
                .map(|v| json!({"tick":v.0,"mode":v.1,"frames":v.3}))
                .collect::<Vec<_>>());
            report["video_bytes"] = json!(fs::metadata(path).map_err(error)?.len());
        }
        save_json(&out.join("timing.json"), &report)
    })
}

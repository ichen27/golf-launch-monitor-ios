//! Side-by-side, source-clock review. Reuse the strike window in memory
//! and stream all other keys exactly once in presentation order.
use super::*;
use crate::{
    spin_evidence::dual::capture,
    venue::media::{Fonts, Frame, Rgb},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
    path::PathBuf,
    process::{Command, Stdio},
};
pub(super) type Rate = [u32; 2];
const BG: Rgb = [12, 18, 26];
const MUTED: Rgb = [159, 180, 198];
const LIGHT: Rgb = [244, 248, 251];
const AQUA: Rgb = [103, 222, 210];
const GOLD: Rgb = [255, 195, 119];
const D: usize = 890;
const W: usize = 1920;
const H: usize = 1080;
const TOP: usize = 95;
const LEFT: usize = 56;
const RIGHT: usize = 974;
#[derive(Debug)]
pub struct Job {
    pub id: String,
    pub path: PathBuf,
    pub start: usize,
    pub n: usize,
    pub top: usize,
    pub impact: usize,
    pub fps: Rate,
    pub crop: [i64; 3],
    pub club: String,
    pub view: String,
}
pub fn frame_rate(raw: &str) -> Result<Rate> {
    let (a, b) = raw.split_once('/').unwrap_or((raw, "1"));
    let fps = a.parse::<f64>().map_err(error)? / b.parse::<f64>().map_err(error)?;
    if !(1.0..=240.).contains(&fps) {
        return Err("invalid movie rate".into());
    }
    for n in [24000, 30000, 60000, 120000] {
        if (fps - n as f64 / 1001.).abs() < 0.0002 {
            return Ok([n, 1001]);
        }
    }
    let mut nearest = [0, 1];
    let mut err = f64::INFINITY;
    for den in 1..=10000 {
        let num = (fps * den as f64).round() as u32;
        let d = (fps - num as f64 / den as f64).abs();
        if d < err {
            nearest = [num, den];
            err = d;
        }
        if d == 0. {
            break;
        }
    }
    Ok(nearest)
}
pub fn slow_window(n: usize, hit: usize) -> (usize, usize) {
    (hit.saturating_sub(13), (hit + 11).min(n - 1))
}
pub fn events(job: &Job) -> Vec<(usize, usize, bool, usize)> {
    let mut out = vec![(0, 1, true, 18)];
    out.extend((0..job.n).map(|i| (i, 1, false, 1)));
    out.push((job.n - 1, 1, true, 12));
    let (lo, hi) = slow_window(job.n, job.impact);
    for j in lo..=hi {
        out.push((j, 6, false, 6));
        if j == job.impact {
            out.push((j, 6, true, 16));
        }
    }
    out.push((hi, 6, true, 8));
    out
}
fn sources(
    folder: &Path,
    base: &Path,
    wanted: &BTreeSet<&str>,
    paths: &mut BTreeMap<String, PathBuf>,
) -> Result<()> {
    for entry in fs::read_dir(folder).map_err(error)? {
        let dir = entry.map_err(error)?;
        let path = dir.path();
        if dir.file_type().map_err(error)?.is_dir() {
            sources(&path, base, wanted, paths)?;
        } else if let Some(name) = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| wanted.contains(s))
        {
            let p = path.canonicalize().map_err(error)?;
            if !p.starts_with(base) || !p.is_file() || paths.insert(name.to_owned(), p).is_some() {
                return Err("ambiguous or nonlocal video".into());
            }
        }
    }
    Ok(())
}
pub fn plan(file: &Path, views: &Path, source: &Path, ids: &[String]) -> Result<Vec<Job>> {
    let unique: BTreeSet<_> = ids.iter().map(String::as_str).collect();
    if ids.is_empty()
        || ids.len() != unique.len()
        || ids.iter().any(|k| {
            !k.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
                || !k
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        })
    {
        return Err("provide unique safe clip IDs".into());
    }
    let cameras = read(views)?;
    let rows: Vec<_> = read_csv(file)?
        .into_iter()
        .filter(|r| r["id"].as_str().is_some_and(|k| unique.contains(k)))
        .collect();
    if rows.len() != ids.len()
        || rows
            .iter()
            .map(|r| text(&r["id"]))
            .collect::<Result<BTreeSet<_>>>()?
            != unique
    {
        return Err("missing or duplicated clip in index".into());
    }
    let base = source.canonicalize().map_err(error)?;
    let wanted = rows
        .iter()
        .map(|r| text(&r["source_file"]))
        .collect::<Result<_>>()?;
    let mut paths = BTreeMap::new();
    sources(&base, &base, &wanted, &mut paths)?;
    let mut jobs = vec![];
    for id in ids {
        let r = rows.iter().find(|v| v["id"] == *id).unwrap();
        let view = &cameras[id];
        let path = paths
            .get(text(&r["source_file"])?)
            .ok_or("missing local source")?
            .clone();
        let start = index(&r["source_start"])?;
        let end = index(&r["source_end"])?;
        let n = index(&r["frames"])?;
        let top = index(&r["top_key"])?;
        let impact = index(&r["impact_key"])?;
        if n < 4
            || end.checked_sub(start) != Some(n - 1)
            || !(0 < top && top < impact && impact < n - 1)
            || index(&view["top"])? != top
            || index(&view["impact"])? != impact
        {
            return Err(format!("invalid key range for {id}"));
        }
        let side = number(&view["side_px"])?;
        let corner = point(&view["crop_center"])? - P::splat(side / 2.);
        if side <= 0.
            || side.fract() != 0.
            || !corner.is_finite()
            || corner.x.fract() != 0.
            || corner.y.fract() != 0.
        {
            return Err("expected square crop with integral pixel edges".into());
        }
        let mut club = text(&r["club"])?.replace('-', " ").to_lowercase();
        if let Some(s) = club.get_mut(..1) {
            s.make_ascii_uppercase();
        }
        jobs.push(Job {
            id: id.clone(),
            path,
            start,
            n,
            top,
            impact,
            fps: frame_rate(text(&r["fps"])?)?,
            crop: [corner.x as i64, corner.y as i64, side as i64],
            club,
            view: text(&r["view"])?.to_owned(),
        });
    }
    if jobs.iter().any(|v| v.fps != jobs[0].fps) {
        return Err("supply clips sharing one frame rate".into());
    }
    Ok(jobs)
}

pub(super) fn probe(path: &Path) -> Result<([usize; 2], Vec<f64>)> {
    let result = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-threads",
            "1",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height:frame=best_effort_timestamp_time",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(error)?;
    if !result.status.success() {
        return Err("cannot probe video".into());
    }
    let meta: Value = serde_json::from_slice(&result.stdout).map_err(error)?;
    let s = &meta["streams"][0];
    let size = [index(&s["width"])?, index(&s["height"])?];
    if size.contains(&0) || size.iter().any(|&v| v > 8192) {
        return Err("unsupported image dimensions".into());
    }
    let clock = list(&meta["frames"])?
        .iter()
        .map(|v| number(&v["best_effort_timestamp_time"]))
        .collect::<Result<_>>()?;
    Ok((size, clock))
}
pub(super) fn encode(
    path: &Path,
    rate: Rate,
    size: [usize; 2],
    produce: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<()> {
    if !path
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case("mp4"))
        || path.exists()
    {
        return Err("choose a new private .mp4 file".into());
    }
    let dir = path
        .parent()
        .filter(|v| !v.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(dir).map_err(error)?;
    let tmp = tempfile::tempdir_in(dir).map_err(error)?;
    let out = tmp.path().join("review.mp4");
    let mut child = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pixel_format",
            "rgb24",
            "-video_size",
            &format!("{}x{}", size[0], size[1]),
            "-framerate",
            &format!("{}/{}", rate[0], rate[1]),
            "-i",
            "-",
            "-an",
            "-map_metadata",
            "-1",
            "-filter_threads",
            "1",
            "-vf",
            "scale=out_color_matrix=bt709",
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-c:v",
            "libx264",
            "-profile:v",
            "high",
            "-threads",
            "2",
            "-crf",
            "16",
            "-preset",
            "veryfast",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
        ])
        .arg(&out)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(error)?;
    let mut pipe = child.stdin.take().ok_or("no encoder pipe")?;
    let sent = produce(&mut pipe);
    drop(pipe);
    let status = child.wait().map_err(error)?;
    sent?;
    if !status.success() {
        return Err("review encoding failed".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&out, fs::Permissions::from_mode(0o600)).map_err(error)?;
    }
    fs::hard_link(out, path).map_err(error)
}
pub(super) fn dot(f: &mut Frame, x: usize, y: usize, r: usize, color: Rgb) {
    for yy in y.saturating_sub(r)..=(y + r).min(f.height - 1) {
        for xx in x.saturating_sub(r)..=(x + r).min(f.width - 1) {
            if xx.abs_diff(x).pow(2) + yy.abs_diff(y).pow(2) <= r * r {
                f.pixels[yy * f.width + xx] = color;
            }
        }
    }
}
fn header(f: &mut Frame, font: &Fonts, job: &Job, i: usize, n: usize, label: &str) -> Result<()> {
    let mut test = Frame::blank([W, TOP], BG);
    font.write(&mut test, (0, 48), label, (32, 1, LIGHT), false);
    if test
        .pixels
        .iter()
        .enumerate()
        .any(|(i, &x)| i % W > 480 && x != BG)
    {
        return Err("choose a shorter render label".into());
    }
    for (x, rgb, title) in [(LEFT, AQUA, "Original footage"), (RIGHT, GOLD, label)] {
        dot(f, x + 6, 48, 6, rgb);
        font.write(f, (x + 27, 48), title, (32, 1, LIGHT), false);
    }
    font.write(
        f,
        (LEFT + D, 48),
        &format!("{}   /   {}   /   {}", job.id, job.club, job.view),
        (23, 0, MUTED),
        true,
    );
    font.write(
        f,
        (W - LEFT, 48),
        &format!("Estimated motion     {i:02}  /  {n:02}"),
        (23, 0, MUTED),
        true,
    );
    Ok(())
}
fn footer(f: &mut Frame, font: &Fonts, job: &Job, j: usize, speed: usize, hold: bool, ms: f64) {
    let y = TOP + D;
    f.rect(0, y, W, H - y, BG);
    let (tag, color) = if hold {
        ("HOLD", MUTED)
    } else if speed == 1 {
        ("1×", AQUA)
    } else {
        ("1/6×", GOLD)
    };
    let shade = std::array::from_fn(|i| (color[i] as f64 * 0.16 + BG[i] as f64 * 0.84) as u8);
    f.rect(LEFT + 12, y + 24, 89, 46, shade);
    f.rect(LEFT, y + 36, 113, 22, shade);
    for x in [LEFT + 12, LEFT + 101] {
        for yy in [y + 36, y + 58] {
            dot(f, x, yy, 12, shade);
        }
    }
    font.write(
        f,
        (LEFT + 57 - tag.chars().count() * 7, y + 48),
        tag,
        (24, 1, color),
        false,
    );
    let phase = if j == 0 {
        "Setup"
    } else if j + 1 == job.n {
        "Finish"
    } else if j < job.top {
        "Backswing"
    } else if j == job.top {
        "Top of swing"
    } else if j < job.impact {
        "Downswing"
    } else if j == job.impact {
        "Estimated strike"
    } else {
        "Follow-through"
    };
    font.write(f, (LEFT + 137, y + 48), phase, (26, 1, LIGHT), false);
    let (lo, hi) = if speed == 1 {
        (0, job.n - 1)
    } else {
        slow_window(job.n, job.impact)
    };
    let x = |k: usize| 475 + ((k - lo) as f64 * 870. / (hi - lo) as f64).round_ties_even() as usize;
    f.rect(475, y + 45, 870, 6, [55, 72, 89]);
    f.rect(475, y + 45, x(j) - 475, 6, color);
    for k in [job.top, job.impact] {
        if (lo..=hi).contains(&k) {
            f.rect(x(k), y + 36, 2, 24, LIGHT);
        }
    }
    dot(f, x(j), y + 48, 8, LIGHT);
    let elapsed = ms.round_ties_even() as i64;
    let time = if elapsed == 0 {
        "0 ms".into()
    } else {
        format!("{elapsed:+} ms")
    };
    font.write(f, (1547, y + 48), &time, (25, 0, LIGHT), true);
    font.write(
        f,
        (W - LEFT, y + 48),
        "from estimated strike",
        (24, 0, MUTED),
        true,
    );
}
fn render(
    job: &Job,
    base: &Path,
    font: &Fonts,
    mut frame: Frame,
    sink: &mut dyn Write,
) -> Result<()> {
    let ([w, h], times) = probe(&job.path)?;
    let [x, y, side] = job.crop;
    if x < 0
        || y < 0
        || x.checked_add(side).is_none_or(|v| v > w as i64)
        || y.checked_add(side).is_none_or(|v| v > h as i64)
    {
        return Err("crop outside source frame".into());
    }
    let [x, y, side] = job.crop.map(|v| v as usize);
    let times = times
        .get(job.start..job.start + job.n)
        .ok_or("truncated source")?;
    if times.iter().enumerate().any(|(j, &t)| {
        (t - times[0] - j as f64 * job.fps[1] as f64 / job.fps[0] as f64).abs() > 0.001
    }) {
        return Err("source clock does not match the indexed rate".into());
    }
    let slow = slow_window(job.n, job.impact);
    let mut replay = BTreeMap::new();
    let mut schedule = events(job).into_iter().peekable();
    let mut j = 0;
    capture::frames(&job.path, job.start, job.n, 3 * w * h, |data| {
        let source = data.as_chunks::<3>().0;
        let mut left = Frame::blank([side, side], BG);
        for row in 0..side {
            for k in 0..side {
                let [b, g, r] = source[(y + row) * w + x + k];
                left.pixels[row * side + k] = [r, g, b];
            }
        }
        let path = base
            .join(&job.id)
            .join(format!("{j:04}.png"))
            .canonicalize()
            .map_err(error)?;
        if !path.starts_with(base) {
            return Err("nonlocal render".into());
        }
        let right = Frame::read(&path).map_err(error)?;
        if right.width != right.height {
            return Err("expected square PNG".into());
        }
        let left = left.resize([D, D]);
        let right = right.resize([D, D]);
        frame.paste(&left, LEFT, TOP);
        frame.paste(&right, RIGHT, TOP);
        while schedule
            .peek()
            .is_some_and(|&(key, speed, _, _)| key == j && speed == 1)
        {
            let (_, speed, hold, reps) = schedule.next().unwrap();
            footer(
                &mut frame,
                font,
                job,
                j,
                speed,
                hold,
                (times[j] - times[job.impact]) * 1000.,
            );
            for _ in 0..reps {
                sink.write_all(frame.pixels.as_flattened()).map_err(error)?;
            }
        }
        if (slow.0..=slow.1).contains(&j) {
            replay.insert(j, (left, right));
        }
        j += 1;
        Ok(())
    })?;
    for (key, speed, hold, reps) in schedule {
        let (left, right) = replay.get(&key).ok_or("missing replay frame")?;
        frame.paste(left, LEFT, TOP);
        frame.paste(right, RIGHT, TOP);
        footer(
            &mut frame,
            font,
            job,
            key,
            speed,
            hold,
            (times[key] - times[job.impact]) * 1000.,
        );
        for _ in 0..reps {
            sink.write_all(frame.pixels.as_flattened()).map_err(error)?;
        }
    }
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let mut rest = args;
    let mut ids = vec![];
    let mut pairs = vec![];
    while let Some((k, tail)) = rest.split_first() {
        if k == "--ids" {
            let n = tail.iter().take_while(|k| !k.starts_with("--")).count();
            if n == 0 || !ids.is_empty() {
                return Err("expected one list of IDs".into());
            }
            ids.extend_from_slice(&tail[..n]);
            rest = &tail[n..];
        } else {
            let (v, remain) = tail.split_first().ok_or("missing option value")?;
            pairs.extend([k.clone(), v.clone()]);
            rest = remain;
        }
    }
    let opts = flags(
        &pairs,
        &[
            "--index",
            "--views",
            "--source",
            "--renders",
            "--out",
            "--label",
        ],
    )?;
    let required = |name: &str| {
        opts.get(name)
            .map(Path::new)
            .ok_or_else(|| format!("missing {name}"))
    };
    let jobs = plan(
        required("--index")?,
        required("--views")?,
        required("--source")?,
        &ids,
    )?;
    let label = opts.get("--label").copied().unwrap_or("Omniverse render");
    let renders = required("--renders")?.canonicalize().map_err(error)?;
    let font = Fonts::load().map_err(error)?;
    encode(required("--out")?, jobs[0].fps, [W, H], |sink| {
        for (i, job) in jobs.iter().enumerate() {
            let mut frame = Frame::blank([W, H], BG);
            header(&mut frame, &font, job, i + 1, jobs.len(), label)?;
            render(job, &renders, &font, frame, sink)?;
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const INDEX:&str="id,source_file,source_start,source_end,frames,fps,top_key,impact_key,club,view\nfirst,clip.mov,10,69,60,29.97,24,36,iron,Front\nsecond,clip.mov,72,131,60,30000/1001,24,36,tee-shot,Rear\n";
    fn setup() -> Result<tempfile::TempDir> {
        let d = tempfile::tempdir().map_err(error)?;
        let p = d.path();
        fs::create_dir_all(p.join("source/nested")).map_err(error)?;
        fs::write(p.join("source/nested/clip.mov"), []).map_err(error)?;
        fs::write(p.join("index.csv"), INDEX).map_err(error)?;
        let v = json!({"crop_center":[200,100],"side_px":200,"top":24,"impact":36});
        save_json(&p.join("views.json"), &json!({"first":v,"second":v}))?;
        Ok(d)
    }
    fn jobs(p: &Path, keys: &[&str]) -> Result<Vec<Job>> {
        plan(
            &p.join("index.csv"),
            &p.join("views.json"),
            &p.join("source"),
            &keys.iter().map(|k| k.to_string()).collect::<Vec<_>>(),
        )
    }
    #[test]
    fn preserves_rates_order_and_replay_window() -> Result<()> {
        let tmp = setup()?;
        let p = tmp.path();
        let rows = jobs(p, &["second", "first"])?;
        assert_eq!(rows[0].id, "second");
        assert_eq!(rows[0].club, "Tee shot");
        assert_eq!(rows[0].start, 72);
        assert_eq!(
            rows[1].path,
            p.join("source/nested/clip.mov")
                .canonicalize()
                .map_err(error)?
        );
        assert_eq!(rows[1].crop, [100, 0, 200]);
        assert_eq!(rows[1].fps, [30000, 1001]);
        assert_eq!(frame_rate("29.97002997002997")?, [30000, 1001]);
        assert_eq!(frame_rate("30")?, [30, 1]);
        let schedule = events(&rows[1]);
        assert!(schedule
            .iter()
            .filter(|v| v.1 == 1 && !v.2)
            .map(|v| v.0)
            .eq(0..60));
        assert!(schedule
            .iter()
            .filter(|v| v.1 == 6 && !v.2)
            .map(|v| (v.0, v.3))
            .eq((23..48).map(|i| (i, 6))));
        assert!(schedule.contains(&(36, 6, true, 16)));
        assert_eq!(slow_window(9, 6), (0, 8));
        Ok(())
    }
    #[test]
    fn reject_malformed_index_clock_and_sources() -> Result<()> {
        let tmp = setup()?;
        let p = tmp.path();
        for ids in [&[][..], &["../bad"], &["first", "first"], &["absent"]] {
            assert!(jobs(p, ids).is_err())
        }
        let duplicate = p.join("source/clip.mov");
        fs::write(&duplicate, []).map_err(error)?;
        assert!(jobs(p, &["first"]).unwrap_err().contains("ambiguous"));
        fs::remove_file(&duplicate).map_err(error)?;
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(p.join("index.csv"), &duplicate).map_err(error)?;
            assert!(jobs(p, &["first"]).unwrap_err().contains("nonlocal"));
            fs::remove_file(&duplicate).map_err(error)?;
        }
        for (a, b) in [
            (",69,", ",68,"),
            (",10,", ",-1,"),
            (",36,", ",35,"),
            ("29.97", "30"),
        ] {
            fs::write(p.join("index.csv"), INDEX.replace(a, b)).map_err(error)?;
            assert!(jobs(p, &["first", "second"]).is_err());
        }
        fs::write(
            p.join("index.csv"),
            format!("{INDEX}{}\n", INDEX.lines().nth(1).unwrap()),
        )
        .map_err(error)?;
        assert!(jobs(p, &["first"]).unwrap_err().contains("duplicated"));
        fs::write(p.join("index.csv"), INDEX).map_err(error)?;
        let path = p.join("views.json");
        let mut v = read(&path)?;
        v["first"]["crop_center"][0] = json!(200.25);
        save_json(&path, &v)?;
        assert!(jobs(p, &["first"]).unwrap_err().contains("integral"));
        Ok(())
    }
}

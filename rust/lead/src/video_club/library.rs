//! Offline 30 Hz down-the-line starter audit. Select a shaft and a departure
//! from the pixels. The impact annotation is only used when scoring.
use super::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Component, PathBuf},
    process::Command,
};

#[derive(Debug, PartialEq)]
struct Clip {
    movie: PathBuf,
    shot: String,
    event: String,
    source: String,
    club: String,
    size: [usize; 2],
    center: [f64; 2],
    impact: usize,
    frames: usize,
}
fn clips(directory: &Path, annotations: &Path) -> Result<Vec<Clip>> {
    let root = directory.canonicalize().map_err(error)?;
    let mut indexed = BTreeMap::new();
    for row in read_csv(annotations)? {
        let shot = text(&row["shot_id"])?;
        if shot.is_empty() || indexed.insert(shot.to_owned(), row).is_some() {
            return Err("missing or duplicate starter annotations".into());
        }
    }
    if indexed.is_empty() {
        return Err("missing starter annotations".into());
    }
    let mut seen = BTreeSet::new();
    let mut selected = Vec::new();
    for row in read_csv(&root.join("Clips.csv"))? {
        if row["starter_set"] != "True" {
            continue;
        }
        let shot = text(&row["shot_id"])?;
        let event = text(&row["event_id"])?;
        let mark = indexed
            .remove(shot)
            .ok_or_else(|| format!("missing event at {shot}"))?;
        if event.is_empty() || mark["event_id"] != event || !seen.insert(event.to_owned()) {
            return Err(format!("missing or repeated event at {shot}"));
        }
        let mut path = root.clone();
        for part in Path::new(text(&row["file"])?).components() {
            match part {
                Component::Normal(name) => path.push(name),
                Component::CurDir => continue,
                _ => return Err(format!("invalid clip path at {shot}")),
            }
            if path.is_symlink() {
                path = path.canonicalize().map_err(error)?;
            }
            if !path.starts_with(&root) {
                return Err(format!("unexpected clip path at {shot}"));
            }
        }
        if path.file_stem().and_then(|p| p.to_str()) != Some(shot)
            || !path
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("mp4"))
        {
            return Err(format!("unexpected clip path at {shot}"));
        }
        let source = text(&mark["group_id"])?;
        if text(&row["golfer"])? != text(&mark["source"])?
            || source.is_empty()
            || mark["starter_set"] != "True"
            || row["view"] != mark["view"]
            || !matches!(text(&row["view"])?, "down_the_line" | "low_down_the_line")
        {
            return Err(format!("source or viewpoint mismatch at {shot}"));
        }
        let [w, h, impact, frames] = [
            "portrait_width",
            "portrait_height",
            "clip_impact_frame",
            "clip_frames",
        ]
        .map(|name| index(&mark[name]).unwrap_or(0));
        let [x, y] = ["ball_x_px", "ball_y_px"].map(|name| number(&mark[name]).unwrap_or(f64::NAN));
        if !(w < h
            && h <= 8192
            && (0.0..w as f64).contains(&x)
            && (0.0..h as f64).contains(&y)
            && impact >= 30
            && impact < frames.saturating_sub(4)
            && frames <= 600)
        {
            return Err(format!("invalid geometry or timing at {shot}"));
        }
        selected.push(Clip {
            movie: path,
            shot: shot.into(),
            event: event.into(),
            source: source.into(),
            club: text(&row["club"])?.into(),
            size: [w, h],
            center: [x, y],
            impact,
            frames,
        });
    }
    if !indexed.is_empty() {
        return Err("unmatched starter annotations".into());
    }
    Ok(selected)
}
const WIDTH: usize = 200;
type Patch = Vec<u8>;

// Historical inverse affine sample. Quantize the source coordinates to
// 1/32 pixel, then replicate boundary samples before rounding each channel.
fn mapping(c: &Clip, rotation: i64) -> Vec<([usize; 4], [u32; 4])> {
    let [w, h] = c.size;
    let scale = w as f64 / 360.;
    let [u, v] = c.center;
    let dx = (u - 164. * scale) as f32 as f64;
    let dy = (v - 176. * scale) as f32 as f64;
    let scale = scale as f32 as f64;
    let fixed = |v: f64| (v * 1024.).round_ties_even() as i32;
    let axis = |k: i32, n: usize| {
        let t = (k + 16) >> 5;
        let at = |i: i32| i.clamp(0, n as i32 - 1) as usize;
        (at(t >> 5), at((t >> 5) + 1), (t & 31) as u32)
    };
    let address = |x: usize, y: usize| {
        3 * match rotation {
            90 => (x + 1) * h - 1 - y,
            180 => w * h - 1 - y * w - x,
            270 => (w - x - 1) * h + y,
            _ => y * w + x,
        }
    };
    let mut map = Vec::with_capacity(WIDTH * WIDTH);
    for y in 0..WIDTH {
        let (a, b, t) = axis(fixed(scale * y as f64 + dy), h);
        for x in 0..WIDTH {
            let (i, j, s) = axis(fixed(scale * x as f64) + fixed(dx), w);
            map.push((
                [address(i, a), address(j, a), address(i, b), address(j, b)],
                [(32 - s) * (32 - t), s * (32 - t), (32 - s) * t, s * t],
            ));
        }
    }
    map
}
fn decode(c: &Clip) -> Result<Vec<Patch>> {
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-threads",
            "1",
            "-count_frames",
            "-show_entries",
            "stream=width,height,avg_frame_rate,nb_read_frames:stream_side_data=rotation",
            "-of",
            "json",
        ])
        .arg(&c.movie)
        .output()
        .map_err(error)?;
    if !probe.status.success() {
        return Err(format!("cannot probe {}", c.shot));
    }
    let data: Value = serde_json::from_slice(&probe.stdout).map_err(error)?;
    let s = &data["streams"][0];
    let size = [index(&s["width"])?, index(&s["height"])?];
    let rotation = s["side_data_list"][0]["rotation"]
        .as_i64()
        .unwrap_or_default()
        .rem_euclid(360);
    let mut upright = size;
    if rotation % 180 != 0 {
        upright.reverse()
    }
    let (a, b) = text(&s["avg_frame_rate"])?
        .split_once('/')
        .ok_or("missing frame rate")?;
    let rate = a.parse::<f64>().map_err(error)? / b.parse::<f64>().map_err(error)?;
    if !(29.0..=31.0).contains(&rate)
        || index(&s["nb_read_frames"])? != c.frames
        || upright != c.size
        || rotation % 90 != 0
    {
        return Err(format!(
            "unexpected frame count, rate or resolution at {}",
            c.shot
        ));
    }
    let map = mapping(c, rotation);
    let mut patches = Vec::with_capacity(c.frames);
    color::frames(&c.movie, 0, c.frames, size, |pixels| {
        patches.push(
            map.iter()
                .map(|&([a, b, c, d], [p, q, r, s])| {
                    let channel = |k: usize| {
                        (p * pixels[a + k] as u32
                            + q * pixels[b + k] as u32
                            + r * pixels[c + k] as u32
                            + s * pixels[d + k] as u32
                            + 512)
                            >> 10
                    };
                    ((3735 * channel(0) + 19235 * channel(1) + 9798 * channel(2) + 16384) >> 15)
                        as u8
                })
                .collect(),
        );
        Ok(())
    })?;
    Ok(patches)
}

// scipy.ndimage used half-sample symmetric extension at both ends of each row.
// Accumulate in double precision before storing the filtered float32 band.
fn smooth<T: Copy + Into<f64>>(row: &[T], radius: usize) -> [f32; WIDTH] {
    let n = row.len();
    let mut sum = 2. * row[..radius].iter().map(|&s| s.into()).sum::<f64>() + row[radius].into();
    let div = (2 * radius + 1) as f64;
    std::array::from_fn(|i| {
        if i > 0 {
            let enter = i + radius;
            let leave = if i <= radius {
                radius - i
            } else {
                i - radius - 1
            };
            sum +=
                row[if enter < n { enter } else { 2 * n - enter - 1 }].into() - row[leave].into();
        }
        (sum / div) as f32
    })
}

#[derive(Clone, Copy, Default)]
struct Line {
    score: f32,
    start: usize,
    slope: f64,
}

const COUNT: usize = 36;
type Band = Vec<[f32; WIDTH]>;
fn band(frame: &Patch) -> Band {
    (0..COUNT)
        .map(|n| {
            let y = 176 - (9 + 3 * n);
            let row = &frame[y * WIDTH..(y + 1) * WIDTH];
            let fine = smooth(row, 1);
            let broad = smooth(row, 9);
            std::array::from_fn(|x| fine[x] - broad[x])
        })
        .collect()
}

fn motion(frames: &[Patch]) -> Vec<Line> {
    let mut rays = Vec::new();
    for k in 0..31 {
        let slope = 0.1 + ((0.1 + 0.035) - 0.1) * k as f64;
        for start in (88..190).step_by(3) {
            let x: [usize; COUNT] = std::array::from_fn(|n| {
                (start as f64 - slope * (9 + 3 * n) as f64).round_ties_even() as usize
            });
            if x[COUNT - 1] > 5 {
                rays.push((x, start, slope))
            }
        }
    }
    let mut prev = band(&frames[4]);
    let mut now = band(&frames[5]);
    let mut energy = vec![[0f32; WIDTH]; COUNT];
    let mut result = Vec::new();
    for next in frames[6..frames.len() - 2].iter().map(band) {
        for (i, e) in energy.iter_mut().enumerate() {
            let residual: [f32; WIDTH] = std::array::from_fn(|x| {
                let a = now[i][x];
                (a.abs()
                    .min((a - prev[i][x]).abs())
                    .min((a - next[i][x]).abs())
                    - 2.)
                    .clamp(0., 25.)
            });
            *e = smooth(&residual, 2);
        }
        // A hand or a ball alone should not support a complete shaft.
        let mut best = Line {
            score: -1.,
            ..Default::default()
        };
        for &(ref xs, start, slope) in &rays {
            let mut score = f32::INFINITY;
            for k in [0, 12, 24] {
                let v = |i: usize| energy[k + i][xs[k + i]];
                let mut sum = ((v(0) + v(1)) + (v(2) + v(3))) + ((v(4) + v(5)) + (v(6) + v(7)));
                for j in 8..12 {
                    sum += v(j)
                }
                score = score.min(sum / 12.);
                if score <= best.score {
                    break;
                }
            }
            if score > best.score {
                best = Line {
                    score,
                    start,
                    slope,
                }
            }
        }
        result.push(best);
        prev = now;
        now = next;
    }
    result
}
fn departure(frames: &[Patch], dx: isize, dy: isize) -> Result<Vec<(bool, bool)>> {
    let mut inner = vec![];
    let mut outer = vec![];
    let mut region = vec![];
    for y in -16isize..=16 {
        for x in -16isize..=16 {
            let idx = (176 + dy + y) as usize * WIDTH + (164 + dx + x) as usize;
            let rr = x * x + y * y;
            if rr <= 36 {
                inner.push(idx)
            }
            if (82..=256).contains(&rr) {
                outer.push(idx)
            }
            if y.abs() <= 9 && x.abs() <= 9 {
                region.push(idx)
            }
        }
    }
    let signal = frames
        .iter()
        .map(|p| {
            let values = |mask: &[usize]| mask.iter().map(|&i| p[i] as f64).collect();
            Ok(percentile(values(&inner), 0.85)? - percentile(values(&outer), 0.5)?)
        })
        .collect::<Result<Vec<f64>>>()?;
    let median = |i: usize| {
        let mut a = [signal[i], signal[i + 1], signal[i + 2]];
        a.sort_unstable_by(f64::total_cmp);
        a[1]
    };
    let quiet = |i: usize, threshold: usize| {
        region
            .iter()
            .map(|&p| {
                let [a, b, c] = [i, i + 1, i + 2].map(|t| frames[t][p]);
                (a.max(b).max(c) - a.min(b).min(c)) as usize
            })
            .sum::<usize>()
            < threshold * region.len()
    };
    Ok((0..frames.len() - 8)
        .map(|i| {
            let prior = median(i);
            let changed = prior > 15. && median(i + 6) < 0.6 * prior;
            (changed, changed && quiet(i, 10) && quiet(i + 6, 14))
        })
        .collect())
}
fn assess(frames: &[Patch], impact: usize) -> Result<Value> {
    if frames.len() < 9 || frames.iter().any(|f| f.len() != WIDTH * WIDTH) {
        return Err("expected at least nine 200 by 200 grayscale frames".into());
    }
    if impact <= 10 || impact >= frames.len() - 4 {
        return Err("impact marker outside scoring window".into());
    }
    let lines = motion(frames);
    let before = impact - 10;
    let pick = |n: usize, gate: &dyn Fn(usize) -> bool| {
        let mut top = 0.;
        let mut frame = None;
        for (i, v) in lines[..n].iter().enumerate() {
            if v.score >= 1.5 && v.score > top && gate(i) {
                top = v.score;
                frame = Some(i + 5);
            }
        }
        frame
    };
    let timely = |f: Option<usize>| f.is_some_and(|i| i.abs_diff(impact) <= 1);
    let flags = departure(frames, 0, 0)?;
    let initial = |i: usize| flags[i].0;
    let combined = |i: usize| flags[i].1;
    let n = lines.len();
    let f = pick(n, &combined);
    let mut stable = timely(f);
    for (x, y) in [(0, 2), (0, -2), (2, 0), (-2, 0)] {
        if !stable {
            break;
        }
        let moved = departure(frames, x, y)?;
        stable = timely(pick(n, &|i| moved[i].1));
    }
    Ok(
        json!({"shaft_only":timely(pick(n,&|_|true)),"shaft_early":pick(before,&|_|true).is_some(),
        "initial":timely(pick(n,&initial)),"initial_early":pick(before,&initial).is_some(),
        "timely":timely(f),"early":pick(before,&combined).is_some(),"missing":f.is_none(),"stable":stable,
        "frame":f,"intercept":f.map(|i|lines[i-5].start),"slope":f.map(|i|lines[i-5].slope)}),
    )
}
fn summarize(rows: &[Value]) -> Value {
    let mut result = json!({"source":{},"club":{}});
    for row in rows {
        for group in ["all", "source", "club"] {
            let group = if group == "all" {
                &mut result[group]
            } else {
                &mut result[group][row[group].as_str().unwrap()]
            };
            for key in [
                "n",
                "shaft_only",
                "shaft_early",
                "initial",
                "initial_early",
                "timely",
                "early",
                "missing",
                "stable",
            ] {
                group[key] = json!(
                    group[key].as_u64().unwrap_or(0) + u64::from(key == "n" || row[key] == true)
                );
            }
        }
    }
    result
}
fn audit(library: &Path, starter: &Path) -> Result<Value> {
    let rows = clips(library, starter)?
        .into_iter()
        .map(|c| {
            let mut row = assess(&decode(&c)?, c.impact)?;
            row["shot"] = json!(c.shot);
            row["event"] = json!(c.event);
            row["source"] = json!(c.source);
            row["club"] = json!(c.club);
            row["impact"] = json!(c.impact);
            Ok(row)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(json!({"summary":summarize(&rows),"clips":rows}))
}
pub fn run(args: &[String]) -> Result<()> {
    let [library, starter, output] = args else {
        return Err("club-library LIBRARY STARTER.csv OUTPUT.json".into());
    };
    if Path::new(output).try_exists().map_err(error)? {
        return Err("output already exists".into());
    }
    let v = audit(Path::new(library), Path::new(starter))?;
    let writer = fs::File::create_new(output).map_err(error)?;
    serde_json::to_writer_pretty(writer, &v).map_err(error)?;
    println!("{:#}", v["summary"]);
    Ok(())
}
#[cfg(test)]
mod tests;

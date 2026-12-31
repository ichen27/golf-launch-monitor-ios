//! Sparse source-pixel evidence. A line must have moving, narrow contrast
//! on both flanks. Occluded or ambiguous keys remain absent.
use super::*;
use crate::npz::Reader;
use rig::pose;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
mod lines;
#[derive(Clone)]
pub struct Gray {
    w: usize,
    h: usize,
    data: Vec<u8>,
}
impl Gray {
    pub fn new(w: usize, h: usize, data: Vec<u8>) -> Result<Self> {
        if w == 0 || h == 0 || w.checked_mul(h) != Some(data.len()) {
            return Err("invalid luma dimensions".into());
        }
        Ok(Self { w, h, data })
    }
    fn sample(&self, p: P, fixed: bool) -> f64 {
        let p = if fixed {
            let raw = p.as_vec2().as_dvec2();
            P::from_array(raw.to_array().map(|x| (x * 32.).round_ties_even() / 32.))
        } else {
            p
        };
        let clamp = p.clamp(P::ZERO, P::new((self.w - 1) as f64, (self.h - 1) as f64));
        let x = clamp.x as usize;
        let y = clamp.y as usize;
        let row = |j: usize| {
            let a = self.data[j * self.w + x] as f64;
            let b = self.data[j * self.w + (x + 1).min(self.w - 1)] as f64;
            a + (b - a) * (clamp.x - x as f64)
        };
        let a = row(y);
        let b = row((y + 1).min(self.h - 1));
        (a + (b - a) * (clamp.y - y as f64) + 0.5).floor()
    }
    fn crop(&self, x: usize, y: usize, right: usize, bottom: usize) -> Self {
        let data = (y..bottom)
            .flat_map(|j| {
                self.data[j * self.w + x..j * self.w + right]
                    .iter()
                    .copied()
            })
            .collect();
        Self {
            w: right - x,
            h: bottom - y,
            data,
        }
    }
}
struct Support {
    dir: P,
    origin: P,
    score: f64,
    length: f64,
}
fn score(img: &Gray, bg: &Gray, dir: P, origin: P, torso: f64) -> Option<Support> {
    let span = 1.85_f64.max(torso * 0.025);
    let flank = dir.perp() * span;
    let mut score = 0.;
    let mut polarity = 0_f64;
    let mut far = 0.;
    let mut near = 0.;
    let mut last = vec![];
    for k in 0..61 {
        let d = 0.27 + 0.04 * k as f64;
        let q = origin + dir * (d * torso);
        if q.min_element() <= span
            || q.x >= img.w as f64 - span - 1.
            || q.y >= img.h as f64 - span - 1.
        {
            continue;
        }
        let v = img.sample(q, true);
        let old = bg.sample(q, true);
        let left = v - img.sample(q + flank, true);
        let right = v - img.sample(q - flank, true);
        if left * right <= 0. {
            continue;
        }
        let wider = v - img.sample(q + 1.8 * flank, true);
        let other = v - img.sample(q - 1.8 * flank, true);
        if left * wider <= 0. || right * other <= 0. {
            continue;
        }
        let prior = old - 0.5 * (bg.sample(q + flank, true) + bg.sample(q - flank, true));
        let support = [
            left,
            right,
            wider,
            other,
            v - old,
            0.5 * (left + right) - prior,
        ]
        .map(f64::abs)
        .into_iter()
        .fold(f64::INFINITY, f64::min);
        let s = ((support - 5.) / 25.).clamp(0., 1.);
        score += s;
        polarity += s * left.signum();
        if d > 1. {
            far += s;
        } else {
            near += s;
        }
        if s > 0.4 {
            last.push(d * torso);
        }
    }
    if far < 7. || near < 5. || polarity.abs() < score * 0.70 || last.len() < 3 {
        return None;
    }
    Some(Support {
        dir,
        origin,
        score,
        length: last[last.len() - 3],
    })
}

pub fn shaft_ray(img: &Gray, bg: &Gray, hand: P, torso: f64) -> Option<Value> {
    if !hand.is_finite() || !torso.is_finite() || torso < 16. || img.w != bg.w || img.h != bg.h {
        return None;
    }
    let diff = Gray {
        w: img.w,
        h: img.h,
        data: img
            .data
            .iter()
            .zip(&bg.data)
            .map(|(&a, &b)| a.abs_diff(b))
            .collect(),
    };
    let mut candidates = vec![];
    for raw in [img, &diff] {
        for ends in lines::segments(raw, torso) {
            let [a, b] = ends.map(|p| p - hand);
            let delta = b - a;
            if delta.length() <= 0.32 * torso {
                continue;
            }
            let mut dir = delta.normalize();
            if dir.dot(a + b) < 0. {
                dir = -dir;
            }
            let normal = dir.perp();
            let offset = normal.dot(a);
            let s = a.dot(dir) / torso;
            let t = b.dot(dir) / torso;
            if offset.abs() >= 0.21 * torso
                || s.min(t) <= -0.08
                || s.min(t) >= 1.6
                || s.max(t) <= 0.75
            {
                continue;
            }
            for i in [-1., -0.5, 0., 0.5, 1.] {
                let origin = hand + normal * (offset + i * (torso * 0.013).max(1.2));
                if let Some(item) = score(img, bg, dir, origin, torso) {
                    candidates.push(item);
                }
            }
        }
    }
    let best = candidates
        .iter()
        .min_by(|a, b| b.score.total_cmp(&a.score))?;
    if best.score < 18.
        || candidates
            .iter()
            .any(|v| v.dir.dot(best.dir) < 0.97 && v.score > 0.78 * best.score)
    {
        return None;
    }
    let confidence = ((0.55 + (best.score - 16.) / 50.).min(0.98) * 1e4).round_ties_even() / 1e4;
    Some(
        json!({"dx":best.dir.x,"dy":best.dir.y,"hand_x":best.origin.x,"hand_y":best.origin.y,"confidence":confidence,"length":(best.length*100.).round_ties_even()/100.}),
    )
}
pub fn apply_review(
    rays: &Value,
    review: &Value,
    counts: &BTreeMap<String, usize>,
) -> Result<Value> {
    let empty = serde_json::Map::new();
    let reject = review
        .get("reject")
        .map_or(Ok(&empty), |v| v.as_object().ok_or("invalid vetoes"))?;
    let marks = review
        .get("marks")
        .map_or(Ok(&empty), |v| v.as_object().ok_or("invalid marks"))?;
    let rays = rays.as_object().ok_or("expected per-clip rays")?;
    if reject
        .keys()
        .chain(marks.keys())
        .chain(rays.keys())
        .any(|k| !counts.contains_key(k))
    {
        return Err("unknown clip in review".into());
    }
    let mut out = json!({});
    for (id, values) in rays {
        let mut keep = BTreeMap::new();
        for item in list(values)? {
            let mut v = item.clone();
            v["source"] = json!("detector");
            keep.insert(index(&v["key"])?, v);
        }
        if let Some(v) = reject.get(id) {
            if v == "all" {
                keep.clear();
            } else {
                for k in list(v)?
                    .iter()
                    .map(index)
                    .collect::<Result<BTreeSet<_>>>()?
                {
                    if keep.remove(&k).is_none() {
                        return Err(format!("missing review key {id}/{k}"));
                    }
                }
            }
        }
        let mut seen = BTreeSet::new();
        if let Some(items) = marks.get(id) {
            for row in list(items)? {
                let k = index(&row["key"])?;
                if !row["key"].is_u64() || k >= counts[id] || !seen.insert(k) {
                    return Err("invalid or duplicate review key".into());
                }
                let confidence = number(&row["confidence"])?;
                let pixel = |name: &str| -> Result<P> {
                    let p = point(&row[name])?;
                    if !p.is_finite() || p.min_element() < 0. {
                        return Err("invalid annotated pixel".into());
                    }
                    Ok(p)
                };
                let grip = pixel("grip")?;
                let shaft = pixel("shaft")? - grip;
                let length = shaft.length();
                if length < 4. || confidence <= 0. || confidence > 1. {
                    return Err("invalid direction or confidence".into());
                }
                let mut value = json!({"key":k,"hand_x":grip.x,"hand_y":grip.y,"dx":shaft.x/length,"dy":shaft.y/length,"length":length,"confidence":confidence,"source":"manual"});
                if row.get("head").is_some() {
                    let head = pixel("head")?;
                    if (head - grip).dot(shaft) <= 0. {
                        return Err("head annotation opposes shaft".into());
                    }
                    value["head_x"] = json!(head.x);
                    value["head_y"] = json!(head.y);
                }
                keep.insert(k, value);
            }
        }
        out[id] = json!(keep.into_values().collect::<Vec<_>>());
    }
    Ok(out)
}
fn observations(
    row: &Value,
    frame: &[i64],
    obs: &[pose::Observation],
    fetch: impl FnOnce(&[usize], usize) -> Result<Vec<Gray>>,
) -> Result<Vec<Value>> {
    let begin = index(&row["source_start"])?;
    let end = index(&row["source_end"])?;
    let keys = frame
        .iter()
        .map(|&v| {
            usize::try_from(v)
                .ok()
                .and_then(|k| k.checked_sub(begin))
                .ok_or("invalid source key")
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    if row["timing"] != "encoded_playback"
        || keys.len() < 3
        || keys.len() != obs.len()
        || keys[0] != 0
        || keys.last().copied() != end.checked_sub(begin)
        || end - begin + 1 != index(&row["frames"])?
        || keys.windows(2).any(|p| p[0] >= p[1])
    {
        return Err("inconsistent animation and source keys".into());
    }
    let top = index(&row["top_key"])?;
    let impact = index(&row["impact_key"])?;
    if top >= impact || !keys.contains(&top) || !keys.contains(&impact) {
        return Err("missing or unordered events".into());
    }
    let points: Vec<_> = obs
        .iter()
        .map(|v| v.map(|p| P::from_slice(&p[3..])))
        .collect();
    let torsos: Vec<_> = points
        .iter()
        .map(|p| 0.5 * (p[11] + p[12] - p[23] - p[24]).length())
        .filter(|v| v.is_finite())
        .collect();
    if torsos.is_empty() {
        return Ok(vec![]);
    }
    let torso = percentile(torsos, 0.5)?;
    if torso < 16. {
        return Ok(vec![]);
    }
    let images = fetch(&keys, begin)?;
    if images.len() != keys.len()
        || images
            .iter()
            .any(|p| p.w != images[0].w || p.h != images[0].h)
    {
        return Err("missing video frame".into());
    }
    let mut bg = images[0].clone();
    let first = keys.partition_point(|k| k.saturating_add(14) <= top);
    let last = keys.partition_point(|&k| k < impact + 15) - 1;
    let selection = std::array::from_fn::<_, 11, _>(|i| {
        (first as f64 + (last - first) as f64 / 10. * i as f64).round_ties_even() as usize
    });
    for (i, x) in bg.data.iter_mut().enumerate() {
        let mut samples = selection.map(|k| images[k].data[i]);
        samples.select_nth_unstable(5);
        *x = samples[5];
    }
    let mut out = vec![];
    for ((p, img), &key) in points.iter().zip(images).zip(&keys) {
        let hand = 0.5 * (p[15] + p[16]);
        if !hand.is_finite() || key > impact + 15 || key + 24 < top && !key.is_multiple_of(4) {
            continue;
        }
        let radius = (2.85 * torso).round_ties_even();
        let [x, y] = hand.to_array().map(f64::round_ties_even);
        let (left, up) = ((x - radius) as usize, (y - radius) as usize);
        let (right, down) = (
            ((x + radius) as usize).min(img.w),
            ((y + radius) as usize).min(img.h),
        );
        if right.saturating_sub(left).min(down.saturating_sub(up)) < 32 {
            continue;
        }
        let offset = P::new(left as f64, up as f64);
        let Some(mut ray) = shaft_ray(
            &img.crop(left, up, right, down),
            &bg.crop(left, up, right, down),
            hand - offset,
            torso,
        ) else {
            continue;
        };
        let dir = P::new(number(&ray["dx"])?, number(&ray["dy"])?);
        if key + 12 < top && dir.y <= 0. {
            continue;
        }
        let near_limb = [11, 12, 13, 14, 23, 24, 25, 26].iter().any(|&a| {
            let delta = p[a + 2] - p[a];
            (0..16)
                .filter(|&j| {
                    let v = hand + (0.55 + 1.10 * j as f64 / 15.) * torso * dir - p[a];
                    let t = (v.dot(delta) / delta.length_squared().max(1.)).clamp(0., 1.);
                    (v - t * delta).length() < 0.2 * torso
                })
                .count()
                > 10
        });
        if near_limb {
            continue;
        }
        ray["key"] = json!(key);
        ray["hand_x"] = json!(number(&ray["hand_x"])? + offset.x);
        ray["hand_y"] = json!(number(&ray["hand_y"])? + offset.y);
        out.push(ray);
    }
    Ok(out)
}
fn fetch(movie: &Path, keys: &[usize], begin: usize) -> Result<Vec<Gray>> {
    let probe = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "json",
        ])
        .arg(movie)
        .output()
        .map_err(error)?;
    if !probe.status.success() {
        return Err("missing movie geometry".into());
    }
    let meta: Value = serde_json::from_slice(&probe.stdout).map_err(error)?;
    let info = &meta["streams"][0];
    let w = index(&info["width"])?;
    let h = index(&info["height"])?;
    let mut images = vec![];
    let mut key = 0;
    color::frames(
        movie,
        begin,
        keys.last().ok_or("empty movie")? + 1,
        [w, h],
        |pixels| {
            if keys.get(images.len()) == Some(&key) {
                let data = pixels
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|&[b, g, r]| {
                        ((3735 * b as u32 + 19235 * g as u32 + 9798 * r as u32 + 16384) >> 15) as u8
                    })
                    .collect();
                images.push(Gray { w, h, data });
            }
            key += 1;
            Ok(())
        },
    )?;
    Ok(images)
}
fn collect(folder: &Path, out: &mut BTreeMap<String, PathBuf>) -> Result<()> {
    for f in fs::read_dir(folder).map_err(error)? {
        let entry = f.map_err(error)?;
        let path = entry.path();
        if entry.file_type().map_err(error)?.is_dir() {
            collect(&path, out)?;
        } else if path.extension().is_some_and(|s| s == "mp4") {
            let name = path
                .file_name()
                .and_then(|p| p.to_str())
                .ok_or("invalid source filename")?
                .to_owned();
            if out.insert(name, path).is_some() {
                return Err("ambiguous source filename".into());
            }
        }
    }
    Ok(())
}
pub fn measure(root: &Path, ids: &BTreeSet<&str>, review: Option<&Value>) -> Result<Value> {
    let rows: Vec<_> = read_csv(&root.join("delivery/Motion/shortlist.csv"))?
        .into_iter()
        .filter(|r| r["speed"] == "Real-time")
        .collect();
    let mut counts = BTreeMap::new();
    for r in &rows {
        let id = text(&r["id"])?;
        if !safe_id(id) || counts.insert(id.to_owned(), index(&r["frames"])?).is_some() {
            return Err("invalid or repeated clip id".into());
        }
    }
    if rows.is_empty() || ids.iter().any(|&s| !counts.contains_key(s)) {
        return Err("empty or unknown selection".into());
    }
    let mut movies = BTreeMap::new();
    collect(&root.join("source"), &mut movies)?;
    let mut found = json!({});
    for row in &rows {
        let id = text(&row["id"])?;
        if !ids.is_empty() && !ids.contains(id) {
            continue;
        }
        let movie = movies
            .get(text(&row["source_file"])?)
            .ok_or("missing source movie")?;
        let mut data = Reader::open(&root.join(format!("observations/{id}.npz")))?;
        if data.contains("source_sha") && data.string("source_sha")? != pose::digest(movie)? {
            return Err(format!("source and landmark cache differ for {id}"));
        }
        let keys = data.integers("frame")?;
        let obs = pose::observations(&mut data, keys.len())?;
        let rays = observations(row, &keys, &obs, |k, s| fetch(movie, k, s))?;
        println!("{id} {}", rays.len());
        found[id] = json!(rays);
    }
    if let Some(review) = review {
        apply_review(&found, review, &counts)
    } else {
        Ok(found)
    }
}
pub fn run(args: &[String]) -> Result<()> {
    let [root, out, rest @ ..] = args else {
        return Err("video-club-observe ROOT OUTPUT [--ids ...] [--review FILE]".into());
    };
    let mut rest = rest;
    let mut ids = BTreeSet::new();
    let mut review = None;
    while !rest.is_empty() {
        match rest {
            [key, file, more @ ..] if key == "--review" && review.is_none() => {
                review = Some(read(Path::new(file))?);
                rest = more;
            }
            [key, following @ ..] if key == "--ids" && ids.is_empty() => {
                let n = following
                    .iter()
                    .take_while(|v| !v.starts_with("--"))
                    .count();
                if n == 0 {
                    return Err("empty selection".into());
                }
                ids.extend(following[..n].iter().map(String::as_str));
                rest = &following[n..];
            }
            _ => return Err("invalid observation flags".into()),
        }
    }
    save_json(
        Path::new(out),
        &measure(Path::new(root), &ids, review.as_ref())?,
    )
}

#[cfg(test)]
mod tests;

//! Preserve source frame numbers, crops, manual review and film identity.
//! An edit map is a list of explicit poses, never a speed measurement.
use super::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
};
pub type Observation = [[f64; 7]; 33];

#[derive(Debug)]
pub struct Record {
    pub id: String,
    pub path: PathBuf,
    pub fps: f64,
    pub start: usize,
    pub end: usize,
    pub top: Option<usize>,
    pub impact: Option<usize>,
    pub crop: [usize; 4],
    pub size: [usize; 2],
    pub frame_map: Vec<usize>,
    pub estimator: String,
    pub fields: Value,
}
impl Record {
    pub fn frames(&self) -> Vec<usize> {
        if !self.frame_map.is_empty() {
            return self.frame_map.clone();
        }
        let count = (self.end - self.start + 1).min(72);
        let step = (self.end - self.start) as f64 / (count - 1) as f64;
        let mut keys: BTreeSet<_> = (0..count)
            .map(|i| (self.start as f64 + step * i as f64).round_ties_even() as usize)
            .collect();
        for t in [self.top, self.impact].into_iter().flatten() {
            keys.extend(t.saturating_sub(4).max(self.start)..=(t + 4).min(self.end));
        }
        keys.into_iter().collect()
    }
    pub fn check(&self, reader: &mut crate::npz::Reader) -> Result<()> {
        if reader.integers("frame")? != self.frames().iter().map(|v| *v as i64).collect::<Vec<_>>()
            || reader.integers("crop")? != self.crop.map(|x| x as i64)
            || reader.scalar("fps")? != self.fps
        {
            return Err(format!("unexpected clock or crop for {}", self.id));
        }
        if reader.contains("estimator") && reader.string("estimator")? != self.estimator {
            return Err(format!("wrong estimator for {}", self.id));
        }
        if reader.contains("source_sha") && reader.string("source_sha")? != digest(&self.path)? {
            return Err(format!("changed source for {}", self.id));
        }
        Ok(())
    }
}
pub fn digest(path: &Path) -> Result<String> {
    crate::venue::flight_study::digest(path).map_err(error)
}
pub fn observations(reader: &mut crate::npz::Reader, n: usize) -> Result<Vec<Observation>> {
    let (shape, raw) = reader.float_array("obs")?;
    if shape != [n, 33, 7] {
        return Err("expected [frames, 33, 7] observation tensor".into());
    }
    Ok(raw.as_chunks::<7>().0.as_chunks::<33>().0.to_vec())
}

fn nonempty<'a>(s: &'a Value, k: &str) -> Option<&'a str> {
    s[k].as_str().filter(|v| !v.is_empty())
}
pub fn item(folder: &Path, r: &Value, key: &str, labels: &Value) -> Result<Record> {
    let root = folder.canonicalize().map_err(error)?;
    let path = root.join(text(&r["file"])?).canonicalize().map_err(error)?;
    if !path.starts_with(&root) || !safe_id(key) || !key.starts_with(['H', 'G', 'C']) {
        return Err("invalid archive entry".into());
    }
    let get = |row: &Value, key: &str, default| -> Result<usize> {
        row.get(key).map_or(Ok(default), index)
    };
    let width = get(r, "width", 160)?;
    let height = get(r, "height", 160)?;
    let [left, up, right, down] = [
        get(labels, "left", 0)?,
        get(labels, "top_px", 0)?,
        get(labels, "right", width)?,
        get(labels, "bottom", height)?,
    ];
    let start = index(&labels["start"])?;
    let end = index(&labels["end"])?;
    let event = |key: &str| -> Result<Option<usize>> {
        let x = &labels[key];
        if number(x)? == -1. {
            return Ok(None);
        }
        let f = index(x)?;
        if !(start..=end).contains(&f) {
            return Err("event outside clip".into());
        }
        Ok(Some(f))
    };
    let (top, impact) = (event("top")?, event("impact")?);
    if start >= end
        || end >= index(&r["frames"])?
        || left >= right
        || right > width
        || up >= down
        || down > height
        || top.zip(impact).is_some_and(|(a, b)| a >= b)
    {
        return Err(format!("invalid range for {key}"));
    }
    let estimator = nonempty(labels, "estimator").unwrap_or("full");
    if !matches!(estimator, "full" | "heavy") {
        return Err("unsupported estimator".into());
    }
    let frame_map: Vec<usize> = nonempty(labels, "frame_map")
        .unwrap_or("")
        .split_whitespace()
        .map(|k| k.parse().map_err(error))
        .collect::<Result<_>>()?;
    if !frame_map.is_empty()
        && (frame_map[0] != start
            || frame_map.last() != Some(&end)
            || frame_map.windows(2).any(|w| w[0] >= w[1])
            || [top, impact]
                .into_iter()
                .flatten()
                .any(|k| !frame_map.contains(&k)))
    {
        return Err("invalid playback sequence".into());
    }
    let raw = text(&r["fps"])?;
    let (num, den) = raw.split_once('/').unwrap_or((raw, "1"));
    let fps = num.parse::<f64>().map_err(error)? / den.parse::<f64>().map_err(error)?;
    if !fps.is_finite() || fps <= 0. {
        return Err("invalid source clock".into());
    }
    let club = r.get("club").unwrap_or(&r["shot_or_club"]);
    let view = nonempty(labels, "view")
        .or_else(|| nonempty(r, "camera"))
        .or_else(|| nonempty(r, "view"))
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let view = view
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string() + &view[c.len_utf8()..])
        .unwrap_or_default();
    let fields = json!({"id":key,"golfer":labels.get("golfer").unwrap_or(&r["golfer"]),"club":club,"view":view,"handedness":nonempty(labels,"handedness").unwrap_or("unknown"),"manual_review":nonempty(labels,"review").unwrap_or(""),"speed":r["speed"],"source_family":r.get("source").unwrap_or(&r["source_url"]),"replay_group":nonempty(labels,"replay_group").unwrap_or(""),"estimator":estimator,"source_file":path.file_name().and_then(|f|f.to_str()),"source_start":start,"source_end":end,"notes":nonempty(labels,"notes").unwrap_or(""),"clearance":"private_review"});
    Ok(Record {
        id: key.to_owned(),
        path,
        fps,
        start,
        end,
        top,
        impact,
        crop: [left, up, right, down],
        size: [width, height],
        frame_map,
        estimator: estimator.to_owned(),
        fields,
    })
}

pub fn records(source: &Path, kind: &str, annotations: Option<&Path>) -> Result<Vec<Record>> {
    let folder = source.join(match kind {
        "golfdb" => "GolfDB-Swings-160px",
        "hd" | "comparison" => "Golf-Swings-HD",
        _ => return Err("unknown collection".into()),
    });
    let rows = read_csv(&folder.join("Index.csv"))?;
    let notes = if let Some(path) = annotations {
        read_csv(path)?
    } else if kind == "golfdb" {
        vec![]
    } else {
        return Err("HD and comparison require annotations".into());
    };
    let mut out = vec![];
    if kind == "comparison" {
        let mut entries = BTreeMap::new();
        for row in rows.iter().filter(|v| v["group"] == "Comparisons") {
            let key = Path::new(text(&row["file"])?)
                .file_name()
                .and_then(|f| f.to_str())
                .ok_or("invalid filename")?;
            if entries.insert(key, row).is_some() {
                return Err("ambiguous comparison".into());
            }
        }
        for (i, note) in notes.iter().enumerate() {
            let row = entries
                .get(text(&note["filename"])?)
                .ok_or("missing comparison")?;
            out.push(item(&folder, row, &format!("C{:03}", i + 1), note)?);
        }
    } else {
        let mut overrides = BTreeMap::new();
        for note in &notes {
            if overrides.insert(text(&note["id"])?, note).is_some() {
                return Err("duplicate annotation".into());
            }
        }
        for (i, r) in rows.iter().enumerate() {
            if kind == "golfdb" {
                let id = format!("G{:04}", index(&r["GolfDB_ID"])?);
                let mut labels = json!({"start":r["address"],"top":r["top"],"impact":r["impact"],"end":r["finish"]});
                if let Some(note) = overrides.get(id.as_str()) {
                    labels
                        .as_object_mut()
                        .unwrap()
                        .extend(note.as_object().unwrap().clone());
                }
                out.push(item(&folder, r, &id, &labels)?);
            } else if r["group"] != "Comparisons" {
                let id = format!("H{:03}", i + 1);
                let note = overrides
                    .get(id.as_str())
                    .ok_or_else(|| format!("missing note {id}"))?;
                out.push(item(&folder, r, &id, note)?);
            }
        }
    }
    if out.iter().map(|v| &v.id).collect::<BTreeSet<_>>().len() != out.len() {
        return Err("duplicate clip id".into());
    }
    Ok(out)
}
#[cfg(test)]
pub(crate) fn archive() -> Result<(PathBuf, PathBuf)> {
    let root = if let Some(s) = std::env::var_os("LEAD_VIDEO_ROOT") {
        PathBuf::from(s)
    } else {
        PathBuf::from(std::env::var("LEAD_PACKAGE").map_err(error)?)
            .ancestors()
            .nth(3)
            .ok_or("missing archive root")?
            .join("video-swings-20261218")
    };
    let labels = if let Some(s) = std::env::var_os("LEAD_VIDEO_LABELS") {
        PathBuf::from(s)
    } else {
        root.ancestors()
            .nth(3)
            .ok_or("missing labels")?
            .join("tmp/dimple-swings-1218")
    };
    Ok((root, labels))
}

mod native;
mod observe;
pub use observe::{observe, run};

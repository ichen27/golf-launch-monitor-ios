//! Absolute timing from a single blind pass over the recorded video.
use super::*;
use motion::Frame;
use std::{
    io::{BufReader, Read},
    process::{Child, Command, Stdio},
};
pub fn anchor(view: &str) -> Result<i64> {
    match view {
        "behind" => Ok(380),
        "trail" => Ok(60),
        "lead" => Ok(0),
        _ => Err("unknown orientation".into()),
    }
}
pub fn onset(core: &[f64], ground: &[f64]) -> Option<usize> {
    if core.len() < 12 || ground.is_empty() {
        return None;
    }
    let n = (core.len() / 4).clamp(5, 40);
    let mut prefix = core[..n].to_vec();
    prefix.sort_by(f64::total_cmp);
    let index = 0.85 * (n - 1) as f64;
    let i = index as usize;
    let base = prefix[i] + index.fract() * (prefix[index.ceil() as usize] - prefix[i]);
    let contrast = base - median(&mut ground[..n.min(ground.len())].to_vec());
    if contrast < 15. {
        return None;
    }
    let lost = core
        .iter()
        .map(|&v| v < base - (0.35 * contrast).max(15.))
        .collect::<Vec<_>>();
    (1..=core.len() - 10).find(|&j| {
        let check =
            |v: &[bool], p: f64| v.iter().filter(|x| **x).count() as f64 >= p * v.len() as f64;
        lost[j] && check(&lost[j..j + 10], 0.8) && check(&lost[j..(j + 45).min(core.len())], 0.75)
    })
}
pub struct Frames {
    reader: BufReader<Box<dyn Read>>,
    child: Option<Child>,
    rotate: bool,
    rgb: bool,
    done: bool,
}
impl Frames {
    pub fn open(path: &Path, view: &str, rgb: bool) -> Result<Self> {
        let anchor = anchor(view)?;
        if rgb && view != "trail" {
            return Err("RGB stream expected only for Trail".into());
        }
        let (reader, child): (Box<dyn Read>, _) = if view == "lead" {
            (Box::new(fs::File::open(path)?), None)
        } else {
            let mut child = Command::new("ffmpeg")
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-threads",
                    "2",
                    "-noautorotate",
                    "-i",
                ])
                .arg(path.canonicalize()?)
                .args([
                    "-an",
                    "-filter_threads",
                    "1",
                    "-vf",
                    &format!("trim=start_frame={anchor},scale=960:540:flags=area"),
                    "-fps_mode",
                    "passthrough",
                    "-threads",
                    "1",
                    "-pix_fmt",
                    if rgb { "rgb24" } else { "gray" },
                    "-f",
                    "rawvideo",
                    "pipe:1",
                ])
                .stdout(Stdio::piped())
                .spawn()?;
            (
                Box::new(child.stdout.take().ok_or("missing movie pipe")?),
                Some(child),
            )
        };
        Ok(Self {
            reader: BufReader::new(reader),
            child,
            rotate: view == "behind",
            rgb,
            done: false,
        })
    }
    fn next_frame(&mut self) -> Result<Option<Frame>> {
        let mut bytes = vec![0; 960 * 540 * if self.rgb { 3 } else { 1 }];
        if self.reader.read(&mut bytes[..1])? == 0 {
            if let Some(mut c) = self.child.take() {
                if !c.wait()?.success() {
                    return Err("invalid movie".into());
                }
            }
            return Ok(None);
        }
        self.reader.read_exact(&mut bytes[1..])?;
        if self.rotate {
            let mut rotated = vec![0; bytes.len()];
            for (i, b) in bytes.into_iter().enumerate() {
                rotated[(i % 960) * 540 + 539 - i / 960] = b
            }
            Ok(Some(Frame {
                width: 540,
                height: 960,
                bytes: rotated,
            }))
        } else {
            Ok(Some(Frame {
                width: 960,
                height: 540,
                bytes,
            }))
        }
    }
}
impl Iterator for Frames {
    type Item = Result<Frame>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.done {
            return None;
        }
        let v = self.next_frame().transpose();
        self.done = !matches!(v, Some(Ok(_)));
        v
    }
}
impl Drop for Frames {
    fn drop(&mut self) {
        if let Some(c) = &mut self.child {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}
fn reflect(x: i64, n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    let period = 2 * (n as i64 - 1);
    let i = x.rem_euclid(period);
    i.min(period - i) as usize
}
#[derive(Default)]
struct Trace {
    core: Vec<f64>,
    ground: Vec<f64>,
}
impl Trace {
    fn sample(&mut self, f: &Frame, [x, y]: [i64; 2]) -> Result<()> {
        f.validate(1)?;
        if x < 0 || y < 0 || x as usize >= f.width || y as usize >= f.height {
            return Err("point outside movie".into());
        }
        let mut core = vec![];
        let mut ground = vec![];
        let r = if self.ground.len() < 40 { 20 } else { 3 };
        for j in -r..=r {
            for i in -r..=r {
                let d = i * i + j * j;
                if d > 9 && !(225..=400).contains(&d) {
                    continue;
                }
                let value =
                    f.bytes[reflect(y + j, f.height) * f.width + reflect(x + i, f.width)] as f64;
                if d <= 9 {
                    core.push(value)
                } else {
                    ground.push(value)
                }
            }
        }
        self.core.push(median(&mut core));
        if !ground.is_empty() {
            self.ground.push(median(&mut ground))
        }
        Ok(())
    }
    fn frame(&self, start: i64) -> Option<i64> {
        onset(&self.core, &self.ground).map(|i| i as i64 + start)
    }
}
fn center(v: &Value) -> Result<Option<[i64; 2]>> {
    if !score::accepted(v) {
        return Ok(None);
    }
    let p: [f64; 2] = serde_json::from_value(v["point"].clone())?;
    Ok(Some(p.map(|x| x.round_ties_even() as i64)))
}
pub fn times(
    stream: impl IntoIterator<Item = Result<Frame>>,
    pred: &Value,
    start: i64,
) -> Result<Value> {
    let mut points = BTreeMap::new();
    let mut traces = BTreeMap::new();
    for arm in TRANSFER {
        if let Some(p) = center(must(pred, arm)?)? {
            points.insert(arm, p);
            traces.entry(p).or_insert_with(Trace::default);
        }
    }
    if !traces.is_empty() {
        for f in stream {
            let f = f?;
            for (&p, t) in &mut traces {
                t.sample(&f, p)?
            }
        }
    }
    let mut out = json!({});
    for a in TRANSFER {
        out[a] = json!(points.get(a).and_then(|p| traces[p].frame(start)))
    }
    Ok(out)
}
pub(super) fn shift(result: &mut Value, offset: i64) -> Result<()> {
    for row in result
        .as_object_mut()
        .ok_or("missing motion arms")?
        .values_mut()
    {
        if let Some(k) = row["frame"].as_i64() {
            row["frame"] = json!(k + offset);
            for p in row["path"].as_array_mut().ok_or("missing path")? {
                p[0] = json!(p[0].as_i64().ok_or("missing observation")? + offset)
            }
        }
    }
    Ok(())
}
pub fn replay(
    stream: impl IntoIterator<Item = Result<Frame>>,
    view: &str,
    locations: &Value,
) -> Result<Value> {
    let start = anchor(view)?;
    let mut points = json!({});
    for a in ARMS {
        points[a] = json!(center(must(locations, a)?)?)
    }
    let p = center(&locations["indoor"])?;
    let mut trace = Trace::default();
    let observed = stream.into_iter().map(|item| {
        let f = item?;
        if let Some(p) = p {
            trace.sample(&f, p)?
        }
        Ok(f)
    });
    let mut out = motion::track(observed, view, &points, false, false)?;
    shift(&mut out, start)?;
    out["loss_only"] = json!({"frame":trace.frame(start),"reason":"loss_only","path":[]});
    Ok(out)
}
pub fn roster(root: &Path, models: &Path, indoor: bool) -> Result<Value> {
    let frames = if indoor {
        Some(score::verify(root)?)
    } else {
        None
    };
    let (source, movies) = if indoor {
        (root.join("fits/points.json"), root.join("movies.json"))
    } else {
        let file = "blind-predictions.json";
        if digest(&models.join(file))? != text(&load(&models.join("freeze.json"))?[file])? {
            return Err("predictions changed".into());
        }
        (models.join(file), root.to_path_buf())
    };
    let predictions = load(&source)?;
    let mut out = json!({});
    for r in list(&load(&movies)?)? {
        if keys(r)? != BTreeSet::from(["sequence", "view", "date", "path"]) {
            return Err("expected blind movie metadata".into());
        }
        let view = text(&r["view"])?;
        let key = format!(
            "{view}-{:03}",
            r["sequence"].as_u64().ok_or("invalid movie sequence")?
        );
        let path = Path::new(text(&r["path"])?);
        if out.get(&key).is_some() {
            return Err("repeated input".into());
        }
        if let Some(v) = &frames {
            if digest(path)? != text(&v[&key]["source"])? {
                return Err("mismatched movie".into());
            }
        }
        let row = must(&predictions, &key)?;
        let stream = Frames::open(path, view, false)?;
        let v = if indoor {
            replay(stream, view, row)?
        } else {
            times(stream, row, anchor(view)?)?
        };
        out[key] = v
    }
    Ok(out)
}
pub(super) fn freeze(study: &Path, names: &[&str], file: &str) -> Result<()> {
    let mut lock = json!({});
    for &k in names {
        lock[k] = json!(digest(&safe(study, k)?)?)
    }
    save(&safe(study, file)?, &lock)
}
pub fn replay_archived(root: &Path) -> Result<()> {
    let output = roster(root, &root.join("fits"), true)?;
    save(&root.join("motion.json"), &output)?;
    freeze(root, &LOCKED, "locked.json")
}
pub(super) fn run(args: &[String]) -> Result<()> {
    let [roster_file, models, output, rest @ ..] = args else {
        return Err("transfer-departure ROSTER MODELS NEW_OUTPUT [--freeze-study ROOT]".into());
    };
    let output = Path::new(output);
    let models = Path::new(models);
    let src = Path::new(roster_file);
    let study = match rest {
        [] => None,
        [option, root] if option == "--freeze-study" => Some(Path::new(root).canonicalize()?),
        _ => return Err("expected --freeze-study ROOT".into()),
    };
    if let Some(root) = &study {
        if src.canonicalize()? != root.join("blind.json")
            || models.canonicalize()? != root.join("models")
            || output
                .parent()
                .ok_or("missing output directory")?
                .canonicalize()?
                .join(output.file_name().ok_or("missing output file")?)
                != root.join("departure/timed.json")
        {
            return Err("mismatched study inputs".into());
        }
    }
    save(output, &roster(src, models, false)?)?;
    if let Some(root) = study {
        freeze(
            &root,
            &[
                "models/blind-predictions.json",
                "models/freeze.json",
                "models/inputs.json",
                "RUN.md",
                "inventory.jsonl",
                "blind.json",
                "departure/timed.json",
                "departure/sensitivity.json",
                "departure/sensitivity-roster.json",
            ],
            "departure/lock.json",
        )?
    }
    Ok(())
}

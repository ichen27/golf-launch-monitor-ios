//! Frozen marker-aligned field replay. Never feed monitor answers, reviewed
//! centres, or inferred clubs into the detector.
use super::{
    digest, fs, json, list, number, optics, point, read, score::angles, splits, string, write,
    BTreeMap, BTreeSet, Path, Result, Value, P, VIEWS,
};
use std::process::Command;

pub const TIMEBASE: f64 = 60_000.;
pub const METRICS: [&str; 3] = ["tm_ball_mph", "tm_launch_deg", "tm_direction_deg"];
pub type Centers = BTreeMap<i64, BTreeMap<usize, P>>;

pub(super) fn id(row: &Value) -> Result<i64> {
    row["id"]
        .as_i64()
        .ok_or_else(|| "expected integer event ID".into())
}

pub fn roster(path: &Path) -> Result<Vec<Value>> {
    let rows = read(path)?;
    let mut events = BTreeSet::new();
    let mut movies = BTreeSet::new();
    let mut result = Vec::new();
    for r in list(&rows)? {
        let token = id(r)?;
        let marker = number(&r["marker"])?;
        let file = string(&r["file"])?;
        let view = string(&r["view"])?;
        if !VIEWS.contains(&view)
            || marker <= 0.
            || !events.insert(token)
            || !movies.insert((file, marker.to_bits()))
        {
            return Err("expected unique events and positive movie times".into());
        }
        number(&r["x"])?;
        number(&r["y"])?;
        result.push(
            json!({"id":token,"view":view,"file":file,"marker":r["marker"],"x":r["x"],"y":r["y"]}),
        );
    }
    if result.is_empty() {
        return Err("missing field panel".into());
    }
    Ok(result)
}

fn inventory(markers: &Path, day: &str, out: &Path) -> Result<Value> {
    let mut rows = Vec::new();
    for r in roster(markers)? {
        let token = format!("field-{day}-{}", id(&r)?);
        rows.push(
            json!({"event_id":token,"family_id":token,"day":day,"dataset":"dimple-field",
            "version":"v1","split":"dev","modality":"phone","view":r["view"]}),
        );
    }
    let report = splits::check(&rows, &splits::Options::default())?;
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent)?;
    }
    splits::save(out, &rows)?;
    Ok(report)
}

pub fn recording(root: &Path, row: &Value) -> Result<(std::path::PathBuf, Value)> {
    let root = root.canonicalize()?;
    let video = root
        .join(string(&row["file"])?)
        .canonicalize()
        .map_err(|_| "expected original MOV")?;
    let sidecar = video.with_file_name("capture.json").canonicalize()?;
    if !video.starts_with(&root)
        || !sidecar.starts_with(&root)
        || !video
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("mov"))
    {
        return Err("expected original MOV and adjacent setup under input root".into());
    }
    let record = read(&sidecar)?;
    if video
        .parent()
        .and_then(Path::file_name)
        .and_then(|s| s.to_str())
        != Some(string(&record["id"])?)
    {
        return Err("movie and capture IDs disagree".into());
    }
    Ok((video, record))
}

pub struct Setup {
    pub video: std::path::PathBuf,
    pub camera: Value,
    pub pts: [i64; 27],
    pub provenance: Value,
}

pub fn setup(root: &Path, row: &Value) -> Result<Setup> {
    use super::{continuous, recorded};
    let (video, record) = recording(root, row)?;
    let view = string(&row["view"])?;
    let marker = number(&row["marker"])?;
    let (pose, index, source) = if view == "behind" {
        let data = recorded::probe(&video, None)?;
        let mut pose = recorded::measure(view, &record, &data, None)?;
        let setup = P::from_array(serde_json::from_value(pose["setup_px"].clone())?);
        let expected = 2. * recorded::pixel(row)? + 0.5;
        if pose["timescale"] != 60_000
            || number(&pose["fps"])? != 240.
            || pose["verified_clock"] != true
            || (number(&record["automatic"]["offsetSeconds"])? - marker).abs() > 0.0021
            || (setup - expected).abs().max_element() > 1e-5
        {
            return Err("expected 240 Hz Behind trigger and saved address".into());
        }
        let stamp: Vec<i64> = serde_json::from_value(pose["pts"].clone())?;
        let diff = |i: usize| (stamp[i] as f64 - marker * TIMEBASE).abs();
        let k = (0..stamp.len())
            .min_by(|&i, &j| diff(i).total_cmp(&diff(j)))
            .ok_or("no timestamps")?;
        if k < 2 || k + 24 >= stamp.len() || diff(k) > 1. {
            return Err("incomplete Behind window".into());
        }
        pose["mount_changed"] = json!(record["mountChanged"] == true);
        (pose, k, "saved trigger and lock")
    } else {
        let mut item = row.clone();
        item["teeMM"] = record["teeMM"].clone();
        let data = recorded::probe(&video, Some(marker))?;
        let (pose, _) = continuous::profile(&item, &record, &data)?;
        (pose, continuous::BEFORE, "reviewed departure and address")
    };
    let clock: Vec<i64> = serde_json::from_value(pose["pts"].clone())?;
    let pts = std::array::from_fn(|i| clock[index - 2 + i] - clock[index]);
    let provenance = json!({"marker_source":source,"initial_height_cm":record["lensCM"],
        "tee_mm":record["teeMM"],"heading":pose["heading_source"],"mount_changed":pose["mount_changed"],
        "initial_angle_in_range":pose["initial_angle_in_range"],"setup_sha256":digest(&video.with_file_name("capture.json"))?});
    Ok(Setup {
        video,
        camera: pose["camera"].clone(),
        pts,
        provenance,
    })
}

/// Check decoded presentation times against the separately inspected movie
/// packet clock. Return 27 or 37 greyscale images, plus the actual time offsets.
pub fn window(
    video: &Path,
    marker: f64,
    pts: &[i64],
    before: usize,
) -> Result<(Vec<u8>, Vec<i64>)> {
    let (offset, n) = match before {
        2 => (0.028, 35),
        12 => (0.070, 48),
        _ => return Err("expected native or temporal pre-roll".into()),
    };
    if !marker.is_finite() || marker <= 0. || pts.len() != 27 {
        return Err("invalid marker or packet time series".into());
    }
    let output = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-hide_banner",
            "-nostats",
            "-loglevel",
            "info",
            "-xerror",
            "-copyts",
            "-noautorotate",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-ss",
            &(marker - offset).max(0.).to_string(),
            "-i",
        ])
        .arg(video)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            "scale=960:540:flags=area,format=gray,showinfo=checksum=0",
            "-frames:v",
            &n.to_string(),
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "pipe:1",
        ])
        .output()?;
    let log = String::from_utf8_lossy(&output.stderr);
    let count = output.stdout.len() / optics::NPIXELS;
    let clock = log
        .lines()
        .filter_map(|line| {
            let (_, rest) = line.split_once(" n:")?;
            let (_, rest) = rest.split_once(" pts:")?;
            rest.split_whitespace().next()?.parse::<i64>().ok()
        })
        .take(count)
        .collect::<Vec<_>>();
    if !output.status.success()
        || !log.contains("time_base: 1/60000,")
        || clock.len() != count
        || count < 27
        || output.stdout.len() != count * optics::NPIXELS
    {
        return Err("unexpected decoded clock".into());
    }
    let distance = |p: i64| (p as f64 - marker * TIMEBASE).abs();
    let i = (0..count)
        .min_by(|&a, &b| distance(clock[a]).total_cmp(&distance(clock[b])))
        .unwrap();
    if i < before
        || i + 24 >= count
        || distance(clock[i]) > 1.
        || pts
            .iter()
            .enumerate()
            .any(|(j, &p)| clock[i - 2 + j] - clock[i] != p)
    {
        return Err("packet and decode clocks disagree".into());
    }
    let frames = output.stdout[(i - before) * optics::NPIXELS..(i + 25) * optics::NPIXELS].to_vec();
    Ok((
        frames,
        clock[i - before..i + 25]
            .iter()
            .map(|&v| v - clock[i])
            .collect(),
    ))
}

/// Keep the original mount height in the solver request after rebasing
/// the observed resting centre to the tee. Durations use measured PTS.
pub fn observed(
    camera: &Value,
    tee_mm: f64,
    pts: &[i64],
    samples: &[[f64; 5]],
    token: &str,
) -> Result<Value> {
    let mut model = optics::Camera::read(camera)?;
    let h = model.eye.z;
    model.eye.z -= tee_mm * 0.001;
    model.focal *= 0.5;
    let mut observations = samples.to_vec();
    let mut ticks = Vec::new();
    for row in &mut observations {
        let tick = (row[0] * 240.).round_ties_even() as usize;
        if !(1..=24).contains(&tick) || pts.len() != 27 {
            return Err("invalid observation clock".into());
        }
        row[0] = pts[tick + 2] as f64 / TIMEBASE;
        ticks.push(tick);
    }
    let mut input = model.mount(token, &observations)?;
    input["height"] = json!(h);
    Ok(json!({"ticks":ticks,"input":input}))
}

pub(crate) fn csv_rows(path: &Path) -> Result<Vec<Value>> {
    let mut rdr = csv::Reader::from_path(path)?;
    let mut out = Vec::new();
    for record in rdr.deserialize::<BTreeMap<String, String>>() {
        out.push(json!(record?));
    }
    Ok(out)
}

pub fn paired<'a>(rows: &'a [Value], matches: &'a [Value]) -> Result<Vec<(&'a Value, &'a Value)>> {
    let mut ids = BTreeMap::new();
    for row in rows {
        if ids.insert(id(row)?, row).is_some() {
            return Err("duplicate predictions".into());
        }
    }
    if ids.is_empty() {
        return Err("missing predictions".into());
    }
    let mut seen = BTreeSet::new();
    let mut pairs = Vec::new();
    for (i, reference) in matches.iter().enumerate() {
        let camera = string(&reference["camera"])?;
        if camera.is_empty() {
            continue;
        }
        let token = string(&reference["measurement_id"])?;
        let row = ids.remove(&(i as i64 + 1)).ok_or("missing filmed event")?;
        let dt =
            (number(&row["marker"])? - string(&reference["movie_seconds"])?.parse::<f64>()?).abs();
        if token.is_empty()
            || !seen.insert(token)
            || row["view"] != camera.to_lowercase()
            || row["file"] != reference["video"]
            || !dt.is_finite()
            || dt > 0.00003
        {
            return Err("incomplete or ambiguous paired field panel".into());
        }
        pairs.push((row, reference));
    }
    if !ids.is_empty() {
        return Err("unmatched predictions".into());
    }
    Ok(pairs)
}

pub(super) fn centers(rows: &[Value], path: &Path) -> Result<Centers> {
    let mut views = BTreeMap::new();
    for r in rows {
        views.insert(id(r)?, string(&r["view"])?);
    }
    let mut result = Centers::new();
    for c in csv_rows(path)? {
        let i = string(&c["sim_index"])?.parse::<i64>()?;
        let j = string(&c["after_marker_frames"])?.parse::<usize>()?;
        let p = P::new(string(&c["x_960"])?.parse()?, string(&c["y_540"])?.parse()?);
        let view = string(&c["angle"])?.to_lowercase();
        if views.get(&i) != Some(&view.as_str())
            || !(1..=16).contains(&j)
            || !p.is_finite()
            || result.entry(i).or_default().insert(j, p).is_some()
        {
            return Err("unknown, repeated or malformed centre".into());
        }
    }
    Ok(result)
}

pub(super) fn truth(reference: &Value) -> Result<[Option<f64>; 3]> {
    let mut result = [None; 3];
    for (i, k) in METRICS.iter().enumerate() {
        let s = string(&reference[*k])?;
        if !s.is_empty() {
            let v = s.parse::<f64>()?;
            if !v.is_finite() {
                return Err("invalid monitor value".into());
            }
            result[i] = Some(v);
        }
    }
    Ok(result)
}

pub(super) fn delta(v: &Value, target: [Option<f64>; 3]) -> Result<Value> {
    let estimated = angles(point(v)?);
    let diff: [Option<f64>; 3] = std::array::from_fn(|i| {
        target[i].map(|actual| {
            let d = estimated[i] - actual;
            if i == 2 {
                (d + 180.).rem_euclid(360.) - 180.
            } else {
                d
            }
        })
    });
    Ok(json!(diff))
}

fn detail(row: &Value, reference: &Value, centers: &BTreeMap<usize, P>) -> Result<Value> {
    let native = &row["native"];
    let status = string(&native["result"])?;
    let ticks = row.get("ticks").map(list).transpose()?.unwrap_or(&[]);
    let samples = row["input"]
        .get("observations")
        .map(list)
        .transpose()?
        .unwrap_or(&[]);
    if ticks.len() != samples.len() {
        return Err("mismatched sample count".into());
    }
    let mut observed = BTreeMap::new();
    for (k, s) in ticks.iter().zip(samples) {
        let i = k.as_u64().ok_or("invalid frame")? as usize;
        let p = P::new(number(&s[1])?, number(&s[2])?);
        if observed.insert(i, p).is_some() {
            return Err("duplicate observation".into());
        }
    }
    let hits = centers
        .iter()
        .filter(|(k, p)| observed.get(*k).is_some_and(|q| q.distance(**p) <= 3.))
        .count();
    let mut item = json!({"id":id(row)?,"view":row["view"],"result":status,"observations":observed.len(),
        "reviewed":centers.len(),"hits":hits,"inliers":native["count"].as_u64().unwrap_or(0),"arm":row["selected"]});
    match status {
        "noFit" | "clockGap" => return Ok(item),
        "resolved" | "tentative" => {}
        _ => return Err("unexpected reading status".into()),
    }
    let target = truth(reference)?;
    item["reference"] = json!(target);
    item["native_error"] = delta(&native["velocity"], target)?;
    item["corrected_error"] = delta(&row["corrected"], target)?;
    Ok(item)
}

pub(super) fn errors(rows: &[&Value], key: &str) -> Result<Value> {
    let mut result = json!({});
    let mut within = 0;
    let mut metrics: [Vec<f64>; 3] = std::array::from_fn(|_| Vec::new());
    for r in rows {
        let values = serde_json::from_value::<[Option<f64>; 3]>(r[key].clone())?;
        within += usize::from(
            values
                .into_iter()
                .zip([3., 1.5, 1.5])
                .all(|(v, limit)| v.is_some_and(|x| x.abs() <= limit)),
        );
        for (xs, x) in metrics.iter_mut().zip(values) {
            xs.extend(x);
        }
    }
    for (name, values) in ["speed_mph", "elevation_deg", "direction_deg"]
        .into_iter()
        .zip(metrics)
    {
        let n = values.len();
        result[name] = json!({"n":n,"mae":(n>0).then(||values.iter().map(|x|x.abs()).sum::<f64>()/n as f64),
            "bias":(n>0).then(||values.iter().sum::<f64>()/n as f64)});
    }
    result["within_all_limits"] = json!(within);
    Ok(result)
}

pub(super) fn summarize(rows: &[&Value]) -> Result<Value> {
    let select = |s: &str| {
        rows.iter()
            .copied()
            .filter(|r| r["result"] == s)
            .collect::<Vec<_>>()
    };
    let resolved = select("resolved");
    let tentative = select("tentative");
    let count = |key: &str, value: &str| rows.iter().filter(|r| r[key] == value).count();
    let sum = |key: &str| rows.iter().map(|r| r[key].as_u64().unwrap()).sum::<u64>();
    let four = |key: &str| {
        rows.iter()
            .filter(|r| r[key].as_u64().unwrap() >= 4)
            .count()
    };
    Ok(
        json!({"attempts":rows.len(),"resolved":resolved.len(),"tentative":tentative.len(),"no_fit":count("result","noFit"),
        "clock_gap":count("result","clockGap"),"day":count("arm","day"),"mixed":count("arm","mixed"),
        "four_observations":four("observations"),"reviewed_centers":sum("reviewed"),"matched_within_three_px":sum("hits"),
        "four_reviewed":four("reviewed"),"four_matched":four("hits"),"native":errors(&resolved,"native_error")?,
        "corrected":errors(&resolved,"corrected_error")?,"tentative_diagnostic":errors(&tentative,"native_error")?}),
    )
}

pub fn evaluate(matches: &Path, folder: &Path, reviewed: Option<&Path>) -> Result<(Value, Value)> {
    let frozen = read(&folder.join("freeze.json"))?;
    let path = folder.join("predictions.json");
    if digest(&path)? != frozen["predictions"] {
        return Err("field predictions changed before scoring".into());
    }
    let predictions = read(&path)?;
    let rows = list(&predictions)?;
    let references = csv_rows(matches)?;
    let review = reviewed
        .map(|p| centers(rows, p))
        .transpose()?
        .unwrap_or_default();
    let none = BTreeMap::new();
    let mut records = Vec::new();
    for (r, reference) in paired(rows, &references)? {
        records.push(detail(r, reference, review.get(&id(r)?).unwrap_or(&none))?);
    }
    let mut totals = json!({});
    for view in VIEWS {
        totals[view] = summarize(
            &records
                .iter()
                .filter(|r| r["view"] == view)
                .collect::<Vec<_>>(),
        )?;
    }
    let result = json!({"scope":"Marker-aligned development replay with unverified saved mounts. No automatic trigger or field accuracy claim.",
        "attempts":references.len(),"unfilmed":references.len()-records.len(),"predictions":frozen["predictions"],
        "matches":digest(matches)?,"centers":reviewed.map(digest).transpose()?,"views":totals,
        "combined":summarize(&records.iter().collect::<Vec<_>>())?});
    Ok((Value::Array(records), result))
}

pub fn run(args: &[String]) -> Result<()> {
    let report=match args{
        [op,markers,day,out] if op=="inventory"=>inventory(Path::new(markers),day,Path::new(out))?,
        [op,matches,folder,opts @ ..] if op=="score"=>{
            let mut centers=None;
            let mut out=None;
            let (options, remainder)=opts.as_chunks::<2>();
            for flag in options{
                match flag[0].as_str(){
                    "--centers" if centers.is_none()=>centers=Some(Path::new(&flag[1])),
                    "--out" if out.is_none()=>out=Some(Path::new(&flag[1])),
                    _=>return Err("unknown or duplicate flight-field flag".into())
                }
            }
            if !remainder.is_empty(){return Err("missing flag value".into());}
            let (details,result)=evaluate(Path::new(matches),Path::new(folder),centers)?;
            if let Some(dest)=out{fs::create_dir(dest)?;}
            let dest=out.unwrap_or(Path::new(folder));
            if dest.join("score.json").try_exists()?{return Err("choose a fresh field score destination".into());}
            write(&dest.join("details.json"),&details)?;
            write(&dest.join("score.json"),&result)?;
            result
        },
        [cmd,..] if cmd=="predict"=>return Err("retired field detector prediction. Use a frozen historical panel".into()),
        _=>return Err("expected flight-field inventory MARKERS DAY NEW_INVENTORY.jsonl | score MATCHES FOLDER [--centers CSV] [--out NEW_OUTPUT]".into()),
    };
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}

#[cfg(test)]
mod tests;

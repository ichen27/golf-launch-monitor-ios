//! Offline silhouette displacement, separate from calibrated strike distance.
use super::{
    json, parse, pose, read,
    rotation::{self, arc, line, read_burst, sample, Burst},
    Path, Result, Value, P,
};
use crate::portrait::views::{
    rotation_setup,
    score::{camera_azimuth, lateral_mm},
};

pub fn intercepts(rows: &[[f64; 3]]) -> Option<[f64; 4]> {
    if rows.len() < 4 || rows.iter().flatten().any(|v| !v.is_finite()) {
        return None;
    }
    let mut result = [0.; 4];
    for (j, sign) in [-1., 1.].into_iter().enumerate() {
        let keep: Vec<_> = rows
            .iter()
            .filter(|r| (0.002..=0.0165).contains(&(sign * r[0])))
            .collect();
        let mut dt: Vec<_> = keep.iter().map(|r| 1000. * r[0].abs()).collect();
        dt.sort_unstable_by(f64::total_cmp);
        if dt.len() < 2 || dt[0] > 8. || dt.last()? - dt[0] < 3. {
            return None;
        }
        for axis in 0..2 {
            let pairs: Vec<_> = keep.iter().map(|r| (r[0] * 1000., r[axis + 1])).collect();
            result[j * 2 + axis] = line(&pairs)[0];
        }
    }
    Some(result)
}

pub fn motion(burst: &Burst, speed: f64, wood: bool) -> Result<Option<[f64; 4]>> {
    if !burst.valid() || !(speed > 0. && speed <= 160.) {
        return Err("expected a timestamp per ordered frame".into());
    }
    if burst.times.len() < 4 {
        return Ok(None);
    }
    let background = burst.background(false);
    let mut observations = vec![];
    for (frame, &t) in burst.images.iter().zip(&burst.times) {
        let (pos, scale, time) = arc(burst.camera, burst.ball, t, speed, wood)?;
        if !(0.002..=0.0165).contains(&time.abs()) {
            continue;
        }
        let extent = 0.096 * scale;
        let local = pos - burst.origin;
        if local.min_element() < extent
            || local.x + extent >= (burst.width - 1) as f64
            || local.y + extent >= (burst.height - 1) as f64
        {
            continue;
        }
        let mut sum = 0.;
        let mut moment = P::ZERO;
        for j in -48..=48 {
            for i in -48..=48 {
                let offset = P::new(i as f64, j as f64) * 2.;
                let world = pos + offset * (scale / 1000.);
                if world.distance(burst.ball * 2. + 0.5) <= scale * 0.025 {
                    continue;
                }
                let p = world - burst.origin;
                let diff =
                    (sample(frame, burst.width, p) - sample(&background, burst.width, p)).abs();
                let prior = (-0.5 * ((offset.x / 45.).powi(2) + (offset.y / 32.).powi(2))).exp();
                let weight = prior * ((diff - 12.) / 40.).clamp(0., 1.);
                sum += weight;
                moment += weight * offset;
            }
        }
        if sum >= 80. {
            observations.push([time, moment.x / sum, moment.y / sum]);
        }
    }
    Ok(intercepts(&observations))
}

pub fn extract(movie: &Path, config: &Value) -> Result<Option<[f64; 4]>> {
    let Some(burst) = read_burst(movie, config)? else {
        return Ok(None);
    };
    motion(
        &burst,
        parse(&config["club_mph"])?,
        config.get("wood").map(parse).transpose()?.unwrap_or(false),
    )
}

/// Frozen synthetic comparison only. Neither fit sees an answer record.
pub fn synthetic(folder: &Path, row: &Value) -> Result<Value> {
    let missing = json!({"motion":null,"pose_mm":null});
    if row.get("launch").is_none() {
        return Ok(missing);
    }
    let mut record = row.clone();
    record["times"] = json!((0..88).map(|i| i as f64 / 240.).collect::<Vec<_>>());
    let cfg = rotation_setup(&read(&folder.join("setup.json"))?, &record)?;
    let Some(burst) = read_burst(&folder.join("swing.mp4"), &cfg)? else {
        return Ok(missing);
    };
    let speed = parse(&cfg["club_mph"])?;
    let wood = parse(&cfg["wood"])?;
    let cue = motion(&burst, speed, wood)?;
    let launch = &row["launch"];
    let input = [
        parse(&launch["mph"])?,
        parse(&launch["elevation"])?,
        parse(&launch["direction"])?,
    ];
    let options = pose::Options {
        difference: true,
        known_family: true,
        ..Default::default()
    };
    let pose = pose::fit(&burst, input, speed, wood, options)?;
    Ok(json!({"motion":cue,"pose_mm":pose.map(|p|[p.parameters[0]*1000.,p.parameters[1]*1000.])}))
}

/// Add image cues to the native reading without exposing any answer folder.
pub fn predict(folder: &Path, mut row: Value) -> Result<Value> {
    if row.get("launch").is_some() {
        let cfg = rotation_setup(&read(&folder.join("setup.json"))?, &row)?;
        let (edges, fit) = rotation::replay(&folder.join("swing.mp4"), &cfg)?;
        row["edgeCount"] = json!(edges.len());
        if let Some(r) = fit {
            row["rotation"] = json!([r.before_deg, r.before_deg_ms, r.change(), r.excess()]);
        }
    }
    row.as_object_mut()
        .ok_or("invalid native reading")?
        .remove("times")
        .ok_or("missing native clock")?;
    Ok(row)
}

pub fn run(args: &[String]) -> Result<()> {
    let [mode, movie, path] = args else {
        return Err("contact-motion phone MOVIE CONFIG".into());
    };
    if mode != "phone" {
        return Err("the synthetic contact grid is retired".into());
    }
    let cfg = read(Path::new(path))?;
    let cue = json!(extract(Path::new(movie), &cfg)?);
    let offset = lateral_mm(&cue, camera_azimuth(&cfg)?);
    println!("{}", json!({"motion":cue,"lateral_mm":offset}));
    Ok(())
}

/// Replay archived inputs with a caller-supplied native detector. Only paths
/// below the clips directory are passed to that process, one JSON reply per
/// clip. The evaluator and answer directory are deliberately separate.
pub fn replay_views(clips: &Path, output: &Path, binary: &Path) -> Result<()> {
    use super::error;
    use std::{
        fs,
        io::{BufRead, BufReader, Write},
        process::{Command, Stdio},
    };
    let mut paths = fs::read_dir(clips)
        .map_err(error)?
        .filter_map(|entry| match entry {
            Ok(row) if row.path().is_dir() => Some(Ok(row.path())),
            Ok(_) => None,
            Err(e) => Some(Err(error(e))),
        })
        .collect::<Result<Vec<_>>>()?;
    paths.sort();
    fs::create_dir(output).map_err(error)?;
    let mut process = Command::new(binary.canonicalize().map_err(error)?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(error)?;
    let replay: Result<()> = (|| {
        let mut input = process.stdin.take().ok_or("missing native input")?;
        let mut replies = BufReader::new(process.stdout.take().ok_or("missing native output")?);
        for path in paths {
            let id = path
                .file_name()
                .and_then(|n| n.to_str())
                .ok_or("invalid clip ID")?;
            let canonical = path.canonicalize().map_err(error)?;
            let folder = canonical
                .to_str()
                .filter(|v| !v.contains(['\n', '\r']))
                .ok_or("invalid clip path")?;
            writeln!(input, "{folder}").map_err(error)?;
            input.flush().map_err(error)?;
            let mut reply = String::new();
            if replies.read_line(&mut reply).map_err(error)? == 0 {
                return Err(format!("native replay failed for {id}"));
            }
            let result = predict(&path, serde_json::from_str(&reply).map_err(error)?)?;
            let mut file =
                fs::File::create_new(output.join(format!("{id}.json"))).map_err(error)?;
            writeln!(file, "{result}").map_err(error)?;
        }
        Ok(())
    })();
    if replay.is_err() {
        let _ = process.kill();
    }
    let status = process.wait().map_err(error)?;
    replay?;
    if !status.success() {
        return Err("native replay failed".into());
    }
    Ok(())
}

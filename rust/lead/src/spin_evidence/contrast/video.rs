use super::{
    align_screen, ball_height, candidates, error, estimate, image::median3, json, link, median,
    parse, profile, propose_screen, read, Bgr, BurstCamera, Path, Result, Track, Value, P,
};
use crate::spin_evidence::dual::capture;
use std::process::Command;

pub(super) fn validate_times(times: &[f64]) -> Result<()> {
    if times.len() < 2
        || times.iter().any(|v| !v.is_finite())
        || times.windows(2).any(|p| p[0] >= p[1])
    {
        return Err("need monotonic frame times".into());
    }
    let interval =
        median(times.windows(2).map(|p| p[1] - p[0]).collect()).ok_or("missing timestamps")?;
    if !(230.0..=250.).contains(&interval.recip()) {
        return Err("expected a 240 fps burst".into());
    }
    Ok(())
}

pub(super) fn decode(
    path: &Path,
    total: usize,
    begin: usize,
    end: usize,
    mut consume: impl FnMut(usize, Bgr<'_>) -> Result<()>,
) -> Result<()> {
    if end > total || end <= begin {
        return Err("incomplete recording".into());
    }
    let output = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-threads",
            "2",
            "-select_streams",
            "v:0",
            "-count_packets",
            "-show_entries",
            "stream=width,height,nb_frames,nb_read_packets",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(error)?;
    if !output.status.success() {
        return Err("unable to read burst movie".into());
    }
    let info: Value = serde_json::from_slice(&output.stdout).map_err(error)?;
    let stream = &info["streams"][0];
    let frames = ["nb_frames", "nb_read_packets"]
        .iter()
        .find_map(|k| stream[k].as_str()?.parse::<usize>().ok());
    if stream["width"] != 1920 || stream["height"] != 1080 || frames != Some(total) {
        return Err("expected one timestamp per 1920 by 1080 frame".into());
    }
    let mut index = begin;
    capture::frames(path, begin, end - begin, 1920 * 1080 * 3, |pixels| {
        consume(index, Bgr::frame(pixels)?)?;
        index += 1;
        Ok(())
    })
}

pub struct Observation {
    pub first: Vec<u8>,
    pub resting: Vec<Vec<u8>>,
    pub track: Track,
    pub times: Vec<f64>,
}

pub fn observe(
    movie: &Path,
    timestamps: &[f64],
    center: P,
    start: usize,
    crop: Option<[usize; 4]>,
) -> Result<Observation> {
    validate_times(timestamps)?;
    if start < 90 || start.checked_add(18).is_none_or(|n| n > timestamps.len()) {
        return Err("need a full impact window".into());
    }
    let [x, y, x1, y1] = crop.unwrap_or([0, 0, 960, 540]);
    if x >= x1 || y >= y1 || x1 > 960 || y1 > 540 {
        return Err("invalid crop".into());
    }
    let roi = [x * 2, y * 2, x1 * 2, y1 * 2];
    let origin = P::new(x as f64, y as f64);
    let [w, h] = [(x1 - x) * 2, (y1 - y) * 2];
    let (mut first, mut resting, mut bg, mut reference, mut motion) =
        (vec![], vec![], vec![], vec![], vec![]);
    decode(movie, timestamps.len(), 0, start + 18, |i, frame| {
        if i == 0 {
            first = frame.data.to_vec();
        }
        if i >= start {
            let region = frame.crop(roi)?;
            motion.push(candidates(
                Bgr::new(&region, w, h)?,
                Bgr::new(&reference, w, h)?,
                2,
                origin,
            )?);
        } else {
            match start - i {
                90 | 60 | 30 => resting.push(frame.data.to_vec()),
                7..=9 => {
                    bg.push(frame.crop(roi)?);
                    if bg.len() == 3 {
                        reference = median3(&bg)?;
                        bg.clear();
                    }
                }
                _ => (),
            }
        }
        Ok(())
    })?;
    let times = timestamps[start..start + 18].to_vec();
    let track = link(&motion, &times, center)?;
    Ok(Observation {
        first,
        resting,
        track,
        times,
    })
}

pub fn replay(
    data: &Observation,
    camera: BurstCamera,
    center: P,
    edge: Option<[P; 2]>,
    scan: bool,
) -> Result<Value> {
    if data.track.len() < 5 {
        return Ok(Value::Null);
    }
    let first = Bgr::frame(&data.first)?;
    let edge = match edge {
        Some(p) => p,
        None => propose_screen(first, center)?,
    };
    let camera = align_screen(camera, first, edge)?;
    let resting = data
        .resting
        .iter()
        .map(|r| Bgr::frame(r))
        .collect::<Result<Vec<_>>>()?;
    let (camera, origin) = ball_height(camera, &resting, center, 7.)?;
    Ok(if scan {
        profile(camera, origin, &data.track, &data.times)
    } else {
        json!(estimate(camera, origin, &data.track, &data.times))
    })
}

pub fn run(args: &[String]) -> Result<()> {
    let mut files = vec![];
    let (mut auto, mut scan) = (false, false);
    for arg in args {
        match arg.as_str() {
            "--auto-screen" => auto = true,
            "--profile-readout" => scan = true,
            x if !x.starts_with('-') => files.push(Path::new(x)),
            _ => return Err("unknown burst option".into()),
        }
    }
    let [movie, config] = files[..] else {
        return Err("burst-replay MOVIE CONFIG [--auto-screen] [--profile-readout]".into());
    };
    let cfg = read(config)?;
    let camera = BurstCamera::from_config(&cfg)?;
    let center = P::from_array(parse(&cfg["ball"])?);
    let edge = if auto {
        None
    } else {
        Some(parse::<[[f64; 2]; 2]>(&cfg["screen"])?.map(P::from_array))
    };
    let times: Vec<f64> = parse(&cfg["times"])?;
    let data = observe(
        movie,
        &times,
        center,
        parse(&cfg["start"])?,
        parse(&cfg["crop"])?,
    )?;
    println!("{}", replay(&data, camera, center, edge, scan)?);
    Ok(())
}

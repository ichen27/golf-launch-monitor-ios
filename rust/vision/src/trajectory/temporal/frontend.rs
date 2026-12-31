//! Launch-v1 inference, shared cache and timing sample. Detector and refiner
//! only see the image stream. Read the camera after measuring the pixels.
use super::predict::{solve, Heads};
use super::*;
use crate::{
    model::Model,
    trajectory::{crop, refine, replay::read_frames, Trajectory},
};

const DENSE: &str = "f738899b6d4deec5b0263a03adeb7708231892e72d14e28e3ac21b7ec5c74884";
pub(super) const PRECISION: &str =
    "5b57d83bd6cb4999059fd28561ac3209cf330f68f232e2b7624cfd41551f9f8a";

pub fn released(weights: &Path, device: Device) -> Result<Trajectory> {
    let dense = weights.join("dense-15.pt");
    let detail = weights.join("precision.pt");
    if sha(&dense)? != DENSE || sha(&detail)? != PRECISION {
        return Err("wrong launch-v1 front end".into());
    }
    Trajectory::load(&dense, Some(&detail), device)
}

pub(super) fn embed(net: &Model, images: &[u8]) -> Result<Vec<Embedding>> {
    let mut z = Vec::new();
    if !images.len().is_multiple_of(32 * 32 * 6) {
        return Err("incomplete detail image".into());
    }
    for batch in images.chunks(512 * 32 * 32 * 6) {
        let pixels = Tensor::from_slice(batch).view([-1, 32, 32, 6]);
        let raw = net
            .embedding(&pixels)?
            .to_device(Device::Cpu)
            .to_kind(Kind::Half)
            .to_kind(Kind::Float);
        if !bool::try_from(raw.isfinite().all())? {
            return Err("nonfinite frozen embedding".into());
        }
        for row in Vec::<Vec<f32>>::try_from(raw)? {
            z.push(row.try_into().map_err(|_| "invalid embedding dimensions")?);
        }
    }
    Ok(z)
}
pub fn encode(net: &Trajectory, frames: &[Vec<u8>], setup: &Value) -> Result<Value> {
    let detail = net.precision.as_ref().ok_or("missing precision network")?;
    let hits = net.proposals(frames, 960, 540)?;
    let points = refine(detail, frames, 960, 540, &hits)?
        .into_iter()
        .map(|row| row.into_iter().map(Vec::from).collect())
        .collect::<trajectory::Detections>();
    let cam = Lens::parse(&setup["camera"])?;
    let track = trajectory::moving_points(&cam, &points)?;
    if track.points.is_empty() {
        return Ok(json!({"origin":[],"track":[],"features":[],"embedding":[]}));
    }
    let mut patches = Vec::new();
    let mut features = vec![];
    let mut path = vec![];
    for item in track.points {
        let i = item.frame;
        let mut p = item.row();
        let j = points[i]
            .iter()
            .position(|x| x == &p[1..])
            .ok_or("track and measurement disagree")?;
        let &[x, y, _, _] = hits[i]
            .iter()
            .filter(|r| r[3] >= 0.13)
            .nth(j)
            .ok_or("missing proposal")?;
        let (image, [a, b]) = crop(&frames[i], &frames[0], 960, 540, [x, y])?;
        patches.extend(image);
        features.push(json!([
            i,
            a,
            b,
            setup["exposure_s"],
            cam.camera.readout,
            cam.camera.focal
        ]));
        let mut row = json!([i]);
        row.as_array_mut()
            .unwrap()
            .extend(p.drain(1..).map(Value::from));
        path.push(row);
    }
    let embedding = embed(detail, &patches)?
        .into_iter()
        .map(Vec::from)
        .collect::<Vec<_>>();
    Ok(json!({"origin":track.origin,"track":path,"features":features,"embedding":embedding}))
}

pub fn benchmark_run(
    directory: &Path,
    lock: &Value,
    dense: &Path,
    precision: &Path,
    device: Device,
) -> Result<Value> {
    let model = Trajectory::load(dense, Some(precision), device)?;
    let inputs = benchmark::inputs(directory, lock)?;
    let mut predictions = json!({});
    for (uid, setup) in inputs.as_object().ok_or("invalid inputs")? {
        let frames = read_frames(&directory.join(format!("{uid}.npz")))?;
        let rows = model
            .detect(&frames)?
            .into_iter()
            .map(|r| r.into_iter().map(Vec::from).collect())
            .collect::<trajectory::Detections>();
        let (_, estimate) = trajectory::measure(&Lens::parse(&setup["camera"])?, &rows, None)?;
        predictions[uid] = json!(estimate.map(|[s, u, h, _, _]| [s, u, h]));
    }
    Ok(
        json!({"inputs_sha256":lock["inputs_sha256"],"predictions":predictions,"model":"DenseBall + PrecisionNet / regulation fit",
              "device":format!("{device:?}").to_lowercase(),"weights":[sha(dense)?,sha(precision)?]}),
    )
}

pub fn cache(
    directory: &Path,
    split: &str,
    weights: &Path,
    out: &Path,
    device: Device,
) -> Result<()> {
    let net = released(weights, device)?;
    let lock = benchmark::lock(split)?;
    let inputs = benchmark::inputs(directory, &lock)?;
    fs::create_dir_all(out)?;
    let rows = inputs.as_object().ok_or("missing benchmark inputs")?;
    // A rendezvous channel bounds memory to the current burst and one ahead.
    std::thread::scope(|scope| -> Result<()> {
        let (sender, receiver) = std::sync::mpsc::sync_channel(0);
        scope.spawn(move || {
            for (uid, setup) in rows {
                let path = directory.join(format!("{uid}.npz"));
                if sender
                    .send((uid, setup, read_frames(&path).map_err(|e| e.to_string())))
                    .is_err()
                {
                    break;
                }
            }
        });
        for (uid, setup, frames) in receiver {
            let target = out.join(format!("{uid}.json"));
            let frames = frames?;
            if target.exists() {
                let prior: Value = serde_json::from_slice(&fs::read(&target)?)?;
                if prior["uid"] != *uid
                    || prior["setup"] != *setup
                    || prior["manifest"] != lock["inputs_sha256"]
                {
                    return Err("stale cached observation".into());
                }
                continue;
            }
            let start = Instant::now();
            let mut record = encode(&net, &frames, setup)?;
            record["inference_seconds"] = json!(start.elapsed().as_secs_f64());
            record["uid"] = json!(uid);
            record["setup"] = setup.clone();
            record["manifest"] = lock["inputs_sha256"].clone();
            let mut tmp = tempfile::NamedTempFile::new_in(out)?;
            serde_json::to_writer(&mut tmp, &record)?;
            tmp.persist_noclobber(target)?;
        }
        Ok(())
    })
}

fn times(ms: &[f64]) -> [f64; 2] {
    let mut x = ms.to_vec();
    x.sort_by(f64::total_cmp);
    [0.5, 0.95].map(|q| {
        let j = q * (x.len() - 1) as f64;
        let low = j.floor() as usize;
        x[low] + j.fract() * (x[j.ceil() as usize] - x[low])
    })
}

#[cfg(unix)]
fn peak_rss() -> Result<i64> {
    let mut info = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: getrusage receives writable storage and initializes it on success.
    let data = unsafe {
        if libc::getrusage(libc::RUSAGE_SELF, info.as_mut_ptr()) != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        info.assume_init()
    };
    Ok(data.ru_maxrss as i64)
}

/// Preserve the three warm-up clips and reuse each timed detector pass for
/// all heads. Peak RSS is in the host's native getrusage units.
#[cfg(unix)]
pub fn measure(directory: &Path, weights: &Path, models: &Heads, device: Device) -> Result<Value> {
    let net = released(weights, device)?;
    let lock = benchmark::lock("dev")?;
    let inputs = benchmark::inputs(directory, &lock)?;
    let mut shared = vec![];
    let mut stats: BTreeMap<_, Vec<f64>> = models.keys().map(|name| (name, vec![])).collect();
    for (i, (uid, setup)) in inputs
        .as_object()
        .ok_or("missing development clips")?
        .iter()
        .take(53)
        .enumerate()
    {
        let path = directory.join(format!("{uid}.npz"));
        let begin = Instant::now();
        let mut r = encode(&net, &read_frames(&path)?, setup)?;
        let time = begin.elapsed().as_secs_f64() * 1000.;
        r["setup"] = setup.clone();
        if i >= 3 {
            shared.push(time)
        }
        for (name, head) in models {
            let start = Instant::now();
            let delta = match head {
                Some(h) => h.corrections(std::slice::from_ref(&r))?.remove(0),
                None => None,
            };
            solve(&r, delta.as_deref(), name != "original")?;
            if i >= 3 {
                stats
                    .get_mut(name)
                    .unwrap()
                    .push(start.elapsed().as_secs_f64() * 1000.)
            }
        }
    }
    if shared.len() != 50 {
        return Err("missing timing clips".into());
    }
    let mut total = json!({});
    let mut fit = json!({});
    for (name, ms) in stats {
        fit[name] = json!(times(&ms));
        total[name] = json!(times(
            &ms.iter()
                .zip(&shared)
                .map(|(x, y)| x + y)
                .collect::<Vec<_>>()
        ));
    }
    Ok(
        json!({"device":format!("{device:?}").to_lowercase(),"count":shared.len(),"peak_rss":peak_rss()?,"frontend_ms":times(&shared),"total_ms":total,"head_and_fit_ms":fit}),
    )
}

#[test]
#[ignore = "private benchmark inputs and matched full-frame detector"]
fn frozen_frontend() -> Result<()> {
    tch::set_num_threads(2);
    let original = std::path::PathBuf::from(std::env::var("LEAD_ROUNDS")?);
    let net = released(&original.join("trajectory"), Device::Cpu)?;
    let mut seen = 0;
    for event in predict::records(
        &original.join("temporal-v1"),
        "dev",
        &benchmark::lock("dev")?,
        None,
    )?
    .take(6)
    {
        let event = event?;
        let uid = event["uid"].as_str().unwrap();
        let source = original.join(format!("benchmark-v1/inference/dev/{uid}.npz"));
        assert_eq!(sha(&source)?, event["setup"]["sha256"]);
        let frames = read_frames(&source)?;
        let row = encode(&net, &frames, &event["setup"])?;
        let n = event["track"].as_array().unwrap().len();
        assert_eq!(row["track"].as_array().unwrap().len(), n, "{uid}");
        assert_eq!(row["features"], event["features"], "{uid}");
        for (k, v) in [("track", 0.01), ("embedding", 0.01)] {
            let vals = |r: &Value| {
                serde_json::from_value::<Vec<Vec<f64>>>(r[k].clone())
                    .unwrap()
                    .into_iter()
                    .flatten()
            };
            let peak = vals(&row)
                .zip(vals(&event))
                .map(|(a, b)| (a - b).abs())
                .fold(0_f64, f64::max);
            eprintln!("{uid} {k} {peak}");
            assert!(peak < v);
        }
        seen += n;
    }
    assert!(seen > 0);
    Ok(())
}

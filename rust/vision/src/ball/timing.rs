//! Historical sensitivity to signed row timing on full-frame synthetic
//! strikes. Detect once, then fit the same observations with each clock.
use super::*;
use lead::spin_evidence::simulation::images::Lens;
use std::{
    collections::BTreeMap,
    io::Write,
    process::{Command, Stdio},
};

fn pipe(args: &[&str], data: &[u8]) -> Result<Vec<u8>> {
    let mut process = Command::new("ffmpeg")
        .args(["-v", "error", "-threads", "1"])
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut sink = process.stdin.take().ok_or("missing transcoder input")?;
    let result = std::thread::scope(|scope| -> Result<_> {
        let writer = scope.spawn(move || sink.write_all(data));
        let reply = process.wait_with_output();
        writer
            .join()
            .map_err(|_| "transcoder writer interrupted")??;
        Ok(reply?)
    })?;
    if !result.status.success() || result.stdout.is_empty() {
        return Err("invalid AVC round trip".into());
    }
    Ok(result.stdout)
}
/// The extra pass starts from decoded JPEGs. It approximates a per-pixel
/// bit budget and cannot reproduce the actual phone encoder.
pub fn compress(frames: &[Vec<u8>]) -> Result<Vec<Vec<u8>>> {
    const BYTES: usize = 960 * 540 * 3;
    if frames.is_empty() || frames.iter().any(|v| v.len() != BYTES) {
        return Err("expected 960x540 RGB frames".into());
    }
    let avc = pipe(
        &[
            "-pix_fmt", "rgb24", "-f", "rawvideo", "-s", "960x540", "-r", "240", "-i", "pipe:0",
            "-c:v", "libx264", "-threads", "1", "-preset", "veryfast", "-pix_fmt", "yuv420p",
            "-bf", "0", "-g", "60", "-b:v", "18M", "-f", "h264", "pipe:1",
        ],
        &frames.concat(),
    )?;
    let raw = pipe(
        &[
            "-f",
            "h264",
            "-framerate",
            "240",
            "-i",
            "pipe:0",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-threads",
            "1",
            "pipe:1",
        ],
        &avc,
    )?;
    if raw.len() != frames.len() * BYTES {
        return Err("transcoder changed frame count".into());
    }
    Ok(raw
        .as_chunks::<BYTES>()
        .0
        .iter()
        .map(|rgb| rgb.to_vec())
        .collect())
}
fn within(estimate: Option<[f64; 4]>, shot: [f64; 3]) -> bool {
    estimate.is_some_and(|fit| {
        shot.into_iter()
            .zip([3., 1.5, 1.5])
            .zip(fit)
            .all(|((y, limit), p)| (p - y).abs() <= limit)
    })
}
#[derive(Default, serde::Serialize)]
struct Summary {
    strikes: usize,
    calibrated: usize,
    uncorrected: usize,
    both: usize,
}
impl Summary {
    fn observe(&mut self, a: bool, b: bool) {
        self.strikes += 1;
        self.calibrated += usize::from(a);
        self.uncorrected += usize::from(b);
        self.both += usize::from(a && b);
    }
}
pub fn score(folder: &Path, weights: &Path, h264: bool) -> Result<Value> {
    let model = BallNet::load(weights, Device::Cpu)?;
    let mut groups = BTreeMap::<&str, Summary>::new();
    for file in super::score::clips(folder, ".npz")? {
        let Video {
            mut frames,
            info,
            w,
            h,
            ..
        } = Video::read(&file)?;
        let flag = |name: &str| {
            info[name]
                .as_bool()
                .ok_or_else(|| format!("missing {name}"))
        };
        if flag("miss")? || flag("foam")? {
            continue;
        }
        let mut lens = Lens::parse(&info["camera"])?;
        if info["crop"] != json!([0, 0, w, h])
            || (lens.camera.width, lens.camera.height) != (w, h)
            || flag("empirical")?
        {
            return Err("expected full synthetic frames".into());
        }
        if h264 {
            frames = compress(&frames)?;
        }
        let observations = model.detect(&frames, w, h, None)?;
        let calibrated = track::measure(&lens, &observations, true, 5.)?.1;
        lens.camera.readout = 0.;
        let uncorrected = track::measure(&lens, &observations, true, 5.)?.1;
        let get = |i: usize| info["shot"][i].as_f64().ok_or("invalid reference launch");
        let shot = [get(0)?, get(1)?, get(2)?];
        let exposure = info["exposure"]
            .as_f64()
            .filter(|t| *t > 0.)
            .ok_or("invalid exposure")?;
        let group = if exposure > 0.00135 { "long" } else { "short" };
        groups
            .entry(group)
            .or_default()
            .observe(within(calibrated, shot), within(uncorrected, shot));
    }
    if groups.is_empty() {
        return Err("missing regulation strikes".into());
    }
    Ok(serde_json::to_value(groups)?)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_pass_counts_include_no_reads_and_exact_boundaries() {
        let shot = [108., 13., 1.];
        assert!(within(Some([111., 11.5, 2.5, 99.]), shot));
        assert!(!within(Some([108., 11.5, 2.51, 0.]), shot));
        assert!(!within(None, shot));
        let mut g = Summary::default();
        for (a, b) in [
            (true, true),
            (false, true),
            (false, false),
            (true, false),
            (true, false),
        ] {
            g.observe(a, b);
        }
        assert_eq!(
            json!(g),
            json!({"strikes":5,"calibrated":3,"uncorrected":2,"both":1})
        );
    }
    #[test]
    #[ignore = "local FFmpeg with libx264"]
    fn h264_keeps_each_frame_in_order() -> Result<()> {
        let frames = [12, 122, 249].map(|c| vec![c; 960 * 540 * 3]);
        let output = compress(&frames)?;
        for (a, b) in output.iter().zip(&frames) {
            assert!(a[0].abs_diff(b[0]) < 5);
        }
        assert!(compress(&[vec![0; 320]]).is_err());
        Ok(())
    }
}

//! Pilot-only proposal coverage. A Swift process sees packed luma frames,
//! a regular frame clock, readout duration, and the supplied address disk.
//! It has no weights or access to target positions via the request.
use crate::{
    archive::{self, COUNT, HEIGHT, HZ, IMPACT, WIDTH},
    compact,
};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::Path,
    process::{Command, Stdio},
};

#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Candidates = Vec<Vec<Vec<f64>>>;
const MAX_RESPONSE: u64 = 32 * 1024 * 1024;

#[derive(Default, Serialize, Clone, Copy)]
struct Counts {
    clips: usize,
    proposals: usize,
    ball_targets: usize,
    club_targets: usize,
    ball_matches: usize,
    club_matches: usize,
}
impl Counts {
    fn add(&mut self, other: Counts) {
        self.clips += other.clips;
        self.proposals += other.proposals;
        self.ball_targets += other.ball_targets;
        self.club_targets += other.club_targets;
        self.ball_matches += other.ball_matches;
        self.club_matches += other.club_matches;
    }
}

struct Frame {
    ball: [f64; 3],
    club: [f64; 2],
    moving: bool,
    approach: bool,
}

fn coverage(proposals: &Candidates, targets: &[Frame]) -> Result<Counts> {
    if proposals.len() != COUNT || targets.len() != COUNT {
        return Err("missing Lead frames or Swift outputs".into());
    }
    let mut result = Counts {
        clips: 1,
        ..Counts::default()
    };
    for (i, (candidates, target)) in proposals.iter().zip(targets).enumerate() {
        result.ball_targets += usize::from(target.moving);
        result.club_targets += usize::from(target.approach);
        let mut ball = false;
        let mut club = false;
        for row in candidates {
            if row.len() != 107
                || row[0] != i as f64
                || !row.iter().all(|v| v.is_finite())
                || row[3] <= 0.
            {
                return Err("expected indexed 103-feature Lead proposal".into());
            }
            result.proposals += 1;
            let [tx, ty, d] = target.ball;
            let [cx, cy] = target.club;
            let (x, y, size) = (row[1], row[2], row[3]);
            let ratio = d / size;
            ball |= target.moving
                && (tx - x).hypot(ty - y) <= (0.34 * d).min(3.5)
                && ratio > 0.35
                && ratio < 3.2;
            club |= target.approach && (cx - x).hypot(cy - y) <= 1.18 * targets[0].ball[2];
        }
        result.ball_matches += usize::from(ball);
        result.club_matches += usize::from(club);
    }
    Ok(result)
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn manifest(dir: &Path) -> Result<Value> {
    if !dir.symlink_metadata()?.is_dir() {
        return Err("expected a regular Lead clip directory".into());
    }
    for entry in fs::read_dir(dir)? {
        if entry?.file_type()?.is_symlink() {
            return Err("unexpected link in Lead clip".into());
        }
    }
    let record: Value = serde_json::from_slice(&fs::read(dir.join("manifest.json"))?)?;
    let id = archive::identifier(&record["clip_id"])?;
    let motion = archive::identifier(&record["motion_id"])?;
    archive::check_split(motion, &record["split"])?;
    if dir.file_name().and_then(|s| s.to_str()) != Some(id)
        || record["schema"] != "dimple-lead-physics-review-v1"
        || record["review_only"] != true
        || record["clock_hz"].as_f64() != Some(HZ)
        || record["diagnostic"] != false
        || id.contains("-Home-")
    {
        return Err("expected non-diagnostic Lead review capture".into());
    }
    Ok(record)
}

fn targets(dir: &Path, record: &Value) -> Result<(Vec<Frame>, f64)> {
    if record["split"] == "test" {
        return Err("held-out labels excluded".into());
    }
    let data = fs::read(dir.join("targets.json"))?;
    if record["targets_sha256"] != digest(&data) {
        return Err("substituted Lead targets".into());
    }
    let scene: Value = serde_json::from_slice(&data)?;
    let (hit, tick) = archive::review_frames(&scene)?;
    if record.get("impact_s") != Some(&json!(hit.then_some(0.)))
        || record.get("impact_tick") != Some(&json!(hit.then_some(tick)))
    {
        return Err("inconsistent contact tick".into());
    }
    let mut frames = Vec::with_capacity(COUNT);
    for frame in scene["frames"].as_array().ok_or("missing frames")? {
        if !frame["club_visible"].is_boolean() || !frame["ball_visible"].is_boolean() {
            return Err("unverified landmark visibility".into());
        }
        frames.push(Frame {
            ball: serde_json::from_value(frame["ball_px"].clone())?,
            club: serde_json::from_value(frame["club_px"].clone())?,
            moving: frame["ball_target"] == true,
            approach: frame["club_target"] == true,
        });
    }
    if frames[0].ball[2] <= 0. {
        return Err("invalid supplied address disk".into());
    }
    Ok((
        frames,
        scene["frames"][0]["readout_s"]
            .as_f64()
            .ok_or("missing readout")?,
    ))
}

fn review(
    root: &Path,
    mut measure: impl FnMut(&[u8], [f64; 3], f64) -> Result<Candidates>,
) -> Result<Value> {
    let mut dirs = fs::read_dir(root)?
        .map(|e| e.map(|v| v.path()))
        .collect::<std::io::Result<Vec<_>>>()?;
    dirs.sort();
    let mut clips = BTreeMap::new();
    let mut motions = BTreeMap::new();
    let mut hashes = BTreeSet::new();
    let mut held = 0;
    let mut summary = BTreeMap::<String, Counts>::new();
    for dir in dirs {
        let record = manifest(&dir)?;
        let id = archive::identifier(&record["clip_id"])?;
        let motion = archive::identifier(&record["motion_id"])?;
        let split = record["split"].as_str().ok_or("missing split")?;
        if motions
            .insert(motion.to_owned(), split.to_owned())
            .is_some_and(|s| s != split)
        {
            return Err("the same source motion crossed splits".into());
        }
        if split == "test" {
            held += 1;
            continue;
        }
        let (frames, readout) = targets(&dir, &record)?;
        let hash = record["pixels_sha256"]
            .as_str()
            .ok_or("missing pixels digest")?;
        let pixels = compact::read(&dir, hash)?;
        if !hashes.insert(Sha256::digest(&pixels)) {
            return Err("repeated pixel sequence".into());
        }
        let candidates = measure(&pixels, frames[0].ball, readout)?;
        let stats = coverage(&candidates, &frames)?;
        summary.entry(split.into()).or_default().add(stats);
        clips.insert(id.to_owned(), stats);
    }
    if clips.is_empty() {
        return Err("no training or development clips".into());
    }
    let mut summary = json!(summary);
    for s in ["train", "dev"] {
        if summary[s].is_null() {
            summary[s] = json!({});
        }
    }
    Ok(json!({"summary":summary,"clips":clips,"test_excluded":held,
        "address":"supplied from the synthetic address","model_weights_loaded":false,"review_only":true}))
}

// Keep the serialized request independent of target sidecars. In particular,
// the trigger phase in the synthetic labels is withheld from the extractor.
fn send(out: &mut impl Write, pixels: &[u8], rest: [f64; 3], readout: f64) -> Result<()> {
    if pixels.len() != COUNT * WIDTH * HEIGHT {
        return Err("invalid Lead luma sequence".into());
    }
    let times: Vec<_> = (0..COUNT)
        .map(|i| (i as f64 - IMPACT as f64) / HZ)
        .collect();
    let header = serde_json::to_vec(
        &json!({"width":WIDTH,"height":HEIGHT,"times":times,"rest":rest,"readout":readout}),
    )?;
    out.write_all(&u32::try_from(header.len())?.to_le_bytes())?;
    out.write_all(&header)?;
    out.write_all(pixels)?;
    out.flush()?;
    Ok(())
}

fn extract(root: &Path, binary: &Path) -> Result<Value> {
    let path = binary.canonicalize()?;
    let fingerprint = digest(&fs::read(&path)?);
    let mut child = Command::new(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let result = (|| -> Result<Value> {
        let mut out = child.stdin.take().ok_or("missing Swift input")?;
        let mut input = BufReader::new(child.stdout.take().ok_or("missing Swift output")?);
        let stats = review(root, |pixels, rest, readout| {
            send(&mut out, pixels, rest, readout)?;
            let mut line = Vec::new();
            input
                .by_ref()
                .take(MAX_RESPONSE)
                .read_until(b'\n', &mut line)?;
            if line.last() != Some(&b'\n') {
                return Err("oversized or incomplete Swift response".into());
            }
            Ok(serde_json::from_slice(&line)?)
        })?;
        out.write_all(&0u32.to_le_bytes())?;
        drop(out);
        if input.fill_buf()?.is_empty() {
            Ok(stats)
        } else {
            Err("unexpected extra Swift output".into())
        }
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let mut report = result?;
    if !status.success() || fingerprint != digest(&fs::read(&path)?) {
        return Err("Swift extraction failed or changed".into());
    }
    report["bridge_sha256"] = json!(fingerprint);
    Ok(report)
}

pub fn run(args: &[String]) -> Result<()> {
    let [root, binary, dest] = args else {
        return Err("expected proposals CLIPS SWIFT_BRIDGE NEW_REPORT".into());
    };
    let output = Path::new(dest);
    if output.try_exists()? {
        return Err("expected a new proposal report".into());
    }
    let report = extract(root.as_ref(), binary.as_ref())?;
    let mut options = fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(output)?;
    file.write_all(&serde_json::to_vec_pretty(&report)?)?;
    file.sync_all()?;
    println!("{}", report["summary"]);
    Ok(())
}

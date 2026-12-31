//! BallNet shots v0.1.0 predates the 928 additional curriculum clips.
//! Keep the published panels explicit so an incomplete newer study cannot
//! silently become an apparently successful replay of the original release.
use super::*;
use sha2::{Digest, Sha256};

const FOAM_SHA: &str = "069f3d49a1f32acd25155d627e558c49141521eb13bfe29985ea454b29d2a812";
const CLIPS: usize = 4342;
const PATCHES: usize = 239909;
const POSITIVES: usize = 96032;
const BATCH: usize = 128;

fn ids() -> Result<Vec<u32>> {
    let rows = matrix::plan("train")?;
    if rows.len() != CLIPS {
        return Err("BallNet v0.1.0 training schedule changed".into());
    }
    Ok(rows.into_iter().map(|job| job.0).collect())
}

/// Validate one compressed shard at a time. A caller can opt to keep the
/// verified tensors for training without reading the directory a second time.
fn consume(crops: &Path, mut accept: impl FnMut(Examples)) -> Result<Value> {
    let ids = ids()?;
    let names = files(crops)?;
    if names.len() != CLIPS.div_ceil(BATCH) {
        return Err("expected exactly 34 BallNet v0.1.0 crop shards".into());
    }
    let mut total = 0;
    let mut foreground = 0;
    for (index, block) in ids.chunks(BATCH).enumerate() {
        let path = crops.join(format!("{:05}.npz", index * BATCH));
        if path != names[index] {
            return Err("unexpected crop shard name or index".into());
        }
        let b = Block::read(&path, block)?;
        total += b.input.labels.len();
        foreground += b.positives.iter().sum::<i64>() as usize;
        if total > PATCHES || foreground > POSITIVES {
            return Err("too many patches for BallNet v0.1.0".into());
        }
        accept(b.input);
    }
    if (total, foreground) != (PATCHES, POSITIVES) {
        return Err("wrong training patch totals for BallNet v0.1.0".into());
    }
    Ok(
        json!({"release":"ballnet-shots-v0.1.0","clips":CLIPS,"batches":names.len(),
        "patches":total,"positive":foreground,"negative":total-foreground}),
    )
}

pub fn check(crops: &Path) -> Result<Value> {
    consume(crops, drop)
}

/// Historical refit from the distributed input tensors. This is separate
/// from both active model staging and the current curriculum schedule.
pub fn reproduce_archived(crops: &Path, prior: &Path, out: &Path, device: Device) -> Result<()> {
    if out.try_exists()? {
        return Err("choose a new BallNet refit path".into());
    }
    if format!("{:x}", Sha256::digest(fs::read(prior)?)) != FOAM_SHA {
        return Err("expected the released BallNet v0.1.0 foam.pt prior".into());
    }
    let mut data = Examples::default();
    data.pairs.reserve_exact(PATCHES * 32 * 32 * 3);
    data.labels.reserve_exact(PATCHES);
    consume(crops, |batch| append(&mut data, batch))?;
    tch::manual_seed(191);
    let net = BallNet::load(prior, device)?;
    if !net.color {
        return Err("expected the color-adapted BallNet prior".into());
    }
    train(&net, data, 7, 0.00035, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_release_is_not_the_extended_schedule() -> Result<()> {
        let seeds = ids()?;
        let current = Schedule::Shots.seeds()?;
        assert_eq!(current.len(), seeds.len() + MIN_VIDEO);
        assert!(current.starts_with(&seeds));
        assert_eq!(matrix::plan("test")?.len(), 979);
        assert_eq!(matrix::training_plan("test")?.len(), 979 + MIN_VIDEO);
        let tmp = tempfile::tempdir()?;
        let out = tmp.path().join("refit.pt");
        assert!(check(tmp.path()).is_err());
        for i in 0..CLIPS.div_ceil(BATCH) {
            fs::write(tmp.path().join(format!("{:05}.npz", i * BATCH)), b"bad")?;
        }
        fs::write(tmp.path().join("04352.npz"), b"extra")?;
        let error = check(tmp.path()).unwrap_err();
        assert!(error.to_string().contains("exactly 34"));
        let prior = tmp.path().join("foam.pt");
        fs::write(&prior, b"wrong prior")?;
        assert!(reproduce_archived(tmp.path(), &prior, &out, Device::Cpu).is_err());
        assert!(!out.exists());
        Ok(())
    }

    #[test]
    #[ignore = "requires BallNet v0.1.0 crops and original detector weights"]
    fn published_crops_and_starting_weights() -> Result<()> {
        let rounds = PathBuf::from(std::env::var("LEAD_ROUNDS")?);
        let prior = rounds.join("colors/foam.pt");
        assert_eq!(format!("{:x}", Sha256::digest(fs::read(&prior)?)), FOAM_SHA);
        assert!(BallNet::load(&prior, Device::Cpu)?.color);
        let report = check(&rounds.join("matrix/data/crops"))?;
        assert_eq!(report["negative"], 143877);
        assert_eq!(report["batches"], 34);
        Ok(())
    }
}

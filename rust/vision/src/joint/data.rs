use super::*;

pub(super) fn read(file: &Path) -> Result<Value> {
    Ok(serde_json::from_slice(&fs::read(file)?)?)
}

pub fn audit(root: &Path) -> Result<String> {
    let frozen = read(&root.join("frozen.json"))?;
    for name in ["assets", "supplement", "verified-full", "targets"] {
        let key = format!("protocol/{name}.json");
        if frozen["assets"][&key] != digest(&root.join(&key))? {
            return Err("changed camera protocol".into());
        }
    }
    let mut rows: Vec<Value> =
        serde_json::from_slice(&fs::read(root.join("protocol/assets.json"))?)?;
    let report = read(&root.join("protocol/verified-full.json"))?;
    for key in ["main", "combined"] {
        let main = key == "main";
        if !main {
            rows.extend(serde_json::from_slice::<Vec<Value>>(&fs::read(
                root.join("protocol/supplement.json"),
            )?)?);
        }
        let opts = splits::Options {
            three_views: main,
            check_holdout: main,
            require_hashes: true,
            ..Default::default()
        };
        let computed = splits::check(&rows, &opts)?;
        if computed["manifest_sha256"] != report[key]["manifest_sha256"] {
            return Err("unexpected exposure history".into());
        }
    }
    for split in ["train", "dev"] {
        for i in 0..39 {
            let key = format!("{split}/club{i:02}");
            if digest(&root.join(format!("video/{key}.json")))? != report["files"][key]["receipt"] {
                return Err("unverified video bundle".into());
            }
        }
    }
    Ok(report["main"]["manifest_sha256"]
        .as_str()
        .ok_or("missing receipt")?
        .to_owned())
}
pub(super) struct Samples {
    pub images: Vec<u8>,
    pub labels: Vec<Targets>,
    pub views: Vec<usize>,
}
impl Samples {
    pub fn tensor(&self) -> Tensor {
        Tensor::from_slice(&self.images)
            .view([-1, 96, 96, 6])
            .permute([0, 3, 1, 2])
            .contiguous()
    }
}
fn select(labels: &[Targets; 27], rng: &mut Rng) -> [usize; 6] {
    let after: Vec<_> = (19..27).filter(|&i| labels[i][0][2] > 0.).collect();
    [
        0,
        [4, 11, 12, 25, 26][rng.index(5)],
        13 + rng.index(4),
        17 + rng.index(3),
        20 + rng.index(5),
        if after.is_empty() {
            18
        } else {
            after[rng.index(after.len())]
        },
    ]
}
pub(super) fn samples(root: &Path, split: &str) -> Result<Samples> {
    let k = match split {
        "train" => 6,
        "dev" => FRAMES.len(),
        _ => return Err("only train and dev camera inputs are permitted".into()),
    };
    let truth = rtx::labels(root, split)?;
    let n = rtx::count(split)? * VIEWS.len() * k;
    let mut rng = Rng::new(SEED);
    let mut out = Samples {
        images: Vec::with_capacity(n * 6 * 96 * 96),
        labels: Vec::with_capacity(n),
        views: Vec::with_capacity(n),
    };
    rtx::clips(root, split, |id, view, rgb| {
        let shot = &truth.get(id).ok_or("unexpected joint event")?["shot"];
        let labels = joint_points(shot, view)?;
        let which = VIEWS
            .iter()
            .position(|v| *v == view)
            .ok_or("unknown joint view")?;
        let idx: &[usize] = if split == "train" {
            &select(&labels, &mut rng)
        } else {
            &FRAMES
        };
        for &i in idx {
            half_pair(
                &rgb[i * SIZE..(i + 1) * SIZE],
                &rgb[..SIZE],
                0,
                0,
                SIDE,
                &mut out.images,
            );
            out.labels.push(labels[i]);
            out.views.push(which);
        }
        Ok(())
    })?;
    if out.labels.len() != n {
        return Err("unexpected joint sample count".into());
    }
    Ok(out)
}

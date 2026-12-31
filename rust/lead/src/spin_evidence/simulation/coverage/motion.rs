//! One sample per training swing, or a cross of sensor, marking and pose.
//! Club windows share a render across changes in the ball-only parameters.
use super::*;
use crate::impact::contact::random::Rng;
pub const RATES: [usize; 4] = [120, 240, 480, 960];
pub const MODES: [&str; 3] = ["standard", "stripe", "dots"];
pub const POSES: [[f64; 3]; 7] = [
    [0., 0.3, 2.5],
    [30., 0.3, 2.5],
    [45., 0.3, 2.5],
    [60., 0.3, 2.5],
    [45., 0.9, 2.5],
    [45., 0.3, 1.8],
    [45., 0.3, 3.2],
];
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Config {
    pub pose: [f64; 3],
    pub rate: usize,
    pub scale: usize,
    pub mode: usize,
    pub shutter: f64,
}
pub fn configurations(i: usize, split: &str, matched: bool) -> Result<Vec<(usize, Config)>> {
    if i >= 10000 {
        return Err("Invalid motion index".into());
    }
    if split == "train" {
        let mut rng = Rng::new(start("motion-train")? as u64 + i as u64 + 70000);
        return Ok(vec![(
            0,
            Config {
                pose: [
                    65. * rng.uniform(),
                    0.23 + 0.77 * rng.uniform(),
                    1.75 + 1.5 * rng.uniform(),
                ],
                rate: RATES[rng.index(4)],
                scale: [2, 4][rng.index(2)],
                mode: 1 + rng.index(3),
                shutter: [0.0002, 0.0008][rng.index(2)],
            },
        )]);
    }
    if !matches!(split, "dev" | "test") {
        return Err("Unknown motion split".into());
    }
    let mut configs = vec![];
    for rate in RATES {
        for scale in [2, 4] {
            for mode in 1..=3 {
                configs.push(Config {
                    pose: POSES[2],
                    rate,
                    scale,
                    mode,
                    shutter: 0.0002,
                });
            }
        }
    }
    for pose in POSES {
        for shutter in [0.0002, 0.0008] {
            if pose != POSES[2] || shutter != 0.0002 {
                configs.push(Config {
                    pose,
                    rate: 240,
                    scale: 2,
                    mode: 3,
                    shutter,
                });
            }
        }
    }
    let j = i % configs.len();
    if matched {
        Ok(configs.into_iter().enumerate().collect())
    } else {
        Ok(vec![(j, configs[j])])
    }
}
fn close(actual: &[f64], expected: &[f64]) -> bool {
    actual.len() == expected.len()
        && actual
            .iter()
            .zip(expected)
            .all(|(a, b)| (a - b).abs() <= 1e-8 + 1e-5 * b.abs())
}
pub fn checked_bursts(folder: &Path, prefix: &str, split: &str) -> Result<Vec<PathBuf>> {
    let info: Value = serde_json::from_slice(&fs::read(folder.join("coverage.json")).map_err(err)?)
        .map_err(err)?;
    let count = info["count"]
        .as_u64()
        .filter(|v| (MIN_MOTION as u64..=10000).contains(v))
        .ok_or("Invalid motion count")? as usize;
    let matched = info["matched"].as_bool().ok_or("Invalid matched control")?;
    if !matches!(prefix, "spin" | "club") || info["split"] != split {
        return Err("Motion split mismatch".into());
    }
    let name = format!("motion-{split}");
    let first = start(&name)?;
    let mut paths = vec![];
    let mut rows = vec![];
    for i in 0..count {
        if i % MIN_MOTION == 0 {
            rows = block(&name, i / MIN_MOTION)?;
        }
        let row = &rows[i % MIN_MOTION];
        let seed = first + i as u32;
        let scenario = row.scenario(&name, seed);
        let goal = if prefix == "club" {
            row.delivery().to_vec()
        } else {
            serde_json::from_value::<[f64; 5]>(scenario["shot"].clone()).map_err(err)?[3..].to_vec()
        };
        let mut seen = vec![];
        for (j, c) in configurations(i, split, matched)? {
            let key = (c.pose, c.rate, c.shutter);
            if prefix == "club" && seen.contains(&key) {
                continue;
            }
            seen.push(key);
            let path = folder.join(format!("{prefix}-{i:04}-{j:02}.npz"));
            let mut z = Reader::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            row.verify(
                &serde_json::from_str(&z.string("scenario")?).map_err(err)?,
                &name,
                seed,
            )?;
            let times = z.row_count("times")?;
            if z.integer("seed")? != seed as i64
                || !close(&z.vector("goal")?, &goal)
                || !close(&z.vector("pose")?, &c.pose)
                || z.integer("rate")? != c.rate as i64
                || z.scalar("shutter")? != c.shutter
                || z.bool_array("indoor")?.1 != [scenario["inside"] == true]
                || times == 0
                || z.row_count("images")? != times
                || prefix == "spin"
                    && (z.integer("scale")? != c.scale as i64
                        || z.integer("mode")? != c.mode as i64)
            {
                return Err(format!("Incorrect camera or target for {}", path.display()));
            }
            paths.push(path);
        }
    }
    if files(folder)?
        .iter()
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with(&format!("{prefix}-"))
        })
        .count()
        != paths.len()
    {
        return Err("Unexpected motion files".into());
    }
    Ok(paths)
}

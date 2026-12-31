//! Outcome-independent assignment and sanitized launch-v1 packaging.
use super::{
    digest, error, json,
    launch::{speed_bin, GROUPS},
    map, parse, Path, Reader, Result, Value,
};
use crate::{
    impact::contact::random::Rng,
    npz::Writer,
    portrait::{clubs, matrix::sample},
};
use sha2::{Digest, Sha256};
use std::{fs, io::Write};
use zip::{write::SimpleFileOptions, ZipWriter};

#[derive(Debug, PartialEq, Clone)]
pub struct Trial {
    pub seed: u64,
    pub group: &'static str,
    pub stratum: &'static str,
    pub club: String,
    pub kind: &'static str,
    pub inside: bool,
    pub cm: usize,
    pub angle: usize,
    pub color: &'static str,
    pub exposure: f64,
    pub lead: usize,
    pub foam_grams: Option<usize>,
}

const STANDARD: [&str; 20] = [
    "full",
    "full",
    "full",
    "full",
    "full",
    "full",
    "full",
    "75%",
    "50%",
    "choke-down",
    "draw",
    "fade",
    "pull",
    "push",
    "hook",
    "slice",
    "heel",
    "toe",
    "thin",
    "chunk",
];
const PARTIAL: [&str; 10] = [
    "25%",
    "35%",
    "50%",
    "60%",
    "75%",
    "pitch",
    "pitch",
    "chip",
    "bump-run",
    "choke-down",
];
const PRACTICE: [&str; 10] = [
    "full", "full", "full", "full", "25%", "50%", "75%", "draw", "fade", "thin",
];

type Slot = (&'static str, &'static [usize], &'static str);
fn design(group: &str) -> Vec<Slot> {
    const WOODS: &[usize] = &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12];
    const IRONS: &[usize] = &[13, 14, 15, 16, 17, 18, 19, 20];
    const WEDGES: &[usize] = &[21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31];
    const BAG: &[usize] = &[
        0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24,
        25, 26, 27, 28, 29, 30, 31,
    ];
    let mut slots = vec![];
    let mut add = |name: &'static str, clubs: &'static [usize], kinds: &[&'static str]| {
        slots.extend(kinds.iter().map(|&k| (name, clubs, k)));
    };
    match group {
        "core" => {
            add("driver", &[0], &STANDARD);
            add("wood-hybrid", WOODS, &STANDARD);
            add("long-iron", &IRONS[..4], &STANDARD);
            add("short-iron", &IRONS[4..], &STANDARD);
            add("wedge", WEDGES, &STANDARD);
            for _ in 0..2 {
                add("partial", WEDGES, &PARTIAL);
            }
        }
        "stress" => {
            add(
                "fast",
                &[0],
                &[
                    "long-drive",
                    "long-drive",
                    "long-drive",
                    "long-drive",
                    "400-yard",
                ],
            );
            add("slow", &[32], &["tap-in", "lag", "lag", "tap-in", "lag"]);
            add("wide", &BAG[13..], &["shank"; 5]);
            add(
                "high",
                WEDGES,
                &["flop", "flop", "bunker", "flop", "bunker"],
            );
            add(
                "low",
                IRONS,
                &["top", "punch", "top", "stinger", "bump-run"],
            );
            add(
                "contact",
                &[0],
                &["sky", "pop-up", "high-face", "low-face", "low-drive"],
            );
        }
        "foam" => {
            add("iron", &[18, 19, 20], &PRACTICE);
            add("wedge", &[22, 27, 24], &PRACTICE);
            add("bag", BAG, &PRACTICE);
        }
        _ => add("whiff", BAG, &["whiff"; 20]),
    }
    slots
}

pub fn plan(split: &str, key: &str) -> Result<Vec<Trial>> {
    let (start, n) = match split {
        "dev" => (8_000_000, 1),
        "test" => (10_000_000, 5),
        _ => return Err("expected dev or test split".into()),
    };
    let entropy = Sha256::digest(format!("launch-v1/{split}/{key}"));
    let words: Vec<_> = entropy
        .as_slice()
        .as_chunks::<4>()
        .0
        .iter()
        .rev()
        .map(|b| u32::from_be_bytes(*b))
        .collect();
    let mut rng =
        Rng::from_entropy(&words[..words.iter().rposition(|v| *v != 0).map_or(1, |i| i + 1)]);
    let seeds = rng.sample(1_000_000, n * 400)?;
    let mut out = Vec::with_capacity(seeds.len());
    let clubs = clubs();
    for group in GROUPS {
        for inside in [true, false] {
            let cell = design(group).repeat(n);
            let size = cell.len();
            let arrangement = rng.permutation(size);
            let palette = if group == "foam" {
                [
                    "orange", "orange", "orange", "orange", "orange", "yellow", "yellow", "white",
                    "pink", "lime",
                ]
            } else {
                [
                    "white", "white", "white", "white", "white", "yellow", "orange", "lime",
                    "pink", "red",
                ]
            };
            let colors = rng.permutation(size);
            let [height, yaw, stress] = std::array::from_fn(|_| rng.permutation(size));
            for (i, &j) in arrangement.iter().enumerate() {
                let (stratum, bag, kind) = cell[j];
                let exposure = if inside {
                    [
                        0.2 + (1.35 - 0.2) * rng.uniform(),
                        1.35 + (3.8 - 1.35) * rng.uniform(),
                        4.038,
                    ][i % 3]
                } else {
                    0.15 + (1.1 - 0.15) * rng.uniform()
                };
                let mut cm = if height[i].is_multiple_of(4) {
                    90
                } else {
                    50 + rng.index(56)
                };
                let mut angle = rng.index(16);
                if yaw[i] % 5 == 1 {
                    angle = 16 + rng.index(30);
                }
                if group == "stress" && stress[i] % 3 == 2 {
                    cm = 18 + rng.index(32);
                    angle = 46 + rng.index(19);
                }
                out.push(Trial {
                    seed: (start + seeds[out.len()]) as u64,
                    group,
                    stratum,
                    club: clubs[bag[rng.index(bag.len())]].0.clone(),
                    kind,
                    inside,
                    cm,
                    angle,
                    color: palette[colors[i] % 10],
                    exposure: exposure / 1000.,
                    lead: 7 + rng.index(5),
                    foam_grams: None,
                });
            }
        }
    }
    let foam: Vec<_> = out
        .iter()
        .enumerate()
        .filter_map(|(i, t)| (t.group == "foam").then_some(i))
        .collect();
    let half = foam.len() / 2;
    for offset in [0, half] {
        for (j, i) in rng.permutation(half).into_iter().enumerate() {
            out[foam[offset + i]].foam_grams = Some([4, 7, 9, 13][(j + offset) % 4]);
        }
    }
    Ok(rng
        .permutation(out.len())
        .into_iter()
        .map(|i| out[i].clone())
        .collect())
}

fn same_number(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// Only the frames and boundaries are re-encoded into the inference NPZ.
/// The separate answer object is never copied into a detector-facing archive.
pub fn unpack(path: &Path, t: &Trial) -> Result<(Vec<u8>, Value, Value)> {
    let mut raw = Reader::open(path)?;
    let info: Value = serde_json::from_str(&raw.string("info")?).map_err(error)?;
    let (shape, images) = raw.bytes("images")?;
    let sizes = raw.integers("sizes")?;
    let truth = raw.rows::<5>("truth")?;
    let foam = t.group == "foam";
    let control = t.group == "control";
    let expected = sample(
        &t.club,
        t.kind,
        t.seed,
        foam,
        t.foam_grams.map(|g| g as f64),
        None,
    )?;
    let fields = json!({"seed":t.seed,"club":t.club,"kind":t.kind,"inside":t.inside,"cm":t.cm,"angle":t.angle,"color":t.color,
         "exposure":t.exposure,"start":-(t.lead as i64),"foam":foam,"miss":control,"grams":expected["grams"],"empirical":false,"crop":[0,0,960,540]});
    let valid_shot = if control {
        info["shot"].is_null()
    } else {
        let a: [f64; 5] = parse(&info["shot"])?;
        let b: [f64; 5] = parse(&expected["shot"])?;
        a.iter().zip(b).all(|(p, q)| (p - q).abs() <= 1e-9)
    };
    let count = sizes.len();
    if info
        .get("private_plate")
        .is_some_and(|p| p != false && !p.is_null())
        || map(&fields)?.iter().any(|(k, v)| !same_number(v, &info[k]))
        || !valid_shot
        || count <= t.lead
        || count > 33
        || shape != [images.len()]
        || truth.len() != count
        || sizes.iter().any(|&n| n <= 0)
        || sizes.iter().try_fold(0_i64, |s, &n| s.checked_add(n)) != Some(images.len() as i64)
        || truth.iter().flatten().any(|v| !v.is_finite())
        || truth.windows(2).any(|v| v[1][4] <= v[0][4])
    {
        return Err(format!("invalid trial {}", path.display()));
    }
    let tmp = tempfile::tempdir().map_err(error)?;
    let file = tmp.path().join("public.npz");
    let mut output = Writer::create(&file)?;
    output.bytes("images", &shape, &images)?;
    output.integers("sizes", &sizes)?;
    output.finish()?;
    let bytes = fs::read(&file).map_err(error)?;
    let mut camera = json!({});
    for key in ["eye", "aim", "width", "height", "focal", "k1", "readout"] {
        camera[key] = info["camera"]
            .get(key)
            .ok_or("missing camera property")?
            .clone();
    }
    let setup = json!({"camera":camera,"tee_m":info.get("tee").ok_or("missing tee")?,"grams":info["grams"],"diameter_mm":if foam{42.6}else{42.67},
        "exposure_s":info["exposure"],"fps":240,"frames":count,"sha256":format!("{:x}",Sha256::digest(&bytes))});
    let reference = if control {
        Value::Null
    } else {
        json!(&expected["shot"].as_array().ok_or("missing shot")?[..3])
    };
    let answer = json!({"group":t.group,"stratum":t.stratum,"reference":reference,"environment":if t.inside{"indoor"}else{"outdoor"},
        "club":t.club,"kind":t.kind,"light":info.get("light").ok_or("missing lighting")?,"color":t.color,"grams":info["grams"],
        "angle":t.angle,"cm":t.cm,"exposure_ms":t.exposure*1000.,"frames":count});
    Ok((bytes, setup, answer))
}

fn save(path: &Path, data: &Value) -> Result<String> {
    let mut file = fs::File::create_new(path).map_err(error)?;
    writeln!(
        file,
        "{}",
        serde_json::to_string_pretty(data).map_err(error)?
    )
    .map_err(error)?;
    digest(path)
}
pub fn pack(root: &Path, split: &str) -> Result<()> {
    let key = if split == "test" {
        fs::read_to_string(root.join("key")).map_err(error)?
    } else {
        "example".to_owned()
    };
    let trials = plan(split, key.trim())?;
    let parent = root.join("packed");
    fs::create_dir_all(&parent).map_err(error)?;
    let out = parent.join(split);
    fs::create_dir(&out).map_err(error)?;
    let mut inputs = json!({});
    let mut answers = json!({});
    for (i, batch) in trials.chunks(400).enumerate() {
        let file =
            fs::File::create_new(out.join(format!("{split}-{}.zip", i + 1))).map_err(error)?;
        let mut archive = ZipWriter::new(file);
        for trial in batch {
            let raw = root
                .join("raw")
                .join(split)
                .join(format!("{}.npz", trial.seed));
            let (bytes, setup, answer) = unpack(&raw, trial)?;
            let uid = &setup["sha256"].as_str().ok_or("missing clip hash")?[..24];
            if inputs.get(uid).is_some() {
                return Err("duplicate clip".into());
            }
            archive
                .start_file(
                    format!("{uid}.npz"),
                    SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored),
                )
                .map_err(error)?;
            archive.write_all(&bytes).map_err(error)?;
            inputs[uid] = setup.clone();
            answers[uid] = answer;
        }
        archive.finish().map_err(error)?;
    }
    let inputs_hash = save(&out.join(format!("{split}-inputs.json")), &inputs)?;
    let answer_hash = save(&root.join(format!("{split}-answers.json")), &answers)?;
    let mut coverage = json!({});
    for group in GROUPS {
        let mut hist = [0usize; 8];
        for row in map(&answers)?.values().filter(|r| r["group"] == group) {
            for name in [
                "environment",
                "stratum",
                "kind",
                "club",
                "light",
                "color",
                "grams",
                "frames",
            ] {
                let value = &row[name];
                let key = value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| value.to_string());
                let count = &mut coverage[group][name][key];
                *count = json!(count.as_u64().unwrap_or(0) + 1);
            }
            if group != "control" {
                hist[speed_bin(parse(&row["reference"][0])?)] += 1;
            }
        }
        if group != "control" {
            coverage[group]["speed_histogram"] = json!(hist);
        }
    }
    let lock = json!({"version":"launch-v1","split":split,"count":trials.len(),"inputs_sha256":inputs_hash,"answers_sha256":answer_hash,"coverage":coverage});
    save(&out.join(format!("{split}-lock.json")), &lock)?;
    Ok(())
}

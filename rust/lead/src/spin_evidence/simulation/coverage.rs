//! Archive inspection remains available. Regenerating retired training
//! panels and fitting the foam transfer are separate library-only studies.
use super::{bag, curriculum::*, Result, KINDS};
use crate::{
    launch::{self, Air, FoamAir},
    npz::Reader,
};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
};
pub mod motion;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn start(split: &str) -> Result<u32> {
    VIDEO
        .iter()
        .find_map(|(name, seed)| (*name == split).then_some(*seed))
        .ok_or_else(|| "Unknown split".into())
}
fn files(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = vec![];
    for e in fs::read_dir(folder).map_err(err)? {
        let p = e.map_err(err)?.path();
        if p.extension().is_some_and(|s| s == "npz") {
            paths.push(p)
        }
    }
    Ok(paths)
}
fn clips(folder: &Path, split: &str, full: bool) -> Result<usize> {
    let mut paths = files(folder)?;
    paths.sort();
    let first = start(split)?;
    if paths.len() < MIN_VIDEO || paths.len() > capacity(split) as usize {
        return Err(format!("Incomplete {split} clips"));
    }
    let mut rows = vec![];
    for (i, p) in paths.iter().enumerate() {
        let seed = first + i as u32;
        if p.file_stem().and_then(|s| s.to_str()) != Some(&seed.to_string()) {
            return Err(format!("Missing or mixed {split} clip {seed}"));
        }
        if i % MIN_VIDEO == 0 {
            rows = block(split, i / MIN_VIDEO)?
        }
        super::curriculum::verify_expected_clip(p, split, seed, full, Some(&rows[i % MIN_VIDEO]))?;
    }
    Ok(paths.len())
}
fn shards(folder: &Path, expected: &[u32]) -> Result<usize> {
    let mut files = files(folder)?
        .into_iter()
        .map(|p| {
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .and_then(|s| s.parse::<u32>().ok())
                .ok_or("Invalid training shard")?;
            Ok((stem, p))
        })
        .collect::<Result<Vec<_>>>()?;
    files.sort();
    let mut seeds = vec![];
    let mut count = 0;
    for (_, p) in files {
        let mut z = Reader::open(&p)?;
        let counts = z
            .integers("counts")?
            .into_iter()
            .map(|n| usize::try_from(n).map_err(err))
            .collect::<Result<Vec<_>>>()?;
        let batch = z
            .integers("seeds")?
            .into_iter()
            .map(|n| u32::try_from(n).map_err(err))
            .collect::<Result<Vec<_>>>()?;
        let n = z.row_count("x")?;
        check_cache(
            &z.string("curriculum")?,
            &counts,
            &batch,
            n,
            z.row_count("y")?,
        )?;
        seeds.extend(batch);
        count += n;
    }
    if seeds != expected {
        return Err(format!(
            "Missing or mixed training clips in {}",
            folder.display()
        ));
    }
    Ok(count)
}
pub const RANGES: [(&str, usize); 4] = [
    ("crop", 6240),
    ("training", 2400),
    ("development", 960),
    ("holdout", 1000),
];
pub fn rendered(
    field: Option<&Path>,
    trajectory: Option<&Path>,
    motion: Option<&Path>,
) -> Result<Value> {
    let mut result = json!({});
    if let Some(root) = field {
        for split in ["train", "test"] {
            let name = format!("field-{split}");
            let n = clips(&root.join(split), &name, split == "test")?;
            result[&name] = json!(n);
            if split == "train" {
                let first = start(&name)?;
                result["field_samples"] = json!(shards(
                    &root.join("crops"),
                    &(first..first + n as u32).collect::<Vec<_>>()
                )?);
            }
        }
    }
    if let Some(root) = trajectory {
        let mut seeds = vec![];
        for (split, n) in RANGES {
            if clips(&root.join(split), split, split != "crop")? != n {
                return Err(format!("Incorrect size for {split}"));
            }
            result[split] = json!(n);
            if matches!(split, "crop" | "training") {
                let first = start(split)?;
                seeds.extend(first..first + n as u32)
            }
        }
        for name in ["patches", "detail"] {
            result[name] = json!(shards(&root.join(name), &seeds)?);
        }
    }
    if let Some(root) = motion {
        for split in ["train", "dev", "test"] {
            for name in ["club", "spin"] {
                result[format!("{name}-{split}")] =
                    json!(motion::checked_bursts(&root.join(split), name, split)?.len());
            }
        }
    }
    Ok(result)
}
pub fn run(args: &[String]) -> Result<()> {
    let Some((out, flags)) = args.split_first() else {
        return Err(
            "coverage-report OUTPUT [--field DIR] [--trajectory DIR] [--motion DIR]".into(),
        );
    };
    if out.starts_with('-') || flags.is_empty() || flags.len() % 2 != 0 {
        return Err("Expected rendered archives only".into());
    }
    let mut dirs = [None; 3];
    for pair in flags.as_chunks::<2>().0 {
        let i = ["--field", "--trajectory", "--motion"]
            .iter()
            .position(|name| *name == pair[0])
            .ok_or("Unknown coverage flag")?;
        if dirs[i].replace(Path::new(&pair[1])).is_some() {
            return Err("Repeated archive".into());
        }
    }
    let files = rendered(dirs[0], dirs[1], dirs[2])?;
    let data = json!({"status":"deprecated archive","verified_files":files});
    fs::create_dir_all(out).map_err(err)?;
    fs::write(Path::new(out).join("coverage.json"), format!("{data:#}\n")).map_err(err)?;
    println!(
        "{VERSION} {} clubs {} shots {files}",
        NAMES.len(),
        KINDS.len()
    );
    Ok(())
}

const PAIRED_FIELDS:&str="club,kind,nominal,backswing,downswing,speed,loss,attack,path,face,loft,contact,material,grams,diameter,tee,rebound,stiffness,recovery,damping,strain,absorbed_j,texture,decay,air_forward,air_right,observation_mph,observation_launch,observation_azimuth,observation_rpm,observation_tilt,practice_mph,practice_launch,practice_azimuth,practice_rpm,practice_tilt,regulation_mph,regulation_launch,regulation_azimuth,regulation_rpm,regulation_tilt,practice_still_yd,regulation_still_yd";
const SCENE_FIELDS: &str =
    "seed,club,kind,foam,backswing,tempo,venue,net,ground,light,clutter,color";
fn sample(row: &Trial) -> Result<Value> {
    let mut record = row.scenario("numeric", 0);
    record["grams"] = json!(row.grams);
    record["diameter"] = json!(row.diameter);
    let foam = Air::Foam(FoamAir {
        grams: row.grams,
        diameter_mm: row.diameter,
        surface: row.texture,
        decay: row.decay,
        wind_forward: 0.,
        wind_right: 0.,
    });
    for (key, shot) in [
        ("observation", row.observation),
        ("practice", row.practice),
        ("regulation", row.regulation),
    ] {
        for (metric, v) in ["mph", "launch", "azimuth", "rpm", "tilt"]
            .into_iter()
            .zip(shot)
        {
            record[format!("{key}_{metric}")] = json!(v);
        }
        if key != "observation" {
            let air = if key == "practice" {
                foam
            } else {
                Air::default()
            };
            record[format!("{key}_still_yd")] =
                json!(launch::simulate(shot, air, 1. / 240., row.tee, None)?.landing[0]);
        }
    }
    Ok(record)
}
fn csv(path: &Path, columns: &str, rows: impl Iterator<Item = Result<Value>>) -> Result<()> {
    let mut writer = csv::Writer::from_writer(fs::File::create_new(path).map_err(err)?);
    writer.write_record(columns.split(',')).map_err(err)?;
    for row in rows {
        let row = row?;
        let mut record = Vec::new();
        for col in columns.split(',') {
            let cell = match &row[col] {
                Value::String(v) => v.clone(),
                Value::Bool(flag) => {
                    if *flag {
                        "True".to_owned()
                    } else {
                        "False".to_owned()
                    }
                }
                Value::Number(x) if x.is_f64() => {
                    let precision = if col.ends_with("_yd") { 4 } else { 6 };
                    let rounded = format!("{:.*}", precision, x.as_f64().unwrap())
                        .parse::<f64>()
                        .map_err(err)?;
                    format!("{rounded:?}")
                }
                Value::Number(x) => x.to_string(),
                _ => return Err(format!("Missing coverage field {col}")),
            };
            record.push(cell)
        }
        writer.write_record(record).map_err(err)?;
    }
    writer.flush().map_err(err)
}

pub fn report_archived(out: &Path) -> Result<Value> {
    paired_report(out, true)
}

// The published bag-v3 tables (7b50e87) predate the larger delivery
// partition and the short-game tee and chip distributions.
pub fn report_original_bag(out: &Path) -> Result<Value> {
    paired_report(out, false)
}
fn paired_report(out: &Path, short_game: bool) -> Result<Value> {
    fs::create_dir_all(out).map_err(err)?;
    let mut report = json!({"curriculum":VERSION,"lofts":{},"shots":KINDS,"paired_sets":{},"first_camera_blocks":{}});
    for (name, club) in NAMES.into_iter().zip(bag()) {
        report["lofts"][name] = if club.loft.fract() == 0. {
            json!(club.loft as i32)
        } else {
            json!(club.loft)
        };
    }
    for (split, n, seed, extended) in PAIRS {
        let n = if split == "delivery-train" && !short_game {
            32768
        } else {
            n
        };
        let rows = generate(
            n,
            seed,
            Options {
                extended,
                short_game: short_game && split.starts_with("delivery-"),
                ..Options::default()
            },
        )?;
        let mut info = counts(&rows, false)?;
        info["seed"] = json!(seed);
        info["extended"] = json!(extended);
        report["paired_sets"][split] = info;
        if matches!(split, "foam-train" | "foam-eval") {
            csv(
                &out.join(format!("{split}.csv")),
                PAIRED_FIELDS,
                rows.iter().take(MIN_PAIRS).map(sample),
            )?;
        }
    }
    for (split, start) in VIDEO {
        let rows = block(split, 0)?;
        let mut info = counts(&rows, true)?;
        info["start"] = json!(start);
        report["first_camera_blocks"][split] = info;
        if matches!(split, "field-train" | "field-test") {
            csv(
                &out.join(format!("{split}.csv")),
                SCENE_FIELDS,
                rows.iter()
                    .take(MIN_VIDEO)
                    .enumerate()
                    .map(|(i, r)| Ok(r.scenario(split, start + i as u32))),
            )?;
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests;

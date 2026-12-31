//! Read-only reporting over completed archived evaluations.
use dimple_vision::{
    ball::{sheet, training::archive},
    scaling,
    trajectory::{replay, temporal},
    Result,
};
use std::{env, fs, path::Path};

const USAGE: &str = "expected camera-report strike-comparison PRIOR.jsonl CANDIDATE.jsonl | \
    ballnet-check CROPS | ballnet-score TEST WEIGHTS NEW_REPORT | color DATA SCORE.json OUT.png | \
    shots STUDY OUT.json | scaling STUDY | scaling-replay WEIGHTS NEW_DIR | \
    temporal-dev ARCHIVE NEW_DIR | burst WEIGHTS FRAMES";

fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    tch::set_num_threads(2);
    match args.as_slice() {
        [mode, prior, candidate] if mode == "strike-comparison" => {
            use dimple_vision::strike::comparison::{compare, load};
            let paired = compare(load(Path::new(prior))?, load(Path::new(candidate))?)?;
            println!("{}", serde_json::to_string_pretty(&paired)?);
        }
        [mode, crops] if mode == "ballnet-check" => {
            let report = archive::release::check(Path::new(crops))?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        [mode, folder, weights, out] if mode == "ballnet-score" => {
            if Path::new(out).try_exists()? {
                return Err("choose a fresh BallNet report path".into());
            }
            let study = dimple_vision::ball::score::Study {
                weights: Path::new(weights),
                workers: 2,
            };
            let report = study.ballnet_v010(Path::new(folder))?;
            serde_json::to_writer_pretty(fs::File::create_new(out)?, &report)?;
            println!("{}", serde_json::to_string_pretty(&report["total"])?);
        }
        [mode, root, out] if mode == "scaling-replay" => {
            let published =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/scaling/training.json");
            scaling::study_archived(
                Path::new(root),
                Path::new(out),
                tch::Device::Cpu,
                Some(&published),
            )?;
        }
        [mode, root, out] if mode == "temporal-dev" => {
            let published =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/temporal/frozen.json");
            temporal::predict::predict(
                Path::new(root),
                "dev",
                &published,
                Path::new(out),
                2,
                None,
            )?;
        }
        [mode, root, folder] if mode == "burst" => {
            let net = temporal::frontend::released(Path::new(root), tch::Device::Cpu)?;
            let report = replay::infer(&net, Path::new(folder))?;
            println!("{}", serde_json::to_string_pretty(&report)?);
        }
        [mode, root] if mode == "scaling" => {
            let dir = Path::new(root);
            let load = |id: &str| -> Result<serde_json::Value> {
                Ok(serde_json::from_slice(&fs::read(
                    dir.join(format!("{id}.json")),
                )?)?)
            };
            let chart = scaling::chart::render(
                &load("fresh")?["results"],
                &load("training")?,
                &load("benchmark")?,
            )?;
            fs::write(dir.join("comparison.svg"), chart)?;
        }
        [mode, root, report, out] if mode == "color" => {
            let scores: serde_json::Value = serde_json::from_slice(&fs::read(report)?)?;
            sheet::color(Path::new(root), &scores["summary"])?.save_png(Path::new(out))?;
        }
        [mode, root, out] if mode == "shots" => archive::viewer(Path::new(root), Path::new(out))?,
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

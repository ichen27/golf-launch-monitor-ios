//! Read-only reporting over completed archived evaluations.
use dimple_vision::{
    ball::{sheet, training::archive},
    Result,
};
use std::{env, fs, path::Path};
fn main() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    tch::set_num_threads(2);
    match args.as_slice() {
        [mode,root,out] if mode=="scaling-replay"=>{
            let published=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/scaling/training.json");
            dimple_vision::scaling::study_archived(Path::new(root),Path::new(out),tch::Device::Cpu,Some(&published))?;
        }
        [mode,root,out] if mode=="temporal-dev"=>{
            let published=Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/temporal/frozen.json");
            dimple_vision::trajectory::temporal::predict::predict(Path::new(root),"dev",&published,Path::new(out),2,None)?;
        }
        [mode,root,folder] if mode=="burst"=>{
            let net=dimple_vision::trajectory::temporal::frontend::released(Path::new(root),tch::Device::Cpu)?;
            let report=dimple_vision::trajectory::replay::infer(&net,Path::new(folder))?;
            println!("{}",serde_json::to_string_pretty(&report)?);
        }
        [mode, root] if mode == "scaling" => {
            let dir = Path::new(root);
            let load = |id:&str| -> Result<serde_json::Value> {
                Ok(serde_json::from_slice(&fs::read(dir.join(format!("{id}.json")))?)?)
            };
            let chart = dimple_vision::scaling::chart::render(&load("fresh")?["results"], &load("training")?, &load("benchmark")?)?;
            fs::write(dir.join("comparison.svg"), chart)?;
        }
        [mode, root, report, out] if mode == "color" => {
            let scores: serde_json::Value = serde_json::from_slice(&fs::read(report)?)?;
            sheet::color(Path::new(root), &scores["summary"])?.save_png(Path::new(out))?;
        }
        [mode, root, out] if mode == "shots" => archive::viewer(Path::new(root), Path::new(out))?,
        _ => {
            return Err(
                "expected camera-report color DATA SCORE.json OUT.png | shots STUDY OUT.json | scaling STUDY | scaling-replay WEIGHTS NEW_DIR | temporal-dev ARCHIVE NEW_DIR | burst WEIGHTS FRAMES"
                    .into(),
            )
        }
    }
    Ok(())
}

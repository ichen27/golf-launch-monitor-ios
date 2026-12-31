//! File and scoring contracts shared by offline iOS replay and evaluation.
use serde_json::{json, Value};
use std::{fs, path::Path};
pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
#[cfg(any(test, feature = "archived-fixtures"))]
mod archive;
#[cfg(feature = "brand")]
mod brand;
pub mod data;
mod iron;
pub mod measurement;
pub mod paired;
mod saved;
pub mod schema;
pub mod shared;
// Keep the dated NumPy-compatible study streams identical in both tools.
// This command uses normal draws and paired-bootstrap indices.
#[rustfmt::skip]
#[allow(dead_code,reason="Shared sampler also supports unrelated training and image sensor draws")]
#[path = "../../lead/src/impact/contact/random.rs"]
mod random;
mod replay;
mod smoke;
#[cfg(test)]
mod tests;
mod validation;
mod voice;
pub fn run(args: &[String]) -> Result<()> {
    let usage="expected check-shared, export-study-flight, validate-model, validate-iron, validate-shared, measurement-saved, measurement-score, iron-replay-score, horizontal-replay, check-horizontal or voice-pack";
    match args {
        #[cfg(feature = "archived-fixtures")]
        [cmd, render, results, out] if cmd == "paired-score" => {
            shared::paired::report(Path::new(render), Path::new(results), Path::new(out), &[])
        }
        #[cfg(feature = "archived-fixtures")]
        [cmd, render, results, v1, v2, out] if cmd == "paired-spin-review" => {
            shared::paired::report(
                Path::new(render),
                Path::new(results),
                Path::new(out),
                &[Path::new(v1), Path::new(v2)],
            )
        }
        #[cfg(feature = "archived-fixtures")]
        [cmd, render, results, out, flag, run]
            if cmd == "measurement-replay" && flag == "--run" =>
        {
            paired::command(Path::new(render), Path::new(results), Path::new(out), run)
        }
        [cmd, labels, results, out] if cmd == "iron-replay-score" => {
            iron::command(Path::new(labels), Path::new(results), Path::new(out))
        }
        [cmd, opts @ ..] if cmd == "measurement-score" => measurement::command(opts),
        #[cfg(feature = "archived-fixtures")]
        [cmd, model] if cmd == "archived-shared-replay" => {
            println!(
                "{}",
                serde_json::to_string_pretty(&shared::archived::report(Path::new(model))?)?
            );
            Ok(())
        }
        #[cfg(feature = "brand")]
        [cmd, upright, italic, grotesque, out] if cmd == "brand" => brand::generate(
            Path::new(upright),
            Path::new(italic),
            Path::new(grotesque),
            Path::new(out),
        ),
        #[cfg(feature = "archived-fixtures")]
        [cmd, args @ ..] if cmd == "archived-fixtures" => archive::command(args),
        [cmd, binary] if cmd == "check-horizontal" => smoke::check(Path::new(binary)),
        [cmd, args @ ..] if cmd == "horizontal-replay" => match args {
            [] => replay::replay(false),
            [flag] if flag == "--paired" => replay::replay(true),
            _ => Err("expected horizontal-replay [--paired]".into()),
        },
        [cmd, args @ ..] if cmd == "voice-pack" && args.len() <= 1 => {
            let report = voice::inventory(args.first().map(Path::new))?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        [cmd, model, opts @ ..] if cmd == "check-shared" => {
            let n = match opts {
                [] => 1000,
                [key, x] if key == "--events" => x.parse()?,
                _ => return Err("expected check-shared MODEL [--events N]".into()),
            };
            println!("{}", shared::check(Path::new(model), n)?);
            Ok(())
        }
        [cmd, summary, out] if cmd == "export-study-flight" => {
            schema::export(Path::new(summary), Path::new(out))
        }
        [cmd, model] if cmd == "validate-model" || cmd == "validate-iron" => {
            let value = data::load(Path::new(model))?;
            if cmd == "validate-iron" {
                schema::iron(&value)?;
            } else {
                schema::shared(&value)?;
            }
            println!("{}", value["modelID"].as_str().ok_or("missing model ID")?);
            Ok(())
        }
        [cmd, folder, csv, flags @ ..] if cmd == "validate-shared" => {
            if flags
                .iter()
                .any(|f| !matches!(f.as_str(), "--details" | "--flight"))
            {
                return Err("expected --details and/or --flight".into());
            }
            let flag = |s: &str| flags.iter().any(|x| x == s);
            let report = validation::evaluate(
                Path::new(folder),
                Path::new(csv),
                flag("--details"),
                flag("--flight"),
            )?;
            println!("{}", serde_json::to_string_pretty(&report)?);
            Ok(())
        }
        [cmd, root, input, out, flag, run] if cmd == "measurement-saved" && flag == "--run" => {
            let report = saved::export(Path::new(root), data::load(Path::new(input))?, run)?;
            data::write_new(Path::new(out), &report)
        }
        _ => Err(usage.into()),
    }
}

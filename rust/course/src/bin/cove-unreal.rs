//! Prepare an existing portable project for the editor or rebuild from USD.
use dimple_course::{unreal, Result};
use std::path::Path;
fn main() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.as_slice() {
        [op, project] if op == "prepare" => {
            println!("{}", unreal::prepare(Path::new(project))?.display())
        }
        [op, project, options @ ..] if op == "import" => {
            let mut root = None;
            let mut only = Vec::new();
            let mut options = options.iter();
            while let Some(key) = options.next() {
                let value=options.next().ok_or("missing import option value")?;
                match key.as_str() {
                    "--only"=>only.push(value.clone()),
                    "--mesh-root" if root.is_none()=>root=Some(value.as_str()),
                    _=>return Err(format!("unknown or duplicate option {key}").into())
                }
            }
            println!("{}",unreal::prepare_import(Path::new(project),&only,root)?.display());
        }
        [op, stage, out] if op == "pack" => println!(
            "{}",
            unreal::pack(Path::new(stage), Path::new(out))?.display()
        ),
        [op, source, target] if op == "package" => {
            unreal::package(Path::new(source), Path::new(target))?
        }
        _ => return Err(
            "cove-unreal prepare PROJECT | import PROJECT [--only NAME]... [--mesh-root /Game/FOLDER] | pack STAGE OUTPUT_DIR | package PROJECT_OR_ZIP NEW_ZIP"
                .into(),
        ),
    }
    Ok(())
}

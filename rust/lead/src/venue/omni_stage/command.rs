//! Historical study commands, isolated from the current phone profile.
use super::{lens, library, phone, reference};
use dimple_ios_tools::{data::write_new, Result};
use std::{fs, path::Path};
fn options<'a>(
    args: &'a [String],
    allowed: &[&str],
) -> Result<std::collections::BTreeMap<String, &'a str>> {
    let mut out = std::collections::BTreeMap::new();
    let (pairs, tail) = args.as_chunks::<2>();
    if !tail.is_empty() {
        return Err("expected an option value".into());
    }
    for [k, v] in pairs {
        if !allowed.contains(&k.as_str()) || out.insert(k.to_owned(), v.as_str()).is_some() {
            return Err(format!("unknown or repeated option {k}").into());
        }
    }
    Ok(out)
}
pub fn run(op: &str, args: &[String]) -> Result<()> {
    let report=match (op,args){
        ("omni-lens",[flag,path])if flag=="--native"=>lens::native_capture(&serde_json::from_slice(&fs::read(path)?)?)?,
        ("omni-lens",[flag,path])if flag=="--decoded"=>lens::decoded(Path::new(path))?,
        ("omni-lens",[flag,path])if flag=="--development"=>lens::development_summary(Path::new(path))?,
        ("omni-phone",[src,dst,rest @ ..])=>{
            let opts=options(rest,&["--frames","--crf","--answers"])?;
            let frames=opts.get("--frames").copied().unwrap_or("16").parse()?;
            let crf=opts.get("--crf").copied().unwrap_or("18").parse()?;
            phone::process_folder(Path::new(src),Path::new(dst),frames,crf,opts.get("--answers").map(Path::new))?
        }
        ("omni-library",[manifest,dst])=>library::build(Path::new(manifest),Path::new(dst))?,
        ("omni-reference",[manifest,dst,rest @ ..])=>{
            let opts=options(rest,&["--events","--arc"])?;
            if opts.len()==1{return Err("pass both --events and --arc for synthetic comparison".into())}
            let (mut summary,details)=reference::audit(Path::new(manifest))?;
            if let Some(events)=opts.get("--events"){
                let events=crate::spin_evidence::dual::data::read_events(Path::new(events))?;
                let arc=Path::new(opts["--arc"]);
                summary["original_training_iron"]=reference::training_iron(&events,arc,true)?;
                summary["training_iron"]=reference::training_iron(&events,arc,false)?;
            }
            let output=Path::new(dst);
            if let Some(parent)=output.parent(){fs::create_dir_all(parent)?}
            let mut dir=fs::DirBuilder::new();
            #[cfg(unix)]{use std::os::unix::fs::DirBuilderExt;dir.mode(0o700);}
            dir.create(output)?;
            write_new(&output.join("summary.json"),&summary)?;
            write_new(&output.join("by-shot.json"),&serde_json::to_value(details)?)?;
            summary
        }
        _=>return Err(match op{
            "omni-lens"=>"lead omni-lens (--decoded RGB.npy | --development ROOT | --native PLAN.json)",
            "omni-library"=>"lead omni-library PRIVATE_MANIFEST NEW_DIRECTORY",
            "omni-reference"=>"lead omni-reference PRIVATE_MANIFEST NEW_DIRECTORY [--events EVENTS --arc ARC_ROOT]",
            _=>"lead omni-phone SHARP_DIRECTORY OUTPUT [--frames N] [--crf N] [--answers LOCAL_JSON]"
        }.into())
    };
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn historical_commands_validate_paths_options_and_privacy() -> Result<()> {
        for cmd in ["omni-reference", "omni-library", "omni-phone", "omni-lens"] {
            assert!(run(cmd, &[]).is_err())
        }
        assert!(options(
            &["--frames".into(), "1".into(), "--frames".into(), "2".into()],
            &["--frames"]
        )
        .is_err());
        let d = tempfile::tempdir()?;
        let manifest = d.path().join("manifest.csv");
        fs::write(
            &manifest,
            "shot,golfer,front_impact_unix_s\nshotA,golferX,987654321\n",
        )?;
        let folder = d.path().join("report");
        let args = [manifest.display().to_string(), folder.display().to_string()];
        run("omni-reference", &args)?;
        assert!(run("omni-reference", &args).is_err());
        assert!(!fs::read_to_string(folder.join("summary.json"))?.contains("shotA"));
        assert!(fs::read_to_string(folder.join("by-shot.json"))?.contains("shotA"));
        Ok(())
    }
}

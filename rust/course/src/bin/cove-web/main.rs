//! Reproduce the clean Unity v6 plates from the published player package.
use dimple_course::{
    cove::{
        camera::{self, STILLS},
        terrain::Ground,
    },
    Result,
};
use serde_json::Value;
use std::{fs, path::Path};
#[cfg(unix)]
mod chrome;
mod player;
fn validate_pin(obs: &Value, camera: &Value) -> Result<()> {
    let pitch = obs["pin"]["pitch"]
        .as_f64()
        .ok_or("missing Unity camera event")?;
    let expected = camera["pitch"].as_f64().ok_or("missing requested pitch")?;
    if (pitch - expected).abs() > 0.002 || obs["width"] != 1280 || obs["height"] != 720 {
        return Err("unexpected WebGL camera or target size".into());
    }
    Ok(())
}
fn write_new(out: &Path, create: impl FnOnce(&Path) -> Result<()>) -> Result<()> {
    if out.symlink_metadata().is_ok() {
        return Err("expected a new output directory".into());
    }
    let parent = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let stage = tempfile::tempdir_in(parent)?;
    create(stage.path())?;
    fs::rename(stage.path(), out)?;
    Ok(())
}
#[cfg(unix)]
fn capture(path: &Path, out: &Path, stills: bool, headless: bool) -> Result<()> {
    let assets = player::release(path)?;
    let field = Ground::load()?;
    let tracks = camera::timeline()?;
    let details = camera::stills()?;
    let mut tasks = STILLS.map(|n| (n.to_owned(), &details[n])).to_vec();
    if !stills {
        tasks.extend(
            tracks
                .iter()
                .enumerate()
                .map(|(i, v)| (format!("{i:04}"), v)),
        )
    }
    write_new(out, |folder| {
        camera::write_tracks(folder)?;
        let server = player::Server::start(assets)?;
        let mut page = chrome::Chrome::launch(&server.url, headless)?;
        page.go(&camera::course(&field, &tracks[0])?)?;
        std::thread::sleep(std::time::Duration::from_secs(1));
        for (i, (name, p)) in tasks.into_iter().enumerate() {
            let pin = page.go(&camera::course(&field, p)?)?;
            if i < 4 || i % 24 == 4 {
                println!("{name} {pin}");
            }
            page.screenshot(&folder.join(format!("{name}.jpg")))?;
        }
        Ok(())
    })
}
#[cfg(not(unix))]
fn capture(_: &Path, _: &Path, _: bool, _: bool) -> Result<()> {
    Err("Chrome capture needs a POSIX host".into())
}
fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    match args.as_slice() {
        [op, root] if op == "verify" => {
            player::release(Path::new(root))?;
            println!("Verified arc-replay-v6");
            Ok(())
        }
        [op, out] if op == "tracks" => write_new(Path::new(out), camera::write_tracks),
        [root, out, flags @ ..] if flags.iter().all(|s| s == "--stills" || s == "--headless") => {
            capture(
                Path::new(root),
                Path::new(out),
                flags.iter().any(|s| s == "--stills"),
                flags.iter().any(|s| s == "--headless"),
            )
        }
        _ => Err(
            "cove-web RELEASE NEW_DIR [--stills] [--headless] | verify RELEASE | tracks NEW_DIR"
                .into(),
        ),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn reject_wrong_pin_and_half_written_sets() -> Result<()> {
        let p = json!({"pitch":4.2});
        let mut response = json!({"width":1280,"height":720,"pin":{"pitch":4.201}});
        validate_pin(&response, &p)?;
        response["pin"]["pitch"] = json!(4.21);
        assert!(validate_pin(&response, &p).is_err());
        response["pin"] = Value::Null;
        assert!(validate_pin(&response, &p).is_err());
        let d = tempfile::tempdir()?;
        let out = d.path().join("views");
        assert!(write_new(&out, |folder| {
            fs::write(folder.join("tee.jpg"), [])?;
            Err("partial capture".into())
        })
        .is_err());
        assert!(!out.exists());
        write_new(&out, camera::write_tracks)?;
        assert!(write_new(&out, camera::write_tracks).is_err());
        Ok(())
    }
}

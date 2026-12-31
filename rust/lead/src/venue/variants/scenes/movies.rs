//! Encode the original twelve synchronized swing views, three comparisons
//! and portable archives. Never copy a source recording into the review.
use super::{read, Result};
use crate::venue::{
    check::{frame_name, preflight, ticks},
    flight_study::digest,
    media::{Fonts, Frame},
    replay::comparison_frames,
    review::{individual_frames, HTML},
    VENUES, VIEWS,
};
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Write},
    path::{Component, Path, PathBuf},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

const CREDITS:&str="Extract the entire folder. Open Views.usda inside Fairway, Range, Home or Bay. Use Behind at 540 x 960 or Trail and Lead at 960 x 540. Impact is tick 324 at 240 Hz. The corresponding movies sample ticks 4 through 588 every 8 ticks. Keep the rig and all assets private. See Fairway/SOURCES.md and Range/venue/SOURCES.md for credits.";

pub fn check(capture: &Value, rig: &str) -> Result<()> {
    if rig.is_empty()
        || capture["rig_id"] != rig
        || capture["renderer"] != "PathTracing"
        || capture["fps"].as_f64() != Some(30.)
        || capture["probe"] != false
    {
        return Err("expected a full RTX capture of this rig".into());
    }
    let rows = capture["scenes"].as_array().ok_or("missing scenes")?;
    let keys = ticks(false);
    let mut venues = BTreeSet::from(VENUES);
    for row in rows {
        if !venues.remove(row["venue"].as_str().ok_or("missing venue")?) {
            return Err("expected one pass per venue".into());
        }
        let views = row["views"].as_array().ok_or("missing views")?;
        let times = row["ticks"].as_array().ok_or("missing frame times")?;
        if views.len() != VIEWS.len()
            || !VIEWS.iter().all(|view| views.iter().any(|v| v == view))
            || times
                .iter()
                .map(Value::as_f64)
                .ne(keys.iter().copied().map(Some))
        {
            return Err("mismatched views or frame times".into());
        }
    }
    if !venues.is_empty() {
        return Err("incomplete venue set".into());
    }
    Ok(())
}

pub fn encode(source: &Path, out: &Path, rig: &str) -> Result<()> {
    check(&read(&source.join("complete.json"))?, rig)?;
    fs::create_dir_all(out)?;
    let fonts = Fonts::load()?;
    for view in VIEWS {
        let frame = |venue: &str, t| {
            Frame::read(&source.join(format!("{venue}-{view}")).join(frame_name(t)))
        };
        for venue in VENUES {
            individual_frames(out, venue, view, |t| frame(venue, t))?;
        }
        comparison_frames(out, view, false, &fonts, frame)?;
        println!("Encoded {view}");
    }
    Ok(())
}

fn assets(root: &Path, manifest: &Value, capture: &Value) -> Result<BTreeSet<PathBuf>> {
    let mut files = BTreeSet::from(
        [
            "Rig/manifest.json",
            "Rig/shot.json",
            "venues.json",
            "Range/venue/SOURCES.md",
            "Fairway/SOURCES.md",
        ]
        .map(PathBuf::from),
    );
    if let Some(items) = manifest["assets"].as_object() {
        // The earlier visual study lists the per-venue dependency closure.
        if !capture["scene"].is_null() {
            return Err("cannot mix a coupled receipt with an earlier scene".into());
        }
        for group in items.values() {
            for rel in group.as_array().ok_or("expected scene file list")? {
                let path = Path::new(rel.as_str().ok_or("expected asset path")?);
                if !matches!(
                    path.extension().and_then(|s| s.to_str()),
                    Some("usd" | "usda" | "usdc" | "jpg" | "png" | "hdr" | "jpeg" | "exr")
                ) {
                    return Err("expected a scene or texture asset".into());
                }
                files.insert(path.to_owned());
            }
        }
    } else {
        // The coupled release has a signed-off inventory in place of the
        // original per-view lists. Include only files pinned by its receipt.
        if preflight(root)? != capture["scene"] {
            return Err("capture does not match the coupled release".into());
        }
        files.extend(["Motion.usda", "level.json", "physics.json"].map(PathBuf::from));
        for name in read(&root.join("Rig/manifest.json"))?["files"]
            .as_object()
            .ok_or("missing rig files")?
            .keys()
        {
            files.insert(Path::new("Rig").join(name));
        }
        let mut paths = Vec::new();
        for name in VENUES {
            crate::package::files_under(&root.join(name), &mut paths, true)?
        }
        for path in paths {
            files.insert(path.strip_prefix(root)?.to_owned());
        }
    }
    for rel in &files {
        if rel.to_str().is_none_or(|s| s.contains(['\\', ':']))
            || rel.components().any(|c| !matches!(c, Component::Normal(_)))
            || root.join(rel).canonicalize()? != root.join(rel)
            || !root.join(rel).is_file()
        {
            return Err("unexpected asset path".into());
        }
    }
    Ok(files)
}

type Archive = ZipWriter<fs::File>;
fn copy_file(zip: &mut Archive, name: &str, path: &Path, options: SimpleFileOptions) -> Result<()> {
    if path.is_symlink() || !path.is_file() {
        return Err(format!("missing or indirect archive entry {name}").into());
    }
    zip.start_file(name, options)?;
    io::copy(&mut fs::File::open(path)?, zip)?;
    Ok(())
}

pub fn package(source: &Path, scenes: &Path, out: &Path) -> Result<()> {
    let report = read(&source.join("complete.json"))?;
    let root = scenes.canonicalize()?;
    let manifest = read(&root.join("venues.json"))?;
    check(&report, manifest["rig_id"].as_str().ok_or("missing rig")?)?;
    let files = assets(&root, &manifest, &report)?;
    let deflate = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .compression_level(Some(3));
    let store = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let mut hashes = json!({});
    let mut stage = Archive::new(fs::File::create_new(out.join("Scenes.zip"))?);
    for rel in files {
        let name = rel.to_str().ok_or("invalid asset name")?;
        let file = root.join(&rel);
        hashes[name] = json!(digest(&file)?);
        copy_file(&mut stage, name, &file, deflate)?;
    }
    let receipts = serde_json::to_vec_pretty(&hashes)?;
    stage.start_file("SHA256.json", deflate)?;
    stage.write_all(&receipts)?;
    stage.start_file("README.txt", deflate)?;
    stage.write_all(CREDITS.as_bytes())?;
    stage.finish()?;

    let (prefix, links) = HTML
        .split_once("<nav class=\"archives\"")
        .ok_or("missing archive links")?;
    let (_, suffix) = links.split_once("</nav>").ok_or("unclosed archive links")?;
    let mut movies = Archive::new(fs::File::create_new(out.join("All-videos.zip"))?);
    movies.start_file("index.html", store)?;
    write!(movies, "{prefix}{suffix}")?;
    copy_file(
        &mut movies,
        "capture.json",
        &source.join("complete.json"),
        store,
    )?;
    movies.start_file("Scene-hashes.json", store)?;
    movies.write_all(&receipts)?;
    for venue in VENUES.into_iter().chain(["All"]) {
        for view in VIEWS {
            for ext in ["mp4", "jpg"] {
                let name = format!("{venue}-{view}.{ext}");
                copy_file(&mut movies, &name, &out.join(&name), store)?;
            }
        }
    }
    movies.finish()?;
    fs::write(out.join("index.html"), HTML)?;
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let [source, scenes, out] = args else {
        return Err("expected omni-swing-movies SOURCE SCENES OUTPUT".into());
    };
    let (source, scenes, out) = (Path::new(source), Path::new(scenes), Path::new(out));
    let manifest = read(&scenes.join("venues.json"))?;
    let capture = read(&source.join("complete.json"))?;
    check(
        &capture,
        manifest["rig_id"].as_str().ok_or("missing rig id")?,
    )?;
    assets(&scenes.canonicalize()?, &manifest, &capture)?;
    encode(source, out, manifest["rig_id"].as_str().unwrap())?;
    package(source, scenes, out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use zip::ZipArchive;
    fn capture() -> Value {
        json!({"rig_id":"fixture","probe":false,"renderer":"PathTracing","fps":30,"scenes":VENUES.map(|venue|json!({"venue":venue,"views":VIEWS,"ticks":(4..593).step_by(8).collect::<Vec<_>>()}))})
    }
    #[test]
    fn reject_partial_wrong_and_mixed_schedules() -> Result<()> {
        let record = capture();
        check(&record, "fixture")?;
        for (path, value) in [
            ("/rig_id", json!("other")),
            ("/probe", json!(true)),
            ("/renderer", json!("Cycles")),
            ("/scenes/0/ticks", json!([4, 252, 324, 332])),
            ("/scenes/1/views/2", json!("Behind")),
            ("/scenes/0/venue", json!("Bay")),
            ("/scenes/2/ticks/40", json!(325)),
            ("/scenes", json!(&record["scenes"].as_array().unwrap()[..3])),
        ] {
            let mut bad = record.clone();
            *bad.pointer_mut(path).unwrap() = value;
            assert!(check(&bad, "fixture").is_err(), "{path}");
        }
        Ok(())
    }
    #[test]
    fn archive_links_and_sibling_assets() -> Result<()> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let stage = root.join("scenes");
        for name in [
            "Rig/Actor.usda",
            "Rig/shot.json",
            "Rig/manifest.json",
            "Range/venue/SOURCES.md",
            "Fairway/SOURCES.md",
            "Home/Views.usda",
        ] {
            let path = stage.join(name);
            fs::create_dir_all(path.parent().unwrap())?;
            fs::write(path, name)?;
        }
        fs::write(root.join("complete.json"), capture().to_string())?;
        let mut manifest =
            json!({"rig_id":"fixture","assets":{"Home":["Rig/Actor.usda","Home/Views.usda"]}});
        fs::write(stage.join("venues.json"), manifest.to_string())?;
        for venue in VENUES.into_iter().chain(["All"]) {
            for view in VIEWS {
                for ext in ["mp4", "jpg"] {
                    fs::write(root.join(format!("{venue}-{view}.{ext}")), [])?;
                }
            }
        }
        package(root, &stage, root)?;
        let mut scenes = ZipArchive::new(fs::File::open(root.join("Scenes.zip"))?)?;
        let hashes: Value = serde_json::from_reader(scenes.by_name("SHA256.json")?)?;
        for name in ["Rig/Actor.usda", "Home/Views.usda"] {
            assert!(scenes.by_name(name).is_ok());
            assert_eq!(hashes[name], digest(&stage.join(name))?);
        }
        let mut movies = ZipArchive::new(fs::File::open(root.join("All-videos.zip"))?)?;
        let mut offline = String::new();
        movies.by_name("index.html")?.read_to_string(&mut offline)?;
        assert!(!offline.contains("Scenes.zip"));
        assert_eq!(
            movies.file_names().filter(|f| f.ends_with(".mp4")).count(),
            15
        );
        assert_eq!(
            hashes,
            serde_json::from_reader::<_, Value>(movies.by_name("Scene-hashes.json")?)?
        );
        assert!(fs::read_to_string(root.join("index.html"))?.contains("Scenes.zip"));
        for bad in [
            "../other.usda",
            "/Views.usda",
            "Rig/phone.mov",
            "Rig\\phone.usda",
        ] {
            manifest["assets"]["Home"][0] = json!(bad);
            assert!(assets(&stage.canonicalize()?, &manifest, &capture()).is_err());
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires the historical four-venue release and checked coupled native package"]
    fn both_release_inventories() -> Result<()> {
        let root = PathBuf::from(std::env::var("DIMPLE_FOUR")?).canonicalize()?;
        let manifest = read(&root.join("venues.json"))?;
        let record = read(&root.parent().unwrap().join("Frames/complete.json"))?;
        check(&record, manifest["rig_id"].as_str().unwrap())?;
        let old = assets(&root, &manifest, &record)?;
        let release = PathBuf::from(std::env::var("LEAD_PACKAGE")?)
            .join("Release")
            .canonicalize()?;
        let manifest = read(&release.join("venues.json"))?;
        let receipt = preflight(&release)?;
        let coupled = assets(&release, &manifest, &json!({"scene":receipt}))?;
        for files in [old, coupled] {
            for venue in VENUES {
                assert!(files.contains(&Path::new(venue).join("Views.usda")));
            }
            assert!(files.contains(Path::new("Rig/Actor.usda")));
        }
        Ok(())
    }
}

use super::*;
use crate::{repo, Result};
use serde_json::{json, Value};
use std::{
    fs,
    io::{copy, Read},
    path::{Path, PathBuf},
};
use zip::ZipArchive;

fn media() -> PathBuf {
    repo().join("studies/cove/media")
}
fn extract(root: &Path) -> Result<()> {
    let mut archive = ZipArchive::new(fs::File::open(media().join("Cove.zip"))?)?;
    fs::create_dir_all(root.join("finishes"))?;
    for name in ["Ground.jpg", "Sky.jpg"] {
        copy(
            &mut archive.by_name(&format!("Cove/{name}"))?,
            &mut fs::File::create(root.join("finishes").join(name))?,
        )?;
    }
    Ok(())
}
#[test]
fn portable_components_and_clock() -> Result<()> {
    let root = media();
    let preset: Value = serde_json::from_slice(&fs::read(root.join("../Unity/driver.json"))?)?;
    assert_eq!(preset["club"], "Driver");
    assert_eq!(preset["power"], 100);
    assert_eq!(preset["speed"], 158);
    assert_eq!(preset["carry"], 235.51135);
    let report: Value = serde_json::from_slice(&fs::read(root.join("review.json"))?)?;
    assert_eq!(report["pieces"], json!(review::names()));
    assert_eq!(report["pieces"], report["accepted"]);
    let mut zip = ZipArchive::new(fs::File::open(root.join("Components.zip"))?)?;
    for i in 0..zip.len() {
        let mut file = zip.by_index(i)?;
        assert!(file.enclosed_name().is_some());
        copy(&mut file, &mut std::io::sink())?;
    }
    let archived: Value = serde_json::from_reader(zip.by_name("Components/review.json")?)?;
    assert_eq!(archived, report);
    for name in review::names() {
        for angle in 0..2 {
            let key = format!("Components/Views/{name}-{angle}.jpg");
            assert!(zip.by_name(&key)?.size() > 1000);
        }
    }
    for file in [
        "Drive.mp4",
        "index.html",
        "tee.jpg",
        "address.jpg",
        "climb.jpg",
        "flight.jpg",
        "landing.jpg",
        "finish.jpg",
        "bunker.jpg",
        "green.jpg",
        "pond.jpg",
        "specimens.jpg",
        "surfaces.jpg",
        "bunkers.jpg",
    ] {
        assert!(fs::metadata(root.join(file))?.len() > 1000);
    }
    let temp = tempfile::tempdir()?;
    camera::write_tracks(temp.path())?;
    let tracks = review::Tracks::load(temp.path())?;
    assert_eq!(tracks.pose("0035")?.1.len(), 0);
    assert_eq!(tracks.pose("0240")?.1.len(), 205);
    assert_eq!(tracks.pose("0263")?.1.len(), 205);
    assert!(tracks.pose("0264").is_err());
    assert!(tracks.pose("tee")?.2.is_none());
    let mut bad = tracks.frames;
    bad[90]["eye"][0] = json!(-77.);
    fs::write(temp.path().join("frames.json"), serde_json::to_vec(&bad)?)?;
    assert!(review::Tracks::load(temp.path()).is_err());
    Ok(())
}
#[test]
fn approvals_cover_every_piece_and_texture() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let out = scratch.path();
    fs::create_dir(out.join("finishes"))?;
    for file in ["Ground.jpg", "Sky.jpg"] {
        fs::write(out.join("finishes").join(file), file)?;
    }
    let signature = review::signature(out)?;
    let mut report = json!({"pieces":review::names(),"accepted":[],"signature":signature});
    let save = |v: &Value| fs::write(out.join("review.json"), v.to_string());
    save(&report)?;
    assert!(review::approved(out).is_err());
    report["accepted"] = report["pieces"].clone();
    save(&report)?;
    review::approved(out)?;
    fs::write(out.join("finishes/Sky.jpg"), "changed")?;
    assert!(review::approved(out).is_err());
    Ok(())
}
#[test]
#[ignore = "OpenGL review and 70 archived views"]
fn review_plates_and_overlay() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let out = temp.path();
    extract(out)?;
    review::inspect(out)?;
    assert!(review::approved(out).is_err());
    let mut zip = ZipArchive::new(fs::File::open(media().join("Components.zip"))?)?;
    let mut worst = 0f64;
    for name in review::names() {
        for j in 0..2 {
            let key = format!("{name}-{j}.jpg");
            let mut bytes = vec![];
            zip.by_name(&format!("Components/Views/{key}"))?
                .read_to_end(&mut bytes)?;
            let a = image::load_from_memory(&bytes)?.into_rgb8();
            let b = image::open(out.join("details").join(&key))?.into_rgb8();
            assert_eq!(a.dimensions(), b.dimensions());
            let mae = a
                .as_raw()
                .iter()
                .zip(b.as_raw())
                .map(|(x, y)| x.abs_diff(*y) as usize)
                .sum::<usize>() as f64
                / a.as_raw().len() as f64;
            if mae > worst {
                worst = mae;
                eprintln!("{key} MAE {mae}");
            }
        }
    }
    assert!(worst < 4.);
    let unity = out.join("unity");
    let unreal = out.join("unreal");
    let target = out.join("gallery");
    camera::write_tracks(&unity)?;
    fs::create_dir(&unreal)?;
    // An asymmetric plate exposes flipped UVs, channel swaps and a missing
    // background. Use exactly the same decoded RGB on both sides.
    let rgb = image::RgbImage::from_fn(1280, 720, |x, y| {
        if (90..300).contains(&x) && (400..650).contains(&y) {
            image::Rgb([53u8, 177, 25])
        } else {
            image::Rgb([56, 67, 78])
        }
    });
    rgb.save(unity.join("0094.jpg"))?;
    let rgb = image::open(unity.join("0094.jpg"))?.into_rgb8();
    rgb.save(unreal.join("frame0094.png"))?;
    let mut prior = None;
    for overlay in [media::Overlay::Unity, media::Overlay::Both] {
        media::encode(
            &unity,
            &unreal,
            &target,
            &out.join("finishes"),
            overlay,
            media::Mode::Check(vec![94]),
        )?;
        let page = image::open(target.join("preview-0094.png"))?.into_rgb8();
        assert_eq!(page.dimensions(), (2560, 852));
        let left = image::imageops::crop_imm(&page, 0, 72, 1280, 720).to_image();
        let right = image::imageops::crop_imm(&page, 1280, 72, 1280, 720).to_image();
        let changed = left
            .pixels()
            .zip(rgb.pixels())
            .filter(|(a, b)| a != b)
            .count();
        eprintln!("Unity overlay changed {changed} pixels");
        assert!((1..1280 * 720 / 20).contains(&changed));
        assert_eq!(left.get_pixel(120, 600), rgb.get_pixel(120, 600));
        if overlay == media::Overlay::Both {
            assert!(prior.as_ref() == Some(&left));
            assert!(left == right);
        } else {
            assert!(right == rgb);
            prior = Some(left);
        }
    }
    Ok(())
}

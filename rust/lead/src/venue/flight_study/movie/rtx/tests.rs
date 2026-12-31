use super::*;
#[test]
fn fixed_point_bt601_saturates_after_combining_channels() {
    let mut planar = vec![0; SIZE / 2];
    let mut image = vec![0; SIZE];
    for (y, u, v, expected) in [
        (16, 128, 128, [0, 0, 0]),
        (235, 128, 128, [255, 255, 255]),
        (126, 61, 207, [254, 90, 0]),
        (158, 197, 76, [82, 180, 255]),
        (5, 189, 210, [118, 0, 110]),
        (244, 39, 28, [105, 255, 85]),
    ] {
        planar[..AREA].fill(y);
        planar[AREA..AREA + AREA / 4].fill(u);
        planar[AREA + AREA / 4..].fill(v);
        historical_rgb(&planar, &mut image);
        assert!(image
            .as_chunks::<3>()
            .0
            .iter()
            .all(|pixel| *pixel == expected));
    }
}
#[test]
#[ignore = "requires archived test video and FFmpeg"]
fn full_clip_matches_the_original_decoder() -> Result<()> {
    use sha2::{Digest, Sha256};
    let mut n = 0;
    decode(&root().join("video/test/club31.mp4"), |_, _, rgb| {
        if n == 0 {
            assert_eq!(
                format!("{:x}", Sha256::digest(rgb)),
                "e5822f3e1886fd533fc5708552b74de931cfaca429a4601fa7ba9b60648de445"
            );
        }
        n += 1;
        Ok(())
    })?;
    assert_eq!(n, 18);
    Ok(())
}
#[test]
fn refuse_an_unenrolled_batch_before_writing_anything() {
    for (flag, value) in [
        ("--new", "club39.npz"),
        ("--new", "clubx.npz"),
        ("--end", "40"),
        ("--first", "39"),
    ] {
        assert!(run(&["missing".into(), flag.into(), value.into()]).is_err());
    }
}
#[test]
fn blind_targets_are_closed_until_prediction_seal() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    assert!(labels(tmp.path(), "test")
        .unwrap_err()
        .to_string()
        .contains("seal blind predictions"));
    assert!(settings(tmp.path(), "../keys").is_err());
    assert!(count("mixed").is_err());
    assert!(indoor(tmp.path(), "unseen").is_err());
    Ok(())
}
#[test]
fn response_uses_only_event_and_camera() -> Result<()> {
    let image = vec![121; SIZE * 3];
    let lead = adapt(&image, "lead", "first")?;
    assert_eq!(lead, adapt(&image, "lead", "first")?);
    assert_ne!(lead, adapt(&image, "lead", "second")?);
    assert_eq!(lead[..SIZE], lead[2 * SIZE..]);
    assert!(lead
        .as_chunks::<3>()
        .0
        .iter()
        .all(|p| p[0] == p[1] && p[0] == p[2]));
    assert!(adapt(&image[..SIZE - 1], "behind", "first").is_err());
    Ok(())
}
fn root() -> PathBuf {
    super::super::super::tests::expansion().join("../../retrain-omni-1219/v1")
}
#[test]
#[ignore = "requires LEAD_PACKAGE and archived continuous-Omni dataset"]
fn sealed_labels_native_indoor_and_video_entries() -> Result<()> {
    let root = root();
    for (split, n) in COUNTS {
        let truth = labels(&root, split)?;
        assert_eq!(truth.len(), n);
        assert_eq!(settings(&root, split)?.as_object().unwrap().len(), n);
        let mut entries = BTreeSet::new();
        for i in 0..39 {
            let info = verify(
                &root
                    .join("video")
                    .join(split)
                    .join(format!("club{i:02}.mp4")),
            )?;
            for entry in list(&info["entries"])? {
                assert!(truth.contains_key(string(&entry[0])?));
                assert!(VIEWS.contains(&string(&entry[1])?));
                assert!(entries.insert((entry[0].to_string(), entry[1].to_string())));
            }
        }
        assert_eq!(entries.len(), 3 * n);
    }
    for view in VIEWS {
        let frame = indoor(&root, view)?;
        assert_eq!(frame.rgb.len(), 176 * SIZE);
        assert!(
            frame.radius > 0.
                && frame.center.min_element() > 0.
                && frame.center.max_element() < 192.
        );
    }
    Ok(())
}

#[test]
#[ignore = "requires LEAD_PACKAGE, archived raw RGB, ffmpeg and ffprobe"]
fn pack_original_club_and_decode_in_sealed_order() -> Result<()> {
    let src = root();
    let tmp = tempfile::tempdir()?;
    let dst = tmp.path();
    fs::create_dir(dst.join("protocol"))?;
    for p in ["protocol/inventory.json", "protocol/sources.json"] {
        fs::copy(src.join(p), dst.join(p))?;
    }
    run(&[dst.to_str().unwrap().into(), "--end".into(), "1".into()])?;
    for split in ["train", "dev"] {
        let rel = Path::new("video").join(split).join("club00.mp4");
        let file = dst.join(&rel);
        let receipt = verify(&file)?;
        let archived = verify(&src.join(&rel))?;
        assert_eq!(receipt["entries"], archived["entries"]);
        assert_eq!(receipt["source"], archived["source"]);
        let mut i = 0;
        decode(&file, |id, view, pixels| {
            assert_eq!(pixels.len(), EXPOSURES * SIZE);
            assert_eq!(archived["entries"][i][0], id);
            assert_eq!(archived["entries"][i][1], view);
            i += 1;
            Ok(())
        })?;
        assert_eq!(i, 3 * count(split)? / 39);
        eprintln!(
            "{split}: {i} clips, identical re-encoded H.264 {}",
            receipt["sha256"] == archived["sha256"]
        );
    }
    Ok(())
}

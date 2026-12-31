use super::*;
#[test]
fn aligned_clock_retains_impact_residual() -> Result<()> {
    let pts: Vec<_> = (0..81).map(|i| i as f64 / 240.).collect();
    let (ids, relative) = match_times(&pts, 40. / 240. + 0.00018)?;
    assert_eq!(ids, std::array::from_fn(|i| i + 28));
    assert!(relative
        .iter()
        .enumerate()
        .all(|(i, x)| (x - time(i) + 0.00018).abs() < 1e-12));
    let mut skipped = pts.clone();
    skipped.remove(39);
    for bad in [skipped, pts.into_iter().rev().collect(), vec![f64::NAN; 81]] {
        assert!(match_times(&bad, 40. / 240.).is_err())
    }
    Ok(())
}
#[test]
fn measured_crops_and_missing_detections() -> Result<()> {
    let mut frame = Frame::blank([960, 540], [0; 3]);
    frame.rect(531, 413, 10, 10, [245, 105, 20]);
    frame.rect(640, 0, 320, 540, [255; 3]);
    let mut frames = vec![frame; 25];
    frames[12].rect(531, 418, 10, 5, [0; 3]);
    for i in 0..4 {
        frames[13 + i].rect(531, 392 - 25 * i, 10, 10, [195, 40, 0])
    }
    frames[13].rect(571, 387, 10, 10, [180, 0, 0]);
    frames[14].rect(531, 367, 10, 10, [120, 71, 0]);
    let result = measure(&frames)?;
    let m = &result["metrics"];
    assert_eq!(m["setup_count"], 12);
    assert_eq!(m["setup_x_px"], 535.5);
    assert!((number(&m["diameter_px"])? - 20. / std::f64::consts::PI.sqrt()).abs() < 1e-8);
    assert_eq!(m["impact_area_ratio"], 0.5);
    assert_eq!(m["flight_count"], 2);
    assert_eq!(m["flight_aspect"], 1.);
    assert_eq!(m["rise_at_16ms_px"], 96.);
    for i in 13..15 {
        assert!(result["orange_samples"][i].is_null())
    }
    assert_eq!(m["luma_p50"], 0.);
    assert!(m["edge_width_px"].is_null());
    assert!(measure(&frames[..1]).is_err());
    Ok(())
}
#[test]
fn quiet_tiles_and_missing_delta() -> Result<()> {
    let mut frames = Vec::new();
    for i in 0..25 {
        let mut f = Frame::blank([960, 540], [118 + (i % 2) * 2; 3]);
        f.rect(0, 0, 960, 60, [10; 3]);
        f.rect(640, 0, 320, 540, [245; 3]);
        frames.push(f);
    }
    let result = measure(&frames)?;
    let m = &result["metrics"];
    assert!(number(&m["flat_tile_count"])? > 32.);
    assert!((number(&m["temporal_variation"])? - 2f64.sqrt()).abs() < 1e-4);
    assert!(m["impact_area_ratio"].is_null());
    let a = json!({"metrics":{"setup_x_px":535.5,"rise_at_16ms_px":null}});
    let b = json!({"metrics":{"setup_x_px":537.5,"rise_at_16ms_px":4.0}});
    let delta = difference(&a, b)?;
    assert_eq!(delta["delta"]["setup_x_px"], 2.);
    assert!(delta["delta"]["rise_at_16ms_px"].is_null());
    Ok(())
}

#[test]
#[ignore = "reviewed development case and twenty archived camera clips"]
fn archived_conditions() -> Result<()> {
    let root = rig::pose::archive()?.0;
    let study = root.with_file_name("range-camera-20261218");
    let case = root
        .with_file_name("private-field")
        .join("development/2026-12-14-bag/08");
    let saved = read(&study.join("comparison/metrics.json"))?;
    let (frames, meta) = phone(&case)?;
    assert_eq!(meta["frames"], saved["anchor"]["frames"]);
    assert!(
        (number(&meta["max_alignment_ms"])? - number(&saved["anchor"]["max_alignment_ms"])?).abs()
            < 1e-8
    );
    assert!(frames.iter().all(|f| f
        .pixels
        .chunks(960)
        .all(|row| row[645..].iter().all(|v| *v == [0; 3]))));
    let verify = |id: &str, made: Value, reference: &Value| -> Result<()> {
        let m = &made["metrics"];
        let r = &reference["metrics"];
        for k in FIELDS.split(',').skip(1) {
            if r[k].is_null() {
                assert!(m[k].is_null(), "{id} {k}");
                continue;
            }
            let d = (number(&m[k])? - number(&r[k])?).abs();
            let tolerance = match k {
                "edge_width_px" | "luma_p50" | "temporal_variation" => 2e-4,
                _ => 1e-8,
            };
            if d > tolerance {
                return Err(format!("{id} {k} {} vs {}", m[k], r[k]));
            }
        }
        Ok(())
    };
    verify("phone", measure(&frames)?, &saved["phone"])?;
    drop(frames);
    let payload = gallery::payload(&study)?;
    for name in list(&payload["names"])? {
        let id = text(name)?;
        let frames = clip(&study.join("conditions").join(id).join("clip.mp4"))?;
        verify(id, measure(&frames)?, &saved["conditions"][id]["synthetic"])?;
    }
    Ok(())
}

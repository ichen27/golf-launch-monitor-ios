use super::*;
fn fixture() -> (Value, Value) {
    let truth = json!({"width":1080,"height":1920,"fps":240,"impact":2,"frames":vec![json!({"ball":[100,1560,24],"visible":1.});960]});
    let pred = json!({"width":1080,"height":1920,"count":960,"weights":{},"detections":vec![json!([]);WINDOW.len()]});
    (pred, truth)
}
#[test]
fn coordinate_mapping_and_cutoff() -> Result<()> {
    let chosen = select(&[
        [1., 2., 3., 0.179],
        [8., 12., 10., 0.18],
        [3., 2., -1., 0.9],
    ])?;
    assert_eq!(chosen, [[16.5, 24.5, 20., 0.18]]);
    assert!(select(&[[1., 2., 3., f64::NAN]]).is_err());
    Ok(())
}
#[test]
fn distractor_ranks_by_confidence_before_truth() -> Result<()> {
    let (mut pred, mut truth) = fixture();
    pred["detections"][13] = json!(select(&[
        [49.75, 779.75, 12., 0.7],
        [89.75, 779.75, 12., 0.9]
    ])?);
    let report = score(&pred, &truth)?;
    let post = &report["post"];
    assert_eq!(post["candidate_hits"], 1);
    assert_eq!(post["selected_hits"], 0);
    assert_eq!(post["selected_mae_px"], 80.);
    assert_eq!(post["visible_no_reads"], 11);
    truth["frames"][CENTER + 1]["ball"][0] = json!(180);
    let altered = score(&pred, &truth)?;
    assert_eq!(altered["post"]["selected_hits"], 1);
    assert_eq!(
        report["frames"][13]["selected"],
        altered["frames"][13]["selected"]
    );
    Ok(())
}
#[test]
fn occluded_offscreen_and_missing_preserve_denominators() -> Result<()> {
    let (mut pred, mut t) = fixture();
    t["frames"][CENTER - 1]["visible"] = json!(0.49);
    t["frames"][CENTER]["visible"] = json!(0.5);
    pred["detections"][12] = json!([[112, 1560, 24, 0.8]]);
    t["frames"][CENTER + 1] = json!({"ball":[1100,1510,22],"visible":0});
    let s = score(&pred, &t)?;
    assert_eq!(s["all"]["total"], 25);
    assert_eq!(s["all"]["no_reads"], 24);
    assert_eq!(s["pre"]["visible"], 11);
    assert_eq!(s["impact"]["selected_hits"], 1);
    assert_eq!(s["impact"]["within_2px"], 0);
    assert_eq!(s["post"]["in_frame"], 11);
    assert_eq!(s["post"]["total"], 12);
    assert!(s["post"]["selected_mae_px"].is_null());
    Ok(())
}
#[test]
fn reject_mismatched_clocks_and_labels() {
    let (mut p, mut t) = fixture();
    for (k, v) in [
        ("width", json!(1920)),
        ("fps", json!(120)),
        ("impact", json!(2.01)),
        ("frames", json!([])),
    ] {
        let mut invalid = t.clone();
        invalid[k] = v;
        assert!(score(&p, &invalid).is_err());
    }
    t["frames"][CENTER]["visible"] = json!(1.1);
    assert!(score(&p, &t).is_err());
    p["detections"] = json!([[]]);
    assert!(score(&p, &fixture().1).is_err());
}
#[test]
fn both_detector_scales_preserve_each_axis() -> Result<()> {
    for (w, h) in [(1920, 1080), (1080, 1920)] {
        let mut rgb = vec![0; w * h * 3];
        for i in 36..40 {
            for j in 28..32 {
                let p = (i * w + j) * 3;
                rgb[p..p + 3].copy_from_slice(&[252, 16, 0]);
            }
        }
        let detail = half(&rgb, w, h)?;
        let small = half(&detail, w / 2, h / 2)?;
        assert_eq!(detail.len(), w * h * 3 / 4);
        assert_eq!(small.len(), w * h * 3 / 16);
        let i = 3 * (9 * w / 4 + 7);
        assert_eq!(small[i..i + 3], [252, 16, 0]);
    }
    Ok(())
}

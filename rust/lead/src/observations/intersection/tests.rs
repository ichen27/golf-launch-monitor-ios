use super::*;
const BALL: [[f64; 5]; 1] = [[0., 780., 500., 40., 0.9]];

fn fixture(x: f64, top: f64) -> (Window, Value) {
    let w = Window {
        mode: String::new(),
        frames: vec![],
        times: vec![-0.008, -0.004, 0.],
        address: [700., 500., 40.],
        camera: json!({}),
        trigger_s: 0.,
        trigger_confidence: 1.,
    };
    let frames:Vec<_>=(0..2).map(|i|{
        let right=x-80.+80.*i as f64;
        let spans:Vec<_>=(0..=20).map(|k|[top+2.*k as f64,right-80.,right]).collect();
        json!({"frame_index":i,"time_s":w.times[i],"confidence":0.9,"landmark_px":[right-20.,top+20.],
            "silhouette":{"center_px":[right-40.,top+20.],"area_px2":3200.,"box_ltrb_px":[right-80.,top,right,top+40.],
            "spans_y_left_right_px":spans}})
    }).collect();
    (w, json!({"frames":frames}))
}

#[test]
fn nominal_entry_is_in_image_only_and_does_not_require_a_solve() {
    let (w, head) = fixture(640., 480.);
    let out = inspect(&w, &head, &BALL, None);
    assert_eq!(out["point_px"], json!([680., 500.]));
    assert_eq!(out["outline"]["extrapolated"], true);
    assert_eq!(out["physical_contact_confirmed"], false);
    assert!((out["time_s"].as_f64().unwrap() + 0.002).abs() < 1e-8);
    assert_eq!(
        out["point_px"],
        inspect(&w, &head, &BALL, Some(-0.01))["point_px"]
    );
}
#[test]
fn vertical_regions_and_ambiguity_are_explicit() {
    for (top, region) in [(450., "top"), (458., "thin"), (510., "sky")] {
        let (w, head) = fixture(720., top);
        let out = inspect(&w, &head, &BALL, None);
        assert_eq!(out["possibilities"], json!([region]));
        assert_eq!(out["outline"]["extrapolated"], false);
    }
    for top in [480., 560.] {
        let (w, mut head) = fixture(720., top);
        for (i, row) in head["frames"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            let pts: Vec<_> = (0..16)
                .map(|k| [640. + 80. * i as f64, 530. - 5. * k as f64])
                .collect();
            row["shaft"] = json!({"centerline_px":pts});
        }
        let out = inspect(&w, &head, &BALL, None);
        assert_eq!(
            out["contributor"],
            if top == 480. { "ambiguous" } else { "shaft" }
        );
        assert_eq!(out["point_px"].is_null(), top == 480.);
    }
}

#[test]
fn gaps_weak_tracks_and_shadow_merges_do_not_create_hits() {
    let (w, head) = fixture(640., 480.);
    for change in ["index", "confidence", "shadow", "rows"] {
        let mut h = head.clone();
        let row = &mut h["frames"][1];
        match change {
            "index" => row["frame_index"] = json!(2),
            "confidence" => row["confidence"] = json!(0.1),
            "shadow" => row["silhouette"]["area_px2"] = json!(7200.),
            _ => row["silhouette"]["spans_y_left_right_px"] = json!([[480., 560., 640.]]),
        }
        assert_eq!(
            inspect(&w, &h, &BALL, None)["status"],
            "insufficient_evidence"
        );
    }
    assert!(inspect(&w, &head, &[], Some(-0.002))["point_px"].is_null());
    let (_, early) = fixture(590., 480.);
    assert!(inspect(&w, &early, &BALL, None)["point_px"].is_null());
    let (_, miss) = fixture(735., 560.);
    assert_eq!(
        inspect(&w, &miss, &BALL, None)["status"],
        "no_projected_overlap"
    );
}
#[test]
fn unobserved_miss_and_isolated_tangent_remain_unknown() {
    for (right, top) in [(650., 560.), (735., 520.)] {
        let (w, head) = fixture(right, top);
        let value = inspect(&w, &head, &BALL, None);
        assert_eq!(value["status"], "insufficient_evidence");
        assert!(value["time_s"].is_null());
    }
    let (w, mut head) = fixture(640., 480.);
    head["frames"]
        .as_array_mut()
        .unwrap()
        .push(json!({"time_s":0.,"frame_index":2,"confidence":0.1}));
    assert!(inspect(&w, &head, &BALL, None)["point_px"].is_null());
}

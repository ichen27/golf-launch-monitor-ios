use super::*;
use sha2::Digest;
fn marker() -> Value {
    json!({"id":2,"view":"trail","file":"swing.mov","marker":2,"x":470,"y":328})
}

#[test]
fn inventory_strips_monitor_inputs_and_refuses_aliases() -> Result<()> {
    let root = std::env::temp_dir().join(format!("flight-field-inventory-{}", std::process::id()));
    fs::create_dir(&root)?;
    let path = root.join("markers.json");
    let mut row = marker();
    row["club"] = json!("Driver");
    row["tm_ball_mph"] = json!(123);
    write(&path, &json!([row]))?;
    assert_eq!(roster(&path)?, [marker()]);
    let out = root.join("inventory.jsonl");
    let summary = inventory(&path, "2026-01-10", &out)?;
    assert_eq!(summary["splits"], json!({"train":0,"test":0,"dev":1}));
    let entry = read(&out)?;
    assert_eq!(entry["modality"], "phone");
    assert!(["club", "tm_ball_mph", "file", "x", "y"]
        .iter()
        .all(|k| entry.get(*k).is_none()));
    row["id"] = json!(3);
    fs::write(&path, serde_json::to_vec(&json!([marker(), row]))?)?;
    assert!(roster(&path).is_err());
    row["file"] = json!("../other.mov");
    assert!(recording(&root, &row).is_err());
    fs::remove_dir_all(root)?;
    Ok(())
}

#[test]
fn tee_height_and_observations_use_saved_movie_clock() -> Result<()> {
    let cam = optics::sample(223, "behind", false)?.camera;
    let camera = json!({"eye":cam.eye.to_array(),"focal":cam.focal*2.,"matrix":cam.matrix.transpose().to_cols_array_2d()});
    let pts = optics::CLOCK.map(|i| 251 * i as i64).collect::<Vec<_>>();
    let request = observed(
        &camera,
        65.,
        &pts,
        &[[3. / 240., 440., 310., 8., 0.8]],
        "one",
    )?;
    let input = &request["input"];
    assert_eq!(input["focal"], cam.focal);
    assert_eq!(input["height"], cam.eye.z);
    assert!(
        (cam.eye.z + point(&input["up"])?.dot(point(&input["rest"])?) - optics::REST.z - 0.065)
            .abs()
            < 1e-10
    );
    assert_eq!(request["ticks"], json!([3]));
    assert_eq!(input["observations"][0][0], 753. / 60_000.);
    Ok(())
}

#[test]
fn pairing_requires_a_complete_unique_time_aligned_panel() -> Result<()> {
    let a = json!({"camera":"Trail","measurement_id":"a","video":"swing.mov","movie_seconds":"2"});
    let blank = json!({"camera":""});
    assert_eq!(paired(&[marker()], &[blank.clone(), a.clone()])?.len(), 1);
    let mut other = marker();
    other["id"] = json!(3);
    other["marker"] = json!(4);
    for (token, time, view) in [
        ("a", "4", "Trail"),
        ("b", "4.04", "Trail"),
        ("b", "4", "Lead"),
    ] {
        let b =
            json!({"camera":view,"measurement_id":token,"video":"swing.mov","movie_seconds":time});
        assert!(paired(&[marker(), other.clone()], &[blank.clone(), a.clone(), b]).is_err());
    }
    assert!(paired(&[marker(), other], &[blank, a]).is_err());
    Ok(())
}

#[test]
fn missing_references_and_non_reads_stay_in_the_denominator() -> Result<()> {
    let mut row = marker();
    let reference = json!({"tm_ball_mph":"100","tm_launch_deg":"","tm_direction_deg":"-1"});
    row["corrected"] = json!([44.704, 0, 0]);
    let mut records = Vec::new();
    for status in ["clockGap", "noFit", "tentative", "resolved"] {
        row["native"] = json!({"result":status,"velocity":[44.704,0,0]});
        records.push(detail(&row, &reference, &BTreeMap::new())?);
    }
    let result = summarize(&records.iter().collect::<Vec<_>>())?;
    for key in ["clock_gap", "no_fit", "tentative", "resolved"] {
        assert_eq!(result[key], 1);
    }
    assert_eq!(result["attempts"], 4);
    assert_eq!(result["native"]["speed_mph"]["n"], 1);
    assert_eq!(result["native"]["elevation_deg"]["mae"], Value::Null);
    assert_eq!(result["native"]["direction_deg"]["bias"], 1.);
    assert_eq!(result["native"]["within_all_limits"], 0);
    Ok(())
}

#[test]
fn sealed_predictions_are_checked_before_applying_reviewed_centers() -> Result<()> {
    let root = std::env::temp_dir().join(format!("flight-field-scores-{}", std::process::id()));
    fs::create_dir(&root)?;
    let mut row = marker();
    row["native"] = json!({"result":"noFit"});
    row["ticks"] = json!([1, 2]);
    row["input"] = json!({"observations":[[0.004,10,10,8,0.99],[0.008,20,20,8,0.98]]});
    let path = root.join("predictions.json");
    write(&path, &json!([row]))?;
    write(
        &root.join("freeze.json"),
        &json!({"predictions":digest(&path)?}),
    )?;
    let matches = root.join("matches.csv");
    let centers = root.join("centers.csv");
    fs::write(
        &matches,
        b"camera,measurement_id,video,movie_seconds\n,u,,\nTrail,t,swing.mov,2\n",
    )?;
    fs::write(
        &centers,
        b"sim_index,angle,after_marker_frames,x_960,y_540\n2,Trail,1,13,10\n2,Trail,2,16,20\n",
    )?;
    let (_, report) = evaluate(&matches, &root, Some(&centers))?;
    assert_eq!(report["unfilmed"], 1);
    assert_eq!(report["combined"]["matched_within_three_px"], 1);
    assert_eq!(report["combined"]["reviewed_centers"], 2);
    assert_eq!(report["combined"]["resolved"], 0);
    fs::write(&path, b"[]")?;
    assert!(evaluate(&matches, &root, Some(&centers)).is_err());
    fs::remove_dir_all(&root)?;
    Ok(())
}

#[test]
#[ignore = "requires LEAD_PACKAGE, original field recordings, ffprobe and FFmpeg"]
fn saved_poses_and_packet_clock() -> Result<()> {
    let dir = super::super::tests::expansion().join("Field/v2-paired");
    let root = super::super::tests::visit();
    let data = read(&dir.join("predictions.json"))?;
    let rows = list(&data)?;
    let mut decoded = BTreeSet::new();
    for row in rows {
        let mut marker = json!({});
        for k in ["id", "view", "file", "x", "y", "marker"] {
            marker[k] = row[k].clone();
        }
        let s = setup(&root, &marker)?;
        assert_eq!(row["pts"], json!(s.pts));
        for (k, v) in s.provenance.as_object().unwrap() {
            super::super::compare(v, &row[k], k);
        }
        let Some(input) = row.get("input") else {
            continue;
        };
        let request = observed(
            &s.camera,
            number(&row["tee_mm"])?,
            &s.pts,
            &[],
            string(&input["id"])?,
        )?;
        for k in ["focal", "up", "forward", "height", "rest"] {
            super::super::compare(&request["input"][k], &input[k], k);
        }
        if decoded.insert(string(&row["view"])?) {
            let (images, times) = window(&s.video, number(&row["marker"])?, &s.pts, 2)?;
            assert_eq!(times, s.pts);
            assert_eq!(images.len(), 27 * optics::NPIXELS);
            assert_eq!(
                optics::exposure_arm(&images[..optics::NPIXELS])?,
                string(&row["selected"])?
            );
            let mut model = optics::Camera::read(&s.camera)?;
            model.eye.z -= number(&row["tee_mm"])? * 0.001;
            model.focal *= 0.5;
            let (proposals, arm) = optics::candidates(
                &model,
                &optics::CLOCK.collect::<Vec<_>>(),
                images.as_chunks::<{ optics::NPIXELS }>().0.iter(),
            )?;
            assert_eq!(arm, string(&row["selected"])?);
            assert_eq!(row["offers"], proposals.len());
            assert_eq!(
                row["luma_sha256"],
                format!("{:x}", sha2::Sha256::digest(&images))
            );
        }
    }
    assert_eq!(decoded.len(), 3);
    Ok(())
}

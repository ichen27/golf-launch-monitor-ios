use super::*;
fn sample(n: usize) -> Vec<Observation> {
    (0..n)
        .map(|i| {
            let mut a = [[0., 0., 0., 0., 0., 1., 1.]; 33];
            for (j, s) in [1., -1.].into_iter().enumerate() {
                for (k, p) in [
                    (11, [s * 0.19, 0.5, 0.08]),
                    (23, [s * 0.095, 0., 0.]),
                    (27, [s * 0.19, -0.8, 0.]),
                    (15, [s * 0.18, 0.1 + 0.7 * i as f64 / (n - 1) as f64, 0.43]),
                ] {
                    a[j + k][..3].copy_from_slice(&p);
                }
            }
            a
        })
        .collect()
}
fn track(obs: &[Observation]) -> Result<(Vec<Landmarks>, Value)> {
    fit(obs, &(0..obs.len()).collect::<Vec<_>>(), obs.len())
}
fn fixture(dir: &Path, updates: Value) -> Result<Record> {
    fs::write(dir.join("one.mp4"), b"fixture").map_err(error)?;
    let r = json!({"golfer":"Player","file":"one.mp4","fps":"30000/1001","speed":"Mixed","view":"Oblique","frames":"400","source":"film","club":"Iron"});
    let mut labels = json!({"start":42,"top":97,"impact":147,"end":302});
    labels
        .as_object_mut()
        .unwrap()
        .extend(updates.as_object().unwrap().clone());
    pose::item(dir, &r, "C001", &labels)
}
#[test]
fn explicit_source_clocks_and_crops() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let row = fixture(tmp.path(), json!({}))?;
    let ids = row.frames();
    assert_eq!(ids[0], 42);
    assert_eq!(ids.last(), Some(&302));
    assert!(ids.windows(2).all(|p| p[0] < p[1]));
    assert!((143..152).all(|k| ids.contains(&k)));
    assert!(ids.len() < 100);
    for m in [
        json!({"bottom":180}),
        json!({"frame_map":"42 97 92 147 302"}),
        json!({"frame_map":"42 147 302"}),
        json!({"top":41}),
        json!({"estimator":"other"}),
    ] {
        assert!(fixture(tmp.path(), m).is_err());
    }
    assert!(pose::item(
        tmp.path(),
        &json!({"file":"../escape.mp4"}),
        "H001",
        &json!({})
    )
    .is_err());
    Ok(())
}
#[test]
fn stance_preserves_laterality_through_a_view_change() -> Result<()> {
    let mut a = sample(12);
    let (p, _) = track(&a)?;
    for v in a.iter_mut().flatten() {
        let x = M::from_rotation_y(-1.4) * V::from_slice(v) + V::new(0.3, 0.4, 0.5);
        v[..3].copy_from_slice(&x.to_array());
    }
    let (q, _) = track(&a)?;
    assert!(p
        .iter()
        .flatten()
        .zip(q.iter().flatten())
        .all(|(x, y)| x.abs_diff_eq(*y, 1e-6)));
    assert!(p[0][27].x > p[0][28].x);
    assert!(p[0][15].z > p[0][23].z);
    assert!(p
        .iter()
        .all(|x| (x[15].distance(x[16]) - 0.105).abs() < 1e-9));
    Ok(())
}
#[test]
fn toe_pivot_stays_on_floor() -> Result<()> {
    let mut a = sample(40);
    for (i, p) in a.iter_mut().enumerate() {
        for j in [31, 32] {
            p[j][..3].copy_from_slice(&[0., if i >= 16 && j == 31 { -0.28 } else { -0.09 }, 0.20]);
        }
    }
    let (p, _) = track(&a)?;
    for j in 0..2 {
        let angle = foot_pitch(&p.iter().map(|x| x[31 + j] - x[29 + j]).collect::<Vec<_>>());
        for (x, t) in p.iter().zip(angle) {
            assert!((x[27 + j].y - 0.07 * t.cos() - 0.198 * t.sin()).abs() < 1e-7);
        }
        assert!((p[0][27 + j].y - 0.07).abs() < 1e-6);
    }
    assert!(p[39][27].y > 0.12 && (p[39][28].y - 0.07).abs() < 1e-7);
    Ok(())
}
#[test]
fn paired_clearance_and_gaps() -> Result<()> {
    let mut a = sample(20);
    for p in &mut a {
        p[15][2] = -0.14;
        p[16][2] = -0.14;
    }
    let (p, v) = track(&a)?;
    assert!(number(&v["max_clearance_shift_m"])? > 0.25 && p[5][15].z > 0.15);
    assert!(p
        .iter()
        .all(|x| (x[15].distance(x[16]) - 0.105).abs() < 1e-9));
    let mut a = sample(8);
    for i in [0, 3, 4] {
        a[i] = [[f64::NAN; 7]; 33];
    }
    let (p, v) = fit(&a, &[0, 3, 6, 9, 12, 15, 18, 21], 22)?;
    assert_eq!(p.len(), 22);
    assert!(p.iter().flatten().all(|x| x.is_finite()));
    assert_eq!(v["observed"], 5);
    assert_eq!(v["longest_missed_run"], 2);
    assert!(track(&a[..5]).is_err());
    assert!(fit(&a, &[0, 1, 2, 3, 3, 5, 6, 7], 8).is_err());
    Ok(())
}
#[test]
fn compact_event_indices_keep_source_identity() -> Result<()> {
    let tmp = tempfile::tempdir().map_err(error)?;
    let dir = tmp.path();
    let row = fixture(
        dir,
        json!({"frame_map":"42 45 97 147 302","estimator":"heavy"}),
    )?;
    let save = |fps| -> Result<()> {
        let mut out = crate::npz::Writer::create(&dir.join("C001.npz"))?;
        out.integers(
            "frame",
            &row.frames().iter().map(|i| *i as i64).collect::<Vec<_>>(),
        )?;
        out.integers("crop", &row.crop.map(|v| v as i64))?;
        out.float_array("obs", &[5, 33, 7], sample(5).as_flattened().as_flattened())?;
        out.scalar("fps", fps)?;
        out.string("estimator", "heavy")?;
        out.finish()
    };
    save(row.fps)?;
    assert_eq!(map_event(&row, row.top)?, 2);
    assert_eq!(map_event(&row, row.impact)?, 3);
    let (_, mut stats) = track(&sample(5))?;
    stats["wrist_rmse_m"] = json!(0);
    stats["max_joint_step_deg"] = json!(8);
    assert_eq!(quality(&row, &stats)?, "reconstructed_sequence");
    assert_eq!(row.fields["clearance"], "private_review");
    fs::remove_file(dir.join("C001.npz")).map_err(error)?;
    save(23.)?;
    assert!(process(&row, dir, None).unwrap_err().contains("clock"));
    Ok(())
}
#[test]
fn linked_clips_share_group_and_review_is_ranked() -> Result<()> {
    let mut rows:Vec<_>=[("A","f"),("B","f"),("B","g"),("C","g"),("D","h")].iter().enumerate().map(|(i,(name,film))|json!({"id":format!("H{i:03}"),"golfer":name,"source_family":film,"view":"Rear","speed":"Real-time","club":"Iron","timing":"encoded_playback","impact_key":3,"top_key":2,"flags":"none","manual_review":if i==1{"late_start"}else{""},"coverage":1,"hand_visibility":0.9,"clearance":"private_review"})).collect();
    let choices = roster(&mut rows)?;
    assert_eq!(choices.len(), 4);
    assert_eq!(choices[1]["first_clip"], "H002");
    for (v, name) in rows.iter().zip(["A", "A", "A", "A", "D"]) {
        assert_eq!(v["split_group"], name);
    }
    assert_eq!(rows.iter().filter(|x| x["first_review"] == true).count(), 4);
    Ok(())
}
#[test]
#[ignore = "private 451-motion library"]
fn archived_swing_library() -> Result<()> {
    let (root, labels) = pose::archive()?;
    let records = load(&root.join("source"), &labels)?;
    let index = read_csv(&root.join("revised/index.csv"))?;
    let expected = read_csv(&root.join("revised/roster.csv"))?;
    assert_eq!(records.len(), 451);
    assert_eq!(records.len(), index.len());
    let mut rows = vec![];
    let mut max = BTreeMap::<&str, f64>::new();
    let mut mismatches = BTreeMap::<&str, usize>::new();
    for r in &records {
        let result =
            process(r, &root.join("observations"), None).map_err(|e| format!("{} {e}", r.id))?;
        rows.push(result);
    }
    let picked = roster(&mut rows)?;
    for (v, w) in rows.iter().zip(index) {
        assert_eq!(v["id"], w["id"]);
        for &key in INDEX {
            if let Ok(a) = number(&v[key]) {
                let delta = (a - number(&w[key])?).abs();
                let value = max.entry(key).or_default();
                *value = value.max(delta);
            } else {
                let actual = match v[key].as_bool() {
                    Some(true) => "True",
                    Some(false) => "False",
                    None => text(&v[key])?,
                };
                if actual != text(&w[key])? {
                    *mismatches.entry(key).or_default() += 1;
                }
            }
        }
    }
    let first = picked
        .iter()
        .zip(&expected)
        .filter(|(a, b)| a["first_clip"] != b["first_clip"])
        .count();
    eprintln!("{} motions, {} golfers, first-review changes {first}; text differences {mismatches:?}; max deltas {max:?}",records.len(),picked.len());
    assert_eq!(picked.len(), expected.len());
    assert_eq!(first, 0);
    assert!(mismatches.is_empty());
    assert!(max.values().all(|&e| e < 1e-6));
    Ok(())
}

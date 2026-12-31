use super::*;
fn gray() -> Gray {
    Gray {
        w: 320,
        h: 320,
        data: vec![125; 320 * 320],
    }
}
const HAND: P = P::splat(160.);
fn draw(img: &mut Gray, d: P, intensity: f64, width: f64, offset: P, size: f64) {
    let start = HAND + offset;
    for (i, pixel) in img.data.iter_mut().enumerate() {
        let rel = P::new((i % 320) as f64, (i / 320) as f64) - start;
        let d = (rel - d * rel.dot(d).clamp(0., size * 2.1)).length();
        let alpha = (0.5 * (1. + width) - d).clamp(0., 1.);
        *pixel = (*pixel as f64 * (1. - alpha) + alpha * intensity).round() as u8;
    }
}
#[test]
fn bright_dark_unit_rays() {
    for (dir, color) in [
        (P::Y, 230.),
        (P::new(-0.6, -0.8), 15.),
        (P::new(0.8, 0.6), 230.),
    ] {
        for size in [30., 65.] {
            let mut pic = gray();
            draw(&mut pic, dir, color, 1., P::ZERO, size);
            let v = shaft_ray(&pic, &gray(), HAND, size).expect("thin ray");
            let d = P::new(v["dx"].as_f64().unwrap(), v["dy"].as_f64().unwrap());
            assert!((d.length() - 1.).abs() < 1e-7 && d.dot(dir) > 0.999);
            assert!(number(&v["length"]).unwrap() > 1.8 * size);
            assert!(v.get("head_x").is_none());
        }
    }
}
#[test]
fn reject_ambiguous_static_broad_or_distant_evidence() {
    let mut x = gray();
    draw(&mut x, P::X, 230., 1., P::ZERO, 65.);
    assert!(shaft_ray(&x, &x, HAND, 65.).is_none());
    let mut broad = gray();
    draw(&mut broad, P::X, 230., 15., P::ZERO, 65.);
    let mut far = gray();
    draw(&mut far, P::Y, 230., 1., 50. * P::X, 65.);
    draw(&mut x, P::Y, 230., 1., P::ZERO, 65.);
    for pic in [x, broad, far, gray()] {
        assert!(shaft_ray(&pic, &gray(), HAND, 65.).is_none());
    }
}
#[test]
fn sparse_clocks_keep_gaps_and_start_offsets() -> Result<()> {
    let keys = [0_i64, 1, 3, 4, 6, 7, 8];
    let source = keys.map(|k| k + 25);
    let mut pose = [[0.; 7]; 33];
    for i in 0..2 {
        pose[11 + i][3..5].copy_from_slice(&[50., 30.]);
        pose[23 + i][3..5].copy_from_slice(&[50., 95.]);
        pose[15 + i][3..5].copy_from_slice(&HAND.to_array());
    }
    let mut row = json!({"frames":9,"source_start":25,"source_end":33,"top_key":3,"impact_key":6,"timing":"encoded_playback"});
    let fetch = |ids: &[usize], start: usize| -> Result<Vec<Gray>> {
        assert_eq!(start, 25);
        assert_eq!(ids, keys.map(|v| v as usize));
        Ok(ids
            .iter()
            .map(|&k| {
                let mut img = gray();
                if k == 6 {
                    draw(&mut img, P::Y, 230., 1., P::ZERO, 65.);
                }
                img
            })
            .collect())
    };
    let result = observations(&row, &source, &[pose; 7], fetch)?;
    assert_eq!(result.len(), 1);
    assert_eq!(result[0]["key"], 6);
    assert!(number(&result[0]["dy"])? > 0.999);
    row["source_end"] = json!(34);
    assert!(observations(&row, &source, &[pose; 7], fetch).is_err());
    Ok(())
}
#[test]
fn human_review_keeps_shaft_direction_distinct_from_head() -> Result<()> {
    let rays = json!({"a":[{"key":0},{"key":1},{"key":3}],"b":[{"key":0}]});
    let mark = json!({"key":1,"grip":[150,90],"shaft":[90,170],"head":[98,174],"confidence":0.7});
    let count = BTreeMap::from([("a".into(), 4), ("b".into(), 6)]);
    let out = apply_review(
        &rays,
        &json!({"reject":{"a":[0],"b":"all"},"marks":{"a":[mark]}}),
        &count,
    )?;
    assert_eq!(out["b"], json!([]));
    let a = &out["a"][0];
    assert_eq!(a["key"], 1);
    assert_eq!(out["a"][1]["key"], 3);
    assert_eq!(a["source"], "manual");
    assert_eq!(out["a"][1]["source"], "detector");
    assert_eq!([number(&a["dx"])?, number(&a["dy"])?], [-0.6, 0.8]);
    assert_eq!([number(&a["head_x"])?, number(&a["head_y"])?], [98., 174.]);
    assert_eq!(rays["a"][1], json!({"key":1}));
    for (k, v) in [
        ("key", json!(-1)),
        ("key", json!(4)),
        ("head", json!([152, 87])),
        ("shaft", json!([150, 90])),
        ("confidence", json!(1.1)),
        ("grip", json!([null, 5])),
    ] {
        let mut bad = mark.clone();
        bad[k] = v;
        assert!(apply_review(&rays, &json!({"marks":{"a":[bad]}}), &count).is_err());
    }
    assert!(apply_review(&rays, &json!({"reject":{"a":[2]}}), &count).is_err());
    Ok(())
}
#[test]
#[ignore = "private source clips and sparse shaft evidence"]
fn archived_sparse_directions() -> Result<()> {
    let (root, labels) = pose::archive()?;
    let folder = labels.parent().unwrap().join("dimple-clubs-1218/lines");
    let ids = BTreeSet::from(["H069", "H005", "H064", "G0995"]);
    let actual = measure(&root, &ids, None)?;
    let raw = read(&folder.join("raw.json"))?;
    let counts = read_csv(&root.join("delivery/Motion/shortlist.csv"))?
        .into_iter()
        .map(|r| Ok((text(&r["id"])?.to_owned(), index(&r["frames"])?)))
        .collect::<Result<BTreeMap<_, _>>>()?;
    let reviewed = apply_review(&raw, &read(&folder.join("review.json"))?, &counts)?;
    let n: usize = reviewed
        .as_object()
        .unwrap()
        .values()
        .map(|v| v.as_array().unwrap().len())
        .sum();
    let (mut total, mut found, mut common) = (0, 0, 0);
    let mut errors = vec![];
    for id in ids {
        let orig = list(&raw[id])?;
        let new = list(&actual[id])?;
        eprintln!(
            "{id} expected {:?} captured {:?}",
            orig.iter().map(|v| &v["key"]).collect::<Vec<_>>(),
            new.iter().map(|v| &v["key"]).collect::<Vec<_>>()
        );
        total += orig.len();
        found += new.len();
        for v in new {
            if let Some(w) = orig.iter().find(|r| r["key"] == v["key"]) {
                common += 1;
                let dir =
                    |p: &Value| -> Result<P> { Ok(P::new(number(&p["dx"])?, number(&p["dy"])?)) };
                errors.push(dir(v)?.angle_to(dir(w)?).abs().to_degrees());
            }
        }
    }
    let median = percentile(errors, 0.5)?;
    eprintln!("142 reviewed clips, {n} retained rays. Four raw clips, {total} historical detections, {found} Rust, {common} shared, median angular delta {median}°.");
    assert!(common * 2 > total && common * 2 > found && median < 2.);
    Ok(())
}

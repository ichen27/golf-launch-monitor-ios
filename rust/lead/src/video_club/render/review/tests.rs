use super::*;
fn sample() -> Result<Data> {
    let joints = vec![rig::positions(V::Y * 0.94, &[M::IDENTITY; 21]); 10];
    let shaft = vec![V::new(0., 0.75_f64.sqrt(), -0.5); 10];
    let head = (0..10)
        .map(|i| V::new(-1.25 + 2.5 * i as f64 / 9., 0.26, 0.7))
        .collect::<Vec<_>>();
    let club = head
        .iter()
        .zip(&shaft)
        .map(|(&h, &s)| [h + 0.93 * s, h + 0.83 * s, h + 0.01 * s, h])
        .collect();
    let capture = json!({"keys":[0,1,2,3,4,5,6,7,8,9],"views":{
        "front":{"eye":[0,1,8],"aim":[0,1,0],"span":3.6},
        "line":{"eye":[-8,1,0],"aim":[0,1,0],"span":3.6},
        "angle":{"eye":[-6.,2.,5.],"aim":[0,1,0],"span":3.6}
    }});
    let guide = measures(&joints, &shaft, &head, 0, 6)?;
    Ok(Data {
        capture,
        events: std::array::from_fn(|i| i),
        fps: 30.,
        joints,
        club,
        guide,
    })
}
#[test]
fn holds_preserve_dense_samples_and_display_units() -> Result<()> {
    let events = [0, 8, 20, 31, 39, 46, 53, 60, 79, 120];
    let keys: Vec<_> = (0..=120)
        .filter(|i| i % 4 == 0 || (31..78).contains(i) || events.contains(i))
        .collect();
    let plan = playback(&keys, events, 240.)?;
    assert_eq!(plan.iter().map(|p| p.0).collect::<Vec<_>>(), keys);
    assert_eq!(
        plan.iter().filter(|p| p.1 > 2).copied().collect::<Vec<_>>(),
        [(0, 45), (31, 57), (53, 84), (120, 60)]
    );
    let omit = |k| keys.iter().copied().filter(|&x| x != k).collect::<Vec<_>>();
    assert!(playback(&omit(54), events, 240.)
        .unwrap_err()
        .contains("impact"));
    assert!(playback(&omit(79), events, 240.)
        .unwrap_err()
        .contains("ten positions"));
    for (name, v, label) in [
        ("plane_cm", -0.001, "0.0 cm"),
        ("plane_cm", 1.27, "+1.3 cm"),
        ("shift_cm", -1.27, "−1.3 cm"),
        ("shoulders_deg", 90., "+90.0°"),
        ("lead_deg", 5.8, "5.8°"),
    ] {
        assert_eq!(display(name, v), label)
    }
    Ok(())
}
#[test]
fn reference_ground_angle_and_head_trace_stop_at_present_key() -> Result<()> {
    let mut d = sample()?;
    let [base, top] = plane(&d.guide);
    assert!(base.y.abs() < 1e-12);
    for v in [base, top, top + V::X * 0.6] {
        assert!(
            (v - V::from_array(d.guide.origin))
                .dot(V::from_array(d.guide.normal))
                .abs()
                < 1e-10
        )
    }
    let project = |p| stage::project(p, &d.capture["views"]["line"], 800.);
    let delta = project(base)? - project(top)?;
    assert!((delta.y.atan2(delta.x).to_degrees() - 60.).abs() < 1e-10);
    let blank = Frame::blank([SIZE, SIZE], [0; 3]);
    let mut left = blank.clone();
    d.graphics(&mut left, "front", 3)?;
    let pixel = |k: usize| -> Result<Rgb> {
        let p = stage::project(d.club[k][3], &d.capture["views"]["front"], 800.)?.round();
        Ok(left.pixels[p.y as usize * SIZE + p.x as usize])
    };
    assert!(pixel(3)?[1] > 205 && pixel(1)?[1] > 150);
    assert_eq!(pixel(8)?, [0; 3]);
    for v in &mut d.club[4..] {
        v[3].x += 1.
    }
    let mut right = blank;
    d.graphics(&mut right, "front", 3)?;
    assert_eq!(left.pixels, right.pixels);
    Ok(())
}
#[test]
fn fallback_font_and_source_plates_are_independent() -> Result<()> {
    let mut f = Frame::blank([300, 60], [0; 3]);
    Labels(None).write(&mut f, (6, 30), "Plane", (37, false, WHITE), Left);
    assert!(f
        .pixels
        .iter()
        .enumerate()
        .any(|(i, p)| p[0] != 0 && i % 300 > 46));
    let d = sample()?;
    let tmp = tempfile::tempdir().map_err(error)?;
    let dir = tmp.path();
    for (name, r) in [("angle", 23), ("line", 61)] {
        fs::create_dir(dir.join(name)).map_err(error)?;
        pair::png(
            &dir.join(format!("{name}/0003.png")),
            &Frame::blank([SIZE, SIZE], [r, 0, 0]),
        )?;
    }
    let path = dir.join("still.png");
    let render = |p: &Path| d.render(dir, p, ["angle", "line"], Some(3));
    render(&path)?;
    let out = Frame::read(&path)?;
    assert_eq!(out.size(), FRAME);
    for (i, r) in [23, 61].into_iter().enumerate() {
        assert_eq!(
            out.pixels[FRAME[0] * (HEADER + 20) + SIZE * (i + 1) - 25],
            [r, 0, 0]
        )
    }
    let src = Frame::read(&dir.join("angle/0003.png"))?;
    assert!(src.pixels.iter().all(|p| *p == [23, 0, 0]));
    assert!(d
        .render(dir, &path, ["angle", "angle"], Some(3))
        .unwrap_err()
        .contains("distinct"));
    assert!(render(&dir.join("line/0003.png"))
        .unwrap_err()
        .contains("source frame"));
    let mut mismatch = json!({"fps":30,"views":d.capture["views"]});
    mismatch["views"]["line"]["span"] = json!(4.1);
    save_json(&dir.join("complete.json"), &mismatch)?;
    assert!(render(&path).unwrap_err().contains("mismatch"));
    Ok(())
}
#[test]
#[ignore = "private 593-key swing study with calibrated RTX plates"]
fn archived_review() -> Result<()> {
    let root = rig::pose::archive()?.0;
    let folder = root.with_file_name("swing-axis-20261218").join("Study");
    let src = root
        .ancestors()
        .nth(3)
        .ok_or("archive")?
        .join("tmp/dimple-axis-1218/gpu/warm");
    let out = tempfile::tempdir().map_err(error)?;
    let d = Data::load(&folder)?;
    let report = read(&folder.join("inspection.json"))?;
    let mut worst = 0_f64;
    for (k, name) in [(251, "top"), (324, "impact")] {
        for (_, metric, _) in METRICS {
            let value = number(&report["planes_and_pose"][name][metric])?;
            worst = worst.max((d.guide.series[metric][k] - value).abs());
        }
        let path = out.path().join(format!("{name}.png"));
        d.render(&src, &path, ["angle", "line"], Some(k))?;
        assert_eq!(Frame::read(&path)?.size(), FRAME)
    }
    eprintln!("worst archived analysis difference {worst}");
    assert!(worst < 0.0001);
    let keys: Vec<usize> = parse(&d.capture["keys"])?;
    let plan = playback(&keys, d.events, d.fps)?;
    eprintln!(
        "{} plates per view, {} review frames",
        plan.len(),
        plan.iter().map(|p| p.1).sum::<usize>()
    );
    Ok(())
}

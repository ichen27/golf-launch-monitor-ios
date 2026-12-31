use super::*;

fn swing() -> Vec<Patch> {
    let mut frames = vec![vec![62; WIDTH * WIDTH]; 48];
    for p in &mut frames[..31] {
        for y in 171..182 {
            p[y * WIDTH + 159..y * WIDTH + 170].fill(224);
        }
    }
    for index in [10, 30] {
        for h in 0..130 {
            let x = 145 - (0.45 * h as f64) as usize;
            let p = (176 - h) * WIDTH + x;
            frames[index][p - 1..p + 2].fill(240);
        }
    }
    frames
}
#[test]
fn line_requires_departure_and_the_marker_only_scores() -> Result<()> {
    let s = swing();
    let a = assess(&s, 31)?;
    assert_eq!(a["shaft_early"], true);
    assert_eq!(a["early"], false);
    assert_eq!(a["timely"], true);
    assert_eq!(a["stable"], true);
    assert_eq!(a["frame"], 30);
    let b = assess(&s, 38)?;
    assert_eq!(b["timely"], false);
    assert_eq!(b["frame"], 30);
    assert_eq!(b["slope"], a["slope"]);
    assert!(assess(&s[..5], 3).is_err());
    assert!(assess(&s, 47).is_err());
    Ok(())
}
#[test]
fn unstable_occlusions_and_static_edges() -> Result<()> {
    let mut s = swing();
    for (i, p) in s[10..14].iter_mut().enumerate() {
        for y in 168..185 {
            p[y * WIDTH + 155..y * WIDTH + 174].fill(if i == 1 { 40 } else { 10 });
        }
    }
    let r = assess(&s, 31)?;
    assert_eq!(r["initial_early"], true);
    assert_eq!(r["early"], false);
    assert_eq!(r["timely"], true);
    let mut s = swing();
    for p in &mut s[32..] {
        for y in 171..182 {
            p[y * WIDTH + 159..y * WIDTH + 170].fill(224);
        }
    }
    assert_eq!(assess(&s, 31)?["missing"], true);
    let mut s = swing();
    s[10] = s[9].clone();
    s[30] = s[29].clone();
    for f in &mut s {
        for row in f.as_chunks_mut::<WIDTH>().0 {
            row[120..123].fill(250)
        }
    }
    assert_eq!(assess(&s, 31)?["missing"], true);
    Ok(())
}
#[test]
fn missing_is_counted() -> Result<()> {
    let mut s = swing();
    let a = assess(&s, 31)?;
    for f in &mut s {
        f.fill(0)
    }
    let mut rows = [a, assess(&s, 31)?];
    for row in &mut rows {
        row["source"] = json!("video");
        row["club"] = json!("iron");
    }
    let summary = summarize(&rows);
    assert_eq!(summary["all"]["missing"], 1);
    assert_eq!(summary["club"]["iron"]["n"], 2);
    assert_eq!(summary["source"]["video"]["timely"], 1);
    Ok(())
}

#[test]
fn independent_of_yardage_and_reject_repeated_or_invalid_events() -> Result<()> {
    let t = tempfile::tempdir().map_err(error)?;
    let root = t.path();
    let marks = root.join("starter.csv");
    let read = |file: &str, y: &str, context: &str, repeat: bool| {
        let gallery = "shot_id,event_id,golfer,starter_set,view,file,club,reference_carry_yd";
        let starter="shot_id,event_id,source,starter_set,view,group_id,portrait_width,portrait_height,ball_x_px,ball_y_px,clip_impact_frame,clip_frames";
        let common = "C1,E1,group,True,down_the_line";
        let write = |p: &Path, header: &str, row: String| {
            let extra = if repeat {
                format!("{}\n", row.replace("C1", "C2"))
            } else {
                String::new()
            };
            fs::write(p, format!("\u{feff}{header}\n{row}\n{extra}")).map_err(error)
        };
        write(
            &root.join("Clips.csv"),
            gallery,
            format!("{common},{file},wedge,{context}"),
        )?;
        write(&marks, starter, format!("{common},A,320,640,164,{y},31,48"))?;
        clips(root, &marks)
    };
    let a = read("Wedge/C1.mp4", "176", "142", false)?;
    assert_eq!(a[0].source, "A");
    assert_eq!(a, read("Wedge/C1.mp4", "176", "unavailable", false)?);
    assert!(read("C1.mp4", "176", "142", true)
        .unwrap_err()
        .contains("event"));
    assert!(read("../C1.mp4", "176", "142", false)
        .unwrap_err()
        .contains("path"));
    assert!(read("C1.mp4", "nan", "142", false)
        .unwrap_err()
        .contains("geometry"));
    Ok(())
}
#[test]
#[ignore = "private starter clips beside LEAD_VIDEO_ROOT"]
fn archived_starter() -> Result<()> {
    let (p, _) = rig::pose::archive()?;
    let report = audit(
        &p.with_file_name("Swings-by-Club"),
        &p.with_file_name("Range-Swings").join("starter.csv"),
    )?;
    let v = &report["summary"];
    eprintln!("starter {:?}, 7i {:?}", v["all"], v["club"]["7-iron"]);
    assert_eq!(
        v["all"],
        json!({"n":106,"shaft_only":19,"shaft_early":106,"initial":75,"initial_early":32,"timely":87,"early":6,"missing":16,"stable":86})
    );
    assert_eq!(v["source"].as_object().unwrap().len(), 3);
    assert_eq!(v["club"].as_object().unwrap().len(), 18);
    assert_eq!(v["club"]["7-iron"]["timely"], 10);
    assert_eq!(v["club"]["7-iron"]["n"], 10);
    Ok(())
}

use super::*;
fn hold(run: &mut Vec<usize>, rng: &mut Rng, k: usize, lo: usize, hi: usize) {
    run.extend(std::iter::repeat_n(k, lo + rng.index(hi + 1 - lo)))
}
fn action(row: &Value, event: &Value, rng: &mut Rng) -> Result<(Vec<Value>, Value)> {
    let mut motion = Author::new(row, event)?;
    let rest = motion.swing.pose(0.);
    let hit = row["kind"] == "strike";
    if !hit {
        motion.swing.disable_recoil()
    }
    let phase = range(rng, -0.48, 0.48);
    let sign = [-1., 1.][rng.index(2)];
    // Draw all candidate offsets in a fixed order, including unused ones.
    let practice = V::new(0., sign * range(rng, 0.125, 0.20), 0.035);
    let whiff = V::new(
        0.,
        sign * range(rng, 0.005, 0.035),
        range(rng, 0.105, 0.145),
    );
    let offset = match text(&row["kind"])? {
        "strike" => V::ZERO,
        "practice" => practice,
        "whiff" => whiff,
        _ => return Err("unknown action".into()),
    };
    let mut frames = vec![];
    let mut ticks = vec![];
    let removed = motion.frame(rest, V::new(-8., 0., 2.), true)?;
    for p in [
        V::new(-9., 0., 1.),
        rest.ball + V::Z * 0.16,
        rest.ball + V::Z * 0.077,
        rest.ball + V::Z * 0.031,
    ] {
        let mut frame = removed.clone();
        frame["ball"] = json!(p.to_array());
        frames.push(frame)
    }
    frames.push(removed);
    hold(&mut ticks, rng, 0, 22, 62);
    for k in 1..=3 {
        hold(&mut ticks, rng, k, 1, 4)
    }
    let settled = ticks.len();
    hold(&mut ticks, rng, 4, 40, 78);
    let gap = range(rng, 0.009, 0.041);
    let sway = range(rng, -0.044, 0.044);
    for xyz in [
        [-0.42, sway, 0.07],
        [-0.22, sway, 0.044],
        [-0.096, sway, 0.026],
        [-0.04, sway, 0.01],
        [-gap, 0., 0.005],
        [-gap - 0.025, -sway, 0.022],
    ] {
        frames.push(motion.frame(rest, V::from_array(xyz), true)?);
    }
    for k in 5..=8 {
        hold(&mut ticks, rng, k, 2, 6)
    }
    for _ in 0..1 + rng.index(3) {
        hold(&mut ticks, rng, 9, 5, 30);
        hold(&mut ticks, rng, 10, 3, 13);
    }
    for k in (5..=9).rev() {
        hold(&mut ticks, rng, k, 2, 5)
    }
    hold(&mut ticks, rng, 4, 54, 164);
    let contact = ticks.len() as f64 + 7. + phase;
    for tick in -7..=8 {
        let mut pose = motion.swing.pose((f64::from(tick) - phase) / HZ);
        if !hit {
            pose.ball = rest.ball;
            pose.turn = rest.turn
        }
        ticks.push(frames.len());
        frames.push(motion.frame(pose, offset, true)?)
    }
    hold(&mut ticks, rng, if hit { 0 } else { 4 }, 59, 124);
    if !hit {
        for k in (1..=3).rev() {
            hold(&mut ticks, rng, k, 1, 4)
        }
    }
    hold(&mut ticks, rng, 0, 18, 51);
    // The first pose establishes clearance, so move the seated ball into
    // slot zero, remapping both poses in the opaque playback dictionary.
    frames.swap(0, 4);
    for k in &mut ticks {
        *k = match *k {
            0 => 4,
            4 => 0,
            x => x,
        }
    }
    let mut truth = row.clone();
    truth["frame"] = json!(contact);
    truth["settled"] = json!(settled);
    truth["frames"] = json!(ticks.len());
    truth["ticks"] = json!(ticks);
    truth["delivery_sha256"] = json!(delivery_key(event)?);
    Ok((frames, truth))
}

pub fn author_pair(rows: &[Value], events: &[Value]) -> Result<(Vec<Value>, Vec<Value>)> {
    if rows.len() != 2
        || events.len() != 2
        || rows[0]["family"] != rows[1]["family"]
        || rows[0]["split"] != rows[1]["split"]
        || rows[0]["club"] != rows[1]["club"]
    {
        return Err("expected a shared camera pair".into());
    }
    let seed = rows[0]["seed"].as_u64().ok_or("invalid seed")?;
    let mut rng = Rng::new(seed.checked_add(711).ok_or("seed overflow")?);
    let cameras = rig(seed);
    let light = range(&mut rng, 0.60, 1.35);
    let mut shots = vec![];
    let mut records = vec![];
    for (r, e) in rows.iter().zip(events) {
        let (frames, mut record) = action(r, e, &mut rng)?;
        let color = ["white", "white", "yellow", "orange"][rng.index(4)];
        record["ball"] = json!(color);
        shots.push(json!({"id":r["id"],"tee_mm":r["teeMM"],"cameras":cameras,"light":light,"ball":color,"frames":frames}));
        records.push(record);
    }
    Ok((shots, records))
}
pub fn generate_chronological(out: &Path) -> Result<()> {
    let labels: Vec<String> = serde_json::from_value(engine(None)?)?;
    let salt = salt()?;
    let rows = stream::schedule(&labels, &salt)?;
    save(out, "keys/salt.json", &json!(salt))?;
    write_design(out, &rows, true)?;
    let mut deliveries = BTreeSet::new();
    for (c, club) in labels.iter().enumerate() {
        let mut group: Vec<_> = rows
            .iter()
            .filter(|r| r["club"] == *club)
            .cloned()
            .collect();
        group.sort_by_key(|r| r["family"].to_string());
        let events = engine(Some(&group))?;
        let mut panel = vec![];
        for (pair, events) in group
            .as_chunks::<2>()
            .0
            .iter()
            .zip(list(&events)?.as_chunks::<2>().0)
        {
            let (shots, records) = author_pair(pair, events)?;
            for r in &records {
                if !deliveries.insert(text(&r["delivery_sha256"])?.to_owned()) {
                    return Err("repeated delivery".into());
                }
            }
            panel.extend(shots);
            let family = text(&pair[0]["family"])?;
            let split = text(&pair[0]["split"])?;
            save(out, &format!("keys/{split}/{family}.json"), &json!(records))?;
        }
        let plan = base_plan(club, 81_000_000 + c, &panel[0]["cameras"]["trail"])?;
        save(
            out,
            &format!("plans/club{c:02}.json"),
            &json!({"plan":plan,"shots":panel}),
        )?
    }
    Ok(())
}

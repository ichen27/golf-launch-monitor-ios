use super::*;
use crate::spin_evidence::replay;
use std::collections::BTreeSet;

pub type Errors = [f64; 10];
pub(super) fn round(v: f64, places: i32) -> f64 {
    let scale = 10_f64.powi(places);
    (v * scale).round_ties_even() / scale
}
pub fn errors(t: &Value, r: &Value) -> Result<Errors> {
    let a = &r["launch"];
    let c = &r["club"];
    let o = &r["orientation"];
    let s = &r["spin"];
    let actual = [
        &a["mph"],
        &a["elevation"],
        &a["direction"],
        &c["speed"],
        &c["path"],
        &c["attack"],
        &o[0],
        &o[1],
        &s["rpm"],
        &s["axisDegrees"],
    ];
    let [speed, loft, direction, spin, axis]: [f64; 5] =
        serde_json::from_value(t["shot"].clone()).map_err(err)?;
    let path = num(&t["path"])?;
    let expected = [
        speed,
        loft,
        direction,
        num(&t["speed"])?,
        path,
        num(&t["attack"])?,
        num(&t["loft"])?,
        num(&t["face"])? - path,
        spin,
        axis,
    ];
    let mut out = [f64::NAN; 10];
    for i in 0..10 {
        if !actual[i].is_null() {
            let d = num(actual[i])? - expected[i];
            out[i] = if i == 9 {
                (d + 180.).rem_euclid(360.) - 180.
            } else {
                d
            }
            .abs();
        }
    }
    Ok(out)
}
pub(super) fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (n, sum) = values
        .filter(|v| v.is_finite())
        .fold((0, 0.), |(n, s), v| (n + 1, s + v));
    (n != 0).then(|| round(sum / n as f64, 3))
}
pub(super) fn mae<const N: usize>(rows: &[[f64; N]]) -> [Option<f64>; N] {
    from_fn(|i| mean(rows.iter().map(|r| r[i])))
}
pub(super) fn matched<const N: usize>(
    base: &[[f64; N]],
    candidate: &[[f64; N]],
) -> ([usize; N], [Option<f64>; N], [Option<f64>; N]) {
    let pairs = |j: usize| {
        base.iter()
            .zip(candidate)
            .map(move |(a, b)| (a[j], b[j]))
            .filter(|(a, b)| a.is_finite() && b.is_finite())
    };
    (
        from_fn(|i| pairs(i).count()),
        from_fn(|i| mean(pairs(i).map(|p| p.0))),
        from_fn(|i| mean(pairs(i).map(|p| p.1))),
    )
}
pub(super) fn passes(e: &Errors) -> bool {
    e[0] <= 3. && e[1] <= 1.5 && e[2] <= 1.5
}
fn joint(e: &Errors) -> bool {
    passes(e) && e[3].is_finite()
}
pub fn lateral_mm(cue: &Value, azimuth: f64) -> Option<f64> {
    let width = azimuth.to_radians().cos();
    let c: [f64; 4] = serde_json::from_value(cue.clone()).ok()?;
    (width.is_finite() && width >= 0.4).then(|| -(c[0] + c[2]) / (2. * width))
}
fn lateral(rows: &[&Value], view: &str) -> Result<Value> {
    let zone = |v: f64| {
        if v < -5. {
            -1
        } else if v > 5. {
            1
        } else {
            0
        }
    };
    let mut delta = vec![];
    let mut correct = 0;
    let azimuth = mount(view)?[1];
    for r in rows {
        if let Some(estimate) = lateral_mm(&r["views"][view]["motion"], azimuth) {
            let side = num(&r["truth"]["side"])?;
            correct += usize::from(zone(estimate) == zone(side));
            delta.push([(estimate - side).abs(), side.abs()]);
        }
    }
    let [error, center] = mae(&delta);
    Ok(
        json!({"n":delta.len(),"mae_mm":error,"center_mae_same_mm":center,"within_5mm":delta.iter().filter(|r|r[0]<=5.).count(),"correct_zone":correct}),
    )
}
pub(super) fn pose(rows: &[&Value], view: &str) -> Result<Value> {
    let mut delta = vec![];
    let mut center = vec![];
    for row in rows {
        let p = &row["views"][view]["pose_mm"];
        if p.is_null() {
            continue;
        }
        let [x, y]: [f64; 2] = serde_json::from_value(p.clone()).map_err(err)?;
        let side = num(&row["truth"]["side"])?;
        let height = num(&row["truth"]["height"])?;
        delta.push([(x - side).abs(), (y - height).abs()]);
        center.push([side.abs(), height.abs()]);
    }
    let count = |rows: &[[f64; 2]]| rows.iter().filter(|[a, b]| *a <= 5. && *b <= 5.).count();
    Ok(
        json!({"n":delta.len(),"mae_mm":mae(&delta),"center_mae_same_mm":mae(&center),"within_5mm_both":count(&delta),"center_within_5mm_same":count(&center)}),
    )
}
fn correction(rows: &[&Value], view: &str) -> Result<Value> {
    let mut base = vec![];
    let mut truth = vec![];
    let mut cues = vec![];
    let mut groups = std::collections::BTreeMap::<String, Vec<usize>>::new();
    for (i, r) in rows.iter().enumerate() {
        let t = &r["truth"];
        let p = &r["views"][view];
        groups
            .entry(t["club"].as_str().ok_or("missing club")?.to_owned())
            .or_default()
            .push(i);
        let spin = &p["spin"];
        base.push([
            0.,
            0.,
            spin["rpm"].as_f64().unwrap_or(f64::NAN),
            spin["axisDegrees"].as_f64().unwrap_or(f64::NAN),
        ]);
        truth.push([
            num(&t["side"])?,
            num(&t["height"])?,
            num(&t["shot"][3])?,
            num(&t["shot"][4])?,
        ]);
        cues.push(if p["motion"].is_null() {
            [f64::NAN; 4]
        } else {
            serde_json::from_value(p["motion"].clone()).map_err(err)?
        });
    }
    let mut folds = vec![];
    for ids in groups.values() {
        let mut start = 0;
        for k in 0..4 {
            let end = start + ids.len() / 4 + usize::from(k < ids.len() % 4);
            folds.push((
                [&ids[..start], &ids[end..]].concat(),
                ids[start..end].to_vec(),
            ));
            start = end;
        }
    }
    let (fit, mask) = replay::adjust(&base, &truth, &cues, &folds)?;
    let used = from_fn::<_, 4, _>(|i| mask.iter().filter(|r| r[i]).count());
    let errors = |values: &[replay::Row]| {
        truth
            .iter()
            .zip(values)
            .map(|(&t, &v)| replay::residual(t, v).map(f64::abs))
            .collect::<Vec<_>>()
    };
    let prior = errors(&base);
    let revised = errors(&fit);
    let within =
        [&prior, &revised].map(|e| e.iter().filter(|row| row[0] <= 5. && row[1] <= 5.).count());
    Ok(
        json!({"adjusted":used,"baseline":mae(&prior),"motion":mae(&revised),"within_5mm_both":within}),
    )
}
pub(super) fn panel(rows: &[&Value], view: &str, base: &[Errors]) -> Result<Value> {
    let readings = rows.iter().map(|r| &r["views"][view]).collect::<Vec<_>>();
    let delta = rows
        .iter()
        .zip(&readings)
        .map(|(r, p)| errors(&r["truth"], p))
        .collect::<Result<Vec<_>>>()?;
    let count = |predicate: fn(&Errors) -> bool| delta.iter().filter(|e| predicate(e)).count();
    let (shared, a, b) = matched(base, &delta);
    let (mut gained, mut lost) = (0, 0);
    for (r, c) in base.iter().zip(&delta) {
        gained += usize::from(joint(c) && !joint(r));
        lost += usize::from(joint(r) && !joint(c));
    }
    Ok(
        json!({"strikes":rows.len(),"lateral":lateral(rows,view)?,"pose":pose(rows,view)?,
        "launch":count(|e|e[0].is_finite()),"pass_launch":count(passes),"delivery":count(|e|e[3].is_finite()),"pass_with_delivery":count(joint),
        "orientation":count(|e|e[6].is_finite()),"rotation":readings.iter().filter(|r|r.get("rotation").is_some()).count(),
        "motion":readings.iter().filter(|r|!r["motion"].is_null()).count(),"spin":count(|e|e[8].is_finite()),
        "optical":readings.iter().filter(|r|r["spin"]["source"]=="optical").count(),"pass_spin":count(|e|e[8]<100.&&e[9]<1.),
        "mae":mae(&delta),"gained_joint":gained,"lost_joint":lost,"matched_vs_range":{"n":shared,"range_mae":a,"view_mae":b}}),
    )
}
fn angles(repeat: bool) -> &'static [&'static str] {
    if repeat {
        &REPEAT
    } else {
        &VIEWS
    }
}
pub fn score(rows: &[Value], repeat: bool) -> Result<Value> {
    let views = angles(repeat);
    if rows.len() != 52 {
        return Err("need 52 paired strikes and controls".into());
    }
    let mut strikes = vec![];
    let mut misses = vec![];
    for (i, row) in rows.iter().enumerate() {
        let t = &row["truth"];
        let v = row["views"].as_object().ok_or("missing views")?;
        if t["seed"] != 14261000 + i + if repeat { 52 } else { 0 } || v.len() != views.len() {
            return Err("wrong or incomplete panel".into());
        }
        for &name in views {
            let exposure = num(&v.get(name).ok_or("missing placement")?["exposure"])?;
            if (exposure > 0.001)
                != (t["dim"].as_bool().ok_or("no lighting")? ^ (name == "shutter"))
            {
                return Err("mismatched shutter control".into());
            }
        }
        if t["miss"].as_bool().ok_or("missing miss flag")? {
            misses.push(row);
        } else {
            strikes.push(row);
        }
    }
    let mut panels = json!({});
    let mut exposure = json!({});
    for group in ["all", "driver", "iron", "bright", "dim"] {
        let subset = strikes
            .iter()
            .copied()
            .filter(|r| match group {
                "driver" => r["truth"]["club"] == "Driver",
                "iron" => r["truth"]["club"] == "7i",
                "bright" => r["truth"]["dim"] == false,
                "dim" => r["truth"]["dim"] == true,
                _ => true,
            })
            .collect::<Vec<_>>();
        let base = subset
            .iter()
            .map(|r| errors(&r["truth"], &r["views"]["range"]))
            .collect::<Result<Vec<_>>>()?;
        for &name in views {
            panels[group][name] = panel(&subset, name, &base)?;
        }
        let (mut short, mut long, mut only_short, mut only_long) = (0, 0, 0, 0);
        for row in subset {
            let (mut a, mut b) = (&row["views"]["range"], &row["views"]["shutter"]);
            if num(&a["exposure"])? > num(&b["exposure"])? {
                std::mem::swap(&mut a, &mut b);
            }
            let (x, y) = (a.get("club").is_some(), b.get("club").is_some());
            short += usize::from(x);
            long += usize::from(y);
            only_short += usize::from(x && !y);
            only_long += usize::from(!x && y);
        }
        exposure[group] =
            json!({"short":short,"long":long,"only_short":only_short,"only_long":only_long});
    }
    let (mut mounts, mut launches, mut corrections) = (json!({}), json!({}), json!({}));
    for &name in views {
        mounts[name] = json!(mount(name)?);
        launches[name] = json!(misses
            .iter()
            .filter(|r| r["views"][name].get("launch").is_some())
            .count());
        corrections[name] = correction(&strikes, name)?;
    }
    Ok(
        json!({"views":mounts,"mae_columns":["ball_mph","elevation","direction","club_mph","path","attack","dynamic_loft","face_to_path","rpm","axis"],
        "panels":panels,"club_by_exposure":exposure,"whiffs":misses.len(),"false_launch":launches,
        "correction_columns":["lateral_mm","vertical_mm","rpm","axis"],"correction":corrections}),
    )
}

fn read(path: &Path) -> Result<Value> {
    serde_json::from_reader(fs::File::open(path).map_err(err)?).map_err(err)
}
pub fn collect(root: &Path, count: usize, repeat: bool) -> Result<Vec<Value>> {
    let views = angles(repeat);
    let start = if repeat { 52 } else { 0 };
    let expected = (start..start + count)
        .flat_map(|i| views.iter().map(move |v| format!("{i:04}-{v}.json")))
        .collect::<BTreeSet<_>>();
    for dir in ["answers", "predictions", "features"] {
        let mut entries = BTreeSet::new();
        for item in fs::read_dir(root.join(dir)).map_err(err)? {
            let name = item
                .map_err(err)?
                .file_name()
                .into_string()
                .map_err(|_| "invalid name")?;
            if name.ends_with(".json") {
                entries.insert(name);
            }
        }
        if entries != expected {
            return Err(format!("incomplete or extra views in {dir}"));
        }
    }
    let mut rows = vec![];
    for i in start..start + count {
        let (mut truth, mut panel) = (Value::Null, json!({}));
        for &name in views {
            let load = |dir: &str| read(&root.join(dir).join(format!("{i:04}-{name}.json")));
            let mut answer = load("answers")?;
            let mut reading = load("predictions")?;
            let features = load("features")?;
            let exposure = num(&answer["exposure"])?;
            if name == "shutter" {
                if (exposure > 0.001) == answer["dim"].as_bool().ok_or("missing lighting")? {
                    return Err("expected opposite exposure".into());
                }
                answer["exposure"] = truth["exposure"].clone();
            }
            if !truth.is_null() && answer != truth {
                return Err("cannot pair different swings".into());
            }
            truth = answer;
            if features.as_object().is_none_or(|v| {
                v.len() != 2 || !v.contains_key("motion") || !v.contains_key("pose_mm")
            }) {
                return Err("expected only two image features".into());
            }
            let obj = reading.as_object_mut().ok_or("invalid reading")?;
            obj.extend(features.as_object().unwrap().clone());
            obj.insert("exposure".to_owned(), json!(exposure));
            panel[name] = reading;
        }
        rows.push(json!({"truth":truth,"views":panel}));
    }
    Ok(rows)
}
pub fn run(args: &[String]) -> Result<()> {
    let (path, mut save, mut repeat) = (
        args.first()
            .ok_or("view-score SOURCE [--repeat] [--save-rows FILE]")?,
        None,
        false,
    );
    let mut flags = args[1..].iter();
    while let Some(key) = flags.next() {
        match key.as_str() {
            "--repeat" if !repeat => repeat = true,
            "--save-rows" if save.is_none() => {
                save = Some(flags.next().ok_or("missing rows path")?)
            }
            _ => return Err("invalid view-score argument".into()),
        }
    }
    let p = Path::new(path);
    let rows = if p.is_dir() {
        collect(p, 52, repeat)?
    } else {
        serde_json::from_value(read(p)?).map_err(err)?
    };
    let summary = score(&rows, repeat)?;
    if let Some(out) = save {
        serde_json::to_writer_pretty(fs::File::create_new(out).map_err(err)?, &rows)
            .map_err(err)?;
    }
    println!("{}", serde_json::to_string_pretty(&summary).map_err(err)?);
    Ok(())
}

pub fn camera_azimuth(config: &Value) -> Result<f64> {
    let [x, y]: [f64; 2] = serde_json::from_value(config["ball"].clone()).map_err(err)?;
    let focal = num(&config["focal"])?;
    let rotation: [[f64; 3]; 3] =
        serde_json::from_value(config["rotation"].clone()).map_err(err)?;
    if focal <= 0. {
        return Err("nonpositive focal length".into());
    }
    let ray = M::from_cols_array_2d(&rotation).transpose()
        * V::new((x - 479.5) / focal, (269.5 - y) / focal, 1.);
    Ok((-ray.y).atan2(ray.x).to_degrees())
}

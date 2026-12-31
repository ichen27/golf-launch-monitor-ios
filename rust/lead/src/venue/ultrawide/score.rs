//! Freeze native observations and solver outputs before attaching projected
//! targets. Both the baseline and the club-capable model count every no-read.
use super::super::flight_study::geometry;
use super::*;
use dimple_camera_ci::models;

pub fn play_status(fit: &Value) -> Result<&str> {
    let result = text(&fit["result"])?;
    if result == "resolved"
        && crate::spin_evidence::contrast::benchmark::native::launch(fit)?.is_none()
    {
        return Ok("outsidePlayLimits");
    }
    Ok(result)
}
pub fn replay(
    clips: &[&Entry],
    bridge: &Path,
    weights: &Path,
    solver: &Path,
    readout_ms: Option<f64>,
) -> Result<Vec<Value>> {
    let mut handler = Bridge::open(bridge, Some(weights))?;
    let mut predictions = Vec::new();
    for entry in clips {
        let c = &entry.clip;
        let camera = Camera::read(&c["camera"])?;
        let position = address(c)?;
        let readout = readout_ms
            .map(|v| v / 1000.)
            .unwrap_or(number(&c["readout_s"])?);
        let tracks = handler.measure(
            &entry.read()?,
            &ticks().map(|i| i as f64 / 240.),
            Some(rest(c)?),
            readout,
        )?;
        let tracks = list(&tracks)?;
        if !(1..=2).contains(&tracks.len()) {
            return Err("expected a ball track and optional club track".into());
        }
        let ball: Vec<[f64; 5]> = serde_json::from_value(tracks[0].clone())?;
        let mut setup = camera.mount(&entry.token, &ball)?;
        setup["rest"] = json!((camera.matrix * (position - camera.eye)).to_array());
        setup["diagnostics"] = json!(true);
        predictions.push(json!({"id":entry.token,"motion_split":split(c)?,"setup":setup,"sensor_readout_s":readout,"club_track":tracks.get(1)}));
    }
    handler.finish()?;
    if predictions.is_empty() {
        return Err("no clips to score".into());
    }
    let requests = predictions
        .iter()
        .map(|p| p["setup"].clone())
        .collect::<Vec<_>>();
    let outputs = geometry(solver, &requests)?;
    for (p, fit) in predictions.iter_mut().zip(outputs) {
        p["fit"] = fit;
    }
    Ok(predictions)
}
pub fn localize<const D: usize>(
    track: &Value,
    expected: &[[f64; D]],
    mask: &[bool; N],
    tolerance: f64,
    readout: f64,
) -> Result<Value> {
    if expected.len() != N || D < 2 {
        return Err("invalid projected track".into());
    }
    let rows: Vec<[f64; 5]> = serde_json::from_value(track.clone())?;
    let mut seen = BTreeSet::new();
    let mut errors = Vec::new();
    for &[t, x, y, _, _] in &rows {
        let frame = ((t - readout * ((y + 0.5) / 540. - 0.5)) * 240.).round_ties_even() + 12.;
        if !(0.0..N as f64).contains(&frame) || !seen.insert(frame as usize) {
            return Err("observation outside burst or duplicate frame".into());
        }
        let i = frame as usize;
        if mask[i] {
            errors.push((expected[i][0] - x).hypot(expected[i][1] - y));
        }
    }
    Ok(
        json!({"potential":mask.iter().filter(|&&v|v).count(),"count":rows.len(),"correct":errors.iter().filter(|&&e|e<=tolerance).count(),"pixels":errors}),
    )
}
pub fn compare(prediction: &Value, token: &str, c: &Value) -> Result<Value> {
    let fit = &prediction["fit"];
    if prediction["id"] != token || fit["id"] != token {
        return Err("prediction and clip ID differ".into());
    }
    let labels = targets(c)?;
    let readout = number(&prediction["sensor_readout_s"])?;
    let head = &prediction["club_track"];
    let status = play_status(fit)?;
    let mut row = json!({"id":token,"motion_split":split(c)?,"status":status,"stationary":c["stationary"],"sensor_readout_s":readout,
      "render_readout_s":c["readout_s"],"exposure_s":c["exposure_s"],"exposure_group":if number(&c["exposure_s"])?<=0.0005{"<=0.5 ms"}else{">0.5 ms"},
      "lie":if number(&c["tee_m"])? >0.{"teed"}else{"floor"},
      "ball":localize(&prediction["setup"]["observations"],&labels.ball,&labels.moving,2.,readout)?,
      "head":if head.is_null(){Value::Null}else{localize(head,&labels.club,&labels.approach,5.,readout)?}});
    for key in ["venue", "club", "light", "ball_color", "tee_m"] {
        row[key] = c[key].clone();
    }
    if c["stationary"] == false && status == "resolved" {
        let gt = &c["launch"];
        let errors = [
            number(&fit["mph"])? - number(&gt["speed_mph"])?,
            number(&fit["elevation"])? - number(&gt["elevation_deg"])?,
            (number(&fit["direction"])? - number(&gt["direction_deg"])? + 180.).rem_euclid(360.)
                - 180.,
        ];
        row["error"] = json!(errors);
        row["pass"] = json!(errors
            .into_iter()
            .zip([3., 1.5, 1.5])
            .all(|(e, t)| e.abs() <= t));
    }
    Ok(row)
}
pub(super) fn percentile(mut values: Vec<f64>, p: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f64::total_cmp);
    let x = (values.len() - 1) as f64 * p;
    let a = values[x.floor() as usize];
    let b = values[x.ceil() as usize];
    Some(a + (b - a) * x.fract())
}
pub fn summary(rows: &[&Value]) -> Result<Value> {
    let errors = rows
        .iter()
        .filter_map(|r| r.get("error"))
        .map(point)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let strikes = rows.iter().filter(|r| r["stationary"] == false).count();
    let status = |control: bool, key: &str| {
        rows.iter()
            .filter(|r| r["stationary"] == control && r["status"] == key)
            .count()
    };
    let mut result = json!({"attempts":strikes,"resolved":errors.len(),"no_read":strikes-errors.len(),
        "passed":rows.iter().filter(|r|r["stationary"]==false&&r["pass"]==true).count(),
        "controls":rows.len()-strikes,"false_reads":status(true,"resolved"),
        "rejected_launches":status(false,"outsidePlayLimits"),"rejected_controls":status(true,"outsidePlayLimits"),"mae":null,"bias":null,"p95":null});
    if !errors.is_empty() {
        result["mae"] =
            json!((errors.iter().map(|v| v.abs()).sum::<V>() / errors.len() as f64).to_array());
        result["bias"] =
            json!((errors.iter().copied().sum::<V>() / errors.len() as f64).to_array());
        result["p95"] =
            json!([0, 1, 2].map(|j| percentile(errors.iter().map(|v| v[j].abs()).collect(), 0.95)));
    }
    for key in ["ball", "head"] {
        let obs = rows
            .iter()
            .map(|r| &r[key])
            .filter(|v| !v.is_null())
            .collect::<Vec<_>>();
        if obs.is_empty() {
            continue;
        }
        let mut px = Vec::new();
        let (mut tracks, mut matches, mut points, mut correct, mut possible) =
            (0, 0, 0usize, 0usize, 0usize);
        for o in obs {
            for v in list(&o["pixels"])? {
                px.push(number(v)?);
            }
            let n = number(&o["count"])? as usize;
            let good = number(&o["correct"])? as usize;
            if n > 0 {
                tracks += 1;
            }
            if good >= 3 {
                matches += 1;
            }
            points += n;
            correct += good;
            possible += number(&o["potential"])? as usize;
        }
        result[key] = json!({"tracks":tracks,"at_least_three_matches":matches,"points":points,"correct":correct,"projected_in_frame":possible,
            "precision":(points>0).then(||correct as f64/points as f64),"recall":(possible>0).then(||correct as f64/possible as f64),
            "median_px":percentile(px.clone(),0.5),"p95_px":percentile(px,0.95)});
    }
    Ok(result)
}
fn stats(rows: &[Value]) -> Result<Value> {
    let mut output = json!({"all":summary(&rows.iter().collect::<Vec<_>>())?});
    for k in [
        "venue",
        "club",
        "light",
        "tee_m",
        "lie",
        "exposure_group",
        "ball_color",
        "motion_split",
    ] {
        let mut groups = BTreeMap::<String, Vec<&Value>>::new();
        for r in rows {
            let key = r[k]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| r[k].to_string());
            groups.entry(key).or_default().push(r);
        }
        for (value, events) in groups {
            output[k][value] = summary(&events)?;
        }
    }
    Ok(output)
}
pub fn run(args: &[String]) -> Result<()> {
    let [root, tool, weights, solver, output, flags @ ..] = args else {
        return Err("expected lead-temporal-score ROOT TOOL WEIGHTS SOLVER OUTPUT [--group dev|test | --home-challenge] [--baseline] [--assume-readout-ms MS]".into());
    };
    let mut it = flags.iter();
    let mut group = None;
    let mut baseline = false;
    let mut readout = None;
    while let Some(k) = it.next() {
        match k.as_str() {
            "--baseline" => baseline = true,
            "--assume-readout-ms" => {
                readout = Some(it.next().ok_or("missing readout")?.parse::<f64>()?)
            }
            "--group" if group.is_none() => {
                let key = it.next().ok_or("missing motion group")?.as_str();
                if !matches!(key, "dev" | "test") {
                    return Err("expected dev or test".into());
                }
                group = Some(key);
            }
            "--home-challenge" if group.is_none() => group = Some("Home"),
            _ => return Err("unsupported score option".into()),
        }
    }
    if readout.is_some_and(|v| !v.is_finite() || v.abs() > 1000. / 240.) {
        return Err("assumed readout must fit one frame at 240 Hz".into());
    }
    let group = group.unwrap_or("dev");
    let home = group == "Home";
    let [root, tool, weights, solver, output] =
        [root, tool, weights, solver, output].map(Path::new);
    let frozen = models::verify_model(
        weights,
        Some(if baseline {
            models::NATIVE
        } else {
            models::LEAD
        }),
    )?;
    let data = inventory(root, home)?;
    audit::check_entries(&data, false, home)?;
    let detector = digest(tool)?;
    if !baseline && (frozen["detector"] != detector || (!home && frozen["audit"] != data.receipt)) {
        return Err("training run, model, inventory or bridge mismatch".into());
    }
    let clips = data
        .entries
        .iter()
        .filter(|e| home || split(&e.clip).ok() == Some(group))
        .collect::<Vec<_>>();
    let plans = list(&data.receipt["plans"])?
        .iter()
        .map(text)
        .collect::<Result<Vec<_>>>()?;
    let mut receipt = models::provenance(&plans);
    receipt["group"] = json!(group);
    receipt["baseline"] = json!(baseline);
    receipt["assume_readout_ms"] = json!(readout);
    receipt["audit"] = data.receipt;
    receipt["solver"] = json!(digest(solver)?);
    receipt["detector"] = json!(detector);
    receipt["weights"] = json!(digest(weights)?);
    fs::create_dir(output)?;
    let predictions = replay(&clips, tool, weights, solver, readout)?;
    for (key, path) in [("solver", solver), ("detector", tool), ("weights", weights)] {
        if digest(path)? != receipt[key] {
            return Err("replay dependency changed".into());
        }
    }
    let path = output.join("predictions.json");
    write(&path, &json!(predictions))?;
    receipt["predictions"] = json!(digest(&path)?);
    write(&output.join("freeze.json"), &receipt)?;
    let events = predictions
        .iter()
        .zip(clips)
        .map(|(p, e)| compare(p, &e.token, &e.clip))
        .collect::<Result<Vec<_>>>()?;
    write(&output.join("events.json"), &json!(events))?;
    let output_score = stats(&events)?;
    write(&output.join("score.json"), &output_score)?;
    println!("{group} {}", output_score["all"]);
    Ok(())
}

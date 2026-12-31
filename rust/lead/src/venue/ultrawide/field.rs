//! Transfer diagnostic on already-marked Main-lens movies. Frozen event
//! markers and poses are shared across both models. This cannot certify
//! autonomous triggering, device calibration or Ultra Wide accuracy.
use super::super::flight_study::{
    field::{self, METRICS, TIMEBASE},
    geometry,
};
use super::*;
use dimple_camera_ci::models;
fn id(row: &Value) -> Result<i64> {
    row["id"].as_i64().ok_or_else(|| "missing event ID".into())
}

type Tracks = [Vec<[f64; 5]>; 2];
fn observe(
    frames: &mut [u8],
    mount: &Value,
    mut rest: [f64; 3],
    measure: impl FnOnce(&[u8], [f64; 3]) -> Result<Tracks>,
) -> Result<Tracks> {
    let reference = point(&mount["rest"])?;
    let target = point(&mount["forward"])?;
    if reference.z + 0.1 * target.z <= 0.001 || target.x * reference.z >= target.z * reference.x {
        return measure(frames, rest);
    }
    let (rows, tail) = frames.as_chunks_mut::<960>();
    if !tail.is_empty() {
        return Err("invalid sensor row width".into());
    }
    for row in rows {
        row.reverse();
    }
    rest[0] = 959. - rest[0];
    let mut tracks = measure(frames, rest)?;
    for row in tracks.iter_mut().flatten() {
        row[1] = 959. - row[1];
    }
    Ok(tracks)
}

pub fn predict(
    [events, baseline, movies, binary, weights, solver, output]: [&Path; 7],
    readout: f64,
) -> Result<()> {
    if !(0.0..=1000. / 240.).contains(&readout) || output.try_exists()? {
        return Err("expected a fresh output and within-frame readout".into());
    }
    models::verify_model(weights, Some(models::LEAD))?;
    let panel = field::roster(events)?;
    let prior = read(baseline)?;
    let mut selected = BTreeMap::new();
    for frame in list(&prior)? {
        // Historical fits were pairs. The Rust field export nests the fit.
        let (record, fit) = if let Some(pair) = frame.as_array() {
            let [row, fit] = pair.as_slice() else {
                return Err("invalid archived field pair".into());
            };
            (row, fit)
        } else {
            (frame, &frame["native"])
        };
        if record["view"] == "lead"
            && (fit.is_null() || selected.insert(id(record)?, (record, fit)).is_some())
        {
            return Err("ambiguous Lead geometry".into());
        }
    }
    let mut rows = Vec::new();
    let mut requests = Vec::new();
    let mut pending = Vec::new();
    let mut bridge = Bridge::open(binary, Some(weights))?;
    for entry in panel.iter().filter(|e| e["view"] == "lead") {
        let key = id(entry)?;
        let (r, fit) = selected.remove(&key).ok_or("missing Lead geometry")?;
        if entry
            .as_object()
            .ok_or("invalid event")?
            .iter()
            .any(|(k, v)| r.get(k) != Some(v))
        {
            return Err("replay uses a different field panel".into());
        }
        let path = movies.join(text(&entry["file"])?);
        if digest(&path.with_file_name("capture.json"))? != r["setup_sha256"] {
            return Err("camera setup changed".into());
        }
        let pts: Vec<i64> = serde_json::from_value(r["pts"].clone())?;
        let (mut frames, clock) = field::window(&path, number(&r["marker"])?, &pts, 12)?;
        if sha(&frames[10 * NPIXELS..]) != r["luma_sha256"] {
            return Err("source frames changed".into());
        }
        let index = rows.len();
        rows.push(json!({"id":key,"original":fit,"club":[],"temporal":{"result":"clockGap"}}));
        if clock
            .windows(2)
            .any(|p| ((p[1] - p[0]) as f64 - TIMEBASE / 240.).abs() > TIMEBASE / 480.)
        {
            continue;
        }
        let mut mount = json!({});
        for k in ["id", "height", "forward", "up", "focal", "rest"] {
            mount[k] = r["input"].get(k).ok_or("missing mount field")?.clone();
        }
        let f = number(&mount["focal"])?;
        let p = point(&mount["rest"])?;
        let rest = [
            MID.x + f * p.x / p.z,
            MID.y - f * p.y / p.z,
            0.04267 * f / p.z,
        ];
        let expected = if r["prior"].as_array().is_some_and(|p| !p.is_empty()) {
            [number(&r["prior"][0][0])?, number(&r["prior"][0][1])?]
        } else {
            [number(&entry["x"])?, number(&entry["y"])?]
        };
        if expected
            .into_iter()
            .zip(rest)
            .any(|(a, b)| !b.is_finite() || (a - b).abs() > 0.01 + 1e-5 * a.abs())
        {
            return Err("rest coordinate mismatch".into());
        }
        let times = clock
            .iter()
            .map(|&i| i as f64 / TIMEBASE)
            .collect::<Vec<_>>();
        let [ball, head] = observe(&mut frames, &mount, rest, |pixels, setup| {
            Ok(serde_json::from_value(bridge.measure(
                pixels,
                &times,
                Some(setup),
                readout / 1000.,
            )?)?)
        })?;
        rows[index]["club"] = json!(head);
        rows[index]["ball"] = json!(ball);
        rows[index]["setup"] = mount.clone();
        mount["observations"] = json!(ball);
        mount["diagnostics"] = json!(true);
        pending.push(index);
        requests.push(mount);
    }
    bridge.finish()?;
    if !selected.is_empty() || rows.is_empty() {
        return Err("incomplete Lead panel".into());
    }
    for (i, fit) in pending.into_iter().zip(geometry(solver, &requests)?) {
        if score::play_status(&fit)? == "resolved" {
            rows[i]["estimated_club_mph"] = json!(club::speed_mph(
                &rows[i]["club"],
                &rows[i]["setup"],
                fit["impact"].as_f64()
            ));
        } else {
            rows[i]["estimated_club_mph"] = Value::Null;
        }
        rows[i]["temporal"] = fit;
    }
    write(
        output,
        &json!({"readout_ms":readout,"panel":panel,"rows":rows,"weights":digest(weights)?,"detector":digest(binary)?,"solver":digest(solver)?,"baseline":digest(baseline)?}),
    )
}
fn metrics(rows: &[&Value], reference: &BTreeMap<i64, V>, method: &str) -> Result<Value> {
    let mut errors = Vec::new();
    let mut misses = BTreeMap::new();
    for row in rows {
        let fit = &row[method];
        let status = score::play_status(fit)?;
        if status != "resolved" {
            let issue = fit["issue"]
                .as_str()
                .filter(|v| !v.is_empty())
                .unwrap_or(status);
            *misses.entry(issue).or_insert(0usize) += 1;
            continue;
        }
        let mut e = V::new(
            number(&fit["mph"])?,
            number(&fit["elevation"])?,
            number(&fit["direction"])?,
        ) - reference[&id(row)?];
        if !e.is_finite() {
            return Err("nonfinite measurement".into());
        }
        e.z = (e.z + 180.).rem_euclid(360.) - 180.;
        errors.push(e.abs());
    }
    Ok(
        json!({"attempts":rows.len(),"reads":errors.len(),"misses":misses,"within_all":errors.iter().filter(|e|e.cmple(V::new(3.,1.5,1.5)).all()).count(),
        "mae_mph_launch_direction":(!errors.is_empty()).then(||(errors.iter().copied().sum::<V>()/errors.len() as f64).to_array().map(|x|(1000.*x).round_ties_even()/1000.))}),
    )
}
pub fn score(path: &Path, csv: &Path) -> Result<Value> {
    let archive = read(path)?;
    let matches = field::csv_rows(csv)?;
    let panel = list(&archive["panel"])?;
    let mut reference = BTreeMap::new();
    let mut club_refs = BTreeMap::new();
    for (e, p) in field::paired(panel, &matches)? {
        if e["view"] != "lead" {
            continue;
        }
        let mut values = V::ZERO;
        for (i, k) in METRICS.iter().enumerate() {
            values[i] = text(&p[k])?.parse()?;
        }
        reference.insert(id(e)?, values);
        let club = p["tm_club_mph"]
            .as_str()
            .filter(|v| !v.is_empty())
            .map(str::parse::<f64>)
            .transpose()?;
        club_refs.insert(id(e)?, club);
    }
    let rows = list(&archive["rows"])?;
    if rows.len() != reference.len()
        || rows.iter().map(id).collect::<Result<BTreeSet<_>>>()?
            != reference.keys().copied().collect::<BTreeSet<_>>()
    {
        return Err("missing or duplicate Lead prediction".into());
    }
    let mut shared = Vec::new();
    let mut fast = Vec::new();
    let mut pairs = Vec::new();
    let mut tracks = 0;
    for row in rows {
        let key = id(row)?;
        let read = score::play_status(&row["temporal"])? == "resolved";
        if read && score::play_status(&row["original"])? == "resolved" {
            shared.push(row);
        }
        if reference[&key].x >= 75. {
            fast.push(row);
        }
        if list(&row["club"])?.len() >= 3 {
            tracks += 1;
        }
        pairs.push((
            row["estimated_club_mph"].as_f64().filter(|_| read),
            club_refs[&key],
        ));
    }
    let mut output = json!({"readout_ms":archive.get("readout_ms").cloned().unwrap_or(json!(0)),"experimental_club_speed":club::summarize(&pairs),"weights":archive["weights"],"predictions":digest(path)?,"attempts_with_three_club_points":tracks});
    for (subset, group) in [
        ("all", rows.iter().collect::<Vec<_>>()),
        ("both_read", shared),
        ("at_least_75_mph", fast),
    ] {
        for key in ["original", "temporal"] {
            output[subset][key] = metrics(&group, &reference, key)?;
        }
    }
    Ok(output)
}
pub fn run(args: &[String]) -> Result<()> {
    match args{
        [op,path,csv] if op=="score"=>{println!("{}",serde_json::to_string_pretty(&score(Path::new(path),Path::new(csv))?)?);Ok(())},
        [op,events,baseline,movies,tool,weights,solver,output,extra @ ..] if op=="predict"=>{
            let readout=match extra{[]=>0.,[flag,v] if flag=="--readout-ms"=>v.parse()?,_=>return Err("expected --readout-ms MS".into())};
            predict([events,baseline,movies,tool,weights,solver,output].map(Path::new),readout)
        }
        _=>Err("expected lead-field predict EVENTS BASELINE MOVIES TOOL MODEL SOLVER OUTPUT [--readout-ms MS] or lead-field score PREDICTIONS CSV".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn horizontal_reflection_and_shared_no_read_denominators() -> Result<()> {
        let mut frames = vec![0; 1920];
        frames[8] = 1;
        let setup = json!({"rest":[0.4,0,1],"forward":[0.1,0,0.99]});
        let tracks = observe(&mut frames, &setup, [623.5, 269.5, 15.36], |images, px| {
            assert_eq!(images[951], 1);
            assert_eq!(px, [335.5, 269.5, 15.36]);
            Ok([
                vec![[0.01, 375., 250., 14., 0.95]],
                vec![[-0.01, 303., 270., 0., 0.8]],
            ])
        })?;
        assert_eq!(tracks[0][0][1], 584.);
        assert_eq!(tracks[1][0][1], 656.);
        let temp = tempfile::tempdir()?;
        let csv = temp.path().join("matches.csv");
        let path = temp.path().join("predictions.json");
        let mut panel = Vec::new();
        let mut source=String::from("camera,measurement_id,video,movie_seconds,tm_ball_mph,tm_launch_deg,tm_direction_deg,tm_club_mph\n");
        for i in 1..=3 {
            panel.push(json!({"id":i,"view":"lead","file":format!("{i}.mov"),"marker":1}));
            source.push_str(&format!("Lead,{i},{i}.mov,1,75,10,1,55\n"));
        }
        fs::write(&csv, source)?;
        let good = json!({"result":"resolved","mph":74,"elevation":11,"direction":0,"velocity":[32.47,0,6.31]});
        let mut bad = good.clone();
        bad["velocity"][2] = json!(-6.31);
        let rows = json!([{"id":1,"original":good,"temporal":good,"club":[1,2,3]},{"id":2,"original":{"result":"clockGap"},"temporal":good,"club":[]},{"id":3,"original":good,"temporal":bad,"club":[],"estimated_club_mph":55}]);
        write(&path, &json!({"panel":panel,"rows":rows,"weights":"hash"}))?;
        let summary = score(&path, &csv)?;
        assert_eq!(summary["attempts_with_three_club_points"], 1);
        assert_eq!(summary["both_read"]["temporal"]["attempts"], 1);
        assert_eq!(summary["at_least_75_mph"]["original"]["within_all"], 2);
        assert_eq!(summary["experimental_club_speed"]["reads"], 0);
        assert_eq!(summary["all"]["temporal"]["misses"]["outsidePlayLimits"], 1);
        assert_eq!(
            summary["all"]["temporal"]["mae_mph_launch_direction"],
            json!([1., 1., 1.])
        );
        Ok(())
    }
    #[test]
    fn circular_prior_has_an_explicit_minimum_track_span() {
        let setup = json!({"up":[0,1,0],"forward":[1,0,0],"rest":[-0.38,-0.10,1.25],"focal":360});
        let tracks = (-5..0)
            .map(|i| {
                let t = i as f64 / 240.;
                let arc = -30. * t;
                let bend = 1. - (arc / 1.36).cos();
                let x = -0.38 - 0.02 - 1.36 * (arc / 1.36).sin();
                let y = -0.10 + 1.14 * bend + 0.04 * arc - 0.008;
                let z = 1.25 + 0.56 * bend;
                [t, 479.5 + 360. * x / z, 269.5 - 360. * y / z, 10., 0.9]
            })
            .collect::<Vec<_>>();
        assert_eq!(
            club::speed_mph(&json!(tracks), &setup, Some(0.)),
            Some(30. / 0.44704)
        );
        assert_eq!(
            club::speed_mph(&json!(&tracks[..2]), &setup, Some(0.)),
            None
        );
        let metrics =
            club::summarize(&[(Some(55.), Some(54.)), (None, Some(60.)), (Some(55.), None)]);
        assert_eq!(metrics["reads"], 1);
        assert_eq!(metrics["references"], 2);
        assert_eq!(metrics["mae_mph"], 1.);
    }
}

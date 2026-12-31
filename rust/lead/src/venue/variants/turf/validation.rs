//! Score observed contacts independently of indoor monitor projections.
//! No observation, carry or total column enters trajectory inference.
use super::*;
use crate::venue::flight_study::digest;
use course::{ArcSolver, YARD};
use std::collections::{BTreeMap, BTreeSet};
mod monitor;
pub use monitor::monitor;

const CAMPAIGNS: [(&str, &str); 2] = [
    (
        "A",
        "2bb13a0761f6d813b2d9e3f41e757f6c8ba3e6eafca979dbf53d246538a3dca2",
    ),
    (
        "B",
        "e7b6c01b505888a94b856ef3627af80141a76e41cc415eb994fe7d55351008f7",
    ),
];
pub const FIELDS: [&str; 15] = [
    "entry_ms",
    "start_mm",
    "width_mm",
    "length_mm",
    "depth_mm",
    "volume_cm3",
    "mass_g",
    "carry_m",
    "first_right_m",
    "out_forward_mps",
    "out_up_mps",
    "out_spin_rpm",
    "first_hop_m",
    "runout_m",
    "rest_right_m",
];
pub fn errors(deltas: impl IntoIterator<Item = f64>) -> Result<Value> {
    let mut values = deltas.into_iter().collect::<Vec<_>>();
    if values.is_empty() {
        return Ok(json!({"n":0,"mae":null,"bias":null,"median_abs":null,"p90_abs":null}));
    }
    if values.iter().any(|x| !x.is_finite()) {
        return Err("Non-finite error".into());
    }
    let n = values.len();
    let bias = values.iter().sum::<f64>() / n as f64;
    for x in &mut values {
        *x = x.abs();
    }
    let mae = values.iter().sum::<f64>() / n as f64;
    values.sort_by(f64::total_cmp);
    let quantile = |q: f64| {
        let u = (n - 1) as f64 * q;
        values[u.floor() as usize] * (1. - u.fract()) + values[u.ceil() as usize] * u.fract()
    };
    Ok(json!({"n":n,"mae":mae,"bias":bias,"median_abs":quantile(0.5),"p90_abs":quantile(0.9)}))
}
fn bounce_metrics(pred: &[V], actual: &[V], spin: bool) -> Result<Value> {
    let delta = |i: usize| errors(pred.iter().zip(actual).map(|(a, b)| a[i] - b[i]));
    let error = pred
        .iter()
        .zip(actual)
        .map(|(a, b)| a.truncate().distance(b.truncate()))
        .sum::<f64>()
        / pred.len() as f64;
    let backward = |expected: bool| {
        pred.iter()
            .zip(actual)
            .filter(|(a, b)| a.x < 0. && (b.x < 0.) == expected)
            .count()
    };
    Ok(
        json!({"velocity_error_mps":error,"forward_mps":delta(0)?,"up_mps":delta(1)?,"backspin_rpm":if spin{delta(2)?}else{Value::Null},"backward_observed":actual.iter().filter(|v|v.x<0.).count(),"backward_correct":backward(true),"backward_false":backward(false)}),
    )
}
pub fn evaluate_bounces(
    rows: &[[f64; 6]],
    mut solver: impl FnMut(V, V, &str) -> Result<(Value, Value)>,
) -> Result<Value> {
    if rows.is_empty() || rows.iter().flatten().any(|x| !x.is_finite()) {
        return Err("Expected six columns of finite inbound and outbound data".into());
    }
    if rows.iter().any(|r| r[0] < 0. || r[1] >= 0.) {
        return Err("Expected forward, descending shots".into());
    }
    let actual = rows
        .iter()
        .map(|r| V::new(r[3] * RADIUS, r[4] * RADIUS, r[5] * 30. / PI))
        .collect::<Vec<_>>();
    let mut out = json!({"n":rows.len()});
    for surface in ["Fairway", "Green"] {
        let mut baseline = vec![];
        let mut current = vec![];
        for &[f, h, spin, ..] in rows {
            let (u, z) = (f * RADIUS, h * RADIUS);
            let (hop, table) = solver(V::new(u, 0., z), -spin * V::Y, surface)?;
            let [e, r, _]: [f64; 3] = serde_json::from_value(table[surface].clone())?;
            let forward = u.min(r * (0.07 * u).max(u + 0.42 * z - 0.28 * spin * RADIUS));
            baseline.push(V::new(forward, -e * z, 0.));
            let v = point(&hop["velocity"])?;
            current.push(V::new(v.x, v.z, -point(&hop["omega"])?.y * 30. / PI));
        }
        out[surface] = json!({"standard":bounce_metrics(&baseline,&actual,false)?,"rebound":bounce_metrics(&current,&actual,true)?});
    }
    Ok(out)
}
fn roll_distance(mut v: V, mut w: V, surface: &str, resistance: f64) -> Result<f64> {
    let mut x = 0.;
    for _ in 0..240 * 60 {
        let (a, b, ds) = course::ground_step(
            v,
            w,
            -9.80665 * V::Z,
            RADIUS,
            surface,
            resistance,
            1. / 240.,
        )?;
        v = a;
        w = b;
        x += ds.x;
        if v == V::ZERO {
            return Ok(x);
        }
    }
    Err("No rolling stop".into())
}
pub fn rolling_check(resistance: f64) -> Result<Value> {
    let omega = 13.7 * 2. * PI;
    let x = roll_distance(RADIUS * omega * V::X, omega * V::Y, "Green", resistance)?;
    Ok(
        json!({"release_rps":13.7,"initial_mps":omega*RADIUS,"simulated_ft":x/(YARD/3.),"published_green_speeds_ft":[11.25,12.25],"interpretation":"Unpaired USGA Stimpmeter scale check. No aerial impact."}),
    )
}
pub fn launcher_check(solver: &mut ArcSolver) -> Result<Value> {
    let a = 36_f64.to_radians();
    let mut v = 64. * 0.44704 * V::new(a.cos(), 0., -a.sin());
    let mut w = -2250. * PI / 30. * V::Y;
    let mut x = 0.;
    let g = 9.80665;
    for _ in 0..24 {
        let (hop, surfaces) = solver.rebound(v, w, "Fairway")?;
        v = point(&hop["velocity"])?;
        w = point(&hop["omega"])?;
        if v.z * v.z < 0.002 * g {
            x += roll_distance(v, w, "Fairway", number(&surfaces["Fairway"][2])?)?;
            return Ok(
                json!({"incoming_mph":64,"descending_deg":36,"incoming_rpm":2250,"simulated_yd":x/YARD,"published_range_yd":[5,30],"interpretation":"Johnson launcher setting, five venues. No paired per-shot outputs."}),
            );
        }
        x += v.x * 2. * v.z / g;
        v.z = -v.z;
    }
    Err("Too many hops".into())
}
pub fn outdoor(checkout: &Path, folder: &Path) -> Result<Value> {
    let mut data = vec![];
    for (name, hash) in CAMPAIGNS {
        let source = folder.join(format!("data_campaign{name}.csv"));
        if digest(&source)? != hash {
            return Err(format!("Expected the original Biber campaign {name} CSV").into());
        }
        let rows = csv::ReaderBuilder::new()
            .has_headers(false)
            .trim(csv::Trim::All)
            .from_path(source)?
            .deserialize::<[f64; 6]>()
            .collect::<csv::Result<Vec<_>>>()?;
        data.push((name, rows));
    }
    let mut solver = ArcSolver::new(checkout)?;
    let mut report = json!({});
    for (name, rows) in data {
        report[name] = evaluate_bounces(&rows, |v, w, s| solver.rebound(v, w, s))?;
    }
    let (_, table) = solver.rebound(-V::Z, V::ZERO, "Green")?;
    report["roll"] = rolling_check(number(&table["Green"][2])?)?;
    report["launcher"] = launcher_check(&mut solver)?;
    Ok(report)
}
fn columns(roster: bool) -> Vec<&'static str> {
    let mut fields = vec!["event_id", "session_id"];
    if !roster {
        fields.extend(FIELDS);
    }
    fields
}
struct Entry {
    session: String,
    values: [Option<f64>; 15],
}
fn read_sheet(path: &Path, roster: bool) -> Result<BTreeMap<String, Entry>> {
    let mut file = csv::Reader::from_path(path)?;
    if !file.headers()?.iter().eq(columns(roster)) {
        return Err(format!("Unexpected columns in {}", path.display()).into());
    }
    let mut rows = BTreeMap::new();
    for row in file.records() {
        let row = row?;
        let event = row[0].trim();
        let session = &row[1];
        if event.is_empty() || session.trim().is_empty() || rows.contains_key(event) {
            return Err("Require session and globally unique event IDs".into());
        }
        let mut values = [None; 15];
        for (i, v) in row.iter().skip(2).map(str::trim).enumerate() {
            if v.is_empty() {
                continue;
            }
            let x = v.parse::<f64>()?;
            if !x.is_finite() {
                return Err("Use an empty field for missing data".into());
            }
            if (2..=7).contains(&i) && x < 0. {
                return Err(format!("Negative {}", FIELDS[i]).into());
            }
            values[i] = Some(x);
        }
        rows.insert(
            event.to_owned(),
            Entry {
                session: session.to_owned(),
                values,
            },
        );
    }
    Ok(rows)
}
pub fn score(folder: &Path) -> Result<Value> {
    let roster = read_sheet(&folder.join("roster.csv"), true)?;
    if roster.is_empty() {
        return Err("No roster".into());
    }
    let measured = read_sheet(&folder.join("measured.csv"), false)?;
    let predicted = read_sheet(&folder.join("predicted.csv"), false)?;
    for (event, row) in measured.iter().chain(&predicted) {
        if roster.get(event).is_none_or(|r| r.session != row.session) {
            return Err("Attempt not in this session's roster".into());
        }
    }
    let sessions = roster
        .values()
        .map(|r| &r.session)
        .collect::<BTreeSet<_>>()
        .len();
    let mut result = json!({"attempts":roster.len(),"sessions":sessions,"fields":{}});
    for (i, k) in FIELDS.into_iter().enumerate() {
        let labels = measured.values().filter(|r| r.values[i].is_some()).count();
        let returned = predicted.values().filter(|r| r.values[i].is_some()).count();
        let mut field = errors(
            measured
                .iter()
                .filter_map(|(event, r)| Some(predicted.get(event)?.values[i]? - r.values[i]?)),
        )?;
        field["measured"] = json!(labels);
        field["returned"] = json!(returned);
        field["missing_predictions"] = json!(labels - field["n"].as_u64().unwrap() as usize);
        result["fields"][k] = field;
    }
    Ok(result)
}
pub fn templates(folder: &Path) -> Result<()> {
    fs::create_dir_all(folder.parent().ok_or("missing output parent")?)?;
    fs::create_dir(folder)?;
    for name in ["roster", "measured", "predicted"] {
        let mut file = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(fs::File::create_new(folder.join(format!("{name}.csv")))?);
        file.write_record(columns(name == "roster"))?;
        file.flush()?;
    }
    Ok(())
}
pub fn run(args: &[String]) -> Result<()> {
    let report=match args{
        [action,folder] if action=="templates"=>return templates(Path::new(folder)),
        [action,folder] if action=="score"=>score(Path::new(folder))?,
        [action,arc,folder,flags @ ..] if action=="benchmark"=>{
            let path=Path::new(arc);
            let manifest=match flags {[]=>None,[flag,input] if flag=="--monitor"=>Some(Path::new(input)),_=>return Err("expected --monitor FILE".into())};
            let mut report=json!({"bounce":outdoor(path,Path::new(folder))?});
            for file in ["src/physics.js","packages/physics/ground.js"]{report["sha256"][file]=json!(digest(&path.join(file))?);}
            if let Some(file)=manifest{
                report["monitor"]=monitor(path,file)?;
                report["sha256"]["manifest"]=json!(digest(file)?);
            }
            report
        }
        _=>return Err("usage: lead turf-validation templates|score FOLDER or benchmark ARC_LAB DATA [--monitor FILE]".into())
    };
    println!("{}", serde_json::to_string_pretty(&report)?);
    Ok(())
}
#[cfg(test)]
mod tests;

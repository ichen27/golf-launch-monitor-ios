//! Chronological transfer of the existing course fit on primary measurements.
//! Include dropped reads in the ledger and score improvements on common rows.
use super::*;
use jiff::{civil::Date, tz::TimeZone, Timestamp};

const COLUMNS: [&str; 7] = [
    "ball_speed_mph",
    "launch_angle_deg",
    "launch_direction_deg",
    "spin_rate_rpm",
    "spin_axis_deg",
    "carry_yd",
    "carry_side_yd",
];
const KEYS: [&str; 7] = [
    "ballSpeed",
    "launchAngle",
    "launchDirection",
    "spinRate",
    "spinAxis",
    "carry",
    "carrySide",
];
#[derive(Clone, Debug)]
pub struct Attempt {
    pub day: Date,
    pub session: String,
    pub measurement: String,
    pub approved: bool,
    pub values: [f64; 7],
}
impl Attempt {
    fn reason(&self) -> &'static str {
        let [speed, loft, yaw, spin, axis, carry, side] = self.values;
        if !self.approved {
            "quality_or_handedness"
        } else if !carry.is_finite() || !side.is_finite() || carry <= 0. || side.abs() > carry {
            "missing_or_invalid_target"
        } else if !(speed > 0.
            && speed <= 300.
            && loft > 0.
            && loft < 90.
            && yaw.abs() < 90.
            && (0.0..=30000.).contains(&spin)
            && axis.abs() <= 180.)
        {
            "no_usable_launch"
        } else {
            "usable"
        }
    }
    fn shot(&self) -> Shot {
        self.values[..5].try_into().unwrap()
    }
    fn target(&self) -> Pair {
        [self.values[5], self.values[6]]
    }
}
pub fn read_history(path: &Path) -> Result<Vec<Attempt>> {
    let mut reader = csv::Reader::from_path(path).map_err(err)?;
    let headers = reader.headers().map_err(err)?.clone();
    let col = |k: &str| {
        headers
            .iter()
            .position(|v| v == k)
            .ok_or_else(|| format!("missing primary column {k}"))
    };
    let fields = COLUMNS.iter().map(|s| col(s)).collect::<Result<Vec<_>>>()?;
    let day = col("activity_date_et")?;
    let activity = col("activity")?;
    let session = col("session_id")?;
    let id = col("measurement_id")?;
    let dexterity = col("player_dexterity")?;
    let quality = col("reduced_accuracy")?;
    let mut out = vec![];
    for record in reader.records() {
        let row = record.map_err(err)?;
        if &row[activity] != "Virtual range" {
            continue;
        }
        out.push(Attempt {
            day: row[day].parse().map_err(err)?,
            session: row[session].trim().to_owned(),
            measurement: row[id].trim().to_owned(),
            approved: &row[dexterity] == "Right" && matches!(&row[quality], "" | "[]"),
            values: std::array::from_fn(|i| row[fields[i]].trim().parse().unwrap_or(f64::NAN)),
        });
    }
    Ok(out)
}
pub fn read_later(path: &Path) -> Result<Vec<Attempt>> {
    let data: Value = serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
    let strokes = data["strokes"]
        .as_array()
        .filter(|x| !x.is_empty() && data["kind"] == "VIRTUAL_RANGE")
        .ok_or("expected a later virtual range session")?;
    let zone = TimeZone::get("America/New_York").map_err(err)?;
    let mut out = vec![];
    for row in strokes {
        let stamp: Timestamp = row["time"]
            .as_str()
            .ok_or("missing time")?
            .parse()
            .map_err(err)?;
        let m = &row["measurement"];
        let values = std::array::from_fn(|i| {
            let v = &m[KEYS[i]];
            v.as_f64()
                .or_else(|| v.as_str()?.trim().parse().ok())
                .unwrap_or(f64::NAN)
                / [0.44704, 1., 1., 1., 1., 0.9144, 0.9144][i]
        });
        let quality = m.get("reducedAccuracy").ok_or("missing quality flags")?;
        out.push(Attempt {
            day: stamp.to_zoned(zone.clone()).date(),
            session: data["sessionId"]
                .as_str()
                .ok_or("missing session")?
                .to_owned(),
            measurement: m["id"].as_str().ok_or("missing measurement")?.to_owned(),
            approved: m["playerDexterity"] == "Right"
                && (quality.is_null() || quality.as_array().is_some_and(|v| v.is_empty())),
            values,
        });
    }
    Ok(out)
}

fn partition<'a>(
    history: &'a [Attempt],
    dev: Date,
    test: Date,
    later: &'a [Attempt],
) -> Result<BTreeMap<&'static str, Vec<&'a Attempt>>> {
    if dev >= test || history.is_empty() {
        return Err("need ordered split dates and history".into());
    }
    let last = history.iter().map(|r| r.day).max().unwrap();
    if later.iter().any(|a| a.day <= last) {
        return Err("follow-up session must postdate history".into());
    }
    let mut groups = BTreeMap::from([("train", vec![]), ("dev", vec![]), ("test", vec![])]);
    let mut known = BTreeMap::new();
    let mut seen = BTreeSet::new();
    for a in history.iter().chain(later) {
        let split = if a.day < dev {
            "train"
        } else if a.day < test {
            "dev"
        } else if a.day <= last {
            "test"
        } else {
            "later"
        };
        if a.session.is_empty() || *known.entry(&a.session).or_insert(split) != split {
            return Err("missing or overlapping session".into());
        }
        if a.measurement.is_empty() || !seen.insert(&a.measurement) {
            return Err("missing or duplicate measurement".into());
        }
        groups.entry(split).or_default().push(a);
    }
    if groups.values().any(|v| v.is_empty()) {
        return Err("empty split".into());
    }
    Ok(groups)
}

pub fn predict(rows: &[Shot], profile: &Value) -> Result<Vec<Pair>> {
    let settings = profile.as_object().ok_or("expected a flight profile")?;
    if settings.iter().any(|(key, v)| {
        !matches!(key.as_str(), "drag" | "lift")
            || !v.as_f64().is_some_and(|x| (75.0..=125.).contains(&x))
    }) {
        return Err("invalid drag or lift percentage".into());
    }
    let params = ["drag", "lift"].map(|key| profile[key].as_f64().unwrap_or(100.));
    if rows.is_empty() {
        return Ok(vec![]);
    }
    Ok(engine(rows, &vec![params; rows.len()])?
        .iter()
        .map(|r| [r[0], r[2]])
        .collect())
}

fn fit(rows: &[&Attempt]) -> Result<Value> {
    let mut days = BTreeSet::new();
    let mut data = vec![];
    for a in rows.iter().filter(|r| r.reason() == "usable") {
        days.insert(a.day);
        let [speed, loft, direction, spin, axis] = a.shot();
        let [forward, right] = cartesian(a.target())?;
        data.push(json!({"launch":{"speed":speed,"loft":loft,"direction":direction,"spin":spin,"axis":axis},"forward":forward,"right":right}));
    }
    if data.len() < 20 || days.len() < 3 {
        return Err("need 20 usable shots across three training dates".into());
    }
    // Only the anonymized training rows cross the existing course boundary.
    let mut child = Command::new("node")
        .current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .args([
            "--input-type=module",
            "-e",
            r#"import {fit} from "./course/engine/calibrate.js";
import {readFileSync} from "node:fs";
console.log(JSON.stringify(fit(JSON.parse(readFileSync(0,"utf8"))).settings));"#,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let sent = serde_json::to_writer(child.stdin.take().ok_or("missing course input")?, &data);
    let output = child.wait_with_output().map_err(err)?;
    sent.map_err(err)?;
    if !output.status.success() {
        return Err("course fit failed".into());
    }
    serde_json::from_slice(&output.stdout).map_err(err)
}
fn metrics(rows: &[(Pair, Pair)]) -> Value {
    let mut totals = [0.; 4];
    let mut misses = vec![];
    let forward = |[r, s]: Pair| (r * r - s * s).max(0.).sqrt();
    for &(a, b) in rows {
        let (dc, ds) = (a[0] - b[0], a[1] - b[1]);
        misses.push((forward(a) - forward(b)).hypot(ds));
        for (sum, v) in totals.iter_mut().zip([dc.abs(), ds.abs(), dc, ds]) {
            *sum += v;
        }
    }
    misses.sort_by(f64::total_cmp);
    let n = rows.len() as f64;
    let q = 0.9 * (n - 1.);
    let p90 = misses[q.floor() as usize] * (1. - q.fract()) + misses[q.ceil() as usize] * q.fract();
    json!({"carry_mae_yd":totals[0]/n,"side_mae_yd":totals[1]/n,"carry_bias_yd":totals[2]/n,"side_bias_yd":totals[3]/n,"mean_miss_yd":misses.iter().sum::<f64>()/n,"p90_miss_yd":p90})
}
fn compare(rows: &[&Attempt], profile: &Value) -> Result<Value> {
    let mut screening = BTreeMap::new();
    for r in rows {
        *screening.entry(r.reason()).or_insert(0usize) += 1;
    }
    let valid = rows
        .iter()
        .filter(|r| r.reason() == "usable")
        .collect::<Vec<_>>();
    let shots = valid.iter().map(|r| r.shot()).collect::<Vec<_>>();
    let a = predict(&shots, &json!({}))?;
    let b = predict(&shots, profile)?;
    let finite = |r: &Pair| r.iter().all(|x| x.is_finite());
    let mut base = vec![];
    let mut new = vec![];
    for ((r, &x), &y) in valid.iter().zip(&a).zip(&b) {
        if finite(&x) && finite(&y) {
            base.push((x, r.target()));
            new.push((y, r.target()));
        }
    }
    Ok(
        json!({"attempts":rows.len(),"sessions":rows.iter().map(|r|&r.session).collect::<BTreeSet<_>>().len(),"dates":rows.iter().map(|r|r.day.to_string()).collect::<BTreeSet<_>>(),"screening":screening,
        "baseline_reads":a.iter().filter(|r|finite(r)).count(),"candidate_reads":b.iter().filter(|r|finite(r)).count(),"paired":base.len(),
        "baseline":(!base.is_empty()).then(||metrics(&base)),"candidate":(!new.is_empty()).then(||metrics(&new))}),
    )
}
fn improves(report: &Value) -> bool {
    let metric = |tag: &str, key: &str| report[tag][key].as_f64().unwrap_or(f64::NAN);
    report["paired"].as_u64().is_some_and(|n| n > 0)
        && report["paired"] == report["baseline_reads"]
        && metric("candidate", "mean_miss_yd") < metric("baseline", "mean_miss_yd")
        && ["carry_mae_yd", "side_mae_yd"]
            .iter()
            .all(|k| metric("candidate", k) <= metric("baseline", k))
}
pub fn study(history: &[Attempt], dev: Date, test: Date, later: &[Attempt]) -> Result<Value> {
    let groups = partition(history, dev, test, later)?;
    let profile = fit(&groups["train"])?;
    let mut report = json!({"candidate_settings":profile});
    for key in ["train", "dev", "test", "later"] {
        if let Some(rows) = groups.get(key) {
            let result = compare(rows, &profile)?;
            if key != "train" {
                report[format!("passes_{key}")] = json!(improves(&result));
            }
            report[key] = result;
        }
    }
    Ok(report)
}
pub fn run(args: &[String]) -> Result<()> {
    let [history, out, rest @ ..] = args else {
        return Err(
            "whole-flight CSV OUTPUT --dev-from DATE --test-from DATE [--later SESSION]".into(),
        );
    };
    let (mut dev, mut test, mut later) = (None, None, None);
    for opt in rest.chunks(2) {
        let [key, val] = opt else {
            return Err("missing flag value".into());
        };
        match key.as_str() {
            "--dev-from" if dev.is_none() => dev = Some(val.parse().map_err(err)?),
            "--test-from" if test.is_none() => test = Some(val.parse().map_err(err)?),
            "--later" if later.is_none() => later = Some(read_later(val.as_ref())?),
            _ => return Err("invalid or duplicate flight flag".into()),
        }
    }
    let result = study(
        &read_history(history.as_ref())?,
        dev.ok_or("missing --dev-from")?,
        test.ok_or("missing --test-from")?,
        later.as_deref().unwrap_or_default(),
    )?;
    let mut folder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        folder.mode(0o700);
    }
    folder.create(out).map_err(err)?;
    for (key, body) in [
        ("candidate", &result["candidate_settings"]),
        ("summary", &result),
    ] {
        let mut f =
            fs::File::create_new(Path::new(out).join(format!("{key}.json"))).map_err(err)?;
        serde_json::to_writer_pretty(&mut f, body).map_err(err)?;
        writeln!(f).map_err(err)?;
    }
    println!("{}", serde_json::to_string_pretty(&result).map_err(err)?);
    Ok(())
}

/// Project historical CSV columns for the course engine. Preserve empty
/// strings, quoted newlines and missing trailing fields as distinct values.
pub fn csv_columns(
    path: &std::path::Path,
    keys: &[String],
    mut out: impl std::io::Write,
) -> Result<()> {
    if keys.is_empty() {
        return Err("specify historical columns".into());
    }
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_path(path)
        .map_err(err)?;
    let headers = reader
        .headers()
        .map_err(err)?
        .iter()
        .enumerate()
        .map(|(i, k)| (k, i))
        .collect::<BTreeMap<_, _>>();
    let ids = keys
        .iter()
        .map(|name| {
            headers
                .get(name.as_str())
                .copied()
                .ok_or("missing historical export columns")
        })
        .collect::<std::result::Result<Vec<_>, _>>()?;
    out.write_all(b"[").map_err(err)?;
    for (i, record) in reader.records().enumerate() {
        let row = record.map_err(err)?;
        let values = keys
            .iter()
            .zip(&ids)
            .map(|(k, &j)| (k, row.get(j)))
            .collect::<std::collections::BTreeMap<_, _>>();
        if i > 0 {
            out.write_all(b",").map_err(err)?;
        }
        serde_json::to_writer(&mut out, &values).map_err(err)?;
    }
    out.write_all(b"]\n").map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample(day: u8, index: u8) -> Attempt {
        Attempt {
            day: format!("2025-01-{day:02}").parse().unwrap(),
            session: format!("s{day}"),
            measurement: format!("m{day}-{index}"),
            approved: true,
            values: [
                105. + index as f64,
                16. + day as f64,
                1.,
                4500.,
                6.,
                165.,
                8.,
            ],
        }
    }

    #[test]
    fn reject_shared_sessions_and_overlapping_follow_up() -> Result<()> {
        let mut data = vec![sample(1, 1), sample(2, 1), sample(3, 1), sample(4, 1)];
        let dev = data[1].day;
        let test = data[2].day;
        let groups = partition(&data, dev, test, &[])?;
        assert_eq!(groups["test"].len(), 2);
        assert!(fit(&groups["train"]).is_err());
        assert!(partition(&data, dev, test, &data[3..]).is_err());
        data[2].session = data[0].session.clone();
        assert!(partition(&data, dev, test, &[]).is_err());
        data[2] = sample(3, 1);
        data[2].measurement = data[0].measurement.clone();
        assert!(partition(&data, dev, test, &[]).is_err());
        Ok(())
    }
    #[test]
    fn primary_and_later_units() -> Result<()> {
        let d = tempfile::tempdir().map_err(err)?;
        let csv = d.path().join("raw.csv");
        fs::write(&csv,format!("activity_date_et,activity,session_id,measurement_id,player_dexterity,reduced_accuracy,normalized_carry_yd,{}\n2025-01-01,Virtual range,s1,m1-1,Right,,890,106,17,1,4500,6,165,8\n2025-01-01,Course play,s1,m2,Right,,890,106,17,1,4500,6,165,8\n",COLUMNS.join(","))).map_err(err)?;
        let rows = read_history(&csv)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].values, sample(1, 1).values);
        let raw = d.path().join("new.json");
        let reading = json!({"kind":"VIRTUAL_RANGE","sessionId":"b","strokes":[{"time":"2025-03-04T01:00:00Z","measurement":{"id":"other","playerDexterity":"Right","reducedAccuracy":[],"ballSpeed":44.704,"launchAngle":20,"launchDirection":2,"spinRate":5200,"spinAxis":-8,"carry":91.44,"carrySide":-9.144}}]});
        fs::write(&raw, reading.to_string()).map_err(err)?;
        let r = read_later(&raw)?.pop().unwrap();
        assert_eq!(r.day.to_string(), "2025-03-03");
        for (x, y) in r
            .values
            .into_iter()
            .zip([100., 20., 2., 5200., -8., 100., -10.])
        {
            assert!((x - y).abs() < 1e-9);
        }
        Ok(())
    }
    #[test]
    fn no_reads_do_not_win_and_distance_uses_forward_geometry() -> Result<()> {
        let rows = [
            [112., 17., 1., 4500., 6.],
            [112., 17., -1., 4500., -6.],
            [0., 10., 0., 0., 0.],
            [f64::NAN, 17., 0., 0., 0.],
        ];
        let base = predict(&rows, &json!({}))?;
        let change = predict(&rows, &json!({"drag":110,"lift":105}))?;
        assert!(
            base[0][1] > 0.
                && (base[0][1] + base[1][1]).abs() < 1e-9
                && (base[0][0] - base[1][0]).abs() < 1e-9
        );
        assert!(base[2..].iter().flatten().all(|x| x.is_nan()));
        assert_ne!(base[0][0], change[0][0]);
        assert!(predict(&rows, &json!({"wind":20})).is_err());
        let metric = metrics(&[([5., 3.], [4., 0.])]);
        assert_eq!(metric["mean_miss_yd"], 3.);
        assert_eq!(metric["carry_mae_yd"], 1.);
        assert_eq!(metric["side_mae_yd"], 3.);
        let mut report = json!({"baseline":metric,"candidate":metrics(&[([4.,0.],[4.,0.])]),"paired":1,"baseline_reads":2});
        assert!(!improves(&report));
        report["baseline_reads"] = json!(1);
        assert!(improves(&report));
        Ok(())
    }
    #[test]
    fn freeze_before_dev_and_account_for_every_attempt() -> Result<()> {
        let mut history = (1..=3)
            .flat_map(|day| (0..7).map(move |i| sample(day, i)))
            .collect::<Vec<_>>();
        let expected = fit(&history.iter().collect::<Vec<_>>())?;
        let mut flagged = sample(4, 2);
        flagged.approved = false;
        let mut missing = sample(4, 3);
        missing.values[4] = f64::NAN;
        let mut invalid = sample(4, 4);
        invalid.values[6] = 300.;
        history.extend([sample(4, 1), flagged, missing, invalid, sample(5, 1)]);
        let report = study(
            &history,
            sample(4, 1).day,
            sample(5, 1).day,
            &[sample(6, 1)],
        )?;
        assert_eq!(expected, report["candidate_settings"]);
        assert_eq!(report["dev"]["attempts"], 4);
        assert_eq!(
            report["dev"]["screening"],
            json!({"quality_or_handedness":1,"no_usable_launch":1,"missing_or_invalid_target":1,"usable":1})
        );
        assert_eq!(report["test"]["attempts"], 1);
        assert_eq!(report["later"]["attempts"], 1);
        Ok(())
    }
}

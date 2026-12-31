//! Historical shadow comparison. Partition dates before generating proxy
//! views. Missing delivery labels affect only their own training column.
use super::{
    residual::{choose, mae, LIMITS, WIDTH},
    *,
};
use crate::{
    flight_calibration::portrait::{flagged, COLUMNS, FIELDS, UNITS},
    impact::contact::random::Rng,
    spin_evidence::{
        boost::Params,
        dual::{preliminary, spin_input, Model, METRICS},
    },
};
use jiff::{civil::Date, tz::TimeZone, Timestamp};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
pub type Measurements = [f64; 12];
pub struct Example {
    pub values: Measurements,
    pub loft: f64,
}
fn example(club: &str, v: Measurements) -> Result<Option<Example>> {
    let name = match club {
        "PitchingWedge" => "PW".into(),
        "50Wedge" => "GW".into(),
        "SandWedge" => "SW".into(),
        "LobWedge" => "LW".into(),
        s => s
            .replace("Iron", "i")
            .replace("Wood", "W")
            .replace("Hybrid", "H"),
    };
    let Some((_, [loft, ..])) = clubs().into_iter().find(|(key, _)| key == &name) else {
        return Ok(None);
    };
    if v[..3].iter().any(|x| !x.is_finite()) || v[0] <= 0. {
        return Ok(None);
    }
    if v.iter().any(|x| x.is_infinite()) || v[3] <= 0. || v[10] <= 0. {
        return Err("invalid shot measurement".into());
    }
    Ok(Some(Example { values: v, loft }))
}

pub fn history(path: &Path, cutoff: Date, exclude: &[Date]) -> Result<Vec<Example>> {
    let mut csv = csv::Reader::from_path(path).map_err(err)?;
    let header = csv.headers().map_err(err)?.clone();
    let col = |name: &str| {
        header
            .iter()
            .position(|h| h == name)
            .ok_or_else(|| format!("missing {name}"))
    };
    let fields = COLUMNS[..12]
        .iter()
        .map(|k| col(k))
        .collect::<Result<Vec<_>>>()?;
    let mut seen = BTreeSet::new();
    let mut out = vec![];
    for record in csv.records() {
        let row = record.map_err(err)?;
        let day = row[col("activity_date_et")?].parse::<Date>().map_err(err)?;
        if day >= cutoff
            || exclude.contains(&day)
            || &row[col("activity")?] != "Virtual range"
            || !matches!(&row[col("reduced_accuracy")?], "" | "[]")
        {
            continue;
        }
        let key = &row[col("shot_key")?];
        if key.is_empty() || !seen.insert(key.to_owned()) {
            return Err("invalid shot identity".into());
        }
        let mut values = [f64::NAN; 12];
        for (v, &j) in values.iter_mut().zip(&fields) {
            if !row[j].is_empty() {
                *v = row[j].trim().parse().map_err(err)?;
            }
        }
        if let Some(item) = example(&row[col("club")?], values)? {
            out.push(item);
        }
    }
    Ok(out)
}

pub fn session(path: &Path, expected: Date) -> Result<Vec<Example>> {
    let zone = TimeZone::get("America/New_York").map_err(err)?;
    let data: Value = serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
    let mut out = vec![];
    let mut seen = BTreeSet::new();
    for row in data["strokes"].as_array().ok_or("expected strokes")? {
        let when: Timestamp = row["time"]
            .as_str()
            .ok_or("missing time")?
            .parse()
            .map_err(err)?;
        if when.to_zoned(zone.clone()).date() != expected || !seen.insert(when) {
            return Err("unexpected date or duplicate development shot".into());
        }
        let m = &row["measurement"];
        if flagged(&m["reducedAccuracy"]) {
            continue;
        }
        let mut values = [f64::NAN; 12];
        for (j, v) in values.iter_mut().enumerate() {
            if !m[FIELDS[j]].is_null() {
                *v = m[FIELDS[j]].as_f64().ok_or("invalid measurement")? / UNITS[j];
            }
        }
        if let Some(item) = example(row["club"].as_str().ok_or("missing club")?, values)? {
            out.push(item);
        }
    }
    Ok(out)
}

struct Proxies {
    x: Vec<Measurements>,
    y: Vec<Measurements>,
}
fn proxies(rows: &[Example], model: &Model, seed: u64) -> Result<Proxies> {
    if rows.len() < 20 {
        return Err("too few measurements".into());
    }
    let mut rng = Rng::new(seed);
    let mut features = vec![];
    let mut y = vec![];
    for row in rows {
        for _ in 0..12 {
            let mut x = [0.; 99];
            for (i, std) in [3., 1.5, 2.].into_iter().enumerate() {
                x[i] = row.values[i] + rng.normal() * std;
            }
            x[0] = x[0].max(1.);
            x[13] = row.loft;
            features.push(x);
            y.push(row.values);
        }
    }
    let order = rng.permutation(features.len());
    let ids = &order[..features.len() / 2];
    let mut loft = features[*ids.last().unwrap()][13];
    for &i in ids {
        std::mem::swap(&mut features[i][13], &mut loft);
    }
    let mut x = vec![];
    for f in &features {
        let mut data = preliminary(&model.heads, f)?;
        data[..3].copy_from_slice(&f[..3]);
        let mut row = [0.; 12];
        row[..10].copy_from_slice(&data);
        row[10..].copy_from_slice(&model.spin("contact", &spin_input(data, f, true))?);
        x.push(row);
    }
    Ok(Proxies { x, y })
}
fn delta(x: &Measurements, y: &Measurements, i: usize) -> f64 {
    let diff = y[i] - x[i];
    if i == 11 {
        (diff + 180.).rem_euclid(360.) - 180.
    } else {
        diff
    }
}
pub fn reproduce_archived(
    train: &[Example],
    dev: &[Example],
    folder: &Path,
    out: &Path,
) -> Result<Value> {
    let model = Model::load(folder, "portrait")?;
    let data = proxies(train, &model, 2111)?;
    let hold = proxies(dev, &model, 2112)?;
    let mut payload = b"DTPR0001".to_vec();
    let mut body = vec![];
    let mut stats = json!({});
    for (i, limit) in LIMITS.into_iter().enumerate() {
        if i < 3 {
            payload.extend(0_f64.to_le_bytes());
            body.extend(export::forest(
                &[vec![-1., 0., 0., 0., 0.]],
                &[0],
                WIDTH,
                false,
            )?);
            continue;
        }
        let (x, y): (Vec<_>, Vec<_>) = data
            .x
            .iter()
            .zip(&data.y)
            .filter(|(_, t)| t[i].is_finite())
            .map(|(p, t)| (*p, [delta(p, t, i).clamp(-limit, limit)]))
            .unzip();
        let select = hold
            .x
            .iter()
            .zip(&hold.y)
            .filter(|(_, t)| t[i].is_finite())
            .collect::<Vec<_>>();
        if x.len() < 240 || select.len() < 120 {
            return Err("insufficient labels".into());
        }
        let params = Params {
            iterations: 55,
            leaves: 9,
            minimum: 45,
            rate: 0.06,
            depth: 4,
            l2: 5.,
            seed: 226 + i as u32,
            early_stopping: false,
        };
        let mut forest = super::regression::fit(&x, &y, params)?;
        let errors = select
            .iter()
            .map(|(p, t)| delta(p, t, i))
            .collect::<Vec<_>>();
        let corr = select
            .iter()
            .map(|(p, _)| forest.apply::<1>(*p).map(|[v]| v.clamp(-limit, limit)))
            .collect::<Result<Vec<_>>>()?;
        let weight = choose(&errors, &corr);
        for node in &mut forest.nodes {
            node[4] *= weight;
        }
        payload.extend((limit * weight).to_le_bytes());
        body.extend(export::forest(&forest.nodes, &forest.roots, WIDTH, false)?);
        let updated = errors
            .iter()
            .zip(&corr)
            .map(|(e, c)| e - weight * c)
            .collect::<Vec<_>>();
        stats[METRICS[i]] = json!({"weight":weight,"n":select.len()/12,"before":mae(&errors),"after":mae(&updated)});
    }
    payload.extend(body);
    let report = json!({"training":train.len(),"development":dev.len(),"development_proxy":stats,"sha256":format!("{:x}",Sha256::digest(&payload))});
    if let Some(parent) = out.parent() {
        fs::create_dir_all(parent).map_err(err)?;
    }
    fs::create_dir(out).map_err(err)?;
    fs::write(out.join("PortraitShadow.bin"), payload).map_err(err)?;
    fs::write(
        out.join("study.json"),
        serde_json::to_vec_pretty(&report).map_err(err)?,
    )
    .map_err(err)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    #[test]
    fn dates_missing_labels_and_session_units() -> Result<()> {
        let tmp = tempfile::tempdir().map_err(err)?;
        let path = tmp.path().join("test.csv");
        let fields = COLUMNS[..12].join(",");
        let header = format!("shot_key,activity_date_et,activity,reduced_accuracy,club,{fields}\n");
        let row = |date: &str, flag: &str| {
            format!("same,{date},Virtual range,{flag},7Iron,10,10,10,10,10,10,10,,10,10,10,10\n")
        };
        let good = row("2025-01-02", "");
        let day = "2025-01-03".parse().map_err(err)?;
        fs::write(
            &path,
            format!(
                "{header}{good}{}{}{}",
                row("2025-01-03", ""),
                row("2025-01-01", ""),
                row("2025-01-02", "flagged")
            ),
        )
        .map_err(err)?;
        let rows = history(&path, day, &["2025-01-01".parse().map_err(err)?])?;
        assert_eq!(rows.len(), 1);
        assert!(rows[0].values[7].is_nan());
        fs::write(&path, format!("{header}{good}{good}")).map_err(err)?;
        assert!(history(&path, day, &[]).is_err());
        let shot = json!({"time":"2025-01-04T01:00:00Z","club":"Driver","measurement":{"ballSpeed":44.704,"launchAngle":10,"launchDirection":1,"impactOffset":-0.008}});
        fs::write(&path, json!({"strokes":[shot]}).to_string()).map_err(err)?;
        let parsed = session(&path, day)?;
        assert!((parsed[0].values[0] - 100.).abs() < 1e-9);
        assert_eq!(parsed[0].values[8], -8.);
        assert!(session(&path, "2025-01-04".parse().map_err(err)?).is_err());
        fs::write(&path, json!({"strokes":[shot,shot]}).to_string()).map_err(err)?;
        assert!(session(&path, day).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires private pre-cutoff history, next day and frozen zone weights"]
    fn transfer_by_date() -> Result<()> {
        let day = "2026-12-14".parse().map_err(err)?;
        let d = archive_root()?;
        let var = |k| {
            std::env::var_os(k)
                .map(PathBuf::from)
                .ok_or("missing history source")
        };
        let train = history(
            &var("LEAD_EVIDENCE")?.join("sources-v1/1-Trackman-Shots.csv"),
            day,
            &[
                "2026-07-11".parse().map_err(err)?,
                "2026-07-12".parse().map_err(err)?,
            ],
        )?;
        let test = session(&var("LEAD_SPIN_RAW")?, day)?;
        assert_eq!((train.len(), test.len()), (283, 112));
        let tmp = tempfile::tempdir().map_err(err)?;
        let result = reproduce_archived(
            &train,
            &test,
            &d.join("../../models/dimple-portrait-v3/training/zone"),
            &tmp.path().join("study"),
        )?;
        let expected: Value =
            serde_json::from_slice(&fs::read(d.join("history/study.json")).map_err(err)?)
                .map_err(err)?;
        for k in &METRICS[3..12] {
            let a = &result["development_proxy"][k];
            let b = &expected["development_proxy"][k];
            eprintln!("history {k}: {a} vs {b}");
            assert_eq!(a["weight"], b["weight"]);
            assert_eq!(a["n"], b["n"]);
            for tag in ["before", "after"] {
                assert!(
                    (a[tag].as_f64().unwrap() - b[tag].as_f64().unwrap()).abs() < 1e-6,
                    "{k} {tag}"
                );
            }
        }
        Ok(())
    }
}

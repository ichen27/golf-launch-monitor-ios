//! Explicit development-only refits on versioned evidence. The model receives
//! seven delivery measurements. No labels or identifying data enter predict.
use super::{clubhead, equipment, response, Launch};
use crate::source::{Delivery, Folds};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::Write,
    path::Path,
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const SCHEMA: &str = "dimple.impact.v1";
const FIELDS: [&str; 5] = [
    "speed_mph",
    "elevation_deg",
    "direction_deg",
    "spin_rpm",
    "axis_deg",
];

#[derive(Deserialize, Serialize)]
#[serde(tag = "family", content = "models", rename_all = "snake_case")]
enum Fit {
    Clubhead(Vec<clubhead::Model>),
    Equipment(Vec<equipment::Model>),
    Response(Vec<response::Model>),
}

#[derive(Deserialize, Serialize)]
struct Bundle {
    schema: String,
    evidence_sha256: String,
    folds_sha256: String,
    training_rows: usize,
    #[serde(default)]
    unsupported_training_candidates: usize,
    held_out_candidates: usize,
    fit: Fit,
}

#[derive(Default)]
struct Training {
    rows: Vec<Value>,
    labels: Vec<Launch>,
    unsupported: usize,
    held_out: usize,
}

pub(super) fn project(r: &Value) -> Value {
    let delivery = Delivery::deserialize(&r["delivery"]).ok();
    json!({"club":r["club"].as_str(),"hand":r["hand"].as_str(),"delivery":delivery})
}

fn read(text: &str, folds: &Folds) -> Result<Training> {
    let mut seen = HashSet::new();
    let mut dates = BTreeMap::new();
    let mut data = Training::default();
    for (i, line) in text.lines().enumerate() {
        let r: Value = serde_json::from_str(line)?;
        let key = r["key"]
            .as_str()
            .filter(|k| !k.is_empty())
            .ok_or("missing shot key")?;
        let (date, fold) = folds.get(key).ok_or("unmapped shot")?;
        let day = date.parse::<jiff::civil::Date>()?;
        if r["date"] != *date
            || !seen.insert(key.to_owned())
            || dates.insert(day, *fold).is_some_and(|prev| prev != *fold)
            || *fold < -1
        {
            return Err(format!("inconsistent date, fold or duplicate at row {}", i + 1).into());
        }
        if !r["impact_full_candidate"]
            .as_bool()
            .ok_or("missing impact mask")?
            || r["hand"] != "Right"
        {
            continue;
        }
        if *fold == -1 {
            data.held_out += 1;
            continue;
        }
        let input = project(&r);
        if clubhead::read(&input).is_none() {
            data.unsupported += 1;
            continue;
        }
        let mut y = [0.; 5];
        for (v, k) in y.iter_mut().zip(FIELDS) {
            *v = r["launch"][k]
                .as_f64()
                .ok_or_else(|| format!("missing {k} at row {}", i + 1))?;
        }
        data.rows.push(input);
        data.labels.push(y);
    }
    if seen.len() != folds.len() || data.rows.is_empty() {
        return Err("incomplete evidence or empty training set".into());
    }
    // A caller may supply its own fold map. Require one chronological
    // holdout suffix even when some of its rows have no launch labels.
    let mut remaining = dates.values().skip_while(|&&fold| fold >= 0);
    if remaining.next().is_none() || remaining.any(|&fold| fold >= 0) {
        return Err("expected transfer dates strictly after training".into());
    }
    Ok(data)
}

impl Training {
    fn fit(&self, family: &str, head: &str, variant: &str) -> Result<Fit> {
        let (x, y) = (&self.rows, &self.labels);
        let selected = |name: &&str| variant == "all" || *name == variant;
        let fit = match family {
            "equipment"
                if head == "reference"
                    && (variant == "all" || equipment::VARIANTS.contains(&variant)) =>
            {
                Fit::Equipment(
                    equipment::VARIANTS
                        .into_iter()
                        .filter(selected)
                        .map(|v| equipment::fit(v, x, y))
                        .collect::<std::result::Result<_, _>>()?,
                )
            }
            "clubhead" if variant == "all" || clubhead::VARIANTS.contains(&variant) => {
                Fit::Clubhead(
                    clubhead::VARIANTS
                        .into_iter()
                        .filter(selected)
                        .map(|v| clubhead::fit(head, v, x, y))
                        .collect::<std::result::Result<_, _>>()?,
                )
            }
            "response" if variant == "all" => Fit::Response(response::fit_all(head, x, y)?),
            "response" => Fit::Response(vec![response::fit(head, variant, x, y)?]),
            _ => return Err("unknown impact family, head or variant".into()),
        };
        Ok(fit)
    }
}

pub(super) fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = fs::File::create_new(path)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    Ok(())
}

pub fn fit(
    shots: &Path,
    split: &Path,
    family: &str,
    head: &str,
    variant: &str,
    out: &Path,
) -> Result<()> {
    let text = fs::read_to_string(shots)?;
    let folds = fs::read(split)?;
    let data = read(&text, &serde_json::from_slice(&folds)?)?;
    let model = Bundle {
        schema: SCHEMA.into(),
        evidence_sha256: format!("{:x}", Sha256::digest(text.as_bytes())),
        folds_sha256: format!("{:x}", Sha256::digest(&folds)),
        training_rows: data.rows.len(),
        unsupported_training_candidates: data.unsupported,
        held_out_candidates: data.held_out,
        fit: data.fit(family, head, variant)?,
    };
    let bytes = serde_json::to_vec(&model)?;
    // Reject a non-finite state that would have serialized as null.
    serde_json::from_slice::<Bundle>(&bytes)?;
    save(out, &bytes)
}

fn replay(fit: &Fit, rows: &[Value]) -> Result<Vec<u8>> {
    let mut out = vec![BTreeMap::new(); rows.len()];
    let mut add = |name: &str, values: Vec<Option<Launch>>| -> Result<()> {
        if values.len() != rows.len() {
            return Err("prediction length mismatch".into());
        }
        for (r, y) in out.iter_mut().zip(values) {
            if y.is_some_and(|v| v.iter().any(|x| !x.is_finite()))
                || r.insert(name.to_string(), y).is_some()
            {
                return Err("duplicate variant or invalid prediction".into());
            }
        }
        Ok(())
    };
    match fit {
        Fit::Clubhead(models) => {
            for m in models {
                add(&m.variant, clubhead::predict(m, rows)?)?
            }
        }
        Fit::Equipment(models) => {
            for m in models {
                add(&m.variant, equipment::predict(m, rows)?)?
            }
        }
        Fit::Response(models) => {
            for m in models {
                add(&m.variant, response::predict(m, rows)?)?
            }
        }
    };
    if out.first().is_none_or(BTreeMap::is_empty) {
        return Err("no rows or models".into());
    }
    let mut bytes = Vec::new();
    for r in out {
        serde_json::to_writer(&mut bytes, &r)?;
        bytes.push(b'\n');
    }
    Ok(bytes)
}

pub fn predict(bundle: &Path, input: &Path, out: &Path) -> Result<()> {
    let model: Bundle = serde_json::from_slice(&fs::read(bundle)?)?;
    if model.schema != SCHEMA || model.training_rows == 0 {
        return Err("invalid impact bundle".into());
    }
    let rows = fs::read_to_string(input)?
        .lines()
        .map(|s| serde_json::from_str(s).map(|r| project(&r)))
        .collect::<serde_json::Result<Vec<_>>>()?;
    save(out, &replay(&model.fit, &rows)?)
}

/// All observations and derivatives from a date have the same role.
/// Round-robin development folds are bounded as the archive grows.
pub fn split(shots: &Path, transfer_from: &str, out: &Path) -> Result<()> {
    let rows = fs::read_to_string(shots)?
        .lines()
        .map(serde_json::from_str)
        .collect::<serde_json::Result<Vec<_>>>()?;
    save(
        out,
        &serde_json::to_vec_pretty(&partition(&rows, transfer_from)?)?,
    )
}

pub(super) fn partition(rows: &[Value], transfer_from: &str) -> Result<Folds> {
    let start = transfer_from.parse::<jiff::civil::Date>()?;
    let mut folds = Folds::new();
    let mut days = std::collections::BTreeSet::new();
    let mut transfer = false;
    for r in rows {
        let key = r["key"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("missing key")?;
        let date = r["date"]
            .as_str()
            .ok_or("missing date")?
            .parse::<jiff::civil::Date>()?;
        if folds.insert(key.into(), (date.to_string(), -1)).is_some() {
            return Err("duplicate shot key".into());
        }
        if date < start {
            days.insert(date.to_string());
        } else {
            transfer = true;
        }
    }
    if !transfer || days.len() < 3 {
        return Err("need three development dates and a transfer date".into());
    }
    let plan: BTreeMap<_, _> = days
        .into_iter()
        .enumerate()
        .map(|(i, d)| (d, (i % 24) as i32))
        .collect();
    for (d, id) in folds.values_mut() {
        if let Some(f) = plan.get(d) {
            *id = *f
        }
    }
    Ok(folds)
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsupported_club_and_untrusted_fold_map() {
        let driver = json!({"key":"a","date":"2026-01-02","club":"Driver","hand":"Right","impact_full_candidate":true,
            "delivery":{"club_mph":85.,"loft_deg":13.,"attack_deg":2.,"path_deg":0.,"face_deg":1.,"toe_mm":-3.,"high_mm":1.},
            "launch":{"speed_mph":119.,"direction_deg":0.,"elevation_deg":11.,"spin_rpm":3100.,"axis_deg":1.}});
        let mut wood = driver.clone();
        wood["key"] = json!("b");
        wood["club"] = json!("7Wood");
        let mut folds = Folds::from([
            ("a".into(), ("2026-01-02".into(), 0)),
            ("b".into(), ("2026-01-02".into(), 0)),
        ]);
        let pair = format!("{driver}\n{wood}");
        assert!(read(&pair, &folds).is_err());
        for (day, valid) in [("2026-01-01", false), ("2026-01-03", true)] {
            folds.insert("c".into(), (day.into(), -1));
            let later = json!({"key":"c","date":day,"impact_full_candidate":false});
            let result = read(&format!("{pair}\n{later}"), &folds);
            assert_eq!(result.is_ok(), valid);
            if let Ok(data) = result {
                assert_eq!((data.rows.len(), data.unsupported), (1, 1));
            }
        }
    }

    #[test]
    fn development_only_and_no_leakage() {
        let mut r = json!({"key":"a","club":"Driver","hand":"Right","impact_full_candidate":true,
            "date":"2026-12-01","delivery":{"club_mph":85.,"loft_deg":13.,"attack_deg":2.,"path_deg":0.,"face_deg":1.,"toe_mm":-3.,"high_mm":1.,"label":123},
            "launch":{"speed_mph":119.,"direction_deg":0.,"elevation_deg":11.,"spin_rpm":3100.,"axis_deg":1.}});
        let mut folds = Folds::new();
        let mut text = String::new();
        for i in 0..14 {
            r["key"] = json!(i.to_string());
            r["delivery"]["club_mph"] = json!(80 + i);
            folds.insert(i.to_string(), ("2026-12-01".into(), 2));
            text += &format!("{r}\n");
        }
        folds.insert("x".into(), ("2026-12-20".into(), -1));
        r["key"] = json!("x");
        r["date"] = json!("2026-12-20");
        r["launch"] = Value::Null;
        text += &format!("{r}\n");
        let data = read(&text, &folds).unwrap();
        assert_eq!(
            (data.rows.len(), data.labels.len(), data.held_out),
            (14, 14, 1)
        );
        assert!(
            data.rows[0].get("key").is_none() && data.rows[0]["delivery"].get("label").is_none()
        );
        let fitted = data.fit("clubhead", "tsi3", "speed").unwrap();
        let saved: Fit = serde_json::from_slice(&serde_json::to_vec(&fitted).unwrap()).unwrap();
        let mut rows = vec![project(&r), Value::Null];
        let pred = replay(&saved, &rows).unwrap();
        r["launch"] = json!({"speed_mph":500});
        rows[0] = project(&r);
        assert_eq!(replay(&fitted, &rows).unwrap(), pred);
        let decoded: Vec<Value> = serde_json::Deserializer::from_slice(&pred)
            .into_iter()
            .map(|v| v.unwrap())
            .collect();
        assert_eq!(decoded[0]["speed"].as_array().unwrap().len(), 5);
        assert_eq!(decoded[1], json!({"speed":null}));
        assert!(read(&format!("{text}{r}"), &folds).is_err());
        folds.get_mut("0").unwrap().1 = -1;
        assert!(read(&text, &folds).is_err());
    }
}

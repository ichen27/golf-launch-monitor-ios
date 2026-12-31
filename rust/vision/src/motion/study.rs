//! Matched camera panels. Preserve all no-reads and the simple training
//! median and raw peak comparisons in each group.
use super::*;
use lead::impact::contact::random::Rng;
use lead::spin_evidence::{
    dual::scene::{impact::Delivery, Frame, Renderer},
    simulation::{
        coverage::motion::{Config, MODES, POSES, RATES},
        images::motion::{caps, Capture},
    },
};
use serde_json::json;
fn metrics<const N: usize>(group: &[&Value], baseline: [f64; N], limit: &[f64]) -> Result<Value> {
    let ok = |error: &[f64; N]| error.iter().zip(limit).all(|(a, b)| a <= b);
    let mut raw = 0;
    let mut simple = vec![];
    let mut reads = vec![];
    for row in group {
        let truth: Vec<f64> = serde_json::from_value(row["goal"].clone())?;
        if truth.len() != N {
            return Err("incorrect target size".into());
        }
        let delta = |values: &[f64]| -> Result<[f64; N]> {
            if values.len() != N {
                return Err("incorrect reading size".into());
            }
            Ok(std::array::from_fn(|j| (values[j] - truth[j]).abs()))
        };
        simple.push(delta(&baseline)?);
        if let Some(pred) = serde_json::from_value::<Option<Vec<f64>>>(row["prediction"].clone())? {
            reads.push(delta(&pred)?);
        }
        if let Some(pred) = serde_json::from_value::<Option<Vec<f64>>>(row["raw"].clone())? {
            raw += usize::from(ok(&delta(&pred)?));
        }
    }
    let stat = |data: &[[f64; N]], p: Option<f64>| {
        if data.is_empty() {
            return Value::Null;
        }
        json!((0..N)
            .map(|j| {
                let values = data.iter().map(|v| v[j]).collect::<Vec<_>>();
                let y = if let Some(q) = p {
                    percentile(values, q)
                } else {
                    values.iter().sum::<f64>() / data.len() as f64
                };
                (y * 100.).round_ties_even() / 100.
            })
            .collect::<Vec<_>>())
    };
    let mut v = json!({"attempts":group.len(),"reads":reads.len(),"passed":reads.iter().filter(|r|ok(r)).count(),
        "baseline_passed":simple.iter().filter(|r|ok(r)).count(),"baseline_mae":stat(&simple,None),
        "mae":stat(&reads,None),"median":stat(&reads,Some(0.5)),"p90":stat(&reads,Some(0.9))});
    if N == 2 {
        v["raw_passed"] = json!(raw);
    }
    Ok(v)
}
fn groups<const N: usize>(rows: &[Value], baseline: [f64; N], limits: &[f64]) -> Result<Value> {
    if rows.is_empty() {
        return Err("no evaluation bursts".into());
    }
    let club = N == 3;
    let mut out = json!({});
    let mut add = |key: String, select: &dyn Fn(&Value) -> bool| -> Result<()> {
        let group = rows.iter().filter(|r| select(r)).collect::<Vec<_>>();
        if !group.is_empty() {
            out[key] = metrics(&group, baseline, limits)?;
        }
        Ok(())
    };
    add("all".into(), &|_| true)?;
    let primary = |r: &Value| r["pose"] == json!(POSES[2]) && r["us"] == 200;
    for rate in RATES {
        if club {
            add(rate.to_string(), &|r| primary(r) && r["rate"] == rate)?;
        } else {
            for scale in [2, 4] {
                for mode in MODES {
                    add(format!("{rate}/{}/{mode}", 540 * scale), &|r| {
                        primary(r) && r["rate"] == rate && r["scale"] == scale && r["mode"] == mode
                    })?;
                }
            }
        }
    }
    let standard =
        |r: &Value| r["rate"] == 240 && (club || (r["mode"] == "dots" && r["scale"] == 2));
    for [a, b, c] in POSES {
        for us in [200, 800] {
            add(format!("{a}/{b}/{c}/{us}"), &|r| {
                standard(r) && r["pose"] == json!([a, b, c]) && r["us"] == us
            })?;
        }
    }
    for indoor in [true, false] {
        add(if indoor { "indoor" } else { "outdoor" }.into(), &|r| {
            standard(r) && primary(r) && r["indoor"] == indoor
        })?;
    }
    Ok(out)
}
fn evaluate(
    folder: &Path,
    split: &str,
    club: Option<&club::ClubNet>,
    spin: &spin::SpinNet,
) -> Result<Vec<Value>> {
    if !matches!(split, "dev" | "test") {
        return Err("motion evaluation split mismatch".into());
    }
    let prefix = if club.is_some() { "club" } else { "spin" };
    let mut rows = vec![];
    for file in checked_bursts(folder, prefix, split)? {
        let mut z = Reader::open(&file)?;
        let mut row = json!({"name":file.file_stem().and_then(|s|s.to_str()).ok_or("missing file name")?,"seed":z.integer("seed")?,"indoor":z.bool_array("indoor")?.1[0],"pose":z.vector("pose")?,"rate":z.integer("rate")?,"us":(z.scalar("shutter")?*1e6).round_ties_even() as i64,"goal":z.vector("goal")?});
        if let Some(model) = club {
            let p = model.predict(&club::Burst::read(&mut z)?)?;
            row["centers"] = json!(p.centers);
            row["prediction"] = json!(p.delivery);
        } else {
            let input = spin::Input::read(&mut z)?;
            let p = spin.predict(&input, false)?;
            row["prediction"] = json!(p.selected.filter(|_| p.score >= 0.7));
            row["score"] = json!(p.score);
            row["raw"] = json!(p.raw);
            row["scale"] = json!(input.scale);
            row["mode"] = json!(MODES
                .get((z.integer("mode")? - 1) as usize)
                .ok_or("bad optical marking")?);
        }
        rows.push(row);
    }
    Ok(rows)
}
pub fn archived(folder: &Path, weights: &Path, out: &Path) -> Result<Value> {
    let meta = read(&folder.join("coverage.json"))?;
    let split = meta["split"].as_str().ok_or("missing evaluation split")?;
    let club = club::ClubNet::load(&weights.join("club.pt"))?;
    let spin = spin::SpinNet::load(&weights.join("spin.pt"))?;
    let clubs = evaluate(folder, split, Some(&club), &spin)?;
    let spins = evaluate(folder, split, None, &spin)?;
    let report = json!({"club":groups(&clubs,club.baseline(),&[3.])?,"spin":groups(&spins,spin.baseline(),&[300.,5.])?});
    let prefix = folder
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("missing motion folder")?;
    for (name, rows) in [("club", clubs), ("spin", spins)] {
        fs::write(
            weights.join(format!("{prefix}-{name}.json")),
            serde_json::to_vec(&rows)?,
        )?;
    }
    fs::write(out, format!("{report:#}\n"))?;
    Ok(report)
}
pub fn markers(weights: &Path) -> Result<Value> {
    let model = spin::SpinNet::load(weights)?;
    let renderer = Renderer::new(112, 112, true)?;
    let mut report = json!({});
    for (n, lo, hi) in [
        (0, 0, 0),
        (34, 6, 9),
        (24, 6, 9),
        (12, 6, 9),
        (34, 4, 5),
        (34, 1, 2),
    ] {
        let name = if n == 0 {
            "printed reference".to_owned()
        } else {
            format!("{n} dots {lo}-{hi} mm")
        };
        let mut errors = Vec::new();
        for i in 0..120 {
            let seed = 1230100 + i;
            let delivery = Delivery::new(seed, false)?;
            let cap = caps(n, lo as f64, hi as f64, 7800 + (i % 12) as u64)?;
            renderer.marker_caps(&cap)?;
            let setup = Config {
                pose: POSES[4],
                rate: 240,
                scale: 2,
                mode: if n == 0 { 3 } else { 4 },
                shutter: 0.0002,
            };
            let capture = Capture {
                renderer: &renderer,
                swing: &delivery.swing,
                setup,
                frame: Frame {
                    indoor: i % 2 == 1,
                    seed,
                    ..Frame::default()
                },
            };
            let burst = capture.spin(&mut Rng::new(seed as u64 + 1))?;
            let p = model.predict(
                &spin::Input {
                    burst,
                    pose: setup.pose,
                    rate: 240,
                    scale: 2,
                },
                false,
            )?;
            let error = p.selected.filter(|_| p.score >= 0.7).map(|[r, a]| {
                [
                    (r - delivery.launch[3]).abs(),
                    (a - delivery.launch[4]).abs(),
                ]
            });
            errors.push(error);
        }
        report[name] = json!({"attempts":errors.len(),"reads":errors.iter().flatten().count(),"passed":errors.iter().flatten().filter(|[r,a]|*r<=300.&&*a<=5.).count(),"errors_rpm_deg":errors});
    }
    Ok(report)
}
#[test]
fn no_read_keeps_denominator_and_unranked_candidate() -> Result<()> {
    let rows = vec![
        json!({"goal":[4800,1],"prediction":null,"raw":[4800,0]}),
        json!({"goal":[4600,5],"prediction":[4750,6],"raw":[9000,5]}),
    ];
    let r = groups(&rows, [4700., 4.], &[300., 5.])?;
    let all = &r["all"];
    assert_eq!(all["attempts"], 2);
    assert_eq!(all["reads"], 1);
    assert_eq!(all["passed"], 1);
    assert_eq!(all["raw_passed"], 1);
    assert_eq!(all["baseline_passed"], 2);
    Ok(())
}

//! Separate side-view geometry diagnostic. Reviewed centres replace all
//! detections, with no supplied diameter and equal confidence.
use super::{
    digest,
    field::{self, id},
    fs, geometry, json, list, number, read, string, write, BTreeMap, Path, Result, Value,
};

fn jobs(rows: &[Value], centers: &Path) -> Result<Vec<(i64, Value)>> {
    let mut eligible = Vec::new();
    for row in rows {
        if matches!(row["view"].as_str(), Some("lead" | "trail")) && row.get("input").is_some() {
            eligible.push(row.clone());
        }
    }
    let positions = field::centers(&eligible, centers)?;
    let mut jobs = Vec::new();
    for row in eligible {
        let i = id(&row)?;
        let mut request = row["input"].clone();
        if !request.is_object() {
            return Err("invalid solver input".into());
        }
        let mut obs = Vec::new();
        if let Some(points) = positions.get(&i) {
            for (&k, p) in points {
                let t = number(&row["pts"][k + 2])? / field::TIMEBASE;
                obs.push(json!([t, p.x, p.y, 0, 1]));
            }
            obs.sort_by(|a, b| a[0].as_f64().unwrap().total_cmp(&b[0].as_f64().unwrap()));
        }
        request["observations"] = Value::Array(obs);
        jobs.push((i, request));
    }
    Ok(jobs)
}

fn diagnostic(
    rows: &[Value],
    matches: &Path,
    jobs: &[(i64, Value)],
    results: &[Value],
) -> Result<Value> {
    let refs = field::csv_rows(matches)?;
    let mut map = BTreeMap::new();
    for (r, reference) in field::paired(rows, &refs)? {
        map.insert(id(r)?, reference);
    }
    if jobs.len() != results.len() {
        return Err("incomplete solver results".into());
    }
    let mut report = json!({});
    for view in ["trail", "lead"] {
        let mut attempts = 0;
        let mut tentative = 0;
        let mut accepted = Vec::new();
        for ((i, input), fit) in jobs.iter().zip(results) {
            if input["id"] != fit["id"] {
                return Err("reordered solver output".into());
            }
            let row = map.get(i).ok_or("unmatched bearings")?;
            if string(&row["camera"])?.to_lowercase() != view {
                continue;
            }
            attempts += 1;
            match string(&fit["result"])? {
                "tentative" => tentative += 1,
                "resolved" => {
                    let target = field::truth(row)?;
                    if target.contains(&None) {
                        return Err("incomplete bearings reference".into());
                    }
                    accepted.push(json!({"error":field::delta(&fit["velocity"],target)?}));
                }
                "noFit" => {}
                _ => return Err("unknown fit status".into()),
            }
        }
        report[view] = json!({"attempts":attempts,"resolved":accepted.len(),"tentative":tentative,"errors":field::errors(&accepted.iter().collect::<Vec<_>>(),"error")?});
    }
    Ok(report)
}

pub fn run(args: &[String]) -> Result<()> {
    let [panel, centers, bridge, matches, out] = args else {
        return Err(
            "expected flight-bearings PANEL CENTERS.csv BRIDGE MATCHES.csv NEW_OUTPUT".into(),
        );
    };
    let (panel, centers, binary, matches, out) = (
        Path::new(panel),
        Path::new(centers),
        Path::new(bridge),
        Path::new(matches),
        Path::new(out),
    );
    let inputs = panel.join("predictions.json");
    let receipt = read(&panel.join("freeze.json"))?;
    if receipt["bridge"] != digest(binary)? || receipt["predictions"] != digest(&inputs)? {
        return Err("changed solver or replay".into());
    }
    let data = read(&inputs)?;
    let rows = list(&data)?;
    let jobs = jobs(rows, centers)?;
    let results = geometry(
        binary,
        &jobs.iter().map(|(_, r)| r.clone()).collect::<Vec<_>>(),
    )?;
    fs::create_dir(out)?;
    let target = out.join("predictions.json");
    write(&target, &json!(results))?;
    let panel = diagnostic(rows, matches, &jobs, &results)?;
    let summary = json!({"panel":panel,"centers":digest(centers)?,"matches":digest(matches)?,
        "bridge":digest(binary)?,"source":digest(&inputs)?,"predictions":digest(&target)?});
    write(&out.join("diagnostic.json"), &summary)?;
    println!("{}", serde_json::to_string_pretty(&panel)?);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reviewed_centres_replace_pixels_without_inventing_a_diameter() -> Result<()> {
        let rows = [
            json!({"id":7,"view":"lead","pts":(-2..25).map(|k|250*k).collect::<Vec<_>>(),
            "input":{"id":"7","height":0.9,"observations":[[0.05,100,100,18,0.9]]}}),
        ];
        let tmp = tempfile::tempdir()?;
        let marks = tmp.path().join("marks.csv");
        let set = |body: &str| {
            fs::write(
                &marks,
                format!("sim_index,angle,after_marker_frames,x_960,y_540\n{body}\n"),
            )
        };
        set("7,Lead,6,415,337")?;
        let requests = jobs(&rows, &marks)?;
        assert_eq!(
            requests[0].1["observations"],
            json!([[0.025, 415., 337., 0, 1]])
        );
        assert_eq!(requests[0].1["height"], 0.9);
        assert_eq!(rows[0]["input"]["observations"][0][3], 18);
        for bad in [
            "7,Lead,6,415,337\n7,Lead,6,415,337",
            "7,Trail,6,415,337",
            "7,Lead,0,415,337",
        ] {
            set(bad)?;
            assert!(jobs(&rows, &marks).is_err());
        }
        Ok(())
    }
    #[test]
    #[ignore = "requires LEAD_PACKAGE and original field study"]
    fn archived_side_view_diagnostic() -> Result<()> {
        let visit = super::super::tests::visit();
        let field = super::super::tests::expansion().join("Field");
        let data = read(&field.join("v2-paired/predictions.json"))?;
        let rows = list(&data)?;
        let jobs = jobs(rows, &visit.join("Analysis/centers.csv"))?;
        let record = read(&field.join("bearings/predictions.json"))?;
        let report = diagnostic(rows, &visit.join("Shot-matches.csv"), &jobs, list(&record)?)?;
        super::super::compare(
            &report,
            &read(&field.join("bearings/diagnostic.json"))?["panel"],
            "bearings",
        );
        Ok(())
    }
}

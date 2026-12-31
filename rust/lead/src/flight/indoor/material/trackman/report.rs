use super::*;
const LABELS: [&str; 12] = [
    "speed_mph",
    "loft_deg",
    "direction_deg",
    "spin_rpm",
    "axis_deg",
    "forward_m",
    "right_m",
    "peak_m",
    "hang_s",
    "descent_deg",
    "total_forward_m",
    "total_right_m",
];
const DELIVERY: [(&str, &str); 9] = [
    ("speed_mph", "clubSpeed"),
    ("attack_deg", "attack"),
    ("path_deg", "path"),
    ("face_deg", "face"),
    ("loft_deg", "dynamicLoft"),
    ("offset_mm", "side"),
    ("height_mm", "height"),
    ("dynamic_lie_deg", "dynamicLie"),
    ("swing_radius_m", "swingRadius"),
];
const INDEX: [&str; 3] = ["shot", "source", "row"];
fn columns(launch: &Value, target: &Value, total: &Value) -> [Value; 12] {
    [
        &launch["speed"],
        &launch["loft"],
        &launch["direction"],
        &launch["spin"],
        &launch["axis"],
        &target["forward"],
        &target["right"],
        &target["peak"],
        &target["hang"],
        &target["descent"],
        &total["forward"],
        &total["right"],
    ]
    .map(Clone::clone)
}
fn predicted(shot: &Value) -> Result<[Value; 12]> {
    let ground = event(shot, "ground")?;
    let incoming = point(&ground["incoming"])?;
    let first = point(&ground["position"])?;
    let total = point(
        shot["positions_m"]
            .as_array()
            .and_then(|p| p.last())
            .ok_or("missing final position")?,
    )?;
    Ok(columns(
        &shot["launch"],
        &json!({"forward":first.x,"right":first.y,"peak":shot["summary"]["apexM"],"hang":ground["time"],"descent":(-incoming.z).atan2(incoming.truncate().length()).to_degrees()}),
        &json!({"forward":total.x,"right":total.y}),
    ))
}
fn indexed(record: &Value) -> Value {
    json!({"shot":record["shot"],"source":record["source"],"row":record["row"]})
}
pub(super) fn compare(record: &Value, launch: &Value, club: Option<&Value>) -> Result<Value> {
    let mut row = indexed(record);
    let delivery = &record["delivery"];
    row["club"] = record["club"].clone();
    row["club_status"] = json!(if club.is_some() {
        "available"
    } else if !delivery.is_null() {
        "out_of_bounds"
    } else {
        "missing"
    });
    if let Some(setup) = record.get("setupId") {
        row["setup_id"] = setup.clone();
        row["face_frame"] = json!("strike");
        row["ball_radius_m"] = launch["properties"]["ball"]["radiusM"].clone();
        for (i, k) in ["normal", "toe", "up"].iter().enumerate() {
            row[format!("pre_{k}_rad_s")] = delivery["headOmegaRadS"][i].clone();
        }
    }
    for (k, name) in DELIVERY {
        row[format!("delivery_{k}")] = delivery[name].clone()
    }
    let input = columns(&record["launch"], &record["target"], &record["total"]);
    for (source, values) in [
        ("tm", Some(input)),
        ("launch", Some(predicted(launch)?)),
        ("club", club.map(predicted).transpose()?),
    ] {
        for (i, key) in LABELS.iter().enumerate() {
            row[format!("{source}_{key}")] =
                values.as_ref().map(|v| v[i].clone()).unwrap_or_default()
        }
    }
    Ok(row)
}

fn table(path: &Path, extra: &[&str], rows: &[Value], details: bool) -> Result<()> {
    let mut fields = INDEX
        .iter()
        .chain(extra)
        .map(|s| s.to_string())
        .collect::<Vec<_>>();
    if details {
        if rows[0].get("setup_id").is_some() {
            fields.extend(
                [
                    "setup_id",
                    "face_frame",
                    "ball_radius_m",
                    "pre_normal_rad_s",
                    "pre_toe_rad_s",
                    "pre_up_rad_s",
                ]
                .map(str::to_owned),
            )
        }
        fields.extend(DELIVERY.map(|(k, _)| format!("delivery_{k}")));
        for prefix in ["tm", "launch", "club"] {
            fields.extend(LABELS.map(|k| format!("{prefix}_{k}")))
        }
    }
    let mut csv = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(fs::File::create_new(path)?);
    csv.write_record(&fields)?;
    for row in rows {
        csv.write_record(fields.iter().map(|k| match &row[k] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            v => v.to_string(),
        }))?;
    }
    csv.flush()?;
    Ok(())
}
fn counts(rows: &[Value], key: &str) -> BTreeMap<String, usize> {
    let mut result = BTreeMap::new();
    for label in rows.iter().filter_map(|r| r[key].as_str()) {
        *result.entry(label.to_owned()).or_default() += 1;
    }
    result
}
#[derive(Default)]
pub(super) struct Summary {
    pub revision: String,
    pub radii: BTreeSet<u64>,
    pub rows: Vec<Value>,
    pub contacts: BTreeMap<String, Value>,
    pub counts: BTreeMap<&'static str, usize>,
}
impl Summary {
    pub fn save(
        mut self,
        out: &Path,
        records: &[Value],
        mut source: Value,
        profile: &Value,
        setups: Option<&equipment::Setups>,
    ) -> Result<Value> {
        table(
            &out.join("Replay.csv"),
            &["club", "club_status"],
            &self.rows,
            true,
        )?;
        let mut notes = String::new();
        if let Some(air) = profile.get("rangeAir") {
            source["range_air_version"] = air["version"].clone();
            notes.push_str("The optional range air profile models normalized range results using each path's own launch.\n");
        }
        if let Some(impact) = profile.get("impactResponse") {
            source["impact_response_version"] = impact["version"].clone();
            notes.push_str("Only Club uses the delivery-dependent calibration before contact.\n");
        }
        if !self.contacts.is_empty() {
            self.counts.insert("ClubContact", self.contacts.len());
            write(&out.join("ClubContact.json"), &json!(self.contacts))?;
            notes.push_str(
                "ClubContact.json maps Replay.csv shot numbers to simulated contact information.\n",
            );
        }
        let excluded = records
            .iter()
            .filter(|r| !r["reason"].is_null())
            .cloned()
            .collect::<Vec<_>>();
        if !excluded.is_empty() {
            table(&out.join("Excluded.csv"), &["reason"], &excluded, false)?
        }
        let radius = (self.radii.len() == 1).then(|| f64::from_bits(*self.radii.first().unwrap()));
        let mut report = json!({"review_only":true,"base":"coupled-7i-1","engine_sha256":self.revision,"ball_radius_m":radius,
            "profile":source,"counts":self.counts,"excluded":counts(&excluded,"reason"),"club_status":counts(&self.rows,"club_status")});
        let mut corrections = Vec::new();
        for row in records {
            if let Some(change) = row.get("club_correction") {
                let mut audit = indexed(row);
                for k in [
                    "expected_club",
                    "replacement_club",
                    "evidence",
                    "map_sha256",
                ] {
                    audit[k] = change[k].clone()
                }
                audit["club_status"] = if row["reason"].is_null() {
                    self.rows
                        .iter()
                        .find(|r| r["shot"] == row["shot"])
                        .ok_or("missing club result")?["club_status"]
                        .clone()
                } else {
                    row["reason"].clone()
                };
                corrections.push(audit);
            }
        }
        if !corrections.is_empty() {
            table(
                &out.join("ClubCorrections.csv"),
                &[
                    "expected_club",
                    "replacement_club",
                    "evidence",
                    "map_sha256",
                    "club_status",
                ],
                &corrections,
                false,
            )?;
            report["club_corrections"] = json!({"count":corrections.len(),"club_status":counts(&corrections,"club_status"),"evidence":counts(&corrections,"evidence"),"map_sha256":corrections.iter().filter_map(|r|r["map_sha256"].as_str()).collect::<BTreeSet<_>>()});
            notes.push_str("ClubCorrections.csv lists original and corrected clubs, evidence categories and status. Replay.csv uses the corrections.\n");
        }
        if let Some(setups) = setups {
            for (id, n) in counts(&self.rows, "setup_id") {
                let setup = &setups[&id];
                let mut detail = equipment::metadata(setup)?;
                detail["shots"] = json!(n);
                detail["ball_radius_m"] = setup["ball"]["radiusM"].clone();
                report["equipment"][id] = detail;
            }
            report["face_frame"] = json!("strike");
            notes.push_str("Review.json lists equipment by setup_id and user-supplied evidence. Face and loft use the strike frame.\n");
        }
        let size = radius
            .map(|r| format!("The simulated ball is {} mm in diameter.", r * 2000.))
            .unwrap_or_else(|| "Use ball_radius_m in Replay.csv for each ball.".into());
        write(&out.join("Review.json"), &report)?;
        fs::write(out.join("README.txt"),format!("Private range review. Extract the complete folder before opening a stage.\nChoose a shot in Replay.csv. In Omniverse, open Matched/NNNN.usdc with /World/Follow and play at 240 time codes per second from zero.\nOpen Compare/NNNN.usdc with /World/Overview to see all paths. White shows Matched, cyan shows Launch, and orange shows Club where available. White and gold rings mark landing and total where known.\nOnly the overview enlarges markers. {size}\nMatched uses normalized launch, peak, flight time, descent and landing. Apex time and intermediate points are inferred. Playback stops at landing.\nLaunch uses normalized ball data. Club uses raw delivery alone. Both simulate a flat fairway through rest with the same Arc Lab engine. Recorded bounce times and swing motion are unavailable. Leave rigid-body simulation off.\nRight is positive in CSV and negative Y in USD. Heights are relative to launch.\nThese results may overlap calibration data. Exclude them from training and evaluation.\n{notes}See venue/SOURCES.md for material credits and Review.json for provenance.\n"))?;
        Ok(report)
    }
}

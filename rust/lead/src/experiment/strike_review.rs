//! Post-prediction review only. A measurement can be missing, and a shot
//! outcome, a physical part and a marked position are independent fields.
use super::*;
use std::fmt::Write;
mod crops;
pub use crops::frames;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Note {
    input_sha256: String,
    shot: String,
    source: String,
    surface: String,
    outcome: String,
    toe_mm: Option<f64>,
    high_mm: Option<f64>,
    along_shaft_mm: Option<f64>,
}

impl Note {
    fn xy(&self) -> Option<[f64; 2]> {
        Some([self.toe_mm?, self.high_mm?])
    }
    fn validate(&self) -> Result<()> {
        let has_data = !self.surface.is_empty()
            || !self.outcome.is_empty()
            || self.xy().is_some()
            || self.along_shaft_mm.is_some();
        let whiff = self.outcome == "whiff";
        if self.toe_mm.is_some() != self.high_mm.is_some()
            || self
                .xy()
                .is_some_and(|xy| !xy.into_iter().all(f64::is_finite))
            || self.along_shaft_mm.is_some_and(|v| {
                !v.is_finite() || !matches!(self.surface.as_str(), "hosel" | "shaft" | "grip")
            })
            || (whiff && (!self.surface.is_empty() || self.xy().is_some()))
            || !matches!(
                self.surface.as_str(),
                "" | "face"
                    | "leading_edge"
                    | "heel_edge"
                    | "toe_edge"
                    | "top_edge"
                    | "sole"
                    | "back"
                    | "crown"
                    | "hosel"
                    | "shaft"
                    | "grip"
            )
            || !matches!(
                self.outcome.as_str(),
                "" | "top" | "thin" | "sky" | "shank" | "whiff" | "other" | "normal"
            )
            || !matches!(
                self.source.as_str(),
                "" | "impact_mark" | "video_review" | "player_report" | "monitor" | "other"
            )
            || (has_data && self.source.is_empty())
        {
            return Err(format!(
                "check evidence, paired coordinates or tags on shot {}",
                self.shot
            )
            .into());
        }
        Ok(())
    }
}
struct Row {
    note: Note,
    model: Option<[f64; 2]>,
    reference: Option<[f64; 2]>,
    evidence: Value,
}
fn rows(input: &Value, hash: &str) -> Result<Vec<Row>> {
    let mut rows = vec![];
    let strike = &input["flight_features"]["strike"];
    let mut add = |id: &str, model, reference, info: Value| -> Result<()> {
        if id.is_empty() || !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_') {
            return Err("invalid shot key".into());
        }
        rows.push(Row {
            note: Note {
                input_sha256: hash.into(),
                shot: id.into(),
                ..Default::default()
            },
            model,
            reference,
            evidence: info,
        });
        Ok(())
    };
    if strike["schema"] == "lead-strike-comparison-v1" {
        for (id, s) in strike["shots"].as_object().ok_or("no reference rows")? {
            add(
                id,
                serde_json::from_value(s["estimated_mm"].clone())?,
                serde_json::from_value(s["reference_mm"].clone())?,
                Value::Null,
            )?;
        }
    } else if input["schema"] == "lead-contact-controls-v1" {
        for c in input["cases"].as_array().ok_or("no controls")? {
            let id = format!("{}_{}", string(&c["head"])?, string(&c["case"])?);
            let t = &c["first_touch"];
            add(
                &id,
                None,
                Some([
                    t["toe_mm"].as_f64().ok_or("toe")?,
                    t["high_mm"].as_f64().ok_or("height")?,
                ]),
                t.clone(),
            )?;
        }
    } else {
        let mut inspect = |id: &str, p: &Value| -> Result<()> {
            let s = &p["observations"]["strike"];
            if s["schema"] != "lead-wide-strike-v1" {
                return Err("requires a wide strike report".into());
            }
            let location = &s["learned_location"];
            let xy = if location.is_null() {
                None
            } else {
                Some([
                    location["toe_mm"].as_f64().ok_or("missing toe")?,
                    location["high_mm"].as_f64().ok_or("missing high")?,
                ])
            };
            add(id, xy, None, s.clone())
        };
        if let Some(shots) = input["shots"].as_object() {
            for (key, shot) in shots {
                inspect(key, &shot["marked"])?;
            }
        } else {
            inspect("burst", &input["prediction"])?;
        }
    }
    if rows.is_empty() {
        return Err("empty strike input".into());
    }
    Ok(rows)
}

fn attach(rows: &mut [Row], csv: &[u8]) -> Result<()> {
    let mut ids = BTreeSet::new();
    for note in csv::ReaderBuilder::new()
        .trim(csv::Trim::All)
        .from_reader(csv)
        .deserialize::<Note>()
    {
        let note = note?;
        note.validate()?;
        let row = rows
            .iter_mut()
            .find(|r| r.note.shot == note.shot && r.note.input_sha256 == note.input_sha256)
            .ok_or("unknown shot or notes belong to a different recording")?;
        if !ids.insert(note.shot.clone()) {
            return Err("duplicate strike note".into());
        }
        row.note = note;
    }
    if ids.len() != rows.len() {
        return Err("missing review rows, preserve blank attempts".into());
    }
    Ok(())
}

pub fn run(path: &Path, dir: &Path, notes: Option<&Path>) -> Result<()> {
    let bytes = fs::read(path)?;
    let data: Value = serde_json::from_slice(&bytes)?;
    let mut rows = rows(&data, &sha(&bytes))?;
    if let Some(p) = notes {
        attach(&mut rows, &fs::read(p)?)?;
    }
    let synthetic = data["schema"] == "lead-contact-controls-v1";
    let mut csv = csv::Writer::from_writer(vec![]);
    let mut details = vec![];
    for row in &rows {
        csv.serialize(&row.note)?;
        details.push(json!({"manual_note":row.note,"model_mm":row.model,"reference_mm":row.reference,"evidence":row.evidence}));
    }
    let art = sheet(&rows, synthetic, &data["guides"])?;
    fs::create_dir(dir)?;
    fs::write(dir.join("notes.csv"), csv.into_inner()?)?;
    fs::write(dir.join("strikes.svg"), art)?;
    save(
        &dir.join("review.json"),
        &json!({"schema":"lead-strike-review-v1","synthetic_only":synthetic,
        "input_sha256":sha(&bytes),"shots":details}),
    )?;
    println!("{} attempts preserved", rows.len());
    Ok(())
}

fn sheet(rows: &[Row], synthetic: bool, guides: &Value) -> Result<String> {
    let kind = if synthetic {
        "Synthetic contact controls"
    } else {
        "Lead camera review"
    };
    let source = if synthetic {
        "Mesh contact"
    } else {
        "Monitor reference"
    };
    let count = rows.len();
    let height = 690 + count * 29;
    let mut s = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="1100" height="{height}" viewBox="0 0 1100 {height}">
<title>Dimple · {kind}</title>
<rect width="1100" height="{height}" fill="#f6f5f0"/>
<g font-family="Helvetica Neue, Arial, sans-serif" fill="#15332e">
<text x="54" y="49" font-size="15" font-weight="bold" letter-spacing="3">DIMPLE   /   STRIKE LOCATION</text>
<text x="54" y="103" font-size="39" font-weight="bold">{kind}</text>
<text x="54" y="137" font-size="17">Coordinates in millimeters from face center. Right is toe. Up is high. Empty fields remain unknown.</text>
<rect x="52" y="161" width="996" height="400" rx="18" fill="white"/>
<text x="82" y="198" font-size="20" font-weight="bold">Whole contact area</text>
<text x="590" y="198" font-size="20" font-weight="bold">Near the face</text>
<path d="M550 186V535" stroke="#dedfd9"/>
"##
    );
    let all = rows
        .iter()
        .flat_map(|r| [r.model, r.reference, r.note.xy()].into_iter().flatten());
    let extent = all
        .flat_map(|p| p.into_iter())
        .map(f64::abs)
        .fold(100., f64::max);
    let half = if extent > 1e10 {
        extent
    } else {
        (extent / 25.).ceil() * 25.
    };
    for (cx, radius) in [(295., half), (800., 60.)] {
        let z = 135. / radius;
        for i in -2..=2 {
            let k = i as f64 * 0.5;
            let x = cx + k * 135.;
            let y = 366. - k * 135.;
            let color = if i == 0 { "#718b82" } else { "#e3e7e2" };
            let u = radius * k;
            writeln!(
                s,
                r#"<path d="M{x} 231V501 M{} {y}h270" stroke="{color}" fill="none"/><g font-size="13" fill="rgb(78,96,89)"><text x="{x}" y="522" text-anchor="middle">{u}</text><text x="{}" y="{}" text-anchor="end">{u}</text></g>"#,
                cx - 135.,
                cx - 147.,
                y + 4.
            )?;
        }
        if synthetic && guides.is_object() {
            for (id, color, dash) in [("tsi3", "#245568", "none"), ("pro241", "#866b4b", "5 4")] {
                let convert = |key: &str| -> Result<String> {
                    let points: Vec<[f64; 2]> = serde_json::from_value(guides[id][key].clone())?;
                    Ok(points
                        .iter()
                        .map(|[x, y]| format!("{:.2},{:.2}", cx + z * x, 366. - z * y))
                        .collect::<Vec<_>>()
                        .join(" "))
                };
                writeln!(
                    s,
                    r#"<polygon points="{}" fill="{color}" fill-opacity="0.045" stroke="{color}" stroke-width="1.6" stroke-dasharray="{dash}"/>"#,
                    convert("rim_mm")?
                )?;
                if radius > 60. {
                    writeln!(
                        s,
                        r#"<polyline points="{}" fill="none" stroke="{color}" stroke-width="4" stroke-linecap="round" stroke-dasharray="{dash}"/>"#,
                        convert("shaft_mm")?
                    )?;
                }
            }
            if radius > 60. {
                s.push_str(r##"<g font-size="15" fill="#394e4c"><text x="262" y="258">Shaft</text><text x="106" y="342">Hosel</text><path d="M214 252h39 M151 339h46l52 16" stroke="#78958b" fill="none"/><text x="328" y="442" fill="#245568">—  Driver</text><text x="328" y="466" fill="#866b4b">- -  Iron</text></g>"##);
            }
        }
        for r in rows {
            let label = &r.note.shot;
            for (i, p) in [r.reference, r.model, r.note.xy()].into_iter().enumerate() {
                if let Some([x, y]) = p.filter(|a| a[0].abs() <= radius && a[1].abs() <= radius) {
                    let (u, v) = (cx + x * z, 366. - y * z);
                    let style = [
                        r##"r="6" fill="none" stroke="#167b69" stroke-width="2.5""##,
                        r##"r="3.8" fill="#d26725""##,
                        r##"r="8" fill="none" stroke="#5448b9" stroke-width="2""##,
                    ][i];
                    writeln!(
                        s,
                        r#"<circle cx="{u:.3}" cy="{v:.3}" {style}><title>{label} ({x:.1}, {y:.1}) mm</title></circle>"#
                    )?;
                }
            }
        }
    }
    writeln!(
        s,
        r##"<g font-size="16"><text x="78" y="595" fill="#167b69">○  {source}</text><text x="325" y="595" fill="#bc5418">●  Model estimate</text><text x="558" y="595" fill="#5448b9">○  Reviewed position</text><text x="1014" y="595" text-anchor="end">{count} attempts</text></g>
<g font-size="14" font-weight="bold"><text x="62" y="642">SHOT</text><text x="339" y="642">MODEL  (x, y)</text><text x="501" y="642">REFERENCE</text><text x="666" y="642">REVIEW</text><text x="823" y="642">SURFACE / OUTCOME</text></g>"##
    )?;
    let pair =
        |v: Option<[f64; 2]>| v.map_or_else(|| "—".to_owned(), |[x, y]| format!("{x:.1}, {y:.1}"));
    for (i, r) in rows.iter().enumerate() {
        let y = 671 + i * 29;
        let n = &r.note;
        let tag = if synthetic {
            r.evidence["surface"].as_str().unwrap_or("").to_owned()
        } else {
            [n.surface.as_str(), n.outcome.as_str()]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" / ")
        };
        let tag = if let Some(v) = n.along_shaft_mm {
            format!("{tag} · {v:.0} mm")
        } else {
            tag
        };
        let label = if tag.is_empty() {
            "—".to_owned()
        } else {
            tag.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let id = n.shot.replace('_', " ");
        writeln!(
            s,
            r##"<path d="M55 {}H1045" stroke="#dfe3dc"/><g font-size="15"><text x="62" y="{y}">{id}</text><text x="339" y="{y}">{}</text><text x="501" y="{y}">{}</text><text x="666" y="{y}">{}</text><text x="823" y="{y}">{label}</text></g>"##,
            y - 19,
            pair(r.model),
            pair(r.reference),
            pair(n.xy())
        )?;
    }
    s.push_str("</g></svg>\n");
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn burst() -> Value {
        json!({"prediction":{"observations":{"strike":{"schema":"lead-wide-strike-v1","learned_location":null}}}})
    }
    const HEADER: &str = "input_sha256,shot,source,surface,outcome,toe_mm,high_mm,along_shaft_mm\n";
    #[test]
    fn wide_coordinates_and_manual_notes_survive_a_missed_launch() {
        let mut r = rows(&burst(), "abcd").unwrap();
        attach(
            &mut r,
            format!("{HEADER}abcd,burst,impact_mark,shaft,shank,-183.5,232,265\n").as_bytes(),
        )
        .unwrap();
        assert_eq!(r[0].note.xy(), Some([-183.5, 232.]));
        assert_eq!(r[0].note.along_shaft_mm, Some(265.));
        assert!(r[0].model.is_none());
        let svg = sheet(&r, false, &Value::Null).unwrap();
        assert!(svg.contains("-183.5, 232.0"));
        assert!(svg.contains(">250</text>"));
        assert!(svg.contains("shaft / shank · 265 mm"));
    }
    #[test]
    fn a_known_outcome_does_not_invent_a_position_or_surface() {
        let mut r = rows(&burst(), "abcd").unwrap();
        attach(
            &mut r,
            format!("{HEADER}abcd,burst,player_report,,top,,,\n").as_bytes(),
        )
        .unwrap();
        assert_eq!(r[0].note.outcome, "top");
        assert!(r[0].note.xy().is_none());
        assert!(r[0].note.surface.is_empty());
    }
    #[test]
    fn reject_conflicting_incomplete_or_foreign_notes() {
        for note in [
            "",
            "abcd,burst,,shaft,,,,",
            "other,burst,impact_mark,face,normal,1,2,",
            "abcd,burst,player_report,face,whiff,,,",
            "abcd,burst,video_review,face,thin,,3,",
            "abcd,burst,impact_mark,face,,NaN,0,",
            "abcd,burst,impact_mark,face,,1,2,45",
            "abcd,burst,impact_mark,face,,1,2,\nabcd,burst,impact_mark,face,,3,4,",
        ] {
            let mut r = rows(&burst(), "abcd").unwrap();
            assert!(
                attach(&mut r, format!("{HEADER}{note}\n").as_bytes()).is_err(),
                "{note}"
            );
        }
    }
}

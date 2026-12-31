//! Normalize and replay range shots. The Matched path is for playback.
//! Launch and Club receive independent inputs. No target landmarks are sent
//! to the solver and no source measurement identifier enters the review.
use super::*;
use crate::video_club::export::save;
use std::collections::{BTreeMap, BTreeSet};
pub mod inputs;
pub mod kit;
pub mod landmarks;
pub mod range;
mod report;
pub mod stage;
#[cfg(test)]
mod tests;

type Simulations = (String, Vec<(Value, Option<Value>)>);
fn payload(records: &[Value], profile: &Value) -> Result<Value> {
    let setups = equipment::registry(&profile["golfStudy"])?;
    let (records, _) = equipment::assign(records, setups.as_ref(), None, false)?;
    let mut requests = Vec::new();
    for mode in ["launch", "delivery"] {
        for row in &records {
            if mode == "delivery" && row["delivery"].is_null() {
                continue;
            }
            let mut input = json!({});
            input[mode] = row[mode].clone();
            if setups.is_some() {
                input["setupId"] = row["setupId"].clone()
            }
            requests.push(input)
        }
    }
    let mut out = json!({"requests":requests});
    for (key, alias) in [
        ("golfStudy", "study"),
        ("rangeAir", "rangeAir"),
        ("impactResponse", "impactResponse"),
    ] {
        if let Some(value) = profile.get(key) {
            out[alias] = value.clone()
        }
    }
    Ok(out)
}
pub fn forward(arc: &Path, records: &[Value], profile: &Value) -> Result<Simulations> {
    simulate_batch(arc, records, profile, None)
}
fn simulate_batch(
    arc: &Path,
    records: &[Value],
    profile: &Value,
    study: Option<&[u8]>,
) -> Result<Simulations> {
    let mut request = payload(records, profile)?;
    let mut result = if let Some(bytes) = study {
        // impact-response-v1 binds its study with JSON.stringify. The
        // property order in the private calibration is part of that digest.
        // Only splice the exact, parsed and validated object supplied by the study.
        let source = request
            .as_object_mut()
            .unwrap()
            .remove("study")
            .ok_or("missing impact study")?;
        if !source.is_object() || parse(bytes)? != source {
            return Err("impact study changed while loading".into());
        }
        let mut body = serde_json::to_vec(&request)?;
        body.pop();
        body.extend_from_slice(br#","study":"#);
        body.extend_from_slice(bytes);
        body.push(b'}');
        engine_request(arc, "trackman_forward.mjs", &body, 90)?
    } else {
        engine(arc, "trackman_forward.mjs", &request, 90)?
    };
    let revision = result["revision"]
        .as_str()
        .ok_or("missing Arc Lab revision")?
        .to_owned();
    let pending = request["requests"].as_array().unwrap();
    let Value::Array(mut sims) = result["simulations"].take() else {
        return Err("invalid Arc Lab response".into());
    };
    if sims.len() != pending.len() {
        return Err("unexpected Arc Lab simulation count".into());
    }
    for (input, sim) in pending.iter().zip(&sims) {
        if !sim.is_null()
            && (sim["fps"] != 240 || input.get("setupId").is_some_and(|id| sim["setupId"] != *id))
        {
            return Err("unexpected Arc Lab clock or equipment".into());
        }
    }
    let mut clubs = sims.split_off(records.len()).into_iter();
    let mut output = Vec::new();
    for (record, launch) in records.iter().zip(sims) {
        if launch.is_null() {
            return Err("missing launch simulation".into());
        }
        let club = if record["delivery"].is_null() {
            None
        } else {
            clubs.next().filter(|s| !s.is_null())
        };
        output.push((launch, club))
    }
    Ok((revision, output))
}

#[derive(Default)]
pub struct Options<'a> {
    pub study: Option<&'a Path>,
    pub map: Option<&'a Path>,
    pub range_air: Option<&'a Path>,
    pub impact_response: Option<&'a Path>,
}
pub fn bake(
    release: &Path,
    arc: &Path,
    output: &Path,
    records: &[Value],
    options: &Options<'_>,
) -> Result<Value> {
    if records.iter().all(|r| !r["reason"].is_null()) {
        return Err("no eligible normalized range shots".into());
    }
    let release = release.canonicalize()?;
    let output = destination(output, &release)?;
    let mut profile = json!({"ball":"golf"});
    let mut source = calibration(&mut profile, None, options.study)?;
    let ordered_study = if options.impact_response.is_some() {
        let bytes = fs::read(
            options
                .study
                .ok_or("impact response requires an explicit golf study")?,
        )?;
        if source["sha256"] != hash(&bytes) {
            return Err("impact study changed while loading".into());
        }
        Some(bytes)
    } else {
        None
    };
    for (path, profile_key, hash_key) in [
        (options.range_air, "rangeAir", "range_air_sha256"),
        (
            options.impact_response,
            "impactResponse",
            "impact_response_sha256",
        ),
    ] {
        if let Some(path) = path {
            if options.study.is_none() {
                return Err("range air and impact response require an explicit golf study".into());
            }
            let (value, digest) = read_calibration(path)?;
            profile[profile_key] = value;
            source[hash_key] = json!(digest);
        }
    }
    let setups = equipment::registry(&profile["golfStudy"])?;
    let (records, digest) = equipment::assign(records, setups.as_ref(), options.map, true)?;
    if let Some(digest) = digest {
        source["setup_map_sha256"] = json!(digest)
    }
    let accepted = records
        .iter()
        .filter(|r| r["reason"].is_null())
        .cloned()
        .collect::<Vec<_>>();
    if accepted.is_empty() {
        return Err("no eligible shots with matching equipment".into());
    }
    publish(&output, |out| {
        let mat = range::build(&release, out, 0.)?;
        let mut summary = report::Summary::default();
        for batch in accepted.chunks(12) {
            let (revision, results) =
                simulate_batch(arc, batch, &profile, ordered_study.as_deref())?;
            if !summary.revision.is_empty() && summary.revision != revision {
                return Err("mixed Arc Lab source revisions".into());
            }
            summary.revision = revision;
            for (row, (launch, club)) in batch.iter().zip(results) {
                let radius = number(&launch["properties"]["ball"]["radiusM"])?;
                if radius <= 0.
                    || (!summary.radii.is_empty()
                        && setups.is_none()
                        && !summary.radii.contains(&radius.to_bits()))
                {
                    return Err("inconsistent ball radius across TrackMan paths".into());
                }
                summary.radii.insert(radius.to_bits());
                let origin = mat + V::Z * radius;
                let id = row["shot"].as_u64().ok_or("missing shot number")?;
                let file = format!("{id:04}.usdc");
                if let Some(sim) = &club {
                    let first = &sim["events"][0];
                    if setups.is_some() {
                        summary.contacts.insert(
                            id.to_string(),
                            json!({"setupId":row["setupId"],"event":first}),
                        );
                    } else if let Some(value) = first.get("contactStudy") {
                        summary.contacts.insert(id.to_string(), value.clone());
                    }
                }
                for (mode, sim) in [
                    ("Matched", Some(&launch)),
                    ("Launch", Some(&launch)),
                    ("Club", club.as_ref()),
                ] {
                    let Some(sim) = sim else { continue };
                    if number(&sim["properties"]["ball"]["radiusM"])? != radius {
                        return Err("inconsistent ball radius across TrackMan paths".into());
                    }
                    let track =
                        stage::motion(sim, origin, (mode == "Matched").then_some(&row["target"]))?;
                    let path = out.join(mode).join(&file);
                    stage::write_stage(&path, mode, &track, radius)?;
                    *summary.counts.entry("verified_keys").or_default() +=
                        stage::verify_stage(&path, &track, radius)?;
                    *summary.counts.entry(mode).or_default() += 1;
                }
                stage::compare(
                    &out.join("Compare").join(&file),
                    club.is_some(),
                    origin,
                    &row["total"],
                )?;
                *summary.counts.entry("Compare").or_default() += 1;
                summary
                    .rows
                    .push(report::compare(row, &launch, club.as_ref())?);
            }
        }
        summary.save(out, &records, source, &profile, setups.as_ref())
    })
}

pub fn run(args: &[String]) -> Result<()> {
    const USAGE:&str="expected trackman-replay RELEASE ARC NEW_DIR EXPORT... [--club-corrections CSV] [--golf-study JSON] [--setup-map CSV] [--range-air JSON] [--impact-response JSON]";
    let [release, arc, out, flags @ ..] = args else {
        return Err(USAGE.into());
    };
    let mut options = Options::default();
    let mut corrections = None;
    let mut exports = Vec::new();
    let mut it = flags.iter();
    while let Some(key) = it.next() {
        if !key.starts_with("--") {
            exports.push(PathBuf::from(key));
            continue;
        }
        let slot = match key.as_str() {
            "--club-corrections" => &mut corrections,
            "--golf-study" => &mut options.study,
            "--setup-map" => &mut options.map,
            "--range-air" => &mut options.range_air,
            "--impact-response" => &mut options.impact_response,
            _ => return Err(USAGE.into()),
        };
        if slot.replace(Path::new(it.next().ok_or(USAGE)?)).is_some() {
            return Err(USAGE.into());
        }
    }
    if exports.is_empty() || options.map.is_some() && options.study.is_none() {
        return Err(USAGE.into());
    }
    let records = inputs::read_exports(&exports, corrections)?;
    let result = bake(
        Path::new(release),
        Path::new(arc),
        Path::new(out),
        &records,
        &options,
    )?;
    println!("{}", serde_json::to_string_pretty(&result)?);
    Ok(())
}

//! Cross-check training rows against one snapshot of the original manifest
//! pair index. Sorting the folder names fixes the input order for sampling.
use super::*;
use crate::{
    impact::contact::random::Rng,
    npz::Reader,
    venue::flight_study::{
        expansion::verified,
        optics::{Camera, REST},
        splits,
    },
};
use pack::Row;
use std::collections::BTreeMap;
pub type Receipts = BTreeMap<String, BTreeMap<String, String>>;

/// Ordering for previously recorded development summaries only.
pub fn ranking(scores: &Value) -> Result<(i64, u64, u64, u64)> {
    let controls = &scores["controls"];
    let all = &scores["all"];
    if controls["attempts"] != 144 || all["attempts"] != 576 {
        return Err("incomplete synthetic development comparison".into());
    }
    let within = |row: &Value| {
        row["native"]["within_all_limits"]
            .as_u64()
            .ok_or("missing limit count")
    };
    let worst = VIEWS
        .into_iter()
        .map(|v| within(&scores[v]))
        .collect::<std::result::Result<Vec<_>, _>>()?
        .into_iter()
        .min()
        .ok_or("missing views")?;
    let n = controls["resolved"]
        .as_i64()
        .filter(|n| (0..=144).contains(n))
        .ok_or("invalid controls")?;
    Ok((
        -n,
        within(all)?,
        worst,
        all["hits"].as_u64().ok_or("missing hits")?,
    ))
}

fn sha(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn group(folder: &str) -> Result<(&str, usize)> {
    let (venue, start) = folder.split_once('-').ok_or("expected a venue and index")?;
    if !VENUES.contains(&venue) || start.len() != 6 || !start.bytes().all(|b| b.is_ascii_digit()) {
        return Err("invalid batch name".into());
    }
    Ok((venue, start.parse()?))
}
pub fn batches(data: &Path) -> Result<Receipts> {
    let mut result = Receipts::new();
    for line in fs::read_to_string(data.join("SHA256SUMS"))?.lines() {
        let (digest, path) = line
            .split_once(char::is_whitespace)
            .ok_or("incomplete renderer transfer")?;
        let (folder, file) = path.trim_start().split_once('/').ok_or("invalid group")?;
        group(folder)?;
        if !sha(digest) || !matches!(file, "complete.json" | "rows.npz") {
            return Err("invalid RTX receipt".into());
        }
        let previous = result
            .entry(folder.to_owned())
            .or_default()
            .insert(file.to_owned(), digest.to_owned());
        if previous.is_some_and(|v| v != digest) {
            return Err("changed receipt during transfer".into());
        }
    }
    if result.is_empty() || result.values().any(|files| files.len() != 2) {
        return Err("expected paired manifests and components".into());
    }
    Ok(result)
}

fn same(key: &str, a: &Value, b: &Value) -> bool {
    if matches!(key, "level" | "read_noise" | "shot_noise") {
        a.as_f64()
            .zip(b.as_f64())
            .is_some_and(|(x, y)| (x - y).abs() <= 1e-14)
    } else {
        a == b
    }
}
fn trajectory(clip: &Value, shot: &Value, variants: &Path) -> Result<()> {
    let positions = list(&clip["centers_m"])?
        .iter()
        .map(crate::venue::point)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let rest = REST + V::Z * number(&shot["tee_m"])?;
    if positions.len() != 27 {
        return Err("incomplete trajectory".into());
    }
    let stop = &clip["first_contact_tick"];
    if clip["stationary"] == true {
        if !stop.is_null() || positions.iter().any(|p| !p.abs_diff_eq(rest, 1e-6)) {
            return Err("changed stationary control".into());
        }
        return Ok(());
    }
    let room = &shot["indoor"][string(&clip["venue"])?];
    if room.is_null() != stop.is_null()
        || (!room.is_null() && (0.24 * number(&room["wall_ms"])? - number(stop)?).abs() > 1e-5)
    {
        return Err("unexpected room contact".into());
    }
    let path = variants.join(format!("{}-flight.json", string(&shot["id"])?));
    let flight = read(&path)?;
    let samples = list(&flight["positions_m"])?
        .get(322..349)
        .ok_or("incomplete launch trajectory")?;
    for (i, (p, sample)) in positions.iter().zip(samples).enumerate() {
        if stop.as_f64().is_some_and(|t| i as f64 - 2. >= t) {
            break;
        }
        if !p.abs_diff_eq(rest + crate::venue::point(sample)?, 1e-6) {
            return Err("RTX motion or tee changed".into());
        }
    }
    Ok(())
}

pub fn manifest(
    data: &Path,
    folder: &str,
    sums: &BTreeMap<String, String>,
    plan: &Value,
    variants: &Path,
) -> Result<Vec<Value>> {
    let (venue, start) = group(folder)?;
    let path = data.canonicalize()?.join(folder).join("complete.json");
    verified(&path, &json!(sums.get("complete.json")))?;
    let mut records = read(&path)?;
    pack::enrolled(&records)?;
    if records["schema"] != SCHEMA
        || records["scene"] != plan["scene"]
        || !records["spp"]
            .as_u64()
            .is_some_and(|v| (1..=128).contains(&v))
    {
        return Err("unexpected camera sweep".into());
    }
    let clips: Vec<Value> = serde_json::from_value(records["clips"].take())?;
    if !clips.len().is_multiple_of(3) {
        return Err("missing a view".into());
    }
    let shots = list(&plan["shots"])?;
    for (i, group) in clips.as_chunks::<3>().0.iter().enumerate() {
        let take = scenario::draw(venue, start + i, shots)?;
        let shot = shots
            .iter()
            .find(|s| s["id"] == take.spec["id"])
            .ok_or("missing club")?;
        for (view, c) in VIEWS.into_iter().zip(group) {
            if c["view"] != view
                || !sha(string(&c["sha256"])?)
                || c["file"] != format!("{}-{view}.npz", take.name()?)
                || take
                    .spec
                    .as_object()
                    .unwrap()
                    .iter()
                    .any(|(k, v)| !same(k, &c[k], v))
            {
                return Err("delivery does not match its registered scenario".into());
            }
            let camera = &c["camera"];
            let a = Camera::read(camera)?;
            let b = Camera::read(&take.cameras[view])?;
            if camera["width"] != 960
                || camera["height"] != 540
                || !a.eye.abs_diff_eq(b.eye, 1e-8)
                || !a.matrix.abs_diff_eq(b.matrix, 1e-8)
                || (a.focal - b.focal).abs() > 1e-8
            {
                return Err("unregistered camera".into());
            }
            trajectory(c, shot, variants)?;
        }
    }
    Ok(clips)
}
fn trusted(clip: &Value, part: &[Row]) -> Result<()> {
    let limit = pack::half(number(&clip["exposure_s"])?, pack::readout(clip)?);
    let stop = clip["first_contact_tick"].as_f64();
    for row in part {
        let tick = row[0] as f64;
        let diameter = row[25];
        if row.iter().any(|v| !v.is_finite())
            || tick.fract() != 0.
            || tick == 0.
            || !(-1.0..=24.).contains(&tick)
            || stop.is_some_and(|t| tick + limit >= t)
            || row[23].abs() > 3.001
            || row[24].abs() > 3.001
            || (diameter != 0.
                && (tick < 0. || clip["stationary"] == true || !(0.38..=2.6).contains(&diameter)))
            || (diameter == 0. && (row[23] != 0. || row[24] != 0.))
        {
            return Err("untrustworthy motion labels".into());
        }
    }
    Ok(())
}

pub struct Group {
    pub clip: Value,
    pub rows: Vec<Row>,
}
pub fn packed(
    data: &Path,
    folder: &str,
    sums: &BTreeMap<String, String>,
    clips: Vec<Value>,
) -> Result<Vec<Group>> {
    group(folder)?;
    let path = data.canonicalize()?.join(folder).join("rows.npz");
    verified(&path, &json!(sums.get("rows.npz")))?;
    let mut reader = Reader::open(&path)?;
    if !reader.keys_exact(&["schema", "manifest", "rows", "offsets"])
        || reader.string("schema")? != pack::ROW_SCHEMA
        || Some(&reader.string("manifest")?) != sums.get("complete.json")
    {
        return Err("features do not match the render receipt".into());
    }
    let values = reader.rows_f32::<26>("rows")?;
    let offsets = reader.ints32("offsets")?;
    if offsets.len() != clips.len() + 1
        || offsets[0] != 0
        || offsets.last().copied() != Some(i32::try_from(values.len())?)
        || offsets.windows(2).any(|p| p[0] > p[1])
    {
        return Err("invalid packed observation offsets".into());
    }
    clips
        .into_iter()
        .zip(offsets.windows(2))
        .map(|(clip, pair)| {
            let rows = &values[pair[0] as usize..pair[1] as usize];
            trusted(&clip, rows)?;
            Ok(Group {
                clip,
                rows: rows.to_vec(),
            })
        })
        .collect()
}

pub struct Sample {
    pub train: Vec<Row>,
    pub diagnostic: Vec<Row>,
    pub weights: Option<Vec<f64>>,
}
pub fn sample(groups: &[Group], balanced: bool) -> Result<Sample> {
    let mut rng = Rng::new(1816);
    let mut weights = balanced.then(Vec::new);
    let (mut train, mut diagnostic) = (Vec::new(), Vec::new());
    for Group { clip, rows } in groups {
        let hold = string(&clip["id"])?.ends_with("_3");
        if let Some(fractions) = &mut weights {
            if !hold {
                if train.len() + rows.len() > 1_500_000 {
                    return Err("split the sweep before fitting more than 1.5M proposals".into());
                }
                if !rows.is_empty() {
                    fractions.extend(std::iter::repeat_n(1. / rows.len() as f64, rows.len()));
                    train.extend_from_slice(rows);
                }
                continue;
            }
        }
        let target = if hold { &mut diagnostic } else { &mut train };
        let indices = rng.sample(rows.len(), rows.len().min(36))?;
        target.extend(indices.into_iter().map(|i| rows[i]));
    }
    let mut cap = |values: &mut Vec<Row>, limit: usize| -> Result<()> {
        if values.len() > limit {
            *values = rng
                .sample(values.len(), limit)?
                .into_iter()
                .map(|i| values[i])
                .collect();
        }
        Ok(())
    };
    if !balanced {
        cap(&mut train, 60_000)?;
    } else if train.is_empty() {
        return Err("missing training bursts".into());
    }
    cap(&mut diagnostic, 12_000)?;
    Ok(Sample {
        train,
        diagnostic,
        weights,
    })
}

/// Validate metadata only. Field footage and labels are never opened.
pub fn inventory(initial: &[Value], groups: &[Group], field: &Path) -> Result<(Vec<Value>, Value)> {
    let mut rows = Vec::new();
    for c in initial {
        let id = string(&c["id"])?;
        let seed = crate::venue::flight_study::expansion::IDS
            .iter()
            .position(|&x| x == id)
            .ok_or("wrong expansion id")?;
        rows.push(json!({"dataset":"rtx-expansion","version":"v1","family_id":"coupled-7i-1","event_id":format!("expansion-{id}"),"split":"train","modality":"rendered","view":c["view"],"seed":24506000+seed,"asset_sha256":c["sha256"],"variant":format!("{}-{}",string(&c["venue"])?,string(&c["light"])?) }));
    }
    for g in groups {
        let c = &g.clip;
        let seed = c["seed"].as_u64().ok_or("missing camera seed")?;
        rows.push(json!({"dataset":"rtx-sweep","version":"v1","family_id":"coupled-7i-1","event_id":format!("sweep-{}",string(&c["id"])?),"split":"train","modality":"rendered","view":c["view"],"seed":24700000+seed,"asset_sha256":c["sha256"],"variant":seed.to_string()}));
    }
    let audit = splits::check(
        &rows,
        &splits::Options {
            three_views: true,
            ..Default::default()
        },
    )?;
    let phone = splits::read_rows(field)?;
    if phone.is_empty()
        || phone
            .iter()
            .any(|r| r["split"] != "dev" || r["modality"] != "phone")
    {
        return Err("expected development phone metadata".into());
    }
    rows.extend(phone);
    let mut checked = splits::check(&rows, &Default::default())?;
    checked["three_view_groups"] = audit["three_view_groups"].clone();
    Ok((rows, checked))
}

pub fn expansion_manifests(base: &Path) -> Result<Vec<(PathBuf, String)>> {
    let mut result = Vec::new();
    let mut venues = BTreeSet::new();
    for line in fs::read_to_string(base.join("manifest-digests.txt"))?.lines() {
        let parts = line.split_whitespace().collect::<Vec<_>>();
        let ["DONE", venue, hash] = parts.as_slice() else {
            return Err("malformed base manifest".into());
        };
        if !VENUES.contains(venue) || !venues.insert(venue.to_string()) || !sha(hash) {
            return Err("changed base manifest".into());
        }
        result.push((base.join("batch").join(venue), hash.to_string()));
    }
    if result.len() != 4 {
        return Err("incomplete expansion".into());
    }
    Ok(result)
}

pub fn load(data: &Path, package: &Path, plan: &Value, index: &Receipts) -> Result<Vec<Group>> {
    let mut result = Vec::new();
    for (folder, receipt) in index {
        let clips = manifest(data, folder, receipt, plan, &package.join("Variants"))?;
        result.extend(packed(data, folder, receipt, clips)?);
    }
    Ok(result)
}

pub fn diagnostic(model: &Value, rows: &[Row]) -> Result<Value> {
    if rows.is_empty() {
        return Ok(json!({}));
    }
    let trees = list(&model["detector"])?;
    if trees.is_empty() {
        return Err("empty native forest".into());
    }
    let mut predicted = vec![0.; rows.len()];
    for tree in trees {
        let feature: Vec<i32> = serde_json::from_value(tree["feature"].clone())?;
        let threshold: Vec<f64> = serde_json::from_value(tree["threshold"].clone())?;
        let left: Vec<i32> = serde_json::from_value(tree["left"].clone())?;
        let right: Vec<i32> = serde_json::from_value(tree["right"].clone())?;
        let values: Vec<f64> = serde_json::from_value(tree["value"].clone())?;
        if [threshold.len(), left.len(), right.len(), values.len()]
            .iter()
            .any(|&n| n != feature.len())
        {
            return Err("invalid classifier columns".into());
        }
        for (row, p) in rows.iter().zip(&mut predicted) {
            let mut node = 0usize;
            for depth in 0..12 {
                let &j = feature.get(node).ok_or("invalid classifier node")?;
                if j == -1 {
                    *p += values[node];
                    break;
                }
                if !(0..22).contains(&j) || depth == 11 {
                    return Err("invalid classifier depth or feature".into());
                }
                node = if row[1 + j as usize] as f64 <= threshold[node] {
                    left[node]
                } else {
                    right[node]
                } as usize;
            }
        }
    }
    let (mut hits, mut false_hits, mut disks) = (0, 0, 0);
    for (row, p) in rows.iter().zip(predicted) {
        let positive = row[25] > 0.;
        disks += usize::from(positive);
        if p / trees.len() as f64 >= 0.35 {
            if positive {
                hits += 1;
            } else {
                false_hits += 1;
            }
        }
    }
    Ok(
        json!({"components":rows.len(),"disks":disks,"disk_hits":hits,"false_candidates":false_hits}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn historical_ranking_requires_full_panel_and_prefers_clean_controls() -> Result<()> {
        let mut clean = json!({"controls":{"attempts":144,"resolved":0},"all":{"attempts":576,"hits":900,"native":{"within_all_limits":10}}});
        for v in VIEWS {
            clean[v] = json!({"native":{"within_all_limits":2}});
        }
        let mut bad = clean.clone();
        bad["controls"]["resolved"] = json!(1);
        bad["all"]["native"]["within_all_limits"] = json!(480);
        assert!(ranking(&clean)? > ranking(&bad)?);
        clean["controls"]["attempts"] = json!(1);
        assert!(ranking(&clean).is_err());
        Ok(())
    }
    #[test]
    fn transfer_rejects_stale_or_unpaired_hashes() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let hash = "a".repeat(64);
        let f = temp.path().join("SHA256SUMS");
        let row = format!("{hash}  Bay-000004/rows.npz\n");
        let complete = format!("{hash}  Bay-000004/complete.json\n");
        fs::write(&f, format!("{row}{complete}{row}"))?;
        assert_eq!(batches(temp.path())?.len(), 1);
        for bad in [
            row.clone(),
            format!("{row}{complete}{}", row.replacen('a', "b", 1)),
            format!("{row}{complete}{hash}  ../rows.npz"),
        ] {
            fs::write(&f, bad)?;
            assert!(batches(temp.path()).is_err());
        }
        assert!(same("level", &json!(1.000000000000001), &json!(1.)));
        assert!(!same(
            "exposure_s",
            &json!(0.00100000000000001),
            &json!(0.001)
        ));
        Ok(())
    }
    #[test]
    fn balanced_training_excludes_diagnostic_phase_and_unreliable_motion() -> Result<()> {
        let groups = [(0, 12), (1, 100), (3, 128)].map(|(phase, n)| Group {
            clip: json!({"id":format!("s03_{phase}")}),
            rows: vec![[0.; 26]; n],
        });
        let balanced = sample(&groups, true)?;
        assert_eq!(balanced.train.len(), 112);
        assert_eq!(balanced.diagnostic.len(), 36);
        let w = balanced.weights.unwrap();
        assert!((w[..12].iter().sum::<f64>() - 1.).abs() < 1e-10);
        assert!((w[12..].iter().sum::<f64>() - 1.).abs() < 1e-10);
        let clip = json!({"stationary":false,"first_contact_tick":3.1,"readout_s":0.0005,"exposure_s":0.001});
        let mut row = [0.; 26];
        row[0] = -1.;
        trusted(&clip, &[row])?;
        row[25] = 1.;
        assert!(trusted(&clip, &[row]).is_err());
        for tick in [1., 2.] {
            row[0] = tick;
            trusted(&clip, &[row])?;
        }
        let mut stationary = clip.clone();
        stationary["stationary"] = json!(true);
        assert!(trusted(&stationary, &[row]).is_err());
        row[0] = 3.;
        assert!(trusted(&clip, &[row]).is_err());
        Ok(())
    }
    #[test]
    #[ignore = "requires LEAD_PACKAGE, archived paired groups, coupled-only and dated diagnostic archives"]
    fn replay_236_receipts_group_sampling_and_frozen_forests() -> Result<()> {
        let package = PathBuf::from(std::env::var_os("LEAD_PACKAGE").unwrap());
        let data = package.join("../data");
        let base = package.join("../../Expansion");
        let index = batches(&data)?;
        assert_eq!(index.len(), 236);
        let groups = load(&data, &package, &checked(&package, false)?.1, &index)?;
        assert_eq!(groups.len(), 2832);
        let mut initial = Vec::new();
        for (dir, pin) in expansion_manifests(&base)? {
            let manifest = dir.join("complete.json");
            assert_eq!(digest(&manifest)?, pin);
            initial.extend(list(&read(&manifest)?["clips"])?.iter().cloned());
        }
        let (_, audit) = inventory(&initial, &groups, &base.join("Field/inventory.jsonl"))?;
        for (folder, balanced) in [
            ("../Models/cp-final", false),
            ("../../../coupled-only-1222/verified/Main", true),
        ] {
            let dir = package.join(folder);
            let config = read(&dir.join("sweep.json"))?;
            assert_eq!(config["receipts"], json!(index));
            if balanced {
                assert_eq!(audit, config["audit"]);
            }
            let selection = sample(&groups, balanced)?;
            assert_eq!(
                selection.train.len(),
                config["selected"].as_u64().unwrap() as usize
            );
            assert_eq!(
                selection.train.iter().filter(|r| r[25] != 0.).count(),
                config["selected_disks"].as_u64().unwrap() as usize
            );
            let score = diagnostic(
                &read(&dir.join("FlightDetector.json"))?,
                &selection.diagnostic,
            )?;
            assert_eq!(score, config["diagnostic"]);
        }
        Ok(())
    }
}

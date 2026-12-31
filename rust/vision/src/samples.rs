//! Keep each training event, optional paired whiff and burst-local reference
//! together across camera stations. Never fill a missing prefix from a split.
use crate::{
    detector::{half_resolution, pair_patch, AREA},
    Result,
};
use lead::{impact::contact::random::Rng, portrait::frames_from};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{BufRead, BufReader},
    path::Path,
};

pub type Entry = (String, String, bool);
pub type Dots = [[f64; 3]; 16];

pub fn schedule(pilot: &Path, count: usize) -> Result<Vec<Entry>> {
    if count == 0 {
        return Err("need a positive number of training events".into());
    }
    let mut seen = BTreeSet::new();
    let mut result = vec![];
    let file = fs::File::open(pilot.join("train.jsonl"))?;
    for (i, line) in BufReader::new(file).lines().take(count).enumerate() {
        let row: serde_json::Value = serde_json::from_str(&line?)?;
        let family = row["family"].as_str().ok_or("missing family")?.to_owned();
        if row["split"] != "train" || !seen.insert(family.clone()) {
            return Err("wrong split or duplicate family".into());
        }
        for miss in [false, true]
            .into_iter()
            .take(if i % 10 == 0 { 2 } else { 1 })
        {
            let id = lead::spin_evidence::dual::identifiers(&row, miss)?;
            result.push((id, family.clone(), miss));
        }
    }
    if seen.len() != count {
        return Err("incomplete event prefix".into());
    }
    Ok(result)
}

// The historical schedule digest includes spaces following JSON separators.
pub fn schedule_hash(rows: &[Entry]) -> Result<String> {
    let mut parts = Vec::new();
    for (id, family, miss) in rows {
        let strings =
            [id, family].map(|s| serde_json::to_string(s).expect("strings are serializable"));
        let mut encoded = String::new();
        for unit in format!("[{}, {}, {miss}]", strings[0], strings[1]).encode_utf16() {
            if unit < 127 {
                encoded.push(unit as u8 as char)
            } else {
                encoded.push_str(&format!("\\u{unit:04x}"));
            }
        }
        parts.push(encoded);
    }
    Ok(format!(
        "{:x}",
        Sha256::digest(format!("[{}]", parts.join(", ")))
    ))
}

#[derive(Default)]
pub struct Data<const K: usize> {
    pub pairs: Vec<u8>,
    pub labels: Vec<[f32; K]>,
}
#[derive(Default)]
pub struct Examples {
    pub dense: Data<4>,
    pub detail: Data<3>,
}
impl Examples {
    pub fn append(&mut self, frames: &[u8], dots: &Dots, seed: u64) -> Result<()> {
        if dots
            .iter()
            .any(|r| r.iter().any(|v| !v.is_finite()) || r[2] <= 0.)
        {
            return Err("expected finite centres and positive diameters".into());
        }
        let ok = dots.map(|[x, y, d]| {
            let m = d / 2. + 1.;
            x >= m && x < 464. - m && y >= m && y < 192. - m
        });
        let late: Vec<_> = (7..16).filter(|&i| ok[i]).collect();
        if !ok[0] || late.is_empty() {
            return Err("missing usable training ball".into());
        }
        let mut rng = Rng::new(seed);
        let mut picks = vec![0];
        if late.len() < 4 {
            picks.extend((0..4).map(|_| late[rng.index(late.len())]));
        } else {
            picks.extend(rng.sample(late.len(), 4)?.into_iter().map(|i| late[i]));
        }
        picks.extend([4 + rng.index(6), 9 + rng.index(7)]);
        let small = half_resolution(frames)?;
        for (j, i) in picks.into_iter().enumerate() {
            let [u, v, d] = dots[i];
            let (cx, cy) = if j < 5 {
                let cx = u / 2. + rng.index(45) as f64 - 22.;
                let cy = v / 2. + rng.index(45) as f64 - 22.;
                let s = [0.25, 0.5, 1., 1.5][rng.index(4)];
                let a = (u + s * rng.normal()).floor() + 0.5;
                let b = (v + s * rng.normal()).floor() + 0.5;
                self.detail.pairs.extend(pair_patch(frames, i, a, b)?);
                self.detail
                    .labels
                    .push([(u - a) as f32, (v - b) as f32, (d - 12.) as f32]);
                (cx, cy)
            } else if j == 5 {
                (dots[0][0] / 2., dots[0][1] / 2.)
            } else {
                (rng.uniform() * 232., rng.uniform() * 96.)
            };
            let left = (cx.round_ties_even() - 40.).clamp(0., 152.) as usize;
            let top = (cy.round_ties_even() - 40.).clamp(0., 16.) as usize;
            for y in top..top + 80 {
                for x in left..left + 80 {
                    let k = y * 232 + x;
                    self.dense
                        .pairs
                        .extend([small[i * (AREA / 4) + k], small[k]]);
                }
            }
            self.dense.labels.push([
                (u - 2. * left as f64) as f32,
                (v - 2. * top as f64) as f32,
                d as f32,
                if ok[i] { 1. } else { 0. },
            ]);
        }
        Ok(())
    }
}
fn validate(
    mode: &str,
    family: &str,
    miss: bool,
    label: &serde_json::Value,
    meta: &serde_json::Value,
) -> Result<()> {
    if label["family"] != family || label["miss"] != miss {
        return Err("training key/answer mismatch".into());
    }
    if meta["mode"] != mode {
        return Err("wrong camera format".into());
    }
    let station = match mode {
        "portrait" => "trailArm",
        "horizontal" => "rear",
        _ => return Err("unknown camera mode".into()),
    };
    let actual = meta
        .get("station")
        .map_or(Some("rear"), serde_json::Value::as_str);
    if actual != Some(station) {
        return Err("wrong training camera station".into());
    }
    Ok(())
}
pub fn training_data(root: &Path, mode: &str, windows: &[Entry]) -> Result<Examples> {
    let mut out = Examples::default();
    let folder = root.join(mode);
    for (i, (id, family, miss)) in windows.iter().enumerate() {
        if id.is_empty() || id.contains(['\\', '/']) {
            return Err("invalid window id".into());
        }
        let path = folder.join("inputs/train").join(format!("{id}.json"));
        let label = serde_json::from_slice(&fs::read(
            folder.join("answers/train").join(format!("{id}.json")),
        )?)?;
        let meta = serde_json::from_slice(&fs::read(&path)?)?;
        validate(mode, family, *miss, &label, &meta)?;
        let dots = Dots::deserialize(&label["dots"])?;
        out.append(
            &frames_from(&path.with_extension("jpg"))?,
            &dots,
            1375 + i as u64,
        )?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn family_schedule() -> Result<()> {
        let d = tempfile::tempdir()?;
        let file = d.path().join("train.jsonl");
        let event = |i, split| {
            json!({"split":split,"id":format!("{i}"),"family":format!("family-{i}")}).to_string()
        };
        fs::write(
            &file,
            (0..12)
                .map(|i| event(i, "train"))
                .collect::<Vec<_>>()
                .join("\n"),
        )?;
        let s = schedule(d.path(), 11)?;
        assert_eq!(s.len(), 13);
        assert_eq!(s.iter().map(|r| &r.0).collect::<BTreeSet<_>>().len(), 13);
        assert_eq!(s[0].1, s[1].1);
        assert!(s[1].2 && s[12].2);
        assert_eq!(s[12].1, "family-10");
        assert_eq!(s, schedule(d.path(), 11)?);
        for next in ["".into(), event(0, "train"), event(1, "dev")] {
            fs::write(&file, format!("{}\n{next}", event(0, "train")))?;
            assert!(schedule(d.path(), 2).is_err());
        }
        Ok(())
    }
    #[test]
    fn require_matching_family_camera_and_station() {
        let label = json!({"family":"a","miss":false});
        for (mode, want) in [("portrait", "trailArm"), ("horizontal", "rear")] {
            for s in [None, Some("faceOn"), Some("trailArm"), Some("rear")] {
                let mut meta = json!({"mode":mode});
                if let Some(s) = s {
                    meta["station"] = json!(s);
                }
                assert_eq!(
                    validate(mode, "a", false, &label, &meta).is_ok(),
                    s.unwrap_or("rear") == want
                );
                assert!(validate(mode, "b", false, &label, &meta).is_err());
                assert!(validate(mode, "a", true, &label, &meta).is_err());
                assert!(validate(mode, "a", false, &label, &json!({"mode":"unknown"})).is_err());
            }
        }
    }
    #[test]
    fn only_visible_examples_with_local_reference() -> Result<()> {
        let frames: Vec<_> = (0..16).flat_map(|i| std::iter::repeat_n(i, AREA)).collect();
        let mut dots = [[100., 101., 14.]; 16];
        for row in &mut dots[8..] {
            row[0] = 999.;
        }
        let mut data = Examples::default();
        data.append(&frames, &dots, 1)?;
        assert_eq!(data.dense.labels.len(), 7);
        assert_eq!(data.detail.labels.len(), 5);
        assert_eq!(data.dense.labels[6][3], 0.);
        for (i, patch) in data.detail.pairs.as_chunks::<2048>().0.iter().enumerate() {
            assert!(patch
                .as_chunks::<2>()
                .0
                .iter()
                .all(|&p| p == [if i == 0 { 0 } else { 7 }, 0]));
            assert_eq!(data.detail.labels[i][2], 2.);
            assert_eq!(&data.dense.labels[i][2..], &[14., 1.]);
        }
        for (i, x) in [(0, f64::NAN), (0, 1000.), (7, 999.)] {
            let mut invalid = dots;
            invalid[i][0] = x;
            assert!(data.append(&frames, &invalid, 1).is_err());
        }
        Ok(())
    }
}

#[test]
#[cfg(target_os = "macos")]
#[ignore = "requires native CGL rendering"]
fn foam_training_counts_match_the_original_schedule() -> Result<()> {
    use lead::spin_evidence::dual::data;
    let root = tempfile::tempdir()?;
    let file =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/engine-video/event.jsonl");
    let mut row = data::read_events(&file)?.remove(0);
    row["carry"] = 0.into();
    row["offline"] = 0.into();
    row["shape"] = "Straight".into();
    for split in ["train", "dev", "test"] {
        row["family"] = split.into();
        row["split"] = split.into();
        fs::write(root.path().join(format!("{split}.jsonl")), row.to_string())?;
    }
    let dest = root.path().join("foam");
    data::materialize(root.path(), &dest, "portrait", 0, 1, 1, true)?;
    let samples = training_data(&dest, "portrait", &schedule(root.path(), 1)?)?;
    assert_eq!(
        (samples.dense.labels.len(), samples.detail.labels.len()),
        (14, 10)
    );
    Ok(())
}

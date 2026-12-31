//! Separate position-specific trigger models for the compressed 192px study.
//! Both attempts are decoded together and run without a reset at the boundary.
use super::*;
use crate::{impact::contact::random::Rng, venue::flight_study::movie::rtx as video, zones::SIZE};
use dimple_ios_tools::data::write_new;
use features::{signals, Raw};
use infer::Models;
use model::{Counts, Training};
use stream::VIEWS;

type Truth = BTreeMap<String, Value>;
fn pairs(
    root: &Path,
    split: &str,
    mut consume: impl FnMut([&str; 2], &str, &[u8]) -> Result<()>,
) -> Result<()> {
    video::count(split)?;
    let order: BTreeMap<String, Vec<i64>> =
        serde_json::from_value(load(&root.join(format!("timeline/{split}.json")))?)?;
    let source = load(&root.join("protocol/inventory.json"))?;
    let mut groups = BTreeMap::new();
    for a in list(&source)?.iter().filter(|v| v["split"] == split) {
        let key = (
            text(&a["event_id"])?.to_owned(),
            text(&a["view"])?.to_owned(),
        );
        if groups.insert(key, text(&a["family_id"])?).is_some() {
            return Err("repeated event/view".into());
        }
    }
    let mut pending = BTreeMap::<String, (String, Vec<u8>)>::new();
    video::clips(root, split, |code, view, bank| {
        let family = groups
            .remove(&(code.to_owned(), view.to_owned()))
            .ok_or("unknown event/view")?;
        let key = stream::opaque(family, view);
        if let Some((previous, first)) = pending.remove(&key) {
            let a = order.get(&previous).ok_or("missing first clock")?;
            let b = order.get(code).ok_or("missing second clock")?;
            let frames = stream::playback([&first, bank], [a, b], &key)?;
            consume([&previous, code], view, &frames)?;
        } else {
            pending.insert(key, (code.to_owned(), bank.to_vec()));
        }
        Ok(())
    })?;
    if !pending.is_empty() || !groups.is_empty() {
        return Err("incomplete paired videos".into());
    }
    Ok(())
}
fn lookup<'a>(truth: &'a Truth, code: &str) -> Result<&'a Value> {
    truth.get(code).ok_or_else(|| "unknown event".into())
}
pub fn train_archived(root: &Path, out: &Path) -> Result<Value> {
    fs::create_dir(out)?;
    let mut rng = Rng::new(77106);
    let mut samples: BTreeMap<_, _> = VIEWS.map(|v| (v, Training::default())).into();
    let train = video::labels(root, "train")?;
    pairs(root, "train", |codes, view, frames| {
        let mut y = vec![];
        for code in codes {
            let a = lookup(&train, code)?;
            let ticks: Vec<i64> = serde_json::from_value(a["ticks"].clone())?;
            y.extend(model::target(
                &ticks,
                number(&a["frame"])?,
                text(&a["kind"])?,
            )?)
        }
        samples.get_mut(view).ok_or("unknown camera")?.append(
            signals(frames)?.0,
            &y,
            &mut rng,
            true,
        )
    })?;
    let mut stats = json!({});
    let mut models = BTreeMap::new();
    for view in VIEWS {
        let mut data = samples.remove(view).unwrap();
        let indoor = video::indoor(root, view)?;
        let raw = signals(&indoor.rgb)?.0;
        let ticks = (0..raw.len())
            .map(|i| if i < 128 { 0 } else { 4 })
            .collect::<Vec<_>>();
        data.append(
            raw,
            &model::target(&ticks, 127.5, "strike")?,
            &mut rng,
            true,
        )?;
        let folder = out.join(view);
        fs::create_dir(&folder)?;
        stats[view] = data.export(&folder, true)?;
        models.insert(view, model::load_models(&folder)?);
    }
    let dev = video::labels(root, "dev")?;
    let mut counts: BTreeMap<_, _> = VIEWS
        .map(|v| (v, [Counts::default(), Counts::default()]))
        .into();
    pairs(root, "dev", |[a, b], view, frames| {
        let truth = model::contacts([lookup(&dev, a)?, lookup(&dev, b)?].into_iter())?;
        let raw = signals(frames)?.0;
        let count = counts.get_mut(view).ok_or("unknown camera")?;
        for (i, m) in models[view].iter().enumerate() {
            count[i].update(&m.probabilities(&raw, i == 1)?, &truth)?
        }
        Ok(())
    })?;
    for (v, arms) in counts {
        let mut thresholds = json!({});
        for (name, c) in MODELS.into_iter().zip(arms) {
            thresholds[name] = c.selected(true)
        }
        write_new(&out.join(v).join("thresholds.json"), &thresholds)?;
    }
    let base = video::sources(root)?.0.join("models");
    for name in ["thresholds.json", "single.npz", "temporal.npz"] {
        stats["reference"][name] = json!(digest(&base.join(name))?);
    }
    write_new(&out.join("training.json"), &stats)?;
    Ok(stats)
}
struct Comparison {
    cameras: BTreeMap<&'static str, Models>,
    prior: Models,
}
impl Comparison {
    fn load(root: &Path) -> Result<Self> {
        let out = root.join("temporal");
        let reference = video::sources(root)?.0.join("models");
        let stats = load(&out.join("training.json"))?;
        for name in ["thresholds.json", "single.npz", "temporal.npz"] {
            if stats["reference"][name] != digest(&reference.join(name))? {
                return Err("changed reference".into());
            }
        }
        let mut cameras = BTreeMap::new();
        for v in VIEWS {
            cameras.insert(v, Models::load(&out.join(v))?);
        }
        Ok(Self {
            cameras,
            prior: Models::load(&reference)?,
        })
    }
    fn infer(&self, raw: &[Raw], rgb: &[u8], times: Option<&[f64]>, view: &str) -> Result<Value> {
        let mut row = self
            .cameras
            .get(view)
            .ok_or("unknown camera")?
            .decisions(raw, rgb, times)?;
        let prior = self.prior.decisions(raw, rgb, times)?;
        for name in MODELS {
            row[format!("prior_{name}")] = prior[name].clone()
        }
        Ok(row)
    }
}
pub fn predict(root: &Path) -> Result<Value> {
    let models = Comparison::load(root)?;
    let mut synthetic = vec![];
    pairs(root, "test", |events, view, frames| {
        let results = models.infer(&signals(frames)?.0, frames, None, view)?;
        synthetic.push(
            json!({"events":events,"view":view,"frames":frames.len()/SIZE,"results":results}),
        );
        Ok(())
    })?;
    let real = video::sources(root)?.0.join("provenance/real");
    let supplement = load(&root.join("protocol/supplement.json"))?;
    let mut expected = BTreeMap::new();
    for r in list(&supplement)?
        .iter()
        .filter(|r| r["variant"] == "temporal-192")
    {
        let key = (
            text(&r["family_id"])?.to_owned(),
            text(&r["view"])?.to_owned(),
        );
        if expected.insert(key, text(&r["asset_sha256"])?).is_some() {
            return Err("duplicate phone input".into());
        }
    }
    let mut replay = json!({});
    for rec in list(&load(&real.join("recipe.json"))?)? {
        let name = atom(text(&rec["file"])?)?;
        let view = text(&rec["view"])?;
        let key = (text(&rec["family"])?.to_owned(), view.to_owned());
        let path = real.join("inputs").join(name);
        if replay.get(name).is_some() || expected.remove(&key) != Some(digest(&path)?.as_str()) {
            return Err("repeated or changed replay".into());
        }
        replay[name] = infer::recording(&path, |x, rgb, t| models.infer(x, rgb, Some(t), view))?;
    }
    if !expected.is_empty() {
        return Err("incomplete replay".into());
    }
    Ok(json!({"synthetic":synthetic,"replay":replay}))
}
fn assess(truth: &Truth, streams: &[Value], model: &str) -> Result<Vec<Value>> {
    let mut pending = BTreeSet::new();
    for id in truth.keys() {
        for v in VIEWS {
            pending.insert((id.as_str(), v));
        }
    }
    let mut rows = vec![];
    for s in streams {
        let view = text(&s["view"])?;
        let events = list(&s["events"])?;
        let [a, b] = events else {
            return Err("two events required".into());
        };
        if lookup(truth, text(a)?)?["family"] != lookup(truth, text(b)?)?["family"] {
            return Err("broken pair".into());
        }
        let alarms = list(&s["results"][model])?;
        let mut start = 0.;
        let mut used = 0;
        for key in events {
            let token = text(key)?;
            if !pending.remove(&(token, view)) {
                return Err("repeated or unknown camera".into());
            }
            let a = lookup(truth, token)?;
            let len = number(&a["frames"])?;
            let end = start + len;
            let calls: Vec<_> = alarms
                .iter()
                .filter(|x| {
                    x["trigger"]
                        .as_f64()
                        .is_some_and(|t| (start..end).contains(&t))
                })
                .cloned()
                .collect();
            used += calls.len();
            let reference = start + number(&a["frame"])?;
            let mut row = match_alarms(
                &calls,
                text(&a["kind"])?,
                Some([reference; 2]),
                len / HZ,
                None,
            )?;
            row["view"] = json!(view);
            row["club"] = a["club"].clone();
            row["event_id"] = key.clone();
            row["family_id"] = a["family"].clone();
            rows.push(row);
            start = end
        }
        if used != alarms.len() || start != number(&s["frames"])? {
            return Err("invalid clock".into());
        }
    }
    if !pending.is_empty() {
        return Err("incomplete cameras".into());
    }
    Ok(rows)
}
fn summary<'a>(rows: impl Iterator<Item = &'a Value>) -> Result<Value> {
    let (mut strikes, mut controls, mut tp, mut fp, mut extra, mut seconds) = (0, 0, 0, 0, 0, 0.);
    let mut errors = vec![];
    for r in rows {
        let hit = usize::from(r["detected"] == true);
        if r["kind"] == "strike" {
            strikes += 1;
            tp += hit;
            if let Some(v) = r["frame_error"].as_f64() {
                errors.push(v.abs())
            }
        } else {
            controls += 1;
            fp += hit
        }
        extra += r["extra"].as_u64().ok_or("missing false count")? as usize;
        seconds += number(&r["duration_s"])?;
    }
    let mae = (!errors.is_empty()).then(|| errors.iter().sum::<f64>() / errors.len() as f64);
    Ok(
        json!({"strikes":strikes,"tp":tp,"controls":controls,"fp":fp,"extra":extra,"false_alarms":extra+fp,"timed":errors.len(),"timing_mae_frames":mae,"seconds":seconds}),
    )
}
pub fn score(root: &Path) -> Result<Value> {
    let pred = load(&root.join("temporal/predictions.json"))?;
    let truth = video::labels(root, "test")?;
    let previous = video::sources(root)?.0;
    let real = previous.join("provenance/real/truth.json");
    if digest(&real)? != load(&previous.join("protocol/references.json"))?["phone"] {
        return Err("changed replay references".into());
    }
    let mut reports = json!({});
    let phone = Phone::verified(&real, &pred["replay"])?;
    for name in ["single", "temporal", "prior_single", "prior_temporal"] {
        let synthetic = assess(&truth, list(&pred["synthetic"])?, name)?;
        let replay = phone.rows(name)?;
        let clubs = synthetic
            .iter()
            .map(|r| text(&r["club"]))
            .collect::<Result<BTreeSet<_>>>()?;
        for v in VIEWS {
            for (key, rows) in [("synthetic", &synthetic), ("replay", &replay)] {
                reports[name][key][v] = summary(rows.iter().filter(|r| r["view"] == v))?;
            }
            for &club in &clubs {
                reports[name]["by_club"][club][v] = summary(
                    synthetic
                        .iter()
                        .filter(|r| r["view"] == v && r["club"] == club),
                )?;
            }
        }
    }
    Ok(reports)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_reset_at_boundary() -> Result<()> {
        let mut truth = Truth::new();
        for (code, kind) in [("a", "whiff"), ("b", "strike")] {
            truth.insert(
                code.to_owned(),
                json!({"family":"pair","frames":100,"frame":50,"club":"7 iron","kind":kind}),
            );
        }
        let alerts = [42, 100, 151].map(|i| json!({"trigger":i,"reason":"none","accepted":false}));
        let streams = VIEWS.map(
            |view| json!({"events":["a","b"],"view":view,"results":{"m":alerts},"frames":200}),
        );
        let rows = assess(&truth, &streams, "m")?;
        let s = summary(rows.iter())?;
        assert_eq!(
            (&s["tp"], &s["fp"], &s["extra"], &s["false_alarms"]),
            (&json!(3), &json!(3), &json!(3), &json!(6))
        );
        assert!(assess(&truth, &streams[1..], "m").is_err());
        let d = tempfile::tempdir()?;
        assert!(video::labels(d.path(), "test").is_err());
        Ok(())
    }
    #[test]
    fn archived_three_positions_and_club_cells() -> Result<()> {
        let Some(path) = std::env::var_os("LEAD_RTX_METRICS") else {
            return Ok(());
        };
        let root = Path::new(&path);
        let actual = score(root)?;
        crate::venue::camera_study::compare(
            &actual,
            &load(&root.join("temporal/scores.json"))?,
            "trigger",
        )?;
        if std::env::var_os("LEAD_RTX_TEMPORAL_VIDEO").is_some() {
            crate::venue::camera_study::compare(
                &predict(root)?,
                &load(&root.join("temporal/predictions.json"))?,
                "predictions",
            )?;
        }
        Ok(())
    }
}

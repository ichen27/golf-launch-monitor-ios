//! The rear, color, matrix and exposure studies have different denominators.
//! Keep the protocol explicit, especially for practice balls and whiffs.
use super::*;
use lead::{
    portrait::matrix,
    spin_evidence::simulation::{
        curriculum,
        images::{field, Lens},
    },
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

#[derive(Clone, Copy)]
enum Protocol<'a> {
    Rear(Option<&'a Rear>),
    Color(bool),
    Shots,
}
fn name(file: &Path) -> Result<&str> {
    file.file_name()
        .and_then(|p| p.to_str())
        .ok_or_else(|| "invalid filename".into())
}
fn predict(net: &BallNet, file: &Path, protocol: Protocol) -> Result<Value> {
    let Video {
        frames,
        truth,
        info,
        w,
        h,
    } = Video::read(file)?;
    let lens = Lens::parse(&info["camera"])?;
    let filter = match protocol {
        Protocol::Color(true) => Some(Filter::Color),
        Protocol::Color(false) => Some(Filter::NativeWhite),
        _ => None,
    };
    let original = matches!(protocol, Protocol::Rear(_));
    let folder = name(file.parent().ok_or("missing folder")?)?;
    let foam = !original && info["foam"].as_bool().unwrap_or(folder == "foam");
    let observations = net.detect(&frames, w, h, filter)?;
    let (path, base) = if foam {
        (track::associate(&lens, &observations, true).1, None)
    } else {
        track::measure(&lens, &observations, !original, 5.)?
    };
    let estimate = if let Protocol::Rear(Some(rear)) = protocol {
        rear.correct(&path, base)?
    } else {
        base
    };

    // From here on labels may be read for scoring.
    let miss = info["miss"].as_bool().ok_or("missing miss label")?;
    let mut visible = 0;
    let mut correct = 0;
    for (i, &[x, y, _, fraction, t]) in truth.iter().enumerate() {
        if miss
            || fraction < 0.72
            || t < 0.
            || (!original && t == 0.)
            || (matches!(protocol, Protocol::Shots)
                && (x - truth[0][0]).hypot(y - truth[0][1]) < 7.)
        {
            continue;
        }
        visible += 1;
        if path
            .iter()
            .any(|&[frame, a, b, _]| frame == i as f64 && (a - x).hypot(b - y) <= 3.)
        {
            correct += 1;
        }
    }
    let shot = if miss || (foam && matches!(protocol, Protocol::Color(_))) {
        None
    } else {
        let get = |i: usize| info["shot"][i].as_f64().ok_or("invalid launch reference");
        Some([get(0)?, get(1)?, get(2)?])
    };
    let passed = shot
        .zip(estimate)
        .is_some_and(|(s, e)| (0..3).all(|k| (s[k] - e[k]).abs() <= [3., 1.5, 1.5][k]));
    let seed = &info["seed"];
    match protocol {
        Protocol::Rear(_) => {
            let actual = if let Some([s, e, d]) = shot {
                Some([
                    s,
                    e,
                    d,
                    -info["start"].as_f64().ok_or("missing start")?
                        - info["offset"].as_f64().ok_or("missing phase")?,
                ])
            } else {
                None
            };
            let error = actual.zip(estimate).map(|(a, b)| distance(a, b));
            Ok(
                json!({"clip":name(file)?,"inside":info["inside"],"club":info["club"],"miss":miss,"empirical":info["empirical"],"actual":actual,"base":base,"estimate":estimate,"error":error,"correct":correct,"visible":visible,"tracks":path}),
            )
        }
        Protocol::Shots => {
            let id: u32 = file
                .file_stem()
                .and_then(|p| p.to_str())
                .ok_or("missing ID")?
                .parse()?;
            if seed != id {
                return Err("unexpected trial identity".into());
            }
            if (4_500_000..4_600_000).contains(&id) {
                curriculum::verify_row(&info, "shots-test", id)?;
            }
            let outside = shot.is_some_and(|[s, e, a]| {
                !(15.0..=205.).contains(&s) || !(0.1..=60.).contains(&e) || a.abs() >= 30.
            });
            Ok(
                json!({"seed":seed,"club":info["club"],"kind":info["kind"],"foam":foam,"miss":miss,"outside":outside,
            "visible":visible,"localized":correct,"tracked":correct>=5,"linked":path.len()>=5,"read":estimate.is_some(),"passed":passed}),
            )
        }
        Protocol::Color(_) => {
            let group = if info.get("curriculum").is_some() {
                if foam {
                    "bag-foam"
                } else {
                    "bag-regulation"
                }
            } else if info.get("color").is_some() {
                folder
            } else {
                "original"
            };
            Ok(
                json!({"seed":seed,"group":group,"color":info["color"].as_str().unwrap_or("white"),"light":info["light"].as_str().unwrap_or("original"),
            "indoor":info["inside"],"strike":!miss,"visible":visible,"localized":correct,"tracked":correct>=5,"read":estimate.is_some(),"passed":passed}),
            )
        }
    }
}

fn distance(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    std::array::from_fn(|i| (a[i] - b[i]).abs())
}
fn quantile(rows: &[[f64; 4]], fraction: f64) -> Option<[f64; 4]> {
    if rows.is_empty() {
        return None;
    }
    let j = (rows.len() - 1) as f64 * fraction;
    Some(std::array::from_fn(|k| {
        let mut values: Vec<_> = rows.iter().map(|r| r[k]).collect();
        values.sort_by(f64::total_cmp);
        let (a, b) = (values[j.floor() as usize], values[j.ceil() as usize]);
        a + (b - a) * j.fract()
    }))
}
pub(super) fn rear_stats(rows: &[&Value]) -> Result<Value> {
    let hits = select(rows, "miss", false);
    let mut raw = vec![];
    let mut errors = vec![];
    for row in &hits {
        if !row["estimate"].is_null() {
            raw.push(distance(
                serde_json::from_value(row["base"].clone())?,
                serde_json::from_value(row["actual"].clone())?,
            ));
            errors.push(serde_json::from_value::<[f64; 4]>(row["error"].clone())?);
        }
    }
    let within = errors
        .iter()
        .filter(|e| e[0] <= 3. && e[1] <= 1.5 && e[2] <= 1.5)
        .count();
    let false_reads = rows
        .iter()
        .filter(|r| r["miss"] == true && !r["estimate"].is_null())
        .count();
    Ok(
        json!({"base_median_abs":quantile(&raw,0.5),"swings":rows.len(),"hits":hits.len(),"read":errors.len(),"false_triggers":false_reads,"within_all":within,
    "visible_flight_frames":total(&hits,"visible"),"localized_frames":total(&hits,"correct"),"median_abs":quantile(&errors,0.5),"p90_abs":quantile(&errors,0.9)}),
    )
}
fn select<'a>(rows: &[&'a Value], key: &str, flag: bool) -> Vec<&'a Value> {
    rows.iter().copied().filter(|r| r[key] == flag).collect()
}
fn total(rows: &[&Value], key: &str) -> u64 {
    rows.iter()
        .map(|r| r[key].as_u64().unwrap_or_else(|| u64::from(r[key] == true)))
        .sum()
}
fn shots(rows: &[&Value]) -> Value {
    let hits = select(rows, "miss", false);
    let reg = select(&hits, "foam", false);
    json!({"strikes":hits.len(),"tracked":total(&hits,"tracked"),"visible_five":hits.iter().filter(|r|r["visible"].as_u64().unwrap_or(0)>=5).count(),
    "regulation":reg.len(),"read":total(&reg,"read"),"passed":total(&reg,"passed"),"outside":total(&reg,"outside"),"controls":rows.len()-hits.len(),"false_links":total(&select(rows,"miss",true),"linked")})
}
fn color_stats(rows: &[&Value]) -> Value {
    let hits = select(rows, "strike", true);
    json!({"strikes":hits.len(),"controls":rows.len()-hits.len(),"false_reads":total(&select(rows,"strike",false),"read"),
        "tracked":total(&hits,"tracked"),"visible":total(&hits,"visible"),"localized":total(&hits,"localized"),"read":total(&hits,"read"),"passed":total(&hits,"passed")})
}
fn groups(rows: &[&Value], key: &str, f: fn(&[&Value]) -> Value) -> Value {
    let mut bins: BTreeMap<&str, Vec<&Value>> = BTreeMap::new();
    for row in rows {
        let field = &row[key];
        let name = field
            .as_str()
            .unwrap_or(if field == true { "True" } else { "False" });
        bins.entry(name).or_default().push(row);
    }
    Value::Object(
        bins.into_iter()
            .map(|(k, v)| (k.to_owned(), f(&v)))
            .collect(),
    )
}
fn colors(rows: &[&Value]) -> Value {
    groups(
        rows,
        "group",
        |r| json!({"all":color_stats(r),"color":groups(r,"color",color_stats),"light":groups(r,"light",color_stats),"indoor":groups(r,"indoor",color_stats)}),
    )
}
fn report(rows: &[&Value]) -> Value {
    json!({"total":shots(rows),"clubs":groups(rows,"club",shots),"shots":groups(rows,"kind",shots),"trials":rows})
}

fn verify_release_trial(row: &Value, job: &matrix::Job) -> Result<()> {
    let (seed, club, kind, foam) = job;
    // The shuffled foam flag is only a request. Long-drive and putting
    // scenarios always switch back to regulation in the shot sampler.
    let assignment = matrix::sample(club, kind, u64::from(*seed), *foam, None, None)?;
    if row["seed"] != *seed
        || row["club"] != *club
        || row["kind"] != *kind
        || row["foam"] != assignment["foam"]
        || row["miss"] != assignment["miss"]
    {
        return Err(format!("unexpected BallNet v0.1.0 assignment for {seed}").into());
    }
    Ok(())
}

pub struct Study<'a> {
    pub weights: &'a Path,
    pub workers: usize,
}
impl Study<'_> {
    fn run(&self, files: &[PathBuf], protocol: Protocol) -> Result<Vec<Value>> {
        if files.is_empty() || self.workers == 0 {
            return Err("need evaluation clips and workers".into());
        }
        tch::set_num_threads(1);
        std::thread::scope(|scope| {
            let mut jobs = vec![];
            for part in files.chunks(files.len().div_ceil(self.workers.min(16))) {
                jobs.push(scope.spawn(move || -> std::result::Result<Vec<_>, String> {
                    let net =
                        BallNet::load(self.weights, Device::Cpu).map_err(|e| e.to_string())?;
                    part.iter()
                        .map(|file| {
                            predict(&net, file, protocol)
                                .map_err(|e| format!("{}: {e}", file.display()))
                        })
                        .collect()
                }));
            }
            let mut out = vec![];
            for job in jobs {
                out.extend(job.join().map_err(|_| "score worker stopped")??);
            }
            Ok(out)
        })
    }
    pub fn rear(&self, folder: &Path, coverage: &Path, correction: Option<&Rear>) -> Result<Value> {
        let files = curriculum::with_panel(folder, coverage, "test")?;
        let rows = self.run(&files, Protocol::Rear(correction))?;
        let refs: Vec<_> = rows.iter().collect();
        let indoor = rear_stats(&select(&refs, "inside", true))?;
        let outdoor = rear_stats(&select(&refs, "inside", false))?;
        Ok(json!({"summary":{"indoor":indoor,"outdoor":outdoor},"clips":rows}))
    }
    pub fn color(
        &self,
        root: &Path,
        coverage: &Path,
        splits: &[&str],
        legacy_mask: bool,
        original: Option<&Path>,
    ) -> Result<Value> {
        let mut files = curriculum::full_panel(coverage, "test")?;
        for &split in splits {
            if !matches!(split, "test" | "foam" | "confirm") {
                return Err("unexpected evaluation split".into());
            }
            files.extend(clips(&root.join(split), ".npz")?);
        }
        if let Some(folder) = original {
            files.extend(clips(folder, "-90-45.npz")?);
        }
        let rows = self.run(&files, Protocol::Color(!legacy_mask))?;
        let ids = rows
            .iter()
            .map(|r| r["seed"].as_u64().ok_or("missing clip identity"))
            .collect::<std::result::Result<BTreeSet<_>, _>>()?;
        if ids.len() != rows.len() {
            return Err("repeated swing in evaluation".into());
        }
        Ok(json!({"summary":colors(&rows.iter().collect::<Vec<_>>()),"clips":rows}))
    }
    pub fn matrix(&self, folder: &Path) -> Result<Value> {
        self.matrix_plan(folder, matrix::training_plan("test")?, false)
    }
    /// The v0.1.0 release has 979 clips. The later curriculum adds another
    /// 928. Only the explicit release reader accepts the original schedule.
    pub fn ballnet_v010(&self, folder: &Path) -> Result<Value> {
        self.matrix_plan(folder, matrix::plan("test")?, true)
    }
    fn matrix_plan(&self, folder: &Path, jobs: Vec<matrix::Job>, release: bool) -> Result<Value> {
        let files: Vec<_> = jobs
            .iter()
            .map(|row| folder.join(format!("{}.npz", row.0)))
            .collect();
        if release && (files.len() != 979 || clips(folder, ".npz")? != files) {
            return Err("expected the complete 979-clip BallNet v0.1.0 test split".into());
        }
        let rows = self.run(&files, Protocol::Shots)?;
        if release {
            for (row, job) in rows.iter().zip(&jobs) {
                verify_release_trial(row, job)?;
            }
        }
        Ok(report(&rows.iter().collect::<Vec<_>>()))
    }
    pub fn exposure(&self, root: &Path, count: usize) -> Result<Value> {
        if !(curriculum::MIN_VIDEO..=100_000).contains(&count) {
            return Err("incomplete or oversized field test".into());
        }
        let files: Vec<_> = (6_600_000..6_600_000 + count)
            .map(|seed| root.join(format!("test/{seed}.npz")))
            .collect();
        for path in &files {
            curriculum::verify_clip(path, "field-test", true)?;
        }
        let rows = self.run(&files, Protocol::Shots)?;
        let mut long = vec![];
        let mut short = vec![];
        for r in &rows {
            let id = r["seed"].as_u64().ok_or("missing exposure identity")? as u32;
            let inside = curriculum::scenario("field-test", id)?["inside"]
                .as_bool()
                .ok_or("missing field venue")?;
            if field::profile(id, inside) > 0.00135 {
                long.push(r);
            } else {
                short.push(r);
            }
        }
        Ok(
            json!({"all":shots(&rows.iter().collect::<Vec<_>>()),"long":shots(&long),"short":shots(&short)}),
        )
    }
}
pub(super) fn clips(folder: &Path, suffix: &str) -> Result<Vec<PathBuf>> {
    let mut files = vec![];
    for entry in fs::read_dir(folder)? {
        let file = entry?.path();
        if file.is_file() && name(&file)?.ends_with(suffix) {
            files.push(file);
        }
    }
    if files.is_empty() {
        return Err(format!("no evaluation clips in {}", folder.display()).into());
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests;

impl BallNet {
    /// Original 10 cm rear-camera comparison, paired by archived clip name.
    pub fn rear_height(
        &self,
        folder: &Path,
        correction: &Rear,
        benchmark: &Value,
    ) -> Result<Vec<Value>> {
        use lead::spin_evidence::{dual::scene::Renderer, simulation::images::library};
        let renderer = Renderer::new(960, 540, false)?;
        let clips = benchmark["clips"]
            .as_array()
            .ok_or("missing comparison clips")?;
        let mut rows = Vec::with_capacity(clips.len());
        for (i, row) in clips.iter().enumerate() {
            let name = row["clip"].as_str().ok_or("missing comparison name")?;
            if Path::new(name).file_name().and_then(|p| p.to_str()) != Some(name) {
                return Err("expected a local clip".into());
            }
            let info = Clip::read(&folder.join(name))?.info;
            let low = Video::from_clip(library::rear_height(&renderer, &info, 0.10)?)?;
            let lens = Lens::parse(&low.info["camera"])?;
            let points = self.detect(&low.frames, low.w, low.h, None)?;
            let (track, base) = track::measure(&lens, &points, false, 5.)?;
            let pred = correction.correct(&track, base)?;
            let errors = if row["miss"] == true {
                None
            } else if let Some(v) = pred {
                Some(distance(v, serde_json::from_value(row["actual"].clone())?))
            } else {
                None
            };
            rows.push(json!({"id":i,"indoor":info["inside"],"club":info["club"],"miss":row["miss"],
                "height":info["camera"]["eye"][2],"ref_error":row["error"],"ref_read":!row["estimate"].is_null(),
                "low_read":pred.is_some(),"low_error":errors,"rest":track::associate(&lens,&points,false).0.is_some(),"n":track.len()}));
        }
        Ok(rows)
    }
}

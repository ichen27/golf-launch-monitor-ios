//! Isolation across input sources, camera variants, split groups and old
//! exposures. Reports omit all event identifiers.
use super::{digest, fs, io, json, string, BTreeMap, BTreeSet, Path, Result, Sha256, Value, VIEWS};
use crate::impact::evidence::parse;
use sha2::Digest;
use std::{
    io::{BufRead, BufReader, Write},
    path::PathBuf,
};
const IDS: [&str; 3] = ["session_id", "participant_id", "venue_id"];
const REQUIRED: [&str; 6] = [
    "dataset",
    "version",
    "event_id",
    "family_id",
    "split",
    "modality",
];
const SPLITS: [&str; 3] = ["train", "dev", "test"];

#[derive(Default)]
pub struct Options {
    pub holdouts: BTreeSet<&'static str>,
    pub require_hashes: bool,
    pub check_holdout: bool,
    pub three_views: bool,
    pub exposed: Option<Vec<Value>>,
    pub detector_train: Option<Vec<PathBuf>>,
}

fn required(v: &Value, k: &str) -> Result<()> {
    if !v[k]
        .as_str()
        .is_some_and(|s| !s.is_empty() && s.trim() == s)
    {
        return Err(format!("missing or invalid {k}").into());
    }
    Ok(())
}

fn validate(row: &Value) -> Result<()> {
    let obj = row.as_object().ok_or("expected object")?;
    for k in REQUIRED {
        required(row, k)?;
    }
    let mut allowed = BTreeSet::from(REQUIRED);
    allowed.extend(["asset_sha256", "variant"]);
    let kind = string(&row["modality"])?;
    let split = string(&row["split"])?;
    if !SPLITS.contains(&split) || !matches!(kind, "rendered" | "numeric" | "phone" | "monitor") {
        return Err("unknown split or modality".into());
    }
    if matches!(kind, "phone" | "rendered") {
        allowed.insert("view");
        let view = string(&row["view"])?;
        if view != "close" && !VIEWS.contains(&view) {
            return Err("unknown camera".into());
        }
    }
    if matches!(kind, "phone" | "monitor") {
        allowed.extend(IDS);
        allowed.insert("day");
        let day = string(&row["day"])?;
        let date = day.parse::<jiff::civil::Date>()?;
        if date.year() < 1 || date.to_string() != day {
            return Err("expected YYYY-MM-DD".into());
        }
    } else {
        allowed.insert("seed");
        let seed = row["seed"].as_u64().ok_or("invalid seed")?;
        for (start, partition) in [(8_000_000, "dev"), (10_000_000, "test")] {
            if (start..start + 1_000_000).contains(&seed) && partition != split {
                return Err(format!("reserved benchmark seed for {partition}").into());
            }
        }
    }
    if obj.keys().any(|k| !allowed.contains(k.as_str())) {
        return Err("unexpected field for modality".into());
    }
    for k in IDS.into_iter().chain(["asset_sha256", "variant"]) {
        if obj.contains_key(k) {
            required(row, k)?;
        }
    }
    if let Some(hash) = row["asset_sha256"].as_str() {
        if hash.len() != 64 || !hash.bytes().all(|c| c.is_ascii_hexdigit()) {
            return Err("invalid asset_sha256".into());
        }
    }
    Ok(())
}

// Archive fingerprints include a space after delimiters, ASCII-escaped
// strings, sorted keys and a single LF per record. Fields are scalar.
fn line(row: &Value) -> Result<String> {
    let fields = row.as_object().ok_or("expected inventory object")?;
    let mut out = String::from("{");
    for (i, (key, value)) in fields.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&serde_json::to_string(key)?);
        out.push_str(": ");
        for c in serde_json::to_string(value)?.chars() {
            if c < '\u{7f}' {
                out.push(c);
            } else {
                for n in c.encode_utf16(&mut [0; 2]) {
                    out.push_str(&format!("\\u{n:04x}"));
                }
            }
        }
    }
    out.push_str("}\n");
    Ok(out)
}

pub fn save(path: &Path, rows: &[Value]) -> Result<()> {
    let mut file = io::BufWriter::new(fs::File::create_new(path)?);
    for row in rows {
        file.write_all(line(row)?.as_bytes())?;
    }
    file.flush()?;
    Ok(())
}

pub fn check(rows: &[Value], opts: &Options) -> Result<Value> {
    if rows.is_empty() {
        return Err("empty manifest".into());
    }
    let mut required = opts.holdouts.clone();
    let mut groups = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut views = BTreeMap::<_, BTreeSet<&str>>::new();
    let mut metadata = BTreeMap::<_, BTreeMap<_, _>>::new();
    let mut missing = BTreeSet::new();
    let mut shared = BTreeSet::new();
    let mut assets = BTreeMap::new();
    let mut training = BTreeSet::new();
    let mut counts = BTreeMap::from(SPLITS.map(|k| (k, 0usize)));
    let mut kinds = BTreeMap::<&str, usize>::new();
    let mut hash = Sha256::new();
    for (idx, r) in rows.iter().enumerate() {
        let i = idx + 1;
        validate(r).map_err(|e| format!("row {i} {e}"))?;
        let split = string(&r["split"])?;
        let kind = string(&r["modality"])?;
        let event = string(&r["event_id"])?;
        if opts.check_holdout
            && ["dataset", "version", "modality"]
                .iter()
                .any(|k| r[*k] != rows[0][*k])
        {
            return Err("check one dataset, version and modality per holdout".into());
        }
        let variant = r["variant"].as_str();
        if opts.three_views {
            if kind != "rendered" {
                return Err("--three-views expects rendered rows".into());
            }
            views
                .entry((event, variant))
                .or_default()
                .insert(string(&r["view"])?);
        }
        if !seen.insert((event, kind, r["view"].as_str(), variant)) {
            return Err(format!("row {i} duplicate event, modality, view and variant").into());
        }
        if let Some(s) = r["asset_sha256"].as_str() {
            let sha = s.to_ascii_lowercase();
            if assets.insert(sha.clone(), split).is_some() {
                return Err(format!("row {i} duplicate asset_sha256").into());
            }
            if split == "train" {
                training.insert(sha);
            }
        } else if opts.require_hashes || (split == "train" && opts.detector_train.is_some()) {
            return Err(format!("row {i} missing asset_sha256").into());
        }
        let meta = metadata.entry(event).or_default();
        for field in IDS.into_iter().chain(["family_id", "day"]) {
            if let Some(value) = r.get(field) {
                if meta.insert(field, value).is_some_and(|old| old != value) {
                    return Err(format!("row {i} inconsistent {field} within event").into());
                }
            }
        }
        if matches!(kind, "phone" | "monitor") {
            missing.extend(IDS.into_iter().filter(|k| r.get(*k).is_none()));
            if split == "test" {
                required.extend(["participant_id", "venue_id"]);
            }
        }
        for k in ["event_id", "family_id", "seed", "day"]
            .into_iter()
            .chain(IDS)
        {
            if let Some(v) = r.get(k) {
                if *groups.entry((k, v.to_string())).or_insert(split) != split {
                    if !IDS.contains(&k) {
                        return Err(format!("row {i} shared {k} across splits").into());
                    }
                    shared.insert(k);
                }
            }
        }
        *counts.entry(split).or_default() += 1;
        *kinds.entry(kind).or_default() += 1;
        hash.update(line(r)?);
    }
    if let Some(k) = required.intersection(&missing).next() {
        return Err(format!("missing {k} on phone or monitor rows").into());
    }
    if let Some(k) = required.intersection(&shared).next() {
        return Err(format!("shared {k} across splits").into());
    }
    let mut families = BTreeMap::from(SPLITS.map(|k| (k, 0usize)));
    for ((k, _), &s) in &groups {
        if *k == "family_id" {
            *families.entry(s).or_default() += 1;
        }
    }
    let total = families.values().sum::<usize>();
    let mut report = json!({"rows":rows.len(),"events":metadata.len(),"families":total,"splits":counts,
        "modalities":kinds,"phone_holdouts":[],"hashed_assets":assets.len(),"manifest_sha256":format!("{:x}",hash.finalize())});
    for kind in ["phone", "monitor"] {
        if kinds.contains_key(kind) {
            let mut list = required.clone();
            list.insert("day");
            report[format!("{kind}_holdouts")] = json!(list);
        }
    }
    if opts.check_holdout {
        let test = families["test"];
        if families["train"] == 0 {
            return Err("holdout requires training families".into());
        }
        if !(5 * test..=10 * test).contains(&total) {
            return Err("test must contain 10–20% of families".into());
        }
        report["family_splits"] = json!(families);
        report["test_fraction"] = json!(test as f64 / total as f64);
    }
    if opts.three_views {
        if views
            .values()
            .any(|names| VIEWS.iter().any(|v| !names.contains(v)))
        {
            return Err("missing Behind, Trail or Lead in a rendered event variant".into());
        }
        report["three_view_groups"] = json!(views.len());
    }
    if let Some(exposed) = &opts.exposed {
        if counts["test"] == 0 {
            return Err("exposure check requires a test split".into());
        }
        if exposed.is_empty() {
            return Err("empty exposure history".into());
        }
        let mut hash = Sha256::new();
        for (idx, r) in exposed.iter().enumerate() {
            let i = idx + 1;
            validate(r).map_err(|e| format!("exposed row {i} {e}"))?;
            for k in ["family_id", "event_id", "seed", "day"]
                .into_iter()
                .chain(required.iter().copied())
            {
                if r.get(k)
                    .is_some_and(|v| groups.get(&(k, v.to_string())) == Some(&"test"))
                {
                    return Err(format!("exposed row {i} shares test {k}").into());
                }
            }
            if matches!(r["modality"].as_str(), Some("phone" | "monitor"))
                && required.iter().any(|k| r.get(*k).is_none())
            {
                return Err(format!("exposed row {i} missing required recording IDs").into());
            }
            let sha = r["asset_sha256"]
                .as_str()
                .unwrap_or("")
                .to_ascii_lowercase();
            if opts.require_hashes && sha.is_empty() {
                return Err(format!("exposed row {i} missing asset_sha256").into());
            }
            if assets.get(&sha) == Some(&"test") {
                return Err(format!("exposed row {i} shares test asset_sha256").into());
            }
            hash.update(line(r)?);
        }
        report["exposed_rows"] = json!(exposed.len());
        report["exposed_sha256"] = json!(format!("{:x}", hash.finalize()));
    }
    if let Some(paths) = &opts.detector_train {
        for p in paths {
            if !training.remove(&digest(p)?) {
                return Err("unlisted or duplicate detector training asset".into());
            }
        }
        if !training.is_empty() {
            return Err("declared training assets missing from detector inputs".into());
        }
    }
    Ok(report)
}

pub(super) fn read_rows(path: &Path) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    for (idx, line) in BufReader::new(fs::File::open(path)?).lines().enumerate() {
        rows.push(
            parse(line?.as_bytes())
                .map_err(|e| format!("{} line {} {e}", path.display(), idx + 1))?,
        );
    }
    if rows.is_empty() {
        return Err(format!("empty source {}", path.display()).into());
    }
    Ok(rows)
}

pub fn paired_rows(roster: &Value, assets: Option<&Path>) -> Result<Vec<Value>> {
    let roster = roster
        .as_array()
        .filter(|a| a.len() == 550)
        .ok_or("expected the full paired roster")?;
    let mut expected = None;
    let mut rows = Vec::new();
    for (i, r) in roster.iter().enumerate() {
        if !r.is_object() {
            return Err("invalid paired roster entry".into());
        }
        let version = r
            .get("version")
            .map(string)
            .transpose()?
            .unwrap_or("spin-pilot-v1");
        let split = r.get("split").map(string).transpose()?.unwrap_or("dev");
        let pair = (version, split);
        if !matches!(
            pair,
            ("spin-pilot-v1", "dev") | ("camera-accuracy-v1", "train" | "test")
        ) || expected.replace(pair).is_some_and(|p| p != pair)
        {
            return Err("unknown or mixed paired panel".into());
        }
        for (view, name) in VIEWS.into_iter().zip(["Behind", "Trail", "Lead"]) {
            let mut row = json!({"dataset":"paired","version":version,"split":split,"modality":"rendered","view":view,
                "event_id":r["id"],"family_id":r["family"],"seed":r["seed"]});
            if let Some(base) = assets {
                row["asset_sha256"] = json!(digest(&base.join(format!("{i:03}/{name}.npz")))?);
            }
            rows.push(row);
        }
    }
    Ok(rows)
}

fn detector_inputs(folder: &Path, coverage: &Path) -> Result<Vec<PathBuf>> {
    if !folder.file_name().is_some_and(|name| name == "train") {
        return Err("unexpected supplemental split".into());
    }
    let mut files = Vec::new();
    for f in fs::read_dir(folder)? {
        let p = f?.path();
        if p.extension().is_some_and(|ext| ext == "npz") {
            files.push(p);
        }
    }
    files.sort();
    let schedule = crate::spin_evidence::simulation::curriculum::block("field-train", 0)?;
    for (i, trial) in schedule.into_iter().enumerate() {
        let seed = 6_100_000 + i as u32;
        let path = coverage.join(format!("train/{seed}.npz"));
        let mut raw = crate::npz::Reader::open(&path)?;
        let info = parse(raw.string("info")?.as_bytes())?;
        trial.verify(&info, "field-train", seed)?;
        if info["crop"] != json!([0, 0, 960, 540]) {
            return Err(format!("unexpected full-frame coverage clip {seed}").into());
        }
        let mut zip = zip::ZipArchive::new(fs::File::open(&path)?)?;
        let mut count = None;
        for name in ["truth.npy", "sizes.npy"] {
            let mut file = zip.by_name(name)?;
            let header = npyz::NpyFile::new(&mut file)?;
            let n = *header.shape().first().ok_or("missing burst axis")?;
            if n == 0 || count.replace(n).is_some_and(|prev| prev != n) {
                return Err("empty or truncated burst".into());
            }
        }
        files.push(path);
    }
    Ok(files)
}

pub fn run(args: &[String]) -> Result<()> {
    let mut options = Options::default();
    let mut rows = Vec::new();
    let mut roster = None;
    let mut with_assets = false;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--three-views" => options.three_views = true,
            "--check-holdout" => options.check_holdout = true,
            "--require-hashes" => options.require_hashes = true,
            "--holdout-session" => {
                options.holdouts.insert("session_id");
            }
            "--holdout-participant" => {
                options.holdouts.insert("participant_id");
            }
            "--holdout-venue" => {
                options.holdouts.insert("venue_id");
            }
            "--paired-roster" => {
                roster = Some(Path::new(args.next().ok_or("expected paired roster")?))
            }
            "--paired-assets" => with_assets = true,
            "--exposed" => options
                .exposed
                .get_or_insert_with(Vec::new)
                .extend(read_rows(Path::new(
                    args.next().ok_or("expected historical manifest")?,
                ))?),
            "--detector-train" => {
                let folder = Path::new(args.next().ok_or("expected train folder")?);
                let coverage = Path::new(args.next().ok_or("expected coverage folder")?);
                options.detector_train = Some(detector_inputs(folder, coverage)?);
            }
            arg if arg.starts_with('-') => return Err(format!("unknown option {arg}").into()),
            p => rows.extend(read_rows(Path::new(p))?),
        }
    }
    if with_assets && roster.is_none() {
        return Err("--paired-assets requires --paired-roster".into());
    }
    if let Some(p) = roster {
        let assets = p.parent().ok_or("missing panel directory")?.join("data");
        rows.extend(paired_rows(
            &parse(&fs::read(p)?)?,
            with_assets.then_some(&assets),
        )?);
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&check(&rows, &options)?)?
    );
    Ok(())
}

#[cfg(test)]
mod tests;

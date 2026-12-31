//! Matched nine-club synthetic controls and independent engine-contact panels.
use super::{error, json, BTreeMap, Path, Reader, Result, Row, Value, Writer};
use crate::{
    portrait::matrix::{sample, FACE_SLOTS},
    spin_evidence::dual::session::read,
};
use sha2::{Digest, Sha256};
use std::{fs, io::Write};

pub const CLUBS: [&str; 9] = ["7i", "PW", "Driver", "4i", "6i", "9i", "3W", "5i", "8i"];
pub const COLUMNS: [&str; 10] = [
    "ball",
    "elevation",
    "direction",
    "speed",
    "attack",
    "path",
    "side",
    "height",
    "rpm",
    "axis",
];
pub const PROFILES: [&str; 3] = ["original", "centered", "challenge"];
pub const SPLITS: [&str; 3] = ["train", "dev", "test"];
pub const START: u64 = 89_301_200;
pub const SOURCES: [&str; 5] = ["original", "centered", "challenge", "range", "free"];
const HEADER:&str="seed,club,speed,loft,attack,face,path,side,height,ball,elevation,direction,rpm,axis,control_ball,control_elevation,control_direction,control_rpm,control_axis";

pub type Tables = BTreeMap<&'static str, Vec<Row>>;
pub type Dataset = BTreeMap<&'static str, Tables>;

fn checksum(path: &Path) -> Result<String> {
    let mut hash = Sha256::new();
    std::io::copy(&mut fs::File::open(path).map_err(error)?, &mut hash).map_err(error)?;
    Ok(format!("{:x}", hash.finalize()))
}
fn checked(path: &Path, table: &Value) -> Result<()> {
    if table["sha256"] != checksum(path)? {
        return Err(format!("checksum mismatch for {}", path.display()));
    }
    Ok(())
}
fn seeds(split: &str) -> Result<(u64, usize, u64)> {
    match split {
        "train" => Ok((92100000, 100000, 120000000)),
        "dev" => Ok((92300000, 10000, 121000000)),
        "test" => Ok((92500000, 10000, 122000000)),
        _ => Err("unexpected contact split".into()),
    }
}

pub fn joint_rows(
    count: usize,
    start: u64,
    profile: &str,
    mut receive: impl FnMut(usize, &Value) -> Result<()>,
) -> Result<()> {
    let end = start
        .checked_add(count as u64)
        .ok_or("invalid event range")?;
    if count == 0
        || !PROFILES.contains(&profile)
        || [8000000, 10000000]
            .iter()
            .any(|&base| start < base + 1000000 && end > base)
    {
        return Err("invalid or reserved joint strike range or profile".into());
    }
    let custom = (profile != "original").then_some(profile);
    for i in 0..count {
        let club = CLUBS[i % CLUBS.len()];
        let slot = i / CLUBS.len() % (FACE_SLOTS.len() + 2);
        let kind = FACE_SLOTS.get(slot).copied().unwrap_or("full");
        let event = sample(club, kind, start + i as u64, false, None, custom)?;
        receive(i, &event)?;
    }
    Ok(())
}

fn number(row: &Value, name: &str) -> Result<f64> {
    row[name]
        .as_f64()
        .ok_or_else(|| format!("missing contact value {name}"))
}

pub(super) fn zone(side: f64, height: f64) -> (usize, usize) {
    fn band(x: f64, threshold: f64) -> usize {
        if x < -threshold {
            0
        } else if x > threshold {
            2
        } else {
            1
        }
    }
    (band(side, 6.), band(height, 4.))
}

fn joint_summary(count: usize, start: u64, profile: &str) -> Result<Value> {
    let mut grid = [[0usize; 3]; 3];
    let mut clubs = BTreeMap::from(CLUBS.map(|name| (name, [0usize; 2])));
    let mut rejected = BTreeMap::new();
    joint_rows(count, start, profile, |i, event| {
        let side = number(event, "side")?;
        let height = number(event, "height")?;
        let (x, y) = zone(side, height);
        grid[y][x] += 1;
        let entry = clubs.get_mut(CLUBS[i % CLUBS.len()]).unwrap();
        entry[0] += 1;
        entry[1] += usize::from(x != 1 && y != 1);
        if let Some(reasons) = event["rejected"].as_object() {
            for (key, value) in reasons {
                *rejected.entry(key.clone()).or_insert(0u64) +=
                    value.as_u64().ok_or("invalid rejection count")?;
            }
        }
        Ok(())
    })?;
    let both = clubs.values().map(|v| v[1]).sum::<usize>();
    let per = clubs
        .into_iter()
        .map(|(club, [attempts, both])| (club, json!({"attempts":attempts,"both":both})))
        .collect::<BTreeMap<_, _>>();
    Ok(
        json!({"attempts":count,"lateral":grid.iter().map(|v|v[0]+v[2]).sum::<usize>(),
        "vertical":grid[0].iter().chain(&grid[2]).sum::<usize>(),"both":both,"grid":grid,"by_club":per,"rejected_proposals":rejected}),
    )
}
pub fn joint_report(count: usize, seed: u64) -> Result<Value> {
    let mut report = json!({"study":"numeric-face-v1","seed":seed,"rows_per_profile":count,
        "columns":"heel < -6 mm, center, toe > 6 mm","rows":"low < -4 mm, middle, high > 4 mm"});
    for profile in PROFILES {
        report[profile] = joint_summary(count, seed, profile)?;
    }
    Ok(report)
}

pub fn panel(split: &str, count: usize) -> Result<BTreeMap<&'static str, Vec<[f32; 10]>>> {
    let (seed, limit, _) = seeds(split)?;
    if count == 0 || count > limit {
        return Err("count outside reserved split".into());
    }
    let mut result = BTreeMap::new();
    for profile in PROFILES {
        let mut table = Vec::with_capacity(count);
        joint_rows(count, seed, profile, |_, row| {
            let [s, e, d, rpm, axis]: [f64; 5] =
                serde_json::from_value(row["shot"].clone()).map_err(error)?;
            let values = [
                s,
                e,
                d,
                number(row, "speed")?,
                number(row, "attack")?,
                number(row, "path")?,
                number(row, "side")?,
                number(row, "height")?,
                rpm,
                axis,
            ]
            .map(|v| v as f32);
            if values.iter().any(|v| !v.is_finite()) {
                return Err("non-finite strike simulation".into());
            }
            table.push(values);
            Ok(())
        })?;
        result.insert(profile, table);
    }
    for table in result.values() {
        if !table
            .iter()
            .zip(&result["original"])
            .all(|(a, b)| a[3..6] == b[3..6])
        {
            return Err("mismatched delivery inputs".into());
        }
    }
    Ok(result)
}

pub fn write(directory: &Path, split: &str, count: Option<usize>) -> Result<Value> {
    let (first, limit, _) = seeds(split)?;
    fs::create_dir_all(directory).map_err(error)?;
    let archive = directory.join(format!("{split}.npz"));
    let manifest = directory.join(format!("{split}.json"));
    if archive.exists() || manifest.exists() {
        return Err("choose a fresh panel output directory".into());
    }
    let count = count.unwrap_or(limit);
    let tables = panel(split, count)?;
    let mut writer = Writer::create(&archive)?;
    writer.integers(
        "seed",
        &(0..count)
            .map(|i| (first + i as u64) as i64)
            .collect::<Vec<_>>(),
    )?;
    writer.integers(
        "club",
        &(0..count)
            .map(|i| (i % CLUBS.len()) as i64)
            .collect::<Vec<_>>(),
    )?;
    let mut both = json!({});
    for name in PROFILES {
        let rows = &tables[name];
        both[name] = json!(rows
            .iter()
            .filter(|r| r[6].abs() > 6. && r[7].abs() > 4.)
            .count());
        writer.rows_f32(name, rows)?;
    }
    writer.finish()?;
    let desc = json!({"version":"joint-spin-v2","split":split,"first_seed":first,"count":count,"clubs":CLUBS,
        "columns":COLUMNS,"both":both,"sha256":checksum(&archive)?});
    let mut output = fs::File::create_new(manifest).map_err(error)?;
    writeln!(
        output,
        "{}",
        serde_json::to_string_pretty(&desc).map_err(error)?
    )
    .map_err(error)?;
    Ok(desc)
}

pub fn panels(directory: &Path, split: &str) -> Result<Tables> {
    let (first, limit, start) = seeds(split)?;
    let path = directory.join("joint").join(format!("{split}.npz"));
    let manifest = read(&path.with_extension("json"))?;
    if manifest["version"] != "joint-spin-v2"
        || manifest["split"] != split
        || manifest["first_seed"] != first
        || manifest["columns"] != json!(COLUMNS)
        || manifest["clubs"] != json!(CLUBS)
    {
        return Err("expected matching joint-spin-v2 manifest".into());
    }
    checked(&path, &manifest)?;
    let mut reader = Reader::open(&path)?;
    let seed = reader.integers("seed")?;
    let n = seed.len();
    if n == 0
        || n > limit
        || manifest["count"] != n
        || !seed
            .iter()
            .enumerate()
            .all(|(i, &s)| s == first as i64 + i as i64)
        || !reader
            .integers("club")?
            .into_iter()
            .eq((0..n).map(|i| (i % CLUBS.len()) as i64))
    {
        return Err("unexpected joint seed range".into());
    }
    let mut tables = Tables::new();
    for name in PROFILES {
        tables.insert(name, reader.rows(name)?);
    }
    let folder = directory.join("data");
    let source = read(&folder.join("manifest.json"))?;
    if source["version"] != "paired-contact-v2" {
        return Err("expected paired-contact-v2 manifest".into());
    }
    let record = &source["splits"][split];
    let csv = folder.join(format!("{split}.csv"));
    checked(&csv, record)?;
    if record["start"] != start || record["count"] != n {
        return Err("incorrect contact count or seed range".into());
    }
    let mut file = csv::Reader::from_path(csv).map_err(error)?;
    if !file.headers().map_err(error)?.iter().eq(HEADER.split(',')) {
        return Err("unexpected contact columns".into());
    }
    let mut free = Vec::with_capacity(n);
    let mut range = Vec::with_capacity(n);
    for (i, row) in file.deserialize::<[f64; 19]>().enumerate() {
        let r = row.map_err(error)?;
        if r.iter().any(|v| !v.is_finite())
            || r[0] != (start + i as u64) as f64
            || r[1] != r[0] % 2.
        {
            return Err("expected matching sizes and disjoint contact seed ranges".into());
        }
        let extract = |j: usize| {
            [
                r[j],
                r[j + 1],
                r[j + 2],
                r[2],
                r[4],
                r[6],
                r[7],
                r[8],
                r[j + 3],
                r[j + 4],
            ]
        };
        free.push(extract(9));
        range.push(extract(14));
    }
    tables.insert("free", free);
    tables.insert("range", range);
    if tables.values().any(|t| {
        t.len() != n
            || t.iter()
                .any(|r| r.iter().any(|v| !v.is_finite()) || r[0] <= 0. || r[3] <= 0. || r[8] < 0.)
    }) {
        return Err("invalid numeric impact records".into());
    }
    Ok(tables)
}
pub fn load_splits(root: &Path) -> Result<Dataset> {
    SPLITS
        .into_iter()
        .map(|k| Ok((k, panels(root, k)?)))
        .collect()
}

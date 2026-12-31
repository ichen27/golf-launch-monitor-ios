use super::{Inputs, Pair, Path, Result, Value};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::File,
    io::{BufRead, BufReader},
};

#[derive(Default)]
pub struct Data {
    pub x: Vec<Inputs>,
    pub y: Vec<Pair>,
}

#[derive(Deserialize)]
struct Event {
    split: String,
    version: Option<String>,
    id: Option<String>,
    family: Option<String>,
    launch: Option<Launch>,
    contact: Option<Contact>,
}

#[derive(Deserialize)]
struct Launch {
    speed: f64,
    loft: f64,
    direction: f64,
    spin: f64,
    axis: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Contact {
    club_speed: f64,
    attack: f64,
    path: f64,
    dynamic_loft: f64,
    face: f64,
    side: f64,
    height: f64,
}

pub fn pilot(root: &Path, splits: &[&str]) -> Result<BTreeMap<String, Data>> {
    const VERSION: &str = "spin-pilot-v1";
    let manifest: Value =
        serde_json::from_reader(File::open(root.join("manifest.json")).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
    if manifest["version"] != VERSION {
        return Err("unexpected pilot version".into());
    }
    let mut out = BTreeMap::new();
    let (mut seen, mut families, mut strikes) = (BTreeSet::new(), BTreeSet::new(), BTreeSet::new());
    for &split in splits {
        if !matches!(split, "train" | "dev" | "test") {
            return Err("unexpected pilot split".into());
        }
        let mut reader = BufReader::new(
            File::open(root.join(format!("{split}.jsonl"))).map_err(|e| e.to_string())?,
        );
        let mut digest = Sha256::new();
        let mut data = Data::default();
        let mut line = vec![];
        loop {
            line.clear();
            if reader
                .read_until(b'\n', &mut line)
                .map_err(|e| e.to_string())?
                == 0
            {
                break;
            }
            digest.update(&line);
            let event: Event = serde_json::from_slice(&line).map_err(|e| e.to_string())?;
            if event.split != split
                || event.version.as_deref() != Some(VERSION)
                || !event.id.is_some_and(|s| !s.is_empty() && seen.insert(s))
                || !event
                    .family
                    .is_some_and(|s| !s.is_empty() && families.insert(s))
            {
                return Err("wrong or repeated pilot event".into());
            }
            let l = event.launch.ok_or("missing pilot launch")?;
            let c = event.contact.ok_or("missing pilot contact")?;
            let x = [
                l.speed,
                l.loft,
                l.direction,
                c.club_speed,
                c.attack,
                c.path,
                c.dynamic_loft,
                c.face,
                c.side,
                c.height,
            ];
            let y = [l.spin, l.axis];
            if x.iter().chain(&y).any(|v| !v.is_finite())
                || l.speed <= 0.
                || c.club_speed <= 0.
                || l.spin < 0.
            {
                return Err("invalid pilot data".into());
            }
            let strike = x.map(|v| {
                let rounded = format!("{v:.7}");
                if rounded == "-0.0000000" {
                    "0.0000000".into()
                } else {
                    rounded
                }
            });
            if !strikes.insert(strike) {
                return Err("duplicate physical input".into());
            }
            data.x.push(x);
            data.y.push(y);
        }
        if data.x.is_empty()
            || manifest["sha256"][split] != format!("{:x}", digest.finalize())
            || manifest["counts"][split] != data.x.len()
        {
            return Err("pilot manifest mismatch".into());
        }
        out.insert(split.into(), data);
    }
    Ok(out)
}

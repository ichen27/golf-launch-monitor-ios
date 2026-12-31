//! Keep the optical pass independent of reference-assisted calibration.
//! The latter consumes only early or out-of-fold reference pairs for each fit.
use lead::{calibration::*, fusion::Heads};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::Path,
};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MODEL: &str = "3a123ada9bc4f99fb96663df5c5525a6e34ab129f6f4f47936ef0b2fe8c628f7";
const CSV: &str = "5392599b155628a00640348b04b9b213d39a21752b476294048aafd9b8de0e64";
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn write(out: &Path, v: &impl Serialize) -> Result<String> {
    let b = serde_json::to_vec(v)?;
    fs::File::create_new(out)?.write_all(&b)?;
    Ok(hash(&b))
}
#[derive(Deserialize)]
struct Axes {
    vanishing: [Mat; 3],
}
struct Session {
    model: Heads,
    shots: Shots,
    groups: BTreeMap<char, Vec<String>>,
    receipt: Value,
}
impl Session {
    fn new(folder: &Path, fit: &Path) -> Result<Self> {
        let weights = fs::read(fit)?;
        if hash(&weights) != MODEL {
            return Err("unexpected weights".into());
        }
        let model: Heads =
            serde_json::from_value(serde_json::from_slice::<Value>(&weights)?["heads"].clone())?;
        let mut receipt = json!({"weights":MODEL});
        let mut read = |key: &str| -> Result<Vec<u8>> {
            let bytes = fs::read(folder.join(key))?;
            receipt[key] = json!(hash(&bytes));
            Ok(bytes)
        };
        let tracks: BTreeMap<String, Evidence> =
            serde_json::from_slice(&read("observations.json")?)?;
        let mut diam: BTreeMap<String, Silhouette> =
            serde_json::from_slice(&read("diameter/arc.json")?)?;
        let axes: Axes = serde_json::from_slice(&read("lines/first.json")?)?;
        let mut shots = Shots::new();
        let mut groups = BTreeMap::new();
        for (i, (letter, n)) in [('A', 52), ('B', 14), ('C', 14)].into_iter().enumerate() {
            let mut group = vec![];
            for j in 1..=n {
                let id = format!("{letter}{j:02}");
                let observation = tracks.get(&id).ok_or("missing track")?.clone();
                let sphere = diam.remove(&id).ok_or("missing shape")?;
                shots.insert(
                    id.clone(),
                    Shot {
                        observation,
                        sphere,
                        mat: axes.vanishing[i],
                    },
                );
                group.push(id);
            }
            groups.insert(letter, group);
        }
        if tracks.len() != 80 || !diam.is_empty() {
            return Err("unexpected inventory".into());
        }
        Ok(Self {
            model,
            shots,
            groups,
            receipt,
        })
    }
    fn predict(&self, ids: &[String], mode: Mode, a: Alignment) -> Result<Readings> {
        ids.iter()
            .map(|id| Ok((id.clone(), self.shots[id].infer(&self.model, mode, a)?)))
            .collect()
    }
    fn panel(&self, readings: &Readings) -> Value {
        let mut shots = json!({});
        for (id, r) in readings {
            shots[id]["auto"] = json!(r);
        }
        json!({"inputs":self.receipt,"weights_sha256":MODEL,"shots":shots})
    }
    fn optical(&self, out: &Path) -> Result<()> {
        let ids = self.shots.keys().cloned().collect::<Vec<_>>();
        fs::create_dir(out)?;
        let mut manifest = json!({"inputs":self.receipt});
        for mode in [
            Mode::Frozen,
            Mode::Range,
            Mode::Mat,
            Mode::Ellipse,
            Mode::Optical,
            Mode::Streak,
        ] {
            let readings = self.predict(&ids, mode, Alignment::default())?;
            let name = format!("{mode:?}");
            manifest["files"][&name] = json!(write(
                &out.join(format!("{name}.json")),
                &self.panel(&readings)
            )?);
        }
        println!(
            "Optical receipt {}",
            write(&out.join("optical-receipt.json"), &manifest)?
        );
        Ok(())
    }
    fn assist(&self, csv: &Path, out: &Path, transfer: bool) -> Result<()> {
        let files: Value = serde_json::from_slice(&fs::read(out.join("optical-receipt.json"))?)?;
        if files["inputs"] != self.receipt {
            return Err("changed optical inputs".into());
        }
        let ids = self.shots.keys().cloned().collect::<Vec<_>>();
        let mut manifest = json!({"inputs":self.receipt,"calibration_csv":CSV});
        if transfer {
            // Exploratory transfer check after reviewing the initial results.
            // Freeze the exact A correction from the early/later protocol.
            let (training, _) = split(&self.groups[&'A'], &self.shots, None);
            let allowed = training.iter().cloned().collect::<BTreeSet<_>>();
            let testing: Vec<_> = ids
                .iter()
                .filter(|id| !allowed.contains(*id))
                .cloned()
                .collect();
            let raw = self.predict(&ids, Mode::Streak, Alignment::default())?;
            if files["files"]["Streak"] != hash(&serde_json::to_vec(&self.panel(&raw))?)
                || allowed.len() != 18
                || testing.len() != 62
            {
                return Err("transfer evidence mismatch".into());
            }
            let targets = subset(csv, &allowed)?;
            let pairs = training
                .iter()
                .filter_map(|id| Some((raw[id].prediction.launch?, targets[id])))
                .collect::<Vec<_>>();
            let alignment = Alignment::fit(&pairs)?;
            let check = self.predict(&testing, Mode::Streak, alignment)?;
            manifest["panels"]["Transfer"]["A"] = json!({"training":training,"testing":testing,"alignment":alignment,"pairs":pairs.len()});
            manifest["files"]["Transfer"] =
                json!(write(&out.join("Transfer.json"), &self.panel(&check))?);
            println!(
                "Transfer receipt {}",
                write(&out.join("transfer-receipt.json"), &manifest)?
            );
            return Ok(());
        }
        for mode in [Mode::Optical, Mode::Streak] {
            let raw = self.predict(&ids, mode, Alignment::default())?;
            if files["files"][format!("{mode:?}")] != hash(&serde_json::to_vec(&self.panel(&raw))?)
            {
                return Err("changed optical prediction".into());
            }
            for (label, folds) in [
                ("Later", vec![None]),
                ("Blocks", vec![Some(0), Some(1), Some(2)]),
            ] {
                let name = format!("{mode:?}{label}");
                let mut check = Readings::new();
                for (take, group) in &self.groups {
                    for &fold in &folds {
                        let (training, testing) = split(group, &self.shots, fold);
                        let allowed = training.iter().cloned().collect::<BTreeSet<_>>();
                        let targets = subset(csv, &allowed)?;
                        let pairs = training
                            .iter()
                            .filter_map(|k| Some((raw[k].prediction.launch?, targets[k])))
                            .collect::<Vec<_>>();
                        let correction = Alignment::fit(&pairs)?;
                        for (id, r) in self.predict(&testing, mode, correction)? {
                            if allowed.contains(&id) || check.insert(id, r).is_some() {
                                return Err("reused validation shot".into());
                            }
                        }
                        manifest["panels"][&name][format!("{take}-{}", fold.unwrap_or(0))] = json!({"training":training,"testing":testing,"alignment":correction,"pairs":pairs.len()});
                    }
                }
                let expected = if label == "Later" { 52 } else { 80 };
                if check.len() != expected {
                    return Err("incomplete evaluation".into());
                }
                manifest["files"][&name] = json!(write(
                    &out.join(format!("{name}.json")),
                    &self.panel(&check)
                )?);
            }
        }
        println!(
            "Assisted receipt {}",
            write(&out.join("assisted.json"), &manifest)?
        );
        Ok(())
    }
}
// Immutable legacy CSV is a rectangular, unquoted table. Gate by ID before
// parsing a single reference. This code is not invoked in the optical pass.
fn subset(csv: &Path, allowed: &BTreeSet<String>) -> Result<Labels> {
    let bytes = fs::read(csv)?;
    if hash(&bytes) != CSV {
        return Err("incorrect reference archive".into());
    }
    let mut labels = Labels::new();
    for row in std::str::from_utf8(&bytes)?.lines().skip(1) {
        let (id, _) = row.split_once(',').ok_or("invalid row")?;
        if !allowed.contains(id) {
            continue;
        }
        let cols = row.split(',').collect::<Vec<_>>();
        let launch = [cols[19].parse()?, cols[20].parse()?, cols[21].parse()?];
        if labels.insert(id.into(), launch).is_some() {
            return Err("duplicate calibration ID".into());
        }
    }
    if labels.len() != allowed.len() {
        return Err("missing calibration references".into());
    }
    Ok(labels)
}
fn main() -> Result<()> {
    let a = std::env::args().skip(1).collect::<Vec<_>>();
    match a.as_slice() {
        [op, folder, weights, out] if op == "optical" => {
            Session::new(folder.as_ref(), weights.as_ref())?.optical(out.as_ref())
        }
        [op, folder, weights, out, csv] if op == "assisted" || op == "transfer" => {
            Session::new(folder.as_ref(), weights.as_ref())?.assist(csv.as_ref(), out.as_ref(), op == "transfer")
        }
        _ => Err(
            "expected optical RUN WEIGHTS NEW_OUTPUT or {assisted|transfer} RUN WEIGHTS OPTICAL_OUTPUT CSV"
                .into(),
        ),
    }
}

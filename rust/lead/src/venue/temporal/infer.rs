//! Prediction receives only RGB or audited causal features. No references
//! are read until the submission has been sealed and scoring requested.
use super::*;
use crate::{npz::Reader, zones::SIZE};
use dimple_ios_tools::data::write_new;
use features::{peaks, signals, Raw};
use model::{load_models, Forest};

pub struct Models {
    classifiers: [Forest; 2],
    thresholds: [f64; 2],
}
impl Models {
    pub fn load(dir: &Path) -> Result<Self> {
        let h = load(&dir.join("thresholds.json"))?;
        Ok(Self {
            classifiers: load_models(dir)?,
            thresholds: [
                number(&h["single"]["threshold"])?,
                number(&h["temporal"]["threshold"])?,
            ],
        })
    }
    pub fn decisions(&self, raw: &[Raw], rgb: &[u8], times: Option<&[f64]>) -> Result<Value> {
        if rgb.len() != raw.len() * SIZE
            || raw.is_empty()
            || times.is_some_and(|t| {
                t.len() != raw.len()
                    || t.windows(2).any(|a| a[1] <= a[0])
                    || t.iter().any(|v| !v.is_finite())
            })
        {
            return Err("unexpected timing or frame count".into());
        }
        let mut out = json!({});
        let mut fits = BTreeMap::new();
        let timing = clock::Timing {
            times,
            ..Default::default()
        };
        for (j, name) in MODELS.into_iter().enumerate() {
            let p = self.classifiers[j].probabilities(raw, j == 1)?;
            let mut alarms = vec![];
            for i in peaks(&p, self.thresholds[j], 38)? {
                let fit = match fits.entry(i) {
                    std::collections::btree_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        e.insert(clock::estimate(rgb, i, timing)?)
                    }
                };
                let mut alarm = fit.clone();
                alarm["trigger"] = json!(i);
                alarm["prob"] = json!(p[i]);
                alarms.push(alarm)
            }
            out[name] = json!(alarms)
        }
        Ok(out)
    }
}

pub(super) fn recording(
    path: &Path,
    infer: impl FnOnce(&[Raw], &[u8], &[f64]) -> Result<Value>,
) -> Result<Value> {
    let mut f = Reader::open(path)?;
    let (shape, rgb) = f.bytes("pixels")?;
    let times = f.vector("times")?;
    if shape != [times.len(), 192, 192, 3] {
        return Err("invalid phone recording".into());
    }
    let raw = signals(&rgb)?.0;
    let results = infer(&raw, &rgb, &times)?;
    Ok(json!({"results":results,"times":times,"sha256":digest(path)?}))
}
fn measured(root: &Path, entry: &Value, models: &Models) -> Result<Value> {
    let role = text(&entry["split"])?;
    let panel = text(&entry["panel"])?;
    if !matches!(role, "dev" | "test") || !PANELS.contains(&panel) {
        return Err("invalid panel".into());
    }
    let code = atom(text(&entry["file"])?)?;
    let f = root.join(format!("features/{role}/{panel}/{code}.npz"));
    if entry["features"] != digest(&f)? {
        return Err("changed temporal features".into());
    }
    let frames = stream::decode(
        &root.join(format!("streams/{role}/{code}.npz")),
        panel == "covered",
    )?;
    if stream::hash(&frames) != entry["pixels"] {
        return Err("changed playback".into());
    }
    models.decisions(&Reader::open(&f)?.rows_f32("raw")?, &frames, None)
}
pub fn predict(root: &Path, role: &str, real: Option<&Path>, dest: &Path) -> Result<Value> {
    verify_frozen(root)?;
    if !matches!(role, "real" | "dev" | "test") {
        return Err("invalid split".into());
    }
    let models = Models::load(&root.join("models"))?;
    fs::create_dir(dest)?;
    let mut receipt = json!({});
    if role == "real" {
        let mut out = json!({});
        for file in fs::read_dir(real.ok_or("phone inputs required")?)? {
            let p = file?.path();
            if p.extension().is_none_or(|ext| ext != "npz") {
                continue;
            }
            let name = p
                .file_name()
                .and_then(|f| f.to_str())
                .ok_or("non-UTF8 recording name")?;
            out[name] = recording(&p, |x, rgb, times| models.decisions(x, rgb, Some(times)))?;
        }
        if map(&out)?.is_empty() {
            return Err("no phone recordings".into());
        }
        let path = dest.join("replay.json");
        write_new(&path, &out)?;
        receipt["replay"] = json!(digest(&path)?);
    } else {
        let manifest = load(&root.join("protocol/features.json"))?;
        for panel in PANELS {
            let mut out = json!({});
            for entry in list(&manifest)?
                .iter()
                .filter(|v| v["split"] == role && v["panel"] == panel)
            {
                let key = text(&entry["file"])?;
                if out.get(key).is_some() {
                    return Err("duplicate stream".into());
                }
                out[key] = measured(root, entry, &models)?;
            }
            if map(&out)?.len() != if role == "dev" { 234 } else { 351 } {
                return Err("incomplete predictions".into());
            }
            let path = dest.join(format!("{panel}.json"));
            write_new(&path, &out)?;
            receipt[panel] = json!(digest(&path)?);
        }
    }
    write_new(&dest.join("receipt.json"), &receipt)?;
    Ok(receipt)
}

#[cfg(test)]
#[test]
fn archived_trigger_probabilities_and_optical_clock() -> Result<()> {
    let Some(base) = std::env::var_os("LEAD_TEMPORAL_MODELS") else {
        return Ok(());
    };
    let root = Path::new(&base);
    let models = Models::load(&root.join("models"))?;
    let manifest = load(&root.join("protocol/features.json"))?;
    for panel in PANELS {
        let reference = load(&root.join(format!("returns/dev/{panel}.json")))?;
        let entry = list(&manifest)?
            .iter()
            .find(|v| {
                v["split"] == "dev"
                    && v["panel"] == panel
                    && !reference[text(&v["file"]).unwrap()]["temporal"]
                        .as_array()
                        .unwrap()
                        .is_empty()
            })
            .ok_or("no development launches")?;
        let got = measured(root, entry, &models)?;
        crate::venue::camera_study::compare(&got, &reference[text(&entry["file"])?], panel)?;
    }
    Ok(())
}

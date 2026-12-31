//! Check exact model bytes and their trusted private source receipts before
//! shipping. A digest binds bytes to the receipt. It does not authenticate
//! a download or authorize arbitrary training sources.
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

mod json_reader;
mod spin;
mod stage;
#[cfg(test)]
mod tests;
pub use spin::{verify_spin, SPIN_SOURCE};
pub use stage::stage;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
pub type Settings = BTreeMap<String, PathBuf>;
pub const NATIVE: &str = "dimple-flight-detector-1";
pub const LEAD: &str = "dimple-lead-temporal-1";
pub const SOURCE: &str = "coupled-rtx-only-v1";
pub const RELEASE: &str = "coupled-7i-1";
pub const RIG: &str = "8f37e108c64502a3a7b2257b759304e6a1f930b2b9ba7742aa4eed592002a92b";
pub const EXPANSION: &str = "b55931bb24fc6ef9c3e26e07db3161f679e4eff9ea5a8a2e866884cc207be01e";
pub const SWEEP: &str = "1baf571c1da177bde83b3a702658c52c7acfa12136bc01278bd72dd191826a71";
pub const BAG: [&str; 4] = [
    SWEEP,
    "2a074dd3864b46d23ea988eea179a9de63e2c712d9e089dc494d2ff819144454",
    "91dd1d32213417039c3ae2cd35aeaf5f9a6ee2a41005d8b97a8f32c0e19ad51f",
    "91c4b97503b1a5c3ff0c26cbb7ac8bbcec4d11822513abd3fe6a82c4d76c8a04",
];
pub const COMPONENTS: [(&str, &str); 5] = [
    (
        "flight and motion",
        "3da0d2d614897febd98a78e30dfe2e3c102c88a02d4f124ae294f1546b756d7c",
    ),
    (
        "Fairway",
        "56540c8c50d148e16acf78296fd97f1c5ee7b38168e2ffa206de5e36f8c9cdb7",
    ),
    (
        "Range",
        "76701c3118b2f4d200353f4e7b9dbb3b2eb8211277ceed1aff9441c1d76051d8",
    ),
    (
        "Home",
        "551c52e6c4231bb4f02ebdbd754ce75795792848bdda91f0635d379a6f326deb",
    ),
    (
        "Bay",
        "39d91e9fffa05b284cf1d2b18b80e94986ccce3a59ebb840958085be942a559d",
    ),
];
const DETECTOR_RECEIPT: &str = "flight-detector-receipt.json";
const LEAD_RECEIPT: &str = "fit.json";
pub fn provenance(plans: &[&str]) -> Value {
    let plans: BTreeSet<_> = plans.iter().collect();
    let components = BTreeMap::from(COMPONENTS);
    json!({"training_source":SOURCE,"scene":{"release":RELEASE,"rig":RIG,"components":components},"plans":plans})
}

fn require(ok: bool, reason: &str) -> Result<()> {
    if !ok {
        return Err(reason.to_string().into());
    }
    Ok(())
}
fn sha(v: &Value) -> bool {
    v.as_str().is_some_and(|s| {
        s.len() == 64
            && s.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    })
}
fn hash(raw: &[u8]) -> String {
    format!("{:x}", Sha256::digest(raw))
}
fn positive(v: &Value) -> bool {
    v.as_u64().is_some_and(|n| n > 0)
}
fn finite(v: &Value) -> bool {
    v.as_f64().is_some_and(f64::is_finite)
}
fn exact(v: &Value, fields: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|m| m.len() == fields.len() && fields.iter().all(|key| m.contains_key(*key)))
}
fn vector(v: &Value, n: usize, p: impl Fn(f64) -> bool) -> bool {
    v.as_array()
        .is_some_and(|a| a.len() == n && a.iter().all(|x| x.as_f64().is_some_and(&p)))
}
fn receipt(path: &Path, name: &str) -> Result<Value> {
    let file = path.with_file_name(name);
    let bytes = fs::read(file).map_err(|e| format!("missing private receipt {name}: {e}"))?;
    json_reader::decode(&bytes)
}
fn native(r: &Value) -> Result<()> {
    let bad = "unexpected native detector training sources";
    let count = r["components"].as_u64().ok_or(bad)?;
    let matched = r["matched"].as_u64().ok_or(bad)?;
    let sweep = r["sweep_components"].as_u64().ok_or(bad)?;
    let manifests = r["manifests"].as_array().ok_or(bad)?;
    let mut seen = BTreeSet::new();
    let plans = if sweep == 0 {
        json!([EXPANSION])
    } else {
        json!([SWEEP, EXPANSION])
    };
    require(
        r["schema"] == NATIVE
            && sha(&r["trainer"])
            && sha(&r["bridge"])
            && !manifests.is_empty()
            && manifests.iter().all(|x| sha(x) && seen.insert(x.as_str()))
            && matched > 0
            && matched < count
            && sweep < count
            && r["plans"] == plans,
        bad,
    )
}
fn lead(r: &Value) -> Result<()> {
    let bad = "unexpected Lead training sources";
    let plans = r["plans"].as_array().ok_or(bad)?;
    let audit = &r["audit"];
    require(
        sha(&r["detector"])
            && positive(&r["training_rows"])
            && positive(&r["development_rows"])
            && sha(&audit["render_sha256"])
            && r["plans"] == audit["plans"]
            && plans
                .iter()
                .all(|v| v.as_str().is_some_and(|s| BAG.contains(&s)))
            && plans
                .windows(2)
                .all(|pair| pair[0].as_str() < pair[1].as_str()),
        bad,
    )
}
fn camera_bytes(path: &Path, expected: Option<&str>) -> Result<(Vec<u8>, Value, Value)> {
    let raw = fs::read(path)?;
    let v = json_reader::decode(&raw)?;
    let schema = v["schema"].as_str().ok_or("missing camera model schema")?;
    require(
        matches!(schema, NATIVE | LEAD) && expected.is_none_or(|s| s == schema),
        "unexpected camera model schema",
    )?;
    let (name, key) = if schema == NATIVE {
        (DETECTOR_RECEIPT, "detector")
    } else {
        (LEAD_RECEIPT, "model")
    };
    let r = receipt(path, name)?;
    require(
        r["scene"] == provenance(&[])["scene"]
            && r["training_source"] == SOURCE
            && r[key] == hash(&raw)
            && r["plans"]
                .as_array()
                .is_some_and(|p| !p.is_empty() && p.iter().all(sha))
            && r.get("optical_seeds").is_none()
            && r.get("augmentation_components").is_none(),
        "expected matching coupled RTX-only camera receipt",
    )?;
    if schema == NATIVE {
        native(&r)?;
    } else {
        lead(&r)?;
    }
    Ok((raw, v, r))
}
/// Validate training sources and return the full private receipt to offline
/// evaluation. App staging emits only the four reviewed public fields.
pub fn verify_model(path: &Path, expected: Option<&str>) -> Result<Value> {
    Ok(camera_bytes(path, expected)?.2)
}
fn check_lead(v: &Value) -> Result<()> {
    for (layer, width, count) in [
        ("temporal", 45, 12),
        ("first", 64, 48),
        ("second", 48, 32),
        ("output", 32, 8),
    ] {
        for (key, n) in [("weights", width * count), ("bias", count)] {
            if !vector(&v[layer][key], n, |x| x.abs() <= 100.) {
                return Err(format!("invalid Lead {layer} {key}").into());
            }
        }
    }
    require(
        vector(&v["mean"], 103, |x| x.abs() < 1e5)
            && vector(&v["scale"], 103, |x| x > 0. && x < 1e6)
            && ["ballThreshold", "clubThreshold"]
                .iter()
                .all(|key| v[key].as_f64().is_some_and(|x| (0.05..=0.99).contains(&x))),
        "invalid Lead normalization or threshold",
    )
}

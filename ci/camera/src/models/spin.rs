//! Strictly real-only regulation spin prior. The private receipt and holdout
//! history are checked here and never copied into a device bundle.
use super::*;
pub const SPIN_SOURCE: &str = "trackman-real-only-v1";
pub(super) const RECEIPT: &str = "spin-receipt.json";

fn date(text: &str) -> Option<(u16, u8, u8)> {
    let s = text.as_bytes();
    let raw = match s.len() {
        8 => text.to_owned(),
        10 if s[4] == b'-' && s[7] == b'-' => text.replace('-', ""),
        _ => return None,
    };
    if raw.len() != 8 || !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year = raw[..4].parse::<u16>().ok()?;
    let month = raw[4..6].parse::<u8>().ok()?;
    let day = raw[6..].parse::<u8>().ok()?;
    let leap = year.is_multiple_of(4) && (!year.is_multiple_of(100) || year.is_multiple_of(400));
    let max = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    (year > 0 && day > 0 && day <= max).then_some((year, month, day))
}
fn tree(tree: &Value) -> Result<()> {
    let nodes = tree
        .as_array()
        .filter(|a| !a.is_empty())
        .ok_or("expected a nonempty prior tree")?;
    let mut seen = vec![false; nodes.len()];
    seen[0] = true;
    for (i, node) in nodes.iter().enumerate() {
        require(
            seen[i]
                && exact(
                    node,
                    &["feature", "left", "right", "threshold", "back", "side"],
                )
                && ["threshold", "back", "side"]
                    .iter()
                    .all(|k| finite(&node[k])),
            "invalid prior tree node",
        )?;
        let edge = |k: &str| node[k].as_i64().ok_or("invalid prior tree edge");
        let (f, l, r) = (edge("feature")?, edge("left")?, edge("right")?);
        if (f, l, r) == (-2, -1, -1) {
            continue;
        }
        require(
            (0..3).contains(&f)
                && (i as i64) < l
                && l < r
                && r < nodes.len() as i64
                && !seen[l as usize]
                && !seen[r as usize],
            "invalid prior tree edges",
        )?;
        seen[l as usize] = true;
        seen[r as usize] = true;
    }
    Ok(())
}
pub(super) fn checked(path: &Path) -> Result<(Vec<u8>, Value)> {
    let raw = fs::read(path)?;
    let m = json_reader::decode(&raw)?;
    require(
        exact(
            &m,
            &["version", "training_source", "lower", "upper", "trees"],
        ) && m["version"].as_u64() == Some(2)
            && m["training_source"] == SPIN_SOURCE,
        "expected a v2 real-only spin prior without an optical ranker",
    )?;
    require(
        vector(&m["lower"], 3, f64::is_finite)
            && vector(&m["upper"], 3, f64::is_finite)
            && (0..3).all(|i| m["lower"][i].as_f64() <= m["upper"][i].as_f64()),
        "invalid spin prior bounds",
    )?;
    for t in m["trees"]
        .as_array()
        .filter(|a| a.len() == 120)
        .ok_or("expected 120 prior trees")?
    {
        tree(t)?;
    }
    let r = receipt(path, RECEIPT)?;
    let bad = "invalid real-only spin receipt";
    let holdout = r["holdout"].as_str().and_then(date).ok_or(bad)?;
    let counts = r["train_counts"].as_object().ok_or(bad)?;
    require(
        exact(
            &r,
            &[
                "training_source",
                "sha256",
                "records_sha256",
                "train_counts",
                "holdout",
                "holdout_rows",
            ],
        ) && r["training_source"] == SPIN_SOURCE
            && r["sha256"] == hash(&raw)
            && sha(&r["records_sha256"])
            && positive(&r["holdout_rows"])
            && counts.len() >= 2
            && counts
                .iter()
                .all(|(d, n)| positive(n) && date(d).is_some_and(|d| d < holdout)),
        bad,
    )?;
    Ok((raw, m))
}
pub fn verify_spin(path: &Path) -> Result<Value> {
    Ok(checked(path)?.1)
}

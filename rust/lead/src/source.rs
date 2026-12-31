//! Read each historical delivery exactly once. No ball measurement is deserialized.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
pub type Folds = BTreeMap<String, (String, i32)>;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Delivery {
    pub club_mph: f64,
    pub attack_deg: f64,
    pub path_deg: f64,
    pub face_deg: f64,
    pub loft_deg: f64,
    pub toe_mm: f64,
    pub high_mm: f64,
}
impl Delivery {
    pub fn values(self) -> [f64; 7] {
        [
            self.club_mph,
            self.attack_deg,
            self.path_deg,
            self.face_deg,
            self.loft_deg,
            self.toe_mm,
            self.high_mm,
        ]
    }
}

#[derive(Deserialize)]
struct Row {
    key: String,
    date: String,
    club: Option<String>,
    hand: Option<String>,
    delivery_complete: bool,
    delivery: serde_json::Value,
    flags: Option<Vec<String>>,
}

#[derive(Debug)]
pub struct Shot {
    pub group: String,
    pub fold: i32,
    pub split: &'static str,
    pub heads: &'static [&'static str],
    pub delivery: Delivery,
}

#[derive(Default, Serialize)]
pub struct Counts {
    total: usize,
    incomplete: usize,
    other_hand_or_unknown: usize,
    unsupported_club: usize,
    delivery_warning: usize,
    pub selected: usize,
    with_outcome_warning: usize,
}

pub fn read(text: &str, folds: &Folds) -> Result<(Vec<Shot>, Counts), String> {
    let mut seen = HashSet::new();
    let mut dates = BTreeMap::new();
    let mut counts = Counts::default();
    let mut shots = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let row: Row = serde_json::from_str(line).map_err(|e| format!("row {}: {e}", i + 1))?;
        let (date, fold) = folds.get(&row.key).ok_or("unmapped shot")?;
        if row.date != *date
            || !seen.insert(row.key.clone())
            || dates.insert(date, *fold).is_some_and(|prev| prev != *fold)
            || *fold < -1
        {
            return Err("duplicate identity, date mismatch or inconsistent fold".into());
        }
        counts.total += 1;
        if !row.delivery_complete {
            counts.incomplete += 1;
            continue;
        }
        if row.hand.as_deref() != Some("Right") {
            counts.other_hand_or_unknown += 1;
            continue;
        }
        let heads: &'static [&str] = match row.club.as_deref() {
            Some("Driver") => &["tsi3", "stealth_plus"],
            Some("7Iron") => &["pro241"],
            _ => {
                counts.unsupported_club += 1;
                continue;
            }
        };
        // The raw reader preserves absent quality metadata as null. Keep the
        // attempt in the inventory without treating its delivery as trusted.
        let Some(flags) = row.flags else {
            counts.delivery_warning += 1;
            continue;
        };
        if flags.iter().any(|f| {
            !matches!(
                f.as_str(),
                "SpinRate" | "SpinAxis" | "LaunchAngle" | "LaunchDirection" | "BallSpeed"
            )
        }) {
            counts.delivery_warning += 1;
            continue;
        }
        let delivery: Delivery = serde_json::from_value(row.delivery)
            .map_err(|e| format!("bad complete delivery at {}: {e}", i + 1))?;
        if delivery.club_mph <= 0. || delivery.values().iter().any(|v| !v.is_finite()) {
            return Err("invalid measured delivery".into());
        }
        // The earlier sessions are development history. Keep the existing later
        // check dates together, and take one whole earlier fold for vision dev.
        let split = match fold {
            -1 => "test",
            14 => "dev",
            _ => "train",
        };
        counts.selected += 1;
        counts.with_outcome_warning += usize::from(!flags.is_empty());
        shots.push(Shot {
            group: row.key,
            fold: *fold,
            split,
            heads,
            delivery,
        });
    }
    if counts.total != folds.len() || shots.is_empty() {
        return Err("inventory/fold mismatch or no supported shots".into());
    }
    shots.sort_by(|a, b| a.group.cmp(&b.group));
    Ok((shots, counts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture() -> (serde_json::Value, Folds) {
        let row = json!({"key":"id","date":"date","delivery_complete":true,"flags":["SpinRate"],"club":"Driver","hand":"Right",
            "delivery":{"club_mph":95,"attack_deg":2,"face_deg":-1,"path_deg":4,"loft_deg":14,"toe_mm":-47,"high_mm":0}});
        (row, BTreeMap::from([("id".into(), ("date".into(), -1))]))
    }
    #[test]
    fn keep_joint_tail_and_ignore_outcomes() {
        let (mut row, map) = fixture();
        let (first, c) = read(&row.to_string(), &map).unwrap();
        assert_eq!(c.with_outcome_warning, 1);
        row["launch"] = json!({"spin_rate":99999});
        row["flags"] = json!([]);
        let (second, _) = read(&row.to_string(), &map).unwrap();
        assert_eq!(first[0].delivery, second[0].delivery);
        assert_eq!(
            first[0].delivery.values(),
            [95., 2., 4., -1., 14., -47., 0.]
        );
        assert_eq!(first[0].heads.len(), 2);
        assert_eq!(first[0].split, "test");
    }
    #[test]
    fn unknown_quality_does_not_discard_the_batch() {
        let (mut row, mut folds) = fixture();
        let trusted = row.to_string();
        row["key"] = json!("ungraded");
        row["flags"] = json!(null);
        folds.insert("ungraded".into(), ("date".into(), -1));
        let (shots, counts) = read(&format!("{row}\n{trusted}"), &folds).unwrap();
        assert_eq!(
            (counts.total, counts.delivery_warning, counts.selected),
            (2, 1, 1)
        );
        assert_eq!(shots[0].group, "id");
    }
    #[test]
    fn reject_leaking_or_malformed_groups() {
        let (mut row, mut map) = fixture();
        assert!(read(&format!("{row}\n{row}"), &map).is_err());
        let old = row.to_string();
        row["key"] = json!("next");
        map.insert("next".into(), ("date".into(), 14));
        assert!(read(&format!("{old}\n{row}"), &map).is_err());
        row["delivery"]["high_mm"] = json!(null);
        assert!(read(&row.to_string(), &map).is_err());
    }
}

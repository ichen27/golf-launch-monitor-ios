//! Historic matched synthetic families. Appearance and allocation use the
//! original MT19937 integer seeding and sampling order. Ground and camera
//! products each use their own independent streams.
use super::{text, value};
use crate::{
    impact::contact::forest::Mt19937,
    spin_evidence::dual::{capture::club_name, scene::event_tee},
    venue::flight_study::splits,
};
use dimple_ios_tools::Result;
use serde_json::{json, Value};
use std::collections::BTreeSet;
pub mod ground;
mod swing;
pub use swing::*;
pub const ENVIRONMENTS: [&str; 3] = ["course", "range", "simulator"];
pub const SPLITS: [(&str, usize); 3] = [("train", 144), ("dev", 36), ("test", 36)];

struct Scheduler(Mt19937);
impl Scheduler {
    fn new(seed: u32) -> Self {
        Self(Mt19937::from_words(&[seed]))
    }
    fn index(&mut self, n: usize) -> usize {
        let bits = n.ilog2() + 1;
        loop {
            let draw = (self.0.draw() >> (32 - bits)) as usize;
            if draw < n {
                return draw;
            }
        }
    }
    fn fraction(&mut self) -> f64 {
        let a = (self.0.draw() >> 5) as f64;
        let b = (self.0.draw() >> 6) as f64;
        (a * 67_108_864. + b) / 9_007_199_254_740_992.
    }
    fn uniform(&mut self, a: f64, b: f64) -> f64 {
        let x = a + (b - a) * self.fraction();
        format!("{x:.3}").parse().unwrap()
    }
    fn choose<T: Copy, const N: usize>(&mut self, x: [T; N]) -> T {
        x[self.index(N)]
    }
    fn shuffle<T>(&mut self, x: &mut [T]) {
        for i in (1..x.len()).rev() {
            x.swap(i, self.index(i + 1))
        }
    }
    fn pairs(&mut self, mut pool: Vec<usize>) -> Vec<usize> {
        let n = pool.len();
        let k = n / 6;
        if n <= 21
            + if k > 5 {
                (3 * k).next_power_of_two()
            } else {
                0
            }
        {
            (0..k)
                .map(|_| {
                    let j = self.index(pool.len());
                    pool.swap_remove(j)
                })
                .collect()
        } else {
            let mut selected = BTreeSet::new();
            while selected.len() < k {
                selected.insert(pool[self.index(n)]);
            }
            selected.into_iter().collect()
        }
    }
}
pub fn design(event: &Value, environment: &str, seed: u32) -> Result<Value> {
    let mut rng = Scheduler::new(seed);
    let club = club_name(text(&event["club"])?)?;
    let wedge = !club.ends_with('i') && super::equipment::scale(&club).is_none();
    let descending = value(&event["delivery"]["attack"])? < -1.5;
    let mut disturbance = "none";
    let ground = match environment {
        "course" if club == "Driver" => "tee-grass",
        "course"
            if wedge
                && descending
                && matches!(text(&event["shape"])?, "Heavy" | "Chip" | "Partial")
                && rng.fraction() < 0.5 =>
        {
            disturbance = "sand-splash";
            "sand"
        }
        "course" => {
            let ground = rng.choose(["fairway", "fairway", "rough"]);
            if descending
                && (wedge || club.ends_with('i'))
                && (event["shape"] == "Heavy" || rng.fraction() < 0.52)
            {
                disturbance = "divot";
            }
            ground
        }
        "range" => rng.choose(["tee-grass", "mat", "mat"]),
        "simulator" => "mat",
        _ => return Err("unknown environment".into()),
    };
    let mut motion = Scheduler::new(seed.wrapping_add(713856));
    let lighting = if environment == "simulator" {
        rng.choose(["cool-led", "warm-led"])
    } else {
        rng.choose(["sun", "low-sun", "overcast"])
    };
    let ball = rng.choose(["white", "yellow", "orange", "pink"]);
    let finish = rng.choose(["chrome", "satin", "black"]);
    let shirt = rng.choose([
        [0.024, 0.13, 0.20],
        [0.58, 0.62, 0.59],
        [0.23, 0.034, 0.055],
        [0.068, 0.29, 0.22],
    ]);
    let skin = rng.choose([
        [0.18, 0.073, 0.038],
        [0.48, 0.23, 0.135],
        [0.73, 0.41, 0.285],
        [0.31, 0.138, 0.071],
    ]);
    let trousers = rng.choose([[0.04, 0.04, 0.055], [0.36, 0.27, 0.16], [0.105, 0.13, 0.15]]);
    let stature = rng.uniform(1.62, 1.91);
    let tempo = rng.uniform(0.86, 1.14);
    let (delay, drop) = if club == "7i" {
        (
            json!(motion.uniform(0.015, 0.22)),
            json!(motion.uniform(0., 0.24)),
        )
    } else {
        (json!(0), json!(0))
    };
    let distance = rng.uniform(3.45, 4.35);
    let lateral = rng.uniform(-0.45, 1.10);
    let height = rng.uniform(0.87, 1.23);
    let focal = 587 + rng.index(134);
    let readout = rng.choose([0.0015, 0.0025, 0.0033]);
    let exposure = rng.choose([0.0005, 0.001, 0.0016]);
    let mut scene = json!({"seed":seed,"environment":environment,"ground":ground,"disturbance":disturbance,
         "lighting":lighting,"ball":ball,"finish":finish,
         "golfer":{"shirt":shirt,"skin":skin,"trousers":trousers,"stature":stature,"tempo":tempo,"transition_delay":delay,"grip_drop":drop},
         "camera":{"distance":distance,"lateral":lateral,"height":height,"focal":focal,"readout":readout,"exposure":exposure}});
    if event_tee(event)?.is_some() {
        scene["tee_mm"] = event["teeMM"].clone()
    }
    Ok(scene)
}
pub fn inventory(r: &Value) -> Value {
    json!({"dataset":"omni-scenes","version":"1","event_id":r["event"],"family_id":r["family"],"split":r["split"],
        "seed":r["scene"]["seed"],"modality":"rendered","view":"behind","variant":if r["control"]==true{"miss"}else{"strike"}})
}
pub fn assignments(events: &[Value]) -> Result<Vec<Value>> {
    let mut rows = Vec::new();
    if events.len() != 216 {
        return Err("incomplete synthetic cohort".into());
    }
    for (k, (split, n)) in SPLITS.into_iter().enumerate() {
        let mut group = events
            .iter()
            .filter(|v| v["split"] == split)
            .collect::<Vec<_>>();
        if group.len() != n || group.iter().any(|v| v["index"].as_u64().is_none()) {
            return Err("incomplete split or missing index".into());
        }
        group.sort_by_key(|e| e["index"].as_u64());
        let mut rng = Scheduler::new(5391 + k as u32);
        let mut rooms = ENVIRONMENTS.repeat(n / 3);
        rng.shuffle(&mut rooms);
        let mut pairs = BTreeSet::new();
        for room in ENVIRONMENTS {
            let pool = (0..n).filter(|&i| rooms[i] == room).collect();
            pairs.extend(rng.pairs(pool));
        }
        for (i, (e, room)) in group.into_iter().zip(rooms).enumerate() {
            let mut scene = design(e, room, (14_000_000 + k * 1000 + i) as u32)?;
            for miss in 0..=usize::from(pairs.contains(&i)) {
                if miss == 1 {
                    scene["disturbance"] = json!("none")
                }
                rows.push(json!({"event":e["id"],"family":e.get("family").unwrap_or(&e["id"]),"split":split,
                    "club":club_name(text(&e["club"])?)?,"shape":e["shape"],"control":miss==1,"scene":scene}));
            }
        }
    }
    splits::check(
        &rows.iter().map(inventory).collect::<Vec<_>>(),
        &splits::Options::default(),
    )?;
    Ok(rows)
}
pub fn events() -> Result<Vec<Value>> {
    let output = std::process::Command::new("node")
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vision/omni_events.mjs"
        ))
        .output()?;
    if !output.status.success() {
        return Err("shared engine scene generation failed".into());
    }
    String::from_utf8(output.stdout)?
        .lines()
        .map(|s| Ok(serde_json::from_str(s)?))
        .collect()
}
pub fn roster() -> Result<Vec<Value>> {
    include_str!("../../../../../examples/omniverse/scenes/schedule.jsonl")
        .lines()
        .map(|s| Ok(serde_json::from_str(s)?))
        .collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn published_assignments_and_split_isolation() -> Result<()> {
        let mut events = events()?;
        let original = roster()?;
        let rows = assignments(&events)?;
        assert_eq!(rows.len(), 252);
        for (i, (row, old)) in rows.iter().zip(&original).enumerate() {
            assert_eq!(row, old, "row {i}");
        }
        for (split, count) in SPLITS {
            for room in ENVIRONMENTS {
                let mut counts = [0; 2];
                for r in rows
                    .iter()
                    .filter(|r| r["split"] == split && r["scene"]["environment"] == room)
                {
                    counts[usize::from(r["control"] == true)] += 1
                }
                assert_eq!(counts, [count / 3, count / 18]);
            }
        }
        events.reverse();
        assert_eq!(assignments(&events)?, rows);
        events[0]["family"] = json!("shared");
        events.last_mut().unwrap()["family"] = json!("shared");
        assert!(assignments(&events).is_err());
        Ok(())
    }
    #[test]
    fn conditional_debris_and_support() -> Result<()> {
        let mut e = json!({"club":"7 iron","delivery":{"attack":-2.},"shape":"Heavy","teeMM":0});
        let scene = design(&e, "course", 3)?;
        assert_eq!(scene["disturbance"], "divot");
        e["delivery"]["attack"] = json!(0.);
        assert_eq!(design(&e, "course", 3)?["disturbance"], "none");
        assert_eq!(design(&e, "simulator", 3)?["ground"], "mat");
        assert!(design(&e, "unknown", 3).is_err());
        e["config"] = json!({"teeMM":1});
        assert!(design(&e, "range", 3).is_err());
        Ok(())
    }
}

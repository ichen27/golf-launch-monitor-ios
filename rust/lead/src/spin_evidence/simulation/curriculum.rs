//! Reconstruct the bag-v3 controls for lineage checks and comparison with
//! historical schedules. The resulting scenes are retired for model use.
use super::{bag, direction, launch_values, Contact, Family, Result, Rng, KINDS};
use serde_json::{json, Value};
use std::collections::BTreeSet;

mod generate;
mod panel;
pub use generate::{compression, generate, Options};
pub(crate) use panel::inspect as verify_expected_clip;
pub use panel::{full_panel, verify_clip, with_panel};
mod validate;
pub use validate::{check_cache, counts, validate, verify_row};

pub const VERSION: &str = "bag-v3";
/// bag-v2 is only for explicit replay of pre-compression camera studies.
/// A file's own version field never chooses its verification protocol.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Revision {
    BagV2,
    #[default]
    BagV3,
}
pub const NAMES: [&str; 29] = [
    "Driver", "3W", "4W", "5W", "6W", "7W", "8W", "9W", "2H", "3H", "4H", "5H", "6H", "7H", "8H",
    "9H", "4i", "5i", "6i", "7i", "8i", "9i", "PW", "48°", "50°", "52°", "54°", "56°", "60°",
];
pub const COLORS: [&str; 6] = ["white", "yellow", "orange", "pink", "red", "lime"];
pub const LIGHTS: [&str; 6] = ["day", "warm", "cool", "dim", "bright", "shade"];
pub const GROUNDS: [&str; 5] = ["mat", "fairway", "rough", "sand", "carpet"];
pub const VENUES: [&str; 4] = ["room", "simulator", "course", "range"];
pub const NETS: [f64; 4] = [0., 1.75, 2.5, 4.];
pub const TEMPOS: [&str; 3] = ["slow", "medium", "fast"];
pub const MATERIALS: [&str; 4] = ["Soft sponge", "EVA", "Polyurethane", "Compressed foam"];
pub const REBOUND: [f64; 4] = [0.28, 0.42, 0.47, 0.56];
pub const WEIGHT: [f64; 4] = [4., 9., 9., 13.];
pub const MIN_PAIRS: usize = NAMES.len() * KINDS.len();
pub const MIN_MOTION: usize = 2 * MIN_PAIRS;
pub const MIN_VIDEO: usize = 2 * NAMES.len() * (KINDS.len() + 1);
pub const PAIRS: [(&str, usize, u32, bool); 12] = [
    ("foam-train", 36000, 412, false),
    ("foam-eval", 4000, 805, false),
    ("extended-train", 72000, 412, true),
    ("extended-eval", 4000, 805, true),
    ("delivery-train", 65536, 72101, true),
    ("delivery-dev", 4096, 72102, true),
    ("delivery-test", 8192, 72103, true),
    ("fusion-train", 49152, 73201, true),
    ("fusion-test", 8192, 73202, true),
    ("transfer-test", 43500, 75101, true),
    ("spin-prior-train", 1740, 74101, true),
    ("spin-prior-eval", 870, 74102, true),
];
pub const VIDEO: [(&str, u32); 17] = [
    ("frames-dev", 7_000_000),
    ("frames-test", 7_100_000),
    ("frames-confirm", 7_200_000),
    ("frames-stress", 7_300_000),
    ("shots-train", 4_400_000),
    ("shots-test", 4_500_000),
    ("residual", 1_100_000),
    ("audit", 1_200_000),
    ("field-train", 6_100_000),
    ("field-test", 6_600_000),
    ("crop", 6_200_000),
    ("training", 6_260_000),
    ("development", 6_400_000),
    ("holdout", 6_500_000),
    ("motion-train", 310_000),
    ("motion-dev", 420_000),
    ("motion-test", 530_000),
];

#[derive(Clone, Copy, Debug)]
pub struct Assignment {
    pub club: usize,
    pub kind: &'static str,
    pub foam: bool,
    pub tempo: &'static str,
    pub venue: &'static str,
    pub net: f64,
    pub ground: &'static str,
    pub clutter: bool,
    pub color: &'static str,
    pub light: &'static str,
    pub material: usize,
}

pub fn assignments(n: usize, seed: u32, images: bool, misses: bool) -> Result<Vec<Assignment>> {
    if n == 0 || matches!(seed,8_000_000..9_000_000|10_000_000..11_000_000) {
        return Err("invalid size or reserved benchmark seed".into());
    }
    let mut rng = Rng::new(seed.into());
    let k = KINDS.len() + usize::from(misses);
    let repeats = 1 + usize::from(images);
    let size = NAMES.len() * repeats * k;
    let blocks = n.div_ceil(size);
    let groups = blocks * NAMES.len() * repeats;
    let mut order = Vec::with_capacity(n);
    for block in 0..blocks {
        order.extend(
            rng.permutation(size)
                .into_iter()
                .take(n - order.len())
                .map(|i| block * size + i),
        );
    }
    // Draw all starting phases before permuting each club's factors.
    let mut cycle = |m: usize| {
        let phases = (0..groups).map(|_| rng.index(m)).collect::<Vec<_>>();
        let mut values = Vec::with_capacity(groups * k);
        for phase in phases {
            values.extend(
                rng.permutation(k)
                    .into_iter()
                    .map(|i| ((i + phase) % m) as u8),
            );
        }
        values
    };
    let site = cycle(VENUES.len() * NETS.len());
    let tempo = cycle(TEMPOS.len());
    let ground = cycle(GROUNDS.len());
    let clutter = cycle(2);
    let color = cycle(COLORS.len());
    let light = cycle(LIGHTS.len());
    let material = cycle(4);
    Ok(order
        .into_iter()
        .map(|i| Assignment {
            club: (i / k / repeats) % NAMES.len(),
            kind: KINDS.get(i % k).copied().unwrap_or("whiff"),
            foam: (i / k) % repeats == 1,
            tempo: TEMPOS[tempo[i] as usize],
            venue: VENUES[site[i] as usize % VENUES.len()],
            net: NETS[site[i] as usize / VENUES.len()],
            ground: GROUNDS[ground[i] as usize],
            clutter: clutter[i] != 0,
            color: COLORS[color[i] as usize],
            light: LIGHTS[light[i] as usize],
            material: material[i] as usize,
        })
        .collect())
}

#[derive(Clone, Debug)]
pub struct Trial {
    pub assignment: Assignment,
    pub nominal: f64,
    pub full: f64,
    pub fraction: f64,
    pub speed: f64,
    pub backswing: f64,
    pub downswing: f64,
    pub path: f64,
    pub attack: f64,
    pub face: f64,
    pub loft: f64,
    pub side: f64,
    pub height: f64,
    pub length: f64,
    pub tee: f64,
    pub contact: &'static str,
    pub normal: [f64; 3],
    pub loss: f64,
    pub grams: f64,
    pub diameter: f64,
    pub rebound: f64,
    pub stiffness: f64,
    pub strain: f64,
    pub recovery: f64,
    pub damping: f64,
    pub absorbed_j: f64,
    pub texture: f64,
    pub decay: f64,
    pub air_forward: f64,
    pub air_right: f64,
    pub practice: [f64; 5],
    pub regulation: [f64; 5],
    pub observation: [f64; 5],
}

impl Trial {
    pub fn delivery(&self) -> [f64; 3] {
        [self.speed * self.loss, self.path, self.attack]
    }
    pub fn scenario(&self, split: &str, seed: u32) -> Value {
        let a = self.assignment;
        let indoor = matches!(a.venue, "room" | "simulator");
        let mut row = json!({"club":NAMES[a.club],"kind":a.kind,"foam":a.foam,"tempo":a.tempo,"venue":a.venue,"net":a.net,
            "ground":a.ground,"clutter":a.clutter,"color":a.color,"light":a.light,"material":a.material,
            "nominal":self.nominal,"full":self.full,"fraction":self.fraction,"speed":self.speed,"backswing":self.backswing,
            "downswing":self.downswing,"path":self.path,"attack":self.attack,"face":self.face,"loft":self.loft,
            "side":self.side,"height":self.height,"length":self.length,"tee":self.tee,"contact":self.contact});
        let mut material = json!({"normal":self.normal,"loss":self.loss,"grams":if a.foam{self.grams}else{45.93},
            "diameter":if a.foam{self.diameter}else{42.67},"rebound":self.rebound,"stiffness":self.stiffness,"strain":self.strain,
            "recovery":self.recovery,"damping":self.damping,"absorbed_j":self.absorbed_j,"texture":self.texture,"decay":self.decay,
            "air_forward":self.air_forward,"air_right":self.air_right,
            "seed":seed,"curriculum":VERSION,"split":split,"miss":a.kind=="whiff","wind":0,
            "shot":if a.foam{self.practice}else{self.regulation},"inside":indoor});
        row.as_object_mut()
            .unwrap()
            .append(material.as_object_mut().unwrap());
        row
    }
}
pub fn capacity(split: &str) -> u32 {
    if split.starts_with("motion-") {
        10_000
    } else if split == "crop" {
        60_000
    } else {
        100_000
    }
}
pub fn video_split(seed: u32) -> Result<&'static str> {
    VIDEO
        .iter()
        .find_map(|&(name, start)| {
            (start..start + capacity(name))
                .contains(&seed)
                .then_some(name)
        })
        .ok_or_else(|| "unknown camera seed".into())
}
fn first(split: &str) -> Result<u32> {
    VIDEO
        .iter()
        .find(|(key, _)| *key == split)
        .map(|&(_, seed)| seed)
        .ok_or_else(|| "unknown camera split".into())
}
pub fn block(split: &str, index: usize) -> Result<Vec<Trial>> {
    Revision::BagV3.block(split, index)
}
pub fn scenario(split: &str, seed: u32) -> Result<Value> {
    Revision::BagV3.scenario(split, seed)
}
impl Revision {
    pub fn block(self, split: &str, index: usize) -> Result<Vec<Trial>> {
        let motion = split.starts_with("motion-");
        let size = if motion { MIN_MOTION } else { MIN_VIDEO };
        if index >= (capacity(split) as usize).div_ceil(size) {
            return Err("seed outside split".into());
        }
        let seed = first(split)? + (size * index) as u32;
        generate::generate_revision(
            size,
            seed,
            Options {
                extended: true,
                images: true,
                misses: !motion,
                ..Default::default()
            },
            self,
        )
    }
    pub fn row(self, trial: &Trial, split: &str, seed: u32) -> Value {
        let mut r = trial.scenario(split, seed);
        if self == Self::BagV2 {
            r["curriculum"] = json!("bag-v2");
            for k in [
                "stiffness",
                "strain",
                "recovery",
                "damping",
                "absorbed_j",
                "texture",
                "decay",
                "air_forward",
                "air_right",
            ] {
                r.as_object_mut().unwrap().remove(k);
            }
        }
        r
    }
    pub fn verify(self, trial: &Trial, info: &Value, split: &str, seed: u32) -> Result<()> {
        let mut expected = self.row(trial, split, seed);
        if expected["miss"] == true {
            expected["shot"] = Value::Null;
        }
        validate::verify_fields(info, &expected, split, seed)
    }
    pub fn scenario(self, split: &str, seed: u32) -> Result<Value> {
        let offset = seed
            .checked_sub(first(split)?)
            .filter(|&k| k < capacity(split))
            .ok_or("seed outside split")? as usize;
        let size = if split.starts_with("motion-") {
            MIN_MOTION
        } else {
            MIN_VIDEO
        };
        Ok(self.row(
            &self.block(split, offset / size)?[offset % size],
            split,
            seed,
        ))
    }
}

#[cfg(test)]
mod tests;

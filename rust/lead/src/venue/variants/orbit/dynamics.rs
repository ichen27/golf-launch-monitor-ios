//! Net joint loads required by the exported swing. Support is estimated
//! unless measured plate wrenches are supplied. No muscle forces are inferred.
use super::{
    super::{point, read, write, Result},
    export::equipment,
    V,
};
use crate::{
    local::geometry::{prims, vector},
    motion::{fk, read_body_range},
    npz::Writer,
    pilot::tool::usdcat,
    venue::omni_stage::reference::{self, Position},
    video_club::{assets::face, NAMES},
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
mod recording;
mod solve;
pub use solve::Plate;
#[cfg(test)]
mod tests;
const G: f64 = 9.80665;
const WINDOW: [f64; 2] = [-0.80, 0.30];
fn in_window(t: f64) -> bool {
    (WINDOW[0]..=WINDOW[1]).contains(&t)
}
fn nearest(t: &[f64], when: f64) -> usize {
    (0..t.len())
        .min_by(|&a, &b| (t[a] - when).abs().total_cmp(&(t[b] - when).abs()))
        .unwrap()
}

pub struct Head {
    pub kg: f64,
    pub path: Vec<V>,
    pub impulses: Vec<(f64, V)>,
}
pub struct Input {
    pub time: Vec<f64>,
    pub joints: Vec<Position>,
    pub kg: f64,
    pub head: Option<Head>,
}
pub struct Output {
    pub time: Vec<f64>,
    pub energy: Vec<f64>,
    pub work: Vec<f64>,
    pub vectors: BTreeMap<String, Vec<V>>,
}
impl Output {
    fn save(&self, path: &Path) -> Result<()> {
        let mut writer = Writer::create(path)?;
        writer.floats("time_s", &self.time)?;
        writer.floats("energy_J", &self.energy)?;
        writer.floats("work_residual_W", &self.work)?;
        for (name, values) in &self.vectors {
            writer.rows(name, &values.iter().map(V::to_array).collect::<Vec<_>>())?;
        }
        writer.finish()?;
        Ok(())
    }
    pub fn describe(&self, kg: f64) -> Result<Value> {
        let keys = (0..self.time.len())
            .filter(|&i| in_window(self.time[i]))
            .collect::<Vec<_>>();
        if keys.is_empty() || self.time[0] > 0. || *self.time.last().unwrap() < 0. {
            return Err("missing impact window".into());
        }
        let i = nearest(&self.time, 0.);
        let v = &self.vectors;
        let closed =
            |k: usize| v["residual_N"][k].length() < 1e-5 && v["residual_Nm"][k].length() < 1e-5;
        let mut moments = json!({});
        for (name, values) in v {
            if let Some(joint) = name
                .strip_suffix("_Nm")
                .filter(|s| *s != "residual" && !s.ends_with("Free"))
            {
                moments[joint] = json!((values[i].length() * 1e4).round_ties_even() / 1e4);
            }
        }
        let work = keys
            .windows(2)
            .map(|w| {
                (self.work[w[0]].abs() + self.work[w[1]].abs())
                    * 0.5
                    * (self.time[w[1]] - self.time[w[0]])
            })
            .sum::<f64>();
        Ok(json!({"samples":keys.len(),"mass_kg":kg,
            "closed_fraction":keys.iter().filter(|&&k|closed(k)).count() as f64/keys.len() as f64,
            "closed_at_impact":closed(i),
            "impact_residual_N":v["residual_N"][i].length(),"impact_residual_Nm":v["residual_Nm"][i].length(),
            "vertical_peak_BW":keys.iter().map(|&k|v["required_N"][k].z).fold(f64::NEG_INFINITY,f64::max)/(kg*G),
            "impact_vertical_BW":v["required_N"][i].z/(kg*G),"impact_left_N":v["LeftGRF_N"][i].z,"impact_right_N":v["RightGRF_N"][i].z,
            "work_error_J":work,"impact_moments_Nm":moments}))
    }
}

pub fn rig_motion(path: &Path) -> Result<Input> {
    let path = path.canonicalize()?;
    let fairway = path.parent().ok_or("expected fairway swing")?;
    let arc = read(
        &fairway
            .parent()
            .ok_or("missing release")?
            .join("physics.json"),
    )?;
    let field = |v: &Value, key: &str| {
        v[key]
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| format!("missing {key}"))
    };
    let fps = field(&arc, "fps")?;
    let impact = field(&arc, "impact")?;
    let source = usdcat(
        &path,
        Some("/Equipment/Head/Blade,/Golfer/ClubAnimation,/Golfer/Skeleton"),
    )?;
    let attr = |key: &str| {
        source
            .lines()
            .take(32)
            .find_map(|s| {
                let (k, v) = s.trim().split_once(" = ")?;
                (k == key).then(|| v.parse::<f64>().ok()).flatten()
            })
            .ok_or_else(|| format!("missing stage {key}"))
    };
    if fairway.file_name().is_none_or(|s| s != "Fairway")
        || attr("timeCodesPerSecond")? != fps
        || fps <= 0.
    {
        return Err("expected the corresponding fairway reaction layer".into());
    }
    let end = attr("endTimeCode")?;
    if !(20.0..=100000.).contains(&end) || end.fract() != 0. {
        return Err("invalid rig clock".into());
    }
    let n = end as usize + 1;
    // The reaction stage includes fractional contact samples. This analysis
    // uses each integer key, exactly as the original per-tick motion query.
    let integer = source
        .lines()
        .filter(|line| {
            !line
                .trim()
                .split_once(':')
                .and_then(|(t, _)| t.parse::<f64>().ok())
                .is_some_and(|t| t.fract() != 0.)
        })
        .collect::<Vec<_>>()
        .join("\n");
    let rotate = |p: V| V::new(p.x, -p.z, p.y);
    let joints = read_body_range(&integer, 0, n)?
        .iter()
        .map(|row| fk(row).map(|p| rotate(p.p)))
        .collect();
    let (club, _) = equipment(&integer, n)?;
    let nodes = prims(&integer)?;
    let blade = nodes
        .iter()
        .find(|p| p.path == "/Equipment/Head/Blade" && p.kind == "Mesh")
        .ok_or("missing blade")?;
    let first = |s: &str| -> Result<V> {
        let p = s.split_once(')').ok_or("missing blade points")?.0;
        Ok(V::from_array(vector::<3>(p.trim())?).as_vec3().as_dvec3())
    };
    let base = face("7i", false)?.0 - first(blade.get("points")?)?;
    let keys = blade
        .samples
        .get("points.timeSamples")
        .ok_or("missing animated blade")?
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| -> Result<_> {
            let (k, s) = line.trim().split_once(':').ok_or("invalid blade key")?;
            Ok((k.parse::<usize>()?, first(s)?))
        })
        .collect::<Result<Vec<_>>>()?;
    if keys.is_empty() || keys.windows(2).any(|p| p[0].0 >= p[1].0) {
        return Err("invalid blade sample order".into());
    }
    let path = club
        .iter()
        .enumerate()
        .map(|(k, m)| {
            let i = keys.partition_point(|(tick, _)| *tick < k);
            let p = if i == 0 {
                keys[0].1
            } else if i == keys.len() {
                keys[i - 1].1
            } else {
                let (a, x) = keys[i - 1];
                let (b, y) = keys[i];
                x.lerp(y, (k - a) as f64 / (b - a) as f64)
            };
            rotate(m.transform_point3(base + p))
        })
        .collect();
    let event = &arc["impact_result"];
    let model = &arc["response"];
    let mass = field(event, "effective_mass_kg")?;
    let world = V::new(1., -1., 1.);
    let soil = mass
        * point(&event["post_club_velocity_mps"])?
        * ((field(model, "head_after_cut_j")? / field(event, "post_club_j")?).sqrt() - 1.);
    let head = Head {
        kg: mass,
        path,
        impulses: vec![
            (0., -world * point(&event["impulse_vector_ns"])?),
            (field(model, "soil_at_ms")? / 1000., soil * world),
        ],
    };
    Ok(Input {
        time: (0..n).map(|k| (k as f64 - impact) / fps).collect(),
        joints,
        kg: field(model, "body_mass_kg")?,
        head: Some(head),
    })
}
pub fn analyze(
    path: &Path,
    folder: &Path,
    cohort: Option<(&Path, &Path)>,
    shot: Option<&str>,
) -> Result<Value> {
    let input = rig_motion(path)?;
    let rig = input.solve(0.7, 0.030, None)?;
    fs::create_dir_all(folder.parent().ok_or("missing destination")?)?;
    fs::create_dir(folder)?;
    rig.save(&folder.join("rig.npz"))?;
    let mut result = json!({"rig":rig.describe(input.kg)?,"scope":"Inverse dynamics under estimated foot contact. Neither a force plate nor muscle activation.",
        "axes":["forward","left","up"],"filter_sigma_ms":30,"friction":0.7,"window_s":WINDOW,"rig_filter_sigma_ms":{}});
    for ms in [20, 30, 40] {
        let v = if ms == 30 {
            result["rig"].clone()
        } else {
            input
                .solve(0.7, ms as f64 / 1000., None)?
                .describe(input.kg)?
        };
        for key in [
            "vertical_peak_BW",
            "impact_vertical_BW",
            "closed_fraction",
            "closed_at_impact",
        ] {
            result["rig_filter_sigma_ms"][ms.to_string()][key] = v[key].clone();
        }
    }
    if let Some((manifest, participants)) = cohort {
        result["recordings"] = recording::evaluate(manifest, participants, shot, folder, &rig)?;
    }
    write(&folder.join("summary.json"), &result)?;
    Ok(result)
}

pub fn run(args: &[String]) -> Result<()> {
    const USAGE:&str="expected joint-dynamics FAIRWAY_SWING NEW_DIR [--manifest CSV --participants CSV [--shot SHOT]]";
    let [path, folder, flags @ ..] = args else {
        return Err(USAGE.into());
    };
    let (mut manifest, mut participants, mut shot) = (None, None, None);
    for flag in flags.chunks(2) {
        match flag {
            [key, v] if key == "--manifest" && manifest.is_none() => manifest = Some(Path::new(v)),
            [key, v] if key == "--participants" && participants.is_none() => {
                participants = Some(Path::new(v))
            }
            [key, v] if key == "--shot" && shot.is_none() => shot = Some(v.as_str()),
            _ => return Err(USAGE.into()),
        }
    }
    if manifest.is_some() != participants.is_some() {
        return Err(USAGE.into());
    }
    println!(
        "{}",
        serde_json::to_string_pretty(&analyze(
            Path::new(path),
            Path::new(folder),
            manifest.zip(participants),
            shot
        )?)?
    );
    Ok(())
}

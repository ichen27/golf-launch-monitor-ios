//! Pose authoring for two historic 192 px studies. The shared JS course engine
//! supplies the physical event. No key or delivery is exported to the detector.
use super::*;
use crate::{
    impact::contact::random::Rng,
    spin_evidence::dual::{
        capture::club_name,
        scene::{Pose, Swing},
    },
    venue::flight_study::splits,
    video_club::assets::spec,
    zones::{disk::projection, TICKS},
};
use dimple_ios_tools::data::write_new;
use glam::{DMat3 as M, DVec3 as V};
use std::{
    io::{Read, Write},
    process::{Command, Stdio},
};
use stream::{hash, VIEWS};
mod continuous;
pub mod edition;
pub mod tee;
pub use continuous::{author_pair, generate_chronological};
#[cfg(test)]
mod tests;

pub fn engine(rows: Option<&[Value]>) -> Result<Value> {
    let mut child = Command::new("node")
        .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
        .args([
            "--input-type=module",
            "-e",
            r#"import {labels,bagEvent} from './course/bag_events.mjs';
import {readFileSync} from 'node:fs';
const rows=JSON.parse(readFileSync(0,'utf8'));
console.log(JSON.stringify(rows===null?labels:rows.map(bagEvent)));"#,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let result = child
        .stdin
        .take()
        .ok_or("missing course input")?
        .write_all(&serde_json::to_vec(&rows)?);
    let reply = child.wait_with_output()?;
    result?;
    if !reply.status.success() {
        return Err(format!(
            "invalid course events: {}",
            String::from_utf8_lossy(&reply.stderr)
        )
        .into());
    }
    let events: Value = serde_json::from_slice(&reply.stdout)?;
    if list(&events)?.len() != rows.map_or(39, <[Value]>::len) {
        return Err("unexpected course response count".into());
    }
    Ok(events)
}
fn salt() -> Result<String> {
    let mut bytes = [0; 32];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}
fn save(root: &Path, key: &str, v: &Value) -> Result<()> {
    let f = root.join(key);
    fs::create_dir_all(f.parent().ok_or("missing output directory")?)?;
    write_new(&f, v)
}
pub fn schedule(labels: &[String], entropy: &str) -> Result<Vec<Value>> {
    let mut rows = Vec::with_capacity(858);
    for (i, club) in labels.iter().enumerate() {
        for role in ["train", "dev", "test"] {
            let token = |name: &str| hash(format!("bag-v1/{entropy}/{i}/{role}/{name}").as_bytes());
            let mut rng = Rng::new(u64::from_str_radix(&token("height")[..16], 16)?);
            let mut heights = vec![0];
            match role {
                "test" => heights.extend((0..3).map(|b| 1 + 34 * b + (i * 13 + 7 * b) % 34)),
                "dev" => heights.push(1 + rng.index(102)),
                _ => {
                    heights.extend([0, 0, 1, 35, 102]);
                    heights.extend((0..10).map(|j| 1 + (i * 13 + 11 * j) % 102))
                }
            }
            for (j, h) in heights.into_iter().enumerate() {
                let seed =
                    2_000_000_000u64 + u64::from_str_radix(&token(&format!("seed-{j}"))[..7], 16)?;
                rows.push(json!({"club":club,"teeMM":h,"split":role,"id":&token(&j.to_string())[..24],"seed":seed}))
            }
        }
    }
    verify_design(labels, &rows)?;
    Ok(rows)
}
pub fn verify_design(labels: &[String], rows: &[Value]) -> Result<()> {
    if labels.len() != 39 || labels.iter().collect::<BTreeSet<_>>().len() != 39 || rows.len() != 858
    {
        return Err("incomplete cohort".into());
    }
    let mut ids = BTreeSet::new();
    let mut seeds = BTreeSet::new();
    let mut counts = BTreeMap::new();
    for row in rows {
        let h = row["teeMM"]
            .as_u64()
            .filter(|&v| v <= 102)
            .ok_or("invalid clearance")?;
        if !ids.insert(atom(text(&row["id"])?)?)
            || !seeds.insert(row["seed"].as_u64().ok_or("missing seed")?)
        {
            return Err("repeated event or seed".into());
        }
        counts
            .entry((text(&row["club"])?, text(&row["split"])?))
            .or_insert_with(Vec::new)
            .push(h);
    }
    for (role, count) in [("train", 16), ("dev", 2), ("test", 4)] {
        let mut heights = BTreeSet::new();
        for club in labels {
            let v = counts
                .get(&(club.as_str(), role))
                .ok_or("missing club or role")?;
            if v.len() != count || !v.contains(&0) || v.iter().all(|&h| h == 0) {
                return Err("incomplete club or tee allocation".into());
            }
            heights.extend(v.iter().copied())
        }
        if role != "dev" && heights.len() != 103 {
            return Err("missing tee clearance".into());
        }
    }
    Ok(())
}
fn range(rng: &mut Rng, low: f64, high: f64) -> f64 {
    low + (high - low) * rng.uniform()
}
fn matrix(m: M) -> [[f64; 3]; 3] {
    m.transpose().to_cols_array_2d()
}
pub fn rig(seed: u64) -> Value {
    let mut rng = Rng::new(seed);
    let mut cameras = json!({});
    let (s, c) = 58f64.to_radians().sin_cos();
    for (view, base, focal) in [
        ("trail", [-1.77, 0.57, 0.86], 700.),
        ("lead", [0.4, 1.9 * c, 1.9 * s], 740.),
        ("behind", [-2.65, -0.36, 0.94], 689.),
    ] {
        let eye = V::from_array(base)
            + V::from_array([0.12, 0.085, 0.07].map(|d| range(&mut rng, -d, d)));
        let axis = V::new(0.046, 0., 0.065)
            + V::from_array([0.036; 3].map(|d| range(&mut rng, -d, d)))
            - eye;
        let (sy, cy) = axis.y.atan2(axis.x).sin_cos();
        let (sp, cp) = axis.z.atan2(axis.truncate().length()).sin_cos();
        let (sr, cr) = range(&mut rng, -0.022, 0.022).sin_cos();
        let right = V::new(-sy, cy, 0.);
        let up = V::new(-sp * cy, -sp * sy, cp);
        let basis = [
            cr * right + sr * up,
            cr * up - sr * right,
            V::new(cp * cy, cp * sy, sp),
        ]
        .map(|v| v.to_array());
        cameras[view] = json!({"width":192,"height":192,"matrix":basis,"eye":eye.to_array(),"focal":focal*range(&mut rng,0.94,1.06)})
    }
    cameras
}
struct Author {
    club: String,
    sole: Vec<V>,
    swing: Swing,
}
impl Author {
    fn new(row: &Value, event: &Value) -> Result<Self> {
        if ["club", "teeMM", "id", "split"]
            .iter()
            .any(|&k| row[k] != event[k])
            || event["delivery"]["club"] != row["club"]
        {
            return Err("mismatched physical event".into());
        }
        let club = club_name(text(&row["club"])?)?;
        let seed = row["seed"].as_u64().ok_or("invalid seed")?.try_into()?;
        let height = number(&row["teeMM"])? / 1000.;
        if !(0. ..=0.102).contains(&height) {
            return Err("invalid clearance".into());
        }
        let swing = Swing::engine(event, seed, height, false)?;
        let sole = crate::venue::omni_stage::sole(&club, spec(&club)?.volume_cc, true, true)?;
        Ok(Self { club, sole, swing })
    }
    fn frame(&self, p: Pose, offset: V, limit: bool) -> Result<Value> {
        let mut head = p.head + offset;
        let bottom = self
            .sole
            .iter()
            .map(|v| p.face.row(2).dot(*v))
            .fold(f64::INFINITY, f64::min);
        let z = head.z + bottom;
        if limit && z < -0.012 {
            head.z += -0.012 + 0.011 * ((z + 0.012) / 0.011).tanh() - z
        }
        if head.z + bottom < -0.025 {
            return Err("excessive soil penetration".into());
        }
        let mut out = json!({"ball":p.ball.to_array(),"spin":matrix(p.turn),"head":head.to_array(),"face":matrix(p.face),"shaft":p.shaft.to_array()});
        if self.club.ends_with('H') {
            out["socket"] = json!((head + p.face * V::new(-0.010, -0.032, 0.009)).to_array())
        }
        Ok(out)
    }
}
pub fn poses(row: &Value, event: &Value) -> Result<(Value, Value)> {
    let author = Author::new(row, event)?;
    let seed = row["seed"].as_u64().ok_or("invalid seed")?;
    let mut frames = vec![];
    let mut xyz = vec![];
    for tick in TICKS {
        let pose = author.swing.pose(f64::from(tick) / HZ);
        if tick <= 0 && pose.ball.distance(author.swing.origin) > 1e-7
            || tick > 0 && xyz.last().is_none_or(|v: &V| v.x >= pose.ball.x)
        {
            return Err("inconsistent rest or launch".into());
        }
        xyz.push(pose.ball);
        frames.push(author.frame(pose, V::ZERO, tick > 0)?);
    }
    let mut rng = Rng::new(seed + 1);
    let light = range(&mut rng, 0.70, 1.25);
    let color = ["white", "white", "orange", "yellow"][rng.index(4)];
    let miss = [-1., 1.][rng.index(2)] * range(&mut rng, 0.11, 0.17);
    let shot = json!({"id":row["id"],"tee_mm":row["teeMM"],"frames":frames,"cameras":rig(seed),"light":light,"ball":color,"miss_offset":miss});
    let mut labels = json!({});
    for view in VIEWS {
        let project = projection(&shot, view)?;
        let uv = xyz
            .iter()
            .map(|&p| project(p).0.to_array())
            .collect::<Vec<_>>();
        if uv[0].iter().any(|v| !(30. ..162.).contains(v)) {
            return Err("resting ball outside camera zone".into());
        }
        labels[view] = json!(uv)
    }
    Ok((shot, labels))
}
pub fn control(pose: &Value, anchor: &Value, offset: f64) -> Result<Value> {
    let mut out = pose.clone();
    out["ball"] = anchor["ball"].clone();
    out["spin"] = anchor["spin"].clone();
    for key in ["head", "socket"] {
        if let Some(v) = pose.get(key) {
            let point = V::from_array(serde_json::from_value(v.clone())?);
            out[key] = json!((point + V::new(0., offset, 0.03)).to_array());
        }
    }
    Ok(out)
}
fn base_plan(name: &str, seed: usize, cam: &Value) -> Result<Value> {
    let key = club_name(name)?;
    let equipment = spec(&key)?;
    Ok(
        json!({"scene":{"seed":seed,"environment":"range","ground":"tee-grass","disturbance":"none","lighting":(["sun","low-sun","overcast"][seed%3]),"finish":"satin","ball":"white","tee_mm":35},"club":key,"tee":0.035,"camera":cam,"length":equipment.shaft_span_m,"equipment":equipment,"lie":{"variant":"original","support_m":0.035},"venue":"photographic-v1"}),
    )
}
fn delivery_key(event: &Value) -> Result<String> {
    let mut bytes = vec![];
    for k in [
        "clubSpeed",
        "path",
        "attack",
        "face",
        "dynamicLoft",
        "side",
        "height",
    ] {
        bytes.extend(number(&event["delivery"][k])?.to_le_bytes());
    }
    Ok(hash(&bytes))
}
fn inventory(rows: &[Value], continuous: bool) -> Vec<Value> {
    let mut items = vec![];
    for row in rows {
        for view in VIEWS {
            let (dataset, family) = if continuous {
                ("continuous", &row["family"])
            } else {
                ("bag-camera", &row["id"])
            };
            items.push(json!({"dataset":dataset,"version":"1","family_id":family,"event_id":row["id"],"seed":row["seed"],"split":row["split"],"modality":"rendered","view":view}))
        }
    }
    items
}
fn write_design(root: &Path, rows: &[Value], continuous: bool) -> Result<()> {
    let items = inventory(rows, continuous);
    let result = splits::check(
        &items,
        &splits::Options {
            three_views: true,
            check_holdout: true,
            ..Default::default()
        },
    )?;
    save(root, "keys/inventory.json", &json!(items))?;
    save(root, "design.json", &result)
}
pub fn generate_tee(out: &Path) -> Result<()> {
    let labels: Vec<String> = serde_json::from_value(engine(None)?)?;
    let secret = salt()?;
    let rows = schedule(&labels, &secret)?;
    save(out, "keys/entropy.json", &json!(secret))?;
    save(out, "keys/allocation.json", &json!(rows))?;
    let mut deliveries = BTreeSet::new();
    for (i, club) in labels.iter().enumerate() {
        let mut group: Vec<_> = rows
            .iter()
            .filter(|r| r["club"] == *club)
            .cloned()
            .collect();
        group.sort_by_key(|r| r["id"].to_string());
        let events = engine(Some(&group))?;
        let mut shots = vec![];
        for (row, event) in group.iter().zip(list(&events)?) {
            if !deliveries.insert(delivery_key(event)?) {
                return Err("repeated delivery".into());
            }
            let (shot, uv) = poses(row, event)?;
            shots.push(shot);
            let id = text(&row["id"])?;
            let split = text(&row["split"])?;
            save(
                out,
                &format!("keys/{split}/{id}.json"),
                &json!({"event":event,"uv":uv}),
            )?
        }
        let plan = base_plan(club, 72_000_000 + i, &shots[0]["cameras"]["trail"])?;
        save(
            out,
            &format!("plans/club{i:02}.json"),
            &json!({"plan":plan,"shots":shots}),
        )?
    }
    write_design(out, &rows, false)
}

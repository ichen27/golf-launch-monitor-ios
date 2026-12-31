//! Four-venue review scenes from the pinned NativeSweep package. These are
//! controlled synthetic captures, never independent observations of a strike.
use crate::{archive, camera, flight, impact, launch::RADIUS, package};
use glam::{DMat4, DVec3 as V};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

mod collection;
pub use collection::{run, ORIGINAL};
pub(crate) mod layer;
mod plan;
pub(crate) mod tool;
pub use plan::cases;
use tool::Tool;

const SIGN: V = V::new(1., -1., 1.);
const HIT: f64 = 324.;
const FPS: f64 = 240.;
const SCHEMA: &str = "dimple-lead-fit-v1";
pub(crate) const FACES: &[u8] = include_bytes!("../../../vision/lead-faces.json");
pub(crate) const FACE_SHA: &str =
    "26f4b21fce783d10f6b16d49ee580546fce2ff671f650a06e35869a48fb1d7d7";
type Result<T> = std::result::Result<T, String>;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
fn num(x: &Value) -> Result<f64> {
    x.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "expected finite number".into())
}
fn string(x: &Value) -> Result<&str> {
    x.as_str().ok_or_else(|| "expected string".into())
}
fn list(x: &Value) -> Result<&[Value]> {
    x.as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| "expected array".into())
}
fn vec3(x: &Value) -> Result<V> {
    Ok(V::from_array(<[f64; 3]>::deserialize(x).map_err(err)?))
}
fn json_file(path: &Path) -> Result<Value> {
    serde_json::from_slice(&fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?)
        .map_err(err)
}
fn restore(root: &Path) -> Result<(Value, String)> {
    let receipt = json_file(&root.join("receipt.json"))?;
    let bytes = fs::read(root.join("fit.json")).map_err(err)?;
    let digest = sha(&bytes);
    if receipt["schema"] != SCHEMA || receipt["fit_sha256"] != digest {
        return Err("unexpected or changed model bundle".into());
    }
    let bundle: Value = serde_json::from_slice(&bytes).map_err(err)?;
    if bundle["schema"] != SCHEMA || bundle["generation_only"] != true {
        return Err("expected generation-only Lead fit".into());
    }
    Ok((bundle, digest))
}

fn delivery(row: &Value) -> Result<Value> {
    let d = &row["delivery"];
    if d["fps"] != 240 || d["impact_tick"] != 324 || num(&d["contact_residual_mm"])?.abs() > 0.25 {
        return Err("motion misses the delivery clock or contact tolerance".into());
    }
    let mut input = json!({"club_mph":num(&d["club_speed_mps"])?/0.44704,"loft_deg":num(&d["dynamic_loft_deg"])?});
    for k in ["attack_deg", "path_deg", "face_deg", "toe_mm", "high_mm"] {
        input[k] = json!(num(&d[k])?);
    }
    Ok(input)
}

fn launch(bundle: &Value, key: &str, input: &Value, mode: &str) -> Result<[f64; 5]> {
    let club = match key {
        "tsi3" | "stealth_plus" => "Driver",
        "pro241" => "7Iron",
        _ => return Err("unknown head".into()),
    };
    let rows = [json!({"hand":"Right","club":club,"delivery":input})];
    let mut results = match mode {
        "control" => impact::contact::predict(&bundle["control"]["state"], &rows)?,
        "speed" => {
            let base =
                impact::clubhead::Model::deserialize(&bundle["heads"][key]["base"]).map_err(err)?;
            if base.key != key {
                return Err("mismatched speed head".into());
            }
            impact::clubhead::predict(&base, &rows)?
        }
        "response" => {
            let mut values = [0.; 7];
            for (v, k) in values.iter_mut().zip([
                "club_mph",
                "attack_deg",
                "path_deg",
                "face_deg",
                "loft_deg",
                "toe_mm",
                "high_mm",
            ]) {
                *v = num(&input[k])?;
            }
            vec![Some(impact::predict(bundle, key, values)?)]
        }
        _ => return Err("expected response, speed or control".into()),
    };
    results
        .pop()
        .flatten()
        .filter(|x| x.iter().all(|v| v.is_finite()) && x[0] > 0. && x[3] >= 0.)
        .ok_or_else(|| "no launch for delivery".into())
}

pub struct Pilot {
    package: PathBuf,
    turf: String,
    plan: Value,
    bundle: Value,
    digest: String,
    rooms: flight::PilotRooms,
    tools: BTreeMap<String, Tool>,
    faces: Value,
}

pub struct Scene {
    pub spec: Value,
    pub path: Value,
    pub origin: [f64; 3],
    pub mount: DMat4,
    pub cam: Value,
    pub clock: Vec<f64>,
    pub frames: Vec<Value>,
    pub launch: Option<[f64; 5]>,
    point: V,
    tool: Tool,
    row: Value,
    delivery: Value,
}

impl Pilot {
    pub fn load(package: &Path, fit_dir: &Path) -> Result<Self> {
        let package = package.canonicalize().map_err(err)?;
        let variants = package.join("Variants");
        let plan = json_file(&variants.join("plan.json"))?;
        package::verify(&package, &plan["scene"])?;
        let (bundle, digest) = restore(fit_dir)?;
        if sha(FACES) != FACE_SHA {
            return Err("unexpected club landmarks".into());
        }
        let faces = serde_json::from_slice(FACES).map_err(err)?;
        let rooms = flight::PilotRooms::load(&package)?;
        let turf = layer::address(&package)?;
        let mut tools = BTreeMap::new();
        for row in list(&plan["shots"])? {
            if matches!(row["club"].as_str(), Some("Driver" | "7i")) {
                let id = archive::identifier(&row["id"])?;
                tools.insert(
                    id.to_owned(),
                    Tool::load(&variants.join(format!("{id}.usdc")))?,
                );
            }
        }
        Ok(Self {
            package,
            turf,
            plan,
            bundle,
            digest,
            rooms,
            tools,
            faces,
        })
    }
    pub fn scene(&self, spec: &Value, mode: &str) -> Result<Scene> {
        let id = archive::identifier(&spec["motion_id"])?;
        let venue = string(&spec["venue"])?;
        let head = string(&spec["head"])?;
        let row = list(&self.plan["shots"])?
            .iter()
            .find(|r| r["id"] == id)
            .ok_or("missing motion")?;
        archive::check_split(id, &spec["split"])?;
        if !plan::HEADS.contains(&(head, string(&row["club"])?))
            || !list(&row["venues"])?.contains(&spec["venue"])
            || spec["diagnostic"] != (venue == "Home")
            || num(&spec["conditions"]["tee_m"])? != num(&row["tee_m"])?
        {
            return Err("unmatched motion, venue, tee or head".into());
        }
        let hit = spec["hit"].as_bool().ok_or("missing hit flag")?;
        let delivery = delivery(row)?;
        let launch = hit
            .then(|| launch(&self.bundle, head, &delivery, mode))
            .transpose()?;
        let path = self.rooms.path_for(&self.bundle, spec, launch)?;
        let origin = (V::from_array(self.rooms.anchor(venue)?) - V::Z * RADIUS).to_array();
        let mut mount = DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2);
        if !hit {
            mount *= DMat4::from_translation(-V::Z * 0.21);
        }
        let phase = num(&spec["phase"])?;
        let mut scene = Scene {
            spec: spec.clone(),
            cam: spec["camera"].clone(),
            origin,
            mount,
            launch,
            path,
            frames: vec![],
            clock: (-12..=24).map(|k| (k as f64 - phase) / FPS).collect(),
            tool: self.tools.get(id).ok_or("missing equipment")?.clone(),
            point: vec3(&self.faces[string(&row["club"])?])?,
            delivery,
            row: row.clone(),
        };
        if num(&scene.path["times_s"][0])?.abs() > 1e-10
            || !V::from_array(scene.ball(0.)?)
                .abs_diff_eq(V::Z * (RADIUS + num(&row["tee_m"])?), 1e-7)
        {
            return Err("discontinuous launch origin".into());
        }
        scene.frames = scene.labels(None)?;
        Ok(scene)
    }
}

impl Scene {
    pub fn ball(&self, t: f64) -> Result<[f64; 3]> {
        flight::position(&self.path, t)
    }
    pub fn transform(&self, t: f64) -> Result<DMat4> {
        Ok(self.mount * self.tool.at(HIT + FPS * t)?)
    }
    pub fn club(&self, t: f64) -> Result<[f64; 3]> {
        Ok(
            ((self.transform(t)?.transform_point3(self.point) - V::from_array(self.origin)) * SIGN)
                .to_array(),
        )
    }
    pub fn labels(&self, visible: Option<&[[bool; 2]]>) -> Result<Vec<Value>> {
        let first_contact_s = list(&self.path["events"])?
            .iter()
            .find(|e| matches!(e["kind"].as_str(), Some("barrier" | "landing")))
            .map(|e| num(&e["time_s"]))
            .transpose()?;
        let clock = camera::Exposure {
            readout_s: num(&self.spec["readout_s"])?,
            exposure_s: num(&self.spec["exposure_s"])?,
            hit: self.launch.is_some(),
            first_contact_s,
        };
        camera::labels(
            &self.cam,
            &self.clock,
            |t| self.ball(t),
            |t| self.club(t),
            clock,
            visible,
        )
    }
    fn metadata(&self) -> Result<Value> {
        let mut poses = vec![];
        let mut velocities = vec![];
        for f in &self.frames {
            let t = num(&f["club_row_s"])?;
            poses.push(self.transform(t)?.to_cols_array_2d());
            let v =
                (V::from_array(self.club(t + 1e-5)?) - V::from_array(self.club(t - 1e-5)?)) / 2e-5;
            velocities.push(v.to_array());
        }
        let raw = &self.row["delivery"];
        let hit = self.launch.is_some();
        let normal = (vec3(&raw["face_normal_world"])? * SIGN).to_array();
        let contact =
            ((vec3(&raw["contact_world_m"])? - V::from_array(self.origin)) * SIGN).to_array();
        Ok(json!({
            "delivery":self.delivery,"delivered_key":hit.then_some(324),"club_local_to_usd":poses,
            "club_landmark_velocities_mps":velocities,"tool_origin_usd_m":self.origin,
            "landmark_local_m":self.point.to_array(),"face_normal_at_contact":hit.then_some(normal),
            "contact_m":hit.then_some(contact),"separation_mph_deg_deg_rpm_deg":self.launch,"synthetic_only":true
        }))
    }
}

#[cfg(test)]
mod tests;

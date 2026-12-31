//! Dated synthetic motion families. A newly written plan is a candidate:
//! capture still requires a separately approved manifest and asset digest.
use super::{check, point, read, PilotRooms, IMPACT};
use crate::{
    launch::RADIUS,
    package::{files_under, fingerprint},
    venue::flight_study::write,
    video_club::{assets::face, export},
};
use glam::{DMat3 as M, DVec3 as V};
use serde_json::{json, Value};
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
};
pub mod axis;
pub mod delivery;
pub mod fingers;
pub mod grip;
pub mod motion;
pub mod orbit;
pub mod recoil;
pub mod response;
pub mod rig;
pub mod scenes;
pub mod turf;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const FPS: f64 = 240.;
pub const CLUBS: [&str; 13] = [
    "Driver", "3W", "5W", "4i", "5i", "6i", "7i", "8i", "9i", "PW", "GW", "SW", "LW",
];
const NAMES: [&str; 13] = [
    "Driver",
    "3 Wood",
    "5 Wood",
    "4 Iron",
    "5 Iron",
    "6 Iron",
    "7 Iron",
    "8 Iron",
    "9 Iron",
    "Pitching wedge",
    "Gap wedge",
    "Sand wedge",
    "Lob wedge",
];
const EXPANSION: [(&str, &str, f64, f64); 4] = [
    ("iron_a", "7i", 0.89, -3.),
    ("iron_b", "7i", 1.14, 2.),
    ("wedge_a", "PW", 0.79, 3.),
    ("wedge_b", "PW", 1.03, -2.),
];

fn number(v: &Value) -> Result<f64> {
    v.as_f64()
        .filter(|x| x.is_finite())
        .ok_or_else(|| "expected finite number".into())
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tee {
    Original,
    Lead,
    High,
    Driver,
}
pub fn strike_heights(club: &str, variant: usize, schedule: Tee) -> Result<(f64, f64)> {
    let j = CLUBS
        .iter()
        .position(|&x| x == club)
        .ok_or("unknown club")?;
    if variant >= 4 {
        return Err("unknown delivery".into());
    }
    if schedule == Tee::Driver && j == 0 {
        return Ok(if variant == 0 || variant == 3 {
            (0.035, 0.020)
        } else {
            (0.040, 0.024)
        });
    }
    let mm = if schedule == Tee::High && j <= 2 {
        let gaps = if j == 0 {
            [23, 27, 12, 17]
        } else {
            [17, 19, 6, 11]
        };
        gaps[variant]
    } else if matches!(schedule, Tee::High | Tee::Lead) {
        let gaps = match j {
            0 => [12, 17, 23, 27],
            1 | 2 => [5, 8, 10, 12],
            _ => [3, 5, 7, 8],
        };
        gaps[(j + variant) % 4]
    } else {
        match club {
            "Driver" => 20,
            "3W" => 14,
            "5W" => 16,
            "SW" => 9,
            "LW" => 12,
            _ => 0,
        }
    };
    Ok((mm as f64 / 1000., 0.003))
}

struct Rig<'a> {
    root: &'a Path,
    out: &'a Path,
    arc: &'a Path,
    source: motion::Source,
    rooms: PilotRooms,
    origin: V,
    model: Value,
}
impl Rig<'_> {
    fn write_motion(&self, request: &motion::Motion, tool: &Path, id: &str) -> Result<Value> {
        let keys = request.solve(&self.source)?;
        let path = self.out.join(format!("{id}.usdc"));
        let body = keys.iter().map(|f| f.body.map(|p| p.p)).collect::<Vec<_>>();
        let world = keys
            .iter()
            .map(|f| f.body.map(|p| M::from_quat(p.q)))
            .collect::<Vec<_>>();
        let grips = keys.iter().map(|f| f.grip.p).collect::<Vec<_>>();
        let axes = keys
            .iter()
            .map(|f| M::from_quat(f.grip.q))
            .collect::<Vec<_>>();
        export::write(
            &path,
            &self.root.join("Rig/assets/blue_R.usdc"),
            tool,
            FPS,
            &body,
            &world,
            &grips,
            &axes,
        )?;
        let live = motion::Source::read(&path)?;
        let frames = (0..motion::N)
            .map(|i| live.sample(i as f64))
            .collect::<Result<Vec<_>>>()?;
        let (gap, sole) = motion::validate_frames(&frames, request.vertices)?;
        let blade = delivery::points(&path, request.club)?;
        let grips = std::array::from_fn(|i| frames[IMPACT + i - 1].grip);
        let delivery = delivery::measure(request.club, &blade, grips, request.ball)?;
        Ok(
            json!({"id":id,"club":request.club,"phase_rate":request.rate,"aim_deg":request.aim,"delivery":delivery,"max_wrist_gap_mm":gap,"min_sole_mm":sole}),
        )
    }
    fn flights(&self, row: &mut Value, club: usize) -> Result<Option<String>> {
        let id = row["id"].as_str().ok_or("missing id")?.to_string();
        let mut request = row["delivery"].clone();
        request["club"] = json!(NAMES[club]);
        let file = self.out.join(format!("{id}.json"));
        write(&file, &request)?;
        let target = self.out.join(format!("{id}-flight.json"));
        let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../vision/arc_trajectory.mjs");
        let output = Command::new("node")
            .arg(engine)
            .arg(self.arc)
            .arg(self.root.join("Rig/shot.json"))
            .arg("--delivery")
            .arg(file)
            .arg(&target)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .output()?;
        if !output.status.success() {
            return Err(format!(
                "Arc Lab delivery failed: {}",
                String::from_utf8_lossy(&output.stderr)
            )
            .into());
        }
        let shot = read(&target)?;
        for name in ["impact_sha256", "ground_sha256", "physics_sha256"] {
            if !self.model[name].is_string() || self.model[name] != shot["model"][name] {
                return Err("Arc Lab source differs from the coupled reference".into());
            }
        }
        if shot["impact_result"]["non_creation"] != true
            || shot["ground"]["contacts"]
                .as_array()
                .is_none_or(Vec::is_empty)
        {
            return Err("expected a checked launch and landing".into());
        }
        number(&shot["launch"]["speed_mps"])?;
        row["launch"] = shot["launch"].clone();
        row["summary"] = shot["summary"].clone();
        row["indoor"] = json!({});
        let centers: Vec<[f64; 3]> = serde_json::from_value(shot["positions_m"].clone())?;
        let tee = row["tee_m"].as_f64().unwrap_or(0.);
        for venue in ["Home", "Bay"] {
            let indoor = match self.rooms.rebound(venue, Some(&centers), tee) {
                Ok(v) => v,
                Err(e) => return Ok(Some(indoor_exclusion(&e).ok_or(e)?)),
            };
            row["indoor"][venue] = json!({"wall_ms":(number(&indoor["contacts"][0]["tick"])?-324.)/0.24,"rest_s":(number(&indoor["rest_tick"])?-324.)/240.});
            write(&self.out.join(format!("{id}-{venue}.json")), &indoor)?;
        }
        Ok(None)
    }
}

fn indoor_exclusion(message: &str) -> Option<String> {
    if let Some(shape) = message.strip_prefix("return intersects ") {
        return Some(format!("Return intersects {shape}"));
    }
    if message.starts_with("unsupported contact topology for ") {
        return Some("Unexpected indoor surface topology".into());
    }
    if message.starts_with("unexpected obstacle ") {
        return Some("Expected the projection screen to intercept the shot".into());
    }
    match message {
        "indoor ball did not settle" => {
            Some("Expected a physical stop in the indoor reference".into())
        }
        "shot misses the padded panel" => Some("Shot misses the padded panel".into()),
        "practice wall must intercept the ball before furniture" => {
            Some("Home wall must intercept the ball before the furniture".into())
        }
        _ => None,
    }
}

fn build(root: &Path, arc: &Path, dest: &Path, bag: Option<Tee>) -> Result<Value> {
    let root = root.canonicalize()?;
    let arc = arc.canonicalize()?;
    if root.file_name().is_none_or(|s| s != "Release") || dest.try_exists()? || dest.is_symlink() {
        return Err("expected the checked Release and a fresh output directory".into());
    }
    let parent = dest
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    if root.parent() != Some(&parent) {
        return Err("place the checked Release beside the output".into());
    }
    let scene = check::preflight(&root)?;
    let temp = tempfile::tempdir_in(&parent)?;
    let dir = temp.path();
    let rig = Rig {
        root: &root,
        out: dir,
        arc: &arc,
        model: read(&root.join("level.json"))?["model"].clone(),
        origin: point(&read(&root.join("Rig/shot.json"))?["ball_m"])?,
        rooms: PilotRooms::from_release(&root)?,
        source: motion::Source::read(&root.join("Rig/animated/Iron.usdc"))?,
    };
    let base = root.join("Rig/assets/7i_R.usdc");
    let (mut rows, mut rejected) = (Vec::new(), Vec::new());
    for (j, club) in CLUBS.into_iter().enumerate() {
        if bag.is_none() && !["7i", "PW"].contains(&club) {
            continue;
        }
        let tool = if bag.is_none() && club == "7i" {
            base.clone()
        } else {
            let path = dir.join(format!("{club}_R.usdc"));
            crate::video_club::assets::replace_club(&base, &path, club)?;
            path
        };
        let vertices = export::head_vertices(&tool)?;
        let specs = if let Some(schedule) = bag {
            let mut takes = Vec::new();
            for k in 0..4 {
                let (tee, sole) = strike_heights(club, k, schedule)?;
                takes.push((
                    format!("s{j:02}_{k}"),
                    motion::RATES[k],
                    motion::AIMS[(j + k) % 4],
                    tee,
                    sole,
                ));
            }
            takes
        } else {
            EXPANSION
                .iter()
                .filter_map(|&(id, c, r, a)| {
                    (c == club).then_some((id.to_string(), r, a, 0., 0.003))
                })
                .collect()
        };
        for (id, rate, aim, tee, sole) in specs {
            let request = motion::Motion {
                club,
                rate,
                aim,
                ball: rig.origin + V::Y * tee,
                sole,
                vertices: &vertices,
            };
            let mut row = rig.write_motion(&request, &tool, &id)?;
            if bag.is_some() {
                row["tee_m"] = json!(tee);
            }
            if let Some(error) = rig.flights(&mut row, j)? {
                if bag.is_none() {
                    return Err(error.into());
                }
                rejected.push(json!([id, error]));
            }
            if bag.is_some() {
                let mut venues = vec!["Range", "Fairway"];
                for indoor in ["Home", "Bay"] {
                    if row["indoor"].get(indoor).is_some() {
                        venues.push(indoor);
                    }
                }
                row["venues"] = json!(venues);
            }
            rows.push(row);
        }
    }
    let mut files = Vec::new();
    files_under(dir, &mut files, false)?;
    let mut plan = json!({"scene":scene,"shots":rows,"files":fingerprint(dir,files)?});
    if bag.is_some() {
        plan["indoor_exclusions"] = json!(rejected);
    }
    write(&dir.join("plan.json"), &plan)?;
    if check::preflight(&root)? != scene {
        return Err("release changed while building variants".into());
    }
    fs::rename(dir, dest)?;
    Ok(plan)
}

pub fn run(command: &str, args: &[String]) -> Result<()> {
    let plan=match (command,args){
        ("expansion-plan",[release,arc,dest])=>build(Path::new(release),Path::new(arc),Path::new(dest),None)?,
        ("sweep-plan",[package,arc,flags @ ..])=>{
            let tee=match flags{
                []=>Tee::Original,
                [flag] if flag=="--lead-tees"=>Tee::Lead,
                [flag] if flag=="--lead-high-tees"=>Tee::High,
                [flag] if flag=="--lead-driver-tees"=>Tee::Driver,
                _=>return Err("choose one tee height schedule".into()),
            };
            let package=Path::new(package);
            build(&package.join("Release"),Path::new(arc),&package.join("Variants"),Some(tee))?
        },
        _=>return Err("expected expansion-plan RELEASE ARC OUTPUT or sweep-plan PACKAGE ARC [--lead-tees | --lead-high-tees | --lead-driver-tees]".into())
    };
    println!("{}", serde_json::to_string_pretty(&plan)?);
    Ok(())
}
#[cfg(test)]
mod tests;

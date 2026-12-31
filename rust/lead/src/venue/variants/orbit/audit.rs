//! Independent measurements of geometry in the exported swing. Structural
//! errors stop the check; geometric warnings stay in the report.
use super::super::{point, read, Result, V};
use crate::{
    local::geometry::{numbers, prims, Prim},
    motion::{fk, read_body_range},
    pilot::tool::usdcat,
    venue::variants::grip::legacy::WRISTS,
    video_club::{
        render::{self, contact::TOLERANCE, TAP, TO_STAGE},
        skin::crossing,
    },
};
use glam::DMat4;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
mod skin;
#[cfg(test)]
mod tests;

#[derive(Copy, Clone)]
struct Clock {
    hit: usize,
    fps: f64,
}
impl Clock {
    fn ms(self, key: f64) -> f64 {
        ((key - self.hit as f64) * 1e7 / self.fps).round_ties_even() / 1e4
    }
    fn sample(self, key: f64) -> Value {
        let k = if key.fract() == 0. {
            json!(key as usize)
        } else {
            json!(key)
        };
        json!({"key":k,"ms":self.ms(key)})
    }
    fn runs(self, keys: &BTreeSet<usize>) -> Vec<Value> {
        let mut out = Vec::new();
        let mut it = keys.iter().copied().peekable();
        while let Some(first) = it.next() {
            let mut last = first;
            while it.next_if(|&v| v == last + 1).is_some() {
                last += 1;
            }
            out.push(json!({"first":self.sample(first as f64),"last":self.sample(last as f64),"keys":last-first+1}));
        }
        out
    }
    fn reading(self, series: &[f64], key: usize) -> Value {
        let mut row = self.sample(key as f64);
        row["mm"] = json!(series[key] * 1000.);
        row
    }
    fn mm(self, series: &[f64]) -> Value {
        let mut min = 0;
        let mut max = 0;
        for i in 1..series.len() {
            if series[i] < series[min] {
                min = i;
            }
            if series[i] > series[max] {
                max = i;
            }
        }
        json!({"min":self.reading(series,min),"max":self.reading(series,max),"impact":self.reading(series,self.hit),
            "address":self.reading(series,0),"finish":self.reading(series,series.len()-1)})
    }
    fn bend(self, angles: &[f64]) -> Value {
        let mut peak = 0;
        for i in 1..angles.len() {
            if angles[i] > angles[peak] {
                peak = i;
            }
        }
        let mut max = self.sample(peak as f64);
        max["degrees"] = json!(angles[peak]);
        json!({"address_deg":angles[0],"impact_deg":angles[self.hit],"finish_deg":angles[angles.len()-1],"max":max,"over_90_keys":angles.iter().filter(|&&a|a>90.).count()})
    }
}

fn palms(frame: &Value) -> Result<([V; 2], [V; 2])> {
    let xyz: Vec<[f64; 3]> = serde_json::from_value(frame["xyz_m"].clone())?;
    let names: Vec<String> = serde_json::from_value(frame["names"].clone())?;
    if xyz.len() != 50
        || names.len() != 50
        || names.iter().collect::<BTreeSet<_>>().len() != 50
        || xyz.iter().flatten().any(|x| !x.is_finite())
    {
        return Err("expected two valid hand landmark sets".into());
    }
    let mut origin = [V::ZERO; 2];
    let mut axes = origin;
    for (i, side) in ["Left", "Right"].iter().enumerate() {
        let locate = |bone: &str| -> Result<V> {
            let target = format!("{side}{bone}");
            let key = names
                .iter()
                .position(|k| *k == target)
                .ok_or("missing hand landmark")?;
            Ok(V::from_array(xyz[key]))
        };
        origin[i] = locate("Wrist")?;
        for finger in ["Index", "Middle", "Ring", "Little"] {
            axes[i] += locate(&format!("{finger}MCP"))? * 0.25;
        }
        axes[i] -= origin[i];
        if axes[i].length() <= 1e-6 {
            return Err("collapsed palm axis".into());
        }
        axes[i] = axes[i].normalize();
    }
    Ok((origin, axes))
}

fn wrist_bend(forearm: V, palm: V) -> Result<f64> {
    if forearm.length() <= 1e-6 {
        return Err("collapsed forearm".into());
    }
    Ok(forearm
        .normalize()
        .dot(palm)
        .clamp(-1., 1.)
        .acos()
        .to_degrees())
}

fn contact(path: &Path, clock: Clock, shot: &Value) -> Result<Value> {
    let ball = TO_STAGE * point(&shot["ball_m"])?;
    let launch = TO_STAGE * point(&shot["velocity_mps"])?;
    let check = render::Club::open(path)?.screen(clock.hit, ball, launch)?;
    let mut value = json!({});
    for key in [
        "strike_key",
        "closest_key",
        "strike_gap_mm",
        "sample_count",
        "before_min_mm",
        "after_min_mm",
        "through_previous_key_min_mm",
    ] {
        value[key] = check[key].clone();
    }
    let overlaps = check["overlap_keys"]
        .as_str()
        .ok_or("missing contact keys")?
        .split_whitespace()
        .map(str::parse::<f64>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    value["overlaps"] = json!(overlaps);
    value["tolerance_mm"] = json!(TOLERANCE);
    value["tangent_at_strike"] = json!(
        check["strike_gap_mm"]
            .as_f64()
            .ok_or("missing signed gap")?
            .abs()
            <= TOLERANCE
    );
    value["closest"] = clock.sample(check["closest_key"].as_f64().ok_or("missing closest key")?);
    value["nearest_tap_ms"] = json!(TAP * 1000. / clock.fps);
    value["quarter_step_ms"] = json!(250. / clock.fps);
    value["last_sample"] = clock.sample((clock.hit + 2) as f64);
    value["overlap_ms"] = json!(overlaps.iter().map(|&t| clock.ms(t)).collect::<Vec<_>>());
    Ok(value)
}

pub fn audit(folder: &Path) -> Result<Value> {
    let shot = read(&folder.join("shot.json"))?;
    let path = folder.join("animated/Iron.usdc");
    let source = usdcat(&path, Some("/Golfer,/Equipment"))?;
    let field = |name: &str| {
        source
            .lines()
            .take(40)
            .find_map(|l| {
                l.trim()
                    .split_once(" = ")
                    .filter(|(k, _)| *k == name)
                    .map(|(_, v)| v)
            })
            .ok_or("missing stage field")
    };
    if field("metersPerUnit")?.parse::<f64>()? != 1. || field("upAxis")? != "\"Y\"" {
        return Err("expected Y-up metre stage".into());
    }
    let fps = field("timeCodesPerSecond")?.parse::<f64>()?;
    let end = field("endTimeCode")?.parse::<usize>()?;
    let hit = usize::try_from(shot["impact"].as_u64().ok_or("invalid shot timing")?)?;
    if !fps.is_finite()
        || fps <= 0.
        || field("startTimeCode")?.parse::<f64>()? != 0.
        || shot["fps"].as_f64().is_none_or(|f| (f - fps).abs() > 1e-5)
        || hit == 0
        || hit.saturating_add(2) > end
        || end > 1_000_000
    {
        return Err("invalid shot timing".into());
    }
    let clock = Clock { hit, fps };
    let parsed = prims(&source)?;
    let golfer = parsed
        .iter()
        .find(|p| p.path == "/Golfer")
        .ok_or("missing golfer")?;
    if golfer
        .fields
        .get("xformOpOrder")
        .is_some_and(|s| s.trim() != "[]")
    {
        return Err("expected world-space skeleton".into());
    }
    let local = read_body_range(&source, 0, end + 1)?;
    let body = local.iter().map(fk).collect::<Vec<_>>();
    let (club, _) = super::export::equipment(&source, end + 1)?;
    let mut lo = f64::INFINITY;
    let mut hi = f64::NEG_INFINITY;
    let mut radius = 0_f64;
    let mut head = Vec::new();
    for p in parsed
        .iter()
        .filter(|p| p.kind == "Mesh" && p.path.starts_with("/Equipment/"))
    {
        let shaft = p.path.starts_with("/Equipment/Shaft/");
        if !shaft && !p.path.starts_with("/Equipment/Head/") {
            continue;
        }
        let (points, _) = p.shape()?;
        for v in points {
            let point = V::from_array(v.map(f64::from));
            if !point.is_finite() {
                return Err("nonfinite equipment vertex".into());
            }
            if shaft {
                radius = radius.max(point.x.hypot(point.y));
                if p.path.ends_with("/Hosel") {
                    lo = lo.min(point.z);
                }
                if p.path.ends_with("/Butt") {
                    hi = hi.max(point.z);
                }
            } else {
                head.push(point);
            }
        }
    }
    if lo >= hi || radius <= 0. || head.is_empty() {
        return Err("missing shaft or head mesh".into());
    }
    let sole = club
        .iter()
        .map(|m| {
            head.iter()
                .map(|&v| m.transform_point3(v).y)
                .fold(f64::INFINITY, f64::min)
        })
        .collect::<Vec<_>>();
    let screen = skin::screen(&parsed, &body, &club, [lo, hi], radius, clock)?;
    let frame = folder.join("hand_frame.json");
    let (sockets, directions) = if frame.is_file() {
        let (o, v) = palms(&read(&frame)?)?;
        (o, Some(v))
    } else {
        (WRISTS.map(|v| v * V::new(0.001, -0.001, 0.001)), None)
    };
    let mut bend = json!({});
    let mut wrists = json!({});
    let mut feet = json!({});
    for (i, key) in ["lead", "trail"].iter().copied().enumerate() {
        let hand = 8 + 4 * i;
        let ankle = 15 + 4 * i;
        let mut gap = Vec::new();
        let mut angles = Vec::new();
        let mut drift = Vec::new();
        for (row, m) in body.iter().zip(&club) {
            gap.push(row[hand].p.distance(m.transform_point3(sockets[i])));
            drift.push(row[ankle].p.distance(body[0][ankle].p));
            if let Some(palms) = directions {
                let forearm = row[hand].p - row[hand - 1].p;
                angles.push(wrist_bend(forearm, m.transform_vector3(palms[i]))?);
            }
        }
        if !angles.is_empty() {
            bend[key] = clock.bend(&angles);
        }
        wrists[key] = clock.mm(&gap);
        feet[key] = json!({"outsole_floor":clock.mm(&screen.floor[i]), "toe_tip_horizontal_drift":clock.mm(&screen.toe[i]),"ankle_drift":clock.mm(&drift)});
    }
    Ok(
        json!({"animation":"animated/Iron.usdc","keys":end+1,"fps":fps,"timing":"Milliseconds relative to designated impact. Keys start at zero.",
        "impact":clock.sample(hit as f64),"shaft":screen.shaft,"wrist_offset":wrists,"forearm_to_palm":bend,
        "club_sole_floor":clock.mm(&sole),"feet":feet,"contact":contact(&path,clock,&shot)?}),
    )
}

pub fn run(args: &[String]) -> Result<()> {
    let [folder] = args else {
        return Err("usage: lead swing-audit STUDY".into());
    };
    let report = audit(Path::new(folder))?;
    let text = serde_json::to_string_pretty(&report)?;
    fs::write(Path::new(folder).join("audit.json"), format!("{text}\n"))?;
    println!("{text}");
    Ok(())
}

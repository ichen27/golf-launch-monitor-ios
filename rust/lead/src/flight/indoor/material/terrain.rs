//! Probe the room or a longitudinal terrain section. Arc Lab resolves every
//! collision. The first touchdown segment must not depend on the rebound.
use super::*;

pub(super) fn indoor(
    source: &Path,
    venue: &str,
    origin: V,
    radius: f64,
    level: &Value,
    request: &Value,
    arc: &Path,
) -> Result<Value> {
    let home = venue == "Home";
    let surface = if home { HOME } else { BAY };
    let room = Room::load(source, surface, Vec::new())?;
    let path = positions(level)?
        .into_iter()
        .take(49)
        .map(|p| origin + p * SIGN)
        .collect::<Vec<_>>();
    let (tick, normal) = room.wall_radius(&path, radius)?;
    let contact = at(&path, tick) - normal * radius;
    let (material, barrier, mat) = if home {
        ("wood", "pad", ["green_edge", "green_pad"])
    } else {
        ("mat", "screen", ["Mat_backing", "Hitting_area"])
    };
    let bounds = room
        .objects
        .iter()
        .find(|m| m.name == mat[0])
        .ok_or("missing hitting mat")?;
    let (left, right) = (bounds.bounds.lo.x - origin.x, bounds.bounds.hi.x - origin.x);
    let dz = room.floor - origin.z + radius;
    let mut input = request.clone();
    input["surface"] = json!(material);
    input["terrain"] = json!([
        [left - radius, dz],
        [left, 0],
        [0, 0],
        [right, 0],
        [right + radius, dz]
    ]);
    input["barrier"] = json!({"material":barrier,"point":((contact-origin)*SIGN).to_array(),"normal":(normal*SIGN).to_array()});
    let shot = simulate(arc, &input)?;
    let hit = IMPACT as f64 + number(&event(&shot, "barrier")?["time"])? * FPS;
    if (hit - tick).abs() > 0.02 {
        return Err("engine missed the room obstacle".into());
    }
    let keys = keys(&shot, origin)?;
    for mesh in &room.objects {
        if mesh.name.starts_with(surface.floor)
            || mat.contains(&mesh.name.as_str())
            || mesh.name == "Projected_fairway"
        {
            continue;
        }
        let block = &mesh.bounds;
        if keys.windows(2).any(|w| {
            let (a, b) = (w[0].1, w[1].1);
            w[0].0 >= hit
                && (a.max(b) + radius).cmpgt(block.lo).all()
                && (a.min(b) - radius).cmplt(block.hi).all()
        }) {
            return Err(format!("unsupported {venue} return through {}", mesh.name).into());
        }
    }
    Ok(shot)
}

pub(super) fn at_edge(shot: &mut Value, limit: f64) -> Result<()> {
    if let Some(i) = positions(shot)?.iter().position(|p| p.x > limit) {
        let cutoff = (i as f64 - 1.) / FPS;
        if cutoff < number(&shot["summary"]["hangS"])? {
            return Err("first landing outside supported terrain".into());
        }
        shot["positions_m"].as_array_mut().unwrap().truncate(i);
        shot["events"]
            .as_array_mut()
            .ok_or("missing events")?
            .retain(|e| e["time"].as_f64().is_some_and(|s| s <= cutoff));
        let summary = &mut shot["summary"];
        summary["cutoffS"] = json!(cutoff);
        summary["reason"] = json!("End of modeled terrain");
        summary["restS"] = Value::Null;
        summary["totalM"] = Value::Null;
    }
    Ok(())
}

pub(super) fn flight_line(shot: &Value, x: &[f64]) -> Result<Vec<f64>> {
    let hit = event(shot, "ground")?;
    let time = number(&hit["time"])?;
    let end = point(&hit["position"])?;
    let v = point(&hit["incoming"])?;
    let mut before = positions(shot)?
        .into_iter()
        .enumerate()
        .take_while(|(i, _)| *i as f64 / FPS < time)
        .map(|(_, p)| p)
        .collect::<Vec<_>>();
    before.push(end);
    if v.x <= 0. || before.windows(2).any(|w| w[1].x < w[0].x) {
        return Err("outdoor review needs a forward flight".into());
    }
    let (f, r): (Vec<_>, Vec<_>) = before.iter().map(|p| (p.x, p.y)).unzip();
    Ok(x.iter()
        .map(|&k| linear(&f, &r, k) + (k - end.x).max(0.) * v.y / v.x)
        .collect())
}

pub(super) fn outdoor(
    stage: &Stage,
    origin: V,
    level: &Value,
    request: &Value,
    arc: &Path,
) -> Result<Value> {
    let height = |x: f64, y: f64| {
        if stage.venue == "Fairway" {
            Some(course::height(y, x))
        } else if x < 1.25 {
            Some(0.)
        } else {
            stage.turf.range_ground(origin + V::new(x, -y, 0.))
        }
    };
    let mut x = (0..=1160).map(|i| f64::from(i) * 0.125).collect::<Vec<_>>();
    let mut lateral = flight_line(level, &x)?;
    let mut input = request.clone();
    let mut shot = Value::Null;
    for pass in 0..2 {
        let section = x
            .iter()
            .zip(&lateral)
            .map_while(|(&f, &r)| height(f, r).map(|z| [f, z]))
            .collect::<Vec<_>>();
        if section.len() < 2 {
            return Err("insufficient terrain".into());
        }
        x.truncate(section.len());
        input["terrain"] = json!(section);
        shot = simulate(arc, &input)?;
        if pass == 0 {
            let first = point(&event(&shot, "ground")?["position"])?.x;
            let mut f = Vec::new();
            let mut r = Vec::new();
            for p in positions(&shot)? {
                if f.last().is_none_or(|&x| p.x > x) {
                    f.push(p.x);
                    r.push(p.y)
                }
            }
            lateral.truncate(x.len());
            let start = x.partition_point(|&u| u < first) + 1;
            if f.is_empty() {
                return Err("empty trajectory".into());
            }
            for k in start..x.len() {
                lateral[k] = linear(&f, &r, x[k])
            }
        }
    }
    let limit = *x.last().unwrap();
    at_edge(&mut shot, limit)?;
    let p = positions(&shot)?;
    for (i, &q) in p.iter().enumerate() {
        let dz = q.z - height(q.x, q.y).ok_or("outside supported terrain")?;
        if q.x > limit
            || dz < -0.002
            || (i + 1 == p.len() && !shot["summary"]["restS"].is_null() && dz.abs() > 0.002)
        {
            return Err(format!("shot outside supported {} terrain", stage.venue).into());
        }
    }
    Ok(shot)
}

//! Ground integration on the same synthetic terrain exported to OpenUSD.
//! Coordinates on the trajectory are forward, right and up. The land
//! functions instead receive right and forward, matching the course map.
use super::*;
use crate::venue::flight_study::digest;
use std::{
    io::{BufRead, BufReader, Write},
    process::{Child, ChildStdin},
    sync::mpsc::{channel, Receiver},
    thread,
    time::Duration,
};

pub const PIN: [f64; 2] = [7.1, 103.];
pub const YARD: f64 = 0.9144;
pub(crate) const BUNKERS: [[f64; 4]; 3] = [
    [10.8, 39., 4.2, 6.1],
    [-8.9, 73., 4.6, 6.],
    [18.2, 98., 5.2, 4.1],
];
pub fn sand(x: f64, y: f64) -> f64 {
    BUNKERS
        .into_iter()
        .map(|[a, b, w, d]| {
            let (u, v) = ((x - a) / w, (y - b) / d);
            (u + 0.27 * (3.6 * v).sin() - 0.18 * v).hypot(v + 0.14 * (4. * u).cos()) - 1.
        })
        .fold(f64::INFINITY, f64::min)
}
fn green(x: f64, y: f64) -> f64 {
    ((x - PIN[0]) / 10.7).hypot((y - PIN[1]) / 9.7)
}
pub fn height(x: f64, y: f64) -> f64 {
    let r = x.hypot(y);
    let grade = ((r - 2.6) / 9.).clamp(0., 1.);
    let grade = grade * grade * (3. - 2. * grade);
    let mut relief = 0.026 * y - 0.50 + 0.24 * (0.118 * y + 0.19 * x).cos();
    relief += 0.37 * (0.22 * x - 0.053 * y).sin() + 0.12 * (0.43 * x + 0.16 * y).sin();
    relief += ((x.abs() - 9.) / 14.).clamp(0., 1.) * (0.88 + 0.48 * (0.32 * x + 0.22 * y).sin());
    for [a, b, w, d] in BUNKERS {
        relief += 1.48
            * (-((x - a) / (1.6 * w)).powi(2) - ((y - b - 0.89 * d) / (d * 1.04)).powi(2)).exp();
    }
    let s = sand(x, y);
    relief += 0.18 * (-(s / 0.185).powi(2)).exp() - 0.46 * (-s * 2.).clamp(0., 1.);
    let blend = ((1.29 - green(x, y)) / 0.40).clamp(0., 1.);
    relief = relief * (1. - blend) + (2.62 + 0.008 * (x - PIN[0]) + 0.021 * (y - PIN[1])) * blend;
    grade * relief - 0.011 * (r - 120.).max(0.).powi(2)
}
pub fn surface(f: f64, r: f64) -> &'static str {
    if sand(r, f) < 0. {
        return "Bunker";
    }
    let g = green(r, f);
    if g < 1. {
        return "Green";
    }
    let center = 3.6 * (f * 0.067).sin() + 0.041 * f;
    let edge = 13.5 + 1.8 * (f * 0.104).cos() + 1.2 * (f * 0.166).sin();
    if g >= 1.09 && ((r - center).abs() > edge + 1.4 || f > 113.) {
        "Rough"
    } else {
        "Fairway"
    }
}
pub fn terrain(f: f64, r: f64, radius: f64) -> Result<(f64, M)> {
    if !(-90. < f && f < 167. && -96. < r && r < 96.) {
        return Err("ball left the modeled terrain".into());
    }
    let h = 0.01;
    let df = (height(r, f + h) - height(r, f - h)) / (2. * h);
    let dr = (height(r + h, f) - height(r - h, f)) / (2. * h);
    let normal = V::new(-df, -dr, 1.).normalize();
    let forward = V::new(1., 0., df).normalize();
    let frame = M::from_cols(forward, normal.cross(forward), normal).transpose();
    Ok((height(r, f) + radius * (1. / normal.z - 1.), frame))
}

/// One process per study, using the caller's pinned Arc Lab checkout for
/// the rebound law. The worker receives a single velocity-spin pair per line.
pub struct ArcSolver {
    child: Child,
    input: ChildStdin,
    output: Receiver<std::io::Result<String>>,
}
impl ArcSolver {
    pub fn new(checkout: &Path) -> Result<Self> {
        let path = checkout.join("packages/physics/ground.js").canonicalize()?;
        let bridge = r#"
import {createInterface} from 'node:readline'
import {pathToFileURL} from 'node:url'
const source = pathToFileURL(process.argv[1])
const {rebound} = await import(source)
const {surfaces} = await import(new URL('../../src/physics.js',source))
for await (const line of createInterface({input:process.stdin})) {
  console.log(JSON.stringify([rebound(...JSON.parse(line)),surfaces]))
}"#;
        let mut child = Command::new("node")
            .args(["--input-type=module", "-e", bridge])
            .arg(path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let input = child.stdin.take().ok_or("missing Arc input")?;
        let pipe = child.stdout.take().ok_or("missing Arc output")?;
        let (tx, output) = channel();
        thread::spawn(move || {
            for row in BufReader::new(pipe).lines() {
                if tx.send(row).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            input,
            output,
        })
    }
    pub fn rebound(&mut self, v: V, w: V, surface: &str) -> Result<(Value, Value)> {
        if !v.is_finite() || !w.is_finite() {
            return Err("nonfinite rebound input".into());
        }
        writeln!(
            self.input,
            "{}",
            json!([v.to_array(), w.to_array(), surface])
        )?;
        let line = self.output.recv_timeout(Duration::from_secs(10))??;
        Ok(serde_json::from_str(&line)?)
    }
}
impl Drop for ArcSolver {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn crossing(at: impl Fn(f64) -> V, duration: f64, radius: f64) -> Result<(f64, V)> {
    let (mut a, mut b) = (0., duration);
    for _ in 0..24 {
        let m = (a + b) / 2.;
        let p = at(m);
        if p.z > terrain(p.x, p.y, radius)?.0 {
            a = m
        } else {
            b = m
        }
    }
    Ok((b, at(b)))
}
pub struct Landing {
    t: f64,
    p: V,
    v: V,
    w: V,
    radius: f64,
    impact: usize,
    gravity: V,
}
pub fn landing(arc: &Value) -> Result<Landing> {
    let impact = arc["impact"].as_u64().ok_or("missing contact tick")? as usize;
    let model = &arc["model"];
    let radius = number(&model["radius_m"])?;
    let g = number(&model["gravity_mps2"])?;
    let end = (number(&arc["summary"]["hang_s"])? * FPS) as usize;
    let raw = arc["positions_m"].as_array().ok_or("missing flight")?;
    if number(&arc["fps"])? != FPS
        || end < 2
        || impact.saturating_add(end) >= raw.len()
        || !(0. < radius && radius < 0.1 && 0. < g && g < 100.)
    {
        return Err("Expected a complete 240 Hz flight and physical ball".into());
    }
    let path = raw[impact..=impact + end]
        .iter()
        .map(point)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for (i, pair) in path.windows(2).enumerate() {
        let [a, b] = [pair[0], pair[1]];
        if b.z > height(b.y, b.x) + radius || b.z > terrain(b.x, b.y, radius)?.0 {
            continue;
        }
        let v = (b - a) * FPS;
        let (dt, p) = crossing(|h| a + v * h, 1. / FPS, radius)?;
        let t = i as f64 / FPS + dt;
        let first = &arc["ground"]["contacts"][0];
        let w = point(&first["incomingOmega"])?
            * (number(&model["spin_decay_percent_per_s"])? * (number(&first["t"])? - t) / 100.)
                .exp();
        return Ok(Landing {
            t,
            p,
            v,
            w,
            radius,
            impact,
            gravity: -g * V::Z,
        });
    }
    Err("No course contact before the end of the supplied flight".into())
}
pub fn ground_step(
    mut v: V,
    mut w: V,
    gravity: V,
    radius: f64,
    surface: &str,
    resistance: f64,
    dt: f64,
) -> Result<(V, V, V)> {
    const I: f64 = 0.4;
    let mu = match surface {
        "Fairway" => 0.36,
        "Rough" => 0.55,
        "Green" => 0.41,
        "Bunker" => 0.7,
        _ => return Err("unknown turf surface".into()),
    };
    v.z = 0.;
    let start = v;
    let mut slip = v + radius * V::new(-w.y, w.x, 0.);
    let tangent = gravity.truncate().extend(0.);
    if slip.length() > 1e-6 {
        v += tangent * dt;
        slip += tangent * dt;
        let delta =
            -slip * (I / (1. + I)).min(mu * gravity.z.abs() * dt / slip.length().max(1e-12));
        v += delta;
        w += V::new(delta.y, -delta.x, 0.) / (I * radius);
    } else {
        v += tangent * dt / (1. + I);
        let speed = v.length();
        let factor = (1. - (resistance + 0.025 * speed * speed) * dt / speed.max(1e-12)).max(0.);
        v *= factor;
        w = V::new(-v.y / radius, v.x / radius, w.z * factor);
    }
    Ok((v, w, (v + start) * dt / 2.))
}

pub fn on_course(arc: &Value, checkout: &Path) -> Result<Value> {
    let impact = landing(arc)?;
    for (key, path) in [
        ("ground_sha256", "packages/physics/ground.js"),
        ("physics_sha256", "src/physics.js"),
    ] {
        if let Some(expected) = arc["model"][key].as_str().filter(|x| !x.is_empty()) {
            if digest(&checkout.join(path))? != expected {
                return Err(format!("Flight and ground solvers use different {path}").into());
            }
        }
    }
    let mut solver = ArcSolver::new(checkout)?;
    rollout(arc, impact, |v, w, s| solver.rebound(v, w, s))
}
pub fn rollout(
    arc: &Value,
    hit: Landing,
    mut rebound: impl FnMut(V, V, &str) -> Result<(Value, Value)>,
) -> Result<Value> {
    let Landing {
        mut t,
        mut p,
        mut v,
        mut w,
        radius,
        impact,
        gravity,
    } = hit;
    let mut output = arc.clone();
    let mut positions = arc["positions_m"]
        .as_array()
        .ok_or("missing flight positions")?[..=impact + (t * FPS) as usize]
        .to_vec();
    let mut contacts = vec![];
    let mut rolling = false;
    let mut surfaces = Value::Null;
    for _ in 0..(60 * 240 + 24) {
        if t >= 60. || contacts.len() >= 24 {
            break;
        }
        let (height, frame) = terrain(p.x, p.y, radius)?;
        let kind = surface(p.x, p.y);
        if !rolling && p.z <= height + 1e-8 && (frame * v).z < 0. {
            p.z = height;
            let (mut record, table) = rebound(frame * v, frame * w, kind)?;
            surfaces = table;
            let local = point(&record["velocity"])?;
            record["t"] = json!(t);
            record["position_m"] = json!(p.to_array());
            record["surface"] = json!(kind);
            record["incomingVelocity"] = json!(v.to_array());
            record["incomingOmega"] = json!(w.to_array());
            record["normal"] = json!(frame.row(2).to_array());
            v = frame.transpose() * local;
            w = frame.transpose() * point(&record["omega"])?;
            record["velocity"] = json!(v.to_array());
            record["omega"] = json!(w.to_array());
            contacts.push(record);
            rolling = local.z.powi(2) < 0.002 * frame.row(2).dot(gravity).abs();
        }
        let target = (positions.len() - impact) as f64 / FPS;
        let dt = target - t;
        if rolling {
            let (lv, lw, step) = ground_step(
                frame * v,
                frame * w,
                frame * gravity,
                radius,
                kind,
                number(&surfaces[kind][2])?,
                dt,
            )?;
            p += frame.transpose() * step;
            let (z, next) = terrain(p.x, p.y, radius)?;
            p.z = z;
            v = next.transpose() * lv;
            w = next.transpose() * lw;
        } else {
            let at = |h: f64| p + h * (v + 0.5 * h * gravity);
            let next = at(dt);
            if next.z < terrain(next.x, next.y, radius)?.0 {
                let (h, hit) = crossing(at, dt, radius)?;
                if t + h <= t || (terrain(hit.x, hit.y, radius)?.1 * (v + gravity * h)).z >= 0. {
                    return Err("Invalid terrain crossing".into());
                }
                p = hit;
                v += gravity * h;
                t += h;
                continue;
            }
            p = next;
            v += gravity * dt;
        }
        t = target;
        positions.push(json!(p.to_array()));
        if rolling && v.length() == 0. && w.length() == 0. {
            let first = &contacts[0];
            let carry = point(&first["position_m"])?.truncate().length();
            let total = p.truncate().length();
            let summary = output["summary"].as_object_mut().ok_or("missing summary")?;
            for (k, x) in [
                ("carry_m", carry),
                ("carry_yd", carry / YARD),
                ("total_m", total),
                ("total_yd", total / YARD),
                ("roll_yd", (total - carry) / YARD),
                ("rest_s", t),
            ] {
                summary.insert(k.into(), json!(x));
            }
            summary.insert("hang_s".into(), first["t"].clone());
            summary.insert("rest_tick".into(), json!(positions.len() - 1));
            output["model"]["surface"] = first["surface"].clone();
            output["positions_m"] = Value::Array(positions);
            output["ground"] = json!({"profile":"Arc Lab experimental rebound on synthetic terrain","contacts":contacts,"first_position_m":first["position_m"],"first_velocity_mps":first["incomingVelocity"],"rest_position_m":p.to_array(),"first_surface":first["surface"],"rest_surface":kind});
            return Ok(output);
        }
    }
    Err("Ground integration exceeded replay limits".into())
}

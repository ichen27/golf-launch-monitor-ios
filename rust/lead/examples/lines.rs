//! Calibration diagnostic using two parallel mat seams and both transverse
//! edges. No launch or club observations. All lengths in 960x540 pixels.
//! The mat is assumed rectangular, flat, and parallel to the target. The
//! two vanishing directions use gravity only to pick the normal sign.
//! The separate constrained fits assess consistency with initial gravity.
//! Usage: cargo run --release --example lines -- FIELD [--first]
use glam::{DVec2 as P, DVec3 as V};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{env, fs, path::Path, process::Command};
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const CENTER: P = P::new(479.5, 269.5);
const FILES: [[&str; 3]; 3] = [
    ["A01", "A25", "A45"],
    ["B01", "B07", "B14"],
    ["C01", "C07", "C13"],
];
// Manually placed search corridors. The edge positions are computed from luma.
fn corridors(i: usize) -> [[f64; 4]; 4] {
    if i == 0 {
        [
            [0., 329., 436., 262.],
            [118., 539., 510., 394.],
            [100., 142., 0., 296.],
            [368., 142., 602., 538.],
        ]
    } else {
        [
            [0., 287., 390., 254.],
            [0., 482., 411., 401.],
            [136., 139., 0., 265.],
            [374., 137., 435., 538.],
        ]
    }
}
fn gray(root: &Path, id: &str) -> Result<Vec<u8>> {
    let out = Command::new("ffmpeg")
        .args([
            "-loglevel",
            "error",
            "-nostdin",
            "-threads",
            "1",
            "-ss",
            "0.15",
            "-i",
        ])
        .arg(root.join("windows").join(format!("{id}.mov")))
        .args([
            "-frames:v",
            "1",
            "-vf",
            "scale=960:540:flags=area",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()?;
    if !out.status.success() || out.stdout.len() != 960 * 540 {
        return Err("unexpected decoded raster".into());
    }
    Ok(out.stdout)
}
fn pixels(frame: &[u8], p: P) -> f64 {
    let [x, y] = p.to_array();
    let i = x as usize + 960 * y as usize;
    let interp = |j: usize| frame[j] as f64 * (1. - x.fract()) + frame[j + 1] as f64 * x.fract();
    interp(i) * (1. - y.fract()) + interp(i + 960) * y.fract()
}
fn sample(frame: &[u8], segment: [f64; 4], kind: usize) -> Vec<P> {
    let [x, y, u, v] = segment;
    let a = P::new(x, y);
    let b = P::new(u, v);
    let unit = (b - a).normalize();
    let normal = unit.perp();
    let mut points = vec![];
    for k in (14..(a.distance(b) as usize - 14)).step_by(8) {
        let center = a + unit * k as f64;
        if center.x < 19. || center.x > 939. || center.y < 19. || center.y > 519. {
            continue;
        }
        // Sample perpendicular to the line after averaging along 19px of
        // turf. Dark seams have a trough, the right edge is a falling step.
        let profile: Vec<_> = (-13..=13)
            .map(|j| {
                (-9..=9)
                    .map(|d| pixels(frame, center + unit * d as f64 + normal * j as f64))
                    .sum::<f64>()
                    / 19.
            })
            .collect();
        let response = |i: usize| match kind {
            3 => profile[i - 2] + profile[i - 1] - profile[i + 1] - profile[i + 2],
            _ => profile[i - 4] + profile[i + 4] - 2. * profile[i],
        };
        let best = (5..=21)
            .max_by(|&i, &j| response(i).total_cmp(&response(j)))
            .unwrap();
        if response(best) < 8. {
            continue;
        }
        let l = response(best - 1);
        let z = response(best);
        let r = response(best + 1);
        let d = 0.5 * (r - l) / (2. * z - l - r).max(1e-5);
        points.push(center + normal * (best as f64 - 13. + d));
    }
    points
}
#[derive(Clone)]
struct Take {
    up: V,
    old: V,
    edges: Vec<Vec<P>>,
    focal: f64,
}
impl Take {
    fn load(root: &Path, data: &Value, i: usize, ids: &[&str]) -> Result<Self> {
        let pose = &data
            .as_array()
            .ok_or("no camera poses")?
            .iter()
            .find(|c| c["id"] == ids[0])
            .ok_or("missing take")?["setup"];
        let axis = |k: &str| -> Result<V> {
            Ok(V::from_array(serde_json::from_value(pose[k].clone())?).normalize())
        };
        let mut edges = vec![vec![]; 4];
        for id in ids {
            let frame = gray(root, id)?;
            for (j, seg) in corridors(i).into_iter().enumerate() {
                edges[j].extend(sample(&frame, seg, j));
            }
        }
        if edges.iter().any(|e| e.len() < 8) {
            return Err("insufficient mat contrast".into());
        }
        Ok(Self {
            up: axis("up")?,
            old: axis("forward")?,
            edges,
            focal: pose["focal"].as_f64().ok_or("focal")?,
        })
    }
}
fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}
fn ray(p: P, x: &[f64]) -> V {
    let delta = p - CENTER - P::new(x[2], x[3]);
    (delta * (1. + x[1] * delta.length_squared() / 360_f64.powi(2))).extend(x[0])
        * V::new(1., -1., 1.)
}
fn direction(t: &Take, a: f64) -> V {
    t.old * a.to_radians().cos() + t.up.cross(t.old) * a.to_radians().sin()
}
fn residuals(t: &Take, x: &[f64], angle: f64) -> Vec<f64> {
    let forward = direction(t, angle);
    t.edges
        .iter()
        .enumerate()
        .map(|(i, edge)| {
            let dir = if i < 2 { forward } else { t.up.cross(forward) };
            let anchor = edge.iter().map(|&p| ray(p, x)).sum::<V>() / edge.len() as f64;
            let n = anchor.cross(dir);
            let n = n / n.truncate().length();
            let residual: Vec<_> = edge.iter().map(|&p| ray(p, x).dot(n)).collect();
            let offset = median(residual.clone());
            let cost = residual
                .iter()
                .map(|r| ((r - offset).powi(2) / 4.).ln_1p())
                .sum::<f64>()
                / edge.len() as f64;
            4. * cost
        })
        .collect()
}
fn solve(ts: &[Take], free: usize) -> Value {
    let mut x = vec![ts[0].focal, 0., 0., 0.];
    x.resize(4 + ts.len(), 0.);
    let mut simplex = vec![x.clone()];
    let dims: Vec<_> = (0..free).chain(4..x.len()).collect();
    let cost = |z: &[f64]| {
        if !(280.0..=460.).contains(&z[0])
            || z[1].abs() > 0.08
            || z[2].abs() > 32.
            || z[3].abs() > 32.
        {
            return 1e9;
        }
        ts.iter()
            .enumerate()
            .map(|(i, t)| residuals(t, z, z[i + 4]).iter().sum::<f64>())
            .sum::<f64>()
    };
    for &i in &dims {
        let mut s = x.clone();
        s[i] += [12., 0.005, 5., 5., 1., 1., 1.][i];
        simplex.push(s);
    }
    let last = dims.len();
    let mut a: Vec<_> = simplex.into_iter().map(|s| (cost(&s), s)).collect();
    for _ in 0..350 {
        a.sort_by(|x, y| x.0.total_cmp(&y.0));
        if (a[last].0 - a[0].0) < 1e-9 {
            break;
        }
        let center: Vec<_> = (0..x.len())
            .map(|k| a[..last].iter().map(|v| v.1[k]).sum::<f64>() / last as f64)
            .collect();
        let step = |alpha: f64| {
            let r: Vec<_> = center
                .iter()
                .zip(&a[last].1)
                .map(|(c, w)| c + alpha * (c - w))
                .collect();
            (cost(&r), r)
        };
        let r = step(1.);
        if r.0 < a[0].0 {
            let e = step(2.);
            a[last] = if e.0 < r.0 { e } else { r };
        } else if r.0 < a[last - 1].0 {
            a[last] = r;
        } else {
            let s = step(if r.0 < a[last].0 { 0.5 } else { -0.5 });
            if s.0 < a[last].0.min(r.0) {
                a[last] = s;
            } else {
                let top = a[0].1.clone();
                for y in &mut a[1..] {
                    for (v, w) in y.1.iter_mut().zip(&top) {
                        *v = (*v + w) / 2.;
                    }
                    y.0 = cost(&y.1);
                }
            }
        }
    }
    a.sort_by(|x, y| x.0.total_cmp(&y.0));
    let x = &a[0].1;
    let detail:Vec<_>=ts.iter().enumerate().map(|(j,t)|{
        let angle=x[4+j];
        json!({"delta_deg":angle,"forward":direction(t,angle).to_array(),"residual_loss":residuals(t,x,angle),"points":t.edges.iter().map(Vec::len).collect::<Vec<_>>()})
    }).collect();
    json!({"focal":x[0],"k":x[1],"cx":479.5+x[2],"cy":269.5+x[3],"loss":a[0].0/(4*ts.len()) as f64,"takes":detail})
}
fn main() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let (root, count) = match args.as_slice() {
        [root] => (root, 3),
        [root, flag] if flag == "--first" => (root, 1),
        _ => return Err("expected FIELD [--first]".into()),
    };
    let files = FILES.each_ref().map(|take| &take[..count]);
    let root = Path::new(root);
    let bytes = fs::read(root.join("methods/input.json"))?;
    if format!("{:x}", Sha256::digest(&bytes))
        != "0f84aaca37c9943ba4eff3927ae88d12847c905ae0ea16be66abd06c5f3509c5"
    {
        return Err("changed camera metadata".into());
    }
    let data = serde_json::from_slice(&bytes)?;
    let manifest = fs::read_to_string(root.join("window-sha256.txt"))?;
    if format!("{:x}", Sha256::digest(manifest.as_bytes()))
        != "105b1a4e7dfb3199ce5a235abc706e111bae54494a9ae522e0b5896d8a6f04a6"
    {
        return Err("changed clip manifest".into());
    }
    let mut single = vec![];
    for (i, ids) in files.into_iter().enumerate() {
        for id in ids {
            let path = format!("windows/{id}.mov");
            let key = format!("{:x}  {path}", Sha256::digest(fs::read(root.join(&path))?));
            if !manifest.lines().any(|r| r == key) {
                return Err("changed window".into());
            }
            let t = Take::load(root, &data, i, std::slice::from_ref(id))?;
            single.push(json!({"id":id,"fit":vanishing(&t)}));
        }
    }
    let ts = (0..3)
        .map(|i| Take::load(root, &data, i, files[i]))
        .collect::<Result<Vec<_>>>()?;
    let study = |s: &[Take]| [0, 1, 2, 4].map(|i| solve(s, i));
    println!(
        "{}",
        json!({"single":single,"vanishing":ts.iter().map(vanishing).collect::<Vec<_>>(),"source":files,"combined":study(&ts),"individual":ts.iter().map(|t|study(std::slice::from_ref(t))).collect::<Vec<_>>()})
    );
    Ok(())
}

// Independent check using two vanishing points, without imposing gravity.
fn line(points: &[P]) -> V {
    let mut m = P::ZERO;
    let mut n = P::ZERO;
    for _ in 0..8 {
        let w = |p: P| 1. / (1. + (n.dot(p - m) / 1.5).powi(2));
        let mu =
            points.iter().map(|&p| p * w(p)).sum::<P>() / points.iter().map(|&p| w(p)).sum::<f64>();
        let mut s = P::ZERO;
        for &p in points {
            let q = p - mu;
            s += P::new(q.x * q.x - q.y * q.y, 2. * q.x * q.y) * w(p);
        }
        m = mu;
        n = P::from_angle(s.y.atan2(s.x) / 2.).perp();
    }
    n.extend(-m.dot(n))
}
fn vanishing(t: &Take) -> Value {
    let lines: Vec<_> = t.edges.iter().map(|e| line(e)).collect();
    let axis = |i: usize| {
        let x = lines[i].cross(lines[i + 1]);
        x.truncate() / x.z - CENTER
    };
    let x = axis(0);
    let y = axis(2);
    let f = (-x.dot(y)).sqrt();
    let camera = |p: P| V::new(p.x, -p.y, t.focal).normalize();
    let forward = camera(x);
    let up = camera(y).cross(forward).normalize();
    let up = up * up.dot(t.up).signum();
    let per_edge: Vec<_> = (0..4)
        .map(|i| {
            let x = [t.focal, 0., 0., 0.];
            (-120..=120)
                .map(|i| i as f64 / 10.)
                .min_by(|a, b| residuals(t, &x, *a)[i].total_cmp(&residuals(t, &x, *b)[i]))
                .unwrap()
        })
        .collect();
    json!({"vp_long":(x+CENTER).to_array(),"vp_across":(y+CENTER).to_array(),
        "implied_focal":f,"mat_up":up.to_array(),"gravity_delta_deg":t.up.angle_between(up).to_degrees(),
        "mat_forward":forward.to_array(),"edge_yaw_deg":per_edge})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn vanishing_geometry_recovers_rectangular_mat() {
        let focal = 360.;
        let old = V::new(0.92, 0.23, 0.36).normalize();
        let right = V::new(0.12, 0.76, -0.61).cross(old).normalize();
        let up = old.cross(right);
        let project = |q: V| CENTER + P::new(q.x, -q.y) * (focal / q.z);
        let line = |a: V, b: V| {
            (0..32)
                .map(|i| project(a + b * (i as f64 / 32.)))
                .collect::<Vec<_>>()
        };
        let a = V::new(-0.62, -0.2, 1.7);
        let edges = vec![
            line(a, old),
            line(a + right * 0.4, old),
            line(a, right * 0.4),
            line(a + old, right * 0.4),
        ];
        let t = Take {
            up,
            old,
            focal,
            edges,
        };
        let v = vanishing(&t);
        assert!((v["implied_focal"].as_f64().unwrap() - focal).abs() < 1e-7);
        assert!(v["gravity_delta_deg"].as_f64().unwrap() < 0.001);
        let b: [f64; 3] = serde_json::from_value(v["mat_forward"].clone()).unwrap();
        assert!(old.distance(V::from_array(b)) < 1e-8);
    }
    #[test]
    fn no_contrast_no_evidence() {
        let black = vec![50_u8; 960 * 540];
        for (kind, seg) in corridors(0).into_iter().enumerate() {
            assert!(sample(&black, seg, kind).is_empty());
        }
    }
}

//! Swept-sole ground response, a visual study diagnostic. The sweep does not
//! modify the club or ball delivery. A practice pass can brush the turf.
use super::*;
use glam::DVec2 as XY;
use serde_json::json;
const DT: f64 = 0.00025;
pub fn pile(ground: &str) -> Result<f64> {
    match ground {
        "mat" => Ok(0.0015),
        "tee-grass" => Ok(0.003),
        "fairway" => Ok(0.006),
        "rough" => Ok(0.019),
        "sand" => Ok(0.),
        _ => Err("unknown surface".into()),
    }
}
struct Sample {
    t: f64,
    head: V,
    face: M,
    depth: f64,
}
pub fn interaction(
    row: &Value,
    volume: Option<f64>,
    grind: bool,
    mut pose: impl FnMut(f64) -> (V, M),
) -> Result<Value> {
    let scene = &row["scene"];
    let seed = scene["seed"].as_u64().ok_or("missing interaction seed")?;
    let ground = text(&scene["ground"])?;
    let surface = pile(ground)?;
    let solid = sole(
        text(&row["club"])?,
        volume,
        grind,
        scene.get("tee_mm").is_some(),
    )?;
    let mut samples = Vec::with_capacity(641);
    for i in -320..=320 {
        let t = i as f64 * DT;
        let (head, face) = pose(t);
        if !head.is_finite() || !face.is_finite() {
            return Err("Nonfinite club pose".into());
        }
        let depth = solid
            .iter()
            .map(|&p| surface - (head + face * p).z)
            .fold(f64::NEG_INFINITY, f64::max);
        samples.push(Sample {
            t,
            head,
            face,
            depth,
        });
    }
    let peak = (0..samples.len())
        .min_by(|&a, &b| samples[b].depth.total_cmp(&samples[a].depth))
        .unwrap();
    let overlap = (samples[peak].depth - surface).max(0.);
    let mut event = json!({"kind":"none","ground":ground,"seed":seed,"overlap":overlap,"onset":null,"depth":0.,"clipped":false,"training_ok":true,"exclusions":[],"path":[]});
    if samples[peak].depth <= 0. {
        return Ok(event);
    }
    let (kind, level) = if ground == "sand" {
        ("sand-splash", surface)
    } else if ground == "mat" || overlap < 0.001 {
        ("brush", surface)
    } else {
        for x in &mut samples {
            x.depth -= surface
        }
        ("divot", 0.)
    };
    let (mut a, mut b) = (peak, peak);
    while a > 0 && samples[a - 1].depth > 0. {
        a -= 1
    }
    while b + 1 < samples.len() && samples[b + 1].depth > 0. {
        b += 1
    }
    let clipped = a == 0 || b + 1 == samples.len();
    let (reason, limit) = match ground {
        "mat" => ("mat_overlap", 0.002),
        "sand" => ("sand_overlap", 0.040),
        _ => ("soil_overlap", 0.025),
    };
    let mut exclusions = Vec::new();
    if overlap > limit {
        exclusions.push(reason)
    }
    if clipped {
        exclusions.push("contact_window_clipped")
    }
    let mut path = Vec::with_capacity(b - a + 2);
    for x in &samples[a..=b] {
        let mut center = XY::ZERO;
        let (mut lo, mut hi, mut weight) = (f64::INFINITY, f64::NEG_INFINITY, 0.);
        for &p in &solid {
            let q = x.head + x.face * p;
            let d = level - q.z;
            if d > 0. {
                center += d * q.truncate();
                weight += d;
                lo = lo.min(q.y);
                hi = hi.max(q.y)
            }
        }
        if weight <= 0. {
            return Err("empty immersion sample".into());
        }
        center /= weight;
        path.push([
            x.t,
            center.x,
            center.y,
            ((hi - lo) * 0.5).clamp(0.002, 0.054),
            x.depth,
        ]);
    }
    let mut start = samples[a].t;
    if a > 0 {
        let left = &samples[a - 1];
        start = left.t - left.depth * (start - left.t) / (samples[a].depth - left.depth);
        if start < samples[a].t {
            let shift = (samples[a].head - left.head) * ((start - samples[a].t) / DT);
            path.insert(
                0,
                [start, path[0][1] + shift.x, path[0][2] + shift.y, 0., 0.],
            );
        }
    }
    let (prev, next) = (
        &samples[peak.saturating_sub(1)],
        &samples[(peak + 1).min(samples.len() - 1)],
    );
    let velocity = (next.head - prev.head) / (next.t - prev.t);
    event["kind"] = json!(kind);
    event["onset"] = json!(start);
    event["depth"] = json!(samples[peak].depth);
    event["clipped"] = json!(clipped);
    event["training_ok"] = json!(exclusions.is_empty());
    event["exclusions"] = json!(exclusions);
    event["path"] = json!(path);
    event["velocity"] = json!(velocity.to_array());
    Ok(event)
}
#[derive(Clone, Copy)]
struct Grain {
    birth: f64,
    start: XY,
    speed: XY,
    vz: f64,
    radius: f64,
    spin: f64,
}
impl Grain {
    fn points(&self, t: f64) -> [V; 4] {
        let age = (t - self.birth).clamp(0., 2. * self.vz / 9.81);
        let (sin, cos) = (self.spin * age).sin_cos();
        let c = self.start + age * self.speed;
        [
            [1., 0., 0.],
            [-0.8, 0.6, 0.],
            [-0.6, -0.72, 0.2],
            [0., 0., 1.],
        ]
        .map(|[x, y, z]| {
            let h = if t < self.birth {
                -0.05
            } else {
                self.radius * (x * sin + z * cos) + self.vz * age - 4.905 * age * age
            };
            V::new(
                c.x + self.radius * (x * cos - z * sin),
                -c.y - y * self.radius,
                h,
            )
        })
    }
}
pub struct Response {
    pub times: [f64; 32],
    pub strip: [[V; 4]; 32],
    grains: Vec<Grain>,
}
impl Response {
    pub fn count(&self) -> usize {
        self.grains.len()
    }
    pub fn grains(&self, t: f64) -> Vec<V> {
        self.grains.iter().flat_map(|g| g.points(t)).collect()
    }
    pub fn mark(&self, t: f64) -> Vec<V> {
        let last = self.times.partition_point(|&k| k <= t).saturating_sub(1);
        (0..32).flat_map(|i| self.strip[i.min(last)]).collect()
    }
}
fn interp(x: &[[f64; 5]], t: f64) -> V {
    let i = x.partition_point(|row| row[0] < t);
    let v = |i: usize| V::new(x[i][1], x[i][2], x[i][3]);
    if i == 0 {
        return v(0);
    }
    if i == x.len() {
        return v(i - 1);
    }
    v(i - 1).lerp(v(i), (t - x[i - 1][0]) / (x[i][0] - x[i - 1][0]))
}
pub fn response(event: &Value) -> Result<Response> {
    let kind = text(&event["kind"])?;
    let brush = kind == "brush";
    let sand = kind == "sand-splash";
    if !matches!(kind, "brush" | "divot" | "sand-splash") || event["ground"] == "mat" && !brush {
        return Err("invalid surface response".into());
    }
    let path: Vec<[f64; 5]> =
        serde_json::from_value(event["path"].clone()).map_err(|e| e.to_string())?;
    if path.is_empty()
        || path.iter().flatten().any(|v| !v.is_finite())
        || path.windows(2).any(|p| p[0][0] >= p[1][0])
    {
        return Err("invalid ground-contact path".into());
    }
    let velocity = point(&event["velocity"])?;
    let speed = velocity.truncate().length();
    let heading = if speed > 1e-8 {
        velocity.truncate() / speed
    } else {
        XY::X
    };
    let across = heading.perp();
    let mut rng = Rng::new(event["seed"].as_u64().ok_or("missing contact seed")?);
    let center = path
        .iter()
        .min_by(|a, b| a[1].abs().total_cmp(&b[1].abs()))
        .unwrap();
    let local = path
        .iter()
        .filter(|p| {
            (-0.12..=0.20).contains(&heading.dot(XY::new(p[1] - center[1], p[2] - center[2])))
        })
        .copied()
        .collect::<Vec<_>>();
    let times: [f64; 32] =
        std::array::from_fn(|i| line(i, 32, local[0][0], local.last().unwrap()[0]));
    let scale = (value(&event["depth"])? / 0.020).sqrt().clamp(0.10, 1.);
    if !scale.is_finite() {
        return Err("invalid contact depth".into());
    }
    let mut profile = [[0.; 5]; 32];
    let strip = std::array::from_fn(|i| {
        let p = interp(&local, times[i]);
        let width = p.z * (PI * i as f64 / 31.).sin().powf(0.4) * uniform(&mut rng, 0.75, 1.05);
        profile[i] = [times[i], p.x, p.y, width, 0.];
        [-1., -0.82, 0.82, 1.].map(|k| {
            let xy = p.truncate() + width * k * across;
            let edge = if !brush && k.abs() == 1. {
                0.004 * scale
            } else {
                0.
            };
            V::new(xy.x, -xy.y, 0.0006 + edge)
        })
    });
    let n = if brush {
        0
    } else {
        ((if sand { 210. } else { 78. }) * scale) as usize
    };
    let impulse = (speed * 0.17 + (-velocity.z).max(0.) * 0.5).clamp(0.6, 9.) * scale;
    let draw = |r: &mut Rng, a: f64, b: f64| (0..n).map(|_| uniform(r, a, b)).collect::<Vec<_>>();
    let birth = draw(&mut rng, times[0], times[31]);
    let offset = draw(&mut rng, -1., 1.);
    let lateral = draw(&mut rng, -0.29, 0.29);
    let forward = draw(&mut rng, 0.28, 1.);
    let height = draw(&mut rng, 0.16, if sand { 0.64 } else { 0.43 });
    let radius = draw(&mut rng, 0.001, if sand { 0.0038 } else { 0.009 });
    let grains = (0..n)
        .map(|i| {
            let p = interp(&profile, birth[i]);
            Grain {
                birth: birth[i],
                start: p.truncate() + offset[i] * p.z * across,
                speed: impulse * (forward[i] * heading + lateral[i] * across),
                vz: height[i] * impulse,
                radius: radius[i] * (0.45 + 0.55 * scale),
                spin: uniform(&mut rng, -116., 116.),
            }
        })
        .collect();
    Ok(Response {
        times,
        strip,
        grains,
    })
}
pub(super) fn animated(
    s: &mut Layer,
    name: &str,
    material: &str,
    initial: &[V],
    faces: &[Vec<usize>],
    frames: &[(f64, Value)],
    pose: impl Fn(f64) -> Option<Vec<V>>,
) -> Result<()> {
    let counts = faces.iter().map(Vec::len).collect::<Vec<_>>();
    let indices = faces.iter().flatten().collect::<Vec<_>>();
    let double = name == "StrikeMark";
    let mut data=format!("uniform token subdivisionScheme = \"none\"\nuniform bool doubleSided = {double}\nint[] faceVertexCounts = {counts:?}\nint[] faceVertexIndices = {indices:?}\npoint3f[] points = [{}]\n",vertices(initial));
    let mut vis = String::new();
    let mut geometry = String::new();
    for (tick, sample) in frames {
        let sec = sample
            .get("seconds")
            .and_then(Value::as_f64)
            .unwrap_or(*tick / 240.);
        let p = pose(sec);
        writeln!(
            vis,
            "{tick}: \"{}\",",
            if p.is_some() {
                "inherited"
            } else {
                "invisible"
            }
        )
        .unwrap();
        if let Some(points) = p {
            writeln!(geometry, "{tick}: [{}],", vertices(&points)).unwrap();
        }
    }
    if !vis.is_empty() {
        writeln!(data, "token visibility.timeSamples = {{\n{vis}}}").unwrap();
    }
    if !geometry.is_empty() {
        writeln!(data, "point3f[] points.timeSamples = {{\n{geometry}}}").unwrap();
    }
    if name == "StrikeMark" && s.recess > 0. {
        data.push_str(&trs([0., 0., -s.recess], None, None));
    }
    s.shape("Mesh", name, material, &data);
    Ok(())
}
pub(super) fn emit(s: &mut Layer, event: &Value, frames: &[(f64, Value)]) -> Result<()> {
    if event["kind"] == "none" {
        return Ok(());
    }
    let effect = response(event)?;
    let color = match text(&event["kind"])? {
        "divot" => [0.085, 0.042, 0.011],
        "sand-splash" => [0.49, 0.35, 0.16],
        _ => [0.037, 0.116, 0.024],
    };
    s.paint("Cut", color, 0.94, 0.);
    let mut faces = grid(32, 4);
    for f in &mut faces {
        f.swap(1, 3)
    }
    let (first, last) = (effect.times[0], effect.times[31]);
    animated(
        s,
        "StrikeMark",
        "Cut",
        effect.strip.as_flattened(),
        &faces,
        frames,
        |t| (t > first && (effect.count() > 0 || t < last + 0.085)).then(|| effect.mark(t)),
    )?;
    if effect.count() > 0 {
        s.paint(
            "Ejecta",
            if event["kind"] == "sand-splash" {
                [0.80, 0.64, 0.39]
            } else {
                [0.13, 0.078, 0.022]
            },
            0.91,
            0.,
        );
        let faces = (0..effect.count())
            .flat_map(|i| {
                [[0, 1, 2], [0, 3, 1], [1, 3, 2], [0, 2, 3]]
                    .map(|tri| tri.map(|j| 4 * i + j).to_vec())
            })
            .collect::<Vec<_>>();
        animated(
            s,
            "Spray",
            "Ejecta",
            &effect.grains(first),
            &faces,
            frames,
            |t| (t > first && t < last + 1.3).then(|| effect.grains(t)),
        )?;
    }
    Ok(())
}

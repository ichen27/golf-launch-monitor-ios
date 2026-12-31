use super::*;
use std::f64::consts::TAU;
const SIZE: usize = 54;

fn shapes(n: usize, rng: &mut Rng) -> Vec<[V; SIZE]> {
    let mut shape = vec![[V::ZERO; SIZE]; n];
    let mut uniform = |a: f64, b: f64| a + (b - a) * rng.uniform();
    for (i, (height, width)) in [(-0.59, 0.57), (-0.12, 0.96), (0.39, 0.83), (0.53, 0.55)]
        .into_iter()
        .enumerate()
    {
        for vertices in &mut shape {
            for j in 0..9 {
                let a = TAU * j as f64 / 9. + uniform(-0.18, 0.18);
                vertices[i * 9 + j] = V::new(a.cos() * width, a.sin() * width, height);
            }
        }
        for vertices in &mut shape {
            for p in &mut vertices[i * 9..i * 9 + 9] {
                p.z += uniform(-0.14, 0.14);
            }
        }
    }
    for v in &mut shape {
        for i in 0..6 {
            let root = (v[i].truncate() * 0.86).extend(0.44);
            v[36 + i * 3] = root;
            v[37 + i * 3] = root + V::new(0.12, 0.035, 0.);
            v[38 + i * 3] =
                root + V::new(uniform(-0.2, 0.2), uniform(-0.3, 0.3), uniform(0.17, 0.53));
        }
    }
    for v in &mut shape {
        let scale = V::new(
            uniform(0.62, 1.11),
            uniform(0.69, 1.07),
            uniform(0.61, 1.03),
        );
        for p in v {
            *p *= scale;
            *p /= p.length().max(1.);
        }
    }
    shape
}
fn sides(base: usize) -> Vec<[usize; 3]> {
    let mut wall = vec![];
    for j in 0..9 {
        wall.push([base + j, base + (j + 1) % 9, base + (j + 1) % 9 + 9]);
    }
    for j in 0..9 {
        wall.push([base + j, base + (j + 1) % 9 + 9, base + j + 9]);
    }
    wall
}
fn parts(n: usize) -> [Vec<[usize; 3]>; 2] {
    let mut earth = vec![];
    let mut cap = vec![];
    for i in 0..n {
        let base = i * SIZE;
        for j in 1..8 {
            earth.push([base + j + 1, base + j, base]);
        }
        earth.extend(sides(base));
        earth.extend(sides(base + 9));
        cap.extend(sides(base + 18));
        for j in 1..8 {
            cap.push([base + 27, base + 27 + j, base + 28 + j]);
        }
        for j in 0..6 {
            let a = base + 36 + 3 * j;
            cap.push([a, a + 1, a + 2]);
        }
    }
    [earth, cap]
}
pub(super) fn emit(
    out: &mut String,
    field: &Cut,
    clumps: &Debris,
    impact: f64,
    fps: f64,
) -> Result<()> {
    let pieces = &clumps.pieces;
    let n = pieces.len();
    if n == 0 {
        return Err("empty fragment group".into());
    }
    let birth = pieces
        .iter()
        .map(|p| impact + p.birth * fps)
        .collect::<Vec<_>>();
    let mut ticks = birth.clone();
    let first = ticks.iter().copied().fold(impact, f64::min);
    for (mut t, end, step) in [
        (first - 0.125, impact + 5., 0.125),
        (impact + 5., impact + 20., 0.5),
        (impact + 20., impact + 120., 2.),
        (impact + 120., 592., 4.),
    ] {
        while t < end {
            ticks.push(t);
            t += step;
        }
    }
    ticks.push(592.);
    ticks.sort_by(f64::total_cmp);
    ticks.dedup();
    let times = ticks
        .iter()
        .map(|&t| (t - impact) / fps)
        .collect::<Vec<_>>();
    let centers = debris::Parameters::default().simulate(&times, pieces, |x, y| {
        field.remaining(x, y) + course::height(x, y)
    })?;
    let mut rng = Rng::new(140);
    let shapes = shapes(n, &mut rng);
    let spin = (0..n).map(|_| 6. + rng.uniform() * 10.).collect::<Vec<_>>();
    let [a, b] = parts(n);
    let initial = pieces
        .iter()
        .flat_map(|p| [p.xyz; SIZE])
        .collect::<Vec<_>>();
    let mut earth = Mesh::new("Earth", "Soil", &initial, &a, &[])?;
    let mut cap = Mesh::new("Caps", "Tip1", &initial, &b, &[])?;
    let mut dist = vec![0.; n];
    let mut points = Vec::with_capacity(n * SIZE);
    for (i, &tick) in ticks.iter().enumerate() {
        points.clear();
        for k in 0..n {
            let xyz = centers[i][k];
            dist[k] += xyz.distance(centers[i.saturating_sub(1)][k]);
            let rot = M::from_rotation_x(dist[k] * spin[k]);
            let r = pieces[k].radius * ((tick - birth[k]) / 0.1).clamp(0., 1.);
            points.extend(shapes[k].iter().map(|&p| xyz + r * (rot * p)));
        }
        earth.sample(tick, &points)?;
        cap.sample(tick, &points)?;
    }
    earth.emit(out)?;
    cap.emit(out)
}

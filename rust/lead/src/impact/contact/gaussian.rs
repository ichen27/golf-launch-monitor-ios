//! Empirical Bayes fit of five contact corrections. All outputs share a
//! Matérn 3/2 covariance with one length per continuous input and one for
//! the club-family vector. The observed cell count controls the noise.
use super::*;

#[derive(Deserialize)]
pub(super) struct Model {
    centers: Vec<Coords>,
    length: Coords,
    scale: Launch,
    weights: Vec<Launch>,
}

fn coordinates(r: &Row) -> Result<Coords> {
    kernel::Spec::new("contact_local")?.coordinates(r.shot.delivery, r.family)
}

impl Model {
    pub(super) fn predict(&self, r: &Row) -> Result<Launch> {
        if !(1..=kernel::MAX_CENTERS).contains(&self.centers.len())
            || self.weights.len() != self.centers.len()
            || self.length.iter().chain(&self.scale).any(|v| *v <= 0.)
        {
            return Err("invalid Gaussian contact model".into());
        }
        let x = coordinates(r)?;
        let x: Coords = from_fn(|i| x[i] / self.length[i]);
        let mut d = [0.; 5];
        for (c, w) in self.centers.iter().zip(&self.weights) {
            let r = (3. * distance2(&x, c)).sqrt();
            let k = (1. + r) * (-r).exp();
            for (o, b) in d.iter_mut().zip(w) {
                *o += k * b;
            }
        }
        Ok(from_fn(|i| d[i].clamp(-6., 6.).sinh() * self.scale[i]))
    }
}

#[derive(Clone, Default)]
struct Cell {
    x: Coords,
    z: Launch,
    count: f64,
}

fn summarize(x: &[Coords], z: &[Launch], cap: usize) -> Result<Vec<Cell>> {
    if x.len() <= cap {
        return Ok(x
            .iter()
            .zip(z)
            .map(|(&x, &z)| Cell { x, z, count: 1. })
            .collect());
    }
    let anchors = random::Rng::new(341).sample(x.len(), cap)?;
    let mut cells = vec![Cell::default(); cap];
    for (a, b) in x.iter().zip(z) {
        let i = anchors
            .iter()
            .enumerate()
            .map(|(index, &center)| (index, distance2(a, &x[center])))
            .min_by(|u, v| u.1.total_cmp(&v.1))
            .ok_or("empty dictionary")?
            .0;
        let cell = &mut cells[i];
        cell.count += 1.;
        for (s, t) in cell.x.iter_mut().chain(&mut cell.z).zip(a.iter().chain(b)) {
            *s += t;
        }
    }
    cells.retain(|c| c.count > 0.);
    for c in &mut cells {
        for v in c.x.iter_mut().chain(&mut c.z) {
            *v /= c.count;
        }
    }
    Ok(cells)
}

type Params = [f64; 9];
const PRIOR: Params = [0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, 0.5, -0.7];
struct Evaluation {
    loss: f64,
    gradient: Params,
    alpha: Vec<Launch>,
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

// From Lᵀ K⁻¹ = L⁻¹, each row above the diagonal is a weighted sum of
// later rows. The same recurrence gives the diagonal after symmetry.
fn inverse(l: &Matrix) -> Matrix {
    let n = l.len();
    let mut k = vec![vec![0.; n]; n];
    for i in (0..n).rev() {
        let (top, tail) = k.split_at_mut(i + 1);
        let row = &mut top[i];
        let mut diag = 1. / l[i][i];
        for (src, r) in tail.iter().zip(&l[i + 1..]) {
            let f = r[i] / l[i][i];
            for (v, y) in row[i + 1..].iter_mut().zip(&src[i + 1..]) {
                *v -= f * y;
            }
        }
        for ((col, src), r) in row[i + 1..].iter().zip(tail).zip(&l[i + 1..]) {
            src[i] = *col;
            diag -= r[i] * col;
        }
        row[i] = diag / l[i][i];
    }
    k
}

fn likelihood(logs: Params, cells: &[Cell]) -> Result<Evaluation> {
    let scales = logs.map(|v| (-2. * v).exp());
    let noise = (2. * logs[8]).exp();
    let mut alpha: Vec<_> = cells.iter().map(|c| c.z).collect();
    let mut k = Vec::new();
    let mut derivatives = Vec::new();
    for (i, a) in cells.iter().enumerate() {
        let mut row = Vec::with_capacity(i + 1);
        for b in &cells[..i] {
            let mut d: [f64; 8] = from_fn(|j| scales[j] * (a.x[j] - b.x[j]).powi(2));
            d[7] = scales[7] * distance2(&a.x[7..], &b.x[7..]);
            let r = (3. * d.iter().sum::<f64>()).sqrt();
            let e = (-r).exp();
            row.push((1. + r) * e);
            derivatives.push(d.map(|v| 3. * e * v));
        }
        row.push(1. + noise / a.count + 1e-7);
        k.push(row);
    }
    kernel::factor(&mut k, &mut alpha)?;
    let inv = inverse(&k);
    let mut gradient = from_fn(|i| 2. * (logs[i] - PRIOR[i]));
    let mut loss = dot(&gradient, &gradient) / 4.;
    let mut d = derivatives.into_iter();
    for (i, c) in cells.iter().enumerate() {
        loss += 0.5 * dot(&alpha[i], &c.z) + 5. * k[i][i].ln();
        let slope = |j: usize| 5. * inv[i][j] - dot(&alpha[i], &alpha[j]);
        gradient[8] += noise / c.count * slope(i);
        for j in 0..i {
            let s = slope(j);
            for (out, t) in gradient.iter_mut().zip(d.next().unwrap()) {
                *out += s * t;
            }
        }
    }
    Ok(Evaluation {
        loss,
        gradient,
        alpha,
    })
}

// Projected limited-memory quasi-Newton descent with the study's box,
// ten curvature pairs, bounded backtracking and analytic derivatives.
fn bound(j: usize, x: f64) -> f64 {
    if j == 8 {
        x.clamp(-3., 1.)
    } else {
        x.clamp(-1.5, 3.5)
    }
}

fn optimize(cells: &[Cell]) -> Result<(Params, Vec<Launch>)> {
    let mut x = PRIOR;
    let mut eval = likelihood(x, cells)?;
    let mut history: Vec<(Params, Params, f64)> = Vec::new();
    for _ in 0..70 {
        let g = eval.gradient;
        let projected: Params = from_fn(|i| bound(i, x[i] - g[i]) - x[i]);
        if projected.iter().all(|p| p.abs() < 1e-5) {
            return Ok((x, eval.alpha));
        }
        // Active bound coordinates must not feed an infeasible gradient
        // back into the free variables through the inverse Hessian.
        let mut q: Params = from_fn(|i| if projected[i] == 0. { 0. } else { g[i] });
        let mut coeff = Vec::new();
        for (s, y, rho) in history.iter().rev() {
            let a = rho * dot(s, &q);
            q = from_fn(|i| q[i] - a * y[i]);
            coeff.push(a);
        }
        if let Some((s, y, _)) = history.last() {
            let h = dot(s, y) / dot(y, y);
            q = q.map(|v| v * h);
        }
        for ((s, y, rho), a) in history.iter().zip(coeff.into_iter().rev()) {
            let b = rho * dot(y, &q);
            q = from_fn(|i| q[i] + (a - b) * s[i]);
        }
        let mut step: Params = from_fn(|i| {
            if projected[i] == 0. {
                0.
            } else {
                bound(i, x[i] - q[i]) - x[i]
            }
        });
        if dot(&step, &g) >= 0. {
            step = projected;
        }
        let (next, updated) = loop {
            let next = from_fn(|i| x[i] + step[i]);
            let trial = likelihood(next, cells)?;
            if trial.loss <= eval.loss + 1e-4 * dot(&g, &step) {
                break (next, trial);
            }
            step = step.map(|v| v * 0.5);
            if step.iter().all(|v| v.abs() < 1e-13) {
                return Err("Gaussian fit search failed".into());
            }
        };
        if eval.loss - updated.loss < 1e7 * f64::EPSILON * eval.loss.abs().max(1.) {
            return Ok((next, updated.alpha));
        }
        let y: Params = from_fn(|i| updated.gradient[i] - g[i]);
        let curvature = dot(&step, &y);
        if curvature > 1e-15 {
            if history.len() == 10 {
                history.remove(0);
            }
            history.push((step, y, 1. / curvature));
        }
        x = next;
        eval = updated;
    }
    Err("Gaussian contact fit failed to converge".into())
}

pub(super) fn fit(rows: &[Row], y: &[Launch]) -> Result<Value> {
    if y.iter().flatten().any(|v| !v.is_finite()) {
        return Err("Gaussian fit requires complete launch labels".into());
    }
    let coords: Vec<_> = rows.iter().map(coordinates).collect::<Result<_>>()?;
    let scale: Launch = from_fn(|j| median(y.iter().map(|v| v[j].abs())).max(1e-5));
    let z: Vec<_> = y
        .iter()
        .map(|v| from_fn(|j| (v[j] / scale[j]).asinh()))
        .collect();
    let cells = summarize(&coords, &z, kernel::MAX_CENTERS)?;
    let (logs, weights) = optimize(&cells)?;
    let length: Coords = from_fn(|j| logs[j.min(7)].exp());
    let centers: Vec<Coords> = cells
        .iter()
        .map(|c| from_fn(|j| c.x[j] / length[j]))
        .collect();
    Ok(
        json!({"name":"impulse_gp","length":length,"scale":scale,"centers":centers,"weights":weights,"noise":logs[8].exp()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn analytic_gradient_matches_central_differences() {
        let mut rnd = random::Rng::new(71);
        let points: Vec<_> = (0..12)
            .map(|_| Cell {
                x: from_fn(|_| rnd.normal()),
                z: from_fn(|_| rnd.normal()),
                count: 1. + rnd.index(3) as f64,
            })
            .collect();
        let logs = from_fn(|_| rnd.normal() * 0.3);
        let analytic = likelihood(logs, &points).unwrap();
        for j in 0..9 {
            let loss = |step: f64| {
                let mut p = logs;
                p[j] += step;
                likelihood(p, &points).unwrap().loss
            };
            let slope = (loss(1e-6) - loss(-1e-6)) / 2e-6;
            assert!((slope - analytic.gradient[j]).abs() < 1e-5);
        }
    }
    #[test]
    fn compression_preserves_all_weighted_means() {
        let mut rng = random::Rng::new(11);
        let x: Vec<Coords> = (0..530).map(|_| from_fn(|_| rng.normal())).collect();
        let y: Vec<Launch> = (0..530).map(|_| from_fn(|_| rng.normal())).collect();
        let cells = summarize(&x, &y, 17).unwrap();
        assert!(cells.len() <= 17);
        assert_eq!(cells.iter().map(|c| c.count).sum::<f64>(), 530.);
        for j in 0..17 {
            let compressed = cells
                .iter()
                .map(|c| c.count * if j < 12 { c.x[j] } else { c.z[j - 12] })
                .sum::<f64>();
            let actual = if j < 12 {
                x.iter().map(|a| a[j]).sum::<f64>()
            } else {
                y.iter().map(|b| b[j - 12]).sum::<f64>()
            };
            assert!((compressed - actual).abs() < 1e-10);
        }
    }
}

//! Bounded kernel ridge fit for the velocity and spin impulse residuals.
//! Each prediction is a fixed-order reduction, independent of batch size.
use super::{Block, Delivery, Kernel, Launch};

type Coordinates = [f64; 12];
const MAX_CENTERS: usize = 384;

struct Spec {
    smooth: bool,
    iterations: usize,
}

impl Spec {
    fn new(name: &str) -> Result<Self, String> {
        let iterations = match name {
            "contact_local" | "contact_smooth" => 1,
            "contact_robust" | "contact_gear" => 4,
            _ => return Err("unknown contact kernel".into()),
        };
        Ok(Self {
            smooth: name == "contact_smooth",
            iterations,
        })
    }

    fn coordinates(&self, delivery: Delivery, family: usize) -> Result<Coordinates, String> {
        if family >= 5 || !delivery.iter().all(|v| v.is_finite()) {
            return Err("invalid contact family or delivery".into());
        }
        let [speed, attack, path, face, loft, toe, high] = delivery;
        let mut v = [0.; 12];
        v[..7].copy_from_slice(&[
            (speed - 75.) / 25.,
            attack / if self.smooth { 9. } else { 8. },
            (face - path) / if self.smooth { 20. } else { 10. },
            (loft - attack) / if self.smooth { 40. } else { 24. },
            toe / 20.,
            high / 15.,
            (loft - 25.) / 18.,
        ]);
        v[7 + family] = if self.smooth { 0.65 } else { 1. };
        Ok(v)
    }

    fn weight(&self, a: &Coordinates, b: &Coordinates) -> f64 {
        let sq: f64 = a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum();
        if self.smooth {
            (-sq / 2.).exp()
        } else {
            (-sq.sqrt() / 4.).exp()
        }
    }
}

// The archived dictionary uses default_rng(42).choice(..., replace=False).
// Initial PCG64 state and stream are fixed for that seed. Keep the 32-bit
// draw order and rejection step so the same sorted centers are retained.
struct Sampler {
    state: u128,
    spare: Option<u32>,
}

impl Sampler {
    fn new() -> Self {
        Self {
            state: 274674114334540486603088602300644985544,
            spare: None,
        }
    }

    fn draw(&mut self) -> u32 {
        if let Some(high) = self.spare.take() {
            return high;
        }
        self.state = self
            .state
            .wrapping_mul(47026247687942121848144207491837523525)
            .wrapping_add(332724090758049132448979897138935081983);
        let bits = ((self.state >> 64) as u64 ^ self.state as u64)
            .rotate_right((self.state >> 122) as u32);
        self.spare = Some((bits >> 32) as u32);
        bits as u32
    }

    fn below(&mut self, n: u32) -> usize {
        if n == 1 {
            return 0;
        }
        let cutoff = n.wrapping_neg() % n;
        loop {
            let p = self.draw() as u64 * n as u64;
            if p as u32 >= cutoff {
                return (p >> 32) as usize;
            }
        }
    }

    fn sample(&mut self, n: usize, count: usize) -> Result<Vec<usize>, String> {
        if count > n || n > u32::MAX as usize {
            return Err("unsupported contact dictionary size".into());
        }
        if n > 10_000 && count > n / 50 {
            // The large, high-sampling-fraction path shuffles only the tail.
            let mut indices: Vec<_> = (0..n).collect();
            for i in (n - count..n).rev() {
                indices.swap(i, self.below((i + 1) as u32));
            }
            return Ok(indices.split_off(n - count));
        }
        let mut out = Vec::with_capacity(count);
        for i in n - count..n {
            let j = self.below((i + 1) as u32);
            out.push(if out.contains(&j) { i } else { j });
        }
        for i in (1..count).rev() {
            out.swap(i, self.below((i + 1) as u32));
        }
        Ok(out)
    }
}

fn dictionary(mut x: Vec<Coordinates>) -> Result<Vec<Coordinates>, String> {
    // Features are finite. Partial ordering makes positive and negative
    // zero equivalent when removing duplicates.
    x.sort_by(|a, b| a.partial_cmp(b).expect("finite contact features"));
    x.dedup();
    if x.len() > MAX_CENTERS {
        let indices = Sampler::new().sample(x.len(), MAX_CENTERS)?;
        return Ok(indices.into_iter().map(|i| x[i]).collect());
    }
    Ok(x)
}

// Solve L Lᵀ C = B in place, using only the lower triangle of the
// regularized normal matrix. One factorization serves all output columns.
pub(super) fn solve<const N: usize>(
    mut a: Vec<Vec<f64>>,
    rhs: &mut [[f64; N]],
) -> Result<(), String> {
    for i in 0..a.len() {
        for j in 0..=i {
            let mut v = a[i][j];
            for (left, right) in a[i][..j].iter().zip(&a[j]) {
                v -= left * right;
            }
            if i == j {
                if !v.is_finite() || v <= 0. {
                    return Err("contact kernel is not positive definite".into());
                }
                a[i][i] = v.sqrt();
            } else {
                a[i][j] = v / a[j][j];
            }
        }
        let mut row = rhs[i];
        for (c, value) in row.iter_mut().enumerate() {
            for (j, row) in rhs[..i].iter().enumerate() {
                *value -= a[i][j] * row[c];
            }
            *value /= a[i][i];
        }
        rhs[i] = row;
    }
    for i in (0..a.len()).rev() {
        let mut row = rhs[i];
        for (c, value) in row.iter_mut().enumerate() {
            for j in i + 1..a.len() {
                *value -= a[j][i] * rhs[j][c];
            }
            *value /= a[i][i];
            if !value.is_finite() {
                return Err("nonfinite contact fit".into());
            }
        }
        rhs[i] = row;
    }
    Ok(())
}

fn reweight<const N: usize>(errors: &[[f64; N]], weights: &mut [f64]) {
    let scale: [f64; N] = std::array::from_fn(|j| {
        let mut column: Vec<_> = errors.iter().map(|row| row[j].abs()).collect();
        column.sort_unstable_by(f64::total_cmp);
        let n = column.len();
        let median = (column[(n - 1) / 2] + column[n / 2]) * 0.5;
        2. * median.max(1e-6)
    });
    for (row, w) in errors.iter().zip(weights) {
        let squared: f64 = row.iter().zip(scale).map(|(e, s)| (e / s).powi(2)).sum();
        *w = 1. / (1. + squared / N as f64).sqrt();
    }
}

fn block<const N: usize>(
    spec: &Spec,
    coords: &[Coordinates],
    labels: &[Launch],
    start: usize,
) -> Result<Block, String> {
    let rows: Vec<_> = coords
        .iter()
        .zip(labels)
        .filter_map(|(x, label)| {
            let y: [f64; N] = std::array::from_fn(|i| label[start + i]);
            y.iter().all(|v| v.is_finite()).then_some((x, y))
        })
        .collect();
    if rows.is_empty() {
        return Err("missing contact labels".into());
    }
    let centers = dictionary(rows.iter().map(|(x, _)| **x).collect())?;
    let n = centers.len();
    let factor = if spec.smooth { 0.3 } else { 0.03 };
    let mut penalty = Vec::with_capacity(n);
    for (i, center) in centers.iter().enumerate() {
        let mut row: Vec<_> = centers[..=i]
            .iter()
            .map(|other| factor * spec.weight(center, other))
            .collect();
        row[i] += 1e-8;
        penalty.push(row);
    }
    let mut weights = vec![1.; rows.len()];
    let mut k = vec![0.; n];
    let mut coef = vec![[0.; N]; n];
    for iteration in 0..spec.iterations {
        let mut lhs = penalty.clone();
        coef.fill([0.; N]);
        // Stream rows so memory stays O(samples + centers²).
        for ((x, y), w) in rows.iter().zip(&weights) {
            for (v, center) in k.iter_mut().zip(&centers) {
                *v = spec.weight(x, center);
            }
            for (i, row) in lhs.iter_mut().enumerate() {
                let wk = k[i] * w;
                for (v, kj) in row.iter_mut().zip(&k) {
                    *v += wk * kj;
                }
                for (v, target) in coef[i].iter_mut().zip(y) {
                    *v += wk * target;
                }
            }
        }
        solve(lhs, &mut coef)?;
        if iteration + 1 < spec.iterations {
            let errors: Vec<_> = rows
                .iter()
                .map(|(x, y)| {
                    let mut pred = [0.; N];
                    for (center, c) in centers.iter().zip(&coef) {
                        let w = spec.weight(x, center);
                        for (p, v) in pred.iter_mut().zip(c) {
                            *p += w * v;
                        }
                    }
                    std::array::from_fn::<_, N, _>(|i| pred[i] - y[i])
                })
                .collect();
            reweight(&errors, &mut weights);
        }
    }
    Ok(Block {
        centers,
        coef: coef.into_iter().map(Vec::from).collect(),
    })
}

pub(super) fn fit(
    name: &str,
    rows: &[(Delivery, usize)],
    labels: &[Launch],
) -> Result<Kernel, String> {
    if rows.len() != labels.len() {
        return Err("contact row and target lengths differ".into());
    }
    let spec = Spec::new(name)?;
    let coords: Vec<_> = rows
        .iter()
        .map(|&(delivery, family)| spec.coordinates(delivery, family))
        .collect::<Result<_, _>>()?;
    Ok(Kernel {
        name: name.into(),
        heads: [
            block::<3>(&spec, &coords, labels, 0)?,
            block::<2>(&spec, &coords, labels, 3)?,
        ],
    })
}

pub(super) fn predict(
    kernel: &Kernel,
    delivery: Delivery,
    family: usize,
) -> Result<Launch, String> {
    let spec = Spec::new(&kernel.name)?;
    let x = spec.coordinates(delivery, family)?;
    let mut delta = [0.; 5];
    let (velocity, spin) = delta.split_at_mut(3);
    for (block, output) in kernel.heads.iter().zip([velocity, spin]) {
        if !(1..=MAX_CENTERS).contains(&block.centers.len())
            || block.centers.len() != block.coef.len()
        {
            return Err("invalid contact dictionary length".into());
        }
        for (center, coef) in block.centers.iter().zip(&block.coef) {
            if coef.len() != output.len() {
                return Err("invalid contact coefficient width".into());
            }
            let w = spec.weight(center, &x);
            for (v, c) in output.iter_mut().zip(coef) {
                *v += c * w;
            }
        }
    }
    if delta.iter().any(|v| !v.is_finite()) {
        return Err("nonfinite contact prediction".into());
    }
    Ok(delta)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOT: Delivery = [75., 0., 0., 0., 25., 0., 0.];

    #[test]
    fn sample_matches_seeded_reference_and_caps_after_deduplication() {
        assert_eq!(Sampler::new().draw(), 383329928);
        assert_eq!(Sampler::new().sample(10, 5).unwrap(), [5, 3, 7, 0, 4]);
        let mut points: Vec<_> = (0..400).map(|i| [i as f64; 12]).collect();
        let chosen = dictionary(points.clone()).unwrap();
        assert_eq!(chosen.len(), MAX_CENTERS);
        points.reverse();
        points.push(points[0]);
        assert_eq!(dictionary(points).unwrap(), chosen);
        let mut tail = Sampler::new().sample(12_000, MAX_CENTERS).unwrap();
        tail.sort_unstable();
        tail.dedup();
        assert_eq!(tail.len(), MAX_CENTERS);
        assert!(tail.iter().all(|&i| i < 12_000));
    }

    #[test]
    fn analytic_single_center_fits_cover_both_kernels_and_five_families() {
        for (name, ridge, cross) in [
            ("contact_smooth", 0.3, (-0.65_f64.powi(2)).exp()),
            ("contact_local", 0.03, (-2_f64.sqrt() / 4.).exp()),
        ] {
            for family in 0..5 {
                let targets = [[1., -2., 3., 4., 0.], [3., 4., 1., -2., 2.]];
                let model = fit(name, &[(SHOT, family); 2], &targets).unwrap();
                let same = predict(&model, SHOT, family).unwrap();
                let other = predict(&model, SHOT, (family + 1) % 5).unwrap();
                for j in 0..5 {
                    let expected = (targets[0][j] + targets[1][j]) / (2. + ridge + 1e-8);
                    assert!((same[j] - expected).abs() < 1e-12);
                    assert!((other[j] - expected * cross).abs() < 1e-12);
                }
            }
        }
    }

    #[test]
    fn masked_labels_and_input_guards() {
        let nan = f64::NAN;
        let rows = [(SHOT, 1), (SHOT, 4)];
        let labels = [[1., 2., 3., nan, 0.], [nan, 0., 0., -1., -2.]];
        let mut model = fit("contact_local", &rows, &labels).unwrap();
        assert_eq!(model.heads[0].centers.len(), 1);
        assert_eq!(model.heads[1].centers.len(), 1);
        assert_eq!(model.heads[0].centers[0][8], 1.);
        assert_eq!(model.heads[1].centers[0][11], 1.);
        assert!(fit("contact_local", &rows[..1], &labels[..1]).is_err());
        assert!(fit("contact_smooth", &rows, &labels[..1]).is_err());
        assert!(fit("unknown", &rows, &labels).is_err());
        assert!(predict(&model, SHOT, 5).is_err());
        assert!(predict(&model, [nan; 7], 0).is_err());
        model.heads[1].coef[0].pop();
        assert!(predict(&model, SHOT, 0).is_err());
    }

    #[test]
    fn robust_fit_reduces_outlier_influence_and_is_order_independent_at_inference() {
        let rows = vec![(SHOT, 3); 9];
        let mut targets = vec![[0.; 5]; 9];
        targets[8] = [10.; 5];
        let plain = fit("contact_local", &rows, &targets).unwrap();
        let reference = predict(&plain, SHOT, 3).unwrap();
        for name in ["contact_robust", "contact_gear"] {
            let model = fit(name, &rows, &targets).unwrap();
            let estimate = predict(&model, SHOT, 3).unwrap();
            assert!(estimate[0] < reference[0] * 0.1);
            let _ = predict(&model, SHOT, 4).unwrap();
            assert_eq!(estimate, predict(&model, SHOT, 3).unwrap());
        }
    }

    #[test]
    fn two_center_solution_matches_kernel_normal_equations() {
        let mut shifted = SHOT;
        shifted[0] += 25.;
        let model = fit(
            "contact_local",
            &[(SHOT, 3), (shifted, 3)],
            &[[1.; 5], [-1.; 5]],
        )
        .unwrap();
        let eigen = 1. - (-0.25_f64).exp();
        let expected = eigen * eigen / (eigen * eigen + 0.03 * eigen + 1e-8);
        let first = predict(&model, SHOT, 3).unwrap();
        let second = predict(&model, shifted, 3).unwrap();
        assert!((first[0] - expected).abs() < 1e-12);
        assert!((second[4] + expected).abs() < 1e-12);
        assert_eq!(first, predict(&model, SHOT, 3).unwrap());
    }
}

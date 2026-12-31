use super::{DMat3, MID, P, V};

pub(super) const HALF: usize = 28;
pub(super) const SIDE: usize = 2 * HALF + 1;
pub(super) struct Spot {
    pub velocity: P,
    pub pixel: P,
    pub radius: f64,
    pub focal: f64,
    pub exposure: f64,
    pub readout: f64,
}

fn blur(mut image: Vec<V>) -> Vec<V> {
    let mut kernel = [0.; 7];
    for (k, w) in kernel.iter_mut().enumerate() {
        *w = (-0.5 * ((k as f64 - 3.) / 1.25).powi(2)).exp();
    }
    let sum = kernel.iter().sum::<f64>();
    kernel.iter_mut().for_each(|v| *v /= sum);
    let mirror = |i: usize| {
        let d = i.abs_diff(3);
        if d < SIDE {
            d
        } else {
            2 * SIDE - 2 - d
        }
    };
    let mut tmp = vec![V::ZERO; image.len()];
    // Transpose after each separable convolution. Reflect without repeating
    // the endpoint, matching the original seven-tap optical blur.
    for _ in 0..2 {
        for y in 0..SIDE {
            for x in 0..SIDE {
                tmp[x * SIDE + y] = kernel
                    .iter()
                    .enumerate()
                    .map(|(k, &w)| image[y * SIDE + mirror(x + k)] * w)
                    .sum();
            }
        }
        std::mem::swap(&mut image, &mut tmp);
    }
    image
}

fn solve(rows: &[V], target: &[f64], weight: &[f64], prior: V, offset: V) -> V {
    let mut lhs = DMat3::from_diagonal(prior);
    let mut rhs = prior * offset;
    for ((&row, &y), &w) in rows.iter().zip(target).zip(weight) {
        let weighted = row * w;
        lhs += DMat3::from_cols(weighted * row.x, weighted * row.y, weighted * row.z);
        rhs += weighted * y;
    }
    lhs.inverse() * rhs
}

impl Spot {
    /// Integrate the projected disc across each row's shutter interval,
    /// accounting for off-axis perspective and a two-axis shading gradient.
    pub(super) fn locate(&self, gray: &[u8], background: &[u8]) -> Option<(P, f64)> {
        let ray = (self.pixel - MID) / self.focal;
        let dot = |p: P, q: P| p.dot(q) - p.dot(ray) * q.dot(ray) / (1. + ray.length_squared());
        let speed2 = dot(self.velocity, self.velocity);
        if speed2 < 1e-6 {
            return None;
        }
        let model = |params: V| {
            let mut basis = Vec::with_capacity(gray.len());
            for i in 0..gray.len() {
                let p =
                    P::new((i % SIDE) as f64, (i / SIDE) as f64) - HALF as f64 - params.truncate();
                let c = p - self.velocity * (p.y * self.readout / 1080.);
                let t = dot(c, self.velocity) / speed2;
                let d2 = (dot(c, c) - t * t * speed2).max(0.);
                let half = (((self.radius * params.z).powi(2) - d2).max(0.) / speed2).sqrt();
                let left = (t - half).max(-self.exposure * 0.5);
                let right = (t + half).min(self.exposure * 0.5);
                let cover = ((right - left) / self.exposure).clamp(0., 1.);
                let gradient = (c - self.velocity * ((left + right) * 0.5)) / self.radius;
                basis.push(cover * V::new(1., gradient.x, gradient.y));
            }
            blur(basis)
        };
        let mut params = V::Z;
        let mut weights = vec![1.; gray.len()];
        let mut contrast = 0.;
        let mut noise = 0.;
        for _ in 0..8 {
            let m = model(params);
            let mut target = m
                .iter()
                .enumerate()
                .map(|(i, v)| gray[i] as f64 + (v.x - 1.) * background[i] as f64)
                .collect::<Vec<_>>();
            let color = solve(&m, &target, &weights, V::new(0.01, 4., 4.), V::ZERO)
                .clamp(V::new(15., -70., -70.), V::new(260., 70., 70.));
            let mut count = 0.;
            contrast = 0.;
            noise = 0.;
            for (i, v) in m.iter().enumerate() {
                let value = v.dot(color);
                target[i] = value - target[i];
                weights[i] = 1. / (1. + (target[i] / 20.).powi(2)).sqrt();
                if v.x > 0.15 {
                    count += 1.;
                    contrast += (value - background[i] as f64 * v.x).powi(2);
                    noise += target[i].powi(2);
                }
            }
            if count == 0. {
                return None;
            }
            contrast = (contrast / count).sqrt();
            noise = (noise / count).sqrt();
            let mut jac = vec![V::ZERO; gray.len()];
            for (i, h) in [0.3, 0.3, 0.025].into_iter().enumerate() {
                let mut changed = params;
                changed[i] += h;
                for (j, new) in model(changed).into_iter().enumerate() {
                    let delta = (new - m[j]) / h;
                    jac[j][i] = delta.dot(color) - background[j] as f64 * delta.x;
                }
            }
            let step = solve(
                &jac,
                &target,
                &weights,
                V::new(300., 300., 1e5),
                params - V::Z,
            );
            let limit = V::new(2., 2., 0.1);
            params = (params - step.clamp(-limit, limit))
                .clamp(V::new(-10., -10., 0.75), V::new(10., 10., 1.25));
            if step.length() < 0.015 {
                break;
            }
        }
        if params.z <= 0.8 || params.z >= 1.2 || contrast < 14. || contrast <= 1.6 * noise {
            return None;
        }
        let weight = (contrast / 45.).min(1.)
            * (contrast / (4. * noise).max(1.)).min(1.)
            * (1.2 - 4. * (params.z - 1.).abs()).min(1.);
        Some((params.truncate(), weight))
    }
}

#[test]
fn integrated_disc_on_bright_and_dark_backgrounds() {
    let spot = Spot {
        velocity: P::new(7100., -9500.),
        pixel: MID,
        radius: 9.,
        focal: 1300.,
        exposure: 0.001,
        readout: 0.,
    };
    let shift = P::new(1.8, -1.4);
    let mask = blur(
        (0..SIDE * SIDE)
            .map(|k| {
                let p = P::new((k % SIDE) as f64, (k / SIDE) as f64) - HALF as f64 - shift;
                let hits = (0..100)
                    .filter(|&i| {
                        (p - spot.velocity * ((i as f64 / 99. - 0.5) * spot.exposure)).length()
                            < spot.radius
                    })
                    .count();
                V::splat(hits as f64 / 100.)
            })
            .collect(),
    );
    for (base, ball) in [(30u8, 210.), (220u8, 70.)] {
        let bg = vec![base; mask.len()];
        let frame = mask
            .iter()
            .map(|v| (base as f64 * (1. - v.x) + ball * v.x).round_ties_even() as u8)
            .collect::<Vec<_>>();
        let (point, weight) = spot.locate(&frame, &bg).unwrap();
        assert!(point.abs_diff_eq(shift, 0.25) && weight > 0.);
        assert!(spot.locate(&bg, &bg).is_none());
    }
}

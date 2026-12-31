//! Closed, signed distance fields on a shared 1 mm grid.
use super::*;
use std::collections::VecDeque;

pub(super) struct Grid {
    pub origin: V,
    pub shape: [usize; 3],
    pub stride: [usize; 3],
    pub n: usize,
}
impl Grid {
    fn new(hands: &[Hand; 2]) -> Result<Self> {
        let all = hands.iter().flatten().flatten().flatten().copied();
        let origin = all.clone().fold(V::splat(f64::INFINITY), V::min).floor() - 6.;
        let high = all.fold(V::splat(f64::NEG_INFINITY), V::max);
        let shape = (high - origin + 6.).ceil().to_array().map(|v| v as usize);
        if shape.iter().any(|&v| !(12..=256).contains(&v)) {
            return Err("unexpected grip dimensions".into());
        }
        Ok(Self {
            origin,
            shape,
            stride: [shape[1] * shape[2], shape[2], 1],
            n: shape.iter().product(),
        })
    }
    pub fn index(&self, [x, y, z]: [usize; 3]) -> usize {
        x * self.stride[0] + y * self.stride[1] + z
    }
    fn fill(&self, hand: &Hand) -> Vec<u8> {
        let mut solid = vec![0u8; self.n];
        for sweep in hand {
            for rings in sweep.windows(2) {
                let [a, b] = [rings[0], rings[1]].map(|ring| ring.map(|p| p - self.origin));
                let planes = hull(&a, &b);
                let pts = a.iter().chain(&b).copied();
                let lo = pts
                    .clone()
                    .fold(V::splat(f64::INFINITY), V::min)
                    .ceil()
                    .to_array()
                    .map(|v| v as usize);
                let hi = pts
                    .fold(V::splat(f64::NEG_INFINITY), V::max)
                    .floor()
                    .to_array()
                    .map(|v| v as usize);
                // Intersect each (x,y) scan line with all supporting planes.
                for x in lo[0]..=hi[0] {
                    for y in lo[1]..=hi[1] {
                        let (mut low, mut high) = (lo[2] as f64, hi[2] as f64);
                        for &(normal, d) in &planes {
                            let rhs = d + 1e-7 - normal.x * x as f64 - normal.y * y as f64;
                            if normal.z > 1e-13 {
                                high = high.min(rhs / normal.z);
                            } else if normal.z < -1e-13 {
                                low = low.max(rhs / normal.z);
                            } else if rhs < 0. {
                                high = -1.;
                            }
                            if low > high {
                                break;
                            }
                        }
                        if low.ceil() <= high.floor() {
                            solid[self.index([x, y, low.ceil() as usize])
                                ..=self.index([x, y, high.floor() as usize])]
                                .fill(1);
                        }
                    }
                }
            }
        }
        // Flood the exterior. Any unreachable background voxel is a hole.
        let mut todo = VecDeque::from([0]);
        solid[0] = 2;
        while let Some(i) = todo.pop_front() {
            for (&dim, &step) in self.shape.iter().zip(&self.stride) {
                let k = (i / step) % dim;
                let mut visit = |j: usize| {
                    if solid[j] == 0 {
                        solid[j] = 2;
                        todo.push_back(j)
                    }
                };
                if k > 0 {
                    visit(i - step);
                }
                if k + 1 < dim {
                    visit(i + step);
                }
            }
        }
        solid
    }
    fn lines(&self, field: &mut [f32], axis: usize, mut filter: impl FnMut(&[f32], &mut [f32])) {
        let n = self.shape[axis];
        let step = self.stride[axis];
        let mut line = vec![0.; n];
        let mut result = vec![0.; n];
        for start in (0..self.n).step_by(step * n) {
            for offset in 0..step {
                let base = start + offset;
                for (i, v) in line.iter_mut().enumerate() {
                    *v = field[base + i * step];
                }
                filter(&line, &mut result);
                for (i, &v) in result.iter().enumerate() {
                    field[base + i * step] = v;
                }
            }
        }
    }
    fn distance(&self, solid: &[u8], inside: bool) -> Vec<f32> {
        let mut field = solid
            .iter()
            .map(|&v| if (v == 2) == inside { 0. } else { 1_000_000. })
            .collect::<Vec<_>>();
        for axis in 0..3 {
            self.lines(&mut field, axis, edt);
        }
        field
    }
    fn field(&self, hand: &Hand) -> Vec<f32> {
        let solid = self.fill(hand);
        let mut field = self.distance(&solid, true);
        let outer = self.distance(&solid, false);
        for (a, b) in field.iter_mut().zip(outer) {
            let d = a.sqrt() - b.sqrt();
            *a = d - 0.5 * d.signum();
        }
        let mut weights = (-5..=5)
            .map(|i| (-0.5 * (i as f64 / 1.35).powi(2)).exp())
            .collect::<Vec<_>>();
        let sum = weights.iter().sum::<f64>();
        for w in &mut weights {
            *w /= sum;
        }
        for axis in 0..3 {
            self.lines(&mut field, axis, |input, out| {
                for (i, value) in out.iter_mut().enumerate() {
                    *value = weights
                        .iter()
                        .enumerate()
                        .map(|(k, w)| {
                            let p = i + k;
                            let j = if p < 5 {
                                4 - p
                            } else if p >= input.len() + 5 {
                                2 * input.len() + 4 - p
                            } else {
                                p - 5
                            };
                            input[j] as f64 * w
                        })
                        .sum::<f64>() as f32;
                }
            });
        }
        field
    }
}

// Each hull face is a ring cap or includes an edge of one ring and a
// vertex from the other. Test only those triples against both convex rings.
fn hull(a: &Ring, b: &Ring) -> Vec<(V, f64)> {
    let mut planes = vec![];
    let mut plane = |p: V, q: V, r: V| {
        let Some(mut normal) = (q - p).cross(r - p).try_normalize() else {
            return;
        };
        let mut d = normal.dot(p);
        let mut pos = false;
        let mut neg = false;
        for &v in a.iter().chain(b) {
            let value = normal.dot(v) - d;
            if value > 1e-9 {
                pos = true;
            } else if value < -1e-9 {
                neg = true;
            }
            if pos && neg {
                return;
            }
        }
        if pos {
            normal = -normal;
            d = -d;
        }
        planes.push((normal, d));
    };
    for (u, v) in [(a, b), (b, a)] {
        plane(u[0], u[1], u[2]);
        for i in 0..SIDES {
            for &p in v {
                plane(u[i], u[(i + 1) % SIDES], p);
            }
        }
    }
    planes
}

// One-dimensional lower envelope of parabolas, applied on all three axes.
fn edt(values: &[f32], out: &mut [f32]) {
    let mut sites = [0usize; 256];
    let mut edges = [f64::NEG_INFINITY; 257];
    let mut n = 0;
    for q in 1..values.len() {
        let mut crossing;
        loop {
            let p = sites[n];
            crossing =
                ((values[q] - values[p]) as f64 + (q * q - p * p) as f64) / (2. * (q - p) as f64);
            if crossing > edges[n] {
                break;
            }
            n -= 1;
        }
        n += 1;
        sites[n] = q;
        edges[n] = crossing;
    }
    edges[n + 1] = f64::INFINITY;
    let mut k = 0;
    for (i, v) in out.iter_mut().enumerate() {
        while edges[k + 1] < i as f64 {
            k += 1;
        }
        *v = (i.abs_diff(sites[k]).pow(2) as f32) + values[sites[k]];
    }
}
fn bevel(a: f32, b: f32, width: f32) -> f32 {
    a.min(b) - 0.25 / width * (width - (a - b).abs()).max(0.).powi(2)
}
pub(super) fn surfaces(hands: &[Hand; 2]) -> Result<[Surface; 2]> {
    let grid = Grid::new(hands)?;
    let mut lead = grid.field(&hands[0]);
    let mut trail = grid.field(&hands[1]);
    for i in 0..grid.n {
        let [x, y, z] = from_fn(|k| grid.origin[k] + ((i / grid.stride[k]) % grid.shape[k]) as f64);
        let radius = x.hypot(y) as f32;
        let support = 1.25 * ((20. - radius) / 4.).clamp(0., 1.);
        let a = lead[i] + support;
        let b = trail[i] + support;
        let cover = ((-y - 12.) / 8.).clamp(0., 1.) * ((8. - z) / 12.).clamp(0., 1.);
        let ratio = (0.50 + 0.23 * cover) as f32;
        let split = ratio * a - (1. - ratio) * b;
        lead[i] = bevel(bevel(a, split - 0.13, 0.86), radius - 14.405, 0.56);
        trail[i] = bevel(bevel(b, -split - 0.13, 0.86), radius - 14.405, 0.56);
    }
    Ok([
        surface::triangulate(&grid, &lead)?,
        surface::triangulate(&grid, &trail)?,
    ])
}

#[test]
fn squared_distance_matches_direct_search() {
    let values = [16., 9., 4., 9., 0., 10., 1., 12., 10., 0.];
    let mut out = [0.; 10];
    edt(&values, &mut out);
    for (i, &v) in out.iter().enumerate() {
        let expected = values
            .iter()
            .enumerate()
            .map(|(j, a)| *a + i.abs_diff(j).pow(2) as f32)
            .fold(f32::INFINITY, f32::min);
        assert_eq!(v, expected);
    }
}

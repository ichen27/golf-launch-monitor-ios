//! The clearance review uses one deterministic, linearly scrambled,
//! eight-dimensional Sobol net (Joe–Kuo direction numbers, 30-bit digits).
use crate::impact::contact::random::Rng;
use std::array::from_fn;
fn columns(poly: u32, initial: &[u32]) -> [u32; 12] {
    let s = initial.len();
    let mut bits = [0; 12];
    for i in 0..12 {
        bits[i] = if s == 0 {
            1 << (29 - i)
        } else if i < s {
            initial[i] << (29 - i)
        } else {
            let mut x = bits[i - s] ^ (bits[i - s] >> s);
            for j in 1..s {
                if (poly >> (s - j)) & 1 != 0 {
                    x ^= bits[i - j];
                }
            }
            x
        };
    }
    bits
}
fn net() -> Vec<[f64; 8]> {
    let mut rng = Rng::new(18);
    let mut bit = || rng.draw() >> 31;
    let mut point: [u32; 8] = from_fn(|_| (0..30).fold(0, |a, i| a | (bit() << i)));
    let data: [(u32, &[u32]); 8] = [
        (1, &[]),
        (3, &[1]),
        (7, &[1, 3]),
        (11, &[1, 3, 1]),
        (13, &[1, 1, 1]),
        (19, &[1, 1, 3, 3]),
        (25, &[1, 3, 5, 13]),
        (37, &[1, 1, 5, 5, 17]),
    ];
    let directions = data.map(|(poly, m)| {
        let mut rows = [0_u32; 30];
        for (i, row) in rows.iter_mut().enumerate() {
            for j in 0..30 {
                let v = bit();
                if j == i || j < i && v == 1 {
                    *row |= 1 << (29 - j);
                }
            }
        }
        columns(poly, m).map(|word| {
            rows.iter().fold(0, |result, &x| {
                (result << 1) | ((x & word).count_ones() & 1)
            })
        })
    });
    (0_u32..4096)
        .map(|i| {
            if i > 0 {
                for (v, d) in point.iter_mut().zip(&directions) {
                    *v ^= d[i.trailing_zeros() as usize];
                }
            }
            point.map(|v| f64::from(v) / (1_u32 << 29) as f64 - 1.)
        })
        .collect()
}
pub(super) fn offsets(detail: bool, second: bool) -> Vec<[f64; 8]> {
    let mut rows = net();
    for (i, d) in rows.iter_mut().enumerate() {
        if i == 0 {
            d.fill(0.);
        } else if i < 160 {
            d[..6].fill(0.);
        } else if i < 320 {
            d[..5].fill(0.);
        } else if i < 480 {
            d[..3].fill(0.);
        }
        if detail {
            if i < 480 {
                d[6] *= 0.35;
                d[7] *= 0.35;
            } else if i < 960 {
                d[3..].fill(0.);
                d[..3].iter_mut().for_each(|v| *v *= 0.42);
            } else if i < 1680 {
                d.iter_mut().for_each(|v| *v *= 0.35);
            }
        }
        for (j, x) in d.iter_mut().enumerate() {
            *x *= [0.060, 0.060, 0.060, 0.130, 0.130, 0.088, 0.44, 0.44][j];
            if second {
                *x *= [0.64, 0.64, 0.64, 0.60, 0.60, 0.85, 0.75, 0.75][j];
            }
        }
    }
    rows
}

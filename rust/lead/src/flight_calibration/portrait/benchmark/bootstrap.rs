//! Paired nonparametric interval from the archived PCG64 stream. Draw gains
//! and then losses conditional on the remaining observations.
use crate::impact::contact::random::Rng;

pub(crate) fn binomial(rng: &mut Rng, n: usize, p: f64) -> usize {
    if n == 0 || p <= 0. {
        return 0;
    }
    let r = if p > 0.5 { 1. - p } else { p };
    let x = if n as f64 * r <= 30. {
        inversion(rng, n, r)
    } else {
        btpe(rng, n, r)
    };
    if p > 0.5 {
        n - x
    } else {
        x
    }
}

fn inversion(rng: &mut Rng, n: usize, p: f64) -> usize {
    let q = 1. - p;
    let n = n as f64;
    let bound = n.min(n * p + 10. * (n * p * q + 1.).sqrt()) as usize;
    loop {
        let mut u = rng.uniform();
        let mut prob = (n * q.ln()).exp();
        for i in 0..=bound {
            if u <= prob {
                return i;
            }
            u -= prob;
            prob *= (n - i as f64) * p / ((i + 1) as f64 * q);
        }
    }
}

// Kachitvichyanukul and Schmeiser's BTPE sampler. Use the binomial
// recurrence for the exact probability ratio outside the central triangle.
fn btpe(rng: &mut Rng, n: usize, p: f64) -> usize {
    let q = 1. - p;
    let var = n as f64 * p * q;
    let mode = (n + 1) as f64 * p;
    let m = mode.floor();
    let center = m + 0.5;
    let triangle = (2.195 * var.sqrt() - 4.6 * q).floor() + 0.5;
    let left = center - triangle;
    let right = center + triangle;
    let c = 0.134 + 20.5 / (15.3 + m);
    let rate = |x: f64| x * (1. + 0.5 * x);
    let a = rate((mode - left) / (mode - left * p));
    let b = rate((right - mode) / (right * q));
    let body = triangle * (1. + 2. * c);
    let left_edge = body + c / a;
    let total = left_edge + c / b;
    loop {
        let u = rng.uniform() * total;
        let mut v = rng.uniform();
        if u <= triangle {
            return (center - triangle * v + u).floor() as usize;
        }
        let x = if u <= body {
            let x = left + (u - triangle) / c;
            v = v * c + 1. - (m - x + 0.5).abs() / triangle;
            if v > 1. {
                continue;
            }
            x
        } else if u <= left_edge {
            let x = left + v.ln() / a;
            v *= (u - body) * a;
            x
        } else {
            let x = right - v.ln() / b;
            v *= (u - left_edge) * b;
            x
        };
        if x < 0. || x >= (n + 1) as f64 {
            continue;
        }
        let y = x.floor() as usize;
        let mode = m as usize;
        let mut ratio = 1.;
        for i in (mode.min(y) + 1)..=mode.max(y) {
            let step = (n + 1 - i) as f64 * p / (i as f64 * q);
            if y > mode {
                ratio *= step
            } else {
                ratio /= step
            }
            if ratio < v {
                break;
            }
        }
        if v <= ratio {
            return y;
        }
    }
}

pub(crate) fn paired_interval(gains: usize, losses: usize, n: usize) -> [f64; 2] {
    assert!(n > 0 && gains + losses <= n);
    let mut rng = Rng::new(193);
    let pg = gains as f64 / n as f64;
    let pl = if gains == n {
        0.
    } else {
        (losses as f64 / n as f64 / (1. - pg)).min(1.)
    };
    let mut samples = Vec::with_capacity(10000);
    for _ in 0..10000 {
        let g = binomial(&mut rng, n, pg);
        let l = binomial(&mut rng, n - g, pl);
        samples.push((g as f64 - l as f64) / n as f64);
    }
    samples.sort_by(f64::total_cmp);
    [0.025_f64, 0.975].map(|p| {
        let i = p * 9999.;
        let a = samples[i.floor() as usize];
        let b = samples[i.ceil() as usize];
        a + (b - a) * i.fract()
    })
}

#[test]
fn published_intervals() {
    assert_eq!(paired_interval(0, 0, 7), [0., 0.]);
    assert_eq!(paired_interval(1, 0, 1), [1., 1.]);
    assert_eq!(paired_interval(0, 1, 1), [-1., -1.]);
    assert_eq!(paired_interval(121, 48, 800), [0.06, 0.1225]);
}

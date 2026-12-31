//! A planar homography per placement absorbs pose and scale. Only the
//! dimensionless radial coefficient transfers across frames.
use super::{Dots, CENTER, COLS, HEIGHT, ROWS, WIDTH};
use glam::DVec2;
use serde::Serialize;
use serde_json::{json, Value};

fn board(i: usize) -> DVec2 {
    let x = (i % COLS) as f64 - 4.;
    let y = (i / COLS) as f64 - 3.;
    DVec2::new(x, y) / 4.
}

pub(super) fn distort(q: DVec2, k: f64) -> DVec2 {
    q * (1. + k * q.length_squared())
}

fn ideal(observed: DVec2, k: f64) -> Result<DVec2, String> {
    // Invert p = q (1 + k |q|²) only on its increasing branch.
    let a = k * observed.length_squared();
    let mut s = 1.;
    for _ in 0..8 {
        let b = a * s * s;
        if 1. + 3. * b < 0.1 {
            return Err("grid outside radial model".into());
        }
        s -= (s * (1. + b) - 1.) / (1. + 3. * b);
    }
    let q = observed * s;
    if distort(q, k).distance(observed) > 1e-8 {
        return Err("unstable radial inversion".into());
    }
    Ok(q)
}

fn solve(mut a: [[f64; 9]; 8]) -> Result<[f64; 8], String> {
    for i in 0..8 {
        let mut pivot = i;
        for j in i + 1..8 {
            if a[j][i].abs() > a[pivot][i].abs() {
                pivot = j;
            }
        }
        a.swap(i, pivot);
        let p = a[i][i];
        if p.abs() < 1e-10 {
            return Err("degenerate grid".into());
        }
        let row = a[i].map(|v| v / p);
        a[i] = row;
        for (j, r) in a.iter_mut().enumerate() {
            if j != i {
                let scale = r[i];
                for (v, coefficient) in r.iter_mut().zip(row) {
                    *v -= scale * coefficient;
                }
            }
        }
    }
    Ok(a.map(|r| r[8]))
}

fn errors(dots: &Dots, f: f64, k: f64) -> Result<Vec<f64>, String> {
    // A checkerboard split leaves 32 pose anchors and 31 unseen dots.
    let mut a = [[0.; 9]; 8];
    for i in (0..dots.len()).step_by(2) {
        let [x, y] = board(i).to_array();
        let [u, v] = ideal((dots[i] - CENTER) / f, k)?.to_array();
        for row in [
            [x, y, 1., 0., 0., 0., -x * u, -y * u, u],
            [0., 0., 0., x, y, 1., -x * v, -y * v, v],
        ] {
            for (r, &weight) in a.iter_mut().zip(&row) {
                for (entry, t) in r.iter_mut().zip(row) {
                    *entry += weight * t;
                }
            }
        }
    }
    let h = solve(a)?;
    (1..dots.len())
        .step_by(2)
        .map(|i| {
            let [x, y] = board(i).to_array();
            let z = h[6] * x + h[7] * y + 1.;
            if z < 0.25 {
                return Err("target is too oblique".into());
            }
            let q = DVec2::new(h[0] * x + h[1] * y + h[2], h[3] * x + h[4] * y + h[5]) / z;
            Ok((CENTER + distort(q, k) * f).distance(dots[i]))
        })
        .collect()
}

fn check_coverage(views: &[Dots]) -> Result<(), String> {
    let mut seen = [false; 5];
    for dots in views {
        let c = dots[ROWS * COLS / 2];
        let span = dots[COLS - 1].distance(dots[0]);
        if span < 240. {
            return Err(
                "move the target closer, need at least 240 px between outer column centers".into(),
            );
        }
        if (c.x - CENTER.x).abs() < 0.15 * WIDTH as f64
            && (c.y - CENTER.y).abs() < 0.15 * HEIGHT as f64
        {
            seen[4] = true;
        } else {
            let corner = usize::from(c.x > CENTER.x) + 2 * usize::from(c.y > CENTER.y);
            let p = dots[[0, COLS - 1, ROWS * COLS - COLS, ROWS * COLS - 1][corner]];
            if (p.x - CENTER.x).abs() > 0.35 * WIDTH as f64
                && (p.y - CENTER.y).abs() > 0.32 * HEIGHT as f64
            {
                seen[corner] = true;
            }
        }
    }
    if let Some(i) = seen.iter().position(|b| !*b) {
        let region = [
            "top left",
            "top right",
            "bottom left",
            "bottom right",
            "center",
        ][i];
        return Err(format!("need a complete grid nearer the {region}"));
    }
    Ok(())
}

fn rms(e: &[f64]) -> f64 {
    (e.iter().map(|v| v * v).sum::<f64>() / e.len() as f64).sqrt()
}

#[derive(Serialize)]
struct Summary {
    baseline_rms_px: f64,
    rms_px: f64,
    p95_px: f64,
    max_px: f64,
    points: usize,
    views: Vec<Value>,
}

fn summary(views: &[Dots], f: f64, k: f64) -> Result<Summary, String> {
    let mut before = vec![];
    let mut after = vec![];
    let mut rows = vec![];
    for dots in views {
        let raw = errors(dots, f, 0.)?;
        let corrected = errors(dots, f, k)?;
        rows.push(json!({
            "center_px":dots[ROWS*COLS/2].to_array(),
            "baseline_rms_px":rms(&raw),"rms_px":rms(&corrected),
            "span_x_px":dots[COLS-1].distance(dots[0]),
            "span_y_px":dots[(ROWS-1)*COLS].distance(dots[0]),
        }));
        before.extend(raw);
        after.extend(corrected);
    }
    after.sort_by(f64::total_cmp);
    Ok(Summary {
        baseline_rms_px: rms(&before),
        rms_px: rms(&after),
        p95_px: after[(after.len() * 95).div_ceil(100) - 1],
        max_px: after[after.len() - 1],
        points: after.len(),
        views: rows,
    })
}

pub(super) fn evaluate(fit: &[Dots], holdout: &[Dots], f: f64) -> Result<Value, String> {
    check_coverage(fit).map_err(|e| format!("fit: {e}"))?;
    check_coverage(holdout).map_err(|e| format!("holdout: {e}"))?;
    // The search sees no holdout residuals. Refit a pose from anchors
    // independently at each coefficient and for each image.
    let mut k: f64 = 0.;
    let mut score = f64::INFINITY;
    for (range, step) in [(60, 0.002), (10, 0.0002), (10, 0.00002)] {
        let center = k;
        for i in -range..=range {
            let candidate = center + f64::from(i) * step;
            if candidate.abs() > 0.12 {
                continue;
            }
            let mut sum = 0.;
            for dots in fit {
                sum += errors(dots, f, candidate)?
                    .iter()
                    .map(|v| v * v)
                    .sum::<f64>();
            }
            if sum < score {
                score = sum;
                k = candidate;
            }
        }
    }
    let train = summary(fit, f, k)?;
    let check = summary(holdout, f, k)?;
    let mut rejected = vec![];
    if k.abs() >= 0.119 {
        rejected.push("coefficient at search boundary");
    }
    if check.baseline_rms_px - check.rms_px < 0.03 || check.rms_px > 0.95 * check.baseline_rms_px {
        rejected.push("insufficient improvement on independent views");
    }
    if train.p95_px > 2. || check.p95_px > 2. || check.rms_px > 1.25 || check.max_px > 4. {
        rejected.push("large residuals");
    }
    if check
        .views
        .iter()
        .any(|v| v["rms_px"].as_f64().unwrap() > v["baseline_rms_px"].as_f64().unwrap() + 0.15)
    {
        rejected.push("at least one region got worse");
    }
    Ok(
        json!({"fit":train,"holdout":check,"k1":k,"accepted":rejected.is_empty(),"rejected":rejected}),
    )
}

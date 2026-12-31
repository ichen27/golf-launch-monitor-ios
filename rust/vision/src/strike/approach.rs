//! Eight dimensionless image-plane features. Neutral fallback is required for
//! absent or unsupported leading-edge tracks.
use super::*;
fn line(x: &[f64], y: &[f64]) -> (f64, f64) {
    let n = x.len() as f64;
    let a = x.iter().sum::<f64>() / n;
    let b = y.iter().sum::<f64>() / n;
    let xx = x.iter().map(|&u| (u - a).powi(2)).sum::<f64>();
    let xy = x
        .iter()
        .zip(y)
        .map(|(&u, &v)| (u - a) * (v - b))
        .sum::<f64>();
    let slope = xy / xx.max(1e-15);
    (slope, b - slope * a)
}
pub fn features(p: &Value) -> [f64; 8] {
    let Ok([u, v, d]) = serde_json::from_value::<[f64; 3]>(p["rest"].clone()) else {
        return [0.; 8];
    };
    let Ok(points) = serde_json::from_value::<Vec<[f64; 4]>>(p["clubPoints"].clone()) else {
        return [0.; 8];
    };
    let n = points.len();
    if !(3..=5).contains(&n) || !(10.0..=84.).contains(&d) || points.iter().any(|q| q[3] <= 0.) {
        return [0.; 8];
    }
    let scale = 0.04267 / d;
    let mut x = Vec::new();
    let mut y = Vec::new();
    let mut width = Vec::new();
    let mut t = Vec::new();
    let last = points[n - 1];
    for q in &points {
        x.push((q[0] - u) * scale + 0.021335);
        y.push((q[1] - v) * scale);
        width.push(q[3] * scale);
        t.push(q[2] - last[2] + (q[1] - last[1]) * (0.003 / 540.))
    }
    for i in 1..n {
        let dt = t[i] - t[i - 1];
        if x[i] <= x[i - 1] || dt <= 0.002 || dt >= 0.014 {
            return [0.; 8];
        }
    }
    let span = x[n - 1] - x[0];
    let speed = span / -t[0];
    if span < 0.08 || speed <= 4. || speed >= 85. {
        return [0.; 8];
    }
    let z = t.iter().map(|v| v * speed).collect::<Vec<_>>();
    let square = z.iter().map(|v| v * v).collect::<Vec<_>>();
    let (m, c) = line(&z, &square);
    let bend = square
        .iter()
        .zip(&z)
        .map(|(v, u)| v - (m * u + c))
        .collect::<Vec<_>>();
    let (ax, _) = line(&bend, &x);
    let (ay, _) = line(&bend, &y);
    let (growth, span) = line(&x, &width);
    let corrected = x
        .iter()
        .zip(y)
        .map(|(u, v)| v + 0.3 * u * u)
        .collect::<Vec<_>>();
    let (slope, offset) = line(&x, &corrected);
    [
        ax / 0.07,
        (ay + 0.30) / 0.09,
        growth / 0.05,
        (span - 0.09) / 0.01,
        ((479.5 - u) * scale - 0.40) / 0.08,
        (speed - 36.) / 14.,
        slope / 0.12,
        offset / 0.025,
    ]
    .map(|a| a.clamp(-3., 3.))
}
#[test]
fn tracked_curve_tolerates_one_gap_and_abstains_on_invalid_data() {
    let pts = [-0.5, -0.35, -0.2, -0.05].map(|x| {
        let y = -0.3 * x * x + 0.06 * x + 0.0125;
        [
            319.5 + 400. * (x - 0.021335),
            269.5 + 400. * y,
            100. + x / 36. - 400. * y * (0.003 / 540.),
            400. * (0.095 + 0.025 * x),
        ]
    });
    let mut q = json!({"rest":[319.5,269.5,400.*0.04267],"clubPoints":pts});
    for _ in 0..2 {
        for (got, want) in features(&q)
            .into_iter()
            .zip([0., 0., 0.5, 0.5, 0., 0., 0.5, 0.5])
        {
            assert!((got - want).abs() < 1e-6)
        }
        q["clubPoints"].as_array_mut().unwrap().remove(1);
    }
    assert_eq!(features(&q), [0.; 8]);
    for (i, v) in [850., f64::NAN, 200., 0.].into_iter().enumerate() {
        q["clubPoints"] = json!(pts);
        q["clubPoints"][0][i] = json!(v);
        assert_eq!(features(&q), [0.; 8])
    }
}

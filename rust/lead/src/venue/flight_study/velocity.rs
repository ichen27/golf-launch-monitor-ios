//! A bounded offline correction to the frozen Swift velocity. This never
//! upgrades a tentative result or changes the observed track.
use super::{json, list, number, point, string, Result, Value, V};
const VERSION: &str = "flight-velocity-v2";
const FIELDS: [&str; 14] = [
    "forward",
    "right",
    "up",
    "speed_squared_times_duration",
    "span_s",
    "inliers",
    "rms_px",
    "transverse_noise_mps",
    "forward_depth",
    "lateral_depth",
    "up_depth",
    "drag_forward_depth",
    "drag_lateral_depth",
    "drag_up_depth",
];
const N: usize = FIELDS.len();

fn features(sensor: &Value, output: &Value) -> Result<Option<[f64; N]>> {
    match string(&output["result"])? {
        "noFit" => return Ok(None),
        "resolved" | "tentative" => {}
        _ => return Err("unknown native fit state".into()),
    }
    let v = point(&output["velocity"])?;
    let pts = list(&output["points"])?;
    let n = pts.len();
    let times = pts
        .iter()
        .map(|p| number(&p[0]))
        .collect::<Result<Vec<_>>>()?;
    let ray = point(&sensor["rest"])?;
    let focal = number(&sensor["focal"])?;
    let rms = number(&output["rms"])?;
    if n < 4
        || output["count"] != n
        || times.windows(2).any(|v| v[1] <= v[0])
        || ray.z <= 0.
        || focal <= 0.
        || rms < 0.
    {
        return Err("invalid native track".into());
    }
    let span = times[n - 1] - times[0];
    let duration = times[n - 1] - number(&output["impact"])?;
    let drag = v.length_squared() * duration;
    let noise = rms.max(0.65) * ray.z / (focal * span * (n as f64).sqrt());
    let up = point(&sensor["up"])?;
    let fwd = point(&sensor["forward"])?;
    let [x, y, z] = [fwd, up.cross(fwd), up].map(|dir| dir.dot(ray.normalize()));
    let x = [
        v.x,
        v.y,
        v.z,
        drag,
        span,
        n as f64,
        rms,
        noise,
        x,
        y,
        z,
        drag * x,
        drag * y,
        drag * z,
    ];
    if duration <= 0. || x.iter().any(|v| !v.is_finite()) {
        return Err("invalid velocity features".into());
    }
    Ok(Some(x))
}

fn bounded(change: V, v: V) -> V {
    let limit = (0.05 * v.length()).min(1.25);
    change * (limit / change.length().max(1e-12)).min(1.)
}

pub fn fit<'a>(
    items: impl IntoIterator<Item = (&'a Value, &'a Value, &'a Value)>,
) -> Result<Value> {
    let mut rows = Vec::new();
    for (sensor, out, target) in items {
        if let Some(x) = features(sensor, out)? {
            let v = V::from_slice(&x);
            rows.push((x, bounded(point(target)? - v, v)));
        }
    }
    let n = rows.len();
    if n < 20 {
        return Err("need at least 20 native training fits".into());
    }
    let center: [f64; N] =
        std::array::from_fn(|i| rows.iter().map(|(x, _)| x[i]).sum::<f64>() / n as f64);
    let scale: [f64; N] = std::array::from_fn(|i| {
        let s = (rows
            .iter()
            .map(|(x, _)| (x[i] - center[i]).powi(2))
            .sum::<f64>()
            / n as f64)
            .sqrt();
        if s < 1e-8 {
            1.
        } else {
            s
        }
    });
    let bias = rows.iter().map(|(_, v)| *v).sum::<V>() / n as f64;
    let alpha = 0.1 * n as f64;
    let mut gram = vec![vec![0.; N]; N];
    let mut weights = [[0.; 3]; N];
    for (i, g) in gram.iter_mut().enumerate() {
        g[i] = alpha;
    }
    for (x, y) in rows {
        let z: [f64; N] = std::array::from_fn(|i| (x[i] - center[i]) / scale[i]);
        for (i, &value) in z.iter().enumerate() {
            for (g, &w) in gram[i].iter_mut().zip(&z) {
                *g += value * w;
            }
            for (rhs, d) in weights[i].iter_mut().zip((y - bias).to_array()) {
                *rhs += d * value;
            }
        }
    }
    crate::impact::kernel::solve(gram, &mut weights)?;
    Ok(
        json!({"version":VERSION,"features":FIELDS,"fits":n,"alpha":alpha,
        "center":center,"scale":scale,"bias":bias.to_array(),"weights":weights}),
    )
}

pub fn predict(model: &Value, sensor: &Value, output: &Value) -> Result<Option<V>> {
    let Some(x) = features(sensor, output)? else {
        return Ok(None);
    };
    if model["version"] != VERSION || model["features"] != json!(FIELDS) {
        return Err("incompatible velocity model".into());
    }
    let center: [f64; N] = serde_json::from_value(model["center"].clone())?;
    let scale: [f64; N] = serde_json::from_value(model["scale"].clone())?;
    let weights: [[f64; 3]; N] = serde_json::from_value(model["weights"].clone())?;
    let mut delta = point(&model["bias"])?;
    for i in 0..N {
        if scale[i] <= 0. {
            return Err("invalid velocity scale".into());
        }
        delta += (x[i] - center[i]) / scale[i] * V::from_array(weights[i]);
    }
    if !delta.is_finite() {
        return Err("invalid velocity correction".into());
    }
    let v = V::from_slice(&x);
    Ok(Some(v + bounded(delta, v)))
}

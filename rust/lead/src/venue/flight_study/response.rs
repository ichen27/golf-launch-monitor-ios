//! Display-referred response of a fixed, unrotated sensor crop. Derive the
//! spread, flicker and grain once at address and freeze for the whole movie.
use super::{
    json, list, number, read, recorded::median, string, write, BTreeSet, Command, Path, Result,
    Value, P, V,
};
use crate::venue::media::Frame;
use std::f64::consts::PI;

pub(crate) mod apply;
pub use apply::{apply_response, fit_response};

fn region(image: &Frame, center: P) -> Result<Vec<V>> {
    let [w, h] = image.size();
    if w < 96
        || h < 96
        || w.checked_mul(h) != Some(image.pixels.len())
        || !center.is_finite()
        || center.min_element() < 48.
        || center.x > w as f64 - 48.
        || center.y > h as f64 - 48.
    {
        return Err("need an RGB frame with the ball at least 48 pixels from every edge".into());
    }
    let x = center.x.round_ties_even() as usize;
    let y = center.y.round_ties_even() as usize;
    let r = 112.min(x).min(y).min(w - x).min(h - y);
    let mut pixels = Vec::with_capacity(4 * r * r);
    for row in y - r..y + r {
        pixels.extend(
            image.pixels[row * w + x - r..row * w + x + r]
                .iter()
                .map(|p| V::from_array(p.map(f64::from))),
        );
    }
    Ok(pixels)
}
fn luma(v: V) -> f64 {
    let c = v.as_vec3();
    f64::from(c.x * 0.2126 + c.y * 0.7152 + c.z * 0.0722)
}
fn side(len: usize) -> usize {
    len.isqrt()
}

/// Median radius and the 20–80% edge width over visible, high-contrast
/// radial profiles. Preserve the original single-precision sample coordinates.
fn edge(y: &[f64]) -> Result<(f64, f64)> {
    let size = side(y.len());
    let center = (size / 2) as f64;
    let mut radii = Vec::new();
    let mut widths = Vec::new();
    for i in 0..48 {
        let angle = i as f64 * PI / 24.;
        let d = P::new(angle.cos(), angle.sin());
        let ray: [f64; 128] = std::array::from_fn(|n| {
            let p = (d * (n as f64 * 0.25) + center).as_vec2().as_dvec2();
            let idx = p.y as usize * size + p.x as usize;
            let mix = |a: usize| y[a] + (y[a + 1] - y[a]) * p.x.fract();
            mix(idx) + (mix(idx + size) - mix(idx)) * p.y.fract()
        });
        let bright = median(&mut ray[..13].to_vec());
        let dark = median(&mut ray[100..].to_vec());
        let contrast = bright - dark;
        if contrast <= 14. {
            continue;
        }
        let fraction = ray.map(|v| (v - dark) / contrast);
        let crossing = |threshold: f64| {
            let k = fraction
                .iter()
                .position(|&v| v < threshold)
                .unwrap_or(0)
                .max(1);
            let step = (fraction[k - 1] - fraction[k]).max(1e-6);
            0.25 * ((k - 1) as f64 + ((fraction[k - 1] - threshold) / step).clamp(0., 1.))
        };
        let [hi, mid, lo] = [0.8, 0.5, 0.2].map(crossing);
        if hi >= 2. && mid >= 4. && lo <= 24. && lo > hi {
            radii.push(mid);
            widths.push(lo - hi);
        }
    }
    if radii.len() < 16 {
        return Err("need a clearly visible stationary white ball at native scale".into());
    }
    Ok((median(&mut radii), median(&mut widths)))
}
fn med_color(pixels: &[V]) -> [f64; 3] {
    std::array::from_fn(|i| median(&mut pixels.iter().map(|c| c[i]).collect::<Vec<_>>()))
}
fn appearance(crop: &[V]) -> Result<Value> {
    let size = side(crop.len());
    let levels = crop.iter().copied().map(luma).collect::<Vec<_>>();
    let (radius, width) = edge(&levels)?;
    let mut ball = Vec::new();
    let mut turf = Vec::new();
    for (i, &c) in crop.iter().enumerate() {
        let dx = (i % size).abs_diff(size / 2);
        let dy = (i / size).abs_diff(size / 2);
        let r = dx * dx + dy * dy;
        if r >= 32 * 32 {
            turf.push(c);
        }
        if r as f64 <= (radius * 0.5).powi(2) {
            ball.push(c);
        }
    }
    Ok(
        json!({"background_rgb":med_color(&turf),"ball_rgb":med_color(&ball),"radius_px":radius,"edge_width_px":width}),
    )
}

fn noise(delta: &[f64]) -> Result<(f64, f64)> {
    let offset = median(&mut delta.to_vec());
    let w = side(delta.len());
    let mut tiles = Vec::new();
    for y in (0..w / 16).map(|i| i * 16) {
        for x in (0..w / 16).map(|i| i * 16) {
            let point = P::new(x as f64, y as f64) + 7.5 - w as f64 / 2.;
            if point.length_squared() <= 35. * 35. {
                continue;
            }
            let mut values: [f64; 256] =
                std::array::from_fn(|k| delta[(y + k / 16) * w + x + k % 16] - offset);
            let mean = values.iter().sum::<f64>() / 256.;
            values.iter_mut().for_each(|v| *v -= mean);
            let mut sum = 0.;
            let mut cov = 0.;
            for (k, v) in values.iter().enumerate() {
                sum += v * v;
                if k >= 16 {
                    cov += v * values[k - 16];
                }
                if k % 16 > 0 {
                    cov += v * values[k - 1];
                }
            }
            tiles.push((mean.abs(), sum / 256., cov / 480.));
        }
    }
    if tiles.is_empty() {
        return Err("missing quiet background tiles".into());
    }
    tiles.sort_unstable_by(|a, b| a.1.total_cmp(&b.1));
    let i = (tiles.len() - 1) as f64 * 0.8;
    let limit =
        tiles[i.floor() as usize].1 * (1. - i.fract()) + tiles[i.ceil() as usize].1 * i.fract();
    let mut power = 0.;
    let mut covariance = 0.;
    let mut n = 0.;
    for (shift, var, cov) in tiles {
        if shift < 3. && var <= limit {
            power += var;
            covariance += cov;
            n += 1.;
        }
    }
    if n < 4. {
        return Err("need stable background tiles at address".into());
    }
    let variance = power / n;
    Ok((
        (variance / 2.).sqrt(),
        (covariance / n / variance.max(1e-6)).clamp(0., 1.),
    ))
}

pub fn measure(frames: &[Frame], center: P) -> Result<Value> {
    if frames.len() < 3 || frames.iter().any(|f| f.size() != frames[0].size()) {
        return Err("supply at least three successive resting frames of one size".into());
    }
    let mut crops = Vec::new();
    let mut previous = Vec::new();
    let mut sigma = Vec::new();
    let mut rho = Vec::new();
    let mut levels = [Vec::new(), Vec::new()];
    for (i, image) in frames.iter().enumerate() {
        let crop = region(image, center)?;
        let lumas = crop.iter().copied().map(luma).collect::<Vec<_>>();
        if i > 0 {
            let diff = lumas
                .iter()
                .zip(&previous)
                .map(|(v, p)| v - p)
                .collect::<Vec<_>>();
            let (a, b) = noise(&diff)?;
            sigma.push(a);
            rho.push(b);
        }
        levels[i % 2].push(median(&mut lumas.clone()));
        previous = lumas;
        crops.push(crop);
    }
    let mut channel = Vec::with_capacity(frames.len());
    let patch = (0..crops[0].len())
        .map(|i| {
            V::from_array(std::array::from_fn(|k| {
                channel.clear();
                channel.extend(crops.iter().map(|p| p[i][k]));
                median(&mut channel)
            }))
        })
        .collect::<Vec<_>>();
    let mut result = appearance(&patch)?;
    result["alternating_luma"] =
        json!((median(&mut levels[0]) - median(&mut levels[1])).abs() / 2.);
    result["noise_sigma"] = json!(median(&mut sigma));
    result["noise_correlation"] = json!(median(&mut rho));
    Ok(result)
}
fn aggregate(rows: &[Value]) -> Result<Value> {
    let mut result = json!({});
    for key in [
        "radius_px",
        "edge_width_px",
        "alternating_luma",
        "noise_sigma",
        "noise_correlation",
    ] {
        result[key] = json!(median(
            &mut rows
                .iter()
                .map(|v| number(&v[key]))
                .collect::<Result<Vec<_>>>()?
        ));
    }
    for key in ["ball_rgb", "background_rgb"] {
        result[key] = json!(med_color(
            &rows
                .iter()
                .map(|v| crate::venue::point(&v[key]))
                .collect::<std::result::Result<Vec<_>, _>>()?
        ));
    }
    Ok(result)
}
fn decode(row: &Value) -> Result<Value> {
    let center = P::from_array(serde_json::from_value(row["center_xy"].clone())?);
    let origin = ((center - 128.) / 2.).map(f64::round_ties_even) * 2.;
    let start = number(&row["start_s"])?;
    if origin.min_element() < 0. || origin.x > 1920. - 256. || origin.y > 1080. - 256. || start < 0.
    {
        return Err("expected a 256 px address crop and nonnegative frame time".into());
    }
    let movie = Path::new(string(&row["movie"])?).canonicalize()?;
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "json",
        ])
        .arg(&movie)
        .output()?;
    let info: Value = serde_json::from_slice(&probe.stdout)?;
    if !probe.status.success()
        || info["streams"][0]["width"] != 1920
        || info["streams"][0]["height"] != 1080
    {
        return Err("expected native 1920 × 1080 video".into());
    }
    let result = Command::new("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-ss",
            &start.to_string(),
            "-noautorotate",
            "-i",
        ])
        .arg(movie)
        .args([
            "-map",
            "0:v:0",
            "-vf",
            &format!("crop=256:256:{}:{}", origin.x as usize, origin.y as usize),
            "-frames:v",
            "8",
            "-fps_mode",
            "passthrough",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "rgb24",
            "pipe:1",
        ])
        .output()?;
    if !result.status.success() || result.stdout.len() != 8 * 256 * 256 * 3 {
        return Err("incomplete calibration window".into());
    }
    let frames = result
        .stdout
        .as_chunks::<{ 256 * 256 * 3 }>()
        .0
        .iter()
        .map(|data| Frame {
            width: 256,
            height: 256,
            pixels: data.as_chunks::<3>().0.to_vec(),
        })
        .collect::<Vec<_>>();
    measure(&frames, center - origin)
}
pub fn run(args: &[String]) -> Result<()> {
    let [manifest, out] = args else {
        return Err("expected phone-response MANIFEST.json NEW_TARGET.json".into());
    };
    let input = read(Path::new(manifest))?;
    let rows = list(&input)?;
    let mut unique = BTreeSet::new();
    if rows.is_empty() || rows.iter().any(|r| !unique.insert(r["movie"].as_str())) {
        return Err("supply distinct development movies from one setup".into());
    }
    let reports = rows.iter().map(decode).collect::<Result<Vec<_>>>()?;
    write(Path::new(out), &aggregate(&reports)?)
}

#[cfg(test)]
mod tests;

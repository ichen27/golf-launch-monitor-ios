//! Scaled orthographic display camera fit in metres and full-frame pixels.
//! Landmark residuals quantify agreement with the source reconstruction.
use super::*;
use crate::{npz::Reader, spin_evidence::contrast::fit};
use std::array::from_fn;

pub const LANDMARKS: [usize; 12] = [11, 12, 13, 14, 15, 16, 23, 24, 25, 26, 27, 28];
pub const RIG: [usize; 13] = [6, 10, 7, 11, 8, 12, 13, 17, 14, 18, 15, 19, 4];
pub type Observations = [[f64; 7]; 33];
const FLIP: P = P::new(1., -1.);

pub fn fit_camera(
    x: &[V],
    pixels: &[P],
    weights: &[f64],
    height: f64,
    min_elevation: Option<f64>,
) -> Result<Value> {
    if min_elevation.is_some_and(|v| !(0.0..90.).contains(&v)) {
        return Err("minimum elevation must be in [0,90)".into());
    }
    if x.len() != pixels.len() || x.len() != weights.len() || !height.is_finite() || height <= 0. {
        return Err("expected aligned points, confidences and positive height".into());
    }
    let mut data: Vec<_> = x
        .iter()
        .zip(pixels)
        .zip(weights)
        .filter_map(|((&p, &uv), &w)| {
            (p.is_finite() && uv.is_finite() && w.is_finite() && w > 0.).then_some((
                p,
                uv * FLIP,
                w,
            ))
        })
        .collect();
    if data.len() < 6 {
        return Err("insufficient correspondences".into());
    }
    let sum = data.iter().map(|r| r.2).sum::<f64>();
    let peak = data.iter().map(|r| r.2).fold(0., f64::max);
    let origin = data.iter().map(|r| r.0 * r.2).sum::<V>() / sum;
    let target = data.iter().map(|r| r.1 * r.2).sum::<P>() / sum;
    let mut gram = M::ZERO;
    let mut a = V::ZERO;
    let mut b = V::ZERO;
    for (p, uv, w) in &mut data {
        *p -= origin;
        *uv = (*uv - target) / height;
        let row = *p * *w;
        gram += M::from_cols(row * p.x, row * p.y, row * p.z);
        a += row * uv.x;
        b += row * uv.y;
        *w = (*w / peak).sqrt();
    }
    if gram.determinant()
        <= 1e-15 * gram.x_axis.length() * gram.y_axis.length() * gram.z_axis.length()
    {
        return Err("insufficient spatial support".into());
    }
    // Thin polar factor of the 2 × 3 least-squares map. The square root of
    // its 2 × 2 Gram matrix is available analytically.
    let (a, b) = (gram.inverse() * a, gram.inverse() * b);
    let (xx, yy, xy) = (a.length_squared(), b.length_squared(), a.dot(b));
    let det = a.cross(b).length();
    if det <= 1e-15 * (xx + yy) || !det.is_finite() {
        return Err("insufficient camera rank".into());
    }
    let trace = (xx + yy + 2. * det).sqrt();
    let right = unit(((yy + det) * a - xy * b) / (det * trace))?;
    let up = unit(((xx + det) * b - xy * a) / (det * trace))?;
    let initial = M::from_cols(right, up, right.cross(up));
    let v = Q::from_mat3(&initial).to_scaled_axis();
    let residual = |basis: M, log_scale: f64, dx: f64, dy: f64| {
        let scale = log_scale.exp();
        let mut out = Vec::with_capacity(2 * data.len());
        for &(p, uv, w) in &data {
            let q = (basis.transpose() * p).truncate() * scale + P::new(dx, dy);
            out.extend(((q - uv) * w).to_array());
        }
        out
    };
    let free = |x: &[f64; 6]| M::from_quat(Q::from_scaled_axis(V::from_slice(x)));
    let seed = [v.x, v.y, v.z, (trace / 2.).ln(), 0., 0.];
    let sol = fit(seed, [-1e8; 6], [1e8; 6], 0.02, 75, |p| {
        residual(free(&p), p[3], p[4], p[5])
    })
    .ok_or("camera fit did not converge")?
    .0;
    let mut basis = free(&sol);
    let mut params = [sol[3], sol[4], sol[5]];
    if let Some(tilt) = min_elevation
        .map(f64::to_radians)
        .filter(|t| basis.z_axis.y < t.sin())
    {
        let fixed = |q: &[f64; 5]| {
            let (s, c) = q[0].sin_cos();
            let level = V::new(c, 0., -s);
            let eye = V::new(s * tilt.cos(), tilt.sin(), c * tilt.cos());
            let right = level * q[1].cos() + eye.cross(level) * q[1].sin();
            M::from_cols(right, eye.cross(right), eye)
        };
        let seed = [
            basis.z_axis.x.atan2(basis.z_axis.z),
            basis.x_axis.y.atan2(basis.y_axis.y),
            sol[3],
            sol[4],
            sol[5],
        ];
        let q = fit(seed, [-1e8; 5], [1e8; 5], 0.02, 75, |p| {
            residual(fixed(&p), p[2], p[3], p[4])
        })
        .ok_or("fixed camera fit did not converge")?
        .0;
        basis = fixed(&q);
        params = [q[2], q[3], q[4]];
    }
    let scale = params[0].exp() * height;
    let center = (target + P::new(params[1], params[2]) * height
        - (basis.transpose() * origin).truncate() * scale)
        * FLIP;
    Ok(
        json!({"right":basis.x_axis.to_array(),"up":basis.y_axis.to_array(),"toward":basis.z_axis.to_array(),"scale":scale,"center":center.to_array()}),
    )
}

pub fn fit_motion(
    points: &[[V; 13]],
    obs: &[Observations],
    keys: &[usize],
    impact: usize,
    min_elevation: Option<f64>,
) -> Result<Value> {
    if points.len() != keys.len()
        || obs.len() != keys.len()
        || keys.windows(2).any(|k| k[0] >= k[1])
    {
        return Err("mismatched pose samples".into());
    }
    let mut samples = 0;
    let mut world = vec![];
    let mut pixels = vec![];
    let mut weights = vec![];
    let mut heights = vec![];
    let mut wrists = vec![];
    for ((row, observed), &key) in points.iter().zip(obs).zip(keys) {
        let image = |i: usize| P::from_slice(&observed[i][3..]);
        let uv: [P; 13] = from_fn(|i| {
            if i == 12 {
                (image(7) + image(8)) / 2.
            } else {
                image(LANDMARKS[i])
            }
        });
        let vis: [f64; 13] = from_fn(|i| {
            if i == 12 {
                observed[7][5].min(observed[8][5])
            } else {
                observed[LANDMARKS[i]][5]
            }
        });
        let valid: [bool; 13] = from_fn(|i| {
            vis[i] >= 0.3 && vis[i].is_finite() && uv[i].is_finite() && row[i].is_finite()
        });
        if valid.iter().filter(|&&v| v).count() < 6 {
            continue;
        }
        samples += 1;
        let height = (uv[10].y + uv[11].y) / 2. - uv[12].y;
        if valid[10..].iter().all(|&v| v) && height > 0. {
            heights.push(height);
        }
        if valid[4] && valid[5] {
            wrists.push((key, (row[4] + row[5]) / 2., (uv[4] + uv[5]) / 2.));
        }
        for i in 0..13 {
            if valid[i] {
                world.push(row[i]);
                pixels.push(uv[i]);
                weights.push(vis[i].min(1.).powi(2));
            }
        }
    }
    if samples < 3 || heights.len() < 3 {
        return Err("insufficient reliable frames with head and ankles".into());
    }
    let height = percentile(heights, 0.5)?;
    let mut out = fit_camera(&world, &pixels, &weights, height, min_elevation)?;
    let projected = projection::project(&world, &out, false)?;
    let errors: Vec<_> = projected
        .iter()
        .zip(&pixels)
        .map(|(&p, &q)| p.distance(q))
        .collect();
    let mut wrist_errors = vec![];
    let mut event = None;
    for (key, p, q) in wrists {
        let err = projection::project(&[p], &out, false)?[0].distance(q);
        wrist_errors.push(err);
        if key == impact {
            event = Some(err);
        }
    }
    let median = percentile(errors.clone(), 0.5)?;
    let extra = json!({"median_px":median,"p90_px":percentile(errors.clone(),0.9)?,
        "rmse_px":(errors.iter().map(|v|v*v).sum::<f64>()/errors.len() as f64).sqrt(),"height_px":height,"median_pct":100.*median/height,
        "samples":samples,"correspondences":errors.len(),"wrist_samples":wrist_errors.len(),
        "wrist_median_px":if wrist_errors.is_empty(){None}else{Some(percentile(wrist_errors,0.5)?)},"impact_wrist_px":event});
    out.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    Ok(out)
}

pub(super) fn observations(reader: &mut Reader, n: usize) -> Result<Vec<Observations>> {
    let (shape, raw) = reader.float_array("obs")?;
    if shape != [n, 33, 7] {
        return Err("expected 33 landmarks with seven channels".into());
    }
    Ok(raw
        .as_chunks::<231>()
        .0
        .iter()
        .map(|row| from_fn(|i| from_fn(|j| row[i * 7 + j])))
        .collect())
}
fn fit_clip_with(
    row: &Value,
    path: &Path,
    [w, h]: [usize; 2],
    min_elevation: Option<f64>,
    read_points: impl FnOnce(&[usize]) -> Result<Vec<[V; 13]>>,
) -> Result<Value> {
    let mut reader = Reader::open(path)?;
    let start = index(&row["source_start"])?;
    let keys = reader
        .integers("frame")?
        .iter()
        .map(|&n| {
            usize::try_from(n)
                .ok()
                .and_then(|v| v.checked_sub(start))
                .ok_or("frame precedes source".to_owned())
        })
        .collect::<Result<Vec<_>>>()?;
    let crop: [i64; 4] = reader
        .integers("crop")?
        .try_into()
        .map_err(|_| "invalid crop")?;
    let [x0, y0, x1, y1] = crop;
    if keys.len() < 3
        || keys[0] != 0
        || keys.last().unwrap().checked_add(1) != Some(index(&row["frames"])?)
        || x0 < 0
        || y0 < 0
        || x1 <= x0
        || y1 <= y0
        || x1 as usize > w
        || y1 as usize > h
    {
        return Err("invalid observation range or crop".into());
    }
    let obs = observations(&mut reader, keys.len())?;
    let mut result = fit_motion(
        &read_points(&keys)?,
        &obs,
        &keys,
        index(&row["impact_key"])?,
        min_elevation,
    )?;
    result["width"] = json!(w);
    result["height"] = json!(h);
    result["crop"] = json!(crop);
    Ok(result)
}
pub fn fit_clip(
    row: &Value,
    motion: &Path,
    path: &Path,
    size: [usize; 2],
    min_elevation: Option<f64>,
) -> Result<Value> {
    fit_clip_with(row, path, size, min_elevation, |keys| {
        let (body, _) = export::read_body(motion)?;
        if body.len() != keys.last().unwrap() + 1 {
            return Err("stage range disagrees with source frame indices".into());
        }
        keys.iter()
            .map(|&k| {
                body.get(k)
                    .map(|p| RIG.map(|j| p[j]))
                    .ok_or_else(|| "key outside body".into())
            })
            .collect()
    })
}

pub fn run(args: &[String]) -> Result<()> {
    let options = flags(
        args,
        &[
            "--shortlist",
            "--motions",
            "--observations",
            "--sizes",
            "--out",
            "--min-elevation-deg",
        ],
    )?;
    let required = |k| {
        options
            .get(k)
            .copied()
            .map(Path::new)
            .ok_or_else(|| format!("missing {k}"))
    };
    let sizes = read(required("--sizes")?)?;
    let motions = required("--motions")?;
    let obs = required("--observations")?;
    let min = options
        .get("--min-elevation-deg")
        .map(|s| s.parse::<f64>().map_err(error))
        .transpose()?;
    let mut result = json!({});
    for row in read_csv(required("--shortlist")?)? {
        if row["speed"] != "Real-time" {
            continue;
        }
        let id = text(&row["id"])?;
        if !safe_id(id) || result.get(id).is_some() {
            return Err("unsafe or duplicate id".into());
        }
        result[id] = fit_clip(
            &row,
            &motions.join(format!("{id}.usdc")),
            &obs.join(format!("{id}.npz")),
            parse(&sizes[id])?,
            min,
        )
        .map_err(|e| format!("{id} {e}"))?;
    }
    save_json(required("--out")?, &result)
}

#[cfg(test)]
mod tests;

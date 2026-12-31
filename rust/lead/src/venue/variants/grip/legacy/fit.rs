use super::*;
use crate::impact::kernel::solve;

pub fn fit_nails(parts: &mut Parts, skin: &Surface) -> Result<()> {
    let quad = |x: f64, y: f64| [1., x, y, x * x, y * y, x * y];
    for (name, (material, rings)) in parts.iter_mut() {
        if *material != "Nail" {
            continue;
        }
        let centers = rings
            .iter()
            .map(|ring| ring.iter().sum::<V>() / SIDES as f64)
            .collect::<Vec<_>>();
        let center = centers[2];
        let along = unit(centers[centers.len() - 1] - centers[0])?;
        let out = if name == "TrailThumbNail" {
            -V::Y
        } else {
            center.with_z(0.)
        };
        let across = unit(out.cross(along))?;
        let outward = along.cross(across);
        let basis = M::from_cols(along, across, outward);
        let mut normal = vec![vec![0.; 6]; 6];
        let mut coef = [[0.; 1]; 6];
        for (&v, &n) in skin.points.iter().zip(&skin.normals) {
            let delta = v * 1000. - center;
            if delta.length_squared() >= 100. || n.dot(outward) <= 0.42 {
                continue;
            }
            let d = basis.transpose() * delta;
            let q = quad(d.x, d.y);
            for (i, &a) in q.iter().enumerate() {
                coef[i][0] += a * d.z;
                for (j, &b) in q.iter().enumerate() {
                    normal[i][j] += a * b;
                }
            }
        }
        solve(normal, &mut coef).map_err(|_| "insufficient visible skin for nail fit")?;
        let (length, width) = if name.contains("Little") {
            (5.5, 4.1)
        } else if name.contains("Thumb") {
            (6.6, 5.1)
        } else {
            (6.25, 4.55)
        };
        *rings = (0..17)
            .map(|i| {
                let theta = -1.51 + 3.02 * i as f64 / 16.;
                let x = length * theta.sin();
                let span = theta.cos().powf(0.7);
                from_fn(|k| {
                    let (s, c) = (k as f64 * TAU / SIDES as f64).sin_cos();
                    let y = width * span * c;
                    let z = quad(x, y)
                        .iter()
                        .zip(coef)
                        .map(|(a, b)| a * b[0])
                        .sum::<f64>()
                        - 0.24
                        + 0.9 * span * s;
                    center + basis * V::new(x, y, z)
                })
            })
            .collect();
    }
    Ok(())
}

pub type Band = BTreeMap<String, (&'static str, Vec<Vec<V>>)>;
pub fn cuffs(paths: &[[V; 5]; 2], smooth: bool) -> Result<Band> {
    let mut parts = Band::new();
    let sides = if smooth { 48 } else { SIDES };
    for i in 0..2 {
        let root = WRISTS[i];
        let sign = SIDES_LABEL[i];
        let mat = if i == 0 { "Glove" } else { "Skin" };
        let direction = unit(paths[i][1] - root)?;
        let radial = unit(root.with_z(0.))?;
        let mut axis = direction.cross(radial);
        if axis.length() < 1e-4 {
            axis = direction.cross(V::Z);
        }
        let a = unit(axis)?;
        let b = direction.cross(a);
        let mut band = |name: &str, offsets: &[f64], widths: &[f64], material: &'static str| {
            let rings = offsets
                .iter()
                .zip(widths)
                .map(|(&d, &r)| {
                    (0..sides)
                        .map(|k| {
                            let (s, c) = (k as f64 * TAU / sides as f64).sin_cos();
                            let mut point = root + direction * d + (a * c + b * 0.86 * s) * r;
                            let scale = (16. / point.x.hypot(point.y).max(1e-6)).max(1.);
                            point.x *= scale;
                            point.y *= scale;
                            point
                        })
                        .collect()
                })
                .collect();
            parts.insert(format!("{sign}{name}"), (material, rings));
        };
        if smooth {
            band(
                "Wrist",
                &[-10., 0., 11., 24., 34.],
                &[16., 23., 26., 27., 14.],
                mat,
            );
            band(
                "Edge",
                &[
                    0., 0.4, 1., 2.5, 4., 6., 14., 24., 26., 27.5, 29., 29.6, 30.,
                ],
                &[
                    24., 28., 31., 32.6, 33., 32.6, 32.2, 32.6, 33., 32.6, 31., 28., 24.,
                ],
                if i == 0 { "Glove" } else { "Band" },
            );
            for n in [5.5, 24.5] {
                band(
                    &format!("Stitch{}", n as i32),
                    &[n - 0.48, n - 0.25, n, n + 0.25, n + 0.48],
                    &[32.5, 32.88, 32.98, 32.88, 32.5],
                    "Thread",
                );
            }
        } else {
            band(
                "Wrist",
                &[-26., -21., -12., 0., 12., 22., 29., 32.],
                &[1., 20., 28., 31., 32., 31., 28., 1.],
                mat,
            );
            if i == 0 {
                band(
                    "Edge",
                    &[10., 12., 23., 25.],
                    &[31., 33., 33., 30.],
                    "Thread",
                );
                band(
                    "Binding",
                    &[14., 15., 20., 21.],
                    &[33., 33.6, 33.6, 33.],
                    "Glove",
                );
            }
        }
    }
    Ok(parts)
}

pub struct Placed {
    pub center: V,
    pub axes: M,
    pub paths: [[V; 5]; 2],
    pub cuffs: Band,
}
pub fn placed(pose: &Value, length: f64, smooth: bool) -> Result<Placed> {
    let (center, axes) = frame(pose, length)?;
    let mut paths = [[V::ZERO; 5]; 2];
    for i in 0..2 {
        let elbow = if !pose["elbows"].is_null() {
            point(&pose["elbows"][i])? * MIRROR
        } else if !pose["golfer"].is_null() {
            let sample = &pose["golfer"];
            let id = sample["ends"][[22, 37][i]]
                .as_u64()
                .ok_or("missing forearm end")? as usize;
            let position = |j: usize| -> Result<V> {
                let row = &sample["rings"][j];
                Ok(V::new(number(&row[0])?, number(&row[1])?, number(&row[2])?))
            };
            (26. * position(id + 3)? - 3. * position(id + 4)?) * MIRROR / 2_300_000.
        } else {
            center + axes.transpose() * V::new(if i == 0 { 0.120 } else { -0.120 }, -0.090, 0.310)
        };
        paths[i] = arm_path(WRISTS[i], 1000. * axes * (elbow - center));
    }
    Ok(Placed {
        center,
        axes,
        paths,
        cuffs: cuffs(&paths, smooth)?,
    })
}

impl Placed {
    pub fn refit_forearms(
        &self,
        ends: &[usize],
        points: &mut [V],
        normals: &mut [V],
    ) -> Result<()> {
        if ends.len() != 41 || points.len() != 8100 || normals.len() != 8100 {
            return Err("unexpected procedural hand topology".into());
        }
        for (&k, path) in [23, 38].iter().zip(self.paths) {
            let (start, end) = (ends[k - 1] + 1, ends[k] + 1);
            if end > 405 || start + 7 != end {
                return Err("unexpected forearm strips".into());
            }
            let mut rows = points[start * 20..end * 20]
                .as_chunks_mut::<20>()
                .0
                .iter_mut()
                .collect::<Vec<_>>();
            for (j, row) in rows.iter_mut().enumerate().skip(3) {
                let scale = match j {
                    4 => 0.93,
                    5 => 0.85,
                    _ => 1.,
                };
                let old = row.iter().sum::<V>() / 20.;
                let new = self.center + self.axes.transpose() * path[6 - j] * 0.001;
                for p in row.iter_mut() {
                    *p = new + (*p - old) * scale;
                }
            }
            for i in 0usize..7 {
                for j in 0..20 {
                    let along = rows[(i + 1).min(6)][j] - rows[i.saturating_sub(1)][j];
                    let around = rows[i][(j + 1) % 20] - rows[i][(j + 19) % 20];
                    normals[(start + i) * 20 + j] = unit(along.cross(around))?;
                }
            }
        }
        Ok(())
    }
}

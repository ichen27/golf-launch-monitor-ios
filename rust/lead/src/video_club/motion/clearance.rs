//! The optional local review explores bounded changes to the grip, roll
//! and elbow bend. Unmarked keys and the strike pose remain immutable.
use super::super::skin::Garment;
use super::*;

struct Candidate {
    cost: f64,
    id: usize,
    center: V,
    axes: M,
    arms: [[M; 2]; 2],
}
fn turn(a: M, b: M) -> f64 {
    rotvec(a * b.transpose()).length()
}
fn incoming(a: M, b: M) -> (f64, V) {
    let q = Q::from_mat3(&(a.transpose() * b));
    (
        rig::unwrap(0., 2. * q.z.atan2(q.w)),
        rotvec(b * a.transpose()),
    )
}
fn reversed(v: V, x: V, threshold: f64, correlation: f64) -> bool {
    let (a, b) = (v.length(), x.length());
    v.dot(x) < -correlation * a * b && a.min(b) > threshold
}
fn pose(shoulder: V, wrist: V, original: M, twist: f64, sign: f64) -> Result<(V, [M; 2])> {
    let ray = wrist - shoulder;
    let d = ray.length();
    let dir = unit(ray)?;
    let along = (UPPER * UPPER - LOWER * LOWER + d * d) / (2. * d);
    let height = (UPPER * UPPER - along * along).max(0.).sqrt();
    let old = original.y_axis * sign;
    let normal = Q::from_axis_angle(dir, twist) * unit(old - dir * dir.dot(old))?;
    let elbow = shoulder + dir * along + height * normal.cross(dir);
    let frame = |v: V| -> Result<M> {
        let x = sign * unit(v)?;
        let y = sign * normal;
        Ok(M::from_cols(x, y, x.cross(y)))
    };
    Ok((elbow, [frame(elbow - shoulder)?, frame(wrist - elbow)?]))
}
struct Review<'a> {
    xyz: &'a [Body],
    rot: &'a [World],
    centers: &'a [V],
    axes: &'a [M],
    offsets: [V; 2],
    length: f64,
    face: V,
    original: Option<&'a [V]>,
    detail: bool,
}
impl Review<'_> {
    fn propose(&self, k: usize, id: usize, d: [f64; 8]) -> Result<Option<Candidate>> {
        let r = self.rot[k];
        let p = self.xyz[k];
        let axes = self.axes[k] * M::from_quat(Q::from_scaled_axis(V::from_slice(&d[3..])));
        let mut shift = self.centers[k] + V::from_slice(&d);
        let local = self.offsets.map(|v| axes * v);
        for _ in 0..4 {
            for (i, j) in [6, 10].into_iter().enumerate() {
                let v = shift + local[i] - p[j];
                shift -= unit(v)? * (v.length() - UPPER - LOWER + 0.0001).max(0.);
            }
        }
        let wrist = local.map(|v| v + shift);
        let mut valid = true;
        let mut cost = (shift.distance(self.centers[k]) / 0.035).powi(2)
            + (d[3] / 0.085).powi(2)
            + (d[4] / 0.085).powi(2)
            + (d[5] / 0.31).powi(2);
        let shaft = -axes.z_axis;
        let avoid = |point: V, radius: f64| {
            let v = point - shift;
            let z = shaft.dot(v).clamp(-0.105, self.length - 0.065);
            ((radius - (v - z * shaft).length()).max(0.) / 0.003).powi(2)
        };
        for (i, radius) in [0.145, 0.128, 0.119, 0.09, 0.136].into_iter().enumerate() {
            cost += avoid(p[i], radius);
        }
        for side in [-1., 1.] {
            for (drop, width, radius) in [
                (0.019, 0.110, 0.107),
                (0.095, 0.090, 0.115),
                (0.176, 0.081, 0.103),
            ] {
                cost += avoid(p[2] + r[2] * V::new(side * width, -drop, 0.), radius);
            }
            for w in [0.25, 0.52, 0.76] {
                cost += avoid(p[2].lerp(p[1], w) + side * 0.058 * r[2].x_axis, 0.128);
            }
            if self.original.is_some() {
                for w in [0., 0.35, 0.68, 1.] {
                    cost += 2.
                        * avoid(
                            p[0].lerp(p[1], w) + side * 0.070 * r[0].x_axis.lerp(r[1].x_axis, w),
                            0.116,
                        );
                }
            }
            cost += avoid(p[4] + r[4] * V::new(side * 0.045, 0.015, 0.119), 0.067);
        }
        if self.detail {
            for (drop, reach) in [
                (0.045, 0.144),
                (0.115, 0.165),
                (0.176, 0.153),
                (0.225, 0.148),
            ] {
                cost += avoid(p[4] + r[4] * V::new(0., -drop, -reach), 0.04);
            }
        }
        let mut arms = [[M::IDENTITY; 2]; 2];
        let neighbors = || {
            [k.checked_sub(1), (k + 1 < self.xyz.len()).then_some(k + 1)]
                .into_iter()
                .flatten()
        };
        for (i, j) in [6, 10].into_iter().enumerate() {
            let distance = wrist[i].distance(p[j]);
            valid &= distance < UPPER + LOWER && distance > UPPER - LOWER + 0.005;
            let (elbow, bones) = pose(p[j], wrist[i], r[j], d[6 + i], 1. - 2. * i as f64)?;
            arms[i] = bones;
            for f in [0., 0.18, 0.36, 0.54, 0.72, 0.9, 1.] {
                cost += avoid(p[j].lerp(elbow, f), 0.083 - 0.033 * f);
            }
            for f in [0.1, 0.16, 0.23, 0.33, 0.48, 0.65, 0.85] {
                cost += 2. * avoid(wrist[i].lerp(elbow, f), 0.040 + 0.008 * f);
            }
            for (h, bone) in bones.into_iter().enumerate() {
                let delta = turn(bone, r[j + h]);
                valid &= delta < 0.58;
                cost += (delta / 0.35).powi(2);
                for m in neighbors() {
                    cost += 0.32 * (turn(bone, self.rot[m][j + h]) / 0.55).powi(2);
                }
            }
        }
        for m in neighbors() {
            let step = turn(axes, self.axes[m]);
            let before = turn(self.axes[k], self.axes[m]);
            valid &= step < 1.67_f64.max(before + 0.007);
            cost += 0.45 * (step / 0.62).powi(2)
                + 0.34 * (shift.distance(self.centers[m]) / 0.085).powi(2);
        }
        for c in k.saturating_sub(1).max(1)..(k + 2).min(self.xyz.len() - 1) {
            let pose = |j: usize| {
                if j == k {
                    (axes, shift)
                } else {
                    (self.axes[j], self.centers[j])
                }
            };
            let [a, b, e] = [c - 1, c, c + 1].map(pose);
            let (u, v) = incoming(a.0, b.0);
            let (w, x) = incoming(b.0, e.0);
            let cutoff = 14.95_f64.to_radians();
            valid &=
                !(u * w < 0. && u.abs().min(w.abs()) > cutoff || reversed(v, x, cutoff, 0.499));
            let steps = |q: V| {
                let [p0, p1, p2] = [a, b, e].map(|(m, p)| p + m * q);
                (p1 - p0, p2 - p1)
            };
            let (h1, h2) = steps(self.face);
            valid &= !reversed(h1, h2, 0.112, 0.46);
            for offset in self.offsets {
                let (a, b) = steps(offset);
                if reversed(a, b, 0.0399, 0.49) {
                    cost += 14.;
                }
                cost += 0.5 * ((b - a) / 0.069).length_squared();
            }
            cost += 0.55 * ((h1 - h2) / 0.16).length_squared()
                + 0.4 * ((u - w) / 0.34).powi(2)
                + 0.22 * ((v - x) / 0.38).length_squared();
        }
        if let Some(original) = self.original {
            valid &= shift.distance(original[k]) < 0.098;
            if id == 0 && !valid {
                cost += 100.;
            }
        }
        if id == 0 {
            valid = !self.detail;
        }
        if self.detail {
            cost += (V::from_slice(&d) / 0.012).length_squared()
                + (V::from_slice(&d[3..]) / 0.048).length_squared()
                + (P::from_slice(&d[6..]) / 0.15).length_squared();
        }
        Ok(valid.then_some(Candidate {
            cost,
            id,
            axes,
            center: shift,
            arms,
        }))
    }
}

pub(super) fn repair(
    motion: &mut Solution,
    head: &[V],
    length: f64,
    cfg: &Settings<'_>,
) -> Result<()> {
    let original = motion.center.clone();
    let face = head.iter().sum::<V>() / head.len() as f64;
    for (pass, keys) in [cfg.review_keys, cfg.recheck_keys, cfg.detail_keys]
        .into_iter()
        .enumerate()
    {
        if keys.is_empty() {
            continue;
        }
        if keys.iter().any(|&k| k >= motion.body.len() || k == cfg.hit) {
            return Err("review keys must lie in clip and exclude impact".into());
        }
        let garment = if pass == 2 {
            Some(Garment::open(
                cfg.detail_asset
                    .ok_or("detailed clearance requires a skinned golfer")?,
                None,
            )?)
        } else {
            None
        };
        let deltas = sampling::offsets(pass == 2, pass == 1);
        for &k in keys {
            let review = Review {
                xyz: &motion.body,
                rot: &motion.world,
                centers: &motion.center,
                axes: &motion.axes,
                offsets: assets::wrist_offsets(cfg.lefty),
                length,
                face,
                original: (pass == 1).then_some(original.as_slice()),
                detail: pass == 2,
            };
            let mut candidates = vec![];
            for (i, &d) in deltas.iter().enumerate() {
                if let Some(proposal) = review.propose(k, i, d)? {
                    candidates.push(proposal);
                }
            }
            candidates.sort_by(|a, b| a.cost.total_cmp(&b.cost));
            for c in candidates
                .into_iter()
                .take(if pass == 2 { 256 } else { usize::MAX })
            {
                if c.id == 0 {
                    break;
                }
                if c.center.y + height(head, c.axes) < 0.0006 {
                    continue;
                }
                let mut r = motion.world[k];
                for (j, [a, b]) in [6, 10].into_iter().zip(c.arms) {
                    r[j] = a;
                    r[j + 1] = b;
                    r[j + 2] = c.axes;
                }
                if garment
                    .as_ref()
                    .is_some_and(|g| !g.clear(motion.body[k][0], &r, c.center, c.axes, length))
                {
                    continue;
                }
                motion.world[k] = r;
                motion.center[k] = c.center;
                motion.axes[k] = c.axes;
                break;
            }
        }
    }
    Ok(())
}

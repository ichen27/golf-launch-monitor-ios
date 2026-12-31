//! Reduce independent three-dimensional marker surveys in SI units.
//! Incoming and outgoing windows are fitted separately at the two contact
//! boundaries. Only the incoming head rotation may drive a replay.
use super::*;
use crate::spin_evidence::dual::calibration::eigen;
use glam::DQuat as Q;

fn positive(v: &Value) -> Result<f64> {
    let x = number(v)?;
    if x <= 0. {
        return Err("expected a positive physical quantity".into());
    }
    Ok(x)
}
fn vectors(v: &Value, n: usize) -> Result<Vec<V>> {
    v.as_array()
        .filter(|a| a.len() == n)
        .ok_or("marker dimension mismatch")?
        .iter()
        .map(point)
        .collect()
}
fn survey(markers: &Value) -> Result<Vec<V>> {
    let count = markers
        .as_array()
        .filter(|a| a.len() >= 4)
        .ok_or("need at least four surveyed head markers")?
        .len();
    let p = vectors(markers, count)?;
    let anchor = mean(&p);
    let gram = p.iter().fold(M::ZERO, |sum, &x| {
        let d = x - anchor;
        sum + M::from_cols(d.x * d, d.y * d, d.z * d)
    });
    let [_, (s, _), (t, _)] = eigen(gram.to_cols_array_2d());
    if !s.is_finite() || !t.is_finite() || s < 1e-4 || s < 0.01 * t {
        return Err("insufficient transverse marker spread".into());
    }
    Ok(p)
}
fn mean(p: &[V]) -> V {
    p.iter().copied().sum::<V>() / p.len() as f64
}
fn slope(t: &[f64], points: &[V]) -> Result<(V, V, f64)> {
    let center = t.iter().sum::<f64>() / t.len() as f64;
    let v = t
        .iter()
        .zip(points)
        .map(|(&s, p)| (s - center) * *p)
        .sum::<V>()
        / t.iter().map(|&s| (s - center).powi(2)).sum::<f64>();
    let origin = mean(points) - center * v;
    if !origin.is_finite() || !v.is_finite() {
        return Err("non-finite fitted motion".into());
    }
    let error = t
        .iter()
        .zip(points)
        .map(|(&s, p)| p.distance(origin + s * v))
        .fold(0., f64::max);
    Ok((origin, v, error))
}
// Horn's quaternion solution restricts the optimal fit to proper rotations.
// The dominant eigenvector is (scalar, x, y, z) in the laboratory basis.
fn orientation(markers: &[V], anchor: V, obs: &[V], center: V) -> Q {
    let mut cross = M::ZERO;
    for (&m, &o) in markers.iter().zip(obs) {
        let a = m - anchor;
        let b = o - center;
        cross += M::from_cols(a.x * b, a.y * b, a.z * b)
    }
    let [[xx, xy, xz], [yx, yy, yz], [zx, zy, zz]] = cross.to_cols_array_2d();
    let k = [
        [xx + yy + zz, yz - zy, zx - xz, xy - yx],
        [yz - zy, xx - yy - zz, xy + yx, zx + xz],
        [zx - xz, xy + yx, yy - xx - zz, yz + zy],
        [xy - yx, zx + xz, yz + zy, zz - xx - yy],
    ];
    let [w, x, y, z] = eigen(k)[3].1;
    Q::from_xyzw(x, y, z, w).normalize()
}
struct Motion {
    times: Vec<f64>,
    frame: Q,
    origin: V,
    v: V,
    omega: V,
    local: V,
    quality: Value,
}
fn rotation_vector(q: Q) -> V {
    if q.w < 0. { -q } else { q }.to_scaled_axis()
}
fn motion(points: &[V], segment: &Value, boundary: f64, incoming: bool) -> Result<Motion> {
    let times = segment["timeS"]
        .as_array()
        .filter(|a| a.len() >= 5)
        .ok_or("need at least five frames per impact window")?
        .iter()
        .map(|v| Ok(number(v)? - boundary))
        .collect::<Result<Vec<_>>>()?;
    let n = times.len();
    let gap = if incoming { -times[n - 1] } else { times[0] };
    let span = times[n - 1] - times[0];
    if !(gap > 0. && gap <= 0.000150001)
        || !(0.0001499999..=0.001000001).contains(&span)
        || times
            .windows(2)
            .any(|w| w[1] <= w[0] || w[1] - w[0] > 0.000100001)
    {
        return Err("invalid order, cadence or proximity to contact".into());
    }
    let observed = segment["headM"]
        .as_array()
        .filter(|a| a.len() == n)
        .ok_or("expected a marker set per frame")?;
    let anchor = mean(points);
    let mut centers = Vec::with_capacity(n);
    let mut poses = Vec::with_capacity(n);
    let mut marker = 0.0_f64;
    for row in observed {
        let obs = vectors(row, points.len())?;
        let center = mean(&obs);
        let q = orientation(points, anchor, &obs, center);
        let origin = center - q * anchor;
        for (&p, &m) in points.iter().zip(&obs) {
            marker = marker.max((q * p + origin).distance(m));
        }
        centers.push(origin);
        poses.push(q);
    }
    let (origin, v, travel) = slope(&times, &centers)?;
    let nearest = poses[if incoming { n - 1 } else { 0 }];
    let angles = poses
        .iter()
        .map(|q| rotation_vector(*q * nearest.conjugate()))
        .collect::<Vec<_>>();
    if angles.iter().any(|a| a.length() > 0.5) {
        return Err("excessive head rotation within measurement window".into());
    }
    let (offset, omega, angle) = slope(&times, &angles)?;
    if marker > 0.0003 || travel > 0.0003 || angle > 0.003 {
        return Err("non-rigid markers or inconsistent head motion".into());
    }
    let frame = Q::from_scaled_axis(offset) * nearest;
    let local = frame.conjugate() * omega;
    if incoming && local.abs().max_element() > 500. {
        return Err("initial head rotation outside the solver range".into());
    }
    let quality = json!({"frames":n,"spanS":span,"gapS":gap,"maxMarkerErrorM":marker,"maxCenterErrorM":travel,"maxAngleErrorRad":angle});
    Ok(Motion {
        times,
        frame,
        origin,
        v,
        omega,
        local,
        quality,
    })
}
pub fn rotation_input(markers: &Value, before: &Value, touch: &Value) -> Result<Value> {
    let head = motion(&survey(markers)?, before, number(touch)?, true)?;
    Ok(json!({"headOmegaRadS":head.local.to_array()}))
}
impl Motion {
    fn ball(&mut self, s: &Value) -> Result<(V, V)> {
        let (center, speed, error) = slope(&self.times, &vectors(&s["ballM"], self.times.len())?)?;
        if error > 0.0003 {
            return Err("inconsistent ball track".into());
        }
        self.quality["maxBallErrorM"] = json!(error);
        Ok((center, speed))
    }
    fn face(&self, arm: V) -> V {
        self.v + self.omega.cross(self.frame * arm)
    }
}
pub fn measure(r: &Value) -> Result<Value> {
    let (touch, release) = (number(&r["firstTouchS"])?, number(&r["separationS"])?);
    let dt = release - touch;
    if dt <= 0. || dt > 0.002 {
        return Err("invalid contact duration".into());
    }
    let markers = survey(&r["markersM"])?;
    let arm = point(&r["strikeM"])?;
    let (head, ball, radius) = (
        positive(&r["headMassKg"])?,
        positive(&r["ballMassKg"])?,
        positive(&r["ballRadiusM"])?,
    );
    let tensor = matrix(&r["headInertiaKgM2"])?;
    let [(small, _), (middle, _), (large, _)] = eigen(tensor.to_cols_array_2d());
    if !tensor.abs_diff_eq(tensor.transpose(), 1e-12)
        || small <= 0.
        || large > small + middle + 1e-12
    {
        return Err("invalid head inertia about mass center".into());
    }
    let mut pre = motion(&markers, &r["before"], touch, true)?;
    let mut post = motion(&markers, &r["after"], release, false)?;
    let (start, drift) = pre.ball(&r["before"])?;
    let (end, velocity) = post.ball(&r["after"])?;
    let normal = pre.frame * V::X;
    if drift.length() > 0.5
        || start.distance(pre.origin + pre.frame * arm + radius * normal) > 0.001
    {
        return Err("check static ball, strike survey and first-touch timing".into());
    }
    if (end - start).dot(normal) < -0.001 {
        return Err("ball moved behind the strike".into());
    }
    if pre.origin.distance(post.origin) > 2. * dt * pre.v.length().max(post.v.length()) + 0.001
        || end.distance(start) > 2. * dt * velocity.length() + 0.001
    {
        return Err("discontinuous motion across contact".into());
    }
    let local = post.frame.conjugate() * (end - post.origin) - arm;
    if (local.x - radius).abs() > 0.004 || local.y.hypot(local.z) > 0.020 {
        return Err("inconsistent separation geometry".into());
    }
    if rotation_vector(post.frame * pre.frame.conjugate()).length()
        > 2. * dt * pre.omega.length().max(post.omega.length()) + 0.01
    {
        return Err("discontinuous orientation across contact".into());
    }
    let approach = normal.dot(pre.face(arm));
    let separation = normal.dot(velocity - post.face(arm));
    if approach <= 0. || separation < 0. {
        return Err("expected approach followed by separation".into());
    }
    let incoming = 0.5 * (head * pre.v.length_squared() + pre.local.dot(tensor * pre.local));
    let translation = 0.5 * ball * velocity.length_squared();
    if !incoming.is_finite() || incoming <= 0. || !translation.is_finite() {
        return Err("invalid energy".into());
    }
    let mut result = json!({"rotationInput":{"headOmegaRadS":pre.local.to_array()},"postHeadOmegaRadS":post.local.to_array(),
        "contactTimeS":dt,"approachMps":approach,"separationMps":separation,"normalRestitution":separation/approach,
        "incomingHeadJ":incoming,"ballTranslationJ":translation,"translationFraction":translation/incoming,"beforeQuality":pre.quality,
        "afterQuality":post.quality});
    let mut total = translation;
    if r.get("ballOmegaRadS").is_some() || r.get("ballInertiaKgM2").is_some() {
        let energy =
            0.5 * positive(&r["ballInertiaKgM2"])? * point(&r["ballOmegaRadS"])?.length_squared();
        if !energy.is_finite() {
            return Err("invalid spin energy".into());
        }
        total += energy;
        result["ballSpinJ"] = json!(energy);
        result["ballEnergyFraction"] = json!(total / incoming);
    }
    result["outsidePassiveRange"] = json!(separation > approach || total > incoming);
    Ok(result)
}

//! Find small, dark, entirely enclosed texture regions. Three marks can support
//! a relative rotation if their spherical distances distinguish all permutations.
//! This never reads a printed template, inferred spin or reference outcome.
use super::{component, luminance, point, Shape, WIDTH};
use glam::{DMat3, DQuat, DVec2, DVec3};
use serde_json::{json, Value};

pub(super) fn candidates(
    image: &[u8],
    center: DVec2,
    r: f64,
    white: f64,
) -> Result<Vec<DVec2>, &'static str> {
    let half = r.ceil() as usize;
    let n = 2 * half + 1;
    let pixel = |i: usize| {
        (
            center.x.floor() as usize - half + i % n,
            center.y.floor() as usize - half + i / n,
        )
    };
    let mut dark: Vec<_> = (0..n * n)
        .map(|i| {
            let (x, y) = pixel(i);
            point((x, y)).distance(center) < 0.88 * r && white - image[y * WIDTH + x] as f64 > 38.
        })
        .collect();
    let mut marks = vec![];
    for seed in 0..dark.len() {
        if !dark[seed] {
            continue;
        }
        let group = component(&mut dark, n, seed).ok_or("clipped texture")?;
        let area = group.len() as f64;
        if area < 3. {
            continue;
        }
        if area > 0.13 * r * r {
            return Err("large interior shadow or obstruction");
        }
        let mut mean = DVec2::ZERO;
        let mut weight = 0.;
        for &k in &group {
            let p = point(pixel(k));
            let delta = white - luminance(image, p);
            mean += p * delta;
            weight += delta;
        }
        mean /= weight;
        let size = (area / std::f64::consts::PI).sqrt();
        if mean.distance(center) > 0.71 * r
            || group
                .iter()
                .any(|&k| point(pixel(k)).distance(mean) > 1.65 * size)
        {
            continue;
        }
        // A candidate needs a light moat. A streak reaching the edge or a
        // large moving shadow is unsuitable for a surface correspondence.
        let moat = (0..12)
            .filter(|&j| {
                let unit = DVec2::from_angle(j as f64 * std::f64::consts::TAU / 12.);
                luminance(image, mean + unit * (size + 1.45)) >= white - 24.
            })
            .count();
        if moat >= 11 && weight / area > 50. {
            marks.push(mean);
        }
        if marks.len() > 8 {
            return Err("ambiguous dense texture");
        }
    }
    Ok(marks)
}

pub(super) struct View {
    frame: usize,
    t: f64,
    marks: [DVec2; 3],
    normalized: [DVec2; 3],
    normals: [DVec3; 3],
}

// Intersect each calibrated pixel ray with the front of the fitted sphere.
// Work in radii, so the absolute ball size and distance scale cancel.
pub(super) fn view(cam: &Value, shape: &Shape, frame: usize, t: f64) -> Option<View> {
    let marks: [DVec2; 3] = shape.marks.as_slice().try_into().ok()?;
    let fx = cam["focal"].as_f64()?;
    let fy = cam.get("fy").map_or(Some(fx), Value::as_f64)?;
    let pp = DVec2::new(cam["cx"].as_f64()?, cam["cy"].as_f64()?);
    if !(1000.0..=2100.).contains(&fx)
        || !(0.975..=1.025).contains(&(fy / fx))
        || !(850.0..=1070.).contains(&pp.x)
        || !(480.0..=600.).contains(&pp.y)
    {
        return None;
    }
    let ray = |p: DVec2| ((p - pp) / DVec2::new(fx, fy)).extend(1.);
    let depth = (2. * (fx * fy).sqrt() / shape.minor).hypot(1.);
    let center = ray(pp + (shape.center - pp) * (1. - 1. / depth.powi(2))) * depth;
    let mut normals = [DVec3::ZERO; 3];
    for (n, m) in normals.iter_mut().zip(marks) {
        let v = ray(m).normalize();
        let discriminant = 1. - v.cross(center).length_squared();
        if !(0.3..=1.).contains(&discriminant) {
            return None;
        }
        *n = (v.dot(center) - discriminant.sqrt()) * v - center;
    }
    if (normals[1] - normals[0])
        .cross(normals[2] - normals[0])
        .length()
        < 0.13
    {
        return None;
    }
    Some(View {
        marks,
        normalized: marks.map(|p| (p - shape.center) * (2. / shape.minor)),
        normals,
        frame,
        t,
    })
}

struct Step {
    order: [usize; 3],
    angle: DVec3,
    residual: f64,
}

fn align(a: &View, b: &View) -> Option<Step> {
    if a.frame + 1 != b.frame || !(0.003..=0.0055).contains(&(b.t - a.t)) {
        return None;
    }
    let distances = |[x, y, z]: [DVec3; 3]| DVec3::new(x.distance(y), y.distance(z), z.distance(x));
    let before = distances(a.normals);
    if before.min_element() < 0.25 {
        return None;
    }
    let choices = [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ];
    let mut errors = choices.map(|order| {
        let after = distances(order.map(|i| b.normals[i]));
        ((after - before).length(), order)
    });
    errors.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
    let (error, order) = errors[0];
    if error > 0.085 || errors[1].0 - error < 0.095 {
        return None;
    }
    // A fixed image-space texture can change its inferred surface normals
    // simply because the bearing to a fast-moving ball changes. Require
    // visible motion relative to the ball after removing translation and scale.
    if (0..3)
        .filter(|&i| a.normalized[i].distance(b.normalized[order[i]]) > 0.075)
        .count()
        < 2
    {
        return None;
    }
    let basis = |[x, y, z]: [DVec3; 3]| {
        let u = (x + y + z).normalize();
        let v = u.cross(x - y).normalize();
        DMat3::from_cols(u, v, u.cross(v))
    };
    let reordered = order.map(|i| b.normals[i]);
    let transform = basis(reordered) * basis(a.normals).transpose();
    let residual = a
        .normals
        .iter()
        .zip(reordered)
        .map(|(&x, y)| (transform * x).distance(y))
        .fold(0., f64::max);
    let angle = DQuat::from_mat3(&transform).to_scaled_axis();
    if !angle.is_finite() || residual > 0.06 || !(0.095..=2.4).contains(&angle.length()) {
        return None;
    }
    Some(Step {
        order,
        angle,
        residual,
    })
}

pub(super) fn rotations(views: &[View]) -> Vec<Value> {
    let mut evidence = vec![];
    for trio in views.windows(3) {
        let (a, b, c) = (&trio[0], &trio[1], &trio[2]);
        let (Some(left), Some(right)) = (align(a, b), align(b, c)) else {
            continue;
        };
        let ratio = (b.t - a.t) / (c.t - b.t);
        if left.angle.distance(right.angle * ratio) > 0.045 + 0.1 * left.angle.length() {
            continue;
        }
        let paths = std::array::from_fn::<_, 3, _>(|i| {
            let j = left.order[i];
            let k = right.order[j];
            [
                a.marks[i].to_array(),
                b.marks[j].to_array(),
                c.marks[k].to_array(),
            ]
        });
        evidence.push(
            json!({"frame_indices":[a.frame,b.frame,c.frame],"times_s":[a.t,b.t,c.t],
            "candidate_tracks_px":paths,"camera_axes":["right","down","forward"],
            "relative_rotation_vectors_rad":[left.angle.to_array(),right.angle.to_array()],
            "max_unit_sphere_residual":left.residual.max(right.residual)}),
        );
    }
    evidence
}

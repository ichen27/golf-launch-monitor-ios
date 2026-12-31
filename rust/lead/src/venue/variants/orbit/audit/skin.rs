//! Sample the authored, two-influence skin. Include legs and shoes in the
//! crossing test, excluding the rigid hands attached to the equipment.
use super::*;
use crate::local::geometry::Binding;
use crate::motion::Body;

fn region(id: usize) -> &'static str {
    match id {
        4 => "head",
        5..=8 => "lead_arm",
        9..=12 => "trail_arm",
        13..=20 => "legs",
        _ => "torso",
    }
}
fn radial(tri: [V; 3], lo: f64, hi: f64) -> f64 {
    if tri.iter().all(|v| v.z > hi) || tri.iter().all(|v| v.z < lo) {
        return f64::INFINITY;
    }
    let mut d = f64::INFINITY;
    let mut plus = true;
    let mut minus = true;
    for i in 0..3 {
        let a = tri[i].truncate();
        let b = tri[(i + 1) % 3].truncate();
        let cross = a.perp_dot(b);
        plus &= cross > 0.;
        minus &= cross < 0.;
        let e = b - a;
        let den = e.length_squared();
        let u = if den > 0. {
            (-a.dot(e) / den).clamp(0., 1.)
        } else {
            0.
        };
        d = d.min((a + u * e).length_squared());
    }
    if plus || minus {
        0.
    } else {
        d.sqrt()
    }
}

pub(super) struct Screen {
    pub shaft: Value,
    pub floor: [Vec<f64>; 2],
    pub toe: [Vec<f64>; 2],
}
struct Skin {
    rest: Vec<(V, Binding)>,
    faces: Vec<([usize; 3], &'static str)>,
    shoes: [Vec<usize>; 2],
    inverse: [DMat4; 21],
}
impl Skin {
    fn load(prims: &[Prim<'_>]) -> Result<Self> {
        let sk = prims
            .iter()
            .find(|p| p.path == "/Golfer/Skeleton")
            .ok_or("missing skeleton")?;
        let values = numbers::<f64>(sk.get("bindTransforms")?)?;
        if values.len() != 21 * 16 {
            return Err("expected full skeleton bind matrices".into());
        }
        let inverse = std::array::from_fn(|j| DMat4::from_cols_slice(&values[16 * j..]).inverse());
        if inverse.iter().any(|m| !m.is_finite()) {
            return Err("singular bind transforms".into());
        }
        let mut rest = Vec::new();
        let mut faces = Vec::new();
        let mut shoes = [Vec::new(), Vec::new()];
        for node in prims
            .iter()
            .filter(|p| p.kind == "Mesh" && p.path.starts_with("/Golfer/"))
        {
            if node
                .fields
                .get("xformOpOrder")
                .is_some_and(|s| s.trim() != "[]")
                || node.samples.contains_key("points.timeSamples")
            {
                return Err("unexpected body mesh transform".into());
            }
            let (points, triangles) = node.shape()?;
            let weights = node.skin(points.len())?;
            let base = rest.len();
            for face in triangles.as_chunks::<3>().0 {
                let key = region(weights[face[0] as usize].ids[0]);
                faces.push((face.map(|i| base + i as usize), key));
            }
            for (p, w) in points.into_iter().zip(weights) {
                if node.path.ends_with("/Rubber") {
                    match w.ids[0] {
                        15 => shoes[0].push(rest.len()),
                        19 => shoes[1].push(rest.len()),
                        _ => {}
                    }
                }
                rest.push((V::from_array(p.map(f64::from)), w));
            }
        }
        if shoes.iter().any(Vec::is_empty)
            || faces.iter().map(|f| f.1).collect::<BTreeSet<_>>().len() != 5
        {
            return Err("missing skinned surfaces or outsole geometry".into());
        }
        Ok(Self {
            rest,
            faces,
            shoes,
            inverse,
        })
    }
    fn pose(&self, row: &Body, positions: &mut Vec<V>) -> Result<()> {
        let transforms: [DMat4; 21] = std::array::from_fn(|i| {
            DMat4::from_rotation_translation(row[i].q, row[i].p) * self.inverse[i]
        });
        positions.clear();
        for (p, w) in &self.rest {
            let [a, b] = w.ids;
            let v = transforms[a].transform_point3(*p) * w.weights[0]
                + transforms[b].transform_point3(*p) * w.weights[1];
            if !v.is_finite() {
                return Err("nonfinite skinned point".into());
            }
            positions.push(v.as_vec3().as_dvec3());
        }
        Ok(())
    }
}
pub(super) fn screen(
    nodes: &[Prim<'_>],
    body: &[Body],
    club: &[DMat4],
    [lo, hi]: [f64; 2],
    radius: f64,
    clock: Clock,
) -> Result<Screen> {
    let skin = Skin::load(nodes)?;
    let mut floor = [Vec::new(), Vec::new()];
    let mut toe = [Vec::new(), Vec::new()];
    let mut home = [V::ZERO; 2];
    let mut tips = [0; 2];
    for (i, shoe) in skin.shoes.iter().enumerate() {
        let mut best = shoe[0];
        for &j in shoe {
            if skin.rest[j].0.z > skin.rest[best].0.z {
                best = j;
            }
        }
        tips[i] = best;
    }
    let mut closest = (f64::INFINITY, 0);
    let mut hits = BTreeMap::<(&str, &str), BTreeSet<usize>>::new();
    let mut points = Vec::with_capacity(skin.rest.len());
    for (k, (joints, transform)) in body.iter().zip(club).enumerate() {
        skin.pose(joints, &mut points)?;
        for (i, shoe) in skin.shoes.iter().enumerate() {
            floor[i].push(
                shoe.iter()
                    .map(|&j| points[j].y)
                    .fold(f64::INFINITY, f64::min),
            );
            let tip = points[tips[i]].with_y(0.);
            if k == 0 {
                home[i] = tip;
            }
            toe[i].push(home[i].distance(tip));
        }
        let inverse = transform.inverse();
        for p in &mut points {
            *p = inverse.transform_point3(*p);
        }
        for &(ids, region) in &skin.faces {
            let tri = ids.map(|id| points[id]);
            if region == "head" {
                let d = radial(tri, lo, hi) - radius;
                if d < closest.0 {
                    closest = (d, k);
                }
            }
            if let Some(z) = crossing(tri, lo, hi) {
                let kind = if z >= -0.15 { "handle" } else { "exposed" };
                hits.entry((region, kind)).or_default().insert(k);
                if !region.ends_with("_arm")
                    || WRISTS
                        .iter()
                        .all(|v| (0.001 * *v).distance(z * V::Z) > 0.08)
                {
                    hits.entry((region, "distal")).or_default().insert(k);
                }
            }
        }
    }
    let mut shaft = json!({});
    let mut detail = json!({});
    for kind in ["exposed", "handle", "distal"] {
        let mut all = BTreeSet::new();
        for (&(region, key), keys) in &hits {
            if key == kind {
                all.extend(keys.iter().copied());
                detail[region][key] = json!(clock.runs(keys));
            }
        }
        shaft[kind] = json!({"keys":all.len(),"runs":clock.runs(&all)});
    }
    let mut min = Value::Null;
    if closest.0.is_finite() {
        min = clock.sample(closest.1 as f64);
        min["mm"] = json!(closest.0 * 1000.);
    }
    shaft["head_clearance"] = json!({"radius_mm":radius*1000.,"min":min,"definition":"Conservative radial margin to golfer head triangles at authored keys. Uses the widest shaft or grip radius throughout and full XY projections of triangles overlapping shaft Z. A nonpositive value is a warning, not proof of contact. Excludes the clubhead and between-key motion."});
    shaft["by_region"] = detail;
    shaft["definition"]=json!("Shaft centreline against skinned golfer triangles at every authored key. Excludes rigid grip hands. Distal excludes arm hits within 80 mm of a wrist anchor. No shaft radius or between-key sweep.");
    Ok(Screen { shaft, floor, toe })
}

#[test]
fn projected_margin_covers_degenerate_edges_and_unbounded_segments() {
    assert_eq!(radial([V::X, V::Y, -V::X - V::Y], -0.1, 0.1), 0.);
    assert_eq!(radial([V::X; 3], -0.1, 0.1), 1.);
    assert!(radial([V::Z; 3], -0.1, 0.1).is_infinite());
}

#[test]
fn head_screen_handles_edges_vertices_and_partial_local_overlap() {
    let a = V::new(-1., -1., 0.);
    let b = V::new(1., -1., 0.);
    let c = V::Y;
    let d = V::new(-1., 0.2, 0.);
    let e = V::new(1., 0.2, 0.);
    for (tri, distance) in [
        ([a, b, c], 0.),
        ([a, c, b], 0.),
        ([d, e, c], 0.2),
        (
            [
                V::new(0.3, 0.4, 0.),
                V::new(1., 0.4, 0.),
                V::new(0.3, 1., 0.),
            ],
            0.5,
        ),
        ([d, e, e], 0.2),
        ([V::new(1., 1., 0.); 3], 2_f64.sqrt()),
    ] {
        assert!((radial(tri, -1., 0.) - distance).abs() < 1e-12);
    }
    assert_eq!(
        radial([a, b, c].map(|p| p - 2. * V::Z), -1., 0.),
        f64::INFINITY
    );
    let club = DMat4::from_cols(
        (-V::Z).extend(0.),
        V::Y.extend(0.),
        V::X.extend(0.),
        V::new(5., 2., 6.).extend(1.),
    );
    let tri = [V::new(4.5, 1., 7.), V::new(4.5, 1., 5.), V::new(6., 3., 6.)]
        .map(|p| club.inverse().transform_point3(p));
    assert_eq!(radial(tri, -0.6, -0.4) - 0.015, -0.015);
    assert_eq!(radial(tri, -2., -1.), f64::INFINITY);
}

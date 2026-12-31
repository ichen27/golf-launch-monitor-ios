//! Skin two-influence garments and classify handle and shaft crossings.
//! Intersect the club's local axis with triangles in the posed body mesh.
use super::*;
use crate::{
    local::geometry::{prims, Binding},
    pilot::tool::usdcat,
};
pub struct Garment {
    points: Vec<([V; 2], Binding)>,
    pub triangles: Vec<([usize; 3], usize)>,
    pub shoes: Vec<usize>,
}
pub fn crossing([a, b, c]: [V; 3], lo: f64, hi: f64) -> Option<f64> {
    for j in [0, 1] {
        if (a[j] >= 0.) == (b[j] >= 0.) && (a[j] >= 0.) == (c[j] >= 0.) {
            return None;
        }
    }
    let cross = |p: V, q: V| p.x * q.y - p.y * q.x;
    let w = V::new(cross(b, c), cross(c, a), cross(a, b));
    let d = w.element_sum();
    if d.abs() <= 1e-12 {
        return None;
    }
    let f = w / d;
    let z = f.dot(V::new(a.z, b.z, c.z));
    (f.min_element() >= -1e-7 && (lo..=hi).contains(&z)).then_some(z)
}
impl Garment {
    pub fn open(path: &Path, validate_side: Option<bool>) -> Result<Self> {
        let data = usdcat(path, None)?;
        Self::read(&data, validate_side)
    }
    pub fn read(data: &str, validate_side: Option<bool>) -> Result<Self> {
        let objects = prims(data)?;
        let skeleton = objects
            .iter()
            .find(|p| p.path == "/Golfer/Skeleton")
            .ok_or("missing golfer skeleton")?;
        let mut bind = rig::bind::rest(skeleton)?;
        for j in 1..21 {
            bind[j] += bind[PARENT[j]];
        }
        let mut points = vec![];
        let mut triangles = vec![];
        let mut shoes = vec![];
        let mut meshes = 0;
        let mut glove = false;
        let mut seen = [false; 3];
        for p in objects
            .iter()
            .filter(|p| p.kind == "Mesh" && p.path.starts_with("/Golfer/"))
        {
            if p.fields.contains_key("xformOpOrder") || p.samples.contains_key("points.timeSamples")
            {
                return Err("expected static rest geometry".into());
            }
            let (raw, faces) = p.shape()?;
            let skin = p.skin(raw.len())?;
            let base = points.len();
            let name = p.path.rsplit('/').next().unwrap();
            if name == "White" {
                glove = true;
                if let Some(lefty) = validate_side {
                    let (a, b) = if lefty { (11, 7) } else { (7, 11) };
                    if !skin.iter().any(|w| w.ids.contains(&a))
                        || skin.iter().any(|w| w.ids.contains(&b))
                    {
                        return Err("wrong glove side".into());
                    }
                }
            }
            for &[a, b, c] in faces.as_chunks::<3>().0 {
                let group = match skin[a as usize].ids[0] {
                    0..=3 => 0,
                    4 => 1,
                    6 | 7 | 10 | 11 => 2,
                    _ => continue,
                };
                seen[group] = true;
                triangles.push(([a, b, c].map(|x| base + x as usize), group));
            }
            for (x, w) in raw.into_iter().zip(skin) {
                if (w.weights.iter().sum::<f64>() - 1.).abs() >= 1e-5 {
                    return Err("skin weights do not sum to one".into());
                }
                if matches!(name, "White" | "Rubber" | "Canvas") && matches!(w.ids[0], 15 | 19) {
                    shoes.push(points.len());
                }
                let v = V::from_array(x.map(f64::from));
                points.push((w.ids.map(|j| v - bind[j]), w));
            }
            meshes += 1;
        }
        if triangles.is_empty()
            || validate_side.is_some()
                && (meshes < 8 || shoes.is_empty() || !glove || seen.contains(&false))
        {
            return Err("body meshes or glove missing".into());
        }
        Ok(Self {
            points,
            triangles,
            shoes,
        })
    }
    pub fn pose(&self, p: &Body, r: &World) -> Vec<V> {
        self.points
            .iter()
            .map(|(rel, b)| {
                let apply = |i: usize| {
                    let k = b.ids[i];
                    (r[k] * rel[i] + p[k]) * b.weights[i]
                };
                apply(0) + apply(1)
            })
            .collect()
    }
    pub fn clear(&self, root: V, world: &World, center: V, axes: M, length: f64) -> bool {
        let positions = rig::positions(root, world);
        let mut posed = self.pose(&positions, world);
        for v in &mut posed {
            *v = axes.transpose() * (*v - center);
        }
        !self
            .triangles
            .iter()
            .any(|(ids, _)| crossing(ids.map(|i| posed[i]), 0.096 - length, 0.101).is_some())
    }
}

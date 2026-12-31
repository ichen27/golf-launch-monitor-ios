//! Mesh depth at the held finish. All authored faces are opaque and two-sided.
use super::{Camera, Result, V};
use std::ops::Range;
pub type Face = [V; 3];

fn hit([a, b, c]: Face, origin: V, ray: V) -> Option<f64> {
    let e = b - a;
    let f = c - a;
    let h = ray.cross(f);
    let det = e.dot(h);
    if det.abs() <= 1e-12 {
        return None;
    }
    let delta = origin - a;
    let q = delta.cross(e);
    let u = delta.dot(h) / det;
    let v = ray.dot(q) / det;
    if u < -1e-9 || v < -1e-9 || u + v > 1. + 1e-9 {
        return None;
    }
    Some(f.dot(q) / det)
}

struct Node {
    lo: V,
    hi: V,
    span: Range<usize>,
    children: Option<Box<[Node; 2]>>,
}

impl Node {
    fn build(faces: &mut [Face], start: usize) -> Self {
        let mut lo = V::splat(f64::INFINITY);
        let mut hi = -lo;
        for &p in faces.iter().flatten() {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        let span = start..start + faces.len();
        let children = if faces.len() <= 12 {
            None
        } else {
            let i = (hi - lo).max_position();
            let center = |f: &Face| f[0][i] + f[1][i] + f[2][i];
            let mid = faces.len() / 2;
            faces.select_nth_unstable_by(mid, |a, b| center(a).total_cmp(&center(b)));
            let (a, b) = faces.split_at_mut(mid);
            Some(Box::new([
                Self::build(a, start),
                Self::build(b, start + mid),
            ]))
        };
        Self {
            lo,
            hi,
            span,
            children,
        }
    }

    fn blocks(&self, faces: &[Face], origin: V, ray: V) -> bool {
        let (mut near, mut far) = (0_f64, 1_f64);
        for i in 0..3 {
            if ray[i] == 0. {
                if origin[i] < self.lo[i] || origin[i] > self.hi[i] {
                    return false;
                }
            } else {
                let a = (self.lo[i] - origin[i]) / ray[i];
                let b = (self.hi[i] - origin[i]) / ray[i];
                near = near.max(a.min(b));
                far = far.min(a.max(b));
                if near > far {
                    return false;
                }
            }
        }
        if let Some(nodes) = &self.children {
            return nodes.iter().any(|n| n.blocks(faces, origin, ray));
        }
        faces[self.span.clone()]
            .iter()
            .any(|&tri| hit(tri, origin, ray).is_some_and(|t| t > 1e-9 && t < 1. - 1e-9))
    }

    fn height(&self, faces: &[Face], point: V) -> Option<f64> {
        if point.x < self.lo.x || point.x > self.hi.x || point.y < self.lo.y || point.y > self.hi.y
        {
            return None;
        }
        if let Some(nodes) = &self.children {
            return nodes
                .iter()
                .filter_map(|n| n.height(faces, point))
                .reduce(f64::max);
        }
        faces[self.span.clone()]
            .iter()
            .filter_map(|&tri| hit(tri, point, V::Z))
            .reduce(f64::max)
    }
}

pub struct Geometry {
    faces: Vec<Face>,
    root: Node,
}
impl Geometry {
    pub fn new(mut faces: Vec<Face>) -> Self {
        let root = Node::build(&mut faces, 0);
        Self { root, faces }
    }

    pub fn range_ground(&self, p: V) -> Option<f64> {
        self.root.height(&self.faces, p.with_z(0.))
    }

    pub fn unobstructed(&self, cam: &Camera, p: V) -> bool {
        let eye = cam.world.w_axis.truncate();
        cam.inverse.transform_point3(p).z < 0. && !self.root.blocks(&self.faces, eye, p - eye)
    }

    /// Visual approximation only. Intersect the descending ball with the
    /// range mesh, then drape the original level-ground bounce over the turf.
    pub fn range_path(&self, path: &[V], origin: V, radius: f64, old: usize) -> Result<Vec<V>> {
        let descent = path.get(..=old).ok_or("invalid level landing")?;
        let peak = descent
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.z.total_cmp(&b.1.z))
            .ok_or("empty flight")?
            .0;
        let first = (peak..=old)
            .find(|&i| {
                self.range_ground(path[i])
                    .is_some_and(|z| path[i].z <= z + radius)
            })
            .ok_or("no range contact before the level-ground bounce")?;
        let mut output = path[..first].to_vec();
        let delta = path[first] - path[old];
        for (k, &p) in path[old..].iter().enumerate() {
            let q = p + delta;
            let z = self
                .range_ground(q)
                .ok_or("rollout leaves the range turf")?;
            let clearance = if k == 0 { 0. } else { (p.z - origin.z).max(0.) };
            output.push(q.with_z(z + radius + clearance));
        }
        Ok(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DMat4;
    fn plane(z: f64) -> Geometry {
        let [a, b, c, d] = [
            V::new(-1., -1., z),
            V::new(1., -1., z),
            V::new(1., 1., z),
            V::new(-1., 1., z),
        ];
        Geometry::new(vec![[a, b, c], [a, c, d]])
    }
    #[test]
    fn depth_is_two_sided_and_blocks_only_before_the_ball() {
        let tri = [
            V::new(-1., -1., -2.),
            V::new(1., -1., -2.),
            V::new(0., 1., -2.),
        ];
        assert_eq!(hit(tri, V::ZERO, -V::Z * 4.), Some(0.5));
        assert_eq!(
            hit([tri[2], tri[1], tri[0]], V::ZERO, -V::Z * 4.),
            Some(0.5)
        );
        assert_eq!(hit(tri, V::ZERO, V::X), None);
        let camera = Camera::new(DMat4::IDENTITY, [960, 540], 1., [1., 1.]).unwrap();
        let points = [-V::Z * 4., -V::Z, V::new(3., 0., -4.), V::Z];
        assert_eq!(
            points.map(|p| plane(-2.).unobstructed(&camera, p)),
            [false, true, true, false]
        );
        assert_eq!(
            points.map(|p| Geometry::new(vec![]).unobstructed(&camera, p)),
            [true, true, true, false]
        );
    }
    #[test]
    fn retains_bounce_over_raised_turf() {
        let path = [0., 1., 0.5, 0.25, 0., 0.1, 0.]
            .into_iter()
            .enumerate()
            .map(|(i, z)| V::new(0.1 * i as f64, 0., z + 0.02))
            .collect::<Vec<_>>();
        let turf = plane(0.3);
        let result = turf.range_path(&path, path[0], 0.02, 4).unwrap();
        assert_eq!(result.len(), 6);
        for (i, z) in [0.02, 1.02, 0.52, 0.32, 0.42, 0.32].into_iter().enumerate() {
            assert!(
                (result[i].z - z).abs() < 1e-10 && (result[i].x - i as f64 * 0.1).abs() < 1e-10
            );
        }
        assert_eq!(turf.range_ground(5. * V::X), None);
    }
}

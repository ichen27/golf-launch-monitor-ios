//! Static mesh reader for the reviewed NativeSweep rooms. OpenUSD resolves all
//! references. Vertices are float32 in the set and float64 in world space.
use super::{Room, Surface, HOME_WALL_CENTER, HOME_WALL_SIZE, IMPACT, R, V};
use glam::DMat4;
use std::{fs, path::Path, process::Command, str::FromStr};

fn numbers<T: FromStr>(s: &str) -> Result<Vec<T>, String> {
    s.split([',', '(', ')', '[', ']', ' ', '\t'])
        .filter(|t| !t.is_empty())
        .map(|x| {
            x.parse()
                .map_err(|_| "invalid numeric USD attribute".into())
        })
        .collect()
}

fn property<'a>(source: &'a str, prefix: &str) -> Result<&'a str, String> {
    source
        .lines()
        .find_map(|s| s.trim().strip_prefix(prefix))
        .ok_or_else(|| format!("missing room attribute {prefix}"))
}

pub(super) fn reference(file: &Path) -> Result<Vec<V>, String> {
    let views = fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let (_, shot) = views
        .split_once("over \"ShotBall\"")
        .ok_or("missing room ball")?;
    let (_, positions) = shot
        .split_once("double3 xformOp:translate.timeSamples = {")
        .ok_or("missing ball motion")?;
    let mut samples = Vec::with_capacity(49);
    for line in positions
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .take(49)
    {
        let (tick, point) = line.split_once(':').ok_or("invalid address key")?;
        if tick.parse::<usize>().ok() != Some(IMPACT + samples.len()) {
            return Err("nonconsecutive room keys".into());
        }
        let xyz: [f64; 3] = numbers(point)?
            .try_into()
            .map_err(|_| "invalid address vector")?;
        let p = V::from_array(xyz);
        if !p.is_finite() {
            return Err("nonfinite address vector".into());
        }
        samples.push(p);
    }
    if samples.len() != 49 {
        return Err("short room reference".into());
    }
    Ok(samples)
}

#[derive(Clone, Copy)]
pub(super) struct Bounds {
    pub(super) lo: V,
    pub(super) hi: V,
}
impl Bounds {
    fn of(points: &[V]) -> Self {
        let mut lo = V::splat(f64::INFINITY);
        let mut hi = -lo;
        for &p in points {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        Self { lo, hi }
    }
    fn near(self, center: V, radius: f64) -> bool {
        center.cmpge(self.lo - radius).all() && center.cmple(self.hi + radius).all()
    }
    pub(super) fn swept(self, a: V, b: V) -> bool {
        (a.max(b) + R).cmpgt(self.lo).all() && (a.min(b) - R).cmplt(self.hi).all()
    }
}

struct Triangle {
    corners: [V; 3],
    bounds: Bounds,
}

impl Triangle {
    fn new(corners: [V; 3]) -> Self {
        Self {
            bounds: Bounds::of(&corners),
            corners,
        }
    }

    // Include edges and vertices. Degenerate triangles can still have an edge.
    fn distance_squared(&self, p: V) -> f64 {
        let [a, b, c] = self.corners;
        let cross = (b - a).cross(c - a);
        let norm = cross.length();
        let normal = cross / norm.max(1e-16);
        let mut inside = norm > 1e-14;
        let mut edge_distance = f64::INFINITY;
        for (u, v) in [(a, b), (b, c), (c, a)] {
            let edge = v - u;
            let offset = p - u;
            inside &= edge.cross(offset).dot(normal) >= 0.;
            let f = (offset.dot(edge) / edge.length_squared().max(1e-16)).clamp(0., 1.);
            edge_distance = edge_distance.min((offset - edge * f).length_squared());
        }
        if inside {
            (p - a).dot(normal).powi(2)
        } else {
            edge_distance
        }
    }
}

fn distance(center: V, triangles: &[&Triangle]) -> f64 {
    triangles
        .iter()
        .map(|t| t.distance_squared(center))
        .fold(f64::INFINITY, f64::min)
        .sqrt()
}

pub(super) struct Mesh {
    pub name: String,
    pub bounds: Bounds,
    triangles: Option<Vec<Triangle>>,
}

impl Mesh {
    fn read(text: &str, matrix: DMat4) -> Result<Self, String> {
        let (name, body) = text.split_once('"').ok_or("missing USD mesh name")?;
        let points: Vec<f32> = numbers(property(body, "point3f[] points = ")?)?;
        let (points, remainder) = points.as_chunks::<3>();
        if points.is_empty() || !remainder.is_empty() {
            return Err("invalid room mesh vertex array".into());
        }
        let vertices = points
            .iter()
            .map(|p| matrix.transform_point3(V::from_array(p.map(f64::from))))
            .collect::<Vec<_>>();
        if !vertices.iter().all(|v| v.is_finite()) {
            return Err("nonfinite mesh geometry".into());
        }
        let counts: Vec<usize> = numbers(property(body, "int[] faceVertexCounts = ")?)?;
        let ids: Vec<usize> = numbers(property(body, "int[] faceVertexIndices = ")?)?;
        if ids.iter().any(|&i| i >= vertices.len()) {
            return Err("room mesh index out of bounds".into());
        }
        // Lights and furniture have decorative n-gons. Use their bounds
        // for obstruction checks and fail if the ball approaches one.
        let supported = counts.iter().all(|&n| n <= 4);
        let mut ids = ids.as_slice();
        let mut triangles = Vec::with_capacity(counts.len());
        for n in counts {
            if n < 3 || ids.len() < n {
                return Err("invalid room face".into());
            }
            if !supported {
                ids = &ids[n..];
                continue;
            }
            for i in 1..n - 1 {
                triangles.push(Triangle::new([
                    vertices[ids[0]],
                    vertices[ids[i]],
                    vertices[ids[i + 1]],
                ]));
            }
            ids = &ids[n..];
        }
        if !ids.is_empty() || (supported && triangles.is_empty()) {
            return Err("invalid mesh index count".into());
        }
        Ok(Self {
            name: name.into(),
            bounds: Bounds::of(&vertices),
            triangles: supported.then_some(triangles),
        })
    }

    fn neighbors(&self, center: V, radius: f64) -> Result<Vec<&Triangle>, String> {
        Ok(self
            .triangles
            .as_ref()
            .ok_or_else(|| format!("unsupported contact topology for {}", self.name))?
            .iter()
            .filter(|tri| tri.bounds.near(center, radius))
            .collect())
    }
}

fn meshes(source: &str) -> Result<Vec<Mesh>, String> {
    // The pinned export has one static parent transform and no per-object
    // transforms. USD writes row vectors, so the rows become glam columns.
    if source.matches("xformOp:").count() != 2
        || !source.contains("xformOpOrder = [\"xformOp:transform\"]")
        || source.contains(".timeSamples")
    {
        return Err("expected one static room transform".into());
    }
    let values = numbers::<f64>(property(source, "matrix4d xformOp:transform = ")?)?;
    let matrix = DMat4::from_cols_array(&values.try_into().map_err(|_| "invalid room transform")?);
    if !matrix.is_finite() || matrix.determinant().abs() < 1e-12 {
        return Err("invalid room matrix".into());
    }
    source
        .split("def Mesh \"")
        .skip(1)
        .map(|body| Mesh::read(body, matrix))
        .collect()
}

pub(super) fn at(path: &[V], tick: f64) -> V {
    let k = tick - IMPACT as f64;
    let i = k.floor() as usize;
    let f = k - i as f64;
    if f == 0. {
        path[i]
    } else {
        path[i] * (1. - f) + path[i + 1] * f
    }
}

impl Room {
    pub(super) fn load(views: &Path, surface: Surface, reference: Vec<V>) -> Result<Self, String> {
        let output = Command::new("usdcat")
            .args(["--flatten", "--mask", "/World/Venue/Set/Objects"])
            .arg(views)
            .output()
            .map_err(|e| format!("native OpenUSD usdcat: {e}"))?;
        if !output.status.success() {
            return Err(format!(
                "failed to read room: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
        let objects = meshes(std::str::from_utf8(&output.stdout).map_err(|e| e.to_string())?)?;
        let floor = objects
            .iter()
            .filter(|m| m.name.starts_with(surface.floor))
            .map(|m| m.bounds.hi.z)
            .reduce(f64::max)
            .ok_or("missing room floor")?;
        if surface.barrier == "Padded_practice_wall" {
            let center = V::from_array(HOME_WALL_CENTER);
            let half = V::from_array(HOME_WALL_SIZE) * 0.5;
            for m in &objects {
                let overlap = (center + half).min(m.bounds.hi) - (center - half).max(m.bounds.lo);
                if overlap.min_element() > 1e-6 {
                    return Err(format!("practice wall intersects {}", m.name));
                }
            }
        }
        Ok(Self {
            surface,
            objects,
            floor,
            reference,
        })
    }

    // The reviewed shots move less than one radius in 1/16 of a frame.
    // Refine inside that bracket against nearby mesh faces only.
    pub(super) fn first_hit<'a>(&'a self, path: &[V]) -> Result<(f64, &'a Mesh), String> {
        self.hit_radius(path, R)
    }
    fn hit_radius<'a>(&'a self, path: &[V], radius: f64) -> Result<(f64, &'a Mesh), String> {
        if path.len() != 49 || path.windows(2).any(|p| p[0].distance(p[1]) >= 16. * radius) {
            return Err("missing or undersampled indoor flight".into());
        }
        for k in 1..=48 * 16 {
            let t = IMPACT as f64 + k as f64 / 16.;
            let pos = at(path, t);
            let mut earliest: Option<(f64, &Mesh)> = None;
            for m in self.objects.iter().filter(|m| m.bounds.near(pos, radius)) {
                let near = m.neighbors(pos, radius)?;
                if distance(pos, &near) > radius {
                    continue;
                }
                let (mut a, mut b) = (t - 1. / 16., t);
                for _ in 0..16 {
                    let mid = (a + b) * 0.5;
                    if distance(at(path, mid), &near) <= radius {
                        b = mid;
                    } else {
                        a = mid;
                    }
                }
                if earliest.is_none_or(|(time, mesh)| b < time || (b == time && m.name < mesh.name))
                {
                    earliest = Some((b, m));
                }
            }
            if let Some(hit) = earliest {
                return Ok(hit);
            }
        }
        Err("no barrier within first 48 frames".into())
    }

    pub(super) fn wall(&self, path: &[V]) -> Result<(f64, V), String> {
        self.wall_radius(path, R)
    }
    pub(super) fn wall_radius(&self, path: &[V], radius: f64) -> Result<(f64, V), String> {
        let (tick, mesh) = self.hit_radius(path, radius)?;
        if self.surface.barrier == "Padded_practice_wall" {
            let center = V::from_array(HOME_WALL_CENTER);
            let half = V::from_array(HOME_WALL_SIZE) * 0.5;
            let front = center.x - half.x - radius;
            if path[0].x >= front || at(path, tick).x <= front {
                return Err("practice wall must intercept the ball before furniture".into());
            }
            let (mut a, mut b) = (IMPACT as f64, tick);
            for _ in 0..32 {
                let mid = (a + b) * 0.5;
                if at(path, mid).x < front {
                    a = mid;
                } else {
                    b = mid;
                }
            }
            let offset = (at(path, b) - center).abs();
            if offset.y > half.y - radius || offset.z > half.z - radius {
                return Err("shot misses the padded panel".into());
            }
            Ok((b, -V::X))
        } else {
            if mesh.name != self.surface.barrier {
                return Err(format!("unexpected obstacle {}", mesh.name));
            }
            // The screen bows. Evaluate the outward local distance gradient
            // at the sphere centre using the same faces for both probes.
            let center = at(path, tick);
            let near = mesh.neighbors(center, radius)?;
            let normal = V::from_array([V::X, V::Y, V::Z].map(|axis| {
                distance(center + axis * 1e-6, &near) - distance(center - axis * 1e-6, &near)
            }));
            if !normal.is_finite() || normal.length() < 1e-8 {
                return Err("undefined screen normal".into());
            }
            Ok((tick, normal.normalize()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sphere_distance_interior_edge_vertex_and_degenerate_face() {
        let triangle = Triangle::new([V::ZERO, V::X, V::Y]);
        assert_eq!(triangle.distance_squared(V::new(0.1, 0.2, -2.)), 4.);
        assert_eq!(triangle.distance_squared(V::new(0.25, -1., 2.)), 5.);
        assert_eq!(triangle.distance_squared(V::new(-2., -1., 0.)), 5.);
        let edge = Triangle::new([V::ZERO, V::X, V::ZERO]);
        assert_eq!(edge.distance_squared(V::new(0.25, 1., 0.)), 1.);
        let swept = Bounds::of(&[V::ZERO, V::ONE]);
        assert!(swept.swept(-V::X, V::X * 2.));
        assert!(!swept.swept(V::Y * 2., V::Y * 3.));
    }

    #[test]
    fn applies_world_transform_and_triangulates_convex_quads_only() {
        let source = r#"matrix4d xformOp:transform = ((1,0,0,0),(0,1,0,0),(0,0,1,0),(2,3,4,1))
uniform token[] xformOpOrder = ["xformOp:transform"]
def Mesh "Screen"
{
    int[] faceVertexCounts = [4]
    int[] faceVertexIndices = [0,1,2,3]
    point3f[] points = [(0,0,0),(1,0,0),(1,1,0),(0,1,0)]
}"#;
        let parts = meshes(source).unwrap();
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].triangles.as_ref().unwrap().len(), 2);
        assert_eq!(parts[0].bounds.lo, V::new(2., 3., 4.));
        assert_eq!(parts[0].bounds.hi, V::new(3., 4., 4.));
        assert!(meshes(&source.replace("[4]", "[5]")).is_err());
        assert!(meshes(&source.replace("2,3]", "2,4]")).is_err());
        assert!(meshes(&source.replace("points =", "points.timeSamples =")).is_err());
    }
}

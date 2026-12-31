//! Synthetic collision evidence in the grip frame of the rendered right-handed
//! club. These are undeformed visual meshes for first contact.
//! Distance is to the nearest skin, minus the ball radius. Follow it from
//! outside to the first zero. Deep penetration requires a solid model.
use crate::video_club::assets;
use glam::DMat3;
use glam::DVec3 as V;

mod cases;

#[cfg(test)]
mod tests;

pub const RADIUS_M: f64 = 0.04267 / 2.;

#[derive(Debug, Clone, Copy)]
pub struct Contact {
    pub surface: &'static str,
    pub point_local_m: V,
    /// From the material point toward the center, including at a sharp edge.
    pub normal_local: V,
    pub separation_m: f64,
    /// Coordinates of the actual nearest surface point in the face frame,
    /// even when the point is off the face plane.
    pub toe_mm: f64,
    pub high_mm: f64,
    /// Height of the material point along the shaft from the socket datum.
    pub along_shaft_mm: Option<f64>,
}

pub struct Club {
    axes: DMat3,
    center: V,
    socket_z: f64,
    driver: bool,
    rim: Vec<V>,
    batches: Vec<Batch>,
}

#[derive(Clone, Copy)]
struct Triangle {
    a: V,
    b: V,
    c: V,
    normal: V,
    part: &'static str,
}

fn segment(p: V, a: V, b: V) -> V {
    let d = b - a;
    a + d * ((p - a).dot(d) / d.length_squared()).clamp(0., 1.)
}

impl Triangle {
    fn closest(&self, p: V) -> V {
        let Self {
            a, b, c, normal: n, ..
        } = *self;
        let q = p - n * (p - a).dot(n);
        // Inside the projected triangle. Otherwise the closest point lies
        // on one of the three closed segments, including their endpoints.
        let mut best = None;
        for (x, y) in [(a, b), (b, c), (c, a)] {
            if (y - x).cross(q - x).dot(n) < 0. {
                let s = segment(p, x, y);
                if best.is_none_or(|v: V| s.distance_squared(p) < v.distance_squared(p)) {
                    best = Some(s)
                }
            }
        }
        best.unwrap_or(q)
    }
}

/// Each small group spans neighbouring polygons on a ring. Box distance
/// provides a conservative lower bound even on the long shaft.
struct Batch {
    min: V,
    max: V,
    triangles: Vec<Triangle>,
}

// The four rim sectors are named by sampling angle around the rendered
// perimeter. Sector boundaries are a labeling convention, not a face crop.
fn edge(index: usize, n: usize) -> &'static str {
    ["heel_edge", "top_edge", "toe_edge", "leading_edge"][((index + n / 8) / (n / 4)) % 4]
}

impl Club {
    pub fn new(id: &str) -> Result<Self, String> {
        let name = match id {
            "tsi3" | "stealth_plus" => "Driver",
            "pro241" => "7i",
            _ => return Err("unsupported visual head".into()),
        };
        let (center, rows) = assets::face(name, false)?;
        let mut club = Self {
            axes: rows.transpose(),
            center,
            socket_z: 0.1 - assets::spec(name)?.shaft_span_m,
            driver: name == "Driver",
            rim: Vec::new(),
            batches: Vec::new(),
        };
        for mesh in assets::head(name, false)?
            .into_iter()
            .chain(assets::shaft(name)?)
        {
            match mesh.name {
                "Face" => club.rim = mesh.points.clone(),
                "Blade" => club.rim = mesh.points[..40].to_vec(),
                _ => {}
            }
            // Painted/raised decorative grooves and grip thread are omitted
            // so they cannot create a fictitious boundary on the face.
            if !matches!(mesh.name, "Grooves" | "Winding") {
                club.add_mesh(mesh)?
            }
        }
        if club.rim.len() != if club.driver { 48 } else { 40 } {
            return Err("unexpected club perimeter".into());
        }
        Ok(club)
    }
    /// Columns are the face normal, heelward tangent, and upward tangent.
    pub fn face_axes(&self) -> DMat3 {
        self.axes
    }
    pub fn guide(&self) -> (Vec<[f64; 2]>, [[f64; 2]; 2]) {
        let project = |p: V| {
            let local = self.axes.transpose() * (p - self.center) * 1000.;
            [-local.y, local.z]
        };
        (
            self.rim.iter().copied().map(project).collect(),
            [0., 0.25].map(|t| project(V::Z * (self.socket_z + t))),
        )
    }
    #[cfg(test)]
    pub fn face_center(&self) -> V {
        self.center
    }

    fn add_mesh(&mut self, mesh: assets::Mesh) -> Result<(), String> {
        // gear::band enumerates front to back and heel, top, toe, bottom.
        // Preserve the narrow front bevel of the iron as a distinct edge.
        for (block, faces) in mesh.faces.chunks(12).enumerate() {
            let mut batch = Batch {
                min: V::splat(f64::INFINITY),
                max: V::splat(f64::NEG_INFINITY),
                triangles: Vec::new(),
            };
            for (j, f) in faces.iter().enumerate() {
                let i = block * 12 + j;
                let part = match mesh.name {
                    "Face" => "face",
                    "Blade" if f.len() == 40 && f[0] == 0 => "face",
                    "Blade" if i < 40 => edge(i, 40),
                    "Blade" if i < 80 => match edge(i, 40) {
                        "leading_edge" => "sole",
                        other => other,
                    },
                    "Blade" | "Rim" | "Cavity" | "Inset" => "back",
                    "Crown" if f.len() == 48 => "back",
                    "Crown" | "Trim" => match edge(i, 48) {
                        "top_edge" => "crown",
                        "leading_edge" => "sole",
                        other => other,
                    },
                    "Tube" => "shaft",
                    "Hosel" | "Ferrule" | "Band" => "hosel",
                    "Grip" | "Butt" | "Ring" => "grip",
                    _ => return Err(format!("unknown club surface {}", mesh.name)),
                };
                // Triangle fan is also correct for the planar convex caps.
                let a = mesh.points[f[0]];
                for pair in f[1..].windows(2) {
                    let b = mesh.points[pair[0]];
                    let c = mesh.points[pair[1]];
                    let Some(normal) = (b - a).cross(c - a).try_normalize() else {
                        continue;
                    };
                    let mut region = part;
                    // Back-facing panels within 45 degrees of the rear axis
                    // belong to the back even when their ring reaches the top.
                    if mesh.name == "Crown"
                        && normal.dot(self.axes.x_axis) < -std::f64::consts::FRAC_1_SQRT_2
                    {
                        region = "back"
                    }
                    batch.min = batch.min.min(a).min(b).min(c);
                    batch.max = batch.max.max(a).max(b).max(c);
                    batch.triangles.push(Triangle {
                        a,
                        b,
                        c,
                        normal,
                        part: region,
                    });
                }
            }
            if !batch.triangles.is_empty() {
                self.batches.push(batch)
            }
        }
        Ok(())
    }

    /// Measure every point in the rigid local frame, including off-face
    /// approaches and misses. Positive separation means a gap to the skin.
    pub fn nearest(&self, ball_center_local_m: V) -> Result<Contact, String> {
        let p = ball_center_local_m;
        if !p.is_finite() {
            return Err("invalid ball center".into());
        }
        let mut best = f64::INFINITY;
        let mut found = None;
        for batch in &self.batches {
            if p.distance_squared(p.clamp(batch.min, batch.max)) > best {
                continue;
            }
            for tri in &batch.triangles {
                let q = tri.closest(p);
                let d = p.distance_squared(q);
                if d < best {
                    best = d;
                    found = Some((tri, q));
                }
            }
        }
        let (tri, q) = found.ok_or("no finite surface distance")?;
        let v = self.axes.transpose() * (q - self.center);
        let mut surface = tri.part;
        // On a front rim the face and its neighbouring band tie. Use the
        // physical rim itself, not a threshold on the ball-center offset.
        if v.x.abs() < 1e-9 && !matches!(surface, "shaft" | "hosel" | "grip") {
            for (i, &a) in self.rim.iter().enumerate() {
                let b = self.rim[(i + 1) % self.rim.len()];
                if q.distance_squared(segment(q, a, b)) < 1e-18 {
                    surface = edge(i, self.rim.len());
                    break;
                }
            }
        }
        Ok(Contact {
            surface,
            point_local_m: q,
            normal_local: (p - q).try_normalize().unwrap_or(tri.normal),
            separation_m: best.sqrt() - RADIUS_M,
            toe_mm: -v.y * 1000.,
            high_mm: v.z * 1000.,
            along_shaft_mm: matches!(surface, "shaft" | "hosel" | "grip")
                .then_some((q.z - self.socket_z) * 1000.),
        })
    }
}

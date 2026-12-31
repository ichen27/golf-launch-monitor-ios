//! Geometry controls, independent of the proximity search. Construct a
//! supporting plane directly from the mesh vertices. A sphere approaching
//! normally at its support vertex touches that plane at the vertex.
use super::*;

#[derive(Debug, Clone, Copy)]
pub struct Case {
    pub name: &'static str,
    pub expected: &'static str,
    pub start_local_m: V,
    pub end_local_m: V,
}

impl Club {
    pub fn cases(&self) -> Vec<Case> {
        let mut cases = vec![];
        let mut add = |name, expected, point: V, normal: V| {
            cases.push(Case {
                name,
                expected,
                start_local_m: point + normal * (RADIUS_M + 0.040),
                end_local_m: point + normal * (RADIUS_M - 0.003),
            });
        };
        for (name, toe) in [("face_center", 0.), ("heel", -0.023), ("toe", 0.023)] {
            add(
                name,
                "face",
                self.center - self.axes.y_axis * toe,
                self.axes.x_axis,
            )
        }
        for (name, y) in [("heel_edge", 0.35), ("toe_edge", -0.35)] {
            let n = self.axes * V::new(1., y, if self.driver { 0. } else { -0.30 }).normalize();
            let p = self
                .rim
                .iter()
                .copied()
                .max_by(|a, b| a.dot(n).total_cmp(&b.dot(n)))
                .unwrap();
            add(name, name, p, n)
        }
        for (name, expected, x, z) in [
            ("thin", "leading_edge", 1., -0.23),
            ("top", "leading_edge", 0.5, -1.),
            (
                if self.driver { "sky" } else { "high_edge" },
                "top_edge",
                1.,
                0.9,
            ),
            ("sole", "sole", if self.driver { 0. } else { -0.49 }, -1.),
            ("back", "back", -1., 0.),
            ("crown", "crown", 0., 1.),
        ] {
            if name == "crown" && !self.driver {
                continue;
            }
            let n = self.axes * V::new(x, 0., z).normalize();
            let p = self
                .batches
                .iter()
                .flat_map(|b| &b.triangles)
                .filter(|t| !matches!(t.part, "shaft" | "hosel" | "grip"))
                .flat_map(|t| [t.a, t.b, t.c])
                .max_by(|a, b| a.dot(n).total_cmp(&b.dot(n)))
                .expect("head vertices");
            add(name, expected, p, n)
        }
        let outward = V::new(1., 1., 0.).normalize();
        for (name, height, radius) in [("hosel", 0.026, 0.008), ("shaft", 0.25, 0.005)] {
            add(
                name,
                name,
                V::Z * (self.socket_z + height) + outward * radius,
                outward,
            )
        }
        cases
    }
}

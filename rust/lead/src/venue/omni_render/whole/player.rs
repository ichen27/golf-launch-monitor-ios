//! Cross sections of the procedural whole-swing golfer. Surface rows are
//! quantized once to the historic single-precision vertex buffer.
use super::*;
use golfer::{angle, Ring};

const SKIN: V = V::new(0.75, 0.51, 0.37);
const PANTS: V = V::new(0.26, 0.32, 0.38);
const WHITE: V = V::new(0.94, 0.965, 0.96);
const NAVY: V = V::new(0.074, 0.102, 0.145);
const ARM: &[(f64, f64)] = &[
    (-0.12, 0.02),
    (-0.08, 0.58),
    (0., 0.91),
    (0.15, 1.),
    (0.62, 0.94),
    (0.97, 0.79),
    (1.07, 0.53),
    (1.11, 0.02),
];
const THIGH: &[(f64, f64)] = &[
    (-0.13, 0.1),
    (-0.04, 0.95),
    (0.2, 1.02),
    (0.74, 0.82),
    (0.97, 0.78),
    (1.10, 0.6),
    (1.14, 0.1),
];
const CALF: &[(f64, f64)] = &[
    (-0.1, 0.6),
    (-0.04, 1.),
    (0.12, 0.99),
    (0.35, 0.98),
    (0.68, 0.82),
    (0.93, 0.86),
    (0.97, 0.74),
    (0.98, 0.2),
];
const SLEEVE: &[(f64, f64)] = &[
    (-0.30, 0.12),
    (-0.23, 0.70),
    (-0.04, 1.),
    (0.21, 1.03),
    (0.93, 0.90),
    (1., 0.91),
    (1.01, 0.5),
];
const WRIST: &[(f64, f64)] = &[
    (-0.12, 0.1),
    (-0.05, 0.71),
    (0.03, 0.94),
    (0.26, 1.),
    (0.84, 0.61),
    (0.98, 0.58),
    (1.06, 0.05),
];

#[derive(Default)]
pub struct Player {
    pub points: Vec<Ring>,
    pub normals: Vec<Ring>,
    pub paints: Vec<[f32; 4]>,
    pub ends: Vec<usize>,
}
impl Player {
    fn strip(&mut self, sections: impl Iterator<Item = [V; 3]>, paint: V, cloth: bool) {
        let start = self.points.len();
        let mut tangents = Vec::new();
        let [r, g, b] = paint.as_vec3().to_array();
        for [center, a, basis] in sections {
            self.points.push(from_fn(|i| {
                center + a * angle(i).cos() + basis * angle(i).sin()
            }));
            tangents.push(from_fn::<_, 20, _>(|i| {
                a * angle(i).sin() - basis * angle(i).cos()
            }));
            self.paints.push([r, g, b, if cloth { 1. } else { 0. }]);
        }
        let end = self.points.len() - 1;
        self.ends.push(end);
        for (i, tangent) in (start..=end).zip(tangents) {
            self.normals.push(from_fn(|k| {
                let n = tangent[k].cross(
                    self.points[(i + 1).min(end)][k]
                        - self.points[i.saturating_sub(1).max(start)][k],
                );
                (n / n.length().max(1.0e-10)).as_vec3().as_dvec3()
            }));
        }
        for row in &mut self.points[start..] {
            *row = row.map(|v| v.as_vec3().as_dvec3());
        }
    }
    fn tube(
        &mut self,
        [a, b]: [V; 2],
        [w, h]: [f64; 2],
        paint: V,
        side: V,
        cloth: bool,
        profile: &[(f64, f64)],
    ) {
        let shaft = (b - a).normalize();
        let mut side = side - shaft * shaft.dot(side);
        if side.length() < 0.05 {
            side = shaft.cross(V::Z);
        }
        let side = side.normalize();
        let front = shaft.cross(side);
        self.strip(
            profile
                .iter()
                .map(|&(t, r)| [a + (b - a) * t, w * r * side, h * r * front]),
            paint,
            cloth,
        );
    }
    fn oval(&mut self, origin: V, axes: M, radii: [f64; 3], scale: f64, color: V) {
        let [a, b, c] = from_fn(|i| axes.col(i) * radii[i] * scale);
        self.strip(
            (0..12).map(|i| {
                let t = -1.565 + i as f64 * 3.13 / 11.;
                [origin + c * t.sin(), a * t.cos(), b * t.cos()]
            }),
            color,
            false,
        );
    }
}

pub fn player(body: &Body, s: f64, shirt: V) -> Player {
    let [waist, upper, face, left, right] = body.axes;
    let j = &body.joints;
    let mut mesh = Player::default();
    let p = j["pelvis"];
    let trunk = j["chest"] - p;
    let mut panel = |levels: &[(f64, f64, f64)], paint| {
        mesh.strip(
            levels.iter().map(|&(t, w, h)| {
                let f = t.clamp(0., 1.);
                let side = waist.x_axis.lerp(upper.x_axis, f);
                let front = waist.y_axis.lerp(upper.y_axis, f);
                [
                    p + t * trunk,
                    side.normalize() * s * w,
                    front.normalize() * s * h,
                ]
            }),
            paint,
            true,
        )
    };
    panel(
        &[
            (-0.22, 0.01, 0.015),
            (-0.17, 0.148, 0.10),
            (-0.04, 0.182, 0.142),
            (0.15, 0.165, 0.126),
        ],
        PANTS,
    );
    panel(&[(0.11, 0.167, 0.127), (0.18, 0.166, 0.13)], NAVY);
    panel(
        &[
            (0.175, 0.162, 0.129),
            (0.20, 0.177, 0.138),
            (0.25, 0.18, 0.14),
            (0.39, 0.166, 0.13),
            (0.63, 0.188, 0.148),
            (0.85, 0.22, 0.14),
            (0.97, 0.22, 0.121),
            (1.06, 0.156, 0.10),
            (1.094, 0.087, 0.085),
            (1.1, 0.023, 0.025),
        ],
        shirt,
    );
    panel(
        &[
            (1.035, 0.116, 0.092),
            (1.14, 0.095, 0.075),
            (1.15, 0.084, 0.065),
        ],
        shirt * 0.68,
    );
    let head = j["head"];
    let [x, y, z] = [face.x_axis, face.y_axis, face.z_axis];
    mesh.tube(
        [j["chest"], head],
        [0.069 * s, 0.073 * s],
        SKIN,
        V::X,
        false,
        ARM,
    );
    mesh.oval(head, face, [0.091, 0.10, 0.126], s, SKIN);
    mesh.oval(j["nose"] - 0.014 * z, face, [0.018, 0.022, 0.027], s, SKIN);
    mesh.oval(
        head - 0.045 * s * y + 0.024 * s * z,
        face,
        [0.094, 0.084, 0.097],
        s,
        NAVY * 0.58,
    );
    let cap = head + 0.074 * s * z;
    mesh.oval(cap, face, [0.106, 0.124, 0.086], s, WHITE * 0.93);
    mesh.oval(
        cap + s * (0.116 * y - 0.023 * z),
        face,
        [0.10, 0.096, 0.011],
        s,
        NAVY,
    );
    mesh.oval(
        cap + 0.158 * s * 0.55 * z,
        face,
        [0.013, 0.014, 0.006],
        s,
        NAVY,
    );
    for (side, ft, sign) in [("left", left, 1.), ("right", right, -1.)] {
        let [hip, knee, ankle, shoulder, elbow, wrist] =
            ["Hip", "Knee", "Ankle", "Shoulder", "Elbow", "Wrist"]
                .map(|key| j[&format!("{side}{key}")]);
        mesh.oval(
            head + x * (0.09 * s * sign),
            face,
            [0.016, 0.014, 0.031],
            s,
            SKIN * 0.93,
        );
        mesh.oval(
            head + s * (0.095 * y + 0.034 * sign * x + 0.011 * z),
            face,
            [0.014, 0.006, 0.006],
            s,
            NAVY,
        );
        mesh.tube(
            [hip, knee],
            [0.102 * s, 0.115 * s],
            PANTS,
            waist.x_axis,
            true,
            THIGH,
        );
        mesh.tube(
            [knee, ankle],
            [0.077 * s, 0.089 * s],
            PANTS,
            V::X,
            true,
            CALF,
        );
        let shoe = ankle + s * (0.07 * ft.y_axis - 0.029 * ft.z_axis);
        mesh.oval(
            shoe - 0.022 * s * ft.z_axis,
            ft,
            [0.071, 0.15, 0.025],
            s,
            NAVY,
        );
        mesh.oval(shoe, ft, [0.07, 0.148, 0.047], s, WHITE);
        mesh.oval(
            ankle - 0.018 * s * ft.y_axis,
            ft,
            [0.065, 0.084, 0.064],
            s,
            WHITE * 0.90,
        );
        for a in [-0.045, -0.015, 0.015] {
            mesh.oval(
                shoe + s * (a * ft.y_axis + 0.036 * ft.z_axis),
                ft,
                [0.042, 0.006, 0.016],
                s,
                NAVY,
            );
        }
        mesh.tube(
            [shoulder, elbow],
            [0.058 * s, 0.059 * s],
            SKIN,
            V::X,
            false,
            ARM,
        );
        mesh.tube(
            [shoulder, shoulder.lerp(elbow, 0.61)],
            [0.079 * s, 0.089 * s],
            shirt,
            upper.y_axis,
            true,
            SLEEVE,
        );
        mesh.tube(
            [elbow, wrist],
            [0.055 * s, 0.055 * s],
            SKIN,
            V::X,
            false,
            WRIST,
        );
        mesh.oval(
            wrist,
            upper,
            [0.056, 0.048, 0.057],
            s,
            if side == "left" { WHITE } else { SKIN },
        );
        mesh.tube(
            [0.84 * wrist + 0.16 * elbow, wrist],
            [0.036 * s, 0.038 * s],
            if side == "left" { WHITE } else { NAVY },
            V::X,
            false,
            ARM,
        );
    }
    mesh
}
pub fn sample(body: &Body, s: f64, style: &Value) -> Result<Value> {
    let p = player(body, s, golfer::color(style, "shirt")?);
    golfer::sample(&p.points, &p.ends, style)
}

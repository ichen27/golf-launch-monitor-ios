//! Regulation arm of the frozen paired-delivery curriculum. Draw each column
//! across the batch before advancing to the next, including the nuisance draws
//! shared with the foam arm, so regulation training examples stay paired.
use super::{Pair, Result};
use crate::impact::contact::random::Rng;
use glam::DVec3 as V;
use std::f64::consts::PI;

pub mod coverage;
pub mod curriculum;

pub const KINDS: [&str; 15] = [
    "full",
    "half",
    "three-quarter",
    "high",
    "stinger",
    "draw",
    "fade",
    "slice",
    "hook",
    "thin",
    "chunk",
    "shank",
    "chip",
    "open-face",
    "soft-high",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Driver,
    Wood,
    Hybrid,
    Iron,
    Wedge,
}

#[derive(Clone, Copy)]
pub struct Club {
    pub family: Family,
    pub loft: f64,
    pub speed: f64,
    pub length: f64,
    pub mass: f64,
}

pub fn bag() -> Vec<Club> {
    let mut clubs = vec![Club {
        family: Family::Driver,
        loft: 10.5,
        speed: 106.,
        length: 1.156,
        mass: 0.203,
    }];
    for (j, loft) in [15., 16.5, 18., 19.5, 21., 22.5, 24.]
        .into_iter()
        .enumerate()
    {
        let n = j as f64 + 3.;
        clubs.push(Club {
            family: Family::Wood,
            loft,
            speed: 103. - 1.7 * n,
            length: 1.092 - 0.008 * (n - 3.),
            mass: 0.207 + 0.003 * n,
        });
    }
    for (j, loft) in [17.5, 20., 22.5, 25.5, 29., 33., 37., 41.]
        .into_iter()
        .enumerate()
    {
        let n = j as f64 + 2.;
        clubs.push(Club {
            family: Family::Hybrid,
            loft,
            speed: 98. - 2. * n,
            length: 1.035 - 0.0127 * (n - 2.),
            mass: 0.225 + 0.004 * n,
        });
    }
    for (j, loft) in [22., 25., 28.5, 32.5, 37., 41.5].into_iter().enumerate() {
        let n = j as f64 + 4.;
        clubs.push(Club {
            family: Family::Iron,
            loft,
            speed: 99. - 2.5 * n,
            length: 0.9779 - 0.0127 * (n - 4.),
            mass: 0.217 + 0.007 * n,
        });
    }
    for loft in [46., 48., 50., 52., 54., 56., 60.] {
        clubs.push(Club {
            family: Family::Wedge,
            loft,
            speed: 80. - 0.42 * (loft - 44.),
            length: 0.908 - 0.0016 * (loft - 46.),
            mass: 0.291,
        });
    }
    clubs
}

pub fn assignments(n: usize, seed: u32) -> Result<Vec<(Club, &'static str)>> {
    let clubs = bag();
    let size = clubs.len() * KINDS.len();
    if n < size || matches!(seed,8_000_000..9_000_000 | 10_000_000..11_000_000) {
        return Err("need a full club and shot block and a non-reserved seed".into());
    }
    let mut rng = Rng::new(seed.into());
    let mut rows = Vec::with_capacity(n);
    for _ in 0..n.div_ceil(size) {
        for i in rng.permutation(size).into_iter().take(n - rows.len()) {
            rows.push((clubs[i / KINDS.len()], KINDS[i % KINDS.len()]));
        }
    }
    Ok(rows)
}

pub fn direction(yaw: f64, pitch: f64) -> V {
    let (sy, cy) = yaw.to_radians().sin_cos();
    let (sp, cp) = pitch.to_radians().sin_cos();
    V::new(cy * cp, sy * cp, sp)
}

pub struct Contact {
    pub head_mass: f64,
    pub mass: f64,
    pub radius: f64,
    pub cor: f64,
    pub friction: f64,
    pub grip: f64,
}

impl Contact {
    pub fn impact(&self, velocity: V, normal: V) -> Result<(V, V)> {
        let vn = velocity.dot(normal);
        if vn <= 0. {
            return Err("non-approaching contact".into());
        }
        let inv = 1. / self.mass + 1. / self.head_mass;
        let jn = (1. + self.cor) * vn / inv;
        let mut jt = (velocity - normal * vn) * (self.grip / (inv + 2.5 / self.mass));
        jt *= (self.friction * jn / jt.length().max(1e-10)).min(1.);
        Ok((
            (jn * normal + jt) / self.mass,
            (-normal).cross(jt) * (2.5 / (self.radius * self.mass)),
        ))
    }
}

pub fn launch_values(v: V, w: V) -> [f64; 5] {
    let right = V::Z.cross(v).normalize();
    let unit = v.normalize();
    let up = unit.cross(right);
    [
        v.length() / 0.44704,
        unit.z.asin().to_degrees(),
        v.y.atan2(v.x).to_degrees(),
        w.length() * 30. / PI,
        w.dot(up).atan2(-w.dot(right)).to_degrees(),
    ]
}

pub struct Simulation {
    pub x: Vec<[f64; 8]>,
    pub y: Vec<Pair>,
    pub kinds: Vec<&'static str>,
}

pub fn simulated(n: usize, seed: u32) -> Result<Simulation> {
    let rows = assignments(n, seed)?;
    let mut rng = Rng::from_words([seed, 197, 0, 0]);
    let mut column = |lo: f64, hi: f64| {
        (0..n)
            .map(|_| lo + (hi - lo) * rng.uniform())
            .collect::<Vec<_>>()
    };
    let full = column(0.54, 1.19);
    let chip = column(0.12, 0.29);
    let fraction = column(0.88, 1.08);
    // Backswing tempo is absent from spin inference.
    for _ in 0..3 {
        column(0., 1.);
    }
    let soft_speed = column(66., 84.);
    let mut path = column(-17., 17.);
    let mut face = column(-4., 4.);
    for (f, p) in face.iter_mut().zip(&path) {
        *f += p;
    }
    let driver = column(-4., 8.);
    let wood = column(-7., 3.);
    let iron = column(-10., 2.);
    let mut loft = column(-10., 5.);
    let mut height = column(-4., 4.);
    let mut side = column(-6., 6.);
    for (shape, sign, curve) in [
        ("draw", -1., false),
        ("fade", 1., false),
        ("hook", -1., true),
        ("slice", 1., true),
    ] {
        let p = if curve {
            column(5., 10.)
        } else {
            column(2., 5.)
        };
        let f = if curve {
            column(7., 15.)
        } else {
            column(2., 4.5)
        };
        for (i, (_, kind)) in rows.iter().enumerate() {
            if *kind == shape {
                path[i] = -sign * p[i];
                face[i] = path[i] + sign * f[i];
            }
        }
    }
    let low = column(-1., 1.);
    let downward = column(-6., -1.);
    let high = column(6., 13.);
    let soft_loft = column(4., 9.);
    let soft_attack = column(-5., 0.);
    let open = column(9., 23.);
    let opened_loft = column(4., 13.);
    let thin = column(-15., -10.);
    let steep = column(-14., -5.);
    let chunk = column(6., 15.);
    let loss = column(0.22, 0.67);
    let edge = column(5., 13.);
    let shank_yaw = column(43., 68.);
    let shank_pitch = column(8., 20.);
    // Foam profiles have two or four candidates. Each selection consumes one
    // 32-bit word, followed by two normals for mass and diameter.
    for _ in 0..n {
        rng.draw();
    }
    for _ in 0..2 * n {
        rng.normal();
    }
    for _ in 0..2 * n {
        rng.uniform();
    }
    let cor = (0..n)
        .map(|_| 0.68 + (0.83 - 0.68) * rng.uniform())
        .collect::<Vec<_>>();
    for _ in 0..n {
        rng.uniform();
    } // practice-ball compliance
    let mut out = Simulation {
        x: Vec::with_capacity(n),
        y: Vec::with_capacity(n),
        kinds: Vec::with_capacity(n),
    };
    for (i, (club, kind)) in rows.into_iter().enumerate() {
        let back = match kind {
            "chip" => chip[i],
            "half" => 0.5,
            "three-quarter" | "soft-high" => 0.75,
            _ => 1.,
        };
        let factor = if back < 1. {
            back.powf(0.8) * fraction[i]
        } else {
            1.
        };
        let soft = kind == "soft-high" && club.family == Family::Iron;
        let speed = if soft {
            soft_speed[i]
        } else {
            full[i] * club.speed
        } * factor;
        let mut attack = match club.family {
            Family::Driver => driver[i],
            Family::Wood | Family::Hybrid => wood[i],
            _ => iron[i],
        };
        loft[i] += club.loft;
        let mut retained = 1.;
        match kind {
            "stinger" => {
                loft[i] = (club.loft * 0.44).clamp(6., 14.) + low[i];
                attack = downward[i];
            }
            "soft-high" if soft => {
                loft[i] = club.loft + soft_loft[i];
                attack = soft_attack[i];
            }
            "high" | "soft-high" => loft[i] += high[i],
            "open-face" => {
                face[i] = path[i] + open[i];
                loft[i] += opened_loft[i];
            }
            "thin" => height[i] = thin[i],
            "chunk" => {
                attack = steep[i];
                height[i] = chunk[i];
                retained = loss[i];
            }
            "shank" => {
                side[i] = if matches!(club.family, Family::Iron | Family::Wedge) {
                    -41.
                } else {
                    -46.
                }
            }
            _ => {}
        }
        loft[i] = loft[i].max(attack + 3.).clamp(5., 73.);
        let velocity = direction(path[i], attack) * (0.44704 * speed * retained);
        let normal = match kind {
            "thin" => direction(face[i], edge[i]),
            "shank" => direction(path[i] + shank_yaw[i], shank_pitch[i]),
            _ => direction(face[i], loft[i]),
        };
        let contact = Contact {
            head_mass: club.mass / (1. + (side[i] / 50.).powi(2) + (height[i] / 38.).powi(2)),
            mass: 45.93 / 1000.,
            radius: 42.67 / 2000.,
            cor: cor[i],
            friction: 0.08 + 0.24 * rng.uniform(),
            grip: 1.,
        };
        let (v, w) = contact.impact(velocity, normal)?;
        let [mph, elevation, yaw, rpm, axis] = launch_values(v, w);
        out.x.push([
            mph,
            elevation.max(0.2),
            yaw,
            speed * retained,
            attack,
            path[i],
            loft[i],
            face[i] - path[i],
        ]);
        out.y
            .push([if kind == "thin" { rpm * 0.53 } else { rpm }, axis]);
        out.kinds.push(kind);
    }
    Ok(out)
}
pub mod images;
pub mod physics;
pub mod track;
pub mod trajectory;

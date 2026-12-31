//! Shape the garments as rings in the rig's T-pose. Wrist cuffs use the same
//! handedness convention as the rigid two-hand grip.
use super::*;
use std::f64::consts::TAU;
type Ring = [f64; 4];
fn fixed(k: usize) -> impl Fn(f64) -> Bind {
    move |_| (k, k, 0.)
}
fn blend(a: usize, b: usize, lo: f64, hi: f64) -> impl Fn(f64) -> Bind {
    move |y| {
        let t = ((y - lo) / (hi - lo)).clamp(0., 1.);
        (a, b, t * t * (3. - 2. * t))
    }
}
pub(super) fn palette(look: &str) -> Vec<assets::Paint> {
    let pine = look == "pine";
    let blue = look == "blue";
    let coral = look == "coral";
    let dark = [0.010, 0.013, 0.020];
    let white = [0.82, 0.83, 0.80];
    let polo = if blue {
        [0.016, 0.037, 0.09]
    } else if pine {
        [0.61, 0.019, 0.012]
    } else {
        [0.42, 0.007, 0.012]
    };
    let pairs = [
        (
            "Skin",
            if coral {
                [0.39, 0.18, 0.08]
            } else {
                [0.61, 0.34, 0.23]
            },
        ),
        ("Iris", [0.28, 0.22, 0.16]),
        ("Polo", polo),
        ("Trim", polo.map(|x| x * 0.62)),
        (
            "Slacks",
            if blue {
                [0.5, 0.43, 0.34]
            } else {
                [0.016, 0.019, 0.026]
            },
        ),
        ("White", white),
        ("Rubber", dark),
        ("Canvas", if coral { [0.019, 0.023, 0.029] } else { white }),
        ("Cord", [0.51, 0.53, 0.57]),
        ("Nickel", [0.44, 0.47, 0.49]),
        (
            "Hair",
            if pine {
                [0.30, 0.133, 0.034]
            } else {
                [0.013, 0.008, 0.006]
            },
        ),
        ("Cap", if coral { dark } else { white }),
        ("Stripe", [0.53, 0.59, 0.68]),
        ("Band", if blue { [0.067, 0.042, 0.025] } else { dark }),
        (
            "Thread",
            if pine {
                [0.88, 0.78, 0.56]
            } else {
                [0.083, 0.04, 0.023]
            },
        ),
    ];
    pairs
        .into_iter()
        .map(|(name, color)| (name, color, 0.66, 0.))
        .collect()
}
impl Part {
    pub(super) fn grid(&mut self, rows: usize, n: usize, flip: bool, wrap: bool) {
        let offset = self.points.len();
        for i in 0..(rows - 1) * n {
            if !wrap && (i + 1) % n == 0 {
                continue;
            }
            let base = i + offset;
            let next = if (i + 1) % n == 0 {
                base + 1 - n
            } else {
                base + 1
            };
            let mut face = vec![base, base + n, next + n, next];
            if flip {
                face.reverse()
            }
            self.faces.push(face);
        }
    }
    fn loft(
        &mut self,
        rings: &[Ring],
        bone: impl Fn(f64) -> Bind,
        centre: V,
        side: f64,
        fold: f64,
        n: usize,
    ) {
        self.grid(rings.len(), n, side == 1., true);
        for &[y, rx, rz, z] in rings {
            for i in 0..n {
                let theta = i as f64 * TAU / n as f64;
                let (s, c) = theta.sin_cos();
                let pleat = 1.
                    + fold
                        * (0.52 * (7. * theta + 8. * y).cos()
                            + 0.34 * (11. * theta - 15. * y).sin()
                            + 0.45 * (86. * y + 5. * c).sin());
                let (u, w) = (rx * c * pleat, rz * s * pleat + z);
                let p = if side == 0. {
                    V::new(u, y, w)
                } else {
                    V::new(side * y, u, w)
                };
                self.points.push(p + centre);
                self.bind.push(bone(y));
            }
        }
    }
    fn oval(&mut self, bone: usize, centre: [f64; 3], [a, h, b]: [f64; 3], n: usize) {
        let rings: Vec<_> = (0..10)
            .map(|i| {
                let (s, c) = (-1.56 + 3.12 * i as f64 / 9.).sin_cos();
                [h * s, a * c, b * c, 0.]
            })
            .collect();
        self.loft(&rings, fixed(bone), V::from_array(centre), 0., 0., n)
    }
}
fn shirt(parts: &mut Parts, pine: bool, blue: bool) {
    let mut pattern: [Ring; 14] = [
        [0.969, 0.144, 0.101, 0.000],
        [1.01, 0.157, 0.110, 0.000],
        [1.046, 0.158, 0.111, 0.004],
        [1.106, 0.149, 0.102, 0.003],
        [1.2, 0.157, 0.109, 0.007],
        [1.275, 0.176, 0.116, 0.007],
        [1.342, 0.184, 0.125, 0.014],
        [1.382, 0.189, 0.119, 0.011],
        [1.432, 0.199, 0.107, -0.002],
        [1.463, 0.207, 0.096, -0.007],
        [1.496, 0.184, 0.082, -0.014],
        [1.512, 0.135, 0.079, -0.014],
        [1.530, 0.089, 0.067, -0.012],
        [1.541, 0.057, 0.052, -0.014],
    ];
    if pine {
        for (ring, scale) in pattern.iter_mut().zip([
            0.978, 0.95, 0.898, 0.85, 0.87, 0.88, 0.88, 0.90, 0.91, 0.92, 0.91, 0.90, 0.90, 0.92,
        ]) {
            ring[1] *= scale;
            ring[2] *= 0.92;
            ring[3] += (-((ring[0] - 1.345) / 0.052).powi(2)).exp() * 0.019;
        }
    }
    let row = |y: f64| {
        let k = pattern
            .partition_point(|p| p[0] < y)
            .clamp(1, pattern.len() - 1);
        let (a, b) = (pattern[k - 1], pattern[k]);
        let sample = |i: usize| a[i] + (b[i] - a[i]) * (y - a[0]) / (b[0] - a[0]);
        [y, sample(1), sample(2), sample(3)]
    };
    let torso = |y| {
        if y < 1.18 {
            blend(0, 1, 0.98, 1.18)(y)
        } else {
            blend(1, 2, 1.18, 1.435)(y)
        }
    };
    let rings: Vec<_> = (0..49)
        .map(|i| row(0.969 + (1.541 - 0.969) * i as f64 / 48.))
        .collect();
    parts
        .entry("Polo")
        .or_default()
        .loft(&rings, torso, V::ZERO, 0., 0.043, 52);
    if blue {
        for i in 0..14 {
            let rings = [0., 0.003, 0.006].map(|offset| {
                let [y, a, b, d] = row(1.047 + i as f64 * 0.032 + offset);
                [y, a + 0.002, b + 0.002, d]
            });
            parts
                .entry("Stripe")
                .or_default()
                .loft(&rings, torso, V::ZERO, 0., 0.043, 52);
        }
    }
    parts.entry("Trim").or_default().loft(
        &[
            [1.49, 0.084, 0.079, -0.017],
            [1.515, 0.103, 0.085, -0.006],
            [1.535, 0.086, 0.071, -0.003],
            [1.543, 0.072, 0.064, -0.003],
        ],
        fixed(2),
        V::ZERO,
        0.,
        0.,
        36,
    );
    parts.entry("Polo").or_default().loft(
        &[
            [1.506, 0.112, 0.091, -0.006],
            [1.52, 0.103, 0.085, -0.006],
            [1.544, 0.074, 0.066, -0.003],
        ],
        fixed(2),
        V::ZERO,
        0.,
        0.,
        36,
    );
    for y in [1.401, 1.433, 1.466] {
        let z = row(y);
        parts.entry("Nickel").or_default().oval(
            2,
            [0., y, z[2] + z[3] + 0.004],
            [0.004, 0.004, 0.002],
            10,
        );
    }
    parts.entry("Slacks").or_default().loft(
        &[
            [0.844, 0.057, 0.069, 0.],
            [0.868, 0.151, 0.108, -0.008],
            [0.896, 0.169, 0.12, -0.012],
            [0.94, 0.165, 0.115, 0.],
            [0.985, 0.157, 0.108, 0.],
            [1.017, 0.152, 0.103, 0.],
        ],
        fixed(0),
        V::ZERO,
        0.,
        0.014,
        36,
    );
    parts.entry("Band").or_default().loft(
        &[
            [0.979, 0.165, 0.118, 0.001],
            [0.987, 0.167, 0.117, 0.],
            [1.017, 0.165, 0.117, 0.],
            [1.022, 0.159, 0.114, 0.],
        ],
        fixed(0),
        V::ZERO,
        0.,
        0.,
        36,
    );
    parts
        .entry("Nickel")
        .or_default()
        .oval(0, [0., 1., 0.117], [0.035, 0.017, 0.005], 18);
    for a in [0.63f64, 1.14, 2., 2.50, 3.68, 4.4, 5.03, 5.75] {
        parts.entry("Slacks").or_default().oval(
            0,
            [0.165 * a.cos(), 1., 0.117 * a.sin()],
            [0.008, 0.027, 0.008],
            12,
        );
    }
}
fn sleeves(parts: &mut Parts, pine: bool, blue: bool, lefty: bool) {
    for (i, side) in [1., -1.].into_iter().enumerate() {
        let arm = 6 + 4 * i;
        let origin = V::new(0., 1.456, 0.);
        let width = if pine { 0.88 } else { 1. };
        let hem = if pine { 0.341 } else { 0.325 };
        let shoulder = blend(2, arm, 0.118, 0.271);
        let rings = [
            [0.102, 0.029, 0.06],
            [0.146, 0.068, 0.09],
            [0.189, 0.071, 0.091],
            [0.219, 0.074, 0.084],
            [0.24, 0.077, 0.081],
            [0.268, 0.077, 0.075],
            [0.30, 0.070, 0.068],
            [hem - 0.009, 0.067, 0.066],
            [hem, 0.067, 0.066],
            [hem + 0.002, 0.063, 0.061],
            [hem - 0.008, 0.034, 0.04],
        ]
        .map(|[x, y, z]| [x, y * width, z * width, 0.]);
        parts
            .entry("Polo")
            .or_default()
            .loft(&rings, &shoulder, origin, side, 0.028, 36);
        parts.entry("Trim").or_default().loft(
            &[
                [hem - 0.016, 0.068 * width, 0.067 * width, 0.],
                [hem - 0.008, 0.068 * width, 0.068 * width, 0.],
            ],
            fixed(arm),
            origin,
            side,
            0.,
            36,
        );
        if blue {
            for x in [0.235, 0.269, 0.303] {
                let rings = [0., 0.005].map(|j| {
                    [
                        x + j,
                        0.072 + (0.305 - x) * 0.13,
                        0.069 + (0.305 - x) * 0.20,
                        0.,
                    ]
                });
                parts
                    .entry("Stripe")
                    .or_default()
                    .loft(&rings, &shoulder, origin, side, 0., 36);
            }
        }
        let cuff = if i == usize::from(lefty) {
            "White"
        } else {
            "Band"
        };
        parts.entry(cuff).or_default().loft(
            &[
                [0.765, 0.027, 0.029, 0.],
                [0.771, 0.028, 0.029, 0.],
                [0.787, 0.03, 0.031, 0.],
                [0.801, 0.028, 0.027, 0.],
                [0.806, 0.015, 0.01, 0.],
            ],
            fixed(arm + 1),
            V::new(0., 1.46, 0.),
            side,
            0.,
            36,
        );
    }
}
fn legs(parts: &mut Parts, pine: bool, blue: bool) {
    for (i, side) in [1., -1.].into_iter().enumerate() {
        let leg = 13 + 4 * i;
        let ankle = V::new(0.098 * side, 0., 0.);
        let trouser = |y| {
            if y > 0.68 {
                blend(leg, 0, 0.76, 0.994)(y)
            } else {
                blend(leg + 1, leg, 0.41, 0.58)(y)
            }
        };
        let mut profile = vec![];
        if pine {
            profile.extend([
                [0.695, 0.104, 0.128, 0.],
                [0.789, 0.105, 0.131, 0.],
                [0.889, 0.085, 0.124, 0.],
                [0.933, 0.078, 0.111, 0.],
            ]);
        } else {
            if !blue {
                profile.extend([
                    [0.071, 0.067, 0.076, 0.013],
                    [0.084, 0.069, 0.076, 0.014],
                    [0.109, 0.073, 0.072, 0.009],
                    [0.134, 0.064, 0.071, 0.002],
                    [0.18, 0.061, 0.071, 0.001],
                    [0.25, 0.062, 0.076, -0.007],
                    [0.35, 0.065, 0.085, -0.011],
                    [0.421, 0.068, 0.078, -0.006],
                    [0.49, 0.07, 0.089, 0.],
                    [0.511, 0.074, 0.089, 0.005],
                ]);
            }
            profile.extend([
                [0.56, 0.088, 0.106, 0.009],
                [0.598, 0.091, 0.111, 0.009],
                [0.671, 0.098, 0.118, 0.0],
                [0.782, 0.101, 0.119, -0.004],
                [0.866, 0.093, 0.121, -0.007],
                [0.905, 0.086, 0.107, 0.],
                [0.94, 0.071, 0.096, 0.],
            ]);
        }
        parts.entry("Slacks").or_default().loft(
            &profile,
            trouser,
            ankle,
            0.,
            if pine { 0. } else { 0.048 },
            36,
        );
        let foot = leg + 2;
        if blue || pine {
            parts.entry("Canvas").or_default().loft(
                &[
                    [0.06, 0.046, 0.057, -0.004],
                    [0.094, 0.042, 0.052, -0.003],
                    [0.130, 0.043, 0.05, -0.004],
                    [0.14, 0.045, 0.05, -0.004],
                ],
                fixed(leg + 1),
                ankle,
                0.,
                0.,
                36,
            )
        }
        parts.entry("Rubber").or_default().loft(
            &[
                [0., 0.049, 0.124, 0.061],
                [0.003, 0.054, 0.133, 0.061],
                [0.011, 0.057, 0.141, 0.064],
            ],
            fixed(foot),
            ankle,
            0.,
            0.,
            36,
        );
        parts.entry("Canvas").or_default().loft(
            &[
                [0.008, 0.056, 0.14, 0.064],
                [0.016, 0.06, 0.142, 0.064],
                [0.025, 0.058, 0.143, 0.064],
                [0.037, 0.058, 0.141, 0.063],
                [0.051, 0.055, 0.136, 0.06],
                [0.062, 0.051, 0.12, 0.044],
                [0.080, 0.05, 0.089, 0.023],
                [0.099, 0.047, 0.069, 0.008],
                [0.116, 0.043, 0.06, 0.002],
                [0.118, 0.037, 0.05, 0.001],
            ],
            fixed(foot),
            ankle,
            0.,
            0.,
            36,
        );
        let cord = parts.entry("Cord").or_default();
        cord.loft(
            &[[0.019, 0.06, 0.143, 0.064], [0.025, 0.06, 0.144, 0.064]],
            fixed(foot),
            ankle,
            0.,
            0.,
            36,
        );
        for k in 0..5 {
            cord.oval(
                foot,
                [ankle.x, 0.058 + k as f64 * 0.0078, 0.162 - k as f64 * 0.015],
                [0.024, 0.0031, 0.0052],
                12,
            );
        }
    }
    if pine {
        let part = parts.entry("Slacks").or_default();
        let start = part.points.len();
        part.loft(
            &[
                [0.665, 0.226, 0.194, 0.],
                [0.675, 0.229, 0.193, 0.],
                [0.743, 0.223, 0.182, 0.],
                [0.822, 0.209, 0.168, 0.],
                [0.884, 0.193, 0.145, 0.],
                [0.961, 0.171, 0.119, 0.],
                [1.001, 0.158, 0.112, 0.],
            ],
            fixed(0),
            V::ZERO,
            0.,
            0.034,
            56,
        );
        // Keep the waist on the pelvis. The centre pleat follows both legs.
        for (&p, b) in part.points[start..].iter().zip(&mut part.bind[start..]) {
            *b = if p.x.abs() < 0.088 && p.y < 0.79 {
                (13, 17, (0.5 - p.x / 0.18).clamp(0., 1.))
            } else {
                (
                    0,
                    if p.x > 0. { 13 } else { 17 },
                    ((0.955 - p.y) / 0.19).clamp(0., 1.) * 0.92,
                )
            };
        }
    }
}
fn head(parts: &mut Parts, pine: bool) {
    if pine {
        parts.entry("Hair").or_default().loft(
            &[
                [1.59, 0.038, 0.036, -0.046],
                [1.646, 0.078, 0.072, -0.031],
                [1.69, 0.081, 0.098, -0.015],
                [1.74, 0.077, 0.094, -0.012],
                [1.77, 0.058, 0.073, -0.013],
                [1.789, 0.033, 0.048, -0.018],
                [1.792, 0.001, 0.003, -0.023],
            ],
            fixed(4),
            V::ZERO,
            0.,
            0.028,
            36,
        );
        for i in 0..11 {
            let a = TAU * i as f64 / 11.;
            let part = if i % 4 == 1 { "Thread" } else { "Hair" };
            let locks = [
                [1.438, 0.004, -0.146],
                [1.483, 0.012, -0.147],
                [1.528, 0.017, -0.165],
                [1.584, 0.014, -0.164],
                [1.633, 0.011, -0.148],
                [1.681, 0.006, -0.108],
                [1.702, 0.008, -0.088],
            ]
            .map(|[y, r, z]| {
                [
                    y + 0.008 * (i as f64 * 3.9).sin(),
                    r,
                    r,
                    z + 0.014 * a.sin(),
                ]
            });
            parts.entry(part).or_default().loft(
                &locks,
                fixed(4),
                V::new(0.021 * a.cos(), 0., 0.),
                0.,
                0.,
                10,
            )
        }
        parts
            .entry("Hair")
            .or_default()
            .oval(4, [0., 1.691, -0.104], [0.039, 0.029, 0.038], 18)
    } else {
        parts.entry("Hair").or_default().loft(
            &[
                [1.602, 0.048, 0.029, -0.065],
                [1.664, 0.08, 0.061, -0.068],
                [1.696, 0.082, 0.082, -0.054],
                [1.748, 0.078, 0.093, -0.035],
            ],
            fixed(4),
            V::ZERO,
            0.,
            0.,
            36,
        );
    }
    let cap = parts.entry("Cap").or_default();
    let mut crown = [
        [1.698, 0.087, 0.115, -0.015],
        [1.708, 0.089, 0.118, -0.015],
        [1.735, 0.09, 0.119, -0.015],
    ]
    .to_vec();
    if !pine {
        crown.extend([
            [1.751, 0.086, 0.112, -0.017],
            [1.772, 0.076, 0.099, -0.019],
            [1.792, 0.057, 0.076, -0.02],
            [1.8, 0.033, 0.044, -0.02],
            [1.804, 0.001, 0.002, -0.02],
        ])
    }
    cap.loft(&crown, fixed(4), V::ZERO, 0., 0., 52);
    if !pine {
        cap.oval(4, [0., 1.805, -0.018], [0.008, 0.004, 0.008], 18)
    }
    cap.grid(6, 33, false, false);
    for (z, h) in [
        (0., 0.),
        (0.97, 0.),
        (1., 0.002),
        (0.97, 0.005),
        (0., 0.005),
        (0., 0.),
    ] {
        for i in 0..33 {
            let u = i as f64 / 16. - 1.;
            cap.points.push(V::new(
                0.085 * u,
                1.724 - 0.025 * u * u - 0.011 * z + h,
                0.019 + 0.056 * (1. - u * u) + z * (0.099 - 0.027 * u * u),
            ));
            cap.bind.push((4, 4, 0.));
        }
    }
}
pub(super) fn make(look: &str, lefty: bool) -> Parts {
    let mut parts = Parts::new();
    let pine = look == "pine";
    let blue = look == "blue";
    shirt(&mut parts, pine, blue);
    sleeves(&mut parts, pine, blue, lefty);
    legs(&mut parts, pine, blue);
    head(&mut parts, pine);
    parts
}

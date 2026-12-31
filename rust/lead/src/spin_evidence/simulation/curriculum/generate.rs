use super::{
    assignments, bag, direction, launch_values, validate, Contact, Family, Result, Rng, Trial,
    REBOUND,
};

const PROFILES: [&[[f64; 2]]; 4] = [
    &[[4., 42.6], [5., 42.]],
    &[[3.5, 42.], [7., 42.6], [9., 42.6], [12., 42.6]],
    &[[7.5, 42.], [9., 43.]],
    &[[13., 42.6], [13.5, 42.6]],
];

/// Peak diametric strain, restitution, and absorbed energy (J) under the
/// hardening loading law. Each stiffness and recovery is an assumed prior.
pub fn compression(
    closing: f64,
    head_kg: f64,
    ball_kg: f64,
    diameter_m: f64,
    stiffness: f64,
    recovery: f64,
    damping: f64,
) -> Result<[f64; 3]> {
    if ![closing, head_kg, ball_kg, diameter_m, stiffness]
        .into_iter()
        .all(|v| v > 0. && v.is_finite())
        || !(0. ..=1.).contains(&recovery)
        || !damping.is_finite()
        || damping < 0.
    {
        return Err("invalid contact or unloading curve".into());
    }
    let energy = 0.5 * closing.powi(2) / (1. / head_kg + 1. / ball_kg);
    let load = 2. * energy / (stiffness * diameter_m.powi(2));
    let strain = (2. * load / (1. + (1. + 32. * load).sqrt())).sqrt();
    if !strain.is_finite() || strain >= 1. {
        return Err("compression outside model range".into());
    }
    let returned = energy * recovery * (-damping * strain).exp();
    Ok([strain, (returned / energy).sqrt(), energy - returned])
}

#[derive(Default, Clone, Copy)]
pub struct Options {
    pub extended: bool,
    pub images: bool,
    pub misses: bool,
    pub rebound_shift: f64,
    pub short_game: bool,
    /// Allow incomplete blocks only for diagnostic inspection.
    pub allow_partial: bool,
}

fn draws(rng: &mut Rng, n: usize, lo: f64, hi: f64) -> Vec<f64> {
    (0..n).map(|_| lo + (hi - lo) * rng.uniform()).collect()
}

/// Reproduce column-major sampling, including the draws which apply to only
/// one club or shot type. Material parameters and weather use a separate RNG.
pub fn generate(n: usize, seed: u32, options: Options) -> Result<Vec<Trial>> {
    generate_revision(n, seed, options, super::Revision::BagV3)
}
pub(super) fn generate_revision(
    n: usize,
    seed: u32,
    options: Options,
    revision: super::Revision,
) -> Result<Vec<Trial>> {
    let Options {
        extended,
        images,
        misses,
        rebound_shift,
        short_game,
        allow_partial,
    } = options;
    let clubs = bag();
    let mut rows = assignments(n, seed, images, misses)?;
    let mut rng = Rng::from_words([seed, 197, 0, 0]);
    let mut chips = Rng::from_words([seed, 199, 0, 0]);
    let mut uniform = |a, b| draws(&mut rng, n, a, b);
    let full = if extended {
        uniform(0.54, 1.19)
    } else {
        uniform(0.66, 1.12)
    };
    let chip = uniform(0.12, 0.29);
    let fraction = uniform(0.88, 1.08);
    let slow = uniform(0.31, 0.38);
    let medium = uniform(0.24, 0.30);
    let fast = uniform(0.18, 0.23);
    let soft_speed = uniform(66., 84.);
    let mut path = if extended {
        uniform(-17., 17.)
    } else {
        uniform(-10., 10.)
    };
    let mut face = uniform(-4., 4.);
    for (f, p) in face.iter_mut().zip(&path) {
        *f += p;
    }
    let driver = uniform(-4., 8.);
    let wood = uniform(-7., 3.);
    let iron = uniform(-10., 2.);
    let loft_noise = uniform(-10., 5.);
    let height_noise = uniform(-4., 4.);
    let side_noise = uniform(-6., 6.);
    for (shape, sign, curve) in [
        ("draw", -1., false),
        ("fade", 1., false),
        ("hook", -1., true),
        ("slice", 1., true),
    ] {
        let paths = if curve {
            uniform(5., 10.)
        } else {
            uniform(2., 5.)
        };
        let faces = if curve {
            uniform(7., 15.)
        } else {
            uniform(2., 4.5)
        };
        for (i, r) in rows.iter().enumerate() {
            if r.kind == shape {
                path[i] = -sign * paths[i];
                face[i] = path[i] + sign * faces[i];
            }
        }
    }
    let low = uniform(-1., 1.);
    let downward = uniform(-6., -1.);
    let high = uniform(6., 13.);
    let soft_loft = uniform(4., 9.);
    let soft_attack = uniform(-5., 0.);
    let open = uniform(9., 23.);
    let opened_loft = uniform(4., 13.);
    let thin = uniform(-15., -10.);
    let steep = uniform(-14., -5.);
    let chunk = uniform(6., 15.);
    let loss = uniform(0.22, 0.67);
    let edge = uniform(5., 13.);
    let shank_yaw = uniform(43., 68.);
    let shank_pitch = uniform(8., 20.);
    let soft = rows
        .iter()
        .map(|a| a.kind == "soft-high" && clubs[a.club].family == Family::Iron)
        .collect::<Vec<_>>();
    for (i, a) in rows.iter_mut().enumerate() {
        if soft[i] {
            a.material = 1;
        }
    }
    let mut profile = vec![[0.; 2]; n];
    for (material, choices) in PROFILES.iter().enumerate() {
        for (i, a) in rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.material == material)
        {
            let selected = choices[rng.index(choices.len())];
            profile[i] = if soft[i] { [7., 42.6] } else { selected };
            debug_assert_eq!(a.material, material);
        }
    }
    for v in &mut profile {
        v[0] = (v[0] + 0.27 * rng.normal()).clamp(3., 14.);
    }
    for v in &mut profile {
        v[1] = (v[1] + 0.23 * rng.normal()).clamp(40., 45.);
    }
    let response = draws(&mut rng, n, -0.19, 0.16);
    let damping = match revision {
        super::Revision::BagV2 => draws(&mut rng, n, 0., 0.003),
        super::Revision::BagV3 => draws(&mut rng, n, 0.5, 2.1),
    };
    let mut physics = Rng::from_words([seed, 198, 0, 0]);
    let stiffness = draws(&mut physics, n, 0.65, 1.45);
    let forward = draws(&mut physics, n, -4., 4.);
    let right = draws(&mut physics, n, -4., 4.);
    let regular_cor = draws(&mut rng, n, 0.68, 0.83);
    let grip = draws(&mut rng, n, 0.55, 1.);
    let reg_friction = draws(&mut rng, n, 0.08, 0.32);
    let foam_friction = draws(&mut rng, n, 0.08, 0.32);
    let texture = draws(&mut physics, n, 0., 1.);
    let decay = draws(&mut physics, n, 0.10, 0.45);
    let mut output = Vec::with_capacity(n);
    for (i, a) in rows.into_iter().enumerate() {
        let club = clubs[a.club];
        let mut backswing = match a.kind {
            "chip" => chip[i],
            "half" => 0.5,
            "three-quarter" | "soft-high" => 0.75,
            _ => 1.,
        };
        let mut fraction = if backswing < 1. {
            backswing.powf(0.8) * fraction[i]
        } else {
            1.
        };
        let mut full = if soft[i] {
            soft_speed[i]
        } else {
            full[i] * club.speed
        };
        let mut speed = full * fraction;
        if short_game && a.kind == "chip" {
            speed = 3. + 37. * chips.uniform();
            full = full.max(speed / 0.65);
            fraction = speed / full;
            backswing = fraction.powf(1.25);
        }
        let downswing = match a.tempo {
            "slow" => slow[i],
            "medium" => medium[i],
            _ => fast[i],
        };
        let mut attack = match club.family {
            Family::Driver => driver[i],
            Family::Wood | Family::Hybrid => wood[i],
            _ => iron[i],
        };
        let mut loft = club.loft + loft_noise[i];
        let mut height = height_noise[i];
        let mut side = side_noise[i];
        let mut retained = 1.;
        match a.kind {
            "stinger" => {
                loft = (club.loft * 0.44).clamp(6., 14.) + low[i];
                attack = downward[i];
            }
            "soft-high" if soft[i] => {
                loft = club.loft + soft_loft[i];
                attack = soft_attack[i];
            }
            "high" | "soft-high" => loft += high[i],
            "open-face" => {
                face[i] = path[i] + open[i];
                loft += opened_loft[i];
            }
            "thin" => height = thin[i],
            "chunk" => {
                attack = steep[i];
                height = chunk[i];
                retained = loss[i];
            }
            "shank" => {
                side = if matches!(club.family, Family::Iron | Family::Wedge) {
                    -41.
                } else {
                    -46.
                }
            }
            _ => {}
        }
        loft = loft.max(attack + 3.).clamp(5., 73.);
        let velocity = direction(path[i], attack) * (0.44704 * speed * retained);
        let (contact, normal) = match a.kind {
            "thin" => ("leading-edge", direction(face[i], edge[i])),
            "shank" => ("hosel", direction(path[i] + shank_yaw[i], shank_pitch[i])),
            _ => ("face", direction(face[i], loft)),
        };
        let head_mass = club.mass / (1. + (side / 50.).powi(2) + (height / 38.).powi(2));
        let [grams, diameter] = profile[i];
        let stiffness = [12000., 22000., 28000., 45000.][a.material] * stiffness[i];
        let recovery = (REBOUND[a.material] + response[i] + rebound_shift + 0.075)
            .clamp(0.03, 0.98)
            .powi(2);
        let [strain, rebound, absorbed_j] = match revision {
            super::Revision::BagV2 => {
                let closing = velocity.dot(normal);
                if closing <= 0. {
                    return Err("invalid closing speed".into());
                }
                let rebound = (REBOUND[a.material] + response[i] - damping[i] * (closing - 25.)
                    + rebound_shift)
                    .clamp(0.03, 0.89);
                [0., rebound, 0.]
            }
            super::Revision::BagV3 => compression(
                velocity.dot(normal),
                head_mass,
                grams / 1000.,
                diameter / 1000.,
                stiffness,
                recovery,
                damping[i],
            )?,
        };
        let strike = |g: f64, mm: f64, cor, grip, friction| -> Result<[f64; 5]> {
            let law = Contact {
                head_mass,
                mass: g / 1000.,
                radius: mm / 2000.,
                cor,
                friction,
                grip,
            };
            let (v, w) = law.impact(velocity, normal)?;
            let mut launch = launch_values(v, w);
            launch[1] = launch[1].max(0.2);
            if a.kind == "thin" {
                launch[3] *= 0.53;
            }
            Ok(launch)
        };
        let regulation = strike(45.93, 42.67, regular_cor[i], 1., reg_friction[i])?;
        let practice = strike(grams, diameter, rebound, grip[i], foam_friction[i])?;
        let scale = if a.light == "dim" || a.clutter {
            1.2
        } else {
            0.9
        };
        let mut observation = practice;
        for (o, s) in observation.iter_mut().zip([1.5, 0.75, 0.65, 150., 3.]) {
            *o += rng.normal() * s * scale;
        }
        for k in [0, 3] {
            observation[k] = observation[k].max(0.01);
        }
        let outside = matches!(a.venue, "range" | "course");
        output.push(Trial {
            assignment: a,
            nominal: club.loft,
            full,
            fraction,
            speed,
            backswing,
            downswing,
            path: path[i],
            attack,
            face: face[i],
            loft,
            side,
            height,
            length: club.length,
            tee: 0.,
            contact,
            normal: normal.to_array(),
            loss: retained,
            grams,
            diameter,
            rebound,
            stiffness,
            strain,
            recovery,
            damping: damping[i],
            absorbed_j,
            texture: texture[i],
            decay: decay[i],
            air_forward: if outside { forward[i] } else { 0. },
            air_right: if outside { right[i] } else { 0. },
            practice,
            regulation,
            observation,
        });
    }
    for row in &mut output {
        let height = 0.022 + (0.048 - 0.022) * rng.uniform();
        row.tee = if short_game {
            0.
        } else if row.assignment.club == 0 {
            height
        } else {
            0.002
        };
    }
    if short_game {
        for club in 0..8 {
            let selected = output
                .iter_mut()
                .filter(|r| r.assignment.club == club)
                .collect::<Vec<_>>();
            let n = selected.len();
            let limit = if club == 0 { 0.070 } else { 0.035 };
            let step = limit / n.saturating_sub(1).max(1) as f64;
            for (r, j) in selected.into_iter().zip(rng.permutation(n)) {
                if club == 0 || j % 2 == 1 {
                    // linspace writes its endpoint exactly. The multiply can
                    // overshoot by one ulp on the 7W delivery test panel.
                    r.tee = if n > 1 && j + 1 == n {
                        limit
                    } else {
                        step * j as f64
                    };
                }
            }
        }
    }
    if !allow_partial {
        validate(&output, images, misses)?;
    }
    Ok(output)
}

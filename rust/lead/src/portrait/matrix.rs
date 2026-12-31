//! Assumed shot distributions from the 33-club benchmark. Keep the draws
//! in the original order, including unselected alternatives in each group.
use super::*;
use crate::{
    impact::contact::random::Rng,
    launch::RADIUS,
    spin_evidence::simulation::{curriculum, direction, launch_values, Contact},
};
use serde_json::json;
use std::sync::LazyLock;

pub const FACE_SLOTS: [&str; 5] = ["full", "heel", "toe", "high-face", "low-face"];
pub const STRIKE_PROFILES: [&str; 2] = ["centered", "challenge"];
const SHAPES: [(&str, f64, f64, f64, f64); 6] = [
    ("draw", 3., -1., 4., 13.),
    ("fade", -3., 1., 4., 13.),
    ("hook", 7., -1., 20., 44.),
    ("slice", -7., 1., 20., 44.),
    ("pull-hook", -2., -1., 22., 48.),
    ("push-slice", 2., 1., 22., 48.),
];
static MATRIX: LazyLock<Vec<(String, [f64; 4])>> = LazyLock::new(clubs);
pub(crate) fn family(name: &str) -> &'static str {
    match name {
        "Driver" => "driver",
        "Putter" => "putter",
        s if s.ends_with('i') => "iron",
        s if s.ends_with('H') => "hybrid",
        s if s.ends_with('W') && s.as_bytes()[0].is_ascii_digit() => "wood",
        _ => "wedge",
    }
}
pub fn cases() -> Vec<(&'static str, &'static str)> {
    let mut pairs = vec![];
    for (name, _) in MATRIX.iter() {
        let group = family(name);
        let extra: &[&str] = match group {
            "driver" => &["sky", "low-drive", "long-drive", "400-yard", "pop-up"],
            "wood" => &["off-deck", "sky", "low-drive"],
            "hybrid" => &["recovery", "stinger"],
            "iron" => &["punch", "stinger", "shank", "bump-run", "chip", "flyer"],
            "wedge" => &[
                "10%", "35%", "60%", "90%", "chip", "pitch", "bump-run", "flop", "bunker", "shank",
                "flyer", "heavy",
            ],
            _ => &["tap-in", "lag", "whiff"],
        };
        if group != "putter" {
            for kind in [
                "full",
                "25%",
                "50%",
                "75%",
                "choke-down",
                "thin",
                "chunk",
                "top",
                "toe",
                "heel",
                "high-face",
                "low-face",
                "push",
                "pull",
                "whiff",
            ]
            .into_iter()
            .chain(SHAPES.map(|v| v.0))
            {
                pairs.push((name.as_str(), kind));
            }
        }
        pairs.extend(extra.iter().map(|&kind| (name.as_str(), kind)));
    }
    pairs
}
pub type Job = (u32, String, String, bool);
pub fn plan(split: &str) -> Result<Vec<Job>> {
    let (start, seed) = match split {
        "train" => (4100000, 124),
        "test" => (4200000, 125),
        _ => return Err("unknown shot split".into()),
    };
    let mut by_kind = Vec::<(&str, Vec<&str>)>::new();
    for (name, kind) in cases() {
        match by_kind.iter_mut().find(|v| v.0 == kind) {
            Some((_, group)) => group.push(name),
            None => by_kind.push((kind, vec![name])),
        }
    }
    let mut jobs = vec![];
    for (kind, group) in by_kind {
        let n = group.len();
        let mut count = n.max(12);
        if split == "train" {
            count = (4 * n).max(48);
            if kind.ends_with('%') || matches!(kind, "chip" | "pitch" | "flop" | "choke-down") {
                count += 2 * n;
            }
        }
        jobs.extend((0..count).map(|i| (group[i % n], kind, i / n)));
    }
    Ok(Rng::new(seed)
        .permutation(jobs.len())
        .into_iter()
        .enumerate()
        .map(|(j, i)| {
            let (club, kind, rep) = jobs[i];
            (
                start + j as u32,
                club.to_owned(),
                kind.to_owned(),
                (if split == "train" { rep } else { j }) % 4 == 3,
            )
        })
        .collect())
}
pub fn training_plan(split: &str) -> Result<Vec<Job>> {
    let mut jobs = plan(split)?;
    let key = format!("shots-{split}");
    let (_, start) = curriculum::VIDEO
        .into_iter()
        .find(|p| p.0 == key)
        .ok_or("missing curriculum split")?;
    // The supplemental panel is exactly the first complete camera block.
    // Keep its sampled order and avoid redrawing 928 siblings for each row.
    for (index, trial) in curriculum::block(&key, 0)?.iter().enumerate() {
        let seed = start + index as u32;
        let row = trial.scenario(&key, seed);
        jobs.push((
            seed,
            row["club"].as_str().ok_or("no club")?.to_owned(),
            row["kind"].as_str().ok_or("no kind")?.to_owned(),
            row["foam"].as_bool().ok_or("no material")?,
        ));
    }
    Ok(jobs)
}

fn joint(
    group: &str,
    length: f64,
    seed: u64,
    profile: &str,
    [face, path, loft]: [f64; 3],
) -> Result<(f64, f64, f64, Value)> {
    if !STRIKE_PROFILES.contains(&profile) || group == "putter" {
        return Err("unsupported joint strike profile or club".into());
    }
    if (8000000..9000000).contains(&seed) || (10000000..11000000).contains(&seed) {
        return Err("reserved benchmark seed".into());
    }
    let wood = matches!(group, "driver" | "wood" | "hybrid");
    let mut rng = Rng::from_words(if seed <= u32::MAX as u64 {
        [seed as u32, 421, 0, 0]
    } else {
        [seed as u32, (seed >> 32) as u32, 421, 0]
    });
    let (sl, cl) = loft.to_radians().sin_cos();
    let depth = if wood {
        41. * sl + (64. * sl).hypot(30. * cl)
    } else {
        20. * sl + 10. * cl
    };
    let tee = (depth - 21.3 * (1. - sl)).max(0.) + 2. + 14. * rng.uniform();
    let normal = direction(face, loft);
    let lateral = direction(face + 90., 0.);
    let vertical = normal.cross(lateral);
    let shaft = direction(path - 90., 57. + 10. * (1.15 - length));
    let (mut outside, mut ground, mut hosel) = (0, 0, 0);
    for _ in 0..256 {
        let (side, height) = if profile == "centered" {
            (9. * rng.normal(), 5. * rng.normal())
        } else if wood {
            (-48. + 96. * rng.uniform(), -24. + 48. * rng.uniform())
        } else {
            (-46. + 92. * rng.uniform(), -10. + 42. * rng.uniform())
        };
        let inside = if wood {
            (41_f64 / 64.).powi(2) + (side / 62.).powi(2) + (height / 30.).powi(2) < 1.
        } else {
            let top = if group == "iron" { 38. } else { 48. } + 9. * side / 45.;
            side.abs() < 42.6 - 4. * (side / 45.).powi(2) && height > -6.6 && height < top - 3.4
        };
        if !inside {
            outside += 1;
            continue;
        }
        if 21.3 * (1. - sl) + tee - height * cl < depth {
            ground += 1;
            continue;
        }
        let gap =
            32.3 * normal + (side + if wood { 46. } else { 41. }) * lateral + height * vertical;
        if (gap - gap.dot(shaft).max(0.) * shaft).length() < 28.8 {
            hosel += 1;
            continue;
        }
        return Ok((
            side,
            height,
            tee / 1000.,
            json!({"outside_face":outside,"ground":ground,"hosel":hosel}),
        ));
    }
    Err(format!("no supported face contact for seed {seed}"))
}

fn draw(rng: &mut Rng, lo: f64, hi: f64) -> f64 {
    lo + (hi - lo) * rng.uniform()
}
pub fn sample(
    name: &str,
    kind: &str,
    seed: u64,
    foam: bool,
    foam_grams: Option<f64>,
    profile: Option<&str>,
) -> Result<Value> {
    let (_, [nominal, speed, meter, mass]) = *MATRIX
        .iter()
        .find(|(c, _)| c == name)
        .ok_or("unknown matrix club")?;
    let group = family(name);
    let mut rng = Rng::new(seed);
    let mut u = |lo, hi| draw(&mut rng, lo, hi);
    let mut full = speed * u(0.69, 1.13);
    let mut fraction = match kind.strip_suffix('%') {
        Some(p) => p.parse::<f64>().map_err(err)? / 100.,
        None => 1.,
    };
    let mut path = u(-10., 10.);
    let mut face = path + u(-4., 4.);
    let mut attack = match group {
        "driver" => u(-4., 8.),
        "wood" | "hybrid" => u(-7., 2.),
        _ => u(-10., 1.),
    };
    let mut loft = (nominal + u(-9., 3.)).max(4.);
    let mut tee = if group == "driver" {
        u(0.022, 0.048)
    } else {
        0.002
    };
    let (mut side, mut height) = (u(-6., 6.), u(-4., 4.));
    let mut length = meter;
    let shape = SHAPES.into_iter().find(|v| v.0 == kind);
    if let Some((_, base, sign, lo, _)) = shape {
        path = base + u(-1., 1.);
        face = path + sign * if lo == 4. { u(1.8, 3.5) } else { u(5., 10.) };
    } else {
        match kind {
            "push" | "pull" => {
                path = if kind == "push" { 1. } else { -1. } * u(8., 18.);
                face = path + u(-0.7, 0.7);
            }
            "choke-down" => {
                length -= u(0.025, 0.085);
                fraction = u(0.62, 0.91);
            }
            "punch" | "stinger" | "low-drive" | "recovery" => {
                loft = u(4., 13.);
                attack = u(-7., -1.);
                fraction = u(0.7, 1.);
            }
            "off-deck" => {
                tee = 0.;
                attack = u(-6., 0.);
            }
            "toe" | "heel" | "shank" => {
                let v = [u(19., 32.), u(-34., -21.), u(-44., -38.)];
                side = v[match kind {
                    "toe" => 0,
                    "heel" => 1,
                    _ => 2,
                }];
            }
            "high-face" | "low-face" | "thin" | "top" => {
                let v = [u(12., 19.), u(-10., -6.), u(-14., -9.), u(-22., -16.)];
                height = v[match kind {
                    "high-face" => 0,
                    "low-face" => 1,
                    "thin" => 2,
                    _ => 3,
                }];
            }
            "chunk" | "heavy" => {
                attack = u(-14., -5.);
                height = u(7., 16.);
            }
            "sky" | "pop-up" => {
                tee = u(0.042, 0.056);
                height = u(22., 30.);
                attack = u(-5., 6.);
            }
            "chip" | "pitch" | "bump-run" | "flop" | "bunker" => {
                let i = match kind {
                    "chip" => 0,
                    "pitch" => 1,
                    "bump-run" => 2,
                    "flop" => 3,
                    _ => 4,
                };
                fraction = [
                    u(0.1, 0.32),
                    u(0.29, 0.66),
                    u(0.14, 0.41),
                    u(0.47, 0.9),
                    u(0.38, 0.84),
                ][i];
                loft = [
                    u(19., 42.),
                    u(34., 55.),
                    u(7., 18.),
                    u(61., 76.),
                    u(48., 68.),
                ][i];
                attack = if kind == "bunker" {
                    u(-12., -3.)
                } else {
                    u(-7., 1.)
                };
            }
            "long-drive" | "400-yard" => {
                full = if kind == "long-drive" {
                    u(124., 146.)
                } else {
                    u(148., 154.)
                };
                path = u(-2., 2.);
                face = path + u(-0.7, 0.7);
                attack = u(4., 9.);
                loft = u(13., 19.);
            }
            _ if group == "putter" => {
                full = if kind == "tap-in" {
                    u(1.5, 4.)
                } else {
                    u(6., 14.)
                };
                loft = 3.;
                attack = 1.;
                face = u(-3., 3.);
                path = u(-3., 3.);
            }
            _ => {}
        }
    }
    let mut data = json!({});
    let kind = if let Some(profile) = profile {
        if !FACE_SLOTS.contains(&kind) {
            return Err("joint sampling requires a full-swing face slot".into());
        }
        let rejected;
        (side, height, tee, rejected) = joint(group, meter, seed, profile, [face, path, loft])?;
        data = json!({"strike_profile":profile,"source_kind":kind,"rejected":rejected});
        "full"
    } else {
        kind
    };
    let foam = foam && !matches!(kind, "400-yard" | "long-drive" | "tap-in" | "lag");
    let mut grams = if foam {
        [4., 9., 13.][rng.index(3)]
    } else {
        45.93
    };
    if let Some(g) = foam_grams {
        if !foam || ![4., 7., 9., 13.].contains(&g) {
            return Err("unsupported foam profile".into());
        }
        grams = g;
    }
    let cor = match grams {
        4. => 0.28,
        7. | 9. => 0.42,
        13. => 0.56,
        _ => 0.8,
    };
    let radius = if foam { 0.0213 } else { RADIUS };
    let speed = full * fraction;
    let mut u = |lo, hi| draw(&mut rng, lo, hi);
    let loss = match kind {
        "chunk" | "heavy" => u(0.2, 0.61),
        "bunker" => u(0.45, 0.78),
        _ => 1.,
    };
    let velocity = direction(path, attack) * speed * 0.44704 * loss;
    let normal = direction(face, loft);
    let effective = mass / (1. + (side / 50.).powi(2) + (height / 38.).powi(2));
    let contact = Contact {
        head_mass: effective,
        mass: grams / 1000.,
        radius,
        cor,
        friction: u(0.12, 0.33),
        grip: u(0.6, 0.95),
    };
    let (v, w) = contact.impact(velocity, normal)?;
    let [mut mph, mut elev, mut az, mut rpm, mut tilt] = launch_values(v, w);
    tilt -= side
        * if matches!(group, "wood" | "hybrid" | "driver") {
            0.5
        } else {
            0.12
        };
    rpm -= height * 35.;
    if let Some((_, _, sign, lo, hi)) = shape {
        tilt = sign * u(lo, hi);
    }
    match kind {
        "sky" | "pop-up" => {
            mph *= u(0.35, 0.72);
            elev = u(43., 73.);
            rpm = u(2800., 7900.);
        }
        "thin" => {
            elev = u(2., 9.);
            rpm *= 0.52;
        }
        "top" => {
            mph *= u(0.24, 0.64);
            elev = u(0.25, 2.5);
            tilt = u(150., 179.);
        }
        "shank" => {
            az = u(32., 70.);
            elev = u(3., 19.);
            mph *= u(0.45, 0.83);
        }
        "flyer" => {
            rpm *= 0.46;
            mph *= 1.04;
        }
        "400-yard" => {
            mph = u(225.5, 226.5);
            elev = u(16.8, 17.2);
            az = u(-0.6, 0.6);
            rpm = u(2300., 2400.);
            tilt = u(-1., 1.);
        }
        _ => {}
    }
    let shot = [
        mph.clamp(1., 230.),
        elev.clamp(0.2, 82.),
        az.clamp(-80., 80.),
        rpm.clamp(30., 15500.),
        tilt.clamp(-179., 179.),
    ];
    let mut result = json!({"seed":seed,"club":name,"kind":kind,"full":full,"fraction":fraction,"speed":speed,"path":path,"attack":attack,
        "face":face,"loft":loft,"side":side,"height":height,"length":length,"tee":tee,"loss":loss,"wind":if kind=="400-yard"{15}else{0},
        "shot":shot,"foam":foam,"grams":grams,"miss":kind=="whiff"});
    result
        .as_object_mut()
        .unwrap()
        .append(data.as_object_mut().unwrap());
    Ok(result)
}

#[cfg(test)]
mod tests;

//! Original specialty swings use the published constant foam drag.
//! Bag curriculum events supply a separate, explicit practice-ball air law.
use super::*;
use crate::{
    launch::FoamAir,
    spin_evidence::simulation::{bag, curriculum::NAMES},
};
use std::f64::consts::PI;

#[test]
fn camera_samples_follow_full_foam_flight() -> Result<()> {
    use crate::spin_evidence::simulation::curriculum::{block, VIDEO};
    let (split, start) = VIDEO.into_iter().find(|(s, _)| *s == "field-test").unwrap();
    let rows = block(split, 0)?;
    let (i, r) = rows
        .iter()
        .enumerate()
        .find(|(_, r)| {
            r.assignment.foam && r.assignment.kind == "full" && r.assignment.venue == "range"
        })
        .unwrap();
    let swing = Swing::matrix(&r.scenario(split, start + i as u32))?;
    let mut trace = Vec::new();
    let air = FoamAir {
        grams: r.grams,
        diameter_mm: r.diameter,
        surface: r.texture,
        wind_forward: r.air_forward,
        wind_right: r.air_right,
        decay: r.decay,
    };
    launch::simulate(
        r.practice,
        Air::Foam(air),
        1. / 960.,
        r.tee,
        Some(&mut trace),
    )?;
    assert_eq!(swing.route.len(), 109);
    assert!(trace.len() >= 109);
    for (p, q) in swing.route.iter().zip(trace) {
        let actual = V::from_slice(&p[1..]) + swing.origin;
        let flight = V::from_slice(&q[1..]) + V::Z * swing.radius;
        assert!((actual - flight).length() < 1e-10);
    }
    Ok(())
}

impl Swing {
    pub fn matrix(row: &Value) -> Result<Self> {
        let n = |k: &str| number(row, k);
        let opt = |k: &str| {
            row.get(k)
                .filter(|v| !v.is_null())
                .map(|_| n(k))
                .transpose()
        };
        let key = row["club"].as_str().ok_or("expected club")?;
        let curriculum = row.get("curriculum").is_some();
        let (club, _, mut mass) = equipment(key)?;
        if curriculum {
            let i = NAMES
                .iter()
                .position(|&name| name == key)
                .ok_or("unknown curriculum club")?;
            mass = bag()[i].mass;
        }
        let seed = u32::try_from(row["seed"].as_u64().ok_or("missing seed")?)
            .map_err(|_| "seed out of range")?;
        let foam = row["foam"].as_bool().ok_or("missing ball type")?;
        let miss = row["miss"].as_bool().ok_or("missing strike state")?;
        let grams = n("grams")?;
        let radius = if foam {
            opt("diameter")?.unwrap_or(42.6) / 2000.
        } else {
            RADIUS
        };
        let origin = V::Z * (radius + n("tee")?);
        let downswing = opt("downswing")?;
        if radius <= 0. || grams <= 0. || downswing.is_some_and(|d| d <= 0.) {
            return Err("invalid delivery or ball".into());
        }
        let path = n("path")?;
        let face = n("face")?;
        let length = n("length")?;
        let velocity = direction(path, n("attack")?) * n("speed")? * 0.44704 * n("loss")?;
        let normal = direction(face, n("loft")?);
        let lateral = direction(face + 90., 0.);
        let basis = M::from_cols(normal, lateral, normal.cross(lateral));
        let shaft = direction(path - 90., 57. + 10. * (1.15 - length));
        let local_center = if club == 0 {
            V::new(-0.04, 0., 0.)
        } else {
            V::new(-0.008, 0., 0.013)
        };
        let mut contact =
            origin - normal * radius - basis * V::new(0., n("side")?, n("height")?) / 1000.;
        let actual = || {
            serde_json::from_value::<[f64; 3]>(row["normal"].clone())
                .map(V::from_array)
                .map_err(|_| "missing contact normal")
        };
        match row["contact"].as_str() {
            Some("hosel") => {
                contact = origin - actual()? * (radius + 0.0074)
                    + lateral * if club == 0 { 0.046 } else { 0.041 }
                    + normal * 0.011
                    - shaft * 0.022;
            }
            Some("leading-edge") => contact += (normal - actual()?) * radius,
            _ => {}
        }
        if miss {
            contact += V::new(0., 0.16, 0.055);
        }
        let center = contact + basis * local_center;
        let hinge = velocity
            .cross(shaft)
            .try_normalize()
            .ok_or("degenerate delivery arc")?;
        let arm = velocity.cross(hinge).normalize() * (length + 0.48);
        let shot: Shot =
            serde_json::from_value(row["shot"].clone()).map_err(|_| "invalid matrix launch")?;
        let mut decay = 0.;
        let compression = curriculum && row["curriculum"] != "bag-v2";
        let air = if foam && compression {
            decay = n("decay")?;
            Air::Foam(FoamAir {
                grams,
                diameter_mm: radius * 2000.,
                surface: n("texture")?,
                wind_forward: n("air_forward")?,
                wind_right: n("air_right")?,
                decay,
            })
        } else {
            Air::default()
        };
        let physics = Dynamics::new(shot, air)?;
        let initial = physics.initial();
        let mut v = if miss { V::ZERO } else { initial.velocity };
        let arc = Arc::Matrix {
            rate: velocity.length() / arm.length(),
            recoil: -v * (grams / 1000.) / mass,
            local_center,
            downswing,
            decay,
        };
        let wind = V::X * n("wind")? * 0.44704;
        let drag = 0.5 * 1.184 * PI * radius * radius * 0.35 / (grams / 1000.);
        let dt = 1. / 960.;
        let mut route = vec![[0.; 4]];
        let mut ground = false;
        let mut pos = origin;
        for i in 0..108 {
            if !miss {
                if ground {
                    pos += v * dt;
                    v *= 0.997;
                } else if foam && !compression {
                    let a = -drag * v.length() * v - V::Z * 9.80665;
                    pos += v * dt + 0.5 * a * dt * dt;
                    v += a * dt;
                } else {
                    let breeze = if foam { V::ZERO } else { wind };
                    (pos, v) = physics.step(pos, v - breeze, i as f64 * dt, dt)?;
                    pos += breeze * dt;
                    v += breeze;
                }
                if pos.z < radius {
                    pos.z = radius;
                    v.z = 0.;
                    ground = true;
                }
            }
            let p = pos - origin;
            route.push([(i + 1) as f64 * dt, p.x, p.y, p.z]);
        }
        Ok(Self {
            origin,
            axis: initial.axis,
            omega: if miss { 0. } else { shot[3] * PI / 30. },
            radius,
            twist: V::ZERO,
            net: opt("net")?,
            club,
            center,
            basis,
            arm,
            hinge,
            shaft,
            texture: texture(seed),
            arc,
            route,
            miss,
        })
    }
}

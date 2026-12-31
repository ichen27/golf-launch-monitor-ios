//! Original three-club optical experiment. The optional 9 g practice
//! scenario is illustrative and is independent of the bag transfer model.
use super::*;
use crate::{impact::contact::random::Rng, spin_evidence::simulation::launch_values};
const BALL: f64 = 0.04593;

pub fn collide(
    incoming: V,
    normal: V,
    mass: f64,
    restitution: f64,
    friction: f64,
) -> Result<[V; 3]> {
    let closing = incoming.dot(normal);
    if !incoming.is_finite()
        || !normal.is_finite()
        || (normal.length_squared() - 1.).abs() > 1e-5
        || closing <= 0.
        || !mass.is_finite()
        || mass <= 0.
        || !friction.is_finite()
        || friction <= 0.
        || !(0.0..=1.).contains(&restitution)
    {
        return Err("invalid incoming contact or mass".into());
    }
    let inverse = 1. / BALL + 1. / mass;
    let j = (1. + restitution) * closing / inverse;
    let tangent = (incoming - normal * closing) / (inverse + 2.5 / BALL);
    let tangent = tangent * (friction * j / tangent.length().max(1e-9)).min(1.);
    let impulse = normal * j + tangent;
    Ok([
        impulse / BALL,
        (-normal).cross(tangent) * (2.5 / (RADIUS * BALL)),
        incoming - impulse / mass,
    ])
}

pub struct Delivery {
    pub swing: Swing,
    pub metrics: [f64; 3],
    pub velocity: V,
    pub after: V,
    pub launch: Shot,
    pub mass: f64,
    pub friction: f64,
    pub restitution: f64,
}

impl Delivery {
    pub fn new(seed: u32, foam: bool) -> Result<Self> {
        let mut rng = Rng::new(seed as u64);
        let i = rng.index(3);
        let mut draw = |(a, b): (f64, f64)| a + (b - a) * rng.uniform();
        let speed = draw([(70., 117.), (50., 100.), (35., 83.)][i]);
        let path = draw((-9., 9.));
        let attack = draw([(-3., 7.), (-8., 2.), (-10., 0.)][i]);
        let loft = draw([(11., 19.), (19., 32.), (33., 51.)][i]);
        let face = path + draw((-6., 6.));
        let velocity = direction(path, attack) * speed * 0.44704;
        let normal = direction(face, loft);
        let lateral = direction(face + 90., 0.);
        let basis = M::from_cols(normal, lateral, normal.cross(lateral));
        let mass = [0.203, 0.26, 0.295][i];
        let restitution = draw((0.68, 0.83));
        let friction = draw((0.09, 0.30));
        let radius = if foam { 0.0213 } else { RADIUS };
        let [mut v, spin, after] = if foam {
            let inverse = 1. / 0.009 + 1. / mass;
            let closing = velocity.dot(normal);
            let impulse = normal * 1.42 * closing / inverse
                + (velocity - normal * closing) / (inverse + 2.5 / 0.009);
            let ball = impulse / 0.009;
            [
                ball,
                (-normal).cross(ball) * 2.5 / radius,
                velocity - impulse / mass,
            ]
        } else {
            collide(velocity, normal, mass, restitution, friction)?
        };
        let launch = launch_values(v, spin);
        let origin = V::Z * (radius + if !foam && i == 0 { 0.035 } else { 0.002 });
        let local_center = [
            V::new(-0.049, 0., 0.),
            V::new(-0.008, 0., 0.014),
            V::new(-0.008, 0., 0.019),
        ][i];
        let center = origin - radius * normal + basis * local_center;
        let shaft = direction(path - 90., [58.5, 62., 64.][i] + draw((-3., 3.)));
        let hinge = velocity.cross(shaft).normalize();
        let arm = velocity.cross(hinge).normalize() * draw((1.30, 1.63));
        let texture =
            M::from_quat(DQuat::from_array(std::array::from_fn(|_| rng.normal())).normalize());
        let mut route = vec![[0.; 4]];
        let mut p = V::ZERO;
        let dt = 1. / 960.;
        let regular = if foam {
            None
        } else {
            Some(Dynamics::new(launch, Air::default())?)
        };
        let drag = 0.5 * 1.184 * std::f64::consts::PI * radius * radius * 0.35 / 0.009;
        for i in 0..56 {
            if let Some(physics) = &regular {
                (p, v) = physics.step(p, v, i as f64 * dt, dt)?;
            } else {
                let a = -drag * v.length() * v - 9.80665 * V::Z;
                p += v * dt + 0.5 * a * dt * dt;
                v += a * dt;
            }
            route.push([(i + 1) as f64 * dt, p.x, p.y, p.z]);
        }
        let swing = Swing {
            radius,
            twist: V::ZERO,
            net: None,
            origin,
            axis: spin.normalize(),
            omega: spin.length(),
            club: i as i32,
            center,
            basis,
            arm,
            hinge,
            shaft,
            texture,
            arc: Arc::Matrix {
                rate: velocity.length() / arm.length(),
                recoil: after - velocity,
                local_center,
                downswing: None,
                decay: 0.,
            },
            route,
            miss: false,
        };
        Ok(Self {
            swing,
            metrics: [speed, path, attack],
            velocity,
            after,
            launch,
            mass,
            friction,
            restitution,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restitution_friction_and_angular_momentum() -> Result<()> {
        let n = V::X;
        let input = 40. * n;
        let [v, w, after] = collide(input, n, 0.2, 0.8, 0.1)?;
        assert_eq!(w, V::ZERO);
        assert!((v * BALL + 0.2 * after - 0.2 * input).length() < 1e-12);
        assert!(((v - after).dot(n) - 32.).abs() < 1e-12);
        assert!(collide(-input, n, 0.2, 0.8, 0.1).is_err());
        for f in [0.05, 0.3] {
            let [v, w, _] = collide(input - 18. * V::Z, n, 0.2, 0.75, f)?;
            assert!(v.z.abs() <= f * v.x + 1e-8 && w.y < 0. && w.dot(v).abs() < 1e-8);
        }
        Ok(())
    }
    #[test]
    fn center_derivative_and_impact_contact() -> Result<()> {
        for seed in 0..10 {
            for foam in [false, true] {
                let delivery = Delivery::new(seed, foam)?;
                let swing = delivery.swing;
                let rest = swing.pose(0.);
                assert!((rest.head + swing.radius * rest.face.x_axis - rest.ball).length() < 1e-9);
                assert!(
                    ((swing.center - swing.head_center(-1e-7)) / 1e-7 - delivery.velocity).length()
                        < 0.0002
                );
                assert_eq!(swing.ball(-0.01), rest.ball);
                let turn = swing.pose(0.002).turn;
                assert!((turn.transpose() * turn).abs_diff_eq(M::IDENTITY, 1e-8));
            }
        }
        Ok(())
    }
}

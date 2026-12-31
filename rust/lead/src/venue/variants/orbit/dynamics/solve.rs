//! Inverse dynamics in forward, left, up coordinates. A line segment's two
//! quadrature points reproduce the rotational inertia about its centre.
use super::*;
use crate::venue::{omni_stage::reference::smooth, variants::response::segments};
use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Default)]
struct Wrench {
    force: V,
    moment: V,
}
#[derive(Clone, Copy, Default)]
pub struct Plate {
    pub force: V,
    pub moment: V,
    pub cop: V,
}

/// Bound shear and yaw by a shared friction budget. Residual loads remain
/// visible when no combination of the two estimated contacts closes it.
pub(super) fn support(force: V, moment: V, feet: [V; 2], active: [bool; 2], mu: f64) -> [Plate; 2] {
    let line = feet[0] - feet[1];
    let cop = V::new(-moment.y, moment.x, 0.) / force.z.max(1e-9);
    let share = match active {
        [true, true] => ((cop - feet[1]).dot(line) / line.length_squared().max(1e-8)).clamp(0., 1.),
        [true, false] => 1.,
        _ => 0.,
    };
    let desired = feet[1] + line * share;
    let max = V::new(0.050, 0.130, 0.);
    let shift = (cop - desired).clamp(-max, max);
    let mut projected = if force.z > 0. && active.contains(&true) {
        force
    } else {
        V::ZERO
    };
    let scale = (mu * projected.z / projected.truncate().length().max(1e-9)).min(1.);
    projected.x *= scale;
    projected.y *= scale;
    let yaw = moment.z - (desired + shift).cross(projected).z;
    let lever = line.length().max(1e-9);
    let axis = V::Z.cross(line) / lever * yaw.signum();
    let mut loads = [projected * share, projected * (1. - share)];
    let mut couple = yaw.abs() / lever;
    let room = |f: V| (mu * f.z).powi(2) - f.truncate().length_squared();
    for (sign, f) in [1., -1.].into_iter().zip(loads) {
        let d = sign * axis.dot(f);
        couple = couple.min((room(f) + d * d).max(0.).sqrt() - d);
    }
    let push = axis * couple.max(0.);
    loads[0] += push;
    loads[1] -= push;
    let mut plates = [0, 1].map(|i| {
        let cop = feet[i] + shift;
        Plate {
            force: loads[i],
            moment: cop.cross(loads[i]),
            cop,
        }
    });
    let limits = loads.map(|f| 0.055 * room(f).max(0.).sqrt());
    let remaining = moment.z - plates[0].moment.z - plates[1].moment.z;
    let fraction = (remaining / (limits[0] + limits[1]).max(1e-9)).clamp(-1., 1.);
    for (p, limit) in plates.iter_mut().zip(limits) {
        p.moment.z += fraction * limit
    }
    plates
}

fn derivative<T: Copy + Add<Output = T> + Sub<Output = T> + Mul<f64, Output = T>>(
    x: &[T],
    dt: f64,
) -> Vec<T> {
    let last = x.len() - 1;
    (0..=last)
        .map(|k| {
            let d = if k == 0 {
                x[0] * (-3.) + x[1] * 4. - x[2]
            } else if k == last {
                x[k] * 3. - x[k - 1] * 4. + x[k - 2]
            } else {
                x[k + 1] - x[k - 1]
            };
            d * (0.5 / dt)
        })
        .collect()
}
struct Motion {
    dt: f64,
    weighted: Vec<V>,
    energy: Vec<f64>,
    power: Vec<f64>,
}
impl Motion {
    fn add(&mut self, p: &[V], mass: f64, spread: &[Vec<V>]) -> Vec<Wrench> {
        let vel = derivative(p, self.dt);
        let acc = derivative(&vel, self.dt);
        let mut links = Vec::with_capacity(p.len());
        for (k, &pos) in p.iter().enumerate() {
            self.weighted[k] += pos * mass;
            let force = (acc[k] + V::Z * G) * mass;
            links.push(Wrench {
                force,
                moment: pos.cross(force),
            });
            self.energy[k] += mass * (0.5 * vel[k].length_squared() + G * pos.z);
            self.power[k] += force.dot(vel[k]);
        }
        for rail in spread {
            let arm = rail.iter().map(|v| *v / 12_f64.sqrt()).collect::<Vec<_>>();
            let v = derivative(&arm, self.dt);
            let a = derivative(&v, self.dt);
            for k in 0..p.len() {
                let load = a[k] * mass;
                links[k].moment += arm[k].cross(load);
                self.energy[k] += 0.5 * mass * v[k].length_squared();
                self.power[k] += load.dot(v[k]);
            }
        }
        links
    }
}

impl Input {
    pub fn solve(&self, mu: f64, sigma: f64, plates: Option<&[[Plate; 2]]>) -> Result<Output> {
        let Self {
            time,
            joints,
            kg,
            head,
        } = self;
        let n = time.len();
        if n < 21 || time.iter().any(|x| !x.is_finite()) {
            return Err("need a finite, uniform motion clock".into());
        }
        let dt = time[1] - time[0];
        if dt <= 0.
            || time
                .windows(2)
                .any(|w| (w[1] - w[0] - dt).abs() > 1e-9 + 1e-5 * dt)
        {
            return Err("need a finite, uniform motion clock".into());
        }
        if !(10.0..=250.).contains(kg)
            || !(0.005..=0.080).contains(&sigma)
            || !(mu > 0. && mu <= 2.)
        {
            return Err("invalid body or contact assumption".into());
        }
        let filter = |p: Vec<V>| -> Result<Vec<V>> {
            if p.len() != n || p.iter().any(|v| !v.is_finite()) {
                return Err("expected finite N x 3 samples".into());
            }
            Ok(
                smooth(&p.iter().map(V::to_array).collect::<Vec<_>>(), sigma / dt)
                    .into_iter()
                    .map(V::from_array)
                    .collect(),
            )
        };
        let mut q = Vec::with_capacity(21);
        for j in 0..21 {
            q.push(filter(joints.iter().map(|row| row[j]).collect())?);
        }
        // Slot 1, the unused spine control, carries the virtual trunk midpoint.
        q[1] = (0..n).map(|k| (q[0][k] + q[3][k]) * 0.5).collect();
        let mut motion = Motion {
            dt,
            weighted: vec![V::ZERO; n],
            energy: vec![0.; n],
            power: vec![0.; n],
        };
        let mut links = vec![Vec::<Wrench>::new(); 21];
        let mut order = Vec::new();
        let delta = |a: usize, b: usize| (0..n).map(|k| q[a][k] - q[b][k]).collect::<Vec<_>>();
        let mut add = |a: usize, b: usize, frac: f64, mass: f64, width: Option<Vec<V>>| {
            let mut spread = vec![delta(b, a)];
            let center = (0..n)
                .map(|k| q[a][k] + spread[0][k] * frac)
                .collect::<Vec<_>>();
            spread.extend(width);
            links[a] = motion.add(&center, mass, &spread);
            order.push(a);
        };
        segments(|a, b, m, f| {
            if a == 0 {
                add(0, 1, 0.5, kg * m / 2., Some(delta(13, 17)));
                add(1, 3, 0.5, kg * m / 2., Some(delta(6, 10)));
            } else {
                add(a, b, f, kg * m, None)
            }
        });
        let mut total = *kg;
        if let Some(head) = head {
            let mass = head.kg;
            if !(mass > 0. && mass < 2.) {
                return Err("invalid head mass".into());
            }
            total += mass;
            let mut loads = motion.add(&filter(head.path.clone())?, mass, &[]);
            for &(when, impulse) in &head.impulses {
                if !impulse.is_finite() || !(time[0]..=time[n - 1]).contains(&when) {
                    return Err("invalid external impulse".into());
                }
                let k = nearest(time, when);
                let weights = time
                    .iter()
                    .map(|t| (-0.5 * ((t - when) / sigma).powi(2)).exp())
                    .collect::<Vec<_>>();
                let norm = weights.iter().sum::<f64>() * dt;
                if norm <= 0. {
                    return Err("unresolved impulse clock".into());
                }
                for (load, w) in loads.iter_mut().zip(weights) {
                    let force = impulse * (w / norm);
                    load.force -= force;
                    load.moment -= head.path[k].cross(force);
                }
            }
            for j in [8, 12] {
                for (link, load) in links[j].iter_mut().zip(&loads) {
                    link.force += load.force * 0.5;
                    link.moment += load.moment * 0.5;
                }
            }
        }
        let required = (0..n)
            .map(|k| order.iter().map(|&i| links[i][k].force).sum::<V>())
            .collect::<Vec<_>>();
        let mut contacts = vec![[Plate::default(); 2]; n];
        if let Some(p) = plates {
            for i in 0..2 {
                let f = filter(p.iter().map(|v| v[i].force).collect())?;
                let m = filter(p.iter().map(|v| v[i].moment).collect())?;
                let c = filter(p.iter().map(|v| v[i].cop).collect())?;
                for k in 0..n {
                    contacts[k][i] = Plate {
                        force: f[k],
                        moment: m[k],
                        cop: c[k],
                    }
                }
            }
        } else {
            for k in 0..n {
                let moment = order.iter().map(|&i| links[i][k].moment).sum::<V>();
                let feet = [15, 19].map(|j| (q[j][k] * 0.62 + q[j + 1][k] * 0.38).with_z(0.));
                let active = [15, 19].map(|j| q[j + 1][k].z < 0.04 || q[j][k].z < 0.1);
                contacts[k] = support(required[k], moment, feet, active, mu);
            }
        }
        let mut vectors = BTreeMap::new();
        for (i, side) in ["Left", "Right"].into_iter().enumerate() {
            for (link, c) in links[15 + 4 * i].iter_mut().zip(&contacts) {
                link.force -= c[i].force;
                link.moment -= c[i].moment;
            }
            vectors.insert(
                format!("{side}GRF_N"),
                contacts.iter().map(|c| c[i].force).collect(),
            );
            vectors.insert(
                format!("{side}CoP_m"),
                contacts.iter().map(|c| c[i].cop).collect(),
            );
            vectors.insert(
                format!("{side}Free_Nm"),
                contacts
                    .iter()
                    .map(|c| c[i].moment - c[i].cop.cross(c[i].force))
                    .collect(),
            );
        }
        let mut transmit = |child: usize, parent: usize| {
            let name = if child == 1 { "MidSpine" } else { NAMES[child] };
            let branch = std::mem::take(&mut links[child]);
            vectors.insert(
                format!("{name}_N"),
                branch.iter().map(|w| w.force).collect(),
            );
            vectors.insert(
                format!("{name}_Nm"),
                branch
                    .iter()
                    .zip(&q[child])
                    .map(|(w, p)| w.moment - p.cross(w.force))
                    .collect(),
            );
            for (target, load) in links[parent].iter_mut().zip(branch) {
                target.force += load.force;
                target.moment += load.moment
            }
        };
        for offset in [0, 4] {
            for (child, parent) in [(8, 7), (7, 6), (15, 14), (14, 13)] {
                transmit(child + offset, parent + offset)
            }
            transmit(6 + offset, 1);
            transmit(13 + offset, 0);
        }
        transmit(3, 1);
        transmit(1, 0);
        vectors.insert(
            "residual_N".into(),
            links[0].iter().map(|w| w.force).collect(),
        );
        vectors.insert(
            "residual_Nm".into(),
            links[0]
                .iter()
                .zip(&q[0])
                .map(|(w, p)| w.moment - p.cross(w.force))
                .collect(),
        );
        vectors.insert(
            "hands_m".into(),
            (0..n)
                .map(|k| (q[8][k] + q[12][k]) * 0.5 - q[0][k])
                .collect(),
        );
        vectors.insert(
            "com_m".into(),
            motion.weighted.iter().map(|v| *v / total).collect(),
        );
        vectors.insert("required_N".into(), required);
        let work = derivative(&motion.energy, dt)
            .iter()
            .zip(motion.power)
            .map(|(d, p)| d - p)
            .collect();
        Ok(Output {
            time: time.clone(),
            energy: motion.energy,
            work,
            vectors,
        })
    }
}

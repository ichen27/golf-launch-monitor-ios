//! The comparative render uses its own sampled driver, independent of the
//! current live solver. Contact and rollout are clocked separately.
use super::{
    terrain::{smooth, Ground},
    R, YARD,
};
use crate::Result;
use glam::DVec3 as V;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::BTreeMap, fs, path::Path};

pub const LAUNCH: usize = 36;
pub const CONTACT: usize = 180;
pub const REST: usize = 240;
pub const COUNT: usize = 264;
pub const STILLS: [&str; 4] = ["tee", "bunker", "green", "water"];

#[derive(Deserialize)]
struct Preset {
    spin: f64,
    points: Vec<Sample>,
}
#[derive(Deserialize)]
struct Sample {
    t: f64,
    z: f64,
    y: f64,
}
impl Sample {
    fn point(&self) -> V {
        V::new(0., self.y, self.z)
    }
}
fn driver(g: &Ground) -> Result<Vec<V>> {
    let Preset { spin, mut points } =
        serde_json::from_str(include_str!("../../../../studies/cove/Unity/driver.json"))?;
    let n = points.len();
    if n < 2 || points.windows(2).any(|p| p[1].t <= p[0].t) || points[n - 1].z <= 0. {
        return Err("Invalid driver time samples".into());
    }
    let length = points[n - 1].z;
    let landing = g.height(0., length);
    for p in &mut points {
        p.y += landing * p.z / length;
    }
    let last = &points[n - 1];
    let before = &points[n - 2];
    let floor = |mut p: V| {
        p.y = p.y.max(g.height(0., p.z) + R);
        p
    };
    let mut balls = (0..=CONTACT)
        .map(|i| {
            let t = last.t * (i.saturating_sub(LAUNCH) as f64 / (CONTACT - LAUNCH) as f64);
            let j = points.partition_point(|p| p.t < t).clamp(1, n - 1);
            let a = &points[j - 1];
            let b = &points[j];
            floor(a.point().lerp(b.point(), (t - a.t) / (b.t - a.t)))
        })
        .collect::<Vec<_>>();
    let dt = 0.02;
    let mut v = (last.point() - before.point()) / (last.t - before.t);
    let mut z = length;
    let mut samples = vec![balls[CONTACT]];
    for _ in 0..2 {
        v.y = (-v.y * 0.26).max(0.);
        v.z *= 0.44 * (1. - spin / 15500.).max(0.33);
        if v.y < 0.65 || samples.len() > 1 {
            break;
        }
        let mut gap = 0.;
        loop {
            v.y -= 9.81 * dt / YARD;
            z += v.z * dt;
            gap += v.y * dt;
            samples.push(V::new(0., g.height(0., z) + R + gap.max(0.), z));
            if gap <= 0. {
                break;
            }
        }
    }
    while v.z > 0. {
        v.z = (v.z - (1.55 / YARD + 0.025 * YARD * v.z.powi(2)) * dt).max(0.);
        z += v.z * dt;
        samples.push(V::new(0., g.height(0., z) + R, z));
    }
    for i in CONTACT + 1..=REST {
        let t = ((i - CONTACT) * (samples.len() - 1)) as f64 / (REST - CONTACT) as f64;
        let j = t as usize;
        balls.push(floor(
            samples[j].lerp(samples[(j + 1).min(samples.len() - 1)], t.fract()),
        ));
    }
    balls.resize(COUNT, balls[REST]);
    Ok(balls)
}
fn frame(eye: V, aim: V, ball: V, fov: f64) -> Value {
    json!({"eye":eye.to_array(),"aim":aim.to_array(),"ball":ball.to_array(),"fov":fov})
}
fn phase(i: usize) -> [f64; 3] {
    let air = (i.saturating_sub(LAUNCH) as f64 / (CONTACT - LAUNCH) as f64).min(1.);
    [
        smooth(0., 0.3, air),
        smooth(0.65, 1., air),
        smooth(CONTACT as f64, REST as f64, i as f64),
    ]
}
// A centered Hann window smooths the camera, without smoothing the ball.
fn filter(track: &[V]) -> Vec<V> {
    let at = |i: usize| {
        (0..13)
            .map(|k| {
                let weight = (1. - (std::f64::consts::TAU * k as f64 / 12.).cos()) / 12.;
                track[(i + k).saturating_sub(6).min(COUNT - 1)] * weight
            })
            .sum::<V>()
    };
    let initial = at(0);
    (0..COUNT)
        .map(|i| initial.lerp(at(i), smooth(LAUNCH as f64, (LAUNCH + 9) as f64, i as f64)))
        .collect()
}
pub fn timeline() -> Result<Vec<Value>> {
    let g = Ground::load()?;
    let balls = driver(&g)?;
    let mut eyes = vec![];
    let mut aims = vec![];
    for (i, &b) in balls.iter().enumerate() {
        let [follow, close, roll] = phase(i);
        eyes.push(V::new(
            -8.5 * follow + 4.25 * close + 2.5 * roll,
            2.68 + 0.86 * (b.y - R) * (1. - (-b.z / 24.).exp()) + 9. * follow
                - 3. * close
                - 5.5 * roll,
            b.z - 7.15 - 19. * (1. - (-b.z / 19.).exp()) + 10. * close + 10. * roll,
        ));
        let mut target = b;
        target.z += 3.25 + 2. * follow - 2. * close - 2. * roll;
        target.y += (2.68 - R - 10.4 * 9.7f64.to_radians().tan()) * (1. - follow);
        target.y += 1.1 * follow - 0.85 * roll;
        aims.push(target);
    }
    let eyes = filter(&eyes);
    let aims = filter(&aims);
    (0..COUNT)
        .map(|i| {
            let [follow, close, roll] = phase(i);
            let descent = smooth(120., CONTACT as f64, i as f64);
            let eye = eyes[i] - V::new(1.6, 3. - 2.1 * roll, 3.85 - 0.70 * roll) * descent;
            let mut target = aims[i];
            let distance = (target.x - eye.x).hypot(target.z - eye.z);
            let sightline = eye.y - distance * (9. - 2. * roll).to_radians().tan();
            target.y += (sightline - target.y) * descent;
            if eye.y < g.height(eye.x, eye.z).max(-9.) + 0.6 {
                return Err(format!("Camera intersects ground at frame {i}").into());
            }
            Ok(frame(
                eye,
                target,
                balls[i],
                40. + 6. * follow - 3. * close - 3. * roll,
            ))
        })
        .collect()
}
pub fn stills() -> Result<BTreeMap<String, Value>> {
    let g = Ground::load()?;
    let at = |x, z, lift| V::new(x, g.height(x, z).max(-9.) + lift, z);
    let ball = V::Y * R;
    let poses = [
        frame(V::new(0.58, 1.88, -4.2), V::new(0., 0.10, 5.1), ball, 47.),
        frame(at(13., 83., 4.2), at(23., 93., 0.4), ball, 40.),
        frame(at(-12., 44., 1.95), at(-20., 48., 1.), ball, 40.),
        frame(at(17., 41., 4.), at(36., 61., 1.8), ball, 41.),
    ];
    Ok(STILLS.map(str::to_owned).into_iter().zip(poses).collect())
}
pub fn vector(v: &Value) -> Result<V> {
    Ok(V::from_array(serde_json::from_value(v.clone())?))
}
pub fn course(g: &Ground, pose: &Value) -> Result<Value> {
    let eye = vector(&pose["eye"])?;
    let d = vector(&pose["aim"])? - eye;
    let h = (eye.y - g.camera_ground(eye.x, eye.z).max(-9.)) * YARD;
    if h < 1.7 {
        return Err("ShowCourse requires 1.7 metres camera clearance".into());
    }
    Ok(
        json!({"map":"range","hole":1,"east":(100.+eye.x)*YARD,"south":(340.-eye.z)*YARD,"height":h,
        "yaw":d.x.atan2(d.z).to_degrees(),"pitch":d.y.atan2(d.x.hypot(d.z)).to_degrees(),"fov":pose["fov"]}),
    )
}
pub fn write_tracks(out: &Path) -> Result<()> {
    let frames = timeline()?;
    let views = stills()?;
    let stills = STILLS.map(|k| &views[k]);
    let g = Ground::load()?;
    for pose in frames.iter().chain(stills) {
        course(&g, pose)?;
    }
    fs::create_dir_all(out)?;
    fs::write(
        out.join("frames.json"),
        serde_json::to_string(&frames)? + "\n",
    )?;
    fs::write(
        out.join("stills.json"),
        serde_json::to_string(&stills)? + "\n",
    )?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn contact_clock_and_published_poses() -> Result<()> {
        let frames = timeline()?;
        let old: Vec<Value> =
            serde_json::from_str(include_str!("../../../../studies/cove/media/frames.json"))?;
        assert_eq!(frames.len(), 11 * 24);
        assert_eq!((LAUNCH, CONTACT, REST), (36, 180, 240));
        assert_eq!(old.len(), frames.len());
        let g = Ground::load()?;
        let mut prev = V::ZERO;
        let mut bounce = 0f64;
        for (i, (pose, v)) in frames.iter().zip(old).enumerate() {
            for key in ["ball", "aim", "eye"] {
                assert!(
                    vector(&pose[key])?.abs_diff_eq(vector(&v[key])?, 1e-7),
                    "{i} {key} {} {}",
                    pose[key],
                    v[key]
                );
            }
            assert!((pose["fov"].as_f64().unwrap() - v["fov"].as_f64().unwrap()).abs() <= 1e-7);
            let b = vector(&pose["ball"])?;
            if i <= LAUNCH {
                assert_eq!(b.z, 0.);
            } else if i <= REST {
                assert!(b.z > prev.z);
            } else {
                assert_eq!(prev, b);
            }
            let gap = b.y - g.height(0., b.z) - R;
            assert!(gap >= -1e-7);
            if i == CONTACT {
                assert!((b.z - 235.51135).abs() < 0.00005);
            }
            if i == CONTACT || i == REST {
                assert!(gap < 1e-4);
            }
            if i >= CONTACT {
                bounce = bounce.max(gap);
            }
            prev = b;
        }
        assert!(bounce > 0.2);
        Ok(())
    }
    #[test]
    fn native_frustum_and_webgl_clearance() -> Result<()> {
        let g = Ground::load()?;
        let frames = timeline()?;
        let views = stills()?;
        let first = course(&g, &frames[0])?;
        assert_eq!(first["map"], "range");
        for (key, v) in [
            ("east", 91.44),
            ("south", 347.15 * YARD),
            ("height", 2.68 * YARD),
            ("pitch", -9.7),
        ] {
            assert!((first[key].as_f64().unwrap() - v).abs() < 1e-7);
        }
        for (i, p) in frames.iter().chain(STILLS.map(|k| &views[k])).enumerate() {
            let e = vector(&p["eye"])?;
            assert!(e.y > g.height(e.x, e.z).max(-9.) + 0.6);
            assert!(course(&g, p)?["height"].as_f64().unwrap() >= 1.7);
            if i > COUNT {
                continue;
            }
            let d = (vector(&p["aim"])? - e).normalize();
            let x = V::Y.cross(d).normalize();
            let y = d.cross(x);
            let view = vector(&p["ball"])? - e;
            let half = view.dot(d) * (p["fov"].as_f64().unwrap() / 2.).to_radians().tan();
            assert!(
                half > 0.
                    && view.dot(x).abs() / (half * 16. / 9.) < 0.9
                    && view.dot(y).abs() / half < 0.9
            );
        }
        Ok(())
    }
}

//! Label eligibility in the original 192 px zones. The exclusion around a
//! moving club is a geometric proxy for occlusion, not a measured mask.
use super::*;
use glam::{DMat3 as M, DVec2 as P, DVec3 as V};
pub const FRAMES: [usize; 18] = [
    0, 4, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26,
];
pub const INDOOR: [usize; 6] = [0, 15, 30, 45, 60, 75];
pub type Dot = [f64; 3];
pub type Label = (&'static str, Option<Dot>);
fn vec3(value: &Value) -> Result<V> {
    Ok(V::from_array(serde_json::from_value(value.clone())?))
}
fn matrix(value: &Value) -> Result<M> {
    Ok(M::from_cols_array_2d(&serde_json::from_value(value.clone())?).transpose())
}
pub(crate) fn projection(shot: &Value, view: &str) -> Result<impl Fn(V) -> (P, f64, f64)> {
    let camera = &shot["cameras"][view];
    if camera["width"] != SIDE || camera["height"] != SIDE {
        return Err("expected 192 px camera geometry".into());
    }
    let eye = vec3(&camera["eye"])?;
    let axes = matrix(&camera["matrix"])?;
    let focal = camera["focal"]
        .as_f64()
        .filter(|v| *v > 0.)
        .ok_or("invalid focal length")?;
    Ok(move |p: V| {
        let v = axes * (p - eye);
        let scale = focal / v.z.max(1e-6);
        (P::new(v.x, -v.y) * scale + 95.5, scale, v.z)
    })
}
/// Joint development labels use a projected head centre from pose 11.
/// Unlike the ball, the club needs no visible margin around that centre.
pub fn joint_points(shot: &Value, view: &str) -> Result<[[[f32; 3]; 2]; 27]> {
    let project = projection(shot, view)?;
    let mut labels = [[[0.; 3]; 2]; 27];
    for (i, (_, ball)) in FRAMES.into_iter().zip(targets(shot, view)?) {
        if let Some([x, y, _]) = ball {
            labels[i][0] = [x as f32, y as f32, 1.];
        }
        let (p, _, z) = project(vec3(&shot["frames"][i]["head"])?);
        if i >= 11 && z > 0. && (p - 95.5).abs().max_element() <= 95.5 {
            labels[i][1] = [p.x as f32, p.y as f32, 1.];
        }
    }
    Ok(labels)
}
pub fn targets(shot: &Value, view: &str) -> Result<[Label; 18]> {
    let project = projection(shot, view)?;
    let rest = vec3(&shot["frames"][0]["ball"])?;
    let mut out = [("empty", None); 18];
    for (i, label) in FRAMES.into_iter().zip(&mut out) {
        let frame = &shot["frames"][i];
        let ball = vec3(&frame["ball"])?;
        let (xy, s, z) = project(ball);
        let r = crate::launch::RADIUS * s;
        let head = vec3(&frame["head"])?;
        let (h, hs, hz) = project(head);
        let face = matrix(&frame["face"])?;
        let socket = match frame.get("socket") {
            Some(v) => vec3(v)?,
            None => head - 0.011 * face.x_axis - 0.044 * face.y_axis,
        };
        let (a, sa, za) = project(socket);
        let (b, sb, zb) = project(socket + 1.15 * vec3(&frame["shaft"])?);
        let ab = b - a;
        let t = ((xy - a).dot(ab) / ab.length_squared().max(1e-8)).clamp(0., 1.);
        let covered = hz > 0. && xy.distance(h) < r + 0.085 * hs
            || za > 0. && zb > 0. && (xy - a - t * ab).length() < r + 0.011 * sa.max(sb);
        *label = if i == 4 {
            ("empty", None)
        } else if z <= 0. || (xy - 95.5).abs().max_element() > 95.5 - r {
            ("outside_or_clipped", None)
        } else if covered {
            ("possible_cover", None)
        } else {
            (
                if i == 0 {
                    "setup"
                } else if ball.distance(rest) > 1e-6 {
                    "airborne"
                } else {
                    "rest"
                },
                Some([xy.x, xy.y, 2. * r]),
            )
        };
    }
    Ok(out)
}

#[derive(Default)]
pub struct Errors {
    eligible: usize,
    centers: Vec<f64>,
    diameter: f64,
}
impl Errors {
    pub fn add(&mut self, truth: Dot, observation: &Value) -> Result<()> {
        self.eligible += 1;
        if !observation.is_null() {
            let nums = |i: usize| observation[i].as_f64().ok_or("invalid detector result");
            self.centers
                .push((truth[0] - nums(0)?).hypot(truth[1] - nums(1)?));
            self.diameter += (truth[2] - nums(2)?).abs();
        }
        Ok(())
    }
    pub fn summarize(&self, include_tail: bool) -> Value {
        let n = self.centers.len();
        let mean = |s: f64| (n > 0).then(|| s / n as f64);
        let mut result = json!({"eligible":self.eligible,"returned":n,"no_read":self.eligible-n,
            "within_3px":self.centers.iter().filter(|&&x|x<=3.).count(),
            "center_error_px":mean(self.centers.iter().sum()),"diameter_mae_px":mean(self.diameter)});
        if include_tail {
            result["p95_center_px"] = if n == 0 {
                Value::Null
            } else {
                let mut xs = self.centers.clone();
                xs.sort_by(f64::total_cmp);
                let rank = (n - 1) as f64 * 0.95;
                let k = rank as usize;
                json!(xs[k] + rank.fract() * (xs[rank.ceil() as usize] - xs[k]))
            };
        }
        result
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn projection_excludes_socket_head_and_clipped_disks() -> Result<()> {
        let eye = M::IDENTITY.to_cols_array_2d();
        let pose = json!({"ball":[0,0,2],"head":[-0.35,0,2],"face":eye,"shaft":[0,1,0]});
        let mut shot = json!({"cameras":{"trail":{"width":192,"height":192,"eye":[0,0,0],"matrix":eye,"focal":600}},"frames":vec![pose;27]});
        for (i, key, p) in [
            (4, "ball", [0., 0., -1.]),
            (16, "socket", [0., -0.3, 2.]),
            (17, "head", [0.04, 0., 2.]),
            (19, "ball", [0.05, 0., 2.]),
            (20, "ball", [1., 0., 2.]),
        ] {
            shot["frames"][i][key] = json!(p);
        }
        let data = targets(&shot, "trail")?;
        let get = |i| data[FRAMES.iter().position(|&v| v == i).unwrap()];
        let (kind, Some([x, y, d])) = get(0) else {
            panic!("missing setup")
        };
        assert_eq!((kind, x, y), ("setup", 95.5, 95.5));
        assert!((d - 12.801).abs() < 1e-12);
        assert_eq!(get(4), ("empty", None));
        assert_eq!(get(16), ("possible_cover", None));
        assert_eq!(get(17), ("possible_cover", None));
        assert_eq!(get(19).0, "airborne");
        assert_eq!(get(19).1.unwrap()[0], 110.5);
        assert_eq!(get(20), ("outside_or_clipped", None));
        assert_eq!(get(18).0, "rest");
        shot["cameras"]["trail"]["width"] = json!(191);
        assert!(targets(&shot, "trail").is_err());
        Ok(())
    }
}

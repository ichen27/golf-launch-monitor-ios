//! Frame and sharp-exposure coordinates for a single synthetic strike.
//! These describe the scene geometry before optics, compression or occlusion.
use super::camera::Camera;
use super::*;
use crate::{
    local::geometry::{numbers, prims},
    pilot::tool::channel,
};
use std::io::Write;
const KEYS:&str="frame,sample,t_s,key,clubhead_x_m,clubhead_y_m,clubhead_z_m,clubhead_u_px,clubhead_v_px,clubhead_in_frame,grip_x_m,grip_y_m,grip_z_m,grip_u_px,grip_v_px,grip_in_frame,butt_x_m,butt_y_m,butt_z_m,butt_u_px,butt_v_px,butt_in_frame,grip_end_x_m,grip_end_y_m,grip_end_z_m,grip_end_u_px,grip_end_v_px,grip_end_in_frame,hosel_x_m,hosel_y_m,hosel_z_m,hosel_u_px,hosel_v_px,hosel_in_frame,ball_x_m,ball_y_m,ball_z_m,ball_u_px,ball_v_px,ball_in_frame,ball_diameter_paraxial_px,normal_x,normal_y,normal_z,face_deg,dynamic_loft_deg,path_deg,attack_deg,clubhead_speed_mps,clubhead_vx_mps,clubhead_vy_mps,clubhead_vz_mps,ball_speed_mps,ball_vx_mps,ball_vy_mps,ball_vz_mps";
const FPS: f64 = 240.;
pub type Clock = [(f64, [f64; 8]); 25];

pub fn clock(offsets: [f64; 8]) -> Result<Clock> {
    if offsets
        .iter()
        .any(|x| !x.is_finite() || x.abs() >= 0.5 / FPS)
        || offsets.windows(2).any(|p| p[0] >= p[1])
    {
        return Err("expected eight ordered sharp offsets inside a single frame".into());
    }
    Ok(std::array::from_fn(|i| {
        let t = (i as f64 - 12.) / FPS;
        (t, offsets.map(|v| v + t))
    }))
}
pub fn angles(v: V) -> [f64; 2] {
    [
        v.y.atan2(v.x).to_degrees(),
        v.z.atan2(v.x.hypot(v.y)).to_degrees(),
    ]
}
fn world(v: V) -> V {
    V::new(v.x, v.z, v.y)
}
pub struct Scene {
    shot: Value,
    impact: f64,
    origin: V,
    launch: V,
    local: [V; 5],
    normal: V,
    translation: Vec<(f64, V)>,
    orientation: Vec<(f64, Q)>,
    start: f64,
    end: f64,
}
fn interp<T: Copy>(track: &[(f64, T)], key: f64, f: impl Fn(T, T, f64) -> T) -> T {
    let i = track.partition_point(|(t, _)| *t < key);
    if i == 0 {
        return track[0].1;
    }
    if i == track.len() {
        return track[i - 1].1;
    }
    let (a, x) = track[i - 1];
    let (b, y) = track[i];
    if key == b {
        return y;
    }
    f(x, y, (key - a) / (b - a))
}
// The asset stores quatf. Retain the single-precision weights and sum when
// interpolating between keys, then form the double-precision Gf rotation.
fn rotate(a: Q, b: Q, t: f64) -> Q {
    let a = a.as_quat();
    let b = b.as_quat();
    let d = a.dot(b);
    let u = d.abs() as f64;
    let (wa, wb) = if 1. - u > 1e-5 {
        let theta = u.acos();
        let den = theta.sin();
        (((1. - t) * theta).sin() / den, (t * theta).sin() / den)
    } else {
        (1. - t, t)
    };
    (a * (wa as f32) + b * ((wb as f32) * d.signum())).as_dquat()
}
impl Scene {
    pub fn open(study: &Path) -> Result<Self> {
        let root = if study.join("animated/Iron.usdc").is_file() {
            study.to_owned()
        } else {
            study.join("Scene")
        };
        let src = usdcat(&root.join("animated/Iron.usdc"), Some("/Equipment"))?;
        Self::parse(read(&study.join("shot.json"))?, &src)
    }
    fn parse(shot: Value, src: &str) -> Result<Self> {
        let impact = number(&shot["impact"])?;
        let start = render::clock(src, "startTimeCode")?;
        let end = render::clock(src, "endTimeCode")?;
        if number(&shot["fps"])? != FPS
            || render::clock(src, "timeCodesPerSecond")? != FPS
            || render::clock(src, "metersPerUnit")? != 1.
            || !src.contains("upAxis = \"Y\"")
            || impact - 14. < start
            || impact + 14. > end
        {
            return Err("expected a Y-up metre 240 Hz impact study".into());
        }
        let origin = vector(&shot["ball_m"])?.with_y(0.);
        let launch = world(vector(&shot["velocity_mps"])?);
        let nodes = prims(src)?;
        let mesh = |name: &str| -> Result<Vec<V>> {
            let path = format!("/Equipment/{name}");
            let a = numbers::<f32>(
                nodes
                    .iter()
                    .find(|n| n.path == path && n.kind == "Mesh")
                    .ok_or_else(|| format!("missing {path}"))?
                    .get("points")?,
            )?;
            let (pts, tail) = a.as_chunks::<3>();
            if pts.is_empty() || !tail.is_empty() || a.iter().any(|x| !x.is_finite()) {
                return Err("invalid club geometry".into());
            }
            Ok(pts
                .iter()
                .map(|p| V::from_array(p.map(f64::from)))
                .collect())
        };
        let (face, normal) =
            render::face_plane(&mesh("Head/Grooves")?, (V::ZERO, M::IDENTITY), false)?;
        let shaft = |name: &str, high: bool| -> Result<V> {
            let points = mesh(name)?;
            let edge = points
                .iter()
                .map(|p| p.z)
                .reduce(if high { f64::max } else { f64::min })
                .ok_or("missing shaft")?;
            Ok(V::Z * edge)
        };
        let local = [
            TO_STAGE.transpose() * face,
            V::ZERO,
            shaft("Shaft/Butt", true)?,
            shaft("Shaft/Grip", false)?,
            shaft("Shaft/Hosel", false)?,
        ];
        let translation: Vec<_> = channel::<3>(src, "translate")?
            .into_iter()
            .map(|(t, p)| (t, V::from_array(p)))
            .collect();
        let orientation = if src.contains("xformOp:orient.timeSamples") {
            channel::<4>(src, "orient")?
                .into_iter()
                .map(|(t, v)| {
                    let [w, x, y, z] = v.map(|x| x as f32 as f64);
                    (t, Q::from_xyzw(x, y, z, w))
                })
                .collect()
        } else {
            vec![(start, Q::IDENTITY)]
        };
        if translation.is_empty()
            || orientation.is_empty()
            || orientation
                .iter()
                .any(|(_, q)| (q.length() - 1.).abs() > 1e-5)
        {
            return Err("invalid authored transforms".into());
        }
        Ok(Self {
            shot,
            impact,
            origin,
            launch,
            local,
            normal: TO_STAGE.transpose() * normal,
            translation,
            orientation,
            start,
            end,
        })
    }
    fn pose(&self, t: f64) -> Result<([V; 6], V)> {
        let key = self.impact + t * FPS;
        if !(self.start..=self.end).contains(&key) {
            return Err("pose outside authored keys".into());
        }
        let p = interp(&self.translation, key, V::lerp);
        let m = projection::usd_orientation(interp(&self.orientation, key, rotate));
        let mut pts = [V::ZERO; 6];
        for (target, local) in pts.iter_mut().zip(self.local) {
            *target = world(m * local + p - self.origin)
        }
        pts[5] = world(
            render::stage::ball_at(&self.shot, key, None)?.ok_or("missing ball trajectory")?
                - self.origin,
        );
        Ok((pts, world(m * self.normal)))
    }
    pub fn row(&self, c: Camera, frame: usize, sample: i32, t: f64) -> Result<Value> {
        if !matches!(c.size, [960, 540] | [540 | 720, 960]) {
            return Err("expected the recorded analysis camera".into());
        }
        let (points, n) = self.pose(t)?;
        let mut out = json!({"frame":frame,"sample":sample,"t_s":t,"key":self.impact+t*FPS});
        let size = P::from_array(c.size.map(|v| v as f64));
        for (name, p) in ["clubhead", "grip", "butt", "grip_end", "hosel", "ball"]
            .into_iter()
            .zip(points)
        {
            let uv = c.project(p)?;
            for (a, v) in ["x", "y", "z"].into_iter().zip(p.to_array()) {
                out[format!("{name}_{a}_m")] = json!(v);
            }
            out[format!("{name}_u_px")] = json!(uv.x);
            out[format!("{name}_v_px")] = json!(uv.y);
            out[format!("{name}_in_frame")] = json!(u8::from(
                uv.cmpge(P::splat(-0.5)).all() && uv.cmplt(size - 0.5).all()
            ));
        }
        out["ball_diameter_paraxial_px"] =
            json!(2. * c.focal * RADIUS / c.axes.z_axis.dot(points[5] - c.eye));
        for (a, v) in ["x", "y", "z"].into_iter().zip(n.to_array()) {
            out[format!("normal_{a}")] = json!(v);
        }
        let club = (self.pose(t + 1. / FPS)?.0[0] - self.pose(t - 1. / FPS)?.0[0]) * (FPS / 2.);
        let ball = if t >= 0. {
            self.launch - V::Z * 9.81 * t
        } else {
            V::ZERO
        };
        let [f, l] = angles(n);
        let [path, attack] = angles(club);
        out["face_deg"] = json!(f);
        out["dynamic_loft_deg"] = json!(l);
        out["path_deg"] = json!(path);
        out["attack_deg"] = json!(attack);
        for (name, v) in [("clubhead", club), ("ball", ball)] {
            out[format!("{name}_speed_mps")] = json!(v.length());
            for (a, x) in ["x", "y", "z"].into_iter().zip(v.to_array()) {
                out[format!("{name}_v{a}_mps")] = json!(x);
            }
        }
        Ok(out)
    }
    pub fn burst(&self, c: &Value, records: &[Value]) -> Result<Vec<Value>> {
        let camera = Camera::read(c)?;
        let mut rows = Vec::new();
        for r in records.iter().filter(|v| v["fps"] == 240) {
            let i = index(&r["index"])?;
            for (j, key) in std::iter::once(&r["key"])
                .chain(list(&r["times"])?)
                .enumerate()
            {
                rows.push(self.row(camera, i, j as i32 - 1, (number(key)? - self.impact) / FPS)?);
            }
        }
        if rows.is_empty() {
            return Err("no 240 Hz samples".into());
        }
        Ok(rows)
    }
}
pub fn write(path: &Path, rows: &[Value]) -> Result<()> {
    let file = fs::File::create_new(path).map_err(error)?;
    let mut csv = csv::Writer::from_writer(file);
    csv.write_record(KEYS.split(',')).map_err(error)?;
    for row in rows {
        csv.write_record(KEYS.split(',').map(|k| row[k].to_string()))
            .map_err(error)?;
    }
    csv.flush().map_err(error)
}
pub fn export(study: &Path, plan: &Value, output: &Path) -> Result<Vec<Value>> {
    if plan["fps"] != 240 || plan["frames"] != 25 || plan["impact_index"] != 12 {
        return Err("expected 25 frames at 240 Hz with impact at index 12".into());
    }
    let camera = Camera::read(&plan["camera"])?;
    if camera.size != [960, 540] {
        return Err("overlay requires the landscape camera".into());
    }
    let scene = Scene::open(study)?;
    let mut centers = Vec::new();
    let mut sharp = Vec::new();
    for (frame, (t, row)) in clock(parse(&plan["offsets_s"])?)?.into_iter().enumerate() {
        centers.push(scene.row(camera, frame, -1, t)?);
        for (j, v) in row.into_iter().enumerate() {
            sharp.push(scene.row(camera, frame, j as i32, v)?);
        }
    }
    let metadata = json!({
       "role":"Synthetic reference only. All variants share one modeled strike.",
       "frame_count":centers.len(),"fps":240,"impact_frame":12,
       "clock":"Zero-based frames. Seconds from contact. Sample -1 is the frame centre. Other indices refer to offsets_s.",
       "camera":plan["camera"],"offsets_s":plan["offsets_s"],
       "world":"Origin on mat below resting ball. X downrange, Y right, Z up, metres.",
       "projection":"Pinhole at integer pixel centres from top left, u right, v down. In frame tests centre only. Diameter uses focal times physical diameter divided by depth.",
       "visibility":"No occlusion inference. Points describe sharp geometry before lens effects, shutter integration and compression. Centre positions can be obscured or offset from blurred pixels.",
       "club":"Clubhead is groove centroid. Grip is USD handle origin. Butt to hosel spans the shaft assembly. Grip end is the lower rubber edge.",
       "delivery":"Clubhead velocity uses a centred difference over +/- one frame. Path and attack are velocity azimuth and elevation. Face and dynamic loft are outward normal azimuth and elevation. Positive right and up in degrees.",
       "ball":"Stationary until contact. Velocity at contact uses the launch immediately after collision. Launch input followed by gravity alone.",
       "spin_rpm":null,"ball_diameter_m":2.*RADIUS});
    fs::create_dir_all(output).map_err(error)?;
    write(&output.join("labels.csv"), &centers)?;
    write(&output.join("samples.csv"), &sharp)?;
    writeln!(
        fs::File::create_new(output.join("metadata.json")).map_err(error)?,
        "{metadata:#}"
    )
    .map_err(error)?;
    Ok(centers)
}

mod overlay;
pub use overlay::review;
#[cfg(test)]
mod tests;

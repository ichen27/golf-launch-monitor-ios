//! Archived 240 fps camera experiments. Keep the original 960×540 optics
//! and labels independent of current Main-camera acquisition.
use super::{
    curriculum::{self, GROUNDS, VENUES},
    Result, Rng,
};
use crate::{
    grain::Grain,
    launch::RADIUS,
    npz::{Reader, Writer},
    portrait::matrix,
    spin_evidence::dual::{
        engine::render::appearance,
        scene::{Frame, Renderer, Swing},
        Camera,
    },
};
use glam::{DMat3, DVec3 as V};
use serde_json::{json, Value};
use std::{fs, path::Path};
pub mod field;
pub mod library;
pub mod motion;
mod pixels;
pub mod practice;
pub use pixels::{decode, resize};
#[cfg(test)]
mod tests;
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn uniform(rng: &mut Rng, low: f64, high: f64) -> f64 {
    low + (high - low) * rng.uniform()
}
fn text<'a>(v: &'a Value, key: &str) -> Result<&'a str> {
    v[key].as_str().ok_or_else(|| format!("missing {key}"))
}
fn number(v: &Value, key: &str) -> Result<f64> {
    v[key].as_f64().ok_or_else(|| format!("missing {key}"))
}

pub struct Lens {
    pub camera: Camera,
    pub aim: V,
    pub k1: f64,
}
impl Lens {
    pub fn new(eye: V, aim: V, focal: f64, k1: f64, readout: f64) -> Result<Self> {
        let front = (aim - eye).normalize();
        let right = V::Z.cross(front).normalize();
        let basis = DMat3::from_cols(right, front.cross(right), front).transpose();
        if !basis.is_finite()
            || !focal.is_finite()
            || focal <= 0.
            || !readout.is_finite()
            || !k1.is_finite()
        {
            return Err("invalid lens or camera placement".into());
        }
        Ok(Self {
            camera: Camera {
                eye,
                matrix: basis,
                width: 960,
                height: 540,
                focal,
                readout,
            },
            aim,
            k1,
        })
    }
    pub fn placement(cm: f64, deg: f64, rng: &mut Rng) -> Result<Self> {
        let (s, c) = deg.to_radians().sin_cos();
        let r = uniform(rng, 2.35, 2.65);
        let eye = V::new(-r * c, r * s, cm / 100.);
        let aim = V::new(
            0.72 * s,
            uniform(rng, -0.055, 0.055),
            uniform(rng, 0.32, 0.42),
        );
        Self::new(
            eye,
            aim,
            uniform(rng, 805., 925.),
            uniform(rng, -0.075, 0.015),
            uniform(rng, 0.001, 0.0036),
        )
    }
    pub fn parse(v: &Value) -> Result<Self> {
        let xyz = |k: &str| {
            serde_json::from_value::<[f64; 3]>(v[k].clone())
                .map(V::from_array)
                .map_err(err)
        };
        let mut lens = Self::new(
            xyz("eye")?,
            xyz("aim")?,
            number(v, "focal")?,
            v["k1"].as_f64().unwrap_or_default(),
            v["readout"].as_f64().unwrap_or_default(),
        )?;
        if let Ok([w, h]) = serde_json::from_value::<[usize; 2]>(json!([v["width"], v["height"]])) {
            if w == 0 || h == 0 {
                return Err("invalid sensor size".into());
            }
            (lens.camera.width, lens.camera.height) = (w, h);
        }
        Ok(lens)
    }
    pub fn metadata(&self) -> Value {
        let c = &self.camera;
        json!({"eye":c.eye.to_array(),"aim":self.aim.to_array(),"focal":c.focal,"width":c.width,"height":c.height,"readout":c.readout,"k1":self.k1})
    }
    pub fn project(&self, point: V) -> [f64; 3] {
        let c = &self.camera;
        let q = c.matrix * (point - c.eye);
        let scale = c.focal * (1. + self.k1 * q.truncate().length_squared() / (q.z * q.z)) / q.z;
        [
            c.width as f64 / 2. + q.x * scale - 0.5,
            c.height as f64 / 2. - q.y * scale - 0.5,
            2. * RADIUS * scale,
        ]
    }
    pub fn observation(&self, swing: &Swing, t: f64) -> [f64; 4] {
        let mut now = t;
        let mut p = [0.; 3];
        for _ in 0..5 {
            p = self.project(swing.ball(now));
            now = t + self.camera.readout * ((p[1] + 0.5) / self.camera.height as f64 - 0.5);
        }
        [p[0], p[1], p[2], now]
    }
}
fn equipment(frame: &mut Frame, row: &Value) -> Result<()> {
    let family = matrix::family(text(row, "club")?);
    frame.wood_scale = match family {
        "wood" => 0.79,
        "hybrid" => 0.67,
        _ => 1.,
    };
    frame.putter = family == "putter";
    frame.shaft_length = number(row, "length")?;
    Ok(())
}
pub fn configure(row: &Value, rng: &mut Rng) -> Result<(Frame, usize)> {
    let (mut appearance, mat) = appearance(text(row, "color")?, text(row, "light")?, rng)?;
    let field = |opts: &[&str], key: &str| {
        opts.iter()
            .position(|&s| row[key] == s)
            .map(|i| i as i32 + 1)
            .ok_or_else(|| format!("invalid {key}"))
    };
    appearance.surface_kind = field(&GROUNDS, "ground")?;
    let mut frame = Frame {
        appearance,
        venue: field(&VENUES, "venue")?,
        net_distance: number(row, "net")?,
        clutter: if row["clutter"].as_bool().ok_or("missing clutter")? {
            2
        } else {
            1
        },
        ..Frame::default()
    };
    equipment(&mut frame, row)?;
    frame.putter = false;
    Ok((frame, mat))
}
pub fn cutoff(net: Option<f64>, inside: bool) -> f64 {
    match net {
        Some(v) if v != 0. => v,
        _ if !inside => f64::INFINITY,
        Some(_) => 5.1,
        None => 2.5,
    }
}
#[derive(Default)]
pub struct Clip {
    pub frames: Vec<Vec<u8>>,
    pub truth: Vec<[f64; 5]>,
    pub info: Value,
}
impl Clip {
    pub fn read(path: &Path) -> Result<Self> {
        let mut raw = Reader::open(path)?;
        let sizes = raw.integers("sizes")?;
        let (_, bytes) = raw.bytes("images")?;
        let mut remaining = &bytes[..];
        let mut frames = Vec::with_capacity(sizes.len());
        for n in sizes {
            let (frame, tail) = remaining
                .split_at_checked(usize::try_from(n).map_err(err)?)
                .ok_or("invalid image boundary")?;
            if frame.is_empty() {
                return Err("empty encoded frame".into());
            }
            frames.push(frame.to_vec());
            remaining = tail;
        }
        let truth = raw.rows("truth")?;
        if !remaining.is_empty() || frames.is_empty() || frames.len() != truth.len() {
            return Err("incomplete or mismatched clip".into());
        }
        Ok(Self {
            frames,
            truth,
            info: serde_json::from_str(&raw.string("info")?).map_err(err)?,
        })
    }
    pub fn write(&self, path: &Path) -> Result<()> {
        if self.frames.is_empty()
            || self.frames.iter().any(Vec::is_empty)
            || self.frames.len() != self.truth.len()
            || self.truth.iter().flatten().any(|v| !v.is_finite())
        {
            return Err("invalid video or truth rows".into());
        }
        let stage = tempfile::tempdir_in(path.parent().unwrap_or(Path::new("."))).map_err(err)?;
        let file = stage.path().join("video.npz");
        let mut npz = Writer::create(&file)?;
        let encoded = self.frames.concat();
        npz.bytes("images", &[encoded.len()], &encoded)?;
        npz.integers(
            "sizes",
            &self
                .frames
                .iter()
                .map(|v| v.len() as i64)
                .collect::<Vec<_>>(),
        )?;
        npz.rows("truth", &self.truth)?;
        npz.string("info", &self.info.to_string())?;
        npz.finish()?;
        fs::hard_link(file, path).map_err(err)
    }
}
pub struct Sequence {
    pub lens: Lens,
    pub swing: Swing,
    pub frame: Frame,
    pub size: [usize; 2],
    pub offset: f64,
    pub start: i32,
    pub stop: i32,
    pub sigma: f64,
    pub quality: u8,
    pub noise: f64,
    pub info: Value,
}
impl Sequence {
    pub fn render(&self, renderer: &Renderer) -> Result<Clip> {
        self.render_with_radius(renderer, self.swing.radius)
    }
    fn render_with_radius(&self, renderer: &Renderer, label_radius: f64) -> Result<Clip> {
        let frame = self.frame;
        let [w, h] = self.size;
        let [left, top] = frame.crop.unwrap_or_default();
        let max = cutoff(self.swing.net, frame.indoor);
        let mut rng = Grain::new(frame.seed);
        let mut clip = Clip {
            info: self.info.clone(),
            ..Default::default()
        };
        for k in self.start..self.stop {
            let t = (k as f64 + self.offset) / 240.;
            if self
                .swing
                .ball(t + (self.lens.camera.readout + frame.exposure) / 2.)
                .x
                + label_radius
                >= max
            {
                break;
            }
            let mut data = renderer.frame(&self.lens.camera, &self.swing, t, frame)?;
            let [x, y, mut d, now] = self.lens.observation(&self.swing, t);
            d *= label_radius / RADIUS;
            let visibility =
                crate::spin_evidence::dual::engine::visible_fraction(data.iter().map(|p| p[3]), d);
            if w * h != data.len() {
                return Err("output dimensions disagree with camera".into());
            }
            pixels::blur(&mut data, w, self.sigma);
            let bytes = rng.rgb(&data, self.noise);
            clip.frames
                .push(pixels::encode(&bytes, w, h, self.quality)?);
            clip.truth
                .push([x - left as f64, y - top as f64, d, visibility, now]);
        }
        Ok(clip)
    }
}

//! Historical sensor-window and blinded full-frame studies. Only the old
//! development renderer uses these fixed cameras. Keep both studies separate
//! from physical 1× setup and the approved full-scene training lineage.
use super::super::coverage::motion::{configurations, Config};
pub use super::super::coverage::motion::{MODES, POSES, RATES};
use super::*;
use crate::venue::flight_study::optics::blur;
use jpeg_encoder::{ColorType, Encoder};
use zune_core::{colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::JpegDecoder;

pub fn camera([azimuth, height, range]: [f64; 3], scale: usize, rate: usize) -> Result<Lens> {
    if scale == 0 || scale > 8 || rate == 0 || range <= 0. {
        return Err("invalid camera scale, rate or range".into());
    }
    let (s, c) = azimuth.to_radians().sin_cos();
    let mut lens = Lens::new(
        V::new(-range * c, range * s, height),
        V::Z * 0.25,
        880. * scale as f64,
        -0.035,
        0.52 / rate as f64,
    )?;
    lens.camera.width *= scale;
    lens.camera.height *= scale;
    Ok(lens)
}

/// Inference receives only these moving patches and the conditional ball
/// localization. The delivery and reference spin are kept by the caller.
pub struct SpinBurst {
    pub images: Vec<u8>,
    pub times: Vec<f64>,
    pub track: Vec<[f64; 5]>,
    pub angles: [f64; 2],
}
pub struct ClubBurst {
    pub images: Vec<u8>,
    pub times: Vec<f64>,
    pub center: Vec<[f64; 2]>,
    pub origin: [i32; 2],
    pub ball: [f64; 2],
}

pub struct Capture<'a> {
    pub renderer: &'a Renderer,
    pub swing: &'a Swing,
    pub setup: Config,
    pub frame: Frame,
}
impl Capture<'_> {
    fn sample(
        &self,
        lens: &Lens,
        time: f64,
        origin: [i32; 2],
        club: bool,
        rng: &mut Rng,
    ) -> Result<Vec<u8>> {
        let c = &lens.camera;
        let [w, h] = if club { [320, 160] } else { [112, 112] };
        let options = Frame {
            exposure: self.setup.shutter,
            samples: 5,
            marking: if club { 0 } else { self.setup.mode as i32 },
            distortion: lens.k1,
            ..self.frame
        };
        let image = self.renderer.window(c, self.swing, time, options, origin)?;
        if image.len() != w * h {
            return Err("wrong motion window dimensions".into());
        }
        let gray = image
            .into_iter()
            .map(|[r, g, b, _]| {
                ((9798 * r as u32 + 19235 * g as u32 + 3735 * b as u32 + 16384) >> 15) as u8
            })
            .collect::<Vec<_>>();
        let mut gray = blur(&gray, w, 0.78);
        let sigma = if self.frame.indoor { 4. } else { 2. };
        for p in &mut gray {
            *p = (*p as f64 + sigma * rng.normal()).clamp(0., 255.) as u8;
        }
        let mut packet = vec![];
        Encoder::new(&mut packet, 91)
            .encode(&gray, w as u16, h as u16, ColorType::Luma)
            .map_err(err)?;
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::Luma);
        let mut output = JpegDecoder::new_with_options(std::io::Cursor::new(packet), options)
            .decode()
            .map_err(err)?;
        for (i, p) in output.iter_mut().enumerate() {
            if !(0..c.width as i32).contains(&(i as i32 % w as i32 + origin[0]))
                || !(0..c.height as i32).contains(&(i as i32 / w as i32 + origin[1]))
            {
                *p = 0;
            }
        }
        Ok(output)
    }
    pub fn club(&self, rng: &mut Rng) -> Result<ClubBurst> {
        let c = self.setup;
        let lens = camera(c.pose, 1, c.rate)?;
        let phase = uniform(rng, 0.70, 1.15);
        let [u, v, _] = lens.project(self.swing.origin);
        let origin = [u - 230., v - 94.].map(|x| x.round_ties_even() as i32);
        let mut result = ClubBurst {
            images: vec![],
            times: vec![],
            center: vec![],
            origin,
            ball: [u, v],
        };
        for j in (0..=if c.rate == 120 { 2 } else { 4 }).rev() {
            let t = -(phase + (j * (c.rate / 240).max(1)) as f64) / c.rate as f64;
            if t + 0.5 * (lens.camera.readout + c.shutter) >= 0. {
                return Err("club crop could include impact".into());
            }
            let mut now = t;
            let mut pos = [0.; 2];
            for _ in 0..5 {
                let [x, y, _] = lens.project(self.swing.head_center(now));
                pos = [x - origin[0] as f64, y - origin[1] as f64];
                now = t + lens.camera.readout * ((y + 0.5) / lens.camera.height as f64 - 0.5);
            }
            result
                .images
                .extend(self.sample(&lens, t, origin, true, rng)?);
            result.center.push(pos);
            result.times.push(t);
        }
        Ok(result)
    }
    pub fn spin(&self, rng: &mut Rng) -> Result<SpinBurst> {
        let c = self.setup;
        let lens = camera(c.pose, c.scale, c.rate)?;
        let first = uniform(rng, 0.003, 0.005);
        let guard = 0.5 * (lens.camera.readout + c.shutter);
        let boundary = cutoff(self.swing.net, self.frame.indoor);
        let mut result = SpinBurst {
            images: vec![],
            times: vec![],
            track: vec![],
            angles: [0.; 2],
        };
        for j in 0..7 {
            let t = first + j as f64 / c.rate as f64;
            if t + guard > 0.057 || self.swing.ball(t + guard).x + self.swing.radius >= boundary {
                break;
            }
            let [u, v, d, _] = lens.observation(self.swing, t);
            let d = d * self.swing.radius / RADIUS;
            if u.min(v)
                .min(lens.camera.width as f64 - u)
                .min(lens.camera.height as f64 - v)
                < 0.55 * d
            {
                break;
            }
            let x = u + 0.5 * rng.normal();
            let y = v + 0.5 * rng.normal();
            let diameter = d * uniform(rng, 0.97, 1.03);
            let origin = [x, y].map(|v| (v - 55.5).round_ties_even() as i32);
            result
                .images
                .extend(self.sample(&lens, t, origin, false, rng)?);
            result
                .track
                .push([x, y, diameter, x - origin[0] as f64, y - origin[1] as f64]);
            result.times.push(t);
        }
        let velocity = self.swing.ball(1. / 960.) - self.swing.origin;
        if velocity.length_squared() == 0. {
            return Err("missing launch direction for optical experiment".into());
        }
        result.angles = [
            velocity.y.atan2(velocity.x),
            (velocity.z / velocity.length()).asin(),
        ]
        .map(|v| v.to_degrees() + rng.normal());
        Ok(result)
    }
}

pub fn caps(count: usize, low: f64, high: f64, seed: u64) -> Result<Vec<[f32; 4]>> {
    if count > 34 || !(0.0..=2000. * RADIUS).contains(&high) || !(0.0..=high).contains(&low) {
        return Err("invalid count or marker diameter".into());
    }
    let mut rng = Rng::new(seed);
    let directions = (0..count)
        .map(|i| {
            let z = 1. - 2. * (i as f64 + 0.5) / count as f64;
            let r = (1. - z * z).sqrt();
            let (s, c) = (2.39996323 * i as f64).sin_cos();
            (V::new(r * c, r * s, z) + V::from_array(std::array::from_fn(|_| 0.11 * rng.normal())))
                .normalize()
        })
        .collect::<Vec<_>>();
    Ok(directions
        .into_iter()
        .map(|dir| {
            let diameter = uniform(&mut rng, low, high);
            [
                dir.x,
                dir.y,
                dir.z,
                (1. - (diameter / (2000. * RADIUS)).powi(2)).sqrt(),
            ]
            .map(|v| v as f32)
        })
        .collect())
}
fn first(split: &str) -> Result<u32> {
    curriculum::VIDEO
        .iter()
        .find_map(|&(name, seed)| (name == split).then_some(seed))
        .ok_or_else(|| "unknown motion split".into())
}
fn scenario(
    trial: &curriculum::Trial,
    split: &str,
    seed: u32,
) -> Result<(Value, Frame, Swing, [f64; 2])> {
    let row = trial.scenario(split, seed);
    let (mut frame, _) = configure(&row, &mut Rng::new(seed as u64 + 300))?;
    frame.indoor = row["inside"] == true;
    frame.seed = seed;
    frame.samples = 5;
    frame.distortion = -0.035;
    let swing = Swing::matrix(&row)?;
    let spin = serde_json::from_value(json!([row["shot"][3], row["shot"][4]])).map_err(err)?;
    Ok((row, frame, swing, spin))
}

pub fn generate(folder: &Path, split: &str, count: usize, matched: bool) -> Result<()> {
    let size = curriculum::MIN_MOTION;
    if !(size..=10000).contains(&count) || !matches!(split, "train" | "dev" | "test") {
        return Err("invalid strike count or split".into());
    }
    let name = format!("motion-{split}");
    let start = first(&name)?;
    let club = Renderer::new(320, 160, true)?;
    let spin = Renderer::new(112, 112, true)?;
    fs::create_dir(folder).map_err(err)?;
    let mut trials = Vec::new();
    for i in 0..count {
        if i % size == 0 {
            trials = curriculum::block(&name, i / size)?;
        }
        let seed = start + i as u32;
        let trial = &trials[i % size];
        let (row, frame, swing, goal) = scenario(trial, &name, seed)?;
        let mut done = vec![];
        for (j, setup) in configurations(i, split, matched)? {
            let write = |prefix: &str| -> Result<Writer> {
                let mut w = Writer::create(&folder.join(format!("{prefix}-{i:04}-{j:02}.npz")))?;
                w.integer("seed", seed as i64)?;
                w.bool_array("indoor", &[], &[frame.indoor])?;
                w.floats("pose", &setup.pose)?;
                w.integer("rate", setup.rate as i64)?;
                w.scalar("shutter", setup.shutter)?;
                w.string("scenario", &row.to_string())?;
                Ok(w)
            };
            let key = (setup.pose, setup.rate, setup.shutter);
            let capture = Capture {
                renderer: &club,
                swing: &swing,
                frame,
                setup,
            };
            if !done.contains(&key) {
                done.push(key);
                let burst = capture.club(&mut Rng::new(seed as u64))?;
                let mut writer = write("club")?;
                writer.bytes("images", &[burst.times.len(), 160, 320], &burst.images)?;
                writer.floats("times", &burst.times)?;
                writer.rows("center", &burst.center)?;
                writer.integers("origin", &burst.origin.map(i64::from))?;
                writer.floats("ball", &burst.ball)?;
                writer.floats("goal", &trial.delivery())?;
                writer.finish()?;
            }
            let burst = Capture {
                renderer: &spin,
                ..capture
            }
            .spin(&mut Rng::new(seed as u64 + 1))?;
            let mut writer = write("spin")?;
            writer.integer("scale", setup.scale as i64)?;
            writer.integer("mode", setup.mode as i64)?;
            writer.bytes("images", &[burst.times.len(), 112, 112], &burst.images)?;
            writer.floats("times", &burst.times)?;
            writer.rows("track", &burst.track)?;
            writer.floats("angles", &burst.angles)?;
            writer.floats("goal", &goal)?;
            writer.finish()?;
        }
    }
    fs::write(
        folder.join("coverage.json"),
        json!({"split":split,"count":count,"matched":matched}).to_string(),
    )
    .map_err(err)
}

type View = (&'static str, [f64; 3]);
fn views(split: &str, seed: u32) -> Result<(f64, Vec<View>)> {
    let stress = split == "frames-stress";
    let mut rng = Rng::new(seed as u64 + if stress { 20000 } else { 0 });
    let phase = rng.uniform();
    let poses = match split {
        "frames-stress" => vec![(
            "varied",
            [
                uniform(&mut rng, 35., 55.),
                uniform(&mut rng, 0.7, 1.),
                uniform(&mut rng, 2.15, 2.85),
            ],
        )],
        "frames-confirm" => vec![("30", POSES[1]), ("45", POSES[2]), ("45-high", POSES[4])],
        "frames-dev" | "frames-test" => vec![("30", POSES[1]), ("45", POSES[2])],
        _ => return Err("invalid full-frame split".into()),
    };
    Ok((phase, poses))
}

fn evaluation(
    count: usize,
    split: &str,
    mut visit: impl FnMut(&str, [f64; 3], &Swing, Frame, &Value) -> Result<()>,
) -> Result<Value> {
    let size = curriculum::MIN_VIDEO;
    if !(size..=1000).contains(&count) {
        return Err("invalid full-frame count".into());
    }
    let start = first(split)?;
    let mut trials = vec![];
    let mut labels = json!({});
    for i in 0..count {
        if i % size == 0 {
            trials = curriculum::block(split, i / size)?
        }
        let seed = start + i as u32;
        let trial = &trials[i % size];
        let (row, mut frame, swing, goal) = scenario(trial, split, seed)?;
        frame.exposure = 0.0002;
        frame.marking = 3;
        let (phase, poses) = views(split, seed)?;
        for (view, pose) in poses {
            let name = format!("{i:03}-{view}");
            let label = json!({"indoor":frame.indoor,"seed":seed,"split":split,"idle":row["miss"],"club":trial.delivery(),"spin":goal,"impact":8.+phase});
            visit(&name, pose, &swing, frame, &label)?;
            labels[name] = label;
        }
    }
    Ok(labels)
}
pub fn render(root: &Path, count: usize, split: &str) -> Result<()> {
    views(split, 0)?;
    if !(curriculum::MIN_VIDEO..=1000).contains(&count) {
        return Err("invalid full-frame count".into());
    }
    let renderer = Renderer::new(1920, 1080, true)?;
    fs::create_dir(root).map_err(err)?;
    let labels = evaluation(count, split, |name, pose, swing, frame, label| {
        let folder = root.join(name);
        fs::create_dir(&folder).map_err(err)?;
        fs::write(folder.join("setup.json"), json!({"pose":pose}).to_string()).map_err(err)?;
        let lens = camera(pose, 2, 240)?;
        let impact = number(label, "impact")?;
        let mut rng = Rng::new(frame.seed as u64);
        for k in 0..20 {
            let time = if label["idle"] == true {
                -0.04
            } else {
                (k as f64 - impact) / 240.
            };
            if swing.ball(time + 0.0012).x + swing.radius >= cutoff(swing.net, frame.indoor) {
                break;
            }
            let mut pixels = renderer.frame(&lens.camera, swing, time, frame)?;
            pixels::blur(&mut pixels, 1920, 0.78);
            let rgb = Grain::new(1 + rng.index((1 << 30) - 1) as u32)
                .rgb(&pixels, if frame.indoor { 4. } else { 2. });
            fs::write(
                folder.join(format!("{k:02}.jpg")),
                pixels::encode(&rgb, 1920, 1080, 91)?,
            )
            .map_err(err)?;
        }
        Ok(())
    })?;
    fs::write(root.join("labels.json"), labels.to_string()).map_err(err)
}

pub fn checked_key(path: &Path) -> Result<Value> {
    let data: Value = serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)?;
    let keys = data.as_object().ok_or("missing labels")?;
    let split = text(keys.values().next().ok_or("empty labels")?, "split")?;
    let n = views(split, 0)?.1.len();
    if !keys.len().is_multiple_of(n) {
        return Err("incomplete views".into());
    }
    evaluation(keys.len() / n, split, |name, _, _, _, expected| {
        let actual = &data[name];
        if ["seed", "split", "idle", "indoor"]
            .into_iter()
            .any(|k| actual[k] != expected[k])
        {
            return Err(format!("incorrect full-frame evaluation key {name}"));
        }
        for k in ["club", "spin"] {
            let a: Vec<f64> = serde_json::from_value(actual[k].clone()).map_err(err)?;
            let b: Vec<f64> = serde_json::from_value(expected[k].clone()).map_err(err)?;
            if a.len() != b.len()
                || a.iter()
                    .zip(&b)
                    .any(|(a, b)| (a - b).abs() > 1e-8 + 1e-5 * b.abs())
            {
                return Err(format!("incorrect full-frame target {name}"));
            }
        }
        Ok(())
    })?;
    Ok(data)
}

pub mod report;
pub mod score;
pub mod spin;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_coverage_and_caps() -> Result<()> {
        assert_eq!(views("frames-confirm", 7200000)?.1.len(), 3);
        assert_eq!(views("frames-test", 7100000)?.1.len(), 2);
        assert_eq!(views("frames-stress", 7300000)?.1.len(), 1);
        assert!(views("motion-dev", 7000000).is_err());
        assert!(caps(35, 3., 5., 7800).is_err());
        let dots = caps(34, 6., 9., 7800)?;
        assert_eq!(dots.len(), 34);
        for [x, y, z, t] in dots {
            assert!((1. - x * x - y * y - z * z).abs() < 2e-7);
            let diameter = 2000. * RADIUS * (1. - (t as f64).powi(2)).sqrt();
            assert!((6.0..9.0).contains(&diameter));
        }
        assert!(camera(POSES[1], 0, 240).is_err());
        let lens = camera(POSES[1], 2, 240)?;
        assert_eq!(lens.camera.width, 1920);
        assert_eq!(lens.camera.height, 1080);
        assert_eq!(lens.camera.focal, 1760.);
        Ok(())
    }
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "macOS CGL rendering of historical optics.frag"]
    fn texture_and_crop() -> Result<()> {
        let swing = crate::spin_evidence::dual::scene::impact::Delivery::new(44, false)?.swing;
        let lens = camera(POSES[2], 1, 240)?;
        let [u, v, _] = lens.project(swing.ball(0.004));
        let [x, y] = [u, v].map(|v| (v - 56.).round_ties_even() as usize);
        let frame = Frame {
            seed: 3,
            indoor: true,
            exposure: 0.0002,
            samples: 5,
            marking: 3,
            distortion: lens.k1,
            ..Frame::default()
        };
        let full = Renderer::new(960, 540, true)?.frame(&lens.camera, &swing, 0.004, frame)?;
        let crop = Renderer::new(112, 112, true)?;
        let sample = |marking| {
            crop.window(
                &lens.camera,
                &swing,
                0.004,
                Frame { marking, ..frame },
                [x as i32, y as i32],
            )
        };
        let marked = sample(3)?;
        let plain = sample(1)?;
        let mut total = 0;
        let mut largest = 0;
        for (i, m) in marked.iter().enumerate() {
            let pixel = full[(i / 112 + y) * 960 + x + i % 112];
            for j in 0..3 {
                total += m[j].abs_diff(pixel[j]) as usize;
                largest = largest.max(m[j].abs_diff(plain[i][j]));
            }
        }
        assert!(total < marked.len() * 3);
        assert!(largest > 50);
        crop.marker_caps(&caps(34, 6., 9., 7800)?)?;
        assert_ne!(sample(4)?, plain);
        Ok(())
    }
}

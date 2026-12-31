use super::{Camera, Result, Swing};
use serde::{Deserialize, Serialize};

#[derive(Default, Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    pub paint: [f64; 3],
    pub illuminant: [f64; 3],
    pub shade_edge: f64,
    pub surface_kind: i32,
    pub mat_gain: [f64; 3],
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub indoor: bool,
    pub seed: u32,
    pub exposure: f64,
    pub samples: u8,
    pub crop: Option<[usize; 2]>,
    pub marking: i32,
    /// Use the visible club head as the alpha label in upright approach crops.
    pub label_head: bool,
    pub venue: i32,
    pub clutter: i32,
    pub sideways: bool,
    pub distortion: f64,
    pub shaft_length: f64,
    pub wood_scale: f64,
    pub net_distance: f64,
    pub putter: bool,
    pub appearance: Appearance,
    /// Hold the scene at address with a hidden club. Some(false) hides
    /// the ball too, leaving the same tee and mat for departure frames.
    pub address_plate: Option<bool>,
}

impl Default for Frame {
    fn default() -> Self {
        Self {
            indoor: false,
            seed: 0,
            exposure: 0.00045,
            samples: 3,
            crop: None,
            marking: 0,
            label_head: false,
            venue: 0,
            clutter: 0,
            sideways: false,
            distortion: 0.,
            shaft_length: 0.,
            wood_scale: 0.,
            net_distance: 0.,
            putter: false,
            appearance: Appearance::default(),
            address_plate: None,
        }
    }
}

impl Frame {
    /// The offline shutter integrator requests sharp source frames with
    /// exactly one sample and no sensor readout in the shader.
    fn valid_shutter(&self, readout: f64) -> bool {
        self.samples > 0
            && self.exposure.is_finite()
            && (self.exposure > 0. || self.exposure == 0. && self.samples == 1 && readout == 0.)
    }
}

#[test]
fn sharp_frames_must_have_a_single_instantaneous_sample() {
    let mut frame = Frame {
        exposure: 0.,
        samples: 1,
        ..Frame::default()
    };
    assert!(frame.valid_shutter(0.));
    assert!(!frame.valid_shutter(0.001));
    frame.samples = 2;
    assert!(!frame.valid_shutter(0.));
    frame.exposure = -0.001;
    assert!(!frame.valid_shutter(0.));
}

#[cfg(target_os = "macos")]
enum Pass {
    Background,
    Sensor,
    // An optical track near a sensor edge can need padding after JPEG.
    Window([i32; 2]),
}
pub struct Renderer {
    #[cfg(target_os = "macos")]
    raster: crate::local::Raster,
    width: usize,
    height: usize,
    detailed: bool,
}

impl Renderer {
    #[cfg(target_os = "macos")]
    pub(crate) fn plate(&self, rgb: Option<&[u8]>) -> Result<()> {
        self.raster.plate(rgb)
    }
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn plate(&self, _: Option<&[u8]>) -> Result<()> {
        Err("the archived ray tracer requires macOS CGL".into())
    }
    /// Historical three-camera replay. Cache the static background while
    /// preserving ray tracing for the shutter sweep and projected shadows.
    #[cfg(target_os = "macos")]
    pub(crate) fn paired(portrait: bool) -> Result<Self> {
        let (width, height) = if portrait { (464, 192) } else { (960, 540) };
        let motion = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vision/paired-cache.glsl"
        ));
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vision/optics.frag"
        ));
        let src=source.replace("void main(){",&format!("{motion}\nvoid main(){{")).replace("float rowTime=scan","if(cached && !nearMotion(d)){rgba=texelFetch(cacheTex,ivec2(gl_FragCoord.xy),0);return;}\n    float rowTime=scan");
        Ok(Self {
            width,
            height,
            detailed: true,
            raster: crate::local::Raster::new(width, height, &src)?,
        })
    }
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn paired(_: bool) -> Result<Self> {
        Err("paired replay requires macOS CGL".into())
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn cache(&mut self, camera: &Camera, swing: &Swing, mut frame: Frame) -> Result<()> {
        self.raster.bind()?;
        self.raster.int(c"cached", 0);
        frame.samples = 1;
        frame.marking = 0;
        self.render(camera, swing, 0., frame, Pass::Background, None)?;
        self.raster.cache_background()
    }
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn cache(&mut self, _: &Camera, _: &Swing, _: Frame) -> Result<()> {
        Err("paired replay requires macOS CGL".into())
    }
    #[cfg(target_os = "macos")]
    pub fn new(width: usize, height: usize, detailed: bool) -> Result<Self> {
        let fragment = if detailed {
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../vision/optics.frag"
            ))
        } else {
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../vision/range.frag"
            ))
        };
        Ok(Self {
            width,
            height,
            detailed,
            raster: crate::local::Raster::new(width, height, fragment)?,
        })
    }

    #[cfg(not(target_os = "macos"))]
    pub fn new(_width: usize, _height: usize, _detailed: bool) -> Result<Self> {
        Err("the archived ray tracer requires macOS CGL".into())
    }

    /// Return top-down RGBA8 pixels. The fourth channel is the visibility mask.
    pub fn frame(
        &self,
        camera: &Camera,
        swing: &Swing,
        time: f64,
        frame: Frame,
    ) -> Result<Vec<[u8; 4]>> {
        let fits = match frame.crop {
            Some([left, top]) => {
                self.detailed
                    && left
                        .checked_add(self.width)
                        .is_some_and(|v| v <= camera.width)
                    && top
                        .checked_add(
                            if frame.label_head
                                && frame.sideways
                                && self.height == 256
                                && self.width == 464
                            {
                                192
                            } else {
                                self.height
                            },
                        )
                        .is_some_and(|v| v <= camera.height)
            }
            None => camera.width == self.width && camera.height == self.height,
        };
        if !fits
            || (frame.address_plate.is_some() && !self.detailed)
            || !time.is_finite()
            || !frame.valid_shutter(camera.readout)
        {
            return Err("check camera resolution, crop and exposure samples".into());
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = swing;
            Err("the archived ray tracer requires macOS CGL".into())
        }
        #[cfg(target_os = "macos")]
        self.render(camera, swing, time, frame, Pass::Sensor, None)
    }
    pub fn marker_caps(&self, caps: &[[f32; 4]]) -> Result<()> {
        if !self.detailed || caps.len() > 34 || caps.iter().flatten().any(|v| !v.is_finite()) {
            return Err("invalid marker directions or count".into());
        }
        #[cfg(target_os = "macos")]
        {
            self.raster.bind()?;
            self.raster.caps(caps);
            Ok(())
        }
        #[cfg(not(target_os = "macos"))]
        Err("custom marking requires macOS CGL".into())
    }
    /// A signed window samples outside the physical image. Its caller
    /// blanks those pixels after blur, noise and camera compression.
    pub(crate) fn window(
        &self,
        camera: &Camera,
        swing: &Swing,
        time: f64,
        frame: Frame,
        origin: [i32; 2],
    ) -> Result<Vec<[u8; 4]>> {
        if !self.detailed
            || frame.crop.is_some()
            || !time.is_finite()
            || !frame.valid_shutter(camera.readout)
        {
            return Err("invalid window geometry or exposure".into());
        }
        #[cfg(target_os = "macos")]
        return self.render(camera, swing, time, frame, Pass::Window(origin), None);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (swing, origin);
            Err("camera windows require macOS CGL".into())
        }
    }

    /// Historical procedural player and paired camera protocol. The shared
    /// ray tracer tests ball and club depth against this exact frame's mesh.
    #[cfg(target_os = "macos")]
    pub(crate) fn whole(camera: &Camera) -> Result<Self> {
        let source = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../vision/optics.frag"
        ))
        .replacen("#version 330", "#version 330\n#define WHOLE", 1);
        Ok(Self {
            width: camera.width,
            height: camera.height,
            detailed: true,
            raster: crate::local::Raster::new(camera.width, camera.height, &source)?,
        })
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn whole_frame(
        &self,
        camera: &Camera,
        swing: &crate::venue::omni_render::whole::WholeSwing,
        time: f64,
        frame: Frame,
        mesh: &crate::venue::omni_render::whole::player::Player,
    ) -> Result<Vec<[u8; 4]>> {
        if self.width != camera.width
            || self.height != camera.height
            || !time.is_finite()
            || !frame.valid_shutter(camera.readout)
            || frame.crop.is_some()
        {
            return Err("invalid whole-swing camera or exposure".into());
        }
        self.raster
            .draw_player(camera.eye, camera.matrix, camera.focal, mesh)?;
        self.render(
            camera,
            &swing.engine,
            time,
            frame,
            Pass::Sensor,
            Some(&|t| swing.pose(t)),
        )
    }

    #[cfg(target_os = "macos")]
    fn render(
        &self,
        camera: &Camera,
        swing: &Swing,
        time: f64,
        frame: Frame,
        pass: Pass,
        full_motion: Option<&dyn Fn(f64) -> super::Pose>,
    ) -> Result<Vec<[u8; 4]>> {
        use glam::DVec3 as V;
        let r = &self.raster;
        r.bind()?;
        r.pair(c"res", [camera.width as f64, camera.height as f64]);
        r.vectors(c"eye", [camera.eye]);
        r.matrices(c"view", [camera.matrix.transpose()]);
        r.float(c"f", camera.focal);
        r.int(c"indoor", frame.indoor as i32);
        r.float(c"seed", frame.seed as f64);
        r.int(c"club", swing.club);
        r.float(c"tee", swing.origin.z - swing.radius);
        if self.detailed {
            let [left, top] = match pass {
                Pass::Window(corner) => corner.map(f64::from),
                _ => frame.crop.unwrap_or([0; 2]).map(|x| x as f64),
            };
            r.pair(
                c"offset",
                [left, camera.height as f64 - top - self.height as f64],
            );
            r.float(c"R", swing.radius);
            r.int(c"marking", frame.marking);
            r.int(c"labelHead", frame.label_head as i32);
            r.float(
                c"spinStep",
                if frame.address_plate.is_some() {
                    0.
                } else {
                    swing.omega
                },
            );
            r.float(c"spinStart", time);
            r.vectors(c"spinAxis", [swing.axis]);
            r.float(c"k1", frame.distortion);
            r.float(c"shaftLength", frame.shaft_length);
            r.float(c"woodScale", frame.wood_scale);
            r.float(c"netDistance", frame.net_distance);
            r.int(c"putter", frame.putter as i32);
            r.float(c"scan", camera.readout);
            r.float(c"shutter", frame.exposure);
            r.int(c"count", frame.samples as i32);
            r.int(c"sideways", frame.sideways as i32);
            r.int(c"venue", frame.venue);
            r.int(c"clutterMode", frame.clutter);
            // Always write these, including zeros on the next ordinary window.
            let paint = frame.appearance;
            r.vectors(c"paint", [V::from_array(paint.paint)]);
            r.vectors(c"matGain", [V::from_array(paint.mat_gain)]);
            r.vectors(c"illuminant", [V::from_array(paint.illuminant)]);
            r.float(c"shadeEdge", paint.shade_edge);
            r.int(c"surfaceKind", paint.surface_kind);
            let span = (camera.readout.abs() + frame.exposure) / 2.;
            let mid = if time.abs() < span { 0. } else { time };
            r.float(c"middle", mid - time);
            let poses = if matches!(pass, Pass::Background) {
                [super::Pose {
                    ball: V::new(100., 100., 20.),
                    head: V::new(110., 110., 20.),
                    turn: glam::DMat3::IDENTITY,
                    face: glam::DMat3::IDENTITY,
                    shaft: V::Z,
                }; 3]
            } else if let Some(visible) = frame.address_plate {
                let mut pose = swing.pose(0.);
                let hidden = V::new(12., 12., 1.);
                pose.head = hidden;
                pose.ball = if visible { swing.origin } else { hidden };
                [pose; 3]
            } else {
                [time - span, mid, time + span]
                    .map(|t| full_motion.map_or_else(|| swing.pose(t), |pose| pose(t)))
            };
            let turns = if frame.marking == 0 {
                poses.map(|p| p.turn)
            } else {
                [swing
                    .pose(if frame.address_plate.is_some() {
                        0.
                    } else {
                        time
                    })
                    .turn; 3]
            };
            r.vectors(c"centers", poses.map(|p| p.ball));
            r.matrices(c"spins", turns);
            r.vectors(c"heads", poses.map(|p| p.head));
            r.matrices(c"faces", poses.map(|p| p.face));
            r.vectors(c"axes", poses.map(|p| p.shaft));
            r.draw()
        } else {
            // The historical sensor accumulated the full RGBA image. The
            // alpha label measures visibility over the entire exposure.
            let mut sum = vec![[0_u16; 4]; self.width * self.height];
            let mut out = vec![];
            for i in 0..frame.samples {
                let t = time + ((i as f64 + 0.5) / frame.samples as f64 - 0.5) * frame.exposure;
                let pose = swing.pose(t);
                r.vectors(c"ball", [pose.ball]);
                r.matrices(c"turn", [pose.turn]);
                r.vectors(c"head", [pose.head]);
                r.matrices(c"face", [pose.face]);
                r.vectors(c"shaft", [pose.shaft]);
                let layer = r.draw()?;
                for (rgba, pixel) in sum.iter_mut().zip(&layer) {
                    for k in 0..4 {
                        rgba[k] += pixel[k] as u16;
                    }
                }
                if i + 1 == frame.samples {
                    out = layer;
                }
            }
            for (pixel, rgba) in out.iter_mut().zip(sum) {
                *pixel = rgba.map(|x| (x / frame.samples as u16) as u8);
            }
            Ok(out)
        }
    }
}

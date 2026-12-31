//! Transform the centered USD projection, luma and targets together. The
//! original class-mask visibility is an upper bound, even at the crop edge.
use super::{Clip, Result, AREA};
use glam::DVec2;
use lead::{
    camera::number,
    camera_main::{HEIGHT, WIDTH},
};
use serde_json::{json, Value};

const MID: DVec2 = DVec2::new(959.5, 539.5);
pub const STRESS: f64 = 0.01;

#[derive(Clone, Copy)]
pub(super) struct Sensor {
    scale: DVec2,
    center: DVec2,
    radial: f64, // k1 / normalized focal squared
}
impl Sensor {
    pub fn new(cam: &Value, grid: Option<&Value>, stress: f64) -> Result<Self> {
        let f = number(&cam["focal"])?;
        let mut sensor = Self {
            scale: DVec2::ONE,
            center: MID,
            radial: stress / f.powi(2),
        };
        if cam["mount"] == "main-setup" {
            let s = &cam["sensor"];
            sensor.scale = DVec2::new(number(&s["fx"])?, number(&s["fy"])?) / f;
            sensor.center = DVec2::new(number(&s["cx"])?, number(&s["cy"])?);
            if let Some(g) = grid {
                let gf = number(&g["focal_px"])?;
                let from_format = 960. / (number(&s["format_fov_deg"])?.to_radians() * 0.5).tan();
                if g["distortion_correction"] != cam["distortion_correction"]
                    || (gf / from_format - 1.).abs() > 0.001
                    || (gf / f - 1.).abs() > 0.025
                {
                    return Err("grid and saved setup optics do not match".into());
                }
                sensor.radial += number(&g["k1"])? / gf.powi(2);
            }
        } else if grid.is_some() {
            return Err("a grid requires a matching saved device setup".into());
        }
        Ok(sensor)
    }
    fn map(self, p: DVec2) -> (DVec2, f64) {
        let a = self.scale * (p - MID) + self.center - MID;
        let q = self.radial * a.length_squared();
        let area = self.scale.x * self.scale.y * (1. + q) * (1. + 3. * q);
        (MID + a * (1. + q), area.max(0.).sqrt())
    }
    fn inverse(self, p: DVec2) -> DVec2 {
        let p = p - MID;
        let q = self.radial * p.length_squared();
        let mut z = 1.;
        for _ in 0..5 {
            let r = q * z * z;
            z -= (z * (1. + r) - 1.) / (1. + 3. * r);
        }
        MID + (MID + p * z - self.center) / self.scale
    }
    pub fn labels(self, cam: &mut Value, rows: &mut [Value]) -> Result<()> {
        let f = number(&cam["focal"])?;
        cam["cx"] = json!(self.center.x);
        cam["cy"] = json!(self.center.y);
        cam["focal"] = json!(self.scale.x * f);
        cam["fy"] = json!(self.scale.y * f);
        for row in rows {
            for name in ["ball", "club"] {
                let key = format!("{name}_px");
                let px = &row[&key];
                let (p, d) = self.map(DVec2::new(number(&px[0])?, number(&px[1])?));
                let diameter = if name == "ball" {
                    number(&px[2])? * d
                } else {
                    0.
                };
                row[key] = if name == "ball" {
                    json!([p.x, p.y, diameter])
                } else {
                    json!([p.x, p.y])
                };
                let r = 0.5 * diameter.max(0.);
                if p.x < r || p.x >= WIDTH as f64 - r || p.y < r || p.y >= HEIGHT as f64 - r {
                    for flag in ["in_frame", "visible", "target"] {
                        row[format!("{name}_{flag}")] = Value::Bool(false);
                    }
                }
            }
        }
        Ok(())
    }
    pub fn transform(self, clip: &mut Clip) -> Result<()> {
        // A saved setup includes the physical clock, but Storm's instantaneous
        // luma needs no row correction, even when the sensor map is identity.
        if clip.cam["mount"] == "main-setup" {
            clip.cam["readout_s"] = json!(0.);
            clip.cam["exposure_s"] = json!(0.);
        }
        if self.scale == DVec2::ONE && self.center == MID && self.radial == 0. {
            return Ok(());
        }
        self.labels(&mut clip.cam, &mut clip.labels)?;
        let [x, y, d] = clip.address;
        let (p, s) = self.map(DVec2::new(x, y));
        clip.address = [p.x, p.y, d * s];
        // Reuse the same inverse sampling grid for every frame of a burst.
        let taps: Vec<_> = (0..AREA)
            .map(|i| {
                let p = self.inverse(DVec2::new((i % WIDTH) as f64, (i / WIDTH) as f64));
                let x = p.x.clamp(0., (WIDTH - 1) as f64);
                let y = p.y.clamp(0., (HEIGHT - 1) as f64);
                let u = (x as usize).min(WIDTH - 2);
                let v = (y as usize).min(HEIGHT - 2);
                (
                    (u + WIDTH * v) as u32,
                    (x - u as f64) as f32,
                    (y - v as f64) as f32,
                )
            })
            .collect();
        let mut dst = vec![0; AREA];
        for src in clip.pixels.as_chunks_mut::<AREA>().0 {
            for (px, &(i, x, y)) in dst.iter_mut().zip(&taps) {
                let row = |j: usize| src[j] as f32 * (1. - x) + src[j + 1] as f32 * x;
                *px = (row(i as usize) * (1. - y) + row(i as usize + WIDTH) * y + 0.5) as u8;
            }
            src.copy_from_slice(&dst);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sensor_uses_the_grid_center_and_rejects_wrong_format() {
        let mut cam = json!({"focal":1350.,"mount":"main-setup","sensor":{"fx":1350.,"fy":1349.,"cx":958.2,"cy":540.7,"format_fov_deg":70.65},"distortion_correction":true});
        let g = json!({"focal_px":1354.55,"k1":-0.08,"distortion_correction":true});
        let sensor = Sensor::new(&cam, Some(&g), 0.).unwrap();
        for p in [MID, DVec2::new(30., 34.), DVec2::new(1842., 870.)] {
            assert!(sensor.inverse(sensor.map(p).0).distance(p) < 1e-6);
        }
        cam["distortion_correction"] = json!(false);
        assert!(Sensor::new(&cam, Some(&g), 0.).is_err());
        cam["distortion_correction"] = json!(true);
        cam["sensor"]["format_fov_deg"] = json!(64.);
        assert!(Sensor::new(&cam, Some(&g), 0.).is_err());
    }
    #[test]
    fn native_luma_and_labels_move_together() {
        let cam = json!({"focal":1350.,"mount":"main-setup","sensor":{"fx":1350.,"fy":1350.,"cx":966.5,"cy":535.5}});
        let mut clip = Clip {
            cam,
            address: [320., 590., 39.],
            labels: vec![
                json!({"ball_px":[320.,590.,39.],"club_px":[1918.,100.],"club_target":true}),
            ],
            pixels: vec![0; AREA],
            times: vec![0.],
            t0: 0.,
        };
        clip.cam["readout_s"] = json!(0.003);
        clip.cam["exposure_s"] = json!(0.0005);
        clip.pixels[590 * WIDTH + 320] = 255;
        Sensor::new(&clip.cam, None, 0.)
            .unwrap()
            .transform(&mut clip)
            .unwrap();
        assert_eq!(clip.cam["readout_s"], 0.);
        assert_eq!(clip.cam["exposure_s"], 0.);
        assert_eq!(clip.address, [327., 586., 39.]);
        assert_eq!(clip.labels[0]["ball_px"], json!(clip.address));
        assert_eq!(clip.labels[0]["club_target"], false);
        assert_eq!(clip.pixels[586 * WIDTH + 327], 255);
    }
}

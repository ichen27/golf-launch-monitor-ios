//! Right, downrange and up in the indoor sets. Swap the two horizontal
//! axes to compare against the camera convention of the outdoor pilot.
use super::*;
use crate::video_club::matched::{self, camera::Camera};
use glam::DMat3;
#[cfg(test)]
use glam::DVec2 as P;
pub const PAD: f64 = 0.0105;
pub const FRAMES: usize = 54;
pub const MAT: [f64; 4] = [-0.264, 0.264, -0.264, 0.70];
pub const SPARES: [[f64; 2]; 3] = [[0.435, -0.165], [0.491, -0.172], [0.528, -0.222]];
pub const WIDTH: f64 = 4.48;
pub const HEIGHT: f64 = WIDTH * 780. / 1280.;
pub fn screen(u: f64, v: f64) -> V {
    let ripple = 0.014 * (22. * u + v * 2.3).sin() + 0.006 * (48. * u).sin();
    let depth = (std::f64::consts::PI * v).sin()
        * (0.06 * (std::f64::consts::PI * u).sin() + ripple * (2. * u - 1.).abs());
    V::new(-0.22 + (u - 0.5) * WIDTH, 3.22 + depth, 0.105 + HEIGHT * v)
}
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub eye: V,
    pub target: V,
    pub focal: f64,
    pub style: &'static str,
}
impl Pose {
    pub fn matrix(self) -> DMat4 {
        DMat4::look_at_rh(self.eye, self.target, V::Z).inverse()
    }
    fn swap(p: V) -> V {
        V::new(p.y, p.x, p.z)
    }
    pub fn camera(self, size: [usize; 2], elevated: bool) -> Camera {
        let m = self.matrix();
        let dz = if elevated && self.style != "wood" {
            PAD
        } else {
            0.
        };
        Camera {
            size,
            eye: Self::swap(self.eye - V::Z * dz),
            axes: DMat3::from_cols(
                Self::swap(m.x_axis.truncate()),
                Self::swap(m.y_axis.truncate()),
                Self::swap(-m.z_axis.truncate()),
            ),
            focal: self.focal * size[0] as f64 / 960.,
        }
    }
    pub fn project(self, size: [usize; 2]) -> Result<Value> {
        let c = self.camera(size, true);
        let center = c.project(V::Z * R)?;
        let depth = (V::Z * R - c.eye).dot(c.axes.z_axis);
        let diameter = 2. * R * c.focal / depth;
        let [x0, x1, y0, y1] = MAT;
        let polygon = if self.style == "wood" {
            Value::Null
        } else {
            // During the close-up the lens crosses the near edge of the mat.
            // A four-corner projection then has no visible polygon.
            let corners = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].map(|[x, y]| V::new(y, x, 0.));
            if corners
                .iter()
                .any(|p| (*p - c.eye).dot(c.axes.z_axis) <= 0.)
            {
                Value::Null
            } else {
                json!(corners
                    .into_iter()
                    .map(|v| Ok(c.project(v)?.to_array()))
                    .collect::<Result<Vec<_>>>()?)
            }
        };
        Ok(
            json!({"width":size[0],"height":size[1],"center":center.to_array(),"diameter_px":diameter,"mat":self.style!="wood","surface":self.style,"mat_polygon":polygon,"camera":{"eye":self.eye.to_array(),"target":self.target.to_array(),"focal_px":c.focal,"world_to_blender_camera":self.matrix().inverse().transpose().to_cols_array_2d()}}),
        )
    }
    pub(super) fn stage(self, name: &str, [w, h]: [usize; 2]) -> Result<String> {
        Ok(matched::define_camera(
            name,
            &json!({"width":w,"height":h}),
            (self.matrix(), 36. * self.focal / 960.),
        )?)
    }
}
pub fn stations(elevated: bool) -> [(&'static str, Pose); 3] {
    let a = 58_f64.to_radians();
    [
        ("Behind", [-0.36, -2.65, 0.94], 2., -5., 689. * 960. / 540.),
        ("Trail", [0.57, -1.77, 0.86], -22., -16., 700.),
        (
            "Lead",
            [1.9 * a.cos(), 0.40, 1.9 * a.sin()],
            -90.,
            -58.,
            740.,
        ),
    ]
    .map(
        |(name, position, yaw, pitch, focal): (&str, [f64; 3], f64, f64, f64)| {
            let eye = V::from(position) + V::Z * if elevated { PAD } else { 0. };
            let (s, c) = yaw.to_radians().sin_cos();
            let target = eye + V::new(s, c, pitch.to_radians().tan());
            (
                name,
                Pose {
                    eye,
                    target,
                    focal,
                    style: "green",
                },
            )
        },
    )
}
pub fn trail() -> [Pose; 8] {
    [
        ([0.31, -1.57, 0.808], -0.02, 0.46, 710., "wood"),
        ([0.38, -1.78, 0.80], -0.09, 0.38, 725., "green"),
        ([0.46, -1.82, 0.85], -0.17, 0.355, 720., "cream"),
        ([0.46, -1.63, 0.64], -0.10, 0.384, 696., "wood"),
        ([0.32, -1.68, 0.78], -0.037, 0.433, 720., "green"),
        ([0.55, -1.92, 0.91], -0.15, 0.39, 755., "cream"),
        ([0.42, -1.47, 0.70], -0.09, 0.431, 680., "wood"),
        ([0.49, -1.83, 0.79], -0.16, 0.415, 755., "green"),
    ]
    .map(|(eye, x, z, focal, style)| Pose {
        eye: V::from(eye),
        target: V::new(x, 0., z),
        focal,
        style,
    })
}
pub fn approach(t: f64) -> Result<Pose> {
    if !(0.0..=1.).contains(&t) {
        return Err("expected normalized time".into());
    }
    let s = t * t * (3. - 2. * t);
    let distance = 2.48 * (0.185_f64 / 2.48).powf(s);
    let (x, y) = (23. - 48. * s).to_radians().sin_cos();
    let (z, h) = (23. - 12. * s).to_radians().sin_cos();
    let eye = V::new(h * x, -h * y, z) * distance + V::Z * (PAD + R);
    let target = V::Z * (PAD + R + distance * (0.011 + 0.16 * (1. - s).powf(1.5)));
    Ok(Pose {
        eye,
        target,
        focal: 725.,
        style: "green",
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn range_and_studio_share_relative_camera_coordinates() -> Result<()> {
        let reference = matched::cameras();
        for elevated in [true, false] {
            for (name, pose) in stations(elevated) {
                let other = Camera::read(&reference[name.to_lowercase()])?;
                let cam = pose.camera(other.size, elevated);
                assert!(cam.eye.abs_diff_eq(other.eye, 1e-12));
                assert!(cam.axes.abs_diff_eq(other.axes, 1e-12));
                assert!((cam.focal - other.focal).abs() < 1e-10);
                let center = cam.project(V::Z * R)?;
                for [x, y] in SPARES {
                    let p = cam.project(V::new(y, x, R))?;
                    assert!(
                        p.min_element() > 16.
                            && p.x + 16. < cam.size[0] as f64
                            && p.y + 16. < cam.size[1] as f64
                    );
                    assert!(center.distance(p) > 100.);
                }
            }
        }
        Ok(())
    }
    #[test]
    fn screen_and_spares() -> Result<()> {
        let file =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/range/unity/tour.png");
        let bytes = fs::read(file)?;
        assert_eq!(&bytes[0..8], b"\x89PNG\r\n\x1a\n");
        let w = u32::from_be_bytes(bytes[16..20].try_into()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into()?);
        assert!((WIDTH / HEIGHT - w as f64 / h as f64).abs() < 1e-9);
        let lo = screen(0., 0.);
        let hi = screen(1., 1.);
        assert!(lo.z > 0. && hi.z < 3.);
        assert!((hi.x - lo.x - WIDTH).abs() < 1e-10 && (hi.z - lo.z - HEIGHT).abs() < 1e-10);
        for i in 0..=20 {
            for j in 0..=20 {
                assert!(screen(i as f64 / 20., j as f64 / 20.).y < 3.45)
            }
        }
        for (i, &p) in SPARES.iter().enumerate() {
            for q in SPARES[..i].iter().copied().chain([[0., 0.]]) {
                assert!(P::from(p).distance(P::from(q)) > 2. * R);
            }
        }
        Ok(())
    }
    #[test]
    fn fixed_lens_approach() -> Result<()> {
        let mut first = 0.;
        let mut prior = 0.;
        for i in 0..FRAMES {
            let pose = approach(i as f64 / (FRAMES - 1) as f64)?;
            assert_eq!(pose.focal, 725.);
            let cam = pose.camera([960, 540], true);
            assert!(cam.eye.z > 0.045);
            let row = pose.project([960, 540])?;
            let center = P::from(study::center(&row)?.unwrap());
            let size = num(&row["diameter_px"])?;
            assert!(
                (center.x - 479.5).abs() < 1e-5
                    && center.min_element() > size / 2.
                    && center.y + size / 2. < 540.
            );
            assert!(size > prior);
            prior = size;
            if i == 0 {
                first = size;
            }
        }
        assert!(prior > 10. * first && approach(-0.01).is_err());
        Ok(())
    }
    #[test]
    fn room_bank_geometry() -> Result<()> {
        let mut styles = BTreeSet::new();
        for pose in trail() {
            styles.insert(pose.style);
            let meta = pose.project([960, 540])?;
            let d = num(&meta["diameter_px"])?;
            let center = P::from(study::center(&meta)?.unwrap());
            assert!(
                (14.0..21.).contains(&d)
                    && (430.0..585.).contains(&center.x)
                    && (360.0..475.).contains(&center.y)
            );
            if pose.style != "wood" {
                let corners = serde_json::from_value::<[[f64; 2]; 4]>(meta["mat_polygon"].clone())?
                    .map(P::from);
                for (p, q) in corners.iter().zip(corners.iter().cycle().skip(1)) {
                    assert!(p.min_element() > 0. && p.x < 960. && p.y < 540.);
                    assert!((*q - *p).normalize().perp_dot(center - *p).abs() > 3. * d);
                }
            }
        }
        assert_eq!(styles, BTreeSet::from(["wood", "cream", "green"]));
        Ok(())
    }
    #[test]
    fn original_bank() -> Result<()> {
        let Some(root) = std::env::var_os("LEAD_INDOOR_STUDIES").map(PathBuf::from) else {
            return Ok(());
        };
        let rows = study::collect(&root, &["trail-orange-20261218/room/bank.json"])?;
        assert_eq!(rows.len(), 8);
        for (row, pose) in rows.iter().zip(trail()) {
            let meta = pose.project([960, 540])?;
            assert!(
                P::from(study::center(row)?.unwrap())
                    .distance(P::from(study::center(&meta)?.unwrap()))
                    < 0.0003
            );
            assert!((num(&row["diameter_px"])? - num(&meta["diameter_px"])?).abs() < 0.0001);
        }
        Ok(())
    }
}

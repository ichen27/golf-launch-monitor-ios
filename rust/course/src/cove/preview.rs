//! GPU preview of reviewed components and the paired Unity comparison.
//! This is also the shared physical sphere and tracer pass for final plates.
mod context;
mod resources;
use super::{camera::vector, geometry::turned, globe, transform, Instances, Mesh, Meshes};
use crate::Result;
use context::Surface;
use glam::{DMat4, DVec3 as V, DVec4, Mat4, Vec3};
use glow::{self as gl, Context, Framebuffer, HasContext, Program, Texture};
use image::RgbImage;
use resources::{Batch, Programs, Targets};
use serde_json::Value;
use std::{collections::BTreeMap, path::Path};

fn sun() -> V {
    V::new(-0.58, 0.74, -0.34).normalize()
}
fn project(pose: &Value, aspect: f64) -> Result<Mat4> {
    let eye = vector(&pose["eye"])?;
    let front = (vector(&pose["aim"])? - eye).normalize();
    let side = V::Y.cross(front).normalize();
    let up = front.cross(side);
    let fov = pose["fov"].as_f64().ok_or("Missing camera FOV")?;
    if !front.is_finite() || !side.is_finite() || fov <= 0. || fov >= 180. {
        return Err("Invalid preview view".into());
    }
    let focal = 1. / (fov * 0.5).to_radians().tan();
    let row = |v: V| v.extend(-v.dot(eye));
    Ok(DMat4::from_cols(
        row(side * focal / aspect),
        row(up * focal),
        row(front * 1.00001) - DVec4::W * 0.016,
        row(front),
    )
    .transpose()
    .as_mat4())
}
fn light(center: V, span: f64) -> Mat4 {
    let side = V::Y.cross(sun()).normalize();
    let up = side.cross(sun());
    let row = |v: V| v.extend(-v.dot(center)) / span;
    DMat4::from_cols(row(side), row(up), row(-sun()), DVec4::W)
        .transpose()
        .as_mat4()
}
fn kind(slug: &str) -> i32 {
    match slug {
        "ground" => 1,
        "water" => 2,
        "ocean" => 7,
        "sky" => 4,
        "trace" => 5,
        "ball" | "marker" => 6,
        "fescue" | "broom" | "lupine" | "pine" | "willow" | "cypress" | "flag" => 3,
        _ => 0,
    }
}
unsafe fn matrix(g: &Context, p: Program, key: &str, m: Mat4) {
    g.uniform_matrix_4_f32_slice(
        g.get_uniform_location(p, key).as_ref(),
        false,
        &m.to_cols_array(),
    );
}
fn check(g: &Context) -> Result<()> {
    // SAFETY: called only with the current preview context.
    let status = unsafe { g.get_error() };
    if status != gl::NO_ERROR {
        return Err(format!("Cove OpenGL error {status:#x}").into());
    }
    Ok(())
}
pub struct Scene {
    gl: Context,
    surface: Surface,
    programs: Programs,
    target: Targets,
    batches: BTreeMap<String, Batch>,
    paths: Vec<(String, Vec<Mat4>)>,
    w: i32,
    h: i32,
}
impl Scene {
    pub fn new(folder: &Path, meshes: &Meshes, w: i32, h: i32) -> Result<Self> {
        if w <= 0 || h <= 0 || w > 8192 || h > 8192 {
            return Err("Unsupported preview dimensions".into());
        }
        let (surface, g) = Surface::open()?;
        // SAFETY: surface owns the context, all names are local to it, and
        // image rows use one-byte alignment for tight RGB packing.
        unsafe {
            g.enable(gl::DEPTH_TEST);
            g.pixel_store_i32(gl::PACK_ALIGNMENT, 1);
            g.pixel_store_i32(gl::UNPACK_ALIGNMENT, 1);
            let programs = Programs::new(&g)?;
            let target = Targets::new(&g, w, h)?;
            resources::textures(&g, &programs, folder)?;
            let mut batches = BTreeMap::new();
            for (name, m) in meshes {
                batches.insert(name.clone(), Batch::new(&g, m)?);
            }
            batches.insert(
                "sky".into(),
                Batch::new(&g, &globe(1050., "ffffff", 48, false, false))?,
            );
            batches.insert(
                "trace".into(),
                Batch::new(
                    &g,
                    &turned(&[(0.019, 0., "ff512e"), (0.019, 1., "ff512e")], 10),
                )?,
            );
            check(&g)?;
            Ok(Self {
                gl: g,
                surface,
                programs,
                target,
                batches,
                paths: vec![],
                w,
                h,
            })
        }
    }
    fn current(&self) -> Result<&Context> {
        if !self.surface.current() {
            return Err("Preview context is no longer current".into());
        }
        Ok(&self.gl)
    }
    pub fn stage(&mut self, items: &Instances, center: V, span: f64) -> Result<()> {
        if !center.is_finite() || !span.is_finite() || span <= 0. {
            return Err("Expected a finite shadow center and positive span".into());
        }
        let projection = light(center, span);
        if !projection.is_finite() {
            return Err("Shadow projection exceeds GPU precision".into());
        }
        let mut paths: Vec<(String, Vec<Mat4>)> = vec![];
        for (name, m) in items {
            if !self.batches.contains_key(name) || !m.is_finite() {
                return Err(format!("Invalid instance for {name}").into());
            }
            if let Some((_, matrices)) = paths.iter_mut().find(|(n, _)| n == name) {
                matrices.push(*m);
            } else {
                paths.push((name.clone(), vec![*m]));
            }
        }
        let g = self.current()?;
        // SAFETY: shadow target and batches are in the current context.
        unsafe {
            let p = self.programs.depth;
            g.bind_framebuffer(gl::FRAMEBUFFER, Some(self.target.shadow));
            g.viewport(0, 0, 4096, 4096);
            g.clear(gl::DEPTH_BUFFER_BIT);
            g.use_program(Some(p));
            matrix(g, p, "projection", projection);
            for (key, models) in &paths {
                if !matches!(
                    key.as_str(),
                    "ground" | "water" | "hills" | "ocean" | "sky" | "trace"
                ) {
                    self.batches[key].draw(g, models);
                }
            }
            g.use_program(Some(self.programs.main));
            matrix(g, self.programs.main, "light", projection);
            check(g)?;
        }
        self.paths = paths;
        Ok(())
    }
    pub fn render(
        &self,
        pose: &Value,
        trail: &[V],
        seconds: f32,
        bg: Option<&RgbImage>,
    ) -> Result<RgbImage> {
        let g = self.current()?;
        let p = self.programs.main;
        let eye = vector(&pose["eye"])?;
        let projection = project(pose, self.w as f64 / self.h as f64)?;
        let (w, h) = (self.w, self.h);
        let mut rgb = RgbImage::new(w as u32, h as u32);
        // SAFETY: the readback matches the allocated RGB buffer exactly and
        // all uniforms, VAOs and buffers belong to this context.
        unsafe {
            g.use_program(Some(p));
            matrix(g, p, "projection", projection);
            g.uniform_1_f32(g.get_uniform_location(p, "seconds").as_ref(), seconds);
            g.uniform_3_f32_slice(
                g.get_uniform_location(p, "eye").as_ref(),
                &eye.as_vec3().to_array(),
            );
            g.bind_framebuffer(gl::FRAMEBUFFER, Some(self.target.view));
            g.viewport(0, 0, w, h);
            g.clear_color(0.87, 0.90, 0.94, 1.);
            g.clear(gl::COLOR_BUFFER_BIT | gl::DEPTH_BUFFER_BIT);
            let draw = |name: &str, mats: &[Mat4]| -> Result<()> {
                g.uniform_1_i32(g.get_uniform_location(p, "kind").as_ref(), kind(name));
                self.batches
                    .get(name)
                    .ok_or_else(|| format!("Missing preview mesh {name}"))?
                    .draw(g, mats);
                Ok(())
            };
            if let Some(bg) = bg {
                if bg.dimensions() != rgb.dimensions() {
                    return Err("Reference resolution differs from preview".into());
                }
                resources::upload(g, 5, self.target.plate, bg);
                g.use_program(Some(self.programs.plate));
                g.bind_vertex_array(Some(self.target.empty));
                g.draw_arrays(gl::TRIANGLES, 0, 3);
                g.use_program(Some(p));
            } else {
                draw("sky", &[transform(eye.x, eye.y, eye.z, [1.; 3], 0.)])?;
                for (key, mats) in &self.paths {
                    if mats.len() <= 6 {
                        draw(key, mats)?;
                        continue;
                    }
                    let batch = &self.batches[key];
                    let visible = mats
                        .iter()
                        .copied()
                        .filter(|m| {
                            let q = projection * m.transform_point3(batch.center).extend(1.);
                            let size = m
                                .x_axis
                                .length()
                                .max(m.y_axis.length())
                                .max(m.z_axis.length())
                                * batch.radius;
                            q.x.abs() < q.w + 3. * size && q.y.abs() < q.w + 4. * size
                        })
                        .collect::<Vec<_>>();
                    draw(key, &visible)?;
                }
            }
            if let Some(b) = pose.get("ball") {
                let ball = vector(b)?.as_vec3();
                draw("ball", &[Mat4::from_translation(ball)])?;
            }
            if trail.len() > 1 {
                let segments = trail
                    .windows(2)
                    .filter_map(|pair| {
                        let v = pair[1] - pair[0];
                        if v.length() <= 1e-6 {
                            return None;
                        }
                        let mut t = V::X.cross(v);
                        if t.length_squared() < 1e-20 {
                            t = V::Y.cross(v);
                        }
                        let t = t.normalize();
                        Some(
                            DMat4::from_cols(
                                t.extend(0.),
                                v.extend(0.),
                                t.cross(v).normalize().extend(0.),
                                pair[0].extend(1.),
                            )
                            .as_mat4(),
                        )
                    })
                    .collect::<Vec<_>>();
                draw("trace", &segments)?;
            }
            g.bind_framebuffer(gl::READ_FRAMEBUFFER, Some(self.target.view));
            g.bind_framebuffer(gl::DRAW_FRAMEBUFFER, Some(self.target.flat));
            g.blit_framebuffer(0, 0, w, h, 0, 0, w, h, gl::COLOR_BUFFER_BIT, gl::NEAREST);
            g.bind_framebuffer(gl::READ_FRAMEBUFFER, Some(self.target.flat));
            g.read_pixels(
                0,
                0,
                w,
                h,
                gl::RGB,
                gl::UNSIGNED_BYTE,
                gl::PixelPackData::Slice(Some(rgb.as_mut())),
            );
            check(g)?;
        }
        image::imageops::flip_vertical_in_place(&mut rgb);
        Ok(rgb)
    }
}

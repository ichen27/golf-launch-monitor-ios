//! Full-screen ray tracer backend, sharing the USD review CGL context setup.
use super::*;
use glam::{DMat3, DVec3};
use std::ffi::CString;
mod player;

unsafe extern "C" {
    fn glUniform1i(loc: i32, value: i32);
    fn glUniform2f(loc: i32, x: f32, y: f32);
    fn glUniform3fv(loc: i32, n: i32, v: *const f32);
    fn glUniform4fv(loc: i32, n: i32, v: *const f32);
    fn glUniformMatrix3fv(loc: i32, n: i32, transpose: u8, v: *const f32);
    fn glDrawArrays(mode: u32, first: i32, count: i32);
    fn glGenTextures(n: i32, out: *mut u32);
    fn glActiveTexture(unit: u32);
    fn glTexParameteri(target: u32, name: u32, value: i32);
    fn glCopyTexImage2D(
        target: u32,
        level: i32,
        format: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        border: i32,
    );
    fn glBindTexture(target: u32, id: u32);
    fn glTexImage2D(
        target: u32,
        level: i32,
        format: i32,
        w: i32,
        h: i32,
        border: i32,
        source_format: u32,
        ty: u32,
        bytes: *const c_void,
    );
}

const QUAD: &CStr = c"#version 330
void main(){
vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);
gl_Position=vec4(p,0.,1.);
}";

pub(crate) struct Raster {
    _context: Context,
    shader: u32,
    width: i32,
    height: i32,
    background: u32,
    player: Option<player::BodyMap>,
}
impl Raster {
    pub(crate) fn new(width: usize, height: usize, fragment: &str) -> Result<Self> {
        if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
            return Err("invalid capture dimensions".into());
        }
        let width = width as i32;
        let height = height as i32;
        let ctx = Context::new()?;
        let shader = compile(QUAD, &CString::new(fragment).map_err(|e| e.to_string())?)?;
        let output = framebuffer(width, height)?;
        let mut vao = 0;
        // SAFETY: GL copies one complete RGBA texel. The standalone shader
        // declares a plate sampler even when no background image is requested.
        unsafe {
            glViewport(0, 0, width, height);
            glGenVertexArrays(1, &mut vao);
            glBindVertexArray(vao);
            let mut texture = 0;
            glGenTextures(1, &mut texture);
            glBindTexture(0x0de1, texture);
            glTexImage2D(
                0x0de1,
                0,
                0x8058,
                1,
                1,
                0,
                0x1908,
                0x1401,
                [0u8; 4].as_ptr().cast(),
            );
        }
        checked()?;
        let player = if fragment.lines().any(|line| line.trim() == "#define WHOLE") {
            Some(player::BodyMap::new(width, height, output, vao)?)
        } else {
            None
        };
        Ok(Self {
            _context: ctx,
            player,
            shader,
            width,
            height,
            background: 0,
        })
    }
    /// The context owns the texture and the complete framebuffer. Copying
    /// directly keeps bottom-up GL coordinates aligned with gl_FragCoord.
    pub(crate) fn cache_background(&mut self) -> Result<()> {
        self.bind()?;
        // SAFETY: both buffers belong to this context and use the same size.
        unsafe {
            glActiveTexture(0x84c1); // GL_TEXTURE1
            if self.background == 0 {
                glGenTextures(1, &mut self.background);
            }
            glBindTexture(0x0de1, self.background);
            glTexParameteri(0x0de1, 0x2801, 0x2600);
            glCopyTexImage2D(0x0de1, 0, 0x8058, 0, 0, self.width, self.height, 0);
            glActiveTexture(0x84c0);
        }
        checked()?;
        self.int(c"cacheTex", 1);
        self.int(c"cached", 1);
        checked()
    }
    pub(crate) fn plate(&self, data: Option<&[u8]>) -> Result<()> {
        self.bind()?;
        if let Some(pixels) = data {
            if pixels.len() != 960 * 540 * 3 {
                return Err("expected a full 960 by 540 RGB plate".into());
            }
            // SAFETY: the renderer owns the texture bound on unit zero.
            // Each row contains 2,880 bytes, aligned for GL's default unpack.
            unsafe {
                glActiveTexture(0x84c0);
                glTexParameteri(0x0de1, 0x2801, 0x2601);
                glTexParameteri(0x0de1, 0x2800, 0x2601);
                glTexImage2D(
                    0x0de1,
                    0,
                    0x8051,
                    960,
                    540,
                    0,
                    0x1907,
                    0x1401,
                    pixels.as_ptr().cast(),
                );
            }
        }
        self.int(c"plate", 0);
        self.int(c"usePlate", data.is_some() as i32);
        checked()
    }
    pub(crate) fn bind(&self) -> Result<()> {
        // SAFETY: _context owns its unshared CGL context on this thread.
        if unsafe { CGLSetCurrentContext(self._context.ctx) } != 0 {
            return Err("cannot activate ray tracer".into());
        }
        Ok(())
    }
    fn location(&self, name: &CStr) -> i32 {
        // SAFETY: this context owns a linked shader and name is terminated.
        unsafe { glGetUniformLocation(self.shader, name.as_ptr()) }
    }
    pub(crate) fn int(&self, name: &CStr, value: i32) {
        // SAFETY: glUniform copies these scalar arguments synchronously.
        unsafe { glUniform1i(self.location(name), value) }
    }
    pub(crate) fn float(&self, name: &CStr, value: f64) {
        // SAFETY: glUniform copies these scalar arguments synchronously.
        unsafe { glUniform1f(self.location(name), value as f32) }
    }
    pub(crate) fn pair(&self, name: &CStr, [x, y]: [f64; 2]) {
        // SAFETY: glUniform copies these scalar arguments synchronously.
        unsafe { glUniform2f(self.location(name), x as f32, y as f32) }
    }
    pub(crate) fn vectors<const N: usize>(&self, name: &CStr, value: [DVec3; N]) {
        let data = value.map(|v| v.as_vec3().to_array());
        // SAFETY: a contiguous array holds exactly N triples of f32.
        unsafe { glUniform3fv(self.location(name), N as i32, data.as_ptr().cast()) }
    }
    pub(crate) fn caps(&self, values: &[[f32; 4]]) {
        self.int(c"markerCount", values.len() as i32);
        // SAFETY: the caller caps the array at the 34 entries in optics.frag.
        // OpenGL copies all tightly packed float4 elements before returning.
        unsafe {
            glUniform4fv(
                self.location(c"markerCaps"),
                values.len() as i32,
                values.as_ptr().cast(),
            )
        }
    }
    pub(crate) fn matrices<const N: usize>(&self, name: &CStr, value: [DMat3; N]) {
        let data = value.map(|m| m.as_mat3().to_cols_array());
        // SAFETY: a contiguous array holds N column-major 3x3 matrices.
        unsafe { glUniformMatrix3fv(self.location(name), N as i32, 0, data.as_ptr().cast()) }
    }
    pub(crate) fn draw(&self) -> Result<Vec<[u8; 4]>> {
        let mut pixels = vec![[0u8; 4]; self.width as usize * self.height as usize];
        // SAFETY: the shader synthesizes all three vertices without a VBO.
        // RGBA8 occupies four aligned bytes at each output pixel.
        unsafe {
            glDrawArrays(4, 0, 3);
            glReadPixels(
                0,
                0,
                self.width,
                self.height,
                0x1908,
                0x1401,
                pixels.as_mut_ptr().cast(),
            );
        }
        checked()?;
        let width = self.width as usize;
        for y in 0..self.height as usize / 2 {
            let (lo, hi) = pixels.split_at_mut((self.height as usize - 1 - y) * width);
            lo[y * width..(y + 1) * width].swap_with_slice(&mut hi[..width]);
        }
        Ok(pixels)
    }
}

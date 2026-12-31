//! One private offscreen CGL context per clip. All GL names are scoped to
//! this unshared context and released with it, including on early returns.
use super::{
    geometry::{deform, Kind, World},
    Result, HEIGHT, WIDTH,
};
use glam::DMat4;
pub(crate) mod optics;
use std::{
    ffi::{c_void, CStr},
    ptr,
};

const W: i32 = WIDTH as i32;
const H: i32 = HEIGHT as i32;
const ARRAY: u32 = 0x8892;
const ELEMENT: u32 = 0x8893;
const FRAMEBUFFER: u32 = 0x8d40;
const RENDERBUFFER: u32 = 0x8d41;
const COLOR_DEPTH: u32 = 0x4000 | 0x0100;
const VERTEX: &CStr = c"#version 330
uniform mat4 model;
uniform mat4 lens;
layout(location=0) in vec3 pos;
out vec3 world;
void main() {
    vec4 p = model * vec4(pos, 1.0);
    world = p.xyz;
    gl_Position = lens * p;
}";
const FRAGMENT: &CStr = c"#version 330
uniform vec3 color;
uniform float tag;
uniform float level;
in vec3 world;
out vec4 frag;
void main() {
    vec3 n = normalize(cross(dFdx(world), dFdy(world)));
    float light = 0.35 + 0.7 * max(dot(n, normalize(vec3(-0.41, -0.48, 0.77))), 0.0);
    frag = vec4(sqrt(clamp(color * light * level, 0.0, 1.0)), tag);
}";

type Handle = *mut c_void;
#[link(name = "OpenGL", kind = "framework")]
unsafe extern "C" {
    fn CGLChoosePixelFormat(attributes: *const i32, fmt: *mut Handle, n: *mut i32) -> i32;
    fn CGLDestroyPixelFormat(fmt: Handle) -> i32;
    fn CGLCreateContext(fmt: Handle, share: Handle, ctx: *mut Handle) -> i32;
    fn CGLDestroyContext(ctx: Handle) -> i32;
    fn CGLGetCurrentContext() -> Handle;
    fn CGLSetCurrentContext(ctx: Handle) -> i32;
    fn glGetError() -> u32;
    fn glCreateProgram() -> u32;
    fn glCreateShader(kind: u32) -> u32;
    fn glShaderSource(shader: u32, count: i32, src: *const *const i8, lens: *const i32);
    fn glCompileShader(shader: u32);
    fn glGetShaderiv(shader: u32, name: u32, val: *mut i32);
    fn glGetShaderInfoLog(shader: u32, n: i32, len: *mut i32, msg: *mut i8);
    fn glAttachShader(program: u32, shader: u32);
    fn glLinkProgram(program: u32);
    fn glGetProgramiv(program: u32, name: u32, val: *mut i32);
    fn glUseProgram(program: u32);
    fn glGetUniformLocation(program: u32, name: *const i8) -> i32;
    fn glUniform1f(loc: i32, x: f32);
    fn glUniform3f(loc: i32, x: f32, y: f32, z: f32);
    fn glUniformMatrix4fv(loc: i32, count: i32, transpose: u8, values: *const f32);
    fn glGenBuffers(n: i32, out: *mut u32);
    fn glBindBuffer(target: u32, name: u32);
    fn glBufferData(target: u32, size: isize, data: *const c_void, usage: u32);
    fn glGenVertexArrays(n: i32, out: *mut u32);
    fn glBindVertexArray(name: u32);
    fn glEnableVertexAttribArray(i: u32);
    fn glVertexAttribPointer(
        i: u32,
        size: i32,
        ty: u32,
        normalized: u8,
        stride: i32,
        p: *const c_void,
    );
    fn glGenFramebuffers(n: i32, out: *mut u32);
    fn glBindFramebuffer(target: u32, obj: u32);
    fn glGenRenderbuffers(n: i32, out: *mut u32);
    fn glBindRenderbuffer(target: u32, obj: u32);
    fn glRenderbufferStorage(target: u32, format: u32, w: i32, h: i32);
    fn glFramebufferRenderbuffer(target: u32, slot: u32, ty: u32, buffer: u32);
    fn glCheckFramebufferStatus(target: u32) -> u32;
    fn glBlitFramebuffer(
        x0: i32,
        y0: i32,
        x1: i32,
        y1: i32,
        u0: i32,
        v0: i32,
        u1: i32,
        v1: i32,
        mask: u32,
        filter: u32,
    );
    fn glEnable(name: u32);
    fn glViewport(x: i32, y: i32, w: i32, h: i32);
    fn glClearColor(r: f32, g: f32, b: f32, a: f32);
    fn glClear(mask: u32);
    fn glDrawElements(mode: u32, n: i32, ty: u32, indices: *const c_void);
    fn glReadPixels(x: i32, y: i32, w: i32, h: i32, format: u32, ty: u32, pixels: *mut c_void);
}

struct Context {
    ctx: Handle,
    previous: Handle,
}
impl Context {
    fn new() -> Result<Self> {
        // SAFETY: all output pointers are to live locals. A null-terminated
        // CGL attribute array requests the macOS 4.1 core profile.
        unsafe {
            let (mut fmt, mut n, mut ctx) = (ptr::null_mut(), 0, ptr::null_mut());
            let attributes = [99, 0x4100, 73, 96, 0];
            if CGLChoosePixelFormat(attributes.as_ptr(), &mut fmt, &mut n) != 0 || fmt.is_null() {
                return Err("no accelerated CGL 4.1 pixel format".into());
            }
            let status = CGLCreateContext(fmt, ptr::null_mut(), &mut ctx);
            CGLDestroyPixelFormat(fmt);
            if status != 0 || ctx.is_null() {
                return Err("could not create a Lead review context".into());
            }
            let context = Self {
                ctx,
                previous: CGLGetCurrentContext(),
            };
            if CGLSetCurrentContext(ctx) != 0 {
                return Err("could not make CGL current".into());
            }
            Ok(context)
        }
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: we only destroy the unshared context we created here.
        unsafe {
            CGLSetCurrentContext(self.previous);
            CGLDestroyContext(self.ctx);
        }
    }
}

fn checked() -> Result<()> {
    // SAFETY: the context is current on this thread for the entire pass.
    let code = unsafe { glGetError() };
    if code == 0 {
        Ok(())
    } else {
        Err(format!("OpenGL review failed with {code:#x}"))
    }
}

fn program() -> Result<u32> {
    compile(VERTEX, FRAGMENT)
}
fn compile(vertex: &CStr, fragment: &CStr) -> Result<u32> {
    // SAFETY: both shader strings and their pointers remain valid through
    // glShaderSource. The log buffer has room for the specified byte count.
    unsafe {
        let program = glCreateProgram();
        let mut ok = 0;
        for (kind, code) in [(0x8B31, vertex), (0x8B30, fragment)] {
            let shader = glCreateShader(kind);
            glShaderSource(shader, 1, &code.as_ptr(), ptr::null());
            glCompileShader(shader);
            glGetShaderiv(shader, 0x8B81, &mut ok);
            if ok != 1 {
                let mut log = [0_u8; 2048];
                glGetShaderInfoLog(shader, 2048, ptr::null_mut(), log.as_mut_ptr().cast());
                return Err(String::from_utf8_lossy(&log).trim_end_matches('\0').into());
            }
            glAttachShader(program, shader);
        }
        glLinkProgram(program);
        glGetProgramiv(program, 0x8B82, &mut ok);
        if ok != 1 {
            return Err("OpenGL review shader linking failed".into());
        }
        glUseProgram(program);
        Ok(program)
    }
}

fn target() -> Result<u32> {
    framebuffer(W, H)
}
fn framebuffer(width: i32, height: i32) -> Result<u32> {
    // SAFETY: names are generated for the current context, one object at a
    // time. Both attachments have the fixed capture dimensions.
    unsafe {
        let mut id = 0;
        glGenFramebuffers(1, &mut id);
        glBindFramebuffer(FRAMEBUFFER, id);
        for (slot, format) in [(0x8ce0, 0x8058), (0x8d00, 0x81a6)] {
            // RGBA8 and depth24
            let mut buffer = 0;
            glGenRenderbuffers(1, &mut buffer);
            glBindRenderbuffer(RENDERBUFFER, buffer);
            glRenderbufferStorage(RENDERBUFFER, format, width, height);
            glFramebufferRenderbuffer(FRAMEBUFFER, slot, RENDERBUFFER, buffer);
        }
        if glCheckFramebufferStatus(FRAMEBUFFER) != 0x8cd5 {
            return Err("incomplete OpenGL framebuffer".into());
        }
        Ok(id)
    }
}

struct Object {
    vao: u32,
    buffer: u32,
    count: i32,
}
fn upload<T>(target: u32, data: &[T]) {
    // SAFETY: only slices of u32 or [f32;3] are passed. OpenGL copies the
    // supplied number of contiguous bytes during this call.
    unsafe {
        glBufferData(
            target,
            std::mem::size_of_val(data) as isize,
            data.as_ptr().cast(),
            0x88e4,
        )
    }
}

pub(super) struct Pass<'a> {
    _context: Context,
    world: &'a World,
    model: i32,
    tag: i32,
    color: i32,
    base: u32,
    image: u32,
    objects: Vec<Object>,
    points: Vec<[f32; 3]>,
}

impl<'a> Pass<'a> {
    pub fn new(world: &'a World, lens: DMat4, level: f32) -> Result<Self> {
        let context = Context::new()?;
        let shader = program()?;
        let location = |name: &CStr| {
            // SAFETY: this is a valid linked shader and a terminated C string.
            unsafe { glGetUniformLocation(shader, name.as_ptr()) }
        };
        let image = target()?;
        let base = target()?;
        let mut pass = Self {
            _context: context,
            world,
            model: location(c"model"),
            tag: location(c"tag"),
            color: location(c"color"),
            base,
            image,
            objects: Vec::new(),
            points: Vec::new(),
        };
        // SAFETY: the VAOs record a zero-offset xyz buffer and u32 element
        // array. The USD reader bounds-checks indices against each vertex array.
        unsafe {
            glUniformMatrix4fv(
                location(c"lens"),
                1,
                0,
                lens.as_mat4().to_cols_array().as_ptr(),
            );
            glUniform1f(location(c"level"), level);
            glViewport(0, 0, W, H);
            glEnable(0x0B71);
            glClearColor(0.67, 0.77, 0.90, 0.);
            glClear(COLOR_DEPTH);
            for (i, mesh) in world.models.iter().enumerate() {
                let (mut vao, mut buffer, mut elements) = (0, 0, 0);
                glGenVertexArrays(1, &mut vao);
                glBindVertexArray(vao);
                glGenBuffers(1, &mut buffer);
                glBindBuffer(ARRAY, buffer);
                upload(ARRAY, &mesh.points);
                glEnableVertexAttribArray(0);
                glVertexAttribPointer(0, 3, 0x1406, 0, 0, ptr::null());
                glGenBuffers(1, &mut elements);
                glBindBuffer(ELEMENT, elements);
                upload(ELEMENT, &mesh.indices);
                let count = i32::try_from(mesh.indices.len()).map_err(|_| "mesh too large")?;
                pass.objects.push(Object { vao, buffer, count });
                if let Kind::Venue(model) = mesh.kind {
                    pass.draw(i, model);
                }
            }
        }
        checked()?;
        Ok(pass)
    }
    fn draw(&self, i: usize, model: DMat4) {
        let mesh = &self.world.models[i];
        let object = &self.objects[i];
        // SAFETY: 16 contiguous matrix entries. Element pointer is byte
        // offset zero in the VAO's bound index buffer.
        unsafe {
            glBindVertexArray(object.vao);
            glUniformMatrix4fv(self.model, 1, 0, model.as_mat4().to_cols_array().as_ptr());
            glUniform3f(self.color, mesh.color.x, mesh.color.y, mesh.color.z);
            glUniform1f(self.tag, mesh.tag as f32 / 255.);
            glDrawElements(4, object.count, 0x1405, ptr::null());
        }
    }
    pub fn sharp(
        &mut self,
        tick: f64,
        tool: DMat4,
        ball: DMat4,
        rgba: &mut [[u8; 4]],
    ) -> Result<()> {
        if rgba.len() != WIDTH * HEIGHT {
            return Err("expected full-size RGBA readback".into());
        }
        let skin = self.world.skin(tick)?;
        // SAFETY: both buffers have the same color and depth formats.
        unsafe {
            glBindFramebuffer(0x8ca8, self.base);
            glBindFramebuffer(0x8ca9, self.image);
            glBlitFramebuffer(0, 0, W, H, 0, 0, W, H, COLOR_DEPTH, 0x2600);
            glBindFramebuffer(FRAMEBUFFER, self.image);
        }
        for (i, mesh) in self.world.models.iter().enumerate() {
            let model = match mesh.kind {
                Kind::Venue(_) => continue,
                Kind::Ball => ball,
                Kind::Tool => tool,
                Kind::Skinned(_) => {
                    deform(mesh, &skin, &mut self.points);
                    // SAFETY: skinning preserves vertex count and layout.
                    unsafe {
                        glBindBuffer(ARRAY, self.objects[i].buffer);
                    }
                    upload(ARRAY, &self.points);
                    self.world.mount
                }
            };
            self.draw(i, model);
        }
        // SAFETY: W*H tightly packed four-byte pixels, checked above.
        unsafe {
            glReadPixels(0, 0, W, H, 0x1908, 0x1401, rgba.as_mut_ptr().cast());
        }
        checked()
    }
}

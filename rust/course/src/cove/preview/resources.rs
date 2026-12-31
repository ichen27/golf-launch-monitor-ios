use super::*;
use glow as gl;
const DEPTH: &str = r"#version 330
uniform mat4 projection;
layout(location=0) in vec3 xyz;
layout(location=3) in mat4 model;
void main(){gl_Position=projection * model * vec4(xyz,1.);}";
const PLATE: &str = r"#version 330
void main(){
    vec2 v=vec2((gl_VertexID<<1)&2,gl_VertexID&2);
    gl_Position=vec4(2.*v-1.,.999999,1.);
}";
const COPY: &str = r"#version 330
uniform sampler2D plate;
out vec4 rgb;
void main(){rgb=texelFetch(plate,ivec2(gl_FragCoord.xy),0);}";

pub(super) struct Programs {
    pub main: Program,
    pub depth: Program,
    pub plate: Program,
}
impl Programs {
    pub unsafe fn new(g: &Context) -> Result<Self> {
        let compile = |v: &str, f: &str| -> Result<Program> {
            let p = g.create_program()?;
            for (kind, s) in [(gl::VERTEX_SHADER, v), (gl::FRAGMENT_SHADER, f)] {
                let shader = g.create_shader(kind)?;
                g.shader_source(shader, s);
                g.compile_shader(shader);
                if !g.get_shader_compile_status(shader) {
                    return Err(g.get_shader_info_log(shader).into());
                }
                g.attach_shader(p, shader);
                g.delete_shader(shader);
            }
            g.link_program(p);
            if !g.get_program_link_status(p) {
                return Err(g.get_program_info_log(p).into());
            }
            Ok(p)
        };
        Ok(Self {
            main: compile(
                include_str!("look.vert"),
                include_str!("../../../../../studies/cove/look.frag"),
            )?,
            depth: compile(DEPTH, "#version 330\nvoid main(){}")?,
            plate: compile(PLATE, COPY)?,
        })
    }
}
unsafe fn framebuffer(g: &Context, w: i32, h: i32, samples: i32) -> Result<Framebuffer> {
    let target = g.create_framebuffer()?;
    g.bind_framebuffer(gl::FRAMEBUFFER, Some(target));
    for (binding, format) in [
        (gl::COLOR_ATTACHMENT0, gl::RGBA8),
        (gl::DEPTH_ATTACHMENT, gl::DEPTH_COMPONENT24),
    ] {
        let render = g.create_renderbuffer()?;
        g.bind_renderbuffer(gl::RENDERBUFFER, Some(render));
        g.renderbuffer_storage_multisample(gl::RENDERBUFFER, samples, format, w, h);
        g.framebuffer_renderbuffer(gl::FRAMEBUFFER, binding, gl::RENDERBUFFER, Some(render));
    }
    check_buffer(g)?;
    Ok(target)
}
unsafe fn check_buffer(g: &Context) -> Result<()> {
    let status = g.check_framebuffer_status(gl::FRAMEBUFFER);
    if status != gl::FRAMEBUFFER_COMPLETE {
        return Err(format!("Incomplete framebuffer {status:x}").into());
    }
    Ok(())
}
pub(super) struct Targets {
    pub view: Framebuffer,
    pub flat: Framebuffer,
    pub shadow: Framebuffer,
    pub plate: Texture,
    pub empty: gl::VertexArray,
}
impl Targets {
    pub unsafe fn new(g: &Context, w: i32, h: i32) -> Result<Self> {
        let view = framebuffer(g, w, h, 4)?;
        let flat = framebuffer(g, w, h, 0)?;
        let shadow = g.create_framebuffer()?;
        g.bind_framebuffer(gl::FRAMEBUFFER, Some(shadow));
        g.active_texture(gl::TEXTURE4);
        let depth = g.create_texture()?;
        g.bind_texture(gl::TEXTURE_2D, Some(depth));
        g.tex_image_2d(
            gl::TEXTURE_2D,
            0,
            gl::DEPTH_COMPONENT24 as i32,
            4096,
            4096,
            0,
            gl::DEPTH_COMPONENT,
            gl::FLOAT,
            gl::PixelUnpackData::Slice(None),
        );
        for (k, v) in [
            (gl::TEXTURE_MAG_FILTER, gl::LINEAR),
            (gl::TEXTURE_MIN_FILTER, gl::LINEAR),
            (gl::TEXTURE_WRAP_S, gl::CLAMP_TO_EDGE),
            (gl::TEXTURE_WRAP_T, gl::CLAMP_TO_EDGE),
            (gl::TEXTURE_COMPARE_MODE, gl::COMPARE_REF_TO_TEXTURE),
            (gl::TEXTURE_COMPARE_FUNC, gl::LEQUAL),
        ] {
            g.tex_parameter_i32(gl::TEXTURE_2D, k, v as i32);
        }
        g.framebuffer_texture_2d(
            gl::FRAMEBUFFER,
            gl::DEPTH_ATTACHMENT,
            gl::TEXTURE_2D,
            Some(depth),
            0,
        );
        g.draw_buffer(gl::NONE);
        g.read_buffer(gl::NONE);
        check_buffer(g)?;
        Ok(Self {
            view,
            flat,
            shadow,
            plate: g.create_texture()?,
            empty: g.create_vertex_array()?,
        })
    }
}
pub(super) unsafe fn upload(g: &Context, slot: u32, texture: Texture, img: &RgbImage) {
    g.active_texture(gl::TEXTURE0 + slot);
    g.bind_texture(gl::TEXTURE_2D, Some(texture));
    let flip = image::imageops::flip_vertical(img);
    g.tex_image_2d(
        gl::TEXTURE_2D,
        0,
        gl::RGB8 as i32,
        img.width() as i32,
        img.height() as i32,
        0,
        gl::RGB,
        gl::UNSIGNED_BYTE,
        gl::PixelUnpackData::Slice(Some(flip.as_raw())),
    );
    g.tex_parameter_i32(gl::TEXTURE_2D, gl::TEXTURE_MIN_FILTER, gl::LINEAR as i32);
    if slot != 5 {
        g.generate_mipmap(gl::TEXTURE_2D);
        g.tex_parameter_i32(
            gl::TEXTURE_2D,
            gl::TEXTURE_MIN_FILTER,
            gl::LINEAR_MIPMAP_LINEAR as i32,
        );
        if g.supported_extensions()
            .contains("GL_EXT_texture_filter_anisotropic")
        {
            g.tex_parameter_f32(gl::TEXTURE_2D, 0x84fe, 8.);
        }
    }
}
pub(super) unsafe fn textures(g: &Context, programs: &Programs, folder: &Path) -> Result<()> {
    g.use_program(Some(programs.plate));
    g.uniform_1_i32(g.get_uniform_location(programs.plate, "plate").as_ref(), 5);
    g.use_program(Some(programs.main));
    let mut rng = crate::random::Rng::new(8902);
    for (i, name) in ["sky", "fair", "detail", "grain"].iter().enumerate() {
        let img = match i {
            0 => image::open(folder.join("Sky.jpg"))?.into_rgb8(),
            1 => image::open(folder.join("Ground.jpg"))?.into_rgb8(),
            2 => image::open(
                crate::repo().join("Unity/Assets/CoastalKit/Generated/Textures/Ryegrass.png"),
            )?
            .into_rgb8(),
            _ => {
                let mut image = RgbImage::new(256, 256);
                for word in image.as_mut().as_chunks_mut::<4>().0 {
                    word.copy_from_slice(&rng.draw().to_le_bytes());
                }
                image
            }
        };
        upload(g, i as u32, g.create_texture()?, &img);
        g.uniform_1_i32(
            g.get_uniform_location(programs.main, name).as_ref(),
            i as i32,
        );
    }
    g.uniform_1_i32(g.get_uniform_location(programs.main, "shade").as_ref(), 4);
    g.uniform_3_f32_slice(
        g.get_uniform_location(programs.main, "sun").as_ref(),
        &sun().as_vec3().to_array(),
    );
    Ok(())
}
pub(super) struct Batch {
    pub vao: gl::VertexArray,
    pub instances: gl::Buffer,
    pub count: i32,
    pub center: Vec3,
    pub radius: f32,
}
fn bytes<T: Copy>(v: &[T]) -> &[u8] {
    // SAFETY: private callers use contiguous arrays of f32 or u32 only,
    // with no padding. The immutable bytes cannot outlive the source slice.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v)) }
}
impl Batch {
    pub unsafe fn new(g: &Context, m: &Mesh) -> Result<Self> {
        if !m.validate() {
            return Err("Invalid preview mesh".into());
        }
        let mut norm = vec![Vec3::ZERO; m.points.len()];
        let faces = m
            .faces
            .iter()
            .map(|f| {
                let [a, b, c] = f.map(|i| m.points[i as usize]);
                (b - a).cross(c - a)
            })
            .collect::<Vec<_>>();
        for k in 0..3 {
            for (f, &v) in m.faces.iter().zip(&faces) {
                norm[f[k] as usize] += v;
            }
        }
        let mut data = Vec::with_capacity(9 * m.points.len());
        for ((p, c), n) in m.points.iter().zip(&m.colors).zip(norm) {
            data.extend(p.to_array());
            data.extend(c.to_array());
            data.extend((n / n.length().max(1e-16)).to_array());
        }
        let vao = g.create_vertex_array()?;
        g.bind_vertex_array(Some(vao));
        g.bind_buffer(gl::ARRAY_BUFFER, Some(g.create_buffer()?));
        g.buffer_data_u8_slice(gl::ARRAY_BUFFER, bytes(&data), gl::STATIC_DRAW);
        g.bind_buffer(gl::ELEMENT_ARRAY_BUFFER, Some(g.create_buffer()?));
        g.buffer_data_u8_slice(gl::ELEMENT_ARRAY_BUFFER, bytes(&m.faces), gl::STATIC_DRAW);
        for i in 0..3 {
            g.enable_vertex_attrib_array(i);
            g.vertex_attrib_pointer_f32(i, 3, gl::FLOAT, false, 36, 12 * i as i32);
        }
        let instances = g.create_buffer()?;
        g.bind_buffer(gl::ARRAY_BUFFER, Some(instances));
        for i in 0..4 {
            g.enable_vertex_attrib_array(3 + i);
            g.vertex_attrib_pointer_f32(3 + i, 4, gl::FLOAT, false, 64, 16 * i as i32);
            g.vertex_attrib_divisor(3 + i, 1);
        }
        let (lo, hi) = m.bounds();
        Ok(Self {
            vao,
            instances,
            count: (3 * m.faces.len()).try_into()?,
            center: m.points.iter().sum::<Vec3>() / m.points.len() as f32,
            radius: (hi - lo).max_element() * 0.83,
        })
    }
    pub unsafe fn draw(&self, g: &Context, models: &[Mat4]) {
        if models.is_empty() {
            return;
        }
        let values = models.iter().map(|m| m.to_cols_array()).collect::<Vec<_>>();
        g.bind_vertex_array(Some(self.vao));
        g.bind_buffer(gl::ARRAY_BUFFER, Some(self.instances));
        g.buffer_data_u8_slice(gl::ARRAY_BUFFER, bytes(&values), gl::DYNAMIC_DRAW);
        g.draw_elements_instanced(
            gl::TRIANGLES,
            self.count,
            gl::UNSIGNED_INT,
            0,
            models.len() as i32,
        );
    }
}

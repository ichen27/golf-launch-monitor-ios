//! The archive shader stores distance in metres in alpha and -1 for the
//! projected shadow. Its texture therefore needs a signed floating format.
use super::*;
use crate::venue::omni_render::{golfer, whole::player::Player};

unsafe extern "C" {
    fn glDisable(capability: u32);
    fn glFramebufferTexture2D(
        target: u32,
        attachment: u32,
        tex_target: u32,
        texture: u32,
        level: i32,
    );
}
pub(super) struct BodyMap {
    shader: u32,
    framebuffer: u32,
    vao: u32,
    vertex: u32,
    count: i32,
    output: u32,
    quad: u32,
}
fn indices() -> Vec<u32> {
    let mut triangles = Vec::new();
    let mut first = 0;
    for n in golfer::LENGTHS {
        for i in first..first + n - 1 {
            for j in 0..20 {
                let a = (i * 20 + j) as u32;
                let b = (i * 20 + (j + 1) % 20) as u32;
                triangles.extend([a, b, a + 20, b, b + 20, a + 20]);
            }
        }
        first += n;
    }
    triangles
}
impl BodyMap {
    pub(super) fn new(width: i32, height: i32, output: u32, quad: u32) -> Result<Self> {
        let vert = CString::new(include_str!("player.vert")).map_err(|e| e.to_string())?;
        let frag = CString::new(include_str!("player.frag")).map_err(|e| e.to_string())?;
        let shader = compile(&vert, &frag)?;
        let (mut framebuffer, mut depth, mut tex, mut vao, mut vertex, mut elements) =
            (0, 0, 0, 0, 0, 0);
        let triangles = indices();
        // SAFETY: this renderer's isolated CGL context owns every object.
        // Locations match player.vert and all attribute offsets are inside a
        // ten-float vertex. The texture is not sampled during its draw pass.
        unsafe {
            glGenFramebuffers(1, &mut framebuffer);
            glBindFramebuffer(FRAMEBUFFER, framebuffer);
            glGenRenderbuffers(1, &mut depth);
            glBindRenderbuffer(RENDERBUFFER, depth);
            glRenderbufferStorage(RENDERBUFFER, 0x81a6, width, height);
            glFramebufferRenderbuffer(FRAMEBUFFER, 0x8d00, RENDERBUFFER, depth);
            glActiveTexture(0x84c1);
            glGenTextures(1, &mut tex);
            glBindTexture(0x0de1, tex);
            glTexParameteri(0x0de1, 0x2801, 0x2600);
            glTexParameteri(0x0de1, 0x2800, 0x2600);
            glTexImage2D(
                0x0de1,
                0,
                0x881a,
                width,
                height,
                0,
                0x1908,
                0x1406,
                ptr::null(),
            );
            glFramebufferTexture2D(FRAMEBUFFER, 0x8ce0, 0x0de1, tex, 0);
            glActiveTexture(0x84c0);
            if glCheckFramebufferStatus(FRAMEBUFFER) != 0x8cd5 {
                return Err("incomplete body framebuffer".into());
            }
            glGenVertexArrays(1, &mut vao);
            glBindVertexArray(vao);
            glGenBuffers(1, &mut vertex);
            glBindBuffer(ARRAY, vertex);
            for (i, d) in [3, 3, 3, 1].into_iter().enumerate() {
                glEnableVertexAttribArray(i as u32);
                glVertexAttribPointer(i as u32, d, 0x1406, 0, 40, (i * 12) as *const c_void);
            }
            glGenBuffers(1, &mut elements);
            glBindBuffer(ELEMENT, elements);
            upload(ELEMENT, &triangles);
        }
        checked()?;
        Ok(Self {
            shader,
            framebuffer,
            vao,
            vertex,
            count: triangles.len() as i32,
            output,
            quad,
        })
    }
}
impl Raster {
    pub(crate) fn draw_player(
        &self,
        eye: DVec3,
        camera: DMat3,
        focal: f64,
        mesh: &Player,
    ) -> Result<()> {
        self.bind()?;
        let map = self.player.as_ref().ok_or("missing whole-swing shader")?;
        let n: usize = golfer::LENGTHS.iter().sum();
        if mesh.ends != golfer::endpoints()
            || mesh.points.len() != n
            || mesh.normals.len() != n
            || mesh.paints.len() != n
        {
            return Err("invalid whole-swing vertex count".into());
        }
        let mut data = Vec::with_capacity(n * 20);
        for ((row, normals), &[r, g, b, c]) in
            mesh.points.iter().zip(&mesh.normals).zip(&mesh.paints)
        {
            for (p, normal) in row.iter().zip(normals) {
                let [x, y, z] = p.as_vec3().to_array();
                let [u, v, w] = normal.as_vec3().to_array();
                data.push([x, y, z, u, v, w, r, g, b, c]);
            }
        }
        if !data.iter().flatten().all(|x| x.is_finite()) {
            return Err("invalid player mesh".into());
        }
        let eye = eye.as_vec3().to_array();
        let camera = camera.as_mat3().to_cols_array();
        // SAFETY: all pointer operands survive the calls, the index buffer
        // addresses only the checked mesh and both passes share its depth.
        unsafe {
            glUseProgram(map.shader);
            let uniform = |s: &CStr| glGetUniformLocation(map.shader, s.as_ptr());
            glUniform3fv(uniform(c"eye"), 1, eye.as_ptr());
            glUniformMatrix3fv(uniform(c"camera"), 1, 0, camera.as_ptr());
            glUniform2f(
                uniform(c"scale"),
                2. * focal as f32 / self.width as f32,
                2. * focal as f32 / self.height as f32,
            );
            glBindFramebuffer(FRAMEBUFFER, map.framebuffer);
            glBindVertexArray(map.vao);
            glBindBuffer(ARRAY, map.vertex);
            upload(ARRAY, &data);
            glClearColor(0., 0., 0., 0.);
            glClear(COLOR_DEPTH);
            glEnable(0x0b71);
            for shadow in [0, 1] {
                glUniform1i(uniform(c"shadow"), shadow);
                glDrawElements(4, map.count, 0x1405, ptr::null());
            }
            glDisable(0x0b71);
            glBindFramebuffer(FRAMEBUFFER, map.output);
            glBindVertexArray(map.quad);
            glUseProgram(self.shader);
        }
        self.int(c"bodyMap", 1);
        checked()
    }
}

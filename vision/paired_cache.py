"""Cache the stationary background. The unmodified ray tracer still shades the moving regions."""

from pathlib import Path

import numpy as np

import vision.scene as scene

# The bounds include shaft, ball/head motion within the whole shutter and soft shadows.
# Static scenes use one time sample with moving objects removed.
ACCEL = """
uniform bool cached;
uniform sampler2D cacheTex;
float raydist(vec3 d, vec3 pt) {
    vec3 v=pt-eye;
    vec3 delta=v-max(0.,dot(v,d))*d;
    return length(delta);
}
bool nearMotion(vec3 d) {
    float dh=max(distance(heads[1],heads[0]),distance(heads[1],heads[2]));
    float db=max(distance(centers[1],centers[0]),distance(centers[1],centers[2]));
    if(raydist(d,centers[1])<R+.004+db || raydist(d,heads[1])<.12+dh) return true;
    vec3 a=heads[1]-faces[1][1]*(club==0?.046:.041)-faces[1][0]*.011;
    vec3 u=axes[1]-d*dot(axes[1],d);
    float s=clamp(dot(eye-a,u)/max(.0000001,dot(u,u)),0.,max(shaftLength,1.14));
    if (raydist(d,a+s*axes[1])<.02+dh*1.1) return true;
    if (d.z<0.) {
        vec2 g=eye.xy-d.xy*(eye.z/d.z);
        if(distance(g,heads[1].xy+vec2(.36,.28)*heads[1].z)<.188+1.12*dh) return true;
        if(distance(g,centers[1].xy+vec2(.36,.28)*centers[1].z)<.19+1.12*db) return true;
    }
    return false;
}
"""


class Empty:
    def __init__(self, s):
        self.__dict__.update(s.__dict__)

    def pose(self, t):
        return (
            np.array([100.0, 100.0, 20.0]),
            np.eye(3),
            np.array([110.0, 110.0, 20.0]),
            np.eye(3),
            np.array([0.0, 0.0, 1.0]),
        )


class CacheRenderer(scene.Renderer):
    def __init__(self):
        super().__init__(960, 540, detailed=True)
        frag = Path(scene.__file__).with_name("optics.frag").read_text()
        frag = frag.replace("void main(){", ACCEL + "\nvoid main(){").replace(
            "float rowTime=scan",
            "if(cached && !nearMotion(d)){rgba=texelFetch(cacheTex,ivec2(gl_FragCoord.xy),0);return;}\n    float rowTime=scan",
        )
        self.program = self.ctx.program(
            vertex_shader="""#version 330
        void main(){
        vec2 p=vec2(gl_VertexID==1?3.:-1.,gl_VertexID==2?3.:-1.);
        gl_Position=vec4(p,0.,1.);}""",
            fragment_shader=frag,
        )
        self.vao = self.ctx.vertex_array(self.program, [])
        self.program["cacheTex"].value = 1
        self.targets = {}
        for size in [(960, 540), (464, 192)]:
            tex = self.ctx.texture(size, 4)
            self.targets[size] = (self.ctx.simple_framebuffer(size, components=4), tex)

    def setupcam(self, cam, sw, t, off):
        self.size = (464, 192) if cam.height > cam.width else (960, 540)
        self.target, tex = self.targets[self.size]
        tex.use(1)
        self.program["sideways"].value = cam.height > cam.width
        self.program["cached"].value = False
        rgb, mask = self.frame(
            cam, Empty(sw), 0, t.inside, t.seed, t.exposure, 1, crop=off
        )
        tex.write(self.target.read(components=4, alignment=1))
        self.program["cached"].value = True
        return rgb

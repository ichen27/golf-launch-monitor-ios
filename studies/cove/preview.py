"""Lightweight OpenGL look development for the portable meshes. No Unreal runtime."""

from collections import defaultdict
from pathlib import Path

import moderngl as gl
import numpy as np
from PIL import Image

from course import ASSETS, globe, transform

HERE = Path(__file__).parent
VERT = """#version 330
uniform mat4 projection;
in vec3 xyz, col, norm;
in mat4 model;
out vec3 tint, pos, normal;
void main(){
    pos=(model*vec4(xyz,1.)).xyz;
    normal=mat3(model)*norm;
    tint=col;
    gl_Position=projection * vec4(pos,1.);
}"""
DEPTH = """#version 330
uniform mat4 projection;
in vec3 xyz;
in mat4 model;
void main(){gl_Position=projection * model * vec4(xyz,1.);}
"""
SUN = np.array([-0.58, 0.74, -0.34])
SUN /= np.linalg.norm(SUN)


def unit(x):
    return x / np.linalg.norm(x)


def project(pose, aspect):
    eye, aim = np.array(pose["eye"]), np.array(pose["aim"])
    front = unit(aim - eye)
    side = unit(np.cross([0, 1, 0], front))
    up = np.cross(front, side)
    focal = 1 / np.tan(np.radians(pose["fov"]) / 2)
    mat = np.array([side * focal / aspect, up * focal, front * 1.00001, front])
    last = -mat @ eye
    last[2] -= 0.016
    return np.column_stack([mat, last])


def sun_camera(center, span):
    side = unit(np.cross([0, 1, 0], SUN))
    up = np.cross(side, SUN)
    m = np.eye(4)
    m[:3, :3] = np.array([side, up, -SUN]) / span
    m[:3, 3] = -m[:3, :3] @ center
    return m


def normals(points, faces):
    a, b, c = points[faces].transpose(1, 0, 2)
    norm = np.cross(b - a, c - a)
    n = np.zeros_like(points)
    for t in faces.T:
        np.add.at(n, t, norm)
    return n / np.maximum(1e-16, np.linalg.norm(n, axis=1)[:, None])


class Scene:
    def __init__(self, finishes, meshes, size=(1280, 720), samples=4):
        self.gl = ctx = gl.create_standalone_context(require=330)
        ctx.enable(gl.DEPTH_TEST)
        self.prog = ctx.program(
            vertex_shader=VERT, fragment_shader=(HERE / "look.frag").read_text()
        )
        self.depth = ctx.program(
            vertex_shader=DEPTH, fragment_shader="#version 330\nvoid main(){}"
        )
        self.size = size
        self.view = ctx.simple_framebuffer(size, samples=samples)
        self.flat = ctx.simple_framebuffer(size)
        # Both passes draw the same physical sphere and tube geometry above
        # the course. Unity's explorer supplies clean background frames.
        self.plate = ctx.texture(size, 3)
        self.plate.use(5)
        plate_program = ctx.program(
            vertex_shader="""#version 330
        void main(){
            vec2 v=vec2((gl_VertexID<<1)&2,gl_VertexID&2);
            gl_Position=vec4(2.*v-1.,.999999,1.);
        }""",
            fragment_shader="""#version 330
        uniform sampler2D plate;
        out vec4 rgb;
        void main(){rgb=texelFetch(plate,ivec2(gl_FragCoord.xy),0);}
        """,
        )
        plate_program["plate"] = 5
        self.blit = ctx.vertex_array(plate_program, [])
        self.suntex = ctx.depth_texture((4096, 4096))
        self.suntex.repeat_x = self.suntex.repeat_y = False
        self.sunbuf = ctx.framebuffer(depth_attachment=self.suntex)
        self.textures = []
        rng = np.random.default_rng(8902)
        noise = Image.fromarray(rng.integers(0, 256, size=(256, 256, 3), dtype="u1"))
        grass = ASSETS / "CoastalKit/Generated/Textures/Ryegrass.png"
        for i, (key, src) in enumerate(
            [
                ("sky", finishes / "Sky.jpg"),
                ("fair", finishes / "Ground.jpg"),
                ("detail", grass),
                ("grain", noise),
            ]
        ):
            im = (
                (Image.open(src) if isinstance(src, Path) else src)
                .convert("RGB")
                .transpose(Image.Transpose.FLIP_TOP_BOTTOM)
            )
            tex = ctx.texture(im.size, 3, im.tobytes())
            tex.build_mipmaps()
            tex.anisotropy = 8
            self.textures.append(tex)
            self.prog[key] = i
        self.prog["shade"] = 4
        self.prog["sun"] = tuple(SUN)
        self.cache = {}
        self.paths = {}
        for slug, data in meshes.items():
            self.add(slug, data)
        self.add("sky", globe(1050, "ffffff", 48))
        self.add("trace", self.cylinder())
        self.bounds = {
            k: (p.mean(axis=0), np.ptp(p, axis=0).max() * 0.83)
            for k, (p, f, c) in meshes.items()
        }

    def add(self, slug, data):
        p, f, c = data
        vbo = self.gl.buffer(
            np.column_stack((p, c, normals(p, f))).astype("f").tobytes()
        )
        indices = self.gl.buffer(f.astype("i").tobytes())
        instances = self.gl.buffer(reserve=64 * 2048, dynamic=True)
        both = (instances, "16f/i", "model")
        batch = self.gl.vertex_array(
            self.prog, [(vbo, "3f 3f 3f", "xyz", "col", "norm"), both], indices
        )
        shadow = self.gl.vertex_array(
            self.depth, [(vbo, "3f 24x", "xyz"), both], indices
        )
        self.cache[slug] = (instances, batch, shadow)

    @staticmethod
    def cylinder():
        from course import turned

        return turned([(0.019, 0), (0.019, 1)], "ff512e", 10)

    @staticmethod
    def segment(a, b):
        v = b - a
        t = unit(np.cross([1, 0, 0], v))
        m = np.eye(4)
        m[:3, :3] = np.array([t, v, unit(np.cross(t, v))]).T
        m[:3, 3] = a
        return m

    def stage(self, items, center=(0, 0, 160), span=230):
        self.paths = defaultdict(list)
        for slug, m in items:
            self.paths[slug].append(m)
        self.sunbuf.use()
        self.sunbuf.clear(depth=1)
        light = sun_camera(center, span).T.astype("f").tobytes()
        self.depth["projection"].write(light)
        self.prog["light"].write(light)
        for slug, matrices in self.paths.items():
            if slug not in ("ground", "water", "hills", "ocean", "sky", "trace"):
                self.draw(slug, matrices, True)
        for i, tex in enumerate(self.textures):
            tex.use(i)
        self.suntex.use(4)

    def draw(self, slug, matrices, shadow=False):
        instances, main, depth = self.cache[slug]
        instances.write(np.array(matrices, "f").transpose(0, 2, 1).tobytes())
        if shadow:
            depth.render(instances=len(matrices))
            return
        self.prog["kind"] = {
            "ground": 1,
            "water": 2,
            "ocean": 7,
            "sky": 4,
            "trace": 5,
            "ball": 6,
            "marker": 6,
        }.get(
            slug,
            3
            if slug
            in ("fescue", "broom", "lupine", "pine", "willow", "cypress", "flag")
            else 0,
        )
        main.render(instances=len(matrices))

    def render(self, pose, trail=None, seconds=0, background=None):
        eye = np.array(pose["eye"])
        matrix = project(pose, self.size[0] / self.size[1])
        self.prog["projection"].write(matrix.T.astype("f").tobytes())
        self.prog["seconds"] = seconds
        self.prog["eye"] = tuple(eye)
        self.view.use()
        self.view.clear(0.87, 0.9, 0.94, 1, depth=1)
        if background is not None:
            if background.size != self.size:
                raise ValueError("Reference resolution differs from preview")
            self.plate.write(
                background.convert("RGB")
                .transpose(Image.Transpose.FLIP_TOP_BOTTOM)
                .tobytes()
            )
            self.plate.use(5)
            self.blit.render(vertices=3)
        else:
            self.draw("sky", [transform(*eye)])
        for slug, models in self.paths.items() if background is None else ():
            if len(models) > 6:
                center, radius = self.bounds[slug]
                mats = np.asarray(models)
                loc = mats[:, :3, :3] @ center + mats[:, :3, 3]
                p = loc @ matrix[:, :3].T + matrix[:, 3]
                size = np.linalg.norm(mats[:, :3, :3], axis=1).max(axis=1) * radius
                models = mats[
                    (abs(p[:, 0]) < p[:, 3] + 3 * size)
                    & (abs(p[:, 1]) < p[:, 3] + 4 * size)
                ]
            if len(models):
                self.draw(slug, models)
        if "ball" in pose:
            self.draw("ball", [transform(*pose["ball"])])
        if trail is not None and len(trail) > 1:
            sections = [
                self.segment(a, b)
                for a, b in zip(trail, trail[1:])
                if np.linalg.norm(b - a) > 1e-6
            ]
            if sections:
                self.draw("trace", sections)
        self.gl.copy_framebuffer(self.flat, self.view)
        return Image.frombytes(
            "RGB", self.size, self.flat.read(components=3, alignment=1)
        ).transpose(Image.Transpose.FLIP_TOP_BOTTOM)

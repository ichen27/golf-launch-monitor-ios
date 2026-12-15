"""Depth-tested procedural golfer for the whole-swing camera comparison."""

import numpy as np

from vision.scene import Renderer, unit
from vision.whole_motion import UP, X

VERTEX = """#version 330
in vec3 point,normal,paint;
in float material;
uniform vec3 eye;
uniform mat3 camera;
uniform vec2 scale;
uniform bool shadow;
out vec3 n,color,pos;
out float cloth;
void main(){
    pos=point;
    color=paint;
    n=normal;
    cloth=material;
    vec3 q=pos;
    if(shadow)q=vec3(q.xy+q.z*vec2(.36,.28),.001);
    vec3 local=camera*(q-eye);
    gl_Position=vec4(scale*local.xy,local.z-.1,local.z);
}
"""
FRAGMENT = """#version 330
in vec3 n,color,pos;
in float cloth;
uniform vec3 eye;
uniform bool shadow;
out vec4 rgba;
void main(){
    if(shadow){rgba=vec4(0.,0.,0.,-1.);return;}
    vec3 normal=normalize(n),v=normalize(eye-pos);
    if(dot(normal,v)<0.)normal=-normal;
    vec3 sun=normalize(vec3(-.36,-.28,1.));
    float fill=.72+.29*dot(normal,sun)+.10*max(normal.z,0.);
    float fold=sin(pos.z*96.+normal.x*3.+pos.y*15.)+.4*sin(pos.z*253.+pos.x*7.);
    float rim=pow(1.-max(0.,dot(normal,v)),3.);
    vec3 c=color*(fill+cloth*.024*fold)+vec3(.08,.106,.12)*rim;
    c+=.056*pow(max(0.,dot(normal,normalize(v+sun))),22.);
    rgba=vec4(c,length(eye-pos));
}
"""

SKIN = np.array([0.75, 0.51, 0.37])
PANTS = np.array([0.26, 0.32, 0.38])
WHITE = np.array([0.94, 0.965, 0.96])
NAVY = np.array([0.074, 0.102, 0.145])
STEPS = 20
PHI = np.arange(STEPS) * (2 * np.pi / STEPS)
U, V = np.cos(PHI)[None, :, None], np.sin(PHI)[None, :, None]


class Surface:
    def __init__(self):
        self.strips = []

    def tube(self, a, b, w, h, paint, side=X, cloth=1.0, profile=None):
        shaft = unit(b - a)
        side = side - shaft * (shaft @ side)
        if np.linalg.norm(side) < 0.05:
            side = np.cross(shaft, UP)
        side = unit(side)
        front = np.cross(shaft, side)
        if profile is None:
            profile = [
                (-0.12, 0.02),
                (-0.08, 0.58),
                (0, 0.91),
                (0.15, 1),
                (0.62, 0.94),
                (0.97, 0.79),
                (1.07, 0.53),
                (1.11, 0.02),
            ]
        rows = [(a + (b - a) * t, w * r * side, h * r * front) for t, r in profile]
        self.strips.append((rows, paint, cloth))

    def oval(self, origin, axes, radii, color):
        a, b, c = axes
        rows = [
            (
                origin + c * radii[2] * np.sin(t),
                a * radii[0] * np.cos(t),
                b * radii[1] * np.cos(t),
            )
            for t in np.linspace(-1.565, 1.565, 12)
        ]
        self.strips.append((rows, color, 0.0))

    def data(self):
        rows = []
        colors = []
        starts = []
        ends = []
        for rings, paint, cloth in self.strips:
            starts.append(len(rows))
            rows.extend(rings)
            ends.append(len(rows) - 1)
            colors.extend([[*paint, cloth]] * len(rings))
        centers, a, b = np.asarray(rows)[:, None, :, :].transpose(2, 0, 1, 3)
        points = centers + U * a + V * b
        along = np.roll(points, -1, 0) - np.roll(points, 1, 0)
        along[starts] = points[np.array(starts) + 1] - points[starts]
        along[ends] = points[ends] - points[np.array(ends) - 1]
        normal = np.cross(V * a - U * b, along)
        normal /= np.maximum(np.linalg.norm(normal, axis=2, keepdims=True), 1.0e-10)
        surface = np.empty((*points.shape[:2], 10), dtype="f4")
        surface[:, :, :3] = points
        surface[:, :, 3:6] = normal
        surface[:, :, 6:] = np.array(colors)[:, None, :]
        return surface, ends


def player(j, frames, s, shirt):
    waist, upper, face, left, right = frames
    mesh = Surface()
    p = j["pelvis"]
    trunk = j["chest"] - p

    def panel(levels, paint):
        rings = []
        for t, w, h in levels:
            mix = max(0, min(1, t))
            side, front, _ = waist * (1 - mix) + upper * mix
            rings.append((p + t * trunk, unit(side) * s * w, unit(front) * s * h))
        mesh.strips.append((rings, paint, 1.0))

    panel(
        [
            (-0.22, 0.01, 0.015),
            (-0.17, 0.148, 0.10),
            (-0.04, 0.182, 0.142),
            (0.15, 0.165, 0.126),
        ],
        PANTS,
    )
    panel([(0.11, 0.167, 0.127), (0.18, 0.166, 0.13)], NAVY)
    panel(
        [
            (0.175, 0.162, 0.129),
            (0.20, 0.177, 0.138),
            (0.25, 0.18, 0.14),
            (0.39, 0.166, 0.13),
            (0.63, 0.188, 0.148),
            (0.85, 0.22, 0.14),
            (0.97, 0.22, 0.121),
            (1.06, 0.156, 0.10),
            (1.094, 0.087, 0.085),
            (1.1, 0.023, 0.025),
        ],
        shirt,
    )
    panel(
        [(1.035, 0.116, 0.092), (1.14, 0.095, 0.075), (1.15, 0.084, 0.065)],
        shirt * 0.68,
    )
    head = j["head"]
    mesh.tube(j["chest"], head, 0.069 * s, 0.073 * s, SKIN, cloth=0)
    mesh.oval(head, face, np.array([0.091, 0.10, 0.126]) * s, SKIN)
    mesh.oval(
        j["nose"] - 0.014 * face[2], face, np.array([0.018, 0.022, 0.027]) * s, SKIN
    )
    mesh.oval(
        head - 0.045 * s * face[1] + 0.024 * s * face[2],
        face,
        np.array([0.094, 0.084, 0.097]) * s,
        NAVY * 0.58,
    )
    cap = head + s * 0.074 * face[2]
    mesh.oval(cap, face, np.array([0.106, 0.124, 0.086]) * s, WHITE * 0.93)
    mesh.oval(
        cap + s * (0.116 * face[1] - 0.023 * face[2]),
        face,
        np.array([0.10, 0.096, 0.011]) * s,
        NAVY,
    )
    mesh.oval(
        cap + s * 0.158 * face[2] * 0.55,
        face,
        np.array([0.013, 0.014, 0.006]) * s,
        NAVY,
    )
    for side, ft, sign in [("left", left, 1), ("right", right, -1)]:
        hip, knee, ankle, shoulder, elbow, wrist = (
            j[side + k] for k in ["Hip", "Knee", "Ankle", "Shoulder", "Elbow", "Wrist"]
        )
        mesh.oval(
            head + face[0] * (0.09 * s * sign),
            face,
            np.array([0.016, 0.014, 0.031]) * s,
            SKIN * 0.93,
        )
        mesh.oval(
            head + s * (0.095 * face[1] + 0.034 * sign * face[0] + 0.011 * face[2]),
            face,
            np.array([0.014, 0.006, 0.006]) * s,
            NAVY,
        )
        mesh.tube(
            hip,
            knee,
            0.102 * s,
            0.115 * s,
            PANTS,
            waist[0],
            profile=[
                (-0.13, 0.1),
                (-0.04, 0.95),
                (0.2, 1.02),
                (0.74, 0.82),
                (0.97, 0.78),
                (1.10, 0.6),
                (1.14, 0.1),
            ],
        )
        mesh.tube(
            knee,
            ankle,
            0.077 * s,
            0.089 * s,
            PANTS,
            profile=[
                (-0.1, 0.6),
                (-0.04, 1),
                (0.12, 0.99),
                (0.35, 0.98),
                (0.68, 0.82),
                (0.93, 0.86),
                (0.97, 0.74),
                (0.98, 0.2),
            ],
        )
        shoe = ankle + s * (0.07 * ft[1] - 0.029 * ft[2])
        mesh.oval(
            shoe - 0.022 * s * ft[2], ft, np.array([0.071, 0.15, 0.025]) * s, NAVY
        )
        mesh.oval(shoe, ft, np.array([0.07, 0.148, 0.047]) * s, WHITE)
        mesh.oval(
            ankle - 0.018 * s * ft[1],
            ft,
            np.array([0.065, 0.084, 0.064]) * s,
            WHITE * 0.90,
        )
        for a in [-0.045, -0.015, 0.015]:
            mesh.oval(
                shoe + s * (a * ft[1] + 0.036 * ft[2]),
                ft,
                np.array([0.042, 0.006, 0.016]) * s,
                NAVY,
            )
        mesh.tube(shoulder, elbow, 0.058 * s, 0.059 * s, SKIN, cloth=0)
        sleeve = shoulder + 0.61 * (elbow - shoulder)
        mesh.tube(
            shoulder,
            sleeve,
            0.079 * s,
            0.089 * s,
            shirt,
            upper[1],
            profile=[
                (-0.30, 0.12),
                (-0.23, 0.70),
                (-0.04, 1),
                (0.21, 1.03),
                (0.93, 0.90),
                (1, 0.91),
                (1.01, 0.5),
            ],
        )
        mesh.tube(
            elbow,
            wrist,
            0.055 * s,
            0.055 * s,
            SKIN,
            cloth=0,
            profile=[
                (-0.12, 0.1),
                (-0.05, 0.71),
                (0.03, 0.94),
                (0.26, 1),
                (0.84, 0.61),
                (0.98, 0.58),
                (1.06, 0.05),
            ],
        )
        hand = WHITE if side == "left" else SKIN
        mesh.oval(wrist, upper, np.array([0.056, 0.048, 0.057]) * s, hand)
        mesh.tube(
            0.84 * wrist + 0.16 * elbow,
            wrist,
            0.036 * s,
            0.038 * s,
            WHITE if side == "left" else NAVY,
            cloth=0,
        )
    return mesh.data()


class WholeRenderer(Renderer):
    def __init__(self, cam):
        import moderngl as gl

        super().__init__(cam.width, cam.height, detailed=True, whole=True)
        self.texture = self.ctx.texture(self.size, 4, dtype="f2")
        self.texture.filter = gl.NEAREST, gl.NEAREST
        self.rig = self.ctx.framebuffer(
            [self.texture], self.ctx.depth_renderbuffer(self.size)
        )
        self.program["bodyMap"].value = 1
        self.program["sideways"].value = cam.height > cam.width
        self.mesh = self.ctx.program(vertex_shader=VERTEX, fragment_shader=FRAGMENT)
        self.mesh["camera"].write(cam.matrix.T.astype("f4").tobytes())
        self.mesh["eye"].value = tuple(cam.eye)
        self.mesh["scale"].value = (
            2 * cam.focal / cam.width,
            2 * cam.focal / cam.height,
        )
        self.surface = None
        self.cam = cam

    def draw(self, j, frames, scale, shirt):
        import moderngl as gl

        vertices, ends = player(j, frames, scale, shirt)
        if self.surface is None:
            r = np.arange(vertices.shape[0] - 1)
            a = (np.delete(r, ends[:-1])[:, None] * STEPS + np.arange(STEPS)).ravel()
            b = a + 1 - (a % STEPS == STEPS - 1) * STEPS
            triangles = np.stack((a, b, a + STEPS, b, b + STEPS, a + STEPS), 1).astype(
                "i4"
            )
            self.stream = self.ctx.buffer(reserve=vertices.nbytes, dynamic=True)
            self.surface = self.ctx.vertex_array(
                self.mesh,
                [(self.stream, "3f 3f 3f 1f", "point", "normal", "paint", "material")],
                self.ctx.buffer(triangles.tobytes()),
            )
        self.stream.write(vertices.tobytes())
        self.rig.use()
        self.rig.clear()
        self.ctx.enable(gl.DEPTH_TEST)
        self.mesh["shadow"].value = False
        self.surface.render()
        self.mesh["shadow"].value = True
        self.surface.render()
        self.ctx.disable(gl.DEPTH_TEST)
        self.texture.use(1)

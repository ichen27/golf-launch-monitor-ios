"""Local OpenGL review of the checked USD meshes. This is not an RTX render."""

import argparse
from pathlib import Path

import numpy as np

from . import dataset, generate
from .scene import SIGN

_VERTEX = """
#version 330
uniform mat4 model;
uniform mat4 lens;
in vec3 pos;
out vec3 world;
void main() {
  vec4 p = model * vec4(pos,1.0);
  world = p.xyz;
  gl_Position = lens*p;
}
"""
_FRAGMENT = """
#version 330
uniform vec3 color;
uniform float tag;
uniform float level;
in vec3 world;
out vec4 frag;
void main() {
  vec3 n = normalize(cross(dFdx(world),dFdy(world)));
  float light = 0.35 + 0.7*max(dot(n,normalize(vec3(-.41,-.48,.77))),0.);
  vec3 rgb = sqrt(clamp(color * light * level,0.0,1.0));
  frag = vec4(rgb,tag);
}
"""


def lens(cam, origin):
    """Perspective projection into a 960 by 540 OpenGL framebuffer."""
    eye = origin + SIGN * cam["eye"]
    axes = np.asarray(cam["matrix"]) * SIGN
    view = np.eye(4)
    view[:3, :3] = axes
    view[:3, 3] = -axes @ eye
    near, far = 0.02, 650
    a, b = (far + near) / (far - near), -2 * near * far / (far - near)
    return (
        np.array(
            [
                [cam["focal"] / 480, 0, 0, 0],
                [0, cam["focal"] / 270, 0, 0],
                [0, 0, a, b],
                [0, 0, 1, 0],
            ]
        )
        @ view
    )


def _shape(prim):
    """Triangulate checked meshes and USD primitives used in the four sets."""
    typ = prim.GetTypeName()

    def get(k):
        return prim.GetAttribute(k).Get()

    if typ == "Mesh":
        sizes = np.asarray(get("faceVertexCounts"))
        if not len(sizes) or np.min(sizes) < 3:
            raise ValueError("Invalid polygon")
        ids = np.asarray(get("faceVertexIndices"))
        start = np.cumsum(sizes) - sizes
        faces = np.concatenate(
            [
                ids[start[sizes > i, None] + [0, i - 1, i]]
                for i in range(2, int(sizes.max()))
            ]
        )
        return np.asarray(get("points")), faces
    if typ == "Cube":
        vertices = np.array(
            [[x, y, z] for z in [-1, 1] for y in [-1, 1] for x in [-1, 1]]
        )
        quad = np.array(
            [
                [0, 1, 3, 2],
                [4, 5, 7, 6],
                [0, 2, 6, 4],
                [1, 3, 7, 5],
                [0, 1, 5, 4],
                [2, 3, 7, 6],
            ]
        )
        return vertices * get("size") / 2, quad[:, [0, 1, 2, 0, 2, 3]]
    theta = np.linspace(0, 2 * np.pi, 25)
    if typ == "Sphere":
        lat = np.linspace(-np.pi / 2, np.pi / 2, 17)
        ring = get("radius") * np.cos(lat)
        height = get("radius") * np.sin(lat)
    else:
        ring = get("radius") * np.array([0, 1, 1, 0])
        height = get("height") * np.array([-0.5, -0.5, 0.5, 0.5])
    v = np.stack(
        [
            np.outer(ring, np.cos(theta)),
            np.outer(ring, np.sin(theta)),
            np.outer(height, np.ones_like(theta)),
        ],
        axis=-1,
    )
    if typ == "Cylinder":
        v = np.roll(v, {"X": 1, "Y": 2, "Z": 0}[get("axis")], axis=2)
    idx = np.arange(len(height) * 25).reshape(-1, 25)[:-1, :-1].ravel()
    return v.reshape(-1, 3), idx[:, None] + [0, 1, 25, 25, 1, 26]


def _color(prim):
    from pxr import UsdShade

    mat = UsdShade.MaterialBindingAPI(prim).ComputeBoundMaterial()[0]
    if mat:
        shader = mat.ComputeSurfaceSource()[0]
        if shader and shader.GetInput("diffuseColor"):
            value = shader.GetInput("diffuseColor").Get()
            if value is not None:
                return tuple(value)
    attr = prim.GetAttribute("primvars:displayColor")
    return tuple(attr.Get()[0]) if attr and attr.Get() else (0.35, 0.35, 0.35)


class Draw:
    def __init__(self, ctx, program, prim):
        points, ids = _shape(prim)
        self.prim = prim
        self.path = str(prim.GetPath())
        self.dynamic = (
            self.path.startswith("/World/PlayerClip/") or self.path == "/World/ShotBall"
        )
        self.color = _color(prim)
        self.tag = (
            1
            if self.path == "/World/ShotBall"
            else 2
            if "/Equipment/Head/" in self.path
            else 0
        )
        self.buffer = ctx.buffer(np.asarray(points, dtype="f4").tobytes())
        self.ids = ctx.buffer(np.asarray(ids, dtype="u4").tobytes())
        self.vao = ctx.vertex_array(program, [(self.buffer, "3f", "pos")], self.ids)

    def draw(self, program, cache):
        if self.dynamic and self.prim.GetTypeName() == "Mesh":
            self.buffer.write(
                np.asarray(self.prim.GetAttribute("points").Get(), dtype="f4").tobytes()
            )
        program["model"].write(
            np.asarray(cache.GetLocalToWorldTransform(self.prim), dtype="f4").tobytes()
        )
        program["color"].value = self.color
        program["tag"].value = self.tag / 255
        self.vao.render()

    def release(self):
        self.vao.release()
        self.ids.release()
        self.buffer.release()


def render(ctx, m):
    """Use a Z-buffer ID pass, never a painted label in the training raster."""
    import moderngl
    from pxr import UsdGeom

    m.pose(m.clock[0])
    program = ctx.program(vertex_shader=_VERTEX, fragment_shader=_FRAGMENT)
    program["lens"].write(lens(m.cam, m.origin).T.astype("f4").tobytes())
    program["level"].value = m.spec["level"]
    objects = []
    base = ctx.simple_framebuffer((960, 540), components=4, dtype="f1")
    dst = ctx.simple_framebuffer((960, 540), components=4, dtype="f1")
    try:
        ctx.enable_only(moderngl.DEPTH_TEST)
        base.use()
        base.clear(0.67, 0.77, 0.9, 0, depth=1)
        cache = UsdGeom.XformCache()
        for p in m.stage.Traverse():
            if p.GetTypeName() not in ("Sphere", "Mesh", "Cube", "Cylinder"):
                continue
            if UsdGeom.Imageable(p).ComputeVisibility() == "invisible":
                continue
            obj = Draw(ctx, program, p)
            objects.append(obj)
            if not obj.dynamic:
                obj.draw(program, cache)
        dst.use()
        offsets, weights = m.api.r.omni_exposure.schedule(
            540, m.spec["exposure_s"], m.spec["readout_s"], m.spec["samples"]
        )
        settings = dict(seed=m.spec["seed"], read_noise=1.0, shot_noise=0.018)
        luma = []
        vis = []
        for k, (t, frame) in enumerate(zip(m.clock, m.frames, strict=True)):
            images = []
            flags = [False, False]
            for j, offset in enumerate(offsets):
                m.pose(t + offset)
                ctx.copy_framebuffer(dst, base)
                cache.Clear()
                for obj in objects:
                    if obj.dynamic:
                        obj.draw(program, cache)
                rgba = np.frombuffer(dst.read(components=4), np.uint8).reshape(
                    540, 960, 4
                )[::-1]
                images.append(rgba[:, :, :3])
                for i, name in enumerate(("ball", "club")):
                    if not frame[name + "_in_frame"]:
                        continue
                    x, y = np.floor(np.array(frame[name + "_px"][:2]) + 0.5).astype(int)
                    if weights[y, j] <= 0:
                        continue
                    region = rgba[max(0, y - 1) : y + 2, max(0, x - 1) : x + 2, 3]
                    flags[i] |= bool((region == i + 1).any())
            vis.append(flags)
            rgb = m.api.r.omni_exposure.integrate(images, weights)
            luma.append(m.api.sweep.sensor_luma(rgb, settings, "lead", k))
        return np.stack(luma), m.labels(vis)
    finally:
        for obj in objects:
            obj.release()
        program.release()
        base.release()
        dst.release()


def main():
    import moderngl

    p = argparse.ArgumentParser(description=__doc__)
    for name in ("source", "package", "fit", "scenes", "output"):
        p.add_argument(name, type=Path)
    p.add_argument("--limit", type=int)
    args = p.parse_args()
    args.output.mkdir(mode=0o700, parents=True, exist_ok=False)
    ctx = moderngl.create_standalone_context(require=330)
    for i, m in enumerate(
        generate.reopen(args.scenes, args.source, args.package.resolve(), args.fit)
    ):
        if args.limit is not None and i >= args.limit:
            break
        image, labels = render(ctx, m)
        s = m.spec
        root = args.output / ("home" if s["diagnostic"] else "clips")
        dataset.write_clip(
            root,
            s["clip_id"],
            s["motion_id"],
            s["split"],
            image,
            labels,
            m.cam,
            renderer="OpenGL USD review",
        )
        print(
            s["clip_id"],
            sum(f["ball_target"] for f in labels),
            sum(f["club_target"] for f in labels),
            flush=True,
        )
    ctx.release()
    report = {p.name: dataset.audit(p) for p in args.output.iterdir() if p.is_dir()}
    generate._write(args.output / "audit.json", report)


if __name__ == "__main__":
    main()

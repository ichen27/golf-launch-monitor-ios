"""Independently authored Cypress Cove pieces and placement plan, in yards."""

import json

import numpy as np
from PIL import Image
from terrain import ASSETS, MODEL, cuts, height, smooth
from vegetation import specimens

YD = 0.9144
R = 0.04267 / (2 * YD)
MARKER = 0.127 / (2 * YD)
HOLE = 0.108 / (2 * YD)
POLE = 2.286 / YD
SAND = json.loads(
    (ASSETS.parents[1] / "course/range/terrain.js")
    .read_text()
    .split("export const bunkers = ")[1]
    .split(";")[0]
    .replace(",\n]", "]")
)


def color(tint):
    return np.array(list(bytes.fromhex(tint)), "f") / 255


def mesh(points, faces, tint):
    p = np.array(points, "f").reshape(-1, 3)
    c = color(tint) if isinstance(tint, str) else tint
    return (
        p,
        np.array(faces, "i").reshape(-1, 3),
        np.broadcast_to(c, p.shape).copy().clip(0, 1).astype("f"),
    )


def transform(x=0, y=0, z=0, scale=1, angle=0):
    a, b = np.cos(angle), np.sin(angle)
    m = np.array([[a, 0, b, x], [0, 1, 0, y], [-b, 0, a, z], [0, 0, 0, 1]], "f")
    m[:3, :3] *= scale
    return m


def lattice(x, y, z, tint):
    points = np.stack(np.broadcast_arrays(x, y, z), axis=-1)
    k = np.arange(points.shape[0] * points.shape[1]).reshape(points.shape[:2])
    a, b, c, d = k[:-1, :-1], k[1:, :-1], k[:-1, 1:], k[1:, 1:]
    return mesh(points, np.stack((a, b, c, b, d, c), axis=-1), tint)


def turned(profile, tint, steps=36):
    r, y = np.array(profile).T[:, :, None]
    t = np.linspace(0, 2 * np.pi, steps + 1)[None, :]
    return lattice(r * np.cos(t), y, r * np.sin(t), tint)


def globe(r, tint, detail=36, dimple=False, stone=False):
    # A pole fan avoids collapsed triangles at both poles.
    n = detail
    t, p = np.meshgrid(
        np.arange(n) * 2 * np.pi / n, np.arange(1, n // 2) * 2 * np.pi / n - np.pi / 2
    )
    v = np.stack([np.cos(p) * np.cos(t), np.sin(p), np.cos(p) * np.sin(t)], -1).reshape(
        -1, 3
    )
    pts = np.vstack((v, [0, -1, 0], [0, 1, 0]))
    j = np.arange(len(v)).reshape(-1, n)
    k = np.roll(j, -1, axis=1)
    faces = np.stack((j[:-1], j[1:], k[:-1], k[:-1], j[1:], k[1:]), axis=-1).reshape(
        -1, 3
    )
    caps = np.stack(
        [j[0], k[0], np.full(n, len(v)), k[-1], j[-1], np.full(n, len(v) + 1)], -1
    ).reshape(-1, 3)
    c = np.ones(len(pts))
    if dimple:
        # Recessed circular dimples on a Fibonacci lattice, inside the diameter.
        from scipy.spatial import cKDTree

        i = np.arange(336)
        a = i * np.pi * (3 - np.sqrt(5))
        h = (i + 0.5) / 168 - 1
        b = np.sqrt(1 - h * h)
        dist = cKDTree(np.stack((b * np.cos(a), h, b * np.sin(a)), axis=1)).query(pts)[
            0
        ]
        dip = 1 - smooth(0.02, 0.087, dist)
        pts *= 1 - 0.011 * dip[:, None]
        c = 1 - 0.09 * dip
    if stone:
        x, y, z = pts.T
        c = 0.77 + 0.23 * np.sin(x * 4 + y * 6) * np.cos(z * 6 - y) + 0.22 * y
        pts *= (
            1
            + (
                0.135 * np.sin(x * 4 + y * 6) * np.cos(z * 6 - y)
                + 0.036 * np.sin(13 * x + 8 * z) * np.cos(9 * y + 2 * x)
            )[:, None]
        )
        pts[:, 1] *= 0.65
        c *= (
            1
            + 0.135 * np.sin(14 * y + 8 * x) * np.cos(9 * z)
            + 0.074 * np.cos(22 * z - 17 * x)
        )
    return mesh(pts * r, np.vstack((faces, caps)), color(tint) * c[:, None])


def flag():
    u, v = np.meshgrid(np.linspace(0, 1, 30), np.linspace(0, 1, 14))
    flutter = np.sin(8 * u - 1.4 * v)
    sewn = smooth(0.90, 0.98, u) * 0.16 + smooth(0.83, 1, v) * 0.07
    colors = (
        color("e94128") * (0.93 + 0.08 * flutter)[..., None] + sewn[..., None]
    ).reshape(-1, 3)
    return lattice(
        0.508 / YD * u,
        POLE - (1 - v) * 0.3556 / YD - 0.026 * u + 0.019 * u * flutter,
        0.072 * flutter * u,
        colors,
    )


def landscape():
    x, z = np.meshgrid(np.linspace(-100, 100, 401), np.linspace(-20, 340, 721))
    # Unity steps south. Reverse the grid traversal and adjust winding so
    # each quad still shares Unity's south-west to north-east diagonal.
    xyz, faces, c = lattice(x[::-1], height(x, z)[::-1], z[::-1], "719157")
    return xyz, faces[:, ::-1], c


def hills():
    # Beyond the surveyed practice area, three ridgelines recede into marine haze.
    parts = []
    for j, ring in enumerate((410, 550, 740)):
        a, t = np.meshgrid(np.linspace(-2.85, 0.055, 460), np.linspace(0, 1, 32))
        s = a + 0.82 * j
        skyline = (
            31
            + j * 15
            + 10 * np.cos(5 * s)
            + 8 * np.sin(9 * s + 1)
            + 3 * np.sin(16 * s)
            + 2 * np.cos(33 * s + 0.7)
            + 1.4 * np.sin(65 * s)
        )
        # The coastal profile falls to sea level on the right, opening up
        # the same ocean horizon visible from the Unity landing approach.
        skyline += (
            2.2 * np.sin(a * 148 + j) + 0.96 * np.sin(a * 305) + 1.6 * np.cos(a * 73)
        )
        skyline = (skyline + 20) * (1 - smooth(-0.55 + 0.06 * j, 0.052, a)) - 19
        radial = ring - (1 - t) * (ring - 204) + 9 * np.sin(12 * s + 4 * t)
        y = -24 + (skyline + 24) * t**1.65 + np.sin(21 * s + 2 * t) * 4 * t
        y += (np.sin(106 * a + 8 * t) + 0.7 * np.sin(53 * a + 11 * t)) * 2.2 * t
        shade = (
            0.8
            + 0.12 * t
            + 0.08 * np.sin(21 * s + 3 * t)
            + 0.082 * np.sin(68 * a + t * 9)
            + 0.047 * np.cos(123 * a + 16 * t)
        )
        c = color(["476766", "4b717f", "67889f"][j]) * shade.reshape(-1, 1)
        parts.append(lattice(radial * np.sin(a), y, 160 + radial * np.cos(a), c))
    return join(parts)


def join(parts):
    v, f, c = zip(*parts)
    start = np.cumsum([0] + [len(a) for a in v])
    return mesh(
        np.concatenate(v),
        np.concatenate([a + i for a, i in zip(f, start)]),
        np.concatenate(c),
    )


def components():
    water_x, water_z = np.meshgrid(np.linspace(10, 66, 60), np.linspace(28, 90, 60))
    ocean_x, ocean_z = np.meshgrid(
        np.linspace(-900, 900, 40), np.linspace(-590, 940, 48)
    )
    items = specimens()
    items.update(
        {
            "marker": globe(MARKER, "235895"),
            "ball": globe(R, "fbfaf6", 144, dimple=True),
            # The cup insert sits above continuous turf. A dark inner well,
            # chalked ring and narrow soil lip suggest depth at gameplay scale.
            "cup": turned(
                [
                    (0.00001, 0.002),
                    (0.66 * HOLE, 0.002),
                    (0.80 * HOLE, 0.003),
                    (0.87 * HOLE, 0.005),
                    (0.94 * HOLE, 0.006),
                    (HOLE, 0.007),
                    (HOLE + 0.003, 0.002),
                ],
                np.repeat(
                    [
                        color(k)
                        for k in [
                            "161a16",
                            "171d16",
                            "342f20",
                            "605946",
                            "dcdab6",
                            "f5e8c4",
                            "544f34",
                        ]
                    ],
                    49,
                    axis=0,
                ),
                48,
            ),
            "pole": turned(
                [(0.00635 / YD, -0.015), (0.00635 / YD, POLE), (0.0001, POLE)],
                "f8f4e5",
                16,
            ),
            "flag": flag(),
            "stone": globe(1, "948777", 36, stone=True),
            "water": lattice(water_x, -9, water_z, "397a7a"),
            "ocean": lattice(ocean_x, -11.1, ocean_z, "39788f"),
            "ground": landscape(),
            "hills": hills(),
        }
    )
    return items


def noise(x, z):
    return (
        0.42 * np.sin(0.211 * x + 0.052 * z) * np.sin(0.335 * z - 0.122 * x)
        + 0.23 * np.cos(0.653 * x + 0.972 * z) * np.cos(0.84 * z - 0.42 * x)
        + 0.13 * np.sin(3.9 * x + 2.6 * z) * np.cos(4.8 * z - 2.7 * x)
        + 0.11 * np.sin(8.2 * z + 4.3 * x) * np.cos(7.1 * x - 2 * z)
    )


def turf(x, z, grain):
    # Surface contours and shape are shared. Cut direction, color, moisture
    # and bunker finish are independent of the Unity lighting and shader.
    g, s, f, w = cuts(x, z)
    wash = noise(x, z)
    # Give every lip a distinct opening while retaining the same underlying
    # terrain anchors. Keep a strip of collar between the sand and each target.
    for (cx, cz, a, b, _), phase in zip(
        SAND, [0.64, 2.4, 4.9, 1.3, 3.2, 5.6, 0.18, 3.8, 2.8, 5.14, 1.62]
    ):
        if z.min() > cz + 20 or z.max() < cz - 20:
            continue
        u, v = (x - cx) / a, (z - cz) / b
        lip = 0.16 * np.sin(4 * u + phase) * np.cos(3 * v - phase) + 0.055 * np.sin(
            12 * u + 7 * v + 0.34
        )
        s += lip * (1 - smooth(1.0, 2.0, u * u + v * v))
    direction = np.zeros_like(g)
    for spot, heading in zip(MODEL["spots"], [0.9, -0.48, 0.56, 1.18, -1.04]):
        cx, cz = spot["x"], spot["z"]
        if z.min() > cz + 21 or z.max() < cz - 21:
            continue
        u, v = (x - cx) / spot["w"], (z - cz) / spot["d"]
        zone = 1 - smooth(1.3, 2.55, u * u + v * v)
        direction += zone * (np.sin(heading) * x + np.cos(heading) * z)
        g += zone * (
            0.33 * np.sin(4 * u + heading) * np.cos(3 * v)
            - 0.21 * np.cos(2 * v - heading)
        )
    g = np.maximum(g, 0.74 - s)

    lay = np.tanh(2.5 * np.sin(0.354 * x + 0.163 * z + 0.15 * wash))
    cross = np.tanh(2.4 * np.sin(0.254 * z - 0.12 * x + 0.4))
    rough = (
        0.48
        + 0.25 * np.sin(0.133 * x + 0.05 * z)
        + 0.14 * np.cos(0.056 * x - 0.17 * z)
        + 0.32 * wash
    )

    def blend(a, b, t):
        return a + (b - a) * t[..., None]

    tall = blend(color("536736"), color("c0a768"), rough)
    first = blend(color("426131"), tall, smooth(0.9, 4.3, f + wash * 0.85))
    fair = color("638c50") * (1 + 0.055 * lay + 0.025 * cross + 0.062 * wash)[..., None]
    base = blend(fair, first, smooth(-0.07, 0.15, f))
    tee = np.maximum(abs(x) - 2.4, abs(z + 0.65) - 2.93)
    base = blend(
        base,
        color("60894a") * (1 + 0.033 * np.cos(4.1 * x + 1.3 * z))[..., None],
        1 - smooth(-0.1, 0.14, tee),
    )
    green = (
        color("8eaf5f")
        * (1 + 0.026 * np.tanh(np.sin(1.82 * direction) * 2.9))[..., None]
    )
    base = blend(base, color("708f49"), 1 - smooth(0.53, 0.73, g))
    base = blend(base, green, 1 - smooth(0.0, 0.1, g))
    base *= 1 - 0.22 * np.exp(-(((s - 0.15) / 0.24) ** 2))[..., None]
    sand = (
        color("e2c897")
        * (1 + 0.055 * wash + 0.022 * np.cos(26 * z + 7 * x + 2 * wash))[..., None]
    )
    sand = blend(sand, color("947450"), smooth(-0.39, 0.10, s) * 0.82)
    base = blend(base, sand, 1 - smooth(-0.055, 0.05, s + wash * 0.04))
    base = blend(base, color("816e51"), 1 - smooth(0.1, 1.25, w + wash * 0.42))
    return np.clip(
        base * (1 + 0.11 * wash + 0.029 * grain)[..., None] * 255, 0, 255
    ).astype(np.uint8)


def finishes(directory, res=14):
    directory.mkdir(exist_ok=True, parents=True)
    sky = Image.open(ASSETS / "CoastalKit/SkyDome.jpg")
    sky.draft("RGB", (3072, 1536))
    sky = sky.convert("RGB").resize((4096, 2048), Image.Resampling.LANCZOS)
    sky.save(directory / "Sky.jpg", quality=94)
    out = Image.new("RGB", (200 * res, 360 * res))
    rng = np.random.default_rng(871)
    x = (np.arange(out.width) + 0.5) / res - 100
    for i in range(0, out.height, 40):
        z = 340 - (np.arange(i, min(i + 40, out.height)) + 0.5) / res
        noise = rng.normal(size=(len(z), len(x)))
        out.paste(Image.fromarray(turf(x[None, :], z[:, None], noise)), (0, i))
    out.save(directory / "Ground.jpg", quality=95, subsampling=0)


def placement(meshes):
    """Called only after each design's isolated review."""
    items = [(key, transform()) for key in ["ground", "water", "ocean", "hills"]]
    rng = np.random.default_rng(5578)
    for side in [-1, 1]:
        items.append(("marker", transform(side * 1.6, MARKER, 0.12)))
    for spot in MODEL["spots"]:
        x, z = spot["x"], spot["z"]
        for name in ["cup", "pole", "flag"]:
            items.append((name, transform(x, height(x, z), z, angle=0.16 * np.sin(z))))
    for spec in MODEL["woods"]:
        x, z, h, w = (spec[k] for k in ["x", "z", "h", "w"])
        y = height(x, z)
        if y < -8.76:
            continue
        name = "pine" if h > 3.14 * w else "willow" if x > 0 and z < 106 else "cypress"
        vertices = meshes[name][0]
        wide = 2.42 * w / np.ptp(vertices[:, 0])
        items.append(
            (
                name,
                transform(
                    x,
                    y - 0.24,
                    z,
                    [wide, h / vertices[:, 1].max(), wide],
                    7.81 * x + 3.71 * z,
                ),
            )
        )
    for a in np.linspace(-98, 98, 23):
        if abs(a) < 23:
            continue
        # A stand of smaller trees at the far boundary to soften the skyline.
        z = rng.uniform(324, 339)
        key = rng.choice(["pine", "cypress"])
        items.append(
            (str(key), transform(a, height(a, z) - 0.19, z, rng.uniform(0.48, 0.92), a))
        )
    x, z = rng.uniform(10, 65, 9000), rng.uniform(27, 90, 9000)
    y = height(x, z)
    for i in np.where(abs(y + 9) < 0.33)[0][:140]:
        r = rng.uniform(0.2, 0.86)
        items.append(
            ("stone", transform(x[i], y[i] - 0.06, z[i], (r, r * 0.84, r * 0.78), x[i]))
        )
    # Low, broken drifts beside the tee and along the water and first cut.
    x, z = rng.uniform(-76, 76, 16000), rng.uniform(2, 323, 16000)
    g, s, f, w = cuts(x, z)
    suitable = (g > 1.55) & (s > 0.55) & (f > 1.6) & (w > 1.23) & (noise(x, z) > 0.23)
    for i in np.flatnonzero(suitable)[:950]:
        kind = rng.choice(["fescue", "lupine", "broom"], p=[0.60, 0.19, 0.21])
        items.append(
            (
                str(kind),
                transform(
                    x[i], height(x[i], z[i]) - 0.036, z[i], rng.uniform(0.62, 1.36), i
                ),
            )
        )
    for side in [-1, 1]:
        for i in range(170):
            x, z = side * rng.uniform(2.56, 5.55), rng.uniform(-3, 3)
            kind = "fescue" if i % 14 else "broom" if i % 28 else "lupine"
            items.append(
                (
                    kind,
                    transform(x, height(x, z) - 0.035, z, rng.uniform(0.43, 0.89), i),
                )
            )
    # Sand-facing fescue, set just outside each lip.
    for cx, cz, w, d, ang in SAND:
        sx = cx + rng.uniform(-1.5 * w, 1.5 * w, 350)
        sz = cz + rng.uniform(-1.5 * d, 1.5 * d, 350)
        green, sand, _, coast = cuts(sx, sz)
        for i in np.flatnonzero(
            (green > 1.2) & (sand > 0.28) & (sand < 1.75) & (coast > 1.2)
        )[:22]:
            items.append(
                (
                    "fescue",
                    transform(
                        sx[i],
                        height(sx[i], sz[i]) - 0.02,
                        sz[i],
                        rng.uniform(0.24, 0.49),
                        i,
                    ),
                )
            )
    return items


def validate(meshes):
    for key, (p, f, c) in meshes.items():
        assert len(p) and len(f) and p.shape == c.shape and p.shape[1] == 3, key
        assert (0 <= f).all() and (f < len(p)).all() and np.isfinite(p).all(), key
        assert (0 <= c).all() and (c <= 1).all(), key
        a, b, d = p[f].transpose(1, 0, 2)
        assert (np.linalg.norm(np.cross(b - a, d - a), axis=1) > 1e-12).all(), key
    for key, mm in [("ball", 42.67), ("marker", 127)]:
        assert np.max(abs(np.ptp(meshes[key][0], axis=0) * YD * 1000 - mm)) < 0.25
    assert np.allclose(np.ptp(meshes["pole"][0], axis=0)[[0, 2]] * YD, 0.0127)
    assert len(SAND) == 11 and len(MODEL["spots"]) == 5
    assert all(cuts(x, z)[1] < 0 for x, z, *_ in SAND)
    assert all(cuts(p["x"], p["z"])[0] < 0 for p in MODEL["spots"])

"""A synthetic fairway for the shared swing. All lengths in metres, +Y downrange.

Use python -m vision.omni_fairway RANGE/venue NEW_FOLDER. The ball, player
and cameras are supplied by the enclosing shot. Ground at the strike is z=0.
"""

import argparse
from pathlib import Path
from shutil import copyfile

import numpy as np

from . import omni_venue, range_venue
from .matched_venue import LIGHTS

ROOT = "/Fairway"
PIN = (7.1, 103.0)
# Reference dimensions from docs/GOLF-SCALE.md. The hole layout is illustrative.
POLE_HEIGHT, POLE_RADIUS = 2.286, 0.00635
FLAG_WIDTH, FLAG_HEIGHT = 0.508, 0.3556
GRASS_TILE = 1.4
BUNKERS = ((10.8, 39, 4.2, 6.1), (-8.9, 73, 4.6, 6.0), (18.2, 98, 5.2, 4.1))


def _sand(x, y):
    """Signed outline coordinate for irregular kidney-shaped sand traps."""
    result = np.inf
    for a, b, w, d in BUNKERS:
        u, v = (x - a) / w, (y - b) / d
        radius = np.hypot(
            u + 0.27 * np.sin(3.6 * v) - 0.18 * v, v + 0.14 * np.cos(4 * u)
        )
        result = np.minimum(result, radius - 1)
    return result


def _height(x, y):
    # Recede from a flat lie, then rise towards the green. Raise the far bank
    # of each trap so the face is visible even from a camera below waist level.
    r = np.hypot(x, y)
    grade = np.clip((r - 2.6) / 9, 0, 1)
    grade = grade * grade * (3 - 2 * grade)
    relief = 0.026 * y - 0.50 + 0.24 * np.cos(0.118 * y + 0.19 * x)
    relief += 0.37 * np.sin(x * 0.22 - y * 0.053) + 0.12 * np.sin(x * 0.43 + y * 0.16)
    relief += np.clip((np.abs(x) - 9) / 14, 0, 1) * (
        0.88 + 0.48 * np.sin(0.32 * x + 0.22 * y)
    )
    for a, b, w, d in BUNKERS:
        relief += 1.48 * np.exp(
            -(((x - a) / (1.6 * w)) ** 2) - ((y - b - d * 0.89) / (d * 1.04)) ** 2
        )
    sand = _sand(x, y)
    relief += 0.18 * np.exp(-((sand / 0.185) ** 2)) - 0.46 * np.clip(-sand * 2, 0, 1)
    # The green has a much softer contour than the surrounding banks.
    green = np.hypot((x - PIN[0]) / 10.7, (y - PIN[1]) / 9.7)
    blend = np.clip((1.29 - green) / 0.40, 0, 1)
    relief = (
        relief * (1 - blend)
        + (2.62 + 0.008 * (x - PIN[0]) + 0.021 * (y - PIN[1])) * blend
    )
    return grade * relief - 0.011 * np.maximum(0, r - 120) ** 2


def _land(stage):
    x = np.r_[
        np.linspace(-96, -22, 58, endpoint=False),
        np.linspace(-22, 26, 241),
        np.linspace(27, 96, 64),
    ]
    y = np.r_[
        np.linspace(-90, -6, 36, endpoint=False),
        np.linspace(-6, 118, 497),
        np.linspace(119, 167, 23),
    ]
    points, faces = range_venue._grid(x, y, _height)
    # A slight warp breaks the tile repeat while retaining the photographic scale.
    uv = (
        points[:, :2] / GRASS_TILE
        + 0.033 * np.sin(1.3 * points[:, 1::-1])
        + [0.37, 0.59]
    )
    x, y, _ = points[faces].mean(axis=1).T
    center = 3.6 * np.sin(y * 0.067) + 0.041 * y
    edge = np.abs(x - center) - (
        13.5 + 1.8 * np.cos(y * 0.104) + 1.2 * np.sin(y * 0.166)
    )
    stripe = np.sin(0.91 * y + 0.38 * x + 1.5)
    green = np.hypot((x - PIN[0]) / 10.7, (y - PIN[1]) / 9.7)
    zones = np.where(stripe > 0, 0, 1)
    zones[(edge > 0) | (y > 111)] = 2
    zones[(edge > 1.4) | (y > 113)] = 3
    zones[green < 1.09] = 4
    zones[green < 1.0] = 5
    zones[_sand(x, y) < 0] = 6
    styles = [
        ("CutAway", (2.26, 2.11, 2.43)),
        ("CutToward", (2.06, 1.92, 2.14)),
        ("Collar", (1.79, 1.68, 1.85)),
        ("Rough", (1.32, 1.41, 1.22)),
        ("Fringe", (1.62, 1.71, 1.56)),
        ("Green", (2.66, 2.55, 3.10)),
        ("Bunkers", None),
    ]
    for i, (name, tint) in enumerate(styles):
        surface = ROOT + "/Looks/" + name
        if tint is None:
            mat = range_venue._material(stage, surface, (0.63, 0.51, 0.35), 0.94)
            omni_venue._texture(stage, surface, omni_venue.SAND)
            omni_venue._texture(stage, surface, omni_venue.GRAIN, normal=True)
        else:
            mat = range_venue._ground_material(stage, surface, Path("maps"), tint)
        indices, local = np.unique(faces[zones == i], return_inverse=True)
        range_venue._mesh(
            stage,
            ROOT + "/Terrain/" + name,
            points[indices],
            local.reshape(-1, 4),
            mat,
            uv[indices],
        )


def _blades():
    # Model clumps rather than a uniform lawn of equally spaced triangles.
    rng = np.random.default_rng(55129)
    bases = np.vstack(
        [
            rng.uniform([-2.6, -2], [2.6, 4.5], (18000, 2)),
            rng.normal([0, 0], [0.72, 0.65], (16400, 2)),
        ]
    )
    xy = bases.repeat(3, axis=0) + rng.normal(0, 0.002, (3 * len(bases), 2))
    # Protect the ball, including the maximum blade lean at the tips.
    xy = xy[np.linalg.norm(xy, axis=1) > range_venue.BALL_RADIUS + 0.007]
    n = len(xy)
    base = np.column_stack([xy, _height(*xy.T) - 0.0005])
    angle = rng.uniform(0, 2 * np.pi, n)
    cross = np.column_stack([np.cos(angle), np.sin(angle), np.zeros(n)])
    cross *= rng.uniform(0.00042, 0.0011, (n, 1))
    lean = rng.uniform([-0.0036, -0.002, 0.003], [0.0036, 0.005, 0.011], (n, 3))
    return np.stack([base - cross, base + cross, base + lean], axis=1)


def _grass(stage):
    colors = ((0.106, 0.194, 0.029), (0.178, 0.281, 0.054), (0.253, 0.308, 0.091))
    blades = _blades()
    for i, tint in enumerate(colors):
        group = blades[i :: len(colors)].reshape(-1, 3)
        mat = range_venue._material(stage, ROOT + f"/Looks/Tip{i}", tint, 0.86)
        range_venue._mesh(
            stage,
            ROOT + f"/Turf/Blades{i}",
            group,
            np.arange(len(group)).reshape(-1, 3),
            mat,
        )


def _pin(stage):
    from pxr import Gf, UsdGeom, UsdShade

    x, y = PIN
    z = float(_height(x, y))
    rod = UsdGeom.Cylinder.Define(stage, ROOT + "/Flagstick")
    rod.CreateHeightAttr(POLE_HEIGHT)
    rod.CreateRadiusAttr(POLE_RADIUS)
    rod.AddTranslateOp().Set(Gf.Vec3d(x, y, z + POLE_HEIGHT / 2))
    pole = range_venue._material(stage, ROOT + "/Looks/Enamel", (0.86, 0.85, 0.82))
    UsdShade.MaterialBindingAPI.Apply(rod.GetPrim()).Bind(pole)
    u = np.linspace(0, 1, 18)
    edge = np.column_stack(
        (
            x + POLE_RADIUS + u * FLAG_WIDTH,
            y + 0.026 * np.sin(u * 7),
            z + POLE_HEIGHT - 0.054 * u,
        )
    )
    cloth = range_venue._material(stage, ROOT + "/Looks/Cloth", (0.82, 0.018, 0.011))
    faces = np.arange(len(u) - 1)[:, None] + [0, 1, len(u) + 1, len(u)]
    range_venue._mesh(
        stage,
        ROOT + "/Flag",
        np.vstack([edge, edge - [0, 0, FLAG_HEIGHT]]),
        faces,
        cloth,
    )


def _light(stage):
    from pxr import Gf, Sdf, UsdLux

    # The range points along +X. Rotate its light into this +Y shot frame.
    az, alt, power, dome, kelvin = LIGHTS["daylight"]
    az, alt = np.radians([az + 90, alt])
    direction = Gf.Vec3d(
        np.cos(az) * np.cos(alt), np.sin(az) * np.cos(alt), np.sin(alt)
    )
    sun = UsdLux.DistantLight.Define(stage, ROOT + "/Sun")
    sun.AddOrientOp().Set(Gf.Quatf(Gf.Rotation(Gf.Vec3d.ZAxis(), direction).GetQuat()))
    sun.CreateIntensityAttr(power)
    sun.CreateAngleAttr(0.75)
    sun.CreateEnableColorTemperatureAttr(True)
    sun.CreateColorTemperatureAttr(kelvin)
    sky = UsdLux.DomeLight.Define(stage, ROOT + "/Sky")
    sky.CreateTextureFormatAttr("latlong")
    sky.CreateTextureFileAttr(Sdf.AssetPath("maps/park.hdr"))
    sky.AddRotateZOp().Set(53)
    sky.CreateIntensityAttr(dome)
    sky.CreateColorAttr().Set((1.24, 1.03, 0.86))


def export(venue, output):
    """Package only the static landscape and its five relative map files."""
    from pxr import Usd, UsdGeom, UsdUtils

    src = Path(venue)
    maps = Path(__file__).resolve().parents[1] / "examples/omniverse/fidelity/maps"
    target = Path(output).resolve()
    files = (
        src / "park.hdr",
        src / "fairway" / omni_venue.GRASS,
        src / "fairway" / omni_venue.NORMAL,
        maps / omni_venue.SAND,
        maps / omni_venue.GRAIN,
    )
    for f in files:
        if not f.is_file():
            raise FileNotFoundError(f)
    (target / "maps").mkdir(parents=True, exist_ok=False)
    for file in files:
        copyfile(file, target / "maps" / file.name)
    (target / "SOURCES.md").write_text("""# Fairway source maps

The fictional approach uses a scanned ground texture and photographic light.
All distances are in metres. The 1.4 m turf repeat and the short individual
blades are approximations. No particular hole or measured lie is reproduced.

- [Grass 001](https://ambientcg.com/view?id=Grass001) colour and OpenGL normals by ambientCG.
- [J&E Gray Park](https://polyhaven.com/a/je_gray_park) by Greg Zaal, Poly Haven. The daylight range copy of park.hdr limits peak radiance.
- [Sand 01](https://polyhaven.com/a/sand_01) diffuse and OpenGL normal maps by Poly Haven.

These maps are distributed under [CC0](https://creativecommons.org/publicdomain/zero/1.0/).
""")
    path = target / "Set.usdc"
    stage = Usd.Stage.CreateNew(str(path))
    UsdGeom.SetStageMetersPerUnit(stage, 1.0)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    stage.SetDefaultPrim(UsdGeom.Xform.Define(stage, ROOT).GetPrim())
    _land(stage)
    _grass(stage)
    _pin(stage)
    _light(stage)
    stage.GetRootLayer().Save()
    _, assets, missing = UsdUtils.ComputeAllDependencies(str(path))
    if missing or {Path(f).resolve() for f in assets} != {
        target / "maps" / f.name for f in files
    }:
        raise ValueError("Unexpected fairway dependencies")
    return path


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("venue", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    print(export(args.venue, args.output))

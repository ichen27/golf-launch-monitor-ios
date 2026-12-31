"""Three fixed Dimple stations for the same daylight seven-iron range scene.

First run python -m vision.range_views MATCHED_STUDY OUTPUT. In Kit, run
python -m vision.matched_capture OUTPUT FRAMES --range-views trail lead behind.
The USD layer and Kit capture share camera parameters. Pixel coordinates refer to unscaled
images with (0, 0) at the centre of the upper left pixel.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import shutil
from pathlib import Path

import numpy as np

from .matched_camera import apparent_diameter, basis, project
from .matched_capture import RANGE_VIEWS, define_camera, schedule
from .range_capture import camera_pose
from .swing_stage import BALL_RADIUS, TO_STAGE, ball_position


def cameras():
    """Nominal Dimple poses, in metres from the mat under the resting ball."""
    angle = np.deg2rad(58)
    stations = {
        "trail": ([-1.77, 0.57, 0.86], -22, -16, 700),
        "lead": ([0.40, 1.9 * np.cos(angle), 1.9 * np.sin(angle)], -90, -58, 740),
        "behind": ([-2.65, -0.36, 0.94], 2, -5, 689),
    }
    result = {}
    for name in RANGE_VIEWS:
        eye, yaw, pitch, focal = stations[name]
        w, h = (540, 960) if name == "behind" else (960, 540)
        result[name] = dict(
            width=w,
            height=h,
            eye=eye,
            matrix=basis(*np.deg2rad([yaw, pitch, 0])).tolist(),
            focal=focal,
        )
    return result


def ball_label(camera, shot, key):
    """Projected geometric centre at the nominal key, independent of occlusion."""
    xyz = ball_position(shot, key, flight_seconds=None)
    delta = (xyz - shot["ball_m"]) @ TO_STAGE
    point = delta * [1, -1, 1] + [0, 0, shot["ball_m"][1]]
    depth = np.dot(point - camera["eye"], camera["matrix"][2])
    if depth <= BALL_RADIUS:
        return dict(in_frame=False, center_px=None, diameter_px=None)
    uv = project(camera, point)
    size = np.array([camera["width"], camera["height"]])
    d = apparent_diameter(size, uv, camera["focal"], depth)
    return dict(
        in_frame=bool(((uv >= -0.5) & (uv < size - 0.5)).all()),
        center_px=uv.tolist(),
        diameter_px=float(d),
    )


def camera_layer(path, shot, views):
    """Add cameras over the existing animated USD without baking a new swing."""
    from pxr import Usd, UsdGeom

    stage = Usd.Stage.CreateNew(str(path))
    stage.GetRootLayer().subLayerPaths = ["./daylight.usdc"]
    stage.SetDefaultPrim(stage.GetPrimAtPath("/World"))
    stage.SetTimeCodesPerSecond(shot["fps"])
    stage.SetFramesPerSecond(shot["fps"])
    stage.SetStartTimeCode(0)
    stage.SetEndTimeCode(592)
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    for name, view in views.items():
        matrix, focal = camera_pose(view, shot)
        define_camera(stage, "/World/" + name.title(), view, matrix, focal)
    stage.GetRootLayer().Save()


def dependencies(path, root):
    """Allow only self-contained USD and resolved assets below the study."""
    from pxr import UsdUtils

    layers, assets, missing = UsdUtils.ComputeAllDependencies(str(path))
    if missing:
        raise ValueError(f"Unresolved USD dependencies in {path.name}")
    files = [*(layer.realPath for layer in layers), *assets]
    return [Path(name).resolve().relative_to(root) for name in files]


def export(study, output):
    """Produce a portable camera layer and projected ball labels for both clocks."""
    from pxr import Usd, UsdGeom

    scene = Path(study).resolve() / "Scene"
    dest = Path(output).resolve()
    root = dest / "Scene"
    shot = json.loads((scene.parent / "shot.json").read_text())
    views = cameras()
    rows = list(schedule(shot, "daylight"))
    files = dependencies(scene / "daylight.usdc", scene)
    root.mkdir(parents=True, exist_ok=False)
    for f in files + [Path("venue/SOURCES.md")]:
        (root / f).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(scene / f, root / f)
    path = root / "Views.usda"
    camera_layer(path, shot, views)
    stage = Usd.Stage.Open(str(path))
    if stage.GetCompositionErrors() or set(dependencies(path, root)) != set(files) | {
        Path("Views.usda")
    }:
        raise ValueError("Camera layer changed daylight scene dependencies")
    ball = UsdGeom.Sphere.Get(stage, "/World/ShotBall")
    if not ball or not np.isclose(ball.GetRadiusAttr().Get(), BALL_RADIUS):
        raise ValueError("Expected a 42.67 mm shot ball")
    for row in rows:
        key = row["key"]
        actual = ball.ComputeLocalToWorldTransform(key).ExtractTranslation()
        expected = ball_position(shot, key, flight_seconds=None) @ TO_STAGE
        if not np.allclose(actual, expected, rtol=0, atol=1e-6):
            raise ValueError(f"Shot disagrees with scene at key {key}")
    labels = {
        name: [{**row, **ball_label(camera, shot, row["key"])} for row in rows]
        for name, camera in views.items()
    }
    for stem, obj in [("shot", shot), ("cameras", views), ("labels", labels)]:
        (dest / f"{stem}.json").write_text(json.dumps(obj, indent=2, allow_nan=False))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("study", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    export(args.study, args.output)

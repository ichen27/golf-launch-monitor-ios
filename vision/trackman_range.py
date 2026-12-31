"""Static, level range for normalized shot review. No swing or simulated actor."""

import hashlib
from pathlib import Path
from shutil import copyfile

import numpy as np

from .omni_eval import preflight
from .range_venue import _COLOR, _NORMAL, _grid
from .video_detail_course import BALL_RADIUS, _mesh

_SET = "/World/Venue/Set"
# The release receipt excludes Markdown. Only ship the reviewed CC0 notice.
_NOTICE_SHA = "3bb5f0085abd6f61b1bac056c6d21857a7f921d5aa07b60d74db90163d021cb6"


def _level(stage):
    """Continue the mat at zero elevation, beyond the longest driver carry."""
    from pxr import UsdGeom, UsdShade

    field = _SET + "/Field"
    # The original hilly range ends 140 m out. Remove its loose practice balls,
    # tall fringe and the overhead shadow cards used by the fixed camera.
    for name in ("Turf0", "Turf1", "Fringe", "Practice"):
        stage.RemovePrim(field + "/" + name)
    stage.RemovePrim(_SET + "/Canopy")
    mat = UsdGeom.Mesh.Get(stage, _SET + "/Station/Panel1")
    front = np.asarray(mat.GetPointsAttr().Get())[:, 0].max()
    # Alternate the release's two mowing colors every five yards. Use metre
    # UVs with slight distortion to break up texture repetition in low views.
    x = float(front) + np.arange(145) * (5 * 0.9144)
    y = np.linspace(-350, 350, 201)
    points, faces = _grid(x, y, lambda x, y: np.zeros_like(x))
    uv = points[:, :2] / 1.43 + 0.08 * np.sin(points[:, 1::-1] * 0.65)
    stripes = faces.reshape(len(x) - 1, len(y) - 1, 4)
    for i in range(2):
        paint = UsdShade.Material.Get(stage, field + f"/Cut{i}")
        ids, indices = np.unique(stripes[i::2], return_inverse=True)
        _mesh(
            stage,
            field + f"/Level{i}",
            points[ids],
            indices.reshape(-1, 4),
            paint,
            uv[ids],
        )

    # The overview looks back beyond the tee. Continue the turf underneath
    # the station, below the hitting mat so the two surfaces never flicker.
    rear = float(front) + np.arange(-64, 1) * (5 * 0.9144)
    points, faces = _grid(rear, y, lambda x, y: np.where(x < front, -0.08, 0.0))
    _mesh(
        stage,
        field + "/Apron",
        points,
        faces.reshape(-1, 4),
        UsdShade.Material.Get(stage, field + "/Cut0"),
        points[:, :2] / 1.43,
    )


def build_range(scenes: Path, output: Path, radius=BALL_RADIUS) -> np.ndarray:
    """Write a portable venue into an empty directory and return the ball centre."""
    from pxr import Sdf, Usd, UsdGeom

    scenes, output = Path(scenes).resolve(), Path(output).resolve()
    if output.is_relative_to(scenes) or any(output.iterdir()):
        raise ValueError("Expected an empty output folder outside the release")
    preflight(scenes)
    source = scenes / "Range"
    notice = source / "venue/SOURCES.md"
    if (
        notice.is_symlink()
        or hashlib.sha256(notice.read_bytes()).hexdigest() != _NOTICE_SHA
    ):
        raise ValueError("Unexpected range material notice")
    maps = ["park.hdr", "SOURCES.md"]
    for folder in ("carpet", "fairway"):
        maps.extend([folder + "/" + name for name in (_COLOR, _NORMAL)])
    for name in maps:
        path = output / "venue" / name
        path.parent.mkdir(parents=True, exist_ok=True)
        copyfile(source / "venue" / name, path)

    stage = Usd.Stage.CreateNew(str(output / "Venue.usdc"))
    UsdGeom.SetStageMetersPerUnit(stage, 1)
    UsdGeom.SetStageUpAxis(stage, UsdGeom.Tokens.z)
    stage.SetDefaultPrim(UsdGeom.Xform.Define(stage, "/World").GetPrim())
    UsdGeom.Xform.Define(stage, "/World/Venue")
    # Copy the static set alone, retaining relative asset paths and remapping
    # shader bindings. No release cameras, shot keys, or character references.
    layer = Sdf.Layer.FindOrOpen(str(source / "Set.usdc"))
    Sdf.CopySpec(layer, "/Range", stage.GetRootLayer(), _SET)
    _level(stage)
    offset = stage.GetPrimAtPath(_SET).GetAttribute("xformOp:translate").Get()
    stage.GetRootLayer().Save()
    return np.asarray(offset) + [0, 0, radius]

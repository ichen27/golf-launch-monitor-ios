"""One development swing in three fixed RTX cameras. Never fit on this replay."""

import json
from pathlib import Path

import numpy as np

from .omni_eval import fingerprint, preflight
from .omni_swing_capture import VIEWS, frame_name, ticks
from .physics_review import REFERENCE_PASSES, validate

IMPACT = 324
WINDOW = range(322, 349)


def _local(path):
    path = Path(path).absolute()
    if path.resolve() != path:
        raise ValueError("Expected a direct reference path")
    return path


def _audit(frames, rig):
    folder = _local(frames / "divot")
    _local(folder / "complete.json")
    validate(folder, rig, ["Fairway"], [*VIEWS, "Detail"], ticks(detail=True))
    files = list(folder.rglob("*.png"))
    if any(p.stat().st_nlink != 1 for p in files):
        raise ValueError("Expected individual reference files")
    if fingerprint(frames, files) != REFERENCE_PASSES["divot"]:
        raise ValueError("Wrong Fairway reference frames")
    return folder


def _native(view, camera):
    # Behind was displayed clockwise in the portrait raster. Undo it once,
    # so native right = portrait down, native up = portrait right.
    portrait = view == "Behind"
    size = (540, 960) if portrait else (960, 540)
    if (camera["width"], camera["height"]) != size:
        raise ValueError("Unexpected camera orientation")
    if portrait:
        right, up, forward = np.asarray(camera["matrix"])
        return dict(
            camera,
            matrix=np.array([-up, right, forward]).tolist(),
            width=960,
            height=540,
        )
    return camera


def _images(folder, view):
    import cv2

    result = np.empty((len(WINDOW), 540, 960), dtype=np.uint8)
    for i, tick in enumerate(WINDOW):
        image = cv2.imread(str(folder / frame_name(tick)), cv2.IMREAD_GRAYSCALE)
        if image is None:
            raise ValueError(f"Missing {view} frame at tick {tick}")
        if view == "Behind":
            image = cv2.rotate(image, cv2.ROTATE_90_COUNTERCLOCKWISE)
        if image.shape != result.shape[1:]:
            raise ValueError(f"Wrong {view} raster at tick {tick}")
        result[i] = image
    return result


def _truth(arc):
    if (
        arc["fps"] != 240
        or arc["impact"] != IMPACT
        or arc["position_axes"] != ["forward", "right", "up"]
    ):
        raise ValueError("Unexpected reference frame or timing")
    # Positions are offsets from the initial centre in Dimple axes. Arc Lab
    # stores the initial velocity separately in forward/up/right order.
    positions = np.asarray(arc["positions_m"])[WINDOW.start : WINDOW.stop] + [
        0,
        0,
        0.021335,
    ]
    velocity = np.asarray(arc["velocity_mps"])[[0, 2, 1]]
    return dict(positions=positions, velocity=velocity)


def reference(scenes: Path, frames: Path):
    """Return camera, impact-relative 240 Hz ticks, luma and separate score labels.

    Supply the coupled Release and original Frames directories. Only integer
    Fairway divot-pass PNGs enter inference. Never pass truth to the detector.
    """
    scenes = _local(scenes)
    receipt = preflight(scenes)
    folder = _audit(_local(frames), receipt["rig"])
    cameras = json.loads((scenes / "venues.json").read_text())["cameras"]
    arc = json.loads((scenes / "physics.json").read_text())
    return {
        view.lower(): (
            _native(view, cameras[view.lower()]),
            np.arange(WINDOW.start, WINDOW.stop) - IMPACT,
            _images(folder / f"Fairway-{view}", view),
            _truth(arc),
        )
        for view in VIEWS
    }

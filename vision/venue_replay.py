"""Fixed-camera review layer for the coupled seven-iron RTX captures.

Use only for viewing. The guide, held finish and projected spheres never
enter app_rtx, camera_movie or training inputs.
"""

import json
from pathlib import Path

import numpy as np

from .omni_swing_capture import VIEWS
from .omni_swing_movies import LABELS, _comparison, _layout, _video
from .venue_contact import rebound
from .venue_depth import range_path, unobstructed

IMPACT, FINISH = 324, 588
INDOOR = {"Home", "Bay"}


def project(stage, view, points, size):
    from pxr import UsdGeom

    camera = UsdGeom.Camera.Get(stage, "/World/" + view).GetCamera(IMPACT)
    clip = camera.frustum
    matrix = np.asarray(clip.ComputeViewMatrix()) @ np.asarray(
        clip.ComputeProjectionMatrix()
    )
    projected = np.c_[points, np.ones(len(points))] @ matrix
    depth = projected[:, 3]
    half = np.asarray(size) / 2
    xy = (
        half
        - 0.5
        + (projected[:, :2] / np.maximum(depth[:, None], 1e-6)) * half * [1, -1]
    )
    radius = UsdGeom.Sphere.Get(stage, "/World/ShotBall").GetRadiusAttr().Get()
    pixels = (
        radius
        * size[0]
        * camera.focalLength
        / camera.horizontalAperture
        / np.maximum(depth, 1e-6)
    )
    inside = (depth > 0) & ((xy >= 0) & (xy < size)).all(axis=1)
    return xy, pixels, inside


def sphere(frame, point, radius, venue):
    """A shaded regulation ball with fractional pixel coverage in BGR."""
    x, y = point
    h, w = frame.shape[:2]
    x0, y0 = max(0, int(x - radius - 2)), max(0, int(y - radius - 2))
    x1, y1 = min(w, int(x + radius + 3)), min(h, int(y + radius + 3))
    if x0 >= x1 or y0 >= y1:
        return
    v, u = np.mgrid[y0:y1, x0:x1]
    u, v = (u - x) / radius, (v - y) / radius
    r2 = u * u + v * v
    z = np.sqrt(np.clip(1 - r2, 0, 1))
    light = np.clip(0.72 * z - 0.6 * v - 0.35 * u, 0, 1)
    base = {"Home": [23, 109, 244], "Bay": [45, 237, 248]}.get(venue, [244, 244, 244])
    rgb = (
        np.array(base) * (0.48 + 0.55 * light[..., None]) + 48 * light[..., None] ** 18
    )
    alpha = np.clip(0.5 + radius * (1 - np.sqrt(r2)), 0, 1)[..., None]
    tile = frame[y0:y1, x0:x1]
    tile[:] = tile * (1 - alpha) + rgb.clip(0, 255) * alpha


def trace(frame, xy, visible, tick, indoor):
    """A short return trail indoors and a fading shot line outdoors."""
    import cv2

    # Never join disjoint visible runs through a wall or across the eye.
    start = max(IMPACT, tick - (38 if indoor else 960))
    path = xy[start : tick + 1]
    ok = visible[start : tick + 1]
    if not ok.any():
        return
    ends = np.flatnonzero(np.diff(np.r_[False, ok, False])).reshape(-1, 2)
    overlay = frame.copy()
    for a, b in ends:
        if b - a < 2:
            continue
        pts = np.rint(path[a:b] * 16).astype(np.int32)
        cv2.polylines(overlay, [pts], False, (26, 30, 39), 4, cv2.LINE_AA, 4)
        cv2.polylines(
            overlay,
            [pts],
            False,
            (50, 173, 255) if not indoor else (205, 248, 255),
            2,
            cv2.LINE_AA,
            4,
        )
    alpha = 0.42 if indoor else 0.74
    cv2.addWeighted(overlay, alpha, frame, 1 - alpha, 0, dst=frame)


def draw_shadow(frame, point, radius, clearance):
    import cv2

    if clearance > 0.34 or radius < 1 or not np.isfinite(point).all():
        return
    x, y = np.rint(point).astype(int)
    if not (0 <= x < frame.shape[1] and 0 <= y < frame.shape[0]):
        return
    r = round(radius * 1.5)
    box = frame[max(0, y - r) : y + r + 1, max(0, x - r) : x + r + 1]
    shade = box.copy()
    cv2.ellipse(
        shade,
        (min(x, r), min(y, r)),
        (r, max(1, r // 3)),
        0,
        0,
        360,
        (14, 12, 12),
        -1,
        cv2.LINE_AA,
    )
    alpha = 0.42 * max(0, 1 - clearance / 0.34)
    cv2.addWeighted(shade, alpha, box, 1 - alpha, 0, dst=box)


def series(root, stage, venue):
    if venue in INDOOR:
        return rebound(root, venue)
    origin = np.asarray(
        stage.GetPrimAtPath("/World/ShotBall")
        .GetAttribute("xformOp:translate")
        .Get(IMPACT)
    )
    if venue == "Range":
        path = range_path(stage, json.loads((root / "level.json").read_text()))
        label = "First range turf intersection, then level rebound and rollout draped over local turf"
    else:
        arc = json.loads((root / "physics.json").read_text())
        path = origin + np.asarray(arc["positions_m"]) * [1, -1, 1]
        label = "Terrain-aware Arc Lab flight, bounce and roll"
    return dict(
        positions_m=path.tolist(),
        fps=240,
        impact=IMPACT,
        rest_tick=len(path) - 1,
        model=label,
    )


def movie(root, source, stage, venue, view, motion, size, audit, *, guides=True):
    """Draw the same physical path with or without the optional viewing aids."""
    import cv2
    from PIL import Image

    indoor = venue in INDOOR
    points = np.asarray(motion["positions_m"])
    xy, radius, visible = project(stage, view, points, size)
    end = len(points) - 1
    later = np.flatnonzero(visible & (np.arange(len(points)) > FINISH))
    if later.size:
        visible[later] = unobstructed(stage, view, points[later])
    if indoor:
        floor = motion["floor_z_m"]
        below = points.copy()
        below[:, 2] = floor
        shadow = project(stage, view, below, size)[0]
        # Include exact sub-tick contact in the guide, between video frames.
        for event in motion["contacts"] if guides else ():
            k = round(event["tick"])
            center = np.array([event["position_m"]])
            xy[k] = project(stage, view, center, size)[0][0]
    wall = None
    if venue == "Home":
        from .practice_wall import make_wall

        wall = make_wall(root, view, motion["changed_objects"][0])
    stem = f"{venue}-{view}"
    group = "divot" if venue == "Fairway" else "mats"
    folder = source / group / stem
    last = int(np.flatnonzero(visible)[-1])
    stop = max(FINISH, min(end, last + 96))
    audit[stem] = dict(
        last_visible_tick=last, rest_tick=motion["rest_tick"], stop_tick=stop
    )
    print(stem, audit[stem], flush=True)
    plate = None
    for t in range(4, stop + 8, 8):
        if t <= FINISH:
            plate = cv2.imread(str(folder / f"{t:03}.png"))
            if plate is None or plate.shape[:2] != size[::-1]:
                raise ValueError(f"Missing original {stem} at {t}")
            if wall is not None:
                wall(plate, t)
        frame = plate.copy()
        i = min(t, end)
        if t > IMPACT:
            if indoor and t > 336 and visible[i]:
                draw_shadow(
                    frame, shadow[i], radius[i], points[i, 2] - floor - 0.021335
                )
            if guides:
                trace(frame, xy, visible, i, indoor)
            if visible[i]:
                # The source contains the ball until tick 336 indoors and
                # through the original follow-through in outdoor scenes.
                if t > (336 if indoor else FINISH):
                    sphere(frame, xy[i], radius[i], venue)
                if guides and (radius[i] < 2.7 or (indoor and t < end - 3)):
                    center = tuple(np.rint(xy[i]).astype(int))
                    r = max(4, round(radius[i] + 3))
                    cv2.circle(frame, center, r, (32, 47, 60), 2, cv2.LINE_AA)
                    cv2.circle(frame, center, r, (244, 255, 253), 1, cv2.LINE_AA)
        yield Image.fromarray(cv2.cvtColor(frame, cv2.COLOR_BGR2RGB))


def comparison(out, view):
    """Keep all panels synchronized. Hold the end of each shorter movie."""
    import cv2
    from PIL import Image

    clips = {name: cv2.VideoCapture(str(out / f"{name}-{view}.mp4")) for name in LABELS}
    counts = {name: int(c.get(cv2.CAP_PROP_FRAME_COUNT)) for name, c in clips.items()}
    if min(counts.values()) < 74:
        raise ValueError("Incomplete fixed-camera movie")
    frames = {}

    def panel(stem, index):
        name = stem.split("-")[0]
        if index < counts[name]:
            ok, frame = clips[name].read()
            if not ok:
                raise ValueError("Truncated " + stem)
            frames[name] = Image.fromarray(cv2.cvtColor(frame, cv2.COLOR_BGR2RGB))
        return frames[name]

    try:
        yield from _comparison(out, view, panels=panel, count=max(counts.values()))
    finally:
        for capture in clips.values():
            capture.release()


def extend(root, source, out):
    """Called only after the current gallery and its source frames verify."""
    import cv2
    from pxr import Usd

    cv2.setNumThreads(1)
    audit = {}
    for venue in LABELS:
        stage = Usd.Stage.Open(str(root / venue / "Views.usda"))
        motion = series(root, stage, venue)
        (out / (venue + ".json")).write_text(json.dumps(motion, allow_nan=False))
        for view in VIEWS:
            path = out / f"{venue}-{view}.mp4"
            path.rename(out / ("Original-" + path.name))
            size = (540, 960) if view == "Behind" else (960, 540)
            _video(
                path, size, movie(root, source, stage, venue, view, motion, size, audit)
            )
    for view in VIEWS:
        path = out / f"All-{view}.mp4"
        path.rename(out / ("Original-" + path.name))
        _video(path, _layout(view)[0], comparison(out, view))
    (out / "visibility.json").write_text(json.dumps(audit, indent=2))
    template = Path(__file__).with_name("omni_swing_gallery.html").read_text()
    if "dataset.roomReplay" not in template:
        raise ValueError("Expected fixed-camera player")
    (out / "index.html").write_text(
        template.replace(
            "<body>", '<body data-room-replay="true" data-flight="Flight.mp4">'
        )
    )

"""Lead Ultra Wide geometry and separate, contact-relative landmark labels."""

import numpy as np

from flight import RADIUS
from vision.matched_camera import basis
from vision.range_labels import project as pinhole

FPS = 240
TICKS = tuple(range(-12, 25))
WIDTH, HEIGHT = 960, 540
HORIZONTAL_FOV = 106.20069885253906
FOCAL = WIDTH / (2 * np.tan(np.deg2rad(HORIZONTAL_FOV / 2)))


def camera(rng, tee_m, *, close=False):
    """Sample the historical Lead mount, or a closer apparent-size stress test."""
    if not np.isfinite(tee_m) or tee_m < 0:
        raise ValueError("Expected a nonnegative tee gap in metres")
    for _ in range(400):
        if close:
            eye = rng.uniform([0.05, 0.60, 0.52], [0.40, 1.00, 0.97])
        else:
            eye = rng.uniform([0.05, 0.80, 0.72], [0.43, 1.50, 1.43])
        az, pitch, roll = rng.uniform([0, 33, -5], [42, 66, 5])
        axes = basis(*np.deg2rad([az - 90, -pitch, roll]))
        c = dict(
            view="lead",
            landscape=True,
            lens="ultraWide",
            sensor_size=[1920, 1080],
            clock_hz=FPS,
            width=WIDTH,
            height=HEIGHT,
            cx=(WIDTH - 1) / 2,
            cy=(HEIGHT - 1) / 2,
            focal=float(FOCAL),
            eye=eye.tolist(),
            matrix=axes.tolist(),
            horizontal_fov_deg=HORIZONTAL_FOV,
            pitch_deg=float(pitch),
            roll_deg=float(roll),
            mount="close" if close else "standard",
            world_axes=["forward_m", "right_m", "up_m"],
        )
        x, y, d = project(c, [0.0, 0.0, RADIUS + tee_m])
        if close:
            if 215 <= x <= 405 and 320 <= y <= 380 and 14 <= d <= 17.5:
                return c
        elif 240 <= x <= 420 and 200 <= y <= 365 and 7 <= d <= 16:
            return c
    raise ValueError("Could not place the address inside the Lead guide")


def project(cam, xyz):
    """Project world metres to x, y, nominal diameter. Preserve off-screen poses."""
    p = np.asarray(xyz, dtype=float)
    if p.shape[-1:] != (3,) or not np.isfinite(p).all():
        raise ValueError("Expected finite xyz landmarks")
    points = p.reshape(-1, 3)
    front = (points - cam["eye"]) @ cam["matrix"][2] > 0
    # The same finite sentinel as the Lead RTX export. Never a valid target.
    out = np.full_like(points, -10000.0)
    xy, depth = pinhole(cam, points[front])
    out[front, :2] = xy
    out[front, 2] = 2 * RADIUS * cam["focal"] / depth
    return out.reshape(p.shape)


def _motion(times, values, ball):
    """Use exact subframes when provided. Otherwise interpolate adjacent poses."""
    if callable(values):
        return lambda t: np.asarray(values(t), dtype=float)
    points = np.asarray(values, dtype=float)
    if points.shape != (len(TICKS), 3) or not np.isfinite(points).all():
        raise ValueError("Expected one finite 3D landmark per image")
    # Never start linear ball motion before contact on an off-phase clock.
    if ball and not np.any(times == 0):
        i = np.searchsorted(times, 0.0)
        times = np.insert(times, i, 0.0)
        points = np.insert(points, i, points[i - 1], axis=0)

    def position(t):
        i = min(max(1, np.searchsorted(times, t)), len(times) - 1)
        f = (t - times[i - 1]) / (times[i] - times[i - 1])
        return points[i - 1] + f * (points[i] - points[i - 1])

    return position


def _row(cam, t, readout_s, position):
    """Solve the exposure time for the row that sees the moving landmark."""
    mid = t
    for _ in range(20):
        p = position(mid)
        xy = project(cam, p)
        row = np.clip((xy[1] + 0.5) / HEIGHT, 0.0, 1.0)
        update = t + readout_s * (row - 0.5)
        if abs(update - mid) < 1e-9:
            return p.tolist(), xy.tolist(), float(mid)
        mid = update
    raise ValueError("Lead rolling-shutter row failed to converge")


def in_frame(point):
    x, y = point[:2]
    return bool(-0.5 <= x < WIDTH - 0.5 and -0.5 <= y < HEIGHT - 0.5)


def target(frame, name):
    """Only label verified-visible, unmixed exposures of the relevant phase."""
    if frame["tick"] == 0 or frame[name + "_visible"] is not True:
        return False
    t = frame[name + "_row_s"]
    half = frame["exposure_s"] / 2
    if name == "club":
        return bool(frame["tick"] != TICKS[0] and t + half < 0)
    wall = frame["first_contact_s"]
    return bool(
        frame["hit"]
        and t - half > 0
        and frame["ball_px"][2] >= 2
        and (wall is None or t + half < wall)
    )


def validate_times(times, readout_s, exposure_s, first_contact_s):
    if (
        times.shape != (len(TICKS),)
        or not np.isfinite(times).all()
        or not np.allclose(np.diff(times), 1 / FPS, atol=1e-10, rtol=0)
        or abs(times[-TICKS[0]]) > 0.5 / FPS + 1e-10
        or not 0 <= abs(readout_s) <= 1 / FPS
        or not 0 <= exposure_s <= 1 / FPS
        or (first_contact_s is not None and not 0 < first_contact_s < np.inf)
    ):
        raise ValueError("Invalid 240 Hz sequence, trigger phase or exposure")


def labels(
    cam,
    times_s,
    ball_m,
    head_m,
    *,
    readout_s=0.0,
    exposure_s=0.0,
    visible=None,
    hit=True,
    first_contact_s=None,
):
    """Times relative to t=0 strike. Visibility columns are ball, face landmark."""
    times = np.asarray(times_s, dtype=float)
    validate_times(times, readout_s, exposure_s, first_contact_s)
    if visible is not None:
        visible = np.asarray(visible)
        if visible.shape != (len(TICKS), 2) or visible.dtype != np.bool_:
            raise ValueError("Expected a boolean visibility pair per image")
    ball = _motion(times, ball_m, True)
    club = _motion(times, head_m, False)
    frames = []
    for i, (tick, t) in enumerate(zip(TICKS, times, strict=True)):
        f = dict(
            tick=tick,
            time_s=float(t),
            readout_s=float(readout_s),
            exposure_s=float(exposure_s),
            hit=bool(hit),
            first_contact_s=None if first_contact_s is None else float(first_contact_s),
        )
        for j, (name, motion) in enumerate((("ball", ball), ("club", club))):
            p, xy, mid = _row(cam, t, readout_s, motion)
            f[name + "_m"] = p
            f[name + "_px"] = xy[: 3 - j]
            f[name + "_row_s"] = mid
            inside = in_frame(xy)
            f[name + "_in_frame"] = inside
            known = None if visible is None else bool(visible[i, j])
            f[name + "_visible"] = known if inside else False
            f[name + "_target"] = target(f, name)
        frames.append(f)
    return frames

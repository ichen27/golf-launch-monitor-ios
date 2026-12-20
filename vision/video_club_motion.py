"""Regularised club and two-arm fit for an existing video swing in Y-up metres."""

import numpy as np
from scipy.interpolate import PchipInterpolator
from scipy.ndimage import gaussian_filter1d, maximum_filter1d
from scipy.spatial.transform import Rotation

from vision.omni_equipment import club_spec
from vision.video_club_assets import sweet_spot, wrist_offsets
from vision.video_club_clearance import repair
from vision.video_club_refine import (
    fit_spans,
    smooth_hinge,
    smooth_samples,
    smooth_twist,
)
from vision.video_swing_rig import (
    _CALF,
    _LOWER,
    _THIGH,
    _UPPER,
    _grip,
    _limb,
    _norm,
    _positions,
    _unit,
)


def _curves(t, keys, values):
    return PchipInterpolator(keys, np.array(values, float), axis=0)(
        np.clip(t, keys[0], keys[-1])
    )


def reference(t, top, hit, fps, club, lefty, events, hands):
    """Segment the clock by source marks. HD windows can include a long setup."""
    if not (0 < top < hit < len(t) and np.isfinite(fps) and fps > 0):
        raise ValueError("Missing swing landmarks")
    swing = hit - top
    if events:
        toe, mid, down, follow = events
        if not (0 < toe < mid < top < down < hit < follow < len(t)):
            raise ValueError("Source events out of order")
    else:
        # Find the upward pass through a waist-height threshold.
        start = max(0, top - round(1.2 * fps))
        heights = hands[start : top + 1, 1]
        up = np.flatnonzero(heights < np.min(heights) + 0.28 * np.ptp(heights))
        toe = start + int(up[-1]) if len(up) else top * 0.54
        toe = np.clip(
            toe, max(0.12 * top, top - 0.54 * fps), top - 0.18 * min(top, fps)
        )
        mid = toe + 0.44 * (top - toe)
        down = top + 0.52 * swing
        follow = hit + 0.36 * swing
    start = max(0, toe - min(0.46 * fps, 1.28 * (top - toe)))
    length = club_spec(club)["shaft_span_m"]
    lie = np.deg2rad(club_spec(club)["lie_deg"])
    # The player may stop short of parallel at the top.
    turn = np.clip(
        231 + 65 * (hands[top, 1] - 1.34) + (8 if club == "Driver" else 0), 201, 274
    )
    # Shaft angles are a prior in a tilted swing plane, never measurements.
    wrap = max(follow + 0.5, hit + 1.19 * swing)
    end = max(wrap + 0.5, hit + 1.97 * swing)
    settle = end + 1.6 * swing
    knots = [start, toe, mid, top, down, hit, follow, wrap, end, settle]
    angles = _curves(t, knots, [-2, -90, -154, -turn, -162, -6, 141, 277, 310, 254])
    out = _curves(t, knots, [0, -10, 0, 2, -1, 0, -9, 19, 30, 7])
    phase = np.deg2rad(angles)
    side = -1 if lefty else 1
    target = np.array([side, 0.0, 0.0])
    base = np.array([0.0, -np.sin(lie), np.cos(lie)])
    normal = np.array([0.0, np.cos(lie), np.sin(lie)])
    theta = np.deg2rad(out)
    motion = np.cos(phase[:, None]) * base + np.sin(phase[:, None]) * target
    direction = motion * np.cos(theta[:, None]) + normal * np.sin(theta[:, None])
    perpendicular = np.cos(phase[:, None]) * target - np.sin(phase[:, None]) * base
    roll = np.deg2rad(
        side * _curves(t, knots, [0, -60, -82, -96, -71, -3, 77, 102, 116, 110])
    )
    return direction, perpendicular, roll, length, start, phase


def ray_error(direction, camera, rays):
    """Signed differences in the image, in degrees. These are fit residuals."""
    if not rays:
        return np.array([])
    screen = np.stack((camera["right"], -np.array(camera["up"])))
    ids = np.array([o["key"] for o in rays])
    uv = direction[ids] @ screen.T
    delta = np.array([[o["dx"], o["dy"]] for o in rays])
    cross = uv[:, 0] * delta[:, 1] - uv[:, 1] * delta[:, 0]
    return np.rad2deg(np.arctan2(cross, (uv * delta).sum(1)))


def refine(prior, camera, rays, sideways, hit):
    """Smooth a sparse sequence of signed image-plane line corrections.

    Rotating about the view axis leaves the unobserved depth component
    unchanged. Softly reject contradictory rays instead of flipping the shaft.
    """
    if not rays:
        return prior.copy(), 0, sideways
    keys = np.asarray([o["key"] for o in rays], int)
    if len(set(keys)) != len(keys) or np.min(keys) < 0 or np.max(keys) >= len(prior):
        raise ValueError("Expected unique in-range shaft observations")
    error = ray_error(prior, camera, rays)
    confidence = np.array([o["confidence"] for o in rays])
    manual = np.array([o["source"] == "manual" for o in rays])
    if not np.all((confidence >= 0) & (confidence <= 1)):
        raise ValueError("Invalid ray confidence")
    ok = abs(error) < np.where(manual, 135, 65)
    w = ok * confidence**2 * np.where(manual, 96, 17) / (1 + (abs(error) / 48) ** 2)
    n = len(prior)
    slow = max(1, n / 130)
    d1 = np.diff(np.eye(n), axis=0)
    d2 = np.diff(d1, axis=0)
    a = 0.10 * np.eye(n) + 1.6 * slow**2 * d1.T @ d1 + 3.2 * slow**4 * d2.T @ d2
    b = np.zeros(n)
    # A player can hold a finish or bring the club back down. On long
    # tails interpolate the reviewed orientations rather than freezing
    # the clock at a nominal finish.
    late = (keys > hit + 9) & manual
    if late.any():
        idx = np.flatnonzero(late)
        late_error = np.unwrap(np.deg2rad(error[idx]), period=2 * np.pi)
        guide = np.interp(np.arange(n), np.r_[hit + 6, keys[idx]], np.r_[0, late_error])
        active = np.arange(n) > hit + 6
        a[active, active] += 1.2
        b[active] += 1.3 * guide[active]
        error[idx] = np.rad2deg(late_error)
        ok[idx] = True
        w[idx] = 50 * confidence[idx] ** 2
    a[keys, keys] += w
    b[keys] += w * np.deg2rad(error)
    # Unseen delivery must not inherit the rotation at the top or finish.
    if hit not in keys[ok]:
        a[hit, hit] += 52
    angle = np.linalg.solve(a, b)
    axis = np.asarray(camera["toward"])
    correction = Rotation.from_rotvec(-angle[:, None] * axis)
    return correction.apply(prior), int(ok.sum()), correction.apply(sideways)


def _axes(direction, perpendicular, roll):
    """Parallel-transport the reference face to the fitted shaft, then roll."""
    z = -_unit(direction)
    x = _unit(perpendicular - (perpendicular * z).sum(1)[:, None] * z)
    y = np.cross(z, x)
    front = np.cos(roll[:, None]) * x + np.sin(roll[:, None]) * y
    return np.stack((front, np.cross(z, front), z), axis=2)


def _seated(shoulders, mid, offsets):
    """Keep both wrists in reach by moving the handle as one rigid object."""
    pair = mid[:, None] + offsets
    moved = _grip(shoulders, pair).mean(1) - offsets.mean(1)
    # Both forearms must still reach after smoothing the bend directions.
    for _ in range(3):
        for i in (0, 1):
            v = moved + offsets[:, i] - shoulders[:, i]
            d = _norm(v)
            moved += _unit(v) * (np.clip(d, 0.064, _UPPER + _LOWER - 0.0001) - d)
    return moved


def fit_depth(shaft, sideways, hands, body, view, rays, length, hit, start):
    """Choose an out-of-image-plane tilt using visible lengths and clearance.

    Explore tilts along the same projected direction. A smoothness term
    discourages switching depth branches when the shaft is foreshortened.
    """
    eye = np.array(view["toward"])
    dot = np.clip(shaft @ eye, -0.999999, 0.999999)
    horizontal = shaft - dot[:, None] * eye
    horizontal = horizontal / np.maximum(_norm(horizontal), 1.0e-8)
    raw = np.arcsin(dot)
    grid = np.deg2rad(np.arange(-84, 85, 4))
    shapes = (
        horizontal[:, None, :] * np.cos(grid)[None, :, None]
        + eye * np.sin(grid)[None, :, None]
    )
    n = len(shaft)
    cost = ((grid[None, :] - raw[:, None]) / 0.51) ** 2
    for row in rays:
        i = row["key"]
        if row["source"] != "manual" or "head_x" not in row:
            continue
        fraction = np.hypot(
            row["head_x"] - row["hand_x"], row["head_y"] - row["hand_y"]
        ) / (view["scale"] * (length - 0.08))
        cost[i] += row["confidence"] * ((np.cos(grid) - min(fraction, 1.0)) / 0.15) ** 2
    for j, radius in [
        (4, 0.185),
        (3, 0.145),
        (2, 0.194),
        (1, 0.183),
        (6, 0.117),
        (10, 0.117),
    ]:
        delta = body[:, j] - hands
        along = np.clip(np.einsum("tki,ti->tk", shapes, delta), 0.03, length - 0.075)
        distance = np.linalg.norm(delta[:, None] - shapes * along[:, :, None], axis=2)
        cost += np.maximum(0, (radius - distance) / 0.028) ** 2
    fixed = np.maximum(
        np.exp(-0.5 * ((np.arange(n) - hit) / 1.05) ** 2),
        np.exp(-0.5 * (np.maximum(0, np.arange(n) - start) / 1.4) ** 2),
    )
    cost += fixed[:, None] * ((grid[None, :] - raw[:, None]) / 0.07) ** 2
    prev = []
    for t in range(1, n):
        speed = grid[:, None] - grid[None, :] + raw[t] - raw[t - 1]
        total = cost[t - 1, :, None] + (speed / 0.21) ** 2
        prev.append(total.argmin(0))
        cost[t] += total.min(0)
    index = [cost[-1].argmin()]
    for link in reversed(prev):
        index.append(link[index[-1]])
    change = gaussian_filter1d(grid[index[::-1]] - raw, 1.0, mode="nearest") * (
        1 - fixed
    )
    pivot = Rotation.from_rotvec(np.cross(horizontal, eye) * change[:, None])
    return pivot.apply(shaft), pivot.apply(sideways)


def avoid_body(center, shaft, body, length, shoulders, offsets, chest):
    """Smoothly move the grip when the shaft crosses a head or trunk proxy."""
    tests = [(4, 0.168), (3, 0.116), (2, 0.159), (1, 0.165)]
    for _ in range(6):
        targets = [(body[:, j], radius) for j, radius in tests]
        for mix in (0.35, 0.65):
            targets.append((body[:, 1] * mix + body[:, 2] * (1 - mix), 0.17))
        for side, j in enumerate((6, 10)):
            upper, _, _ = _limb(
                shoulders[:, side],
                body[:, j + 1],
                center + offsets[:, side],
                _UPPER,
                _LOWER,
                -chest,
            )
            for fraction, radius in (
                (0.0, 0.10),
                (0.21, 0.096),
                (0.44, 0.08),
                (0.68, 0.065),
                (0.87, 0.052),
            ):
                targets.append((shoulders[:, side] + fraction * upper, radius))
        for base, radius in targets:
            line = np.clip(
                np.sum((base - center) * shaft, axis=1), -0.092, length - 0.08
            )
            delta = center + line[:, None] * shaft - base
            dist = _norm(delta)
            amount = np.maximum(radius - dist, 0)
            if amount.max() < 0.001:
                continue
            # Use a consistent side while the segment overlaps a body part.
            guide = gaussian_filter1d(delta * amount, 2.6, axis=0, mode="nearest")
            guide -= np.sum(guide * shaft, axis=1, keepdims=True) * shaft
            v = np.where(_norm(guide) > 1e-6, guide, delta)
            move = v / np.maximum(_norm(v), 1e-7) * amount
            move = gaussian_filter1d(move, 1.12, axis=0, mode="nearest")
            center = _seated(shoulders, center + move, offsets)
    return center


def fit_roll(axes, shoulders, elbows, center, lefty, hit, start):
    """Pick a smooth roll with space for both arms around the handle.

    Compare discrete wrist frames on the same shaft. Penalise forearms
    reaching across the grip, sleeve contacts and overextension. Roll
    confidence rises at setup and impact. This does not recover face angle.
    """
    count = len(axes)
    grid = np.deg2rad(np.arange(-180, 180, 10))
    rotations = Rotation.from_euler("Z", grid).as_matrix()
    basis = axes[:, None] @ rotations[None]
    offset = wrist_offsets(lefty) @ basis.swapaxes(-1, -2)
    wrist = center[:, None, None, :] + offset
    v = wrist - shoulders[:, None]
    dist = _norm(v)
    axis = v / np.maximum(dist, 1.0e-7)
    reach = np.clip(dist, 0.064, _UPPER + _LOWER - 0.0001)
    along = (_UPPER**2 - _LOWER**2 + reach**2) / (2 * reach)
    height = np.sqrt(np.maximum(0, _UPPER**2 - along**2))
    hint = (elbows - shoulders)[:, None]
    pole = hint - axis * (hint * axis).sum(-1, keepdims=True)
    hinge = (
        shoulders[:, None]
        + along * axis
        + height * pole / np.maximum(_norm(pole), 1.0e-7)
    )
    shaft = axes[:, None, None, :, 2]
    error = (np.maximum(0, dist - reach) ** 2).sum(axis=(2, 3)) / 0.042**2
    for f in (0.08, 0.15, 0.25, 0.4, 0.6, 0.85, 1.0):
        x = offset * (1 - f) + f * (hinge - center[:, None, None, :])
        radial = _norm(
            x - shaft * np.minimum((x * shaft).sum(-1, keepdims=True), 0.102)
        )
        radius = 0.043 - 0.003 * f
        error += np.square(np.maximum(0.0, radius - radial) / 0.009).sum((2, 3))
    # Prefer elbows to stay on the same side of the shaft as the hands.
    radial_offset = offset - shaft * (shaft * offset).sum(-1, keepdims=True)
    elbow_outward = ((hinge - wrist) * radial_offset).sum(-1) / 0.05
    error += np.square(np.minimum(0, elbow_outward + 0.012) / 0.13).sum(-1)
    t = np.arange(count)
    fixed = np.maximum(
        np.exp(-0.5 * ((t - hit) / 0.68) ** 2),
        np.exp(-0.5 * (np.maximum(0, t - start) / 2) ** 2),
    )
    error += grid[None] ** 2 * (0.47 + 80 * fixed[:, None])
    diff = grid[:, None] - grid[None, :]
    price = (np.angle(np.exp(1j * diff)) / 0.45) ** 2
    path = []
    for i in range(1, count):
        total = error[i - 1, :, None] + price
        path.append(total.argmin(axis=0))
        error[i] += total.min(axis=0)
    ids = [np.argmin(error[-1])]
    for link in reversed(path):
        ids.append(link[ids[-1]])
    correction = gaussian_filter1d(np.unwrap(grid[ids[::-1]]), 0.86, mode="nearest")
    correction -= 2 * np.pi * np.rint(correction[hit] / (2 * np.pi))
    correction -= correction[hit] * np.exp(-0.5 * ((t - hit) / 1.02) ** 2)
    return axes @ Rotation.from_euler("Z", correction).as_matrix()


def bend_clear(upper, lower, normal, shoulder, handle, shaft):
    """Rotate only around the shoulder-wrist line to give the club room."""
    axis = _unit(upper + lower)
    angles = np.deg2rad(np.arange(-90, 91, 6))
    trial = (
        Rotation.from_rotvec((axis[:, None] * angles[None, :, None]).reshape(-1, 3))
        .as_matrix()
        .reshape(len(axis), len(angles), 3, 3)
    )
    elbow = shoulder[:, None] + np.einsum("tnij,tj->tni", trial, upper)
    wrist = shoulder + upper + lower
    cost = np.broadcast_to(angles[None] ** 2, elbow.shape[:2]).copy()
    for anchor, grid in (
        (
            wrist,
            [
                (0.10, 0.041),
                (0.17, 0.044),
                (0.26, 0.044),
                (0.4, 0.049),
                (0.60, 0.049),
                (0.8, 0.051),
                (1.0, 0.055),
            ],
        ),
        (
            shoulder,
            [(0.2, 0.087), (0.32, 0.088), (0.46, 0.073), (0.58, 0.067), (0.76, 0.058)],
        ),
    ):
        for f, r in grid:
            rel = anchor[:, None] * (1 - f) + elbow * f - handle[:, None]
            z = np.clip(np.sum(rel * shaft[:, None], axis=-1), -0.101, 0.90)
            dist = np.linalg.norm(rel - shaft[:, None] * z[:, :, None], axis=-1)
            cost += np.maximum(0, (r - dist) / 0.005) ** 2
    price = ((angles[:, None] - angles[None, :]) / 0.38) ** 2
    path = []
    for i in range(1, len(upper)):
        total = cost[i - 1, :, None] + price
        path.append(total.argmin(0))
        cost[i] += total.min(0)
    ids = [cost[-1].argmin()]
    for link in reversed(path):
        ids.append(link[ids[-1]])
    corrections = gaussian_filter1d(angles[ids[::-1]], 0.64, mode="nearest")
    turns = Rotation.from_rotvec(axis * corrections[:, None])
    return turns.apply(upper), turns.apply(lower), turns.apply(normal)


def solve(
    xyz,
    world,
    top,
    hit,
    fps,
    club,
    lefty,
    camera,
    rays,
    head,
    events=None,
    review_keys=(),
    recheck_keys=(),
    smooth=0.0,
    elbow_smooth=0.0,
    address_backoff_mm=0.0,
    detail_keys=(),
    detail_asset=None,
):
    """Return a rigid grip, a retargeted skeleton and per-clip diagnostics.

    Matrices act on column vectors. No hand-to-club drift is permitted at
    keyed samples. The club's face roll and ground location remain inferred.
    """
    if not 0 <= smooth <= 4 or not 0 <= elbow_smooth <= 4:
        raise ValueError("Expected a smoothing strength between 0 and 4")
    if not 0 <= address_backoff_mm <= 60:
        raise ValueError("Address backoff must be between 0 and 60 mm")
    count = len(xyz)
    t = np.arange(count)
    hands = xyz[:, [8, 12]].mean(1)
    prior, sideways, roll, length, start, _ = reference(
        t, top, hit, fps, club, lefty, events, hands
    )
    shaft, used, sideways = refine(prior, camera, rays, sideways, hit)
    # The strike and setup share a lie. A free image-axis rotation
    # can otherwise turn the head on its edge in a down-line camera.
    lie = np.deg2rad(club_spec(club)["lie_deg"])
    # Estimate a modest lie change only where both shaft and hands
    # are visible down the line at setup.
    tilt = np.arctan2(-shaft[0, 1], shaft[0, 2])
    if abs(camera["toward"][0]) > 0.76 and any(r["key"] <= start for r in rays):
        lie = np.clip(tilt, lie - 0.135, lie + 0.08)
    tee = np.array([0.0, -np.sin(lie), np.cos(lie)])
    idle_fit = np.clip(1 - np.maximum(t - start, 0) / max(0.07 * fps, 1), 0, 1)
    strike_fit = np.exp(-0.5 * ((t - hit) / (0.085 * (hit - top))) ** 2)
    blend = np.maximum(strike_fit, idle_fit)
    lateral = np.clip(shaft[:, 0], -0.195, 0.14)
    posed = tee[None, :] * np.sqrt(1 - lateral**2)[:, None]
    posed[:, 0] = lateral
    shaft = _unit(shaft * (1 - blend[:, None]) + posed * blend[:, None])
    across = np.broadcast_to(
        [-1.0, 0.0, 0.0] if lefty else [1.0, 0.0, 0.0], shaft.shape
    )
    sideways = sideways * (1 - blend[:, None]) + across * blend[:, None]
    shaft, sideways = fit_depth(
        shaft, sideways, hands, xyz, camera, rays, length, hit, start
    )
    axes = _axes(shaft, sideways, roll)
    if smooth:
        axes = fit_spans(axes, camera, rays, length, hit, start)
    # Soften discontinuities across low-frame-rate release frames.
    for _ in range(4):
        previous = Rotation.from_matrix(
            axes[:-1] @ axes[1:].transpose(0, 2, 1)
        ).as_rotvec()
        excess = np.maximum(0.0, 1 - np.deg2rad(83) / np.maximum(_norm(previous), 1e-9))
        adjustment = np.diff(
            previous * excess, axis=0, prepend=np.zeros((1, 3)), append=np.zeros((1, 3))
        )
        adjustment[hit] = 0
        axes = Rotation.from_rotvec(-0.52 * adjustment).as_matrix() @ axes
    shaft = -axes[:, :, 2]
    offsets = wrist_offsets(lefty) @ axes.transpose(0, 2, 1)
    center = hands - offsets.mean(1)
    # Fit a small common screen displacement at reviewed hand observations.
    view = np.array([camera["right"], -np.array(camera["up"])])
    scale = float(camera["scale"])
    support = np.zeros(count)
    shift = np.zeros_like(center)
    for o in rays:
        if o["source"] != "manual":
            continue
        k = o["key"]
        desired = (np.array([o["hand_x"], o["hand_y"]]) - camera["center"]) / scale
        diff = (desired - center[k] @ view.T) @ view
        weight = np.exp(-0.5 * ((t - k) / 2.5) ** 2)
        shift += (
            weight[:, None]
            * diff
            * np.minimum(1.0, 0.18 / max(np.linalg.norm(diff), 1e-6))
        )
        support += weight
    center += shift / np.maximum(1, support[:, None]) * 0.86

    axes = fit_roll(axes, xyz[:, [6, 10]], xyz[:, [7, 11]], center, lefty, hit, start)
    fixed = (t <= start) | (t == hit)
    if smooth:
        axes = smooth_twist(axes, fixed, smooth * 3.0)
    offsets = wrist_offsets(lefty) @ axes.transpose(0, 2, 1)
    # Use one estimated lie at address and at the marked strike. Blend
    # toward it over nearby keys without pinning the grip across a swing.
    clearance = np.array([np.min(head @ a) for a in axes[:, 1]])
    sweet = axes @ sweet_spot(club, lefty)
    ground = 0.018 if club == "Driver" else 0.002
    idle = t <= start
    ball_xz = np.median((center + sweet)[idle][:, [0, 2]], axis=0)
    if not np.any(idle):
        raise ValueError("No setup")
    approach = np.exp(-0.5 * ((t - hit) / max(0.55, (hit - top) * 0.105)) ** 2)
    address = np.exp(-0.5 * (np.maximum(t - start, 0) / max(1, 0.085 * fps)) ** 2)
    # A static lie precedes the swing. The marked impact is a visual
    # reference, never a claim of a measured hit.
    center[idle] = np.median(center[idle], axis=0) * 0.75 + center[idle] * 0.25
    forward = 1 - 2 * int(lefty)
    delta = ball_xz - (center[hit] + sweet[hit])[[0, 2]]
    delta = np.clip(delta, [-0.24, -0.19], [0.24, 0.19])
    center[:, [0, 2]] += approach[:, None] * delta
    weight = np.maximum(approach, address)
    center[:, 1] += weight * (-clearance + ground - center[:, 1])
    center[:, 1] = np.maximum(center[:, 1], -clearance + 0.001)
    shoulders = xyz[:, [6, 10]]
    # Where the required hand height cannot be reached, let the knees
    # flex. A bounded descent is preferable to stretching the forearm.
    initial = _seated(shoulders, center, offsets)
    lower = np.clip(initial[:, 1] - center[:, 1], 0, 0.115) * weight
    lower = gaussian_filter1d(maximum_filter1d(lower, 3), 1.0)
    root = xyz[:, 0].copy()
    root[:, 1] -= lower
    center[:, 1] -= lower * (1 - weight)
    center[:, 1] = np.maximum(center[:, 1], -clearance + 0.001)
    shift = root - xyz[:, 0]
    shoulders = shoulders + shift[:, None]
    center = _seated(shoulders, center, offsets)
    center = avoid_body(
        center,
        shaft,
        xyz + shift[:, None],
        length,
        shoulders,
        offsets,
        world[:, 2, :, 2],
    )
    if smooth:
        # Filter the common wrist midpoint. Cap each displacement and
        # project both sockets onto the simultaneous arm-reach constraint.
        midpoint = center + offsets.mean(1)
        desired = smooth_samples(midpoint, fixed, smooth * 1.35)
        displacement = desired - midpoint
        displacement *= np.minimum(1.0, 0.135 / np.maximum(_norm(displacement), 1e-8))
        adjusted = _seated(shoulders, center + displacement, offsets)
        center[~fixed] = adjusted[~fixed]
    if address_backoff_mm:
        # Match a stationary ball in the review scene. Move the grasp
        # back along the target line, and taper out across the takeaway.
        # Keep the strike and the rest of the motion unchanged.
        end = min(start + max(3, 0.17 * fps), float(top))
        progress = np.clip((t - start - 0.5) / max(end - start - 0.5, 0.01), 0, 1)
        amount = 1 - progress**2 * (3 - 2 * progress)
        amount[t >= top] = 0
        proposed = center.copy()
        proposed[:, 0] -= forward * amount * address_backoff_mm / 1000
        moved = _seated(shoulders, proposed, offsets)
        center[amount > 0] = moved[amount > 0]
    # Clamp estimated head clearances after collision constraints.
    for _ in range(6):
        gap = np.maximum(0.0008 - (center[:, 1] + clearance), 0)
        if gap.max() < 0.0001:
            break
        center[:, 1] += gap
        center = _seated(shoulders, center, offsets)
    wrists = center[:, None] + offsets
    out = world.copy()
    for i, sign in enumerate((1, -1)):
        k = 6 + 4 * i
        a, b, hinge = _limb(
            shoulders[:, i],
            xyz[:, k + 1] + shift,
            wrists[:, i],
            _UPPER,
            _LOWER,
            -world[:, 2, :, 2],
        )
        a, b, hinge = bend_clear(a, b, hinge, shoulders[:, i], center, shaft)
        if elbow_smooth:
            a, b, hinge = smooth_hinge(a, b, hinge, elbow_smooth)
        for j, bone in [(k, a), (k + 1, b)]:
            x = sign * _unit(bone)
            y = sign * hinge
            out[:, j] = np.stack([x, y, np.cross(x, y)], axis=2)
        out[:, k + 2] = axes
        k = 13 + 4 * i
        a, b, hinge = _limb(
            xyz[:, k] + shift,
            xyz[:, k + 1],
            xyz[:, k + 2],
            _THIGH,
            _CALF,
            world[:, 0, :, 2],
        )
        for j, bone in [(k, a), (k + 1, b)]:
            y = -_unit(bone)
            x = -hinge
            out[:, j] = np.stack([x, y, np.cross(x, y)], axis=2)
    body = _positions(root, out)
    if review_keys or recheck_keys or detail_keys:
        original_center = center.copy()
        repair(review_keys, body, out, center, axes, head, lefty, length, hit)
        repair(
            recheck_keys,
            body,
            out,
            center,
            axes,
            head,
            lefty,
            length,
            hit,
            original_center,
        )
        if detail_keys:
            from vision.video_detail_fit import accepts

            if detail_asset is None:
                raise ValueError("Detailed clearance requires a skinned golfer")
            repair(
                detail_keys,
                body,
                out,
                center,
                axes,
                head,
                lefty,
                length,
                hit,
                accept_pose=accepts(detail_asset),
            )
        body = _positions(root, out)
        shaft = -axes[:, :, 2]
        wrists = center[:, None] + wrist_offsets(lefty) @ axes.transpose(0, 2, 1)
        sweet = axes @ sweet_spot(club, lefty)
        clearance = np.array([np.min(head @ a) for a in axes[:, 1]])
    wrist_error = _norm(body[:, [8, 12]] - wrists).max()
    face = center + sweet
    error = ray_error(shaft, camera, rays)
    original = ray_error(prior, camera, rays)
    lowest = center[:, 1] + clearance
    step = Rotation.from_matrix(axes[1:] @ axes[:-1].transpose(0, 2, 1)).magnitude()
    stats = dict(
        ray_count=len(rays),
        rays_used=used,
        marked_directions=sum(int(o["source"] == "manual") for o in rays),
        impact_ray=any(o["key"] == hit for o in rays),
        prior_ray_median_deg=float(np.median(abs(original))) if rays else None,
        fitted_ray_median_deg=float(np.median(abs(error))) if rays else None,
        max_grip_gap_mm=float(1000 * wrist_error),
        min_head_height_mm=float(1000 * lowest.min()),
        impact_sole_height_mm=float(1000 * lowest[hit]),
        max_pelvis_drop_mm=float(1000 * lower.max()),
        max_hand_shift_mm=float(1000 * _norm(body[:, [8, 12]].mean(1) - hands).max()),
        max_club_step_deg=float(np.rad2deg(step).max()),
        setup_strike_offset_mm=float(
            1000 * np.linalg.norm((face[hit] - face[0])[[0, 2]])
        ),
        estimated_direction=forward,
    )
    return body, out, center, axes, stats

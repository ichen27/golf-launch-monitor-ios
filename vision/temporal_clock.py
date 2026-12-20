"""Offline contact timing for a model-triggered RGB stream.

The trigger bounds the search. It does not supply a contact observation. All
fits use sensor time, expressed internally in 240 Hz ticks. A visible club
silhouette is a projected approach cue, not a measured physical collision.
Uncertainties are conservative engineering tolerances, not calibrated odds.
"""

import math
from dataclasses import dataclass

import numpy as np
from scipy import ndimage

from vision.tee_registration import locate

HZ = 240.0


@dataclass(frozen=True)
class Audio:
    """Mono PCM on the camera clock. Require explicit measured synchronization.

    start_s is the timestamp assigned to the first sample on that clock.
    latency_s is residual recorder delay; propagation_s is sound travel time
    to the microphone. Both are subtracted from the recorded onset. sync_s
    bounds remaining timing uncertainty including both corrections. Use None
    instead of supplying audio with unknown timing.
    """

    samples: np.ndarray
    sample_rate: float
    start_s: float
    latency_s: float
    propagation_s: float
    sync_s: float


def _onset(audio, start, end):
    """Return a local transient only when isolated above the prior noise floor."""
    if audio is None:
        return None
    rate = audio.sample_rate
    sync = audio.sync_s
    delay = audio.latency_s + audio.propagation_s
    if (
        not np.isfinite([rate, sync, delay, audio.start_s]).all()
        or rate < 8000
        or min(audio.propagation_s, sync) < 0
        or audio.samples.ndim != 1
    ):
        raise ValueError("Invalid audio clock or mono PCM")
    origin = audio.start_s - delay
    i = max(0, math.floor((start - origin) * rate))
    j = min(len(audio.samples), math.ceil((end - origin) * rate))
    base = round(0.015 * rate)
    if i < base or i >= j or sync * HZ > 0.5:
        return None
    segment = np.asarray(audio.samples[i - base : j], dtype=float)
    if not np.isfinite(segment).all():
        return None
    # High-pass first differences. A trailing 0.3 ms energy envelope avoids
    # moving the detected onset ahead of a short impulse.
    width = max(2, round(0.0003 * rate))
    delta = np.diff(segment, prepend=segment[0])
    power = np.convolve(delta * delta, np.ones(width), mode="full")[: len(segment)]
    floor = float(np.mean(power[width:base]))
    window = power[base:]
    peak = int(np.argmax(window))
    height = float(window[peak])
    if not math.isfinite(height) or height <= max(0, 40 * floor):
        return None
    strong = np.flatnonzero(window >= height * 0.25)
    if strong[-1] - strong[0] > 0.004 * rate:
        return None
    onset = np.flatnonzero(window >= max(12 * floor, height * 0.08))[0]
    snr = 10 * math.log10(height / max(floor, height * 1e-12))
    return (origin + (i + onset) / rate) * HZ, sync * HZ + 0.1, snr


def _reference(frames, trigger, address):
    """Require a compact object at the same spot in at least two early images."""
    samples = np.unique(np.linspace(0, trigger - 1, min(8, trigger)).astype(int))
    points = []
    for i in samples:
        quality, x, y, r = locate(frames[i])
        if quality < 0.13:
            continue
        if address is not None and math.hypot(x - address[0], y - address[1]) > 2 * r:
            continue
        points.append((quality, x, y, r, i))
    if not points:
        return None

    def votes(pt):
        return sum(math.hypot(q[1] - pt[1], q[2] - pt[2]) <= 3 for q in points)

    support = max(map(votes, points))
    if support < 2:
        return None
    matches = [p for p in points if votes(p) == support]
    contrast = max(p[0] for p in matches)
    # Prefer a clean early sighting. A glint near the same center can
    # maintain the position vote but rarely has the same sustained contrast.
    _, x, y, r, i = next(p for p in matches if p[0] >= 0.85 * contrast)
    # The box-filter radius tends to underestimate a shaded sphere. Measure
    # its actual footprint using the red-channel contrast against the turf.
    scene = frames[i].astype(np.int16)
    red = scene[y - 12 : y + 13, x - 12 : x + 13, 0]
    core = red[10:15, 10:15].mean()
    floor = np.median(red)
    if core - floor < 35:
        return None
    parts, _ = ndimage.label(red > floor + 0.42 * (core - floor))
    if not parts[12, 12]:
        return None
    rows, cols = np.nonzero(parts == parts[12, 12])
    if not 0.3 < len(rows) / (math.pi * r**2) < 6:
        return None
    return (
        int(round(x + cols.mean() - 12)),
        int(round(y + rows.mean() - 12)),
        round(math.sqrt(len(rows) / math.pi)),
        scene,
    )


def _moving(mask, radius):
    """Connected compact objects. Reject long shafts, tiny glints and blade edges."""
    labels, _ = ndimage.label(mask)
    target = math.pi * radius**2
    for k, (rows, cols) in enumerate(ndimage.find_objects(labels), 1):
        h, w = rows.stop - rows.start, cols.stop - cols.start
        if not (
            radius <= min(w, h) and max(w, h) <= 4 * radius and 0.52 <= w / h <= 1.9
        ):
            continue
        y, x = np.nonzero(labels[rows, cols] == k)
        if len(y) >= 0.42 * w * h and 0.35 <= len(y) / target <= 3.5:
            yield np.array([x.mean() + cols.start, y.mean() + rows.start])


def _observe(frames, ref):
    """Measure ball candidates and independent moving foreground near address."""
    x, y, r, bg = ref
    u, v = np.ogrid[-y : 192 - y, -x : 192 - x]
    radial = u * u + v * v
    disk = radial <= (0.80 * r) ** 2
    center = bg[disk].mean(axis=0)
    # Ignoring the resting footprint prevents a vacated ball from being
    # interpreted as the arriving club. Suppress thin shafts by averaging.
    away = radial > (1.20 * r) ** 2
    present, paths, edges = [], [], []
    for i, frame in enumerate(frames):
        # A held sensor image still consumes one tick. Reusing the local
        # observations here should give identical results to processing twice.
        if i and np.array_equal(frame, frames[i - 1]):
            present.append(present[-1])
            paths.append(paths[-1])
            edges.append(edges[-1])
            continue
        pixels = frame.astype(np.int16)
        red, green, blue = pixels.transpose(2, 0, 1)
        dr, dg, db = (pixels - bg).transpose(2, 0, 1)
        changed = np.maximum(np.maximum(abs(dr), abs(dg)), abs(db)) > 38
        # A moving camera can draw an apparently ideal path through a
        # stationary ball. With broad displacement we cannot trust the crop.
        if changed.mean() > 0.25:
            return None
        color = (red > max(80, 0.58 * center[0])) & (green - red < 35)
        color &= abs((red - blue) - (center[0] - center[2])) < 85
        color &= abs((red - green) - (center[0] - center[1])) < 85
        present.append(color[disk].mean() > 0.62 and changed[disk].mean() < 0.78)
        paths.append(list(_moving(color & changed & away, r)))
        moving = changed & away & (green - red < 22)
        block = ndimage.uniform_filter(moving.astype("f"), size=5) > 0.68
        near = radial[block]
        # Use an interior quantile rather than a single stray foreground pixel.
        k = round(0.40 * r * r)
        edges.append(
            math.sqrt(float(np.partition(near, k)[k]))
            if len(near) > 2 * k
            else math.inf
        )
    return np.array(present), paths, np.array(edges)


def _approach(t, dist, first, end, r):
    """Fit a projected leading edge before it stalls on the resting footprint."""
    best = None
    for k in range(max(1, first, end - 4), end):
        if dist[k] > 3.3 * r or not np.isfinite(dist[k - 1]):
            continue
        dt = t[k] - t[k - 1]
        speed = (dist[k - 1] - dist[k]) / dt
        if dt > 2.25 or not 1.5 < speed < 135:
            continue
        lag = max(0, dist[k] - r) / speed
        if lag > 1.3 or t[k] + lag > t[end] + 0.45:
            continue
        # Fast approach near address is more informative than the trailing
        # edge moving by a few ambiguous pixels during a full obstruction.
        width = 0.5 + r / speed + 0.16 * lag
        if width <= 1.4 and (best is None or width < best[1]):
            best = t[k] + lag, width, speed
    return best


def _track(paths, t, anchor, r, last):
    """Find outward observations sharing a ray and velocity. Return the best fit."""
    best = None
    for i in range(last + 1, len(t)):
        if t[i] - t[last] > 30:
            break
        for a in paths[i]:
            p = a - anchor
            gap = np.linalg.norm(p)
            for j in range(i + 1, min(i + 4, len(t))):
                dt = t[j] - t[i]
                if dt > 3.1:
                    break
                for b in paths[j]:
                    velocity = (b - a) / dt
                    speed = np.linalg.norm(velocity)
                    if not 3 < speed < 135:
                        continue
                    lag = np.dot(p, velocity) / speed**2
                    contact = t[i] - lag
                    residual = np.linalg.norm(p - velocity * lag)
                    if not (
                        0.15 < lag <= 4.25
                        and contact >= t[last] - 0.65
                        and residual < r + 0.05 * gap
                    ):
                        continue
                    # Check one additional point where available. Projective
                    # changes in size can change velocity after the first pair.
                    count = 2
                    if j + 1 < len(t):
                        dt3 = t[j + 1] - t[j]
                        if any(
                            np.linalg.norm(c - b - velocity * dt3)
                            < r + 0.23 * speed * dt3
                            for c in paths[j + 1]
                        ):
                            count += 1
                    uncertainty = (
                        0.2 + 0.12 * lag + 0.08 * (dt - 1) + (residual + r / 4) / speed
                    )
                    # A longer unseen interval increases association risk,
                    # even if the first two outward points line up perfectly.
                    uncertainty += 0.02 * max(0, t[i] - t[last] - 3)
                    score = uncertainty - 0.3 * count + 0.10 * (i - last)
                    if best is None or score < best[0]:
                        best = score, contact, uncertainty, i, count, speed
    if best:
        return best[1:]
    # Lead views can lose a fast ball at the edge after just one sample.
    # A single point only brackets departure and needs independent support.
    i = last + 1
    if i < len(t) and t[i] - t[last] <= 1.25:
        if any(np.linalg.norm(a - anchor) > 3 * r for a in paths[i]):
            return (t[last] + t[i]) / 2, 0.65, i, 1, None
    return None


def estimate(pixels, trigger, *, fps=240.0, audio=None, address=None, times=None):
    """Estimate contact near a trigger from an RGB stream, without a strike label.

    Input shape is (frames,192,192,3), uint8. Optional address is a measured
    (x,y) or (x,y,r) hint in crop pixels. Optional sensor timestamps in seconds
    must be monotonic and share the clock of Audio.start_s. Otherwise frame
    zero is at 0 seconds. Results use fractional indices into the input. The
    uncertainty is in nominal frames at fps. A rejected estimate has no frame.
    """
    if (
        pixels.ndim != 4
        or pixels.shape[1:] != (192, 192, 3)
        or pixels.dtype != np.uint8
    ):
        raise ValueError("Expected 192 x 192 RGB frames")
    n = len(pixels)
    if (
        isinstance(trigger, bool)
        or not isinstance(trigger, (int, np.integer))
        or not 0 <= trigger < n
        or not np.isfinite(fps)
        or fps <= 0
    ):
        raise ValueError("Invalid trigger or nominal frame rate")
    t = np.arange(n) / fps if times is None else np.asarray(times, dtype=float)
    if t.shape != (n,) or not np.isfinite(t).all() or np.any(np.diff(t) <= 0):
        raise ValueError("Expected one increasing camera timestamp per frame")
    if address is not None and (
        len(address) not in (2, 3) or not np.isfinite(address).all()
    ):
        raise ValueError("Invalid address hint")
    t = t * HZ
    start = int(np.searchsorted(t, t[trigger] - 40.1))
    stop = int(np.searchsorted(t, t[trigger] + 6.1))
    frames = pixels[start:stop]
    t = t[start:stop]
    trigger = int(trigger) - start

    def index(tick):
        return float(start + np.interp(tick, t, np.arange(len(t))))

    out = dict(
        frame=None,
        accepted=False,
        uncertainty=None,
        reason="no_lock",
        visual=None,
        club=None,
        audio=None,
        conflicts=[],
        last_visible=None,
        n_outbound=0,
        mode=None,
    )
    if trigger < 2:
        return out
    ref = _reference(frames, trigger, address)
    if ref is None:
        return out
    x, y, r, _ = ref
    out["address"] = [x, y, r]
    observations = _observe(frames, ref)
    if observations is None:
        return dict(out, reason="unstable_background")
    present, paths, edges = observations
    visible = np.flatnonzero(present)
    if len(visible) < 2:
        return out
    last = int(visible[-1])
    out["last_visible"] = last + start
    if last >= len(t) - 2:
        return dict(out, reason="ball_present_or_short_tail")
    track = _track(paths, t, np.array([x, y]), r, last)
    if track is None:
        return dict(out, reason="no_outbound")
    visual, spread, i, count, speed = track
    out.update(
        visual=index(visual),
        n_outbound=count,
        ball_px_per_frame=None if speed is None else float(speed * HZ / fps),
        mode="trajectory" if count > 1 else "bracket",
    )
    cues = {"visual": (visual, spread)}
    club = _approach(t, edges, last, i, r)
    if club:
        cues["club"] = club[:2]
        out.update(club=index(club[0]), club_px_per_frame=float(club[2] * HZ / fps))
    # Bound the acoustic search to the supported flight extrapolation.
    # A long pre-impact waggle should not contribute an unrelated click.
    sound = _onset(
        audio, max(t[last] - 2, visual - 4) / HZ, min(t[i] + 2, visual + 4) / HZ
    )
    if sound:
        cues["audio"] = sound[:2]
        out.update(audio=index(sound[0]), audio_snr_db=float(sound[2]))
    if visual < t[trigger] - 12:
        # A late reveal can trigger after a short flight already left the
        # crop. Only link a past track when foreground was still covering
        # the address in the last 10 ticks. Limit reuse to a 125 ms interval.
        recent = (t >= t[trigger] - 10) & (t <= t[trigger])
        if (
            visual < t[trigger] - 30
            or count < 2
            or np.count_nonzero(edges[recent] < 3 * r) < 2
        ):
            return dict(out, reason="stale_motion")
    if count == 2 and t[i] - t[last] > 12 and len(cues) == 1:
        return dict(out, reason="uncorroborated_cover")
    if count == 1 and len(cues) == 1:
        return dict(out, reason="uncorroborated_bracket")
    for name, (tick, width) in cues.items():
        if abs(tick - visual) > max(1.25, width + spread):
            out["conflicts"].append(name)
    if out["conflicts"]:
        return dict(out, reason="conflicting_cues")
    weights = [1 / max(0.2, width) ** 2 for _, width in cues.values()]
    ticks = [tick for tick, _ in cues.values()]
    estimate = float(np.average(ticks, weights=weights))
    uncertainty = max(
        1 / math.sqrt(sum(weights)), max(abs(tick - estimate) for tick in ticks)
    )
    out["uncertainty"] = float(uncertainty * fps / HZ)
    if (
        not t[last] - 0.55 <= estimate < t[i]
        or uncertainty > 1
        or np.diff(t[last : i + 1]).max() > 2.5
    ):
        return dict(out, reason="uncertain_timing")
    return dict(out, accepted=True, frame=index(estimate), reason="accepted")

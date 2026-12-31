"""Compare the first Arc Lab flight against external observations without retiming."""

import argparse
import json
import math
from pathlib import Path

import numpy as np


def _numbers(values, shape, name):
    array = np.asarray(values)
    if (
        array.shape != shape
        or array.dtype.kind not in "iuf"
        or not np.isfinite(array).all()
    ):
        raise ValueError(f"Expected finite {name} of shape {shape}")
    return array.astype(float)


def _first_flight(shot):
    if shot.get("engine") != "arc-lab/materials-v2" or shot.get("fps") != 240:
        raise ValueError("Expected a 240 Hz Arc Lab material simulation")
    events = shot.get("events")
    if (
        not isinstance(events, list)
        or not events
        or any(not isinstance(e, dict) for e in events)
    ):
        raise ValueError("Expected contact events")
    club = events[0].get("kind") == "club"
    index = int(club)
    if index >= len(events) or events[index].get("kind") != "ground":
        raise ValueError("Expected an unobstructed flight to the first ground contact")
    hit = events[index]
    end = float(_numbers(hit.get("time"), (), "ground time"))
    if not 0 < end <= 90:
        raise ValueError("Invalid ground time")
    # Exclude every sample on or after landing. Even at integer frame times
    # the incoming velocity and exact position must come from the event.
    positions = shot.get("positions_m")
    if not isinstance(positions, list) or len(positions) < 2:
        raise ValueError("Missing flight positions")
    ticks = np.arange(len(positions)) / shot["fps"]
    n = int(np.searchsorted(ticks, end))
    if n == len(ticks):
        raise ValueError("Truncated flight")
    clock = ticks[:n]
    points = _numbers(positions[:n], (n, 3), "positions")
    if points[0].any():
        raise ValueError("Invalid launch origin")
    landing = _numbers(hit.get("position"), (3,), "ground position")
    path = np.vstack((points, landing))
    vx, vy, vz = _numbers(hit.get("incoming"), (3,), "incoming velocity")
    omega = _numbers(hit.get("omegaIn"), (3,), "incoming spin")
    prediction = dict(
        forward=landing[0],
        right=landing[1],
        peak=path[:, 2].max(),
        hang=end,
        descent=math.degrees(math.atan2(-vz, math.hypot(vx, vy))),
        landingSpeedMps=math.hypot(vx, vy, vz),
        landingSpinRpm=math.hypot(*omega) * 30 / math.pi,
    )
    return "club" if club else "supplied_launch", np.r_[clock, end], path, prediction


def _timed_errors(track, observed_end, clock, path):
    if not isinstance(track, dict) or set(track) != {"timeS", "positionsM"}:
        raise ValueError("Expected measured timestamps and positions")
    times = track["timeS"]
    if not isinstance(times, list) or not times:
        raise ValueError("Expected at least one flight sample")
    t = _numbers(times, (len(times),), "timestamps")
    p = _numbers(track["positionsM"], (len(times), 3), "observations")
    if t[0] <= 0 or t[-1] > observed_end or (np.diff(t) <= 0).any():
        raise ValueError(
            "Require increasing times after launch through measured landing"
        )
    # The physical and simulated first contacts can differ. Never score a
    # simulated bounce as airborne or extrapolate an early simulated landing.
    count = int(np.searchsorted(t, clock[-1], side="right"))
    out = dict(observed=len(t), compared=count, past_simulated_landing=len(t) - count)
    if not count:
        return out
    predicted = np.column_stack([np.interp(t[:count], clock, x) for x in path.T])
    delta = predicted - p[:count]
    error = np.linalg.norm(delta, axis=1)
    return dict(
        **out,
        first_s=t[0],
        last_s=t[count - 1],
        bias_m=delta.mean(axis=0).tolist(),
        mean_distance_m=error.mean(),
        rms_distance_m=np.sqrt(np.mean(error**2)),
        max_distance_m=error.max(),
    )


def compare(shot, reference):
    """Compare an unmodified solver result and a separate, declared reference.

    Signed residuals are simulated minus observed. Normalized summaries use
    the five fields from trackman_inputs. Independent and synthetic records
    can omit unavailable fields and add timed observations or landing data.
    """
    mode, clock, path, prediction = _first_flight(shot)
    if not isinstance(reference, dict) or reference.get("source") not in (
        "normalized",
        "independent",
        "synthetic",
    ):
        raise ValueError("Declare a normalized, independent or synthetic reference")
    source = reference["source"]
    required = {"forward", "right", "peak", "hang", "descent"}
    target = reference.get("target")
    if (
        not isinstance(target, dict)
        or not target
        or ("track" in reference and "hang" not in target)
        or not target.keys() <= prediction.keys()
        or not reference.keys() <= {"source", "target", "track"}
        or (
            source == "normalized"
            and ("track" in reference or target.keys() != required)
        )
    ):
        raise ValueError("Expected flight landmarks consistent with reference source")
    observed = {k: float(_numbers(v, (), k)) for k, v in target.items()}
    if not (
        observed.get("forward", 1) > 0
        and observed.get("peak", 1) > 0
        and 0 < observed.get("hang", 1) <= 90
        # A rising ball can meet uphill terrain before its free-flight apex.
        and -90 <= observed.get("descent", 0) <= 90
        and (source != "normalized" or observed["descent"] > 0)
        and observed.get("landingSpeedMps", 1) > 0
        and observed.get("landingSpinRpm", 0) >= 0
    ):
        raise ValueError("Invalid flight landmarks")
    errors = {k: prediction[k] - v for k, v in observed.items()}
    return dict(
        mode=mode,
        source=source,
        landing_miss_m=math.hypot(errors["forward"], errors["right"])
        if {"forward", "right"} <= observed.keys()
        else None,
        signed_errors=errors,
        track=_timed_errors(reference["track"], observed["hang"], clock, path)
        if "track" in reference
        else None,
    )


def _validate_request(request):
    # Bound the interface. Arc Lab already checks units, ranges and
    # compatibility of each calibration and atmosphere it receives.
    allowed = {
        "ball",
        "surface",
        "fps",
        "delivery",
        "air",
        "heightM",
        "terrain",
        "golfStudy",
        "golfAero",
        "setupId",
        "faceFrame",
    }
    if (
        not isinstance(request, dict)
        or not request.keys() <= allowed
        or request.get("ball") != "golf"
    ):
        raise ValueError(
            "Expected a golf delivery without a supplied launch, barrier or outcome"
        )
    if request.get("faceFrame", "flat") not in ("strike", "center", "flat"):
        raise ValueError("Unknown delivery face frame")
    delivery = request.get("delivery")
    keys = {
        "club",
        "clubSpeed",
        "attack",
        "path",
        "face",
        "dynamicLoft",
        "side",
        "height",
    }
    if not isinstance(delivery, dict) or not keys <= delivery.keys() <= keys | {
        "headOmegaRadS"
    }:
        raise ValueError("Expected only delivery and strike measurements")
    air = request.get("air", {})
    weather = {"altitudeM", "pressureHpa", "temperatureC", "humidityPct"}
    if not isinstance(air, dict) or not air.keys() <= weather | {
        "density",
        "wind",
        "shearExponent",
    }:
        raise ValueError("Unknown air measurement")
    if "density" in air:
        if air.keys() & weather or _numbers(air["density"], (), "density") <= 0:
            raise ValueError("Specify positive air density or weather measurements")
    if "wind" in air:
        _numbers(air["wind"], (3,), "wind")


def main():
    """Run a pinned, club-only golf replay before reading its observations."""
    from .material_review import _simulate

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("arc", type=Path)
    parser.add_argument("request", type=Path)
    parser.add_argument("reference", type=Path)
    args = parser.parse_args()
    request = json.loads(args.request.read_text())
    _validate_request(request)
    # The engine validates the declared frame against the selected head.
    # Missing declarations are safe only when the surface is flat.
    frame = request.get("faceFrame", "flat")
    shot = _simulate(args.arc, dict(request, faceFrame=frame))
    report = compare(shot, json.loads(args.reference.read_text()))
    report.update(
        air=shot["properties"]["air"],
        face_frame=frame,
        engine_revision=shot["source_sha256"],
    )
    print(json.dumps(report, allow_nan=False, indent=2))


if __name__ == "__main__":
    main()

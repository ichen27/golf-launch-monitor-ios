"""Replay frozen Lead trigger windows with known pose and an observed address.

This synthetic diagnostic counts every attempt. It cannot test the phone's
calibration, live timing or performance outside the short rendered window.
"""

import argparse
import hashlib
import json
from collections import Counter
from pathlib import Path

import numpy as np

from . import lead_temporal as lead
from . import lead_temporal_score as score
from . import lead_trigger_audit as trigger
from .flight_observations import mount
from .flight_optics import MID, RADIUS
from .flight_study import digest, geometry, write
from .native_detector import bridge

MODES = ("default", "centered")
READOUT = 0.003


def checked_audit(root, report, trigger_tool, detector, weights, split, audit_sha256):
    raw = report.read_bytes()
    if hashlib.sha256(raw).hexdigest() != audit_sha256:
        raise ValueError("Trigger audit digest mismatch")
    audit = json.loads(raw)
    data, _, inventory = lead.inventory(root)
    fit = json.loads((weights.parent / "fit.json").read_bytes())
    if (
        fit["model"] != digest(weights)
        or fit["detector"] != digest(detector)
        or fit["audit"] != inventory
    ):
        raise ValueError("Training run, model, inventory or detector mismatch")
    if (
        audit["schema"] != "dimple-lead-trigger-1"
        or audit["split"] != split
        or audit["render_sha256"] != inventory["render_sha256"]
        or audit["tool_sha256"] != digest(trigger_tool)
        or audit["padding"] != {"repeat_first": 33, "repeat_last": 18}
        or audit["fixed_pose_degrees"] != {"tilt": 45, "roll": 0}
    ):
        raise ValueError("Trigger configuration or render mismatch")
    clips = [item for item in data if lead.split(item[2]) == split]
    rows = audit["clips"]
    if not clips or len(clips) != len(rows):
        raise ValueError("Incomplete trigger panel")
    for (token, path, clip), row in zip(clips, rows, strict=True):
        if (
            row["id"] != token
            or row["stationary"] != clip["stationary"]
            or row["sha256"] != clip["sha256"]
            or path.is_symlink()
            or digest(path) != row["sha256"]
        ):
            raise ValueError("Changed trigger panel")
    if audit["summary"] != {mode: trigger.summarize(rows, mode) for mode in MODES}:
        raise ValueError("Trigger summary mismatch")
    return clips, rows, inventory


def window(hit):
    """Use only frames retained by the trigger and its padded source stream."""
    before, after, tick = (hit[k] for k in ("before", "after", "departure_tick"))
    if (
        not all(type(v) is int for v in (before, after, tick))
        or not 0 <= before <= tick + 45
        or not 0 <= after <= 42 - tick
    ):
        raise ValueError("Impossible trigger window")
    # LiveBall3D.lead takes up to 12 preceding and 24 following samples.
    # LiveBall3D.measure requires at least 25 ms before and 15 ms after.
    ticks = np.arange(-min(before, 12), min(after, 24) + 1)
    indices = np.clip(ticks + tick, -12, 24) + 12
    return ticks, indices


def measured_rest(camera, tee, observed):
    """Intersect the observed center ray with the known ball-center plane."""
    x, y, _ = observed
    f = camera["focal"]
    ray = np.array([(x - MID[0]) / f, (MID[1] - y) / f, 1])
    down = -ray @ np.asarray(camera["matrix"])[:, 2]
    if not (-0.5 <= x <= 959.5 and -0.5 <= y <= 539.5 and down > 0.01):
        return None
    point = ray * ((camera["eye"][2] - tee - RADIUS) / down)
    if not (point[2] > 2 * RADIUS and np.linalg.norm(point) <= 12):
        return None
    return point.tolist(), [x, y, float(2 * RADIUS * f / point[2])]


def replay(clips, rows, detector, weights, solver):
    predictions = {mode: [] for mode in MODES}
    pending = []
    with bridge(detector, weights) as observe:
        for (token, path, clip), row in zip(clips, rows, strict=True):
            frames = None
            for mode in MODES:
                hit = row[mode]
                n = hit["bursts"]
                if type(n) is not int or n < 0:
                    raise ValueError("Invalid burst count")
                p = dict(id=token, bursts=n, departure_tick=hit.get("departure_tick"))
                predictions[mode].append(p)
                if n != 1:
                    # The trigger audit retains only the last of multiple
                    # bursts, so there is no defensible best-of-N selection.
                    p["blocked"] = "missedTrigger" if not n else "multipleBursts"
                    continue
                ticks, indices = window(hit)
                if ticks[0] > -6 or ticks[-1] < 4:
                    p["blocked"] = "shortWindow"
                    continue
                estimated = measured_rest(clip["camera"], clip["tee_m"], hit["rest"])
                if estimated is None:
                    p["blocked"] = "invalidAddress"
                    continue
                rest, px = estimated
                if frames is None:
                    frames = lead.read(path, clip)
                ball, club = observe(frames[indices], ticks / 240, px, READOUT)
                setup = mount(token, clip["camera"], ball)
                setup.update(rest=rest, diagnostics=True)
                p.update(
                    setup=setup,
                    club_track=club,
                    padded_frames=int(
                        np.sum(
                            (ticks + hit["departure_tick"] < -12)
                            | (ticks + hit["departure_tick"] > 24)
                        )
                    ),
                )
                pending.append(p)
    if pending:
        fits = geometry(solver, [p["setup"] for p in pending])
        for p, fit in zip(pending, fits, strict=True):
            p["fit"] = fit
    return predictions


def event(p, token, clip):
    """Return observations to the render clock for pixel scoring only."""
    offset = p["departure_tick"] or 0

    def original(track):
        for t, x, y, size, confidence in track:
            t += offset / 240
            tick = round(240 * (t - READOUT * ((y + 0.5) / 540 - 0.5)))
            if -12 <= tick <= 24:
                yield [t, x, y, size, confidence]

    # The solver already ran on the triggered clock, including any repeats.
    # Do not credit repeated endpoints as additional localization evidence.
    adjusted = dict(
        id=p["id"],
        sensor_readout_s=READOUT,
        setup=dict(
            observations=list(original(p.get("setup", {}).get("observations", [])))
        ),
        club_track=list(original(p.get("club_track", []))),
        fit=p["fit"] if "fit" in p else dict(id=token, result=p["blocked"]),
    )
    row = score.compare(adjusted, token, clip)
    row.update(
        departure_tick=p["departure_tick"],
        bursts=p["bursts"],
        padded_frames=p.get("padded_frames", 0),
    )
    return row


def summarize(events):
    moving = [e for e in events if not e["stationary"]]
    triggered = [e for e in moving if e["bursts"]]
    return dict(
        score.summary(events),
        triggered=len(triggered),
        missed=len(moving) - len(triggered),
        early=sum(e["departure_tick"] < -1 for e in triggered),
        late=sum(e["departure_tick"] > 1 for e in triggered),
        statuses=Counter(e["status"] for e in moving),
        false_triggers=sum(e["bursts"] > 0 for e in events if e["stationary"]),
    )


def run(
    root, report, trigger_tool, detector, weights, solver, output, split, audit_sha256
):
    clips, rows, inventory = checked_audit(
        root, report, trigger_tool, detector, weights, split, audit_sha256
    )
    output.mkdir()
    freeze = dict(
        split=split,
        trigger_audit=audit_sha256,
        trigger_tool=digest(trigger_tool),
        audit=inventory,
        weights=digest(weights),
        detector=digest(detector),
        solver=digest(solver),
        readout_s=READOUT,
        calibration="Known synthetic pose, tee and aim with observed center",
    )
    predictions = replay(clips, rows, detector, weights, solver)
    path = output / "predictions.json"
    write(path, predictions)
    write(output / "freeze.json", dict(freeze, predictions=digest(path)))
    events = {
        mode: [
            event(p, token, clip)
            for p, (token, _, clip) in zip(predictions[mode], clips, strict=True)
        ]
        for mode in MODES
    }
    write(output / "events.json", events)
    results = {mode: summarize(events[mode]) for mode in MODES}
    write(output / "score.json", results)
    print(json.dumps(results, sort_keys=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in (
        "root",
        "report",
        "trigger_tool",
        "detector",
        "weights",
        "solver",
        "output",
    ):
        parser.add_argument(key, type=Path)
    parser.add_argument("--split", choices=("train", "dev", "test"), default="dev")
    parser.add_argument("--audit-sha256", required=True)
    run(**vars(parser.parse_args()))

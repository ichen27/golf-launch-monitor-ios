"""Compare observed tracks and the native 3D solver on matched Lead renders.

Freeze outputs before attaching labels. The original observation model has
no club output. A no-read counts against moving clips in either arm.
"""

import argparse
import json
from pathlib import Path

import numpy as np

from . import lead_rtx_audit, model_source
from .flight_observations import mount
from .flight_optics import project
from .flight_study import digest, geometry, write
from .lead_temporal import TICKS, address, inventory, read, split, targets
from .native_benchmark import launch
from .native_detector import bridge


def play_status(fit):
    """A precise fit can still be backward, downward or outside Play's speed range."""
    if fit["result"] == "resolved" and launch(fit) is None:
        return "outsidePlayLimits"
    return fit["result"]


def replay(clips, tool, weights, solver, assume_readout_ms=None):
    with bridge(tool, weights) as observe:
        predictions = []
        for token, path, clip in clips:
            camera = clip["camera"]
            rest = address(clip)
            px = project(camera, rest).tolist()
            sensor_readout = (
                clip["readout_s"]
                if assume_readout_ms is None
                else assume_readout_ms / 1000
            )
            tracks = observe(read(path, clip), TICKS / 240, px, sensor_readout)
            setup = mount(token, camera, tracks[0])
            setup["rest"] = (
                np.asarray(camera["matrix"]) @ (rest - camera["eye"])
            ).tolist()
            setup["diagnostics"] = True
            predictions.append(
                dict(
                    id=token,
                    motion_split=split(clip),
                    setup=setup,
                    sensor_readout_s=sensor_readout,
                    club_track=tracks[1] if len(tracks) == 2 else None,
                )
            )
    if not predictions:
        raise ValueError("No clips to score")
    fits = geometry(solver, [p["setup"] for p in predictions])
    for p, fit in zip(predictions, fits, strict=True):
        p["fit"] = fit
    return predictions


def localize(track, expected, mask, tolerance, readout):
    """Undo the row shift before matching to a frame, once per observation."""
    seen = set()
    errors = []
    for t, x, y, _, _ in track:
        frame = round((t - readout * ((y + 0.5) / 540 - 0.5)) * 240) - int(TICKS[0])
        if not 0 <= frame < len(TICKS) or frame in seen:
            raise ValueError("Observation outside burst or duplicate frame")
        seen.add(frame)
        if mask[frame]:
            errors.append(float(np.linalg.norm(expected[frame, :2] - [x, y])))
    return dict(
        potential=int(mask.sum()),
        count=len(track),
        correct=sum(e <= tolerance for e in errors),
        pixels=errors,
    )


def compare(prediction, token, clip):
    if prediction["id"] != token or prediction["fit"]["id"] != token:
        raise ValueError("Prediction and clip ID differ")
    ball, club, moving, approach = targets(clip)
    # Undo the timestamp adjustment the detector actually applied. Labels
    # remain at the true render row time, including in nominal phone mode.
    readout = prediction["sensor_readout_s"]
    fit = prediction["fit"]
    track = prediction["club_track"]
    # Report localization only. In-frame positions may be partially occluded.
    row = dict(
        id=token,
        motion_split=split(clip),
        status=play_status(fit),
        stationary=clip["stationary"],
        sensor_readout_s=readout,
        render_readout_s=clip["readout_s"],
        exposure_s=clip["exposure_s"],
        exposure_group="<=0.5 ms" if clip["exposure_s"] <= 0.0005 else ">0.5 ms",
        lie="teed" if clip["tee_m"] > 0 else "floor",
        ball=localize(prediction["setup"]["observations"], ball, moving, 2, readout),
        head=None if track is None else localize(track, club, approach, 5, readout),
        **{key: clip[key] for key in ("venue", "club", "light", "ball_color", "tee_m")},
    )
    if not row["stationary"] and row["status"] == "resolved":
        gt = clip["launch"]
        diff = np.array([fit["mph"], fit["elevation"], fit["direction"]]) - [
            gt["speed_mph"],
            gt["elevation_deg"],
            gt["direction_deg"],
        ]
        diff[2] = (diff[2] + 180) % 360 - 180
        row["error"] = diff.tolist()
        row["pass"] = bool((abs(diff) <= [3, 1.5, 1.5]).all())
    return row


def summary(rows):
    errors = np.asarray([r["error"] for r in rows if "error" in r]).reshape(-1, 3)
    strikes = [r for r in rows if not r["stationary"]]
    stationary = [r for r in rows if r["stationary"]]
    result = dict(
        attempts=len(strikes),
        resolved=len(errors),
        no_read=len(strikes) - len(errors),
        passed=sum(r.get("pass", False) for r in strikes),
        controls=len(stationary),
        false_reads=sum(r["status"] == "resolved" for r in stationary),
        rejected_launches=sum(r["status"] == "outsidePlayLimits" for r in strikes),
        rejected_controls=sum(r["status"] == "outsidePlayLimits" for r in stationary),
        mae=np.abs(errors).mean(axis=0).tolist() if len(errors) else None,
        bias=errors.mean(axis=0).tolist() if len(errors) else None,
        p95=np.percentile(np.abs(errors), 95, axis=0).tolist() if len(errors) else None,
    )
    for key in ("ball", "head"):
        observations = [r[key] for r in rows if r[key] is not None]
        if not observations:
            continue
        errors_px = [e for o in observations for e in o["pixels"]]
        count = sum(o["count"] for o in observations)
        correct = sum(o["correct"] for o in observations)
        potential = sum(o["potential"] for o in observations)
        result[key] = dict(
            tracks=sum(o["count"] > 0 for o in observations),
            at_least_three_matches=sum(o["correct"] >= 3 for o in observations),
            points=count,
            correct=correct,
            projected_in_frame=potential,
            precision=correct / count if count else None,
            recall=correct / potential if potential else None,
            median_px=float(np.median(errors_px)) if errors_px else None,
            p95_px=float(np.percentile(errors_px, 95)) if errors_px else None,
        )
    return result


def run(
    root,
    tool,
    weights,
    solver,
    output,
    group,
    baseline=False,
    home_challenge=False,
    assume_readout_ms=None,
):
    if assume_readout_ms is not None and not abs(assume_readout_ms) <= 1000 / 240:
        raise ValueError("Assumed readout must fit one frame at 240 Hz")
    schema = model_source.NATIVE if baseline else model_source.LEAD
    frozen = model_source.verify_model(weights, schema)
    checked = inventory(root, home=home_challenge)
    lead_rtx_audit.check_entries(checked, verify_video=False, home=home_challenge)
    data, _, audit = checked
    if not baseline and (
        frozen["detector"] != digest(tool)
        or (not home_challenge and frozen["audit"] != audit)
    ):
        raise ValueError("Training run, model, inventory, or bridge mismatch")
    if home_challenge:
        group = "Home"
        clips = data
    else:
        clips = [item for item in data if split(item[-1]) == group]
    output.mkdir()
    predictions = replay(clips, tool, weights, solver, assume_readout_ms)
    write(output / "predictions.json", predictions)
    write(
        output / "freeze.json",
        dict(
            group=group,
            **model_source.provenance(audit["plans"]),
            baseline=baseline,
            assume_readout_ms=assume_readout_ms,
            audit=audit,
            solver=digest(solver),
            detector=digest(tool),
            weights=digest(weights),
            predictions=digest(output / "predictions.json"),
        ),
    )
    rows = [
        compare(p, token, clip)
        for p, (token, _, clip) in zip(predictions, clips, strict=True)
    ]
    write(output / "events.json", rows)
    stats = {"all": summary(rows)}
    for k in (
        "venue",
        "club",
        "light",
        "tee_m",
        "lie",
        "exposure_group",
        "ball_color",
        "motion_split",
    ):
        stats[k] = {
            str(value): summary([r for r in rows if r[k] == value])
            for value in sorted({r[k] for r in rows})
        }
    write(output / "score.json", stats)
    print(group, json.dumps(stats["all"], indent=2))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("root", "tool", "weights", "solver", "output"):
        parser.add_argument(key, type=Path)
    parser.add_argument(
        "--assume-readout-ms",
        type=float,
        help="Apply one row readout to all inputs. Omit to use each render's true timing.",
    )
    selection = parser.add_mutually_exclusive_group()
    selection.add_argument("--group", choices=("dev", "test"), default="dev")
    selection.add_argument(
        "--home-challenge",
        action="store_true",
        help="Separate Home occlusion diagnostic after selection, all motion splits.",
    )
    parser.add_argument(
        "--baseline",
        action="store_true",
        help="Use the original FlightDetector bridge.",
    )
    run(**vars(parser.parse_args()))


if __name__ == "__main__":
    main()

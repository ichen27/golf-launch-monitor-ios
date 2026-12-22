"""Deprecated archive. Attribute first-landing errors on a frozen portrait replay, without fitting.

Replay every combination of measured and reference launch, spin rate and spin
axis through the same still-air Physics Lab engine. Reference substitutions
are diagnostic only. The optional earlier-range comparison uses no reference
inputs. Reports contain aggregate errors, never shot identifiers or paths.
"""

import argparse
import json
import subprocess
from datetime import date, datetime
from itertools import permutations
from pathlib import Path
from zoneinfo import ZoneInfo

import numpy as np

from flight_calibration import cartesian, engine
from vision.portrait_benchmark import coefficients, vector

# Source TrackMan measurement, explicitly excluding normalizedMeasurement.
FIELDS = (
    "ballSpeed",
    "launchAngle",
    "launchDirection",
    "spinRate",
    "spinAxisActual",
    "carryActual",
    "carrySideActual",
)
UNITS = [0.44704, 1, 1, 1, 1, 0.9144, 0.9144]
METRICS = ("spinRPM", "axisDeg", "carryYd", "lateralYd", "landingYd")
GROUPS = ("launch", "rate", "axis")
# The three launch fields travel together. Bits 1, 2 and 4 select the source.
BITS = np.array([1, 1, 1, 2, 4])


def pairs(answers, prediction):
    archive = json.loads(answers.read_text())
    day = date.fromisoformat(archive["date"])
    eastern = ZoneInfo("America/New_York")
    refs, seen, clips, flagged = {}, set(), set(), set()
    attempts = set()
    missing = incomplete = 0
    for shot in archive["shots"]:
        status = shot["status"]
        if status == "After session":
            continue
        measurement = shot["trackman"]["measurement"]
        when = datetime.fromisoformat(measurement["time"])
        if when.tzinfo is None or when.astimezone(eastern).date() != day:
            raise ValueError("TrackMan timestamp outside the local session date")
        number = shot["shot"]
        if (
            measurement["kind"] != "Measurement"
            or type(number) is not int
            or number <= 0
            or number in attempts
        ):
            raise ValueError("Expected a unique attempt with a source measurement")
        attempts.add(number)
        key = measurement["id"]
        if not isinstance(key, str) or not key or key in seen:
            raise ValueError("Missing or duplicate TrackMan ID")
        seen.add(key)
        capture = shot["dimple"]
        if status == "No clip" and capture is None:
            missing += 1
            continue
        if status not in ("Clip estimate", "Paired") or not capture:
            raise ValueError("Unexpected capture status")
        clip = capture["clip"]
        if (
            type(clip) is not int
            or clip <= 0
            or clip in clips
            or capture["trackman_shot"] != number
        ):
            raise ValueError("Duplicate or inconsistent clip match")
        clips.add(clip)
        values = [measurement[name] for name in FIELDS]
        if None in values:
            incomplete += 1
            continue
        ref = vector(values, len(FIELDS)) / UNITS
        if ref[5] <= 0 or ref[5] < abs(ref[6]):
            raise ValueError("Reference side exceeds carry")
        refs[clip] = ref
        if status == "Clip estimate" or measurement.get("reducedAccuracy"):
            flagged.add(clip)

    if not seen:
        raise ValueError("No in-session attempts")
    replay = {}
    with prediction.open() as stream:
        for line in stream:
            row = json.loads(line)
            label = row["id"]
            if (
                not isinstance(label, str)
                or not label.endswith("-0")
                or not label[:-2].isdecimal()
            ):
                raise ValueError("Expected a single window numbered zero")
            clip = int(label[:-2])
            if clip not in clips or clip in replay:
                raise ValueError("Unknown or duplicate replay")
            base, shadow = row["values"], row.get("shadow")
            if base is None:
                if shadow is not None:
                    raise ValueError("History estimate without camera reading")
                replay[clip] = None
                continue
            base = vector(base, 12)[[0, 1, 2, 10, 11]]
            if shadow is not None:
                shadow = vector(shadow, 12)[[0, 1, 2, 10, 11]]
                if not np.array_equal(base[:3], shadow[:3]):
                    raise ValueError("History estimate changed the camera launch")
            replay[clip] = (base, shadow)
    if clips != replay.keys():
        raise ValueError("Include explicit no-reads for every captured attempt")
    used = [i for i in refs if replay[i] is not None]
    counts = dict(
        attempts=len(seen),
        noClip=missing,
        incompleteReference=incomplete,
        noReadWithReference=len(refs) - len(used),
        matched=len(used),
        flaggedMatched=len(flagged.intersection(used)),
        historyAvailable=sum(replay[i][1] is not None for i in used),
    )
    return day, counts, [(refs[i], *replay[i], i not in flagged) for i in used]


def landings(launches, profile):
    """Use the same flat ground, profile and atmosphere for every replay."""
    raw = json.loads(profile.read_text())
    scales = vector([raw["drag"], raw["lift"]], 2)
    if np.any((scales < 75) | (scales > 125)):
        raise ValueError("Expected portrait calibration percentages from 75 to 125")
    batch = launches.reshape(-1, 5)
    result = engine(batch, np.broadcast_to(scales, (len(batch), 2)))
    if result.shape != (len(batch), 3) or not np.isfinite(result).all():
        raise ValueError("A flight failed. No cases removed from the paired report.")
    return result.reshape(*launches.shape[:-1], 3)


def alternate_profiles(launches, day, study, gameplay, profile, expected):
    """Use only earlier fits and verify gameplay reproduces the primary flights."""
    archive = json.loads(study.read_text())
    cutoff = date.fromisoformat(archive["session_day"])
    if (
        cutoff >= day
        or not archive["folds"]
        or any(date.fromisoformat(d) >= cutoff for d in archive["folds"])
    ):
        raise ValueError("Flight profiles must predate evaluation")
    settings = archive["session"]["settings"]
    profiles = {
        "portrait": coefficients(profile),
        "earlierLanding": vector(settings["older_landing"], 5),
        "earlierFiveTargets": vector(settings["older_refit"], 5),
    }
    batch = launches.reshape(-1, 5)
    trials = np.vstack(
        [np.c_[batch, np.tile(p, (len(batch), 1))] for p in profiles.values()]
    )
    # The original portrait branch and the shared gameplay branch can be in
    # different checkouts. Use the game's existing anonymous batch interface.
    run = subprocess.run(
        ["node", str(gameplay / "course/engine/calibration-batch.js")],
        input=json.dumps(trials.tolist(), allow_nan=False),
        text=True,
        capture_output=True,
        check=True,
    )
    flights = np.array(json.loads(run.stdout), dtype=float).reshape(
        len(profiles), *expected.shape
    )
    if not np.isfinite(flights).all() or not np.allclose(
        flights[0], expected, rtol=0, atol=1e-8
    ):
        raise ValueError(
            "Expected matching first landings from shared gameplay physics"
        )
    return dict(zip(profiles, flights, strict=True))


def summarize(errors):
    means = errors.mean(axis=1)
    rows = {}
    for i, row in enumerate(means):
        if i < 8:
            name = "+".join(g for j, g in enumerate(GROUPS) if i & (1 << j)) or "phone"
        else:
            name = ("historyRate", "historyAxis", "historyBoth")[i - 8]
        rows[name] = dict(zip(METRICS, row.tolist(), strict=True))
        rows[name]["closerThanPhone"] = int((errors[i, :, 4] < errors[0, :, 4]).sum())

    # Average the incremental reduction across all six possible replacement
    # orders (Shapley values). Their sum equals phone minus all-reference error.
    parts = np.zeros((3, 3))
    for order in permutations(range(3)):
        mask = 0
        for j in order:
            after = mask | (1 << j)
            parts[j] += (means[mask, 2:] - means[after, 2:]) / 6
            mask = after
    return dict(
        n=errors.shape[1],
        errors=rows,
        reductions={
            g: dict(zip(METRICS[2:], r.tolist(), strict=True))
            for g, r in zip(GROUPS, parts, strict=True)
        },
    )


def score(answers, prediction, profile, study=None, gameplay=None):
    day, counts, rows = pairs(answers, prediction)
    report = {"coverage": counts}
    if not rows:
        return report
    ref = np.stack([x[0] for x in rows])
    phone = np.stack([x[1] for x in rows])
    clean = np.array([x[3] for x in rows])
    panels = [np.where(BITS & i, ref[:, :5], phone) for i in range(8)]
    if counts["historyAvailable"]:
        earlier = np.stack([x[2] if x[2] is not None else x[1] for x in rows])
        panels.extend(np.where(BITS & i, earlier, phone) for i in (2, 4, 6))
    launches = np.stack(panels)
    flight = landings(launches, profile)
    report.update(compare(ref, launches, flight, clean))
    if study is not None:
        other = alternate_profiles(
            launches,
            day,
            study,
            gameplay or Path(__file__).resolve().parents[1],
            profile,
            flight,
        )
        report["gameplayMaxDifferenceYd"] = float(
            np.abs(other.pop("portrait") - flight).max()
        )
        report["priorProfiles"] = {
            key: compare(ref, launches, f, clean) for key, f in other.items()
        }
    return report


def compare(ref, launches, flight, clean):
    forward = cartesian(ref[:, 5:])[:, 0]
    lateral = flight[:, :, 2] - ref[:, 6]
    errors = np.abs(
        np.stack(
            [
                launches[:, :, 3] - ref[:, 3],
                (launches[:, :, 4] - ref[:, 4] + 180) % 360 - 180,
                flight[:, :, 0] - ref[:, 5],
                lateral,
                np.hypot(flight[:, :, 1] - forward, lateral),
            ],
            axis=-1,
        )
    )
    report = {"matched": summarize(errors)}
    if clean.any() and not clean.all():
        report["unflagged"] = summarize(errors[:, clean])
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("answers", "prediction", "flight", "output"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument(
        "--air-study", type=Path, help="Earlier flight calibration summary.json"
    )
    parser.add_argument(
        "--gameplay", type=Path, help="Trusted shared gameplay checkout for --air-study"
    )
    args = parser.parse_args()
    if args.gameplay and not args.air_study:
        parser.error("--gameplay requires --air-study")
    result = score(
        args.answers, args.prediction, args.flight, args.air_study, args.gameplay
    )
    with args.output.open("x") as stream:
        json.dump(result, stream, allow_nan=False, indent=2)
        stream.write("\n")


if __name__ == "__main__":
    main()

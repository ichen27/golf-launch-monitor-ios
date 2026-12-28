"""Plan and audit repeated lab impacts. No ball observations enter a setup map."""

import argparse
import csv
import hashlib
import json
import math
import os
import random
import subprocess
from datetime import date
from functools import cache
from pathlib import Path

import numpy as np

from .equipment_study import registry
from .impact_measurement import measure, rotation_input
from .omni_eval import RELEASE

_MPS_PER_MPH = 0.44704
_MEASUREMENT_ERRORS = (
    ValueError,
    TypeError,
    KeyError,
    ArithmeticError,
    np.linalg.LinAlgError,
)


@cache
def _engine_revision():
    # The bridge owns the engine pin. Read it without loading an Arc Lab checkout.
    return subprocess.check_output(
        [
            "node",
            "--input-type=module",
            "-e",
            "import {revision} from './material_replay.mjs'; process.stdout.write(revision)",
        ],
        cwd=Path(__file__).resolve().parent,
        text=True,
        timeout=15,
    )


def _preflight(arc, library):
    """Check every setup with the pinned solver before creating a capture folder."""
    if arc is None:
        raise ValueError("Supply --arc or set ARC_MATERIAL_CHECKOUT")

    def unique(pairs):
        fields = dict(pairs)
        if len(fields) != len(pairs):
            raise ValueError("Duplicate equipment library key")
        return fields

    # Pass the exact object parsed from the frozen bytes instead of reopening
    # the file. Reject ambiguous input before serialization loses duplicate keys.
    envelope = json.loads(library, object_pairs_hook=unique)
    script = """
        import {readFileSync} from 'node:fs'
        import {loadEngine, revision} from './material_replay.mjs'
        try {
            const {checkSetups} = await loadEngine(process.argv[1])
            checkSetups(JSON.parse(readFileSync(0, 'utf8')))
            process.stdout.write(revision)
        } catch (error) {
            console.error(error.message)
            process.exitCode = 1
        }
    """
    check = subprocess.run(
        ["node", "--input-type=module", "-e", script, str(arc.resolve())],
        cwd=Path(__file__).resolve().parent,
        input=json.dumps(envelope, allow_nan=False),
        capture_output=True,
        text=True,
        timeout=15,
    )
    if check.returncode:
        raise ValueError(f"Equipment preflight failed. {check.stderr.strip()}")
    if check.stdout != _engine_revision():
        raise ValueError("The pinned engine changed during equipment preflight")


def _digest(value):
    data = json.dumps(value, allow_nan=False, sort_keys=True, separators=(",", ":"))
    return hashlib.sha256(data.encode()).hexdigest()


def _day(value):
    if not isinstance(value, str) or date.fromisoformat(value).isoformat() != value:
        raise ValueError("Expected a calendar date in YYYY-MM-DD")
    return value


def make_plan(library, setup_id, day, seed, speeds, offset_mm, pilot=None):
    """Derive the schedule from registry metadata. The CLI preflights the physics."""
    indexed = registry(json.loads(library))
    if not indexed or setup_id not in indexed:
        raise ValueError("Unknown equipment setup")
    setup = indexed[setup_id]
    equipment = {k: setup.get(k) for k in ("id", "club", "headId", "ballId", "shaftId")}
    if not all(isinstance(v, str) and v.strip() for v in equipment.values()):
        raise ValueError("Missing equipment identifier")
    if type(seed) is not int or seed < 0:
        raise ValueError("Expected a nonnegative integer seed")
    if (
        len(speeds) != 2
        or any(
            type(x) not in (int, float) or not math.isfinite(x) or x <= 0
            for x in (*speeds, offset_mm)
        )
        or speeds[0] >= speeds[1]
    ):
        raise ValueError("Supply two increasing positive speeds and a positive offset")
    protocol = dict(equipment=equipment, approachMps=list(speeds), offsetMm=offset_mm)
    plan = dict(
        protocol=protocol,
        date=_day(day),
        seed=seed,
        librarySha256=hashlib.sha256(library).hexdigest(),
        engineSha256=_engine_revision(),
        pilotSha256=None,
    )
    if pilot is not None:
        previous = pilot["plan"]
        if previous["pilotSha256"] is not None or not pilot["measured"]:
            raise ValueError("Need a pilot audit with measured impacts")
        if previous["protocol"] != protocol:
            raise ValueError("Use the same assembly and targets on the follow-up")
        if day <= _day(previous["date"]) or previous["seed"] == seed:
            raise ValueError("Use a later date and a different seed")
        plan["pilotSha256"] = _digest(pilot)
    d = offset_mm
    sites = (
        ("center", 0, 0),
        ("high", 0, d),
        ("low", 0, -d),
        ("toe", d, 0),
        ("heel", -d, 0),
    )
    order = random.Random(seed)
    slots = []
    for block in range(1, 5):
        conditions = [(site, y, z, speed) for site, y, z in sites for speed in speeds]
        order.shuffle(conditions)
        for site, y, z, speed in conditions:
            slots.append(
                dict(
                    slot=len(slots) + 1,
                    block=block,
                    site=site,
                    toeMm=y,
                    upMm=z,
                    approachMps=speed,
                )
            )
    return dict(plan, slots=slots)


def template(plan):
    return dict(
        planSha256=_digest(plan),
        date=None,
        setupId=None,
        faceCenterM=None,
        attempts=[
            dict(
                slot=s["slot"], source=None, row=None, centerFromLocal=None, record=None
            )
            for s in plan["slots"]
        ],
    )


def _index(plan, capture):
    if (
        capture["planSha256"] != _digest(plan)
        or capture["date"] != plan["date"]
        or capture["setupId"] != plan["protocol"]["equipment"]["id"]
    ):
        raise ValueError("Capture and frozen plan disagree")
    indexed, mapped = {}, set()
    for entry in capture["attempts"]:
        slot = entry["slot"]
        if (
            type(slot) is not int
            or not 1 <= slot <= len(plan["slots"])
            or slot in indexed
        ):
            raise ValueError("Expected a unique planned slot")
        pair = entry.get("source"), entry.get("row")
        if pair != (None, None):
            if any(type(x) is not int or x < 1 for x in pair) or pair in mapped:
                raise ValueError("Expected a unique positive source and row")
            mapped.add(pair)
        indexed[slot] = entry
    return indexed


def _array(value, shape):
    a = np.asarray(value)
    if a.dtype.kind not in "iuf" or a.shape != shape or not np.isfinite(a).all():
        raise ValueError(f"Expected finite survey values of shape {shape}")
    return a.astype(float)


def _incoming(record, basis):
    # Do not pass the full capture into the pre-impact reducer. In particular,
    # a missing or invalid ball track must never select the comparison subset.
    segment = {k: record["before"][k] for k in ("timeS", "headM")}
    local = rotation_input(record["markersM"], segment, record["firstTouchS"])
    transform = _array(basis, (3, 3))
    if not np.allclose(transform.T @ transform, np.eye(3), rtol=0, atol=1e-6):
        raise ValueError("Expected an orthogonal transformation into center-face axes")
    # Angular velocity is axial. Strike positions are polar, so only rates
    # acquire a determinant sign when the survey and solver differ in handedness.
    axial = np.sign(np.linalg.det(transform)) * transform
    rate = axial @ local["headOmegaRadS"]
    if not np.isfinite(rate).all() or np.any(abs(rate) > 500):
        raise ValueError("Center-frame rate outside the solver range")
    return (
        rate.tolist(),
        transform,
        axial,
        _digest(np.asarray(segment["headM"], float).tolist()),
    )


def _read_slot(entry, center):
    record = entry.get("record")
    if record is None:
        return {"preError": "Missing capture"}
    try:
        omega, basis, axial, digest = _incoming(record, entry.get("centerFromLocal"))
    except _MEASUREMENT_ERRORS as exc:
        return {"preError": str(exc)}
    result = dict(headOmegaRadS=omega, trackSha256=digest)
    try:
        m = measure(record)
        # Recover the magnitude from the lab fit, independently of the
        # normalized launch used for the range comparison.
        m["ballSpeedMph"] = (
            math.sqrt(2 * m["ballTranslationJ"] / record["ballMassKg"]) / _MPS_PER_MPH
        )
        arm = basis @ record["strikeM"]
        m["strikeMm"] = (1000 * (arm - center)[1:]).tolist()
        m["postHeadOmegaRadS"] = (axial @ m["postHeadOmegaRadS"]).tolist()
        del m["rotationInput"]
        json.dumps(m, allow_nan=False)
        result["measurement"] = m
    except _MEASUREMENT_ERRORS as exc:
        result["measurementError"] = str(exc)
    return result


def _stats(values):
    # The spread of repeats is not an estimate of instrument accuracy.
    n = len(values)
    return dict(
        n=n,
        mean=np.mean(values, axis=0).tolist() if n else None,
        sampleSD=np.std(values, axis=0, ddof=1).tolist() if n > 1 else None,
    )


def _conditions(attempts):
    groups = {}
    for attempt in attempts:
        key = (attempt["site"], attempt["approachMps"])
        groups.setdefault(key, []).append(attempt)
    for (site, speed), group in sorted(groups.items()):
        observed = [a["measurement"] for a in group if "measurement" in a]
        metrics = {}
        for k in (
            "strikeMm",
            "ballSpeedMph",
            "approachMps",
            "normalRestitution",
            "translationFraction",
            "ballEnergyFraction",
            "contactTimeS",
            "postHeadOmegaRadS",
        ):
            metrics[k] = _stats([m[k] for m in observed if k in m])
        yield dict(
            site=site,
            targetApproachMps=speed,
            planned=len(group),
            incomingRadS=_stats(
                [a["headOmegaRadS"] for a in group if "headOmegaRadS" in a]
            ),
            measured=len(observed),
            outsidePassiveRange=sum(m["outsidePassiveRange"] for m in observed),
            **metrics,
        )


def audit(library, plan, capture, pilot=None):
    """Return all attempts, plus matched pre-contact rows for a paired replay."""
    p = plan["protocol"]
    expected = make_plan(
        library,
        p["equipment"]["id"],
        plan["date"],
        plan["seed"],
        p["approachMps"],
        p["offsetMm"],
        pilot,
    )
    if _digest(expected) != _digest(plan):
        raise ValueError("Equipment, engine, pilot or schedule changed after freezing")
    entries = _index(plan, capture)
    center = _array(capture["faceCenterM"], (3,))
    seen = (
        {a["trackSha256"] for a in pilot["attempts"] if "trackSha256" in a}
        if pilot
        else set()
    )
    attempts, rows = [], []
    for slot in plan["slots"]:
        entry = entries.get(slot["slot"], {})
        with np.errstate(all="raise", under="ignore"):
            result = _read_slot(entry, center)
        source, row = entry.get("source"), entry.get("row")
        attempts.append(dict(slot, source=source, row=row, **result))
        if "trackSha256" in result:
            track = result["trackSha256"]
            if track in seen:
                raise ValueError("Reused incoming marker track")
            seen.add(track)
            if source is not None:
                rows.append((source, row, capture["setupId"], *result["headOmegaRadS"]))
    return dict(
        plan=plan,
        planned=len(attempts),
        mapped=len(rows),
        incoming=sum("headOmegaRadS" in a for a in attempts),
        measured=sum("measurement" in a for a in attempts),
        conditions=list(_conditions(attempts)),
        attempts=attempts,
    ), rows


def _review(folder, session, name, plan, mapped):
    """Verify each paired replay was baked with the frozen library and row map."""
    review = json.loads((folder / "Review.json").read_bytes())
    equipment = plan["protocol"]["equipment"]
    setup = equipment["id"]
    assigned = review["equipment"][setup]
    profile = review["profile"]
    # The frozen protocol isolates incoming head rotation. The range-only
    # options are outside its plan even if both replays used the same file.
    if {
        "range_air_version",
        "range_air_sha256",
        "impact_response_version",
        "impact_response_sha256",
    } & profile.keys() or "club_corrections" in review:
        raise ValueError(
            "Impact protocol does not pin range air, impact response or club corrections"
        )
    digest = hashlib.sha256((session / f"{name}.csv").read_bytes()).hexdigest()
    if (
        review["engine_sha256"] != plan["engineSha256"]
        or review["base"] != RELEASE
        or review["face_frame"] != "strike"
        or profile["sha256"] != plan["librarySha256"]
        or profile["setup_map_sha256"] != digest
        or any(assigned[k] != v for k, v in equipment.items())
    ):
        raise ValueError(
            "Replay engine, release, equipment or row map differs from the audit"
        )
    path = folder / "ClubContact.json"
    contacts = json.loads(path.read_bytes()) if path.exists() else {}
    indexed = {}
    with (folder / "Replay.csv").open(newline="", encoding="utf-8") as f:
        for row in csv.DictReader(f):
            key = int(row["source"]), int(row["row"])
            if (
                key not in mapped
                or key in indexed
                or row["setup_id"] != setup
                or row["club"] != equipment["club"]
                or row["face_frame"] != "strike"
            ):
                raise ValueError("Unknown, duplicate or mismatched replay row")
            rates = [row[f"pre_{axis}_rad_s"] for axis in ("normal", "toe", "up")]
            measured = mapped[key]["headOmegaRadS"]
            if (
                name == "rotation"
                and list(map(float, rates)) != measured
                or name == "control"
                and any(rates)
            ):
                raise ValueError("Unexpected incoming rotation in replay")
            details = None
            if row["club_status"] not in {"available", "missing", "out_of_bounds"}:
                raise ValueError("Unknown club result status")
            if row["club_status"] == "available":
                contact = contacts.pop(row["shot"])
                event = contact["event"]
                details = event["contactStudy"]
                speed = math.hypot(*_array(event["outgoing"], (3,)))
                if (
                    contact["setupId"] != setup
                    or event["kind"] != "club"
                    or not math.isclose(
                        speed, float(row["club_speed_mph"]) * _MPS_PER_MPH
                    )
                    or name == "rotation"
                    and details["shaft"]["initialRadS"] != measured
                ):
                    raise ValueError("Club event does not match the assigned strike")
            indexed[key] = row, details
    if contacts or indexed.keys() != mapped.keys():
        raise ValueError("Unmatched contacts or missing replay rows")
    return indexed


def _errors(row, details, measurement):
    # Compare the club-only first landing to the normalized range reference.
    dx, dy = (
        float(row[f"club_{k}_m"]) - float(row[f"tm_{k}_m"])
        for k in ("forward", "right")
    )
    if not math.isfinite(dx) or not math.isfinite(dy):
        raise ValueError("Expected finite landing coordinates")
    errors = dict(landingYd=math.hypot(dx, dy) / 0.9144)
    if measurement is not None:
        t = details["transfer"]
        # shaft.headRadS is in the center frame. event.targetOmega is in world axes.
        predictions = dict(
            ballSpeedMph=float(row["club_speed_mph"]),
            approachMps=t["approachMps"],
            separationMps=t["separationMps"],
            normalRestitution=t["separationMps"] / t["approachMps"],
            translationFraction=t["ballTranslationJ"] / t["headIncidentJ"],
            ballTranslationJ=t["ballTranslationJ"],
            ballEnergyFraction=t["ballToHeadRatio"],
            postHeadOmegaRadS=details["shaft"]["headRadS"],
        )
        for key, value in predictions.items():
            if key in measurement:
                shape = (3,) if key == "postHeadOmegaRadS" else ()
                errors[key] = (
                    _array(value, shape) - _array(measurement[key], shape)
                ).tolist()
    return errors


def compare(session, control, rotation):
    """Score existing club-only replays, pairing by export and row, never by rank."""
    report = json.loads((session / "audit.json").read_bytes())
    plan = report["plan"]
    mapped = {
        (a["source"], a["row"]): a
        for a in report["attempts"]
        if "headOmegaRadS" in a and a["source"] is not None
    }
    if not mapped or len(mapped) != report["mapped"]:
        raise ValueError("Expected mapped incoming rates")
    if plan["engineSha256"] != _engine_revision():
        raise ValueError("Audit uses a different engine revision")
    left = _review(control, session, "control", plan, mapped)
    right = _review(rotation, session, "rotation", plan, mapped)
    rows, pairs = [], {}
    for key, data in mapped.items():
        a, x = left[key]
        b, y = right[key]
        if any(
            a[k] != b[k] for k in a if k.startswith(("delivery_", "tm_")) or k == "shot"
        ):
            raise ValueError(
                "Mapped deliveries or reference flights changed between replays"
            )
        row = dict(
            slot=data["slot"],
            source=key[0],
            row=key[1],
            controlStatus=a["club_status"],
            rotationStatus=b["club_status"],
        )
        rows.append(row)
        m = data.get("measurement")
        if m is not None:
            row["outsidePassiveRange"] = m["outsidePassiveRange"]
            strike = [float(a[k]) for k in ("delivery_offset_mm", "delivery_height_mm")]
            row["trackmanMinusSurveyMm"] = (
                _array(strike, (2,)) - _array(m["strikeMm"], (2,))
            ).tolist()
        if x is None or y is None:
            continue
        row["control"] = _errors(a, x, m)
        row["rotation"] = _errors(b, y, m)
        for metric, value in row["control"].items():
            pairs.setdefault(metric, []).append([value, row["rotation"][metric]])
    metrics = {}
    for metric, values in pairs.items():
        first, second = np.abs(values).mean(axis=0)
        metrics[metric] = dict(
            n=len(values), controlMAE=first.tolist(), rotationMAE=second.tolist()
        )
    return dict(
        planSha256=_digest(plan),
        engineSha256=plan["engineSha256"],
        planned=report["planned"],
        incoming=report["incoming"],
        measured=report["measured"],
        mapped=len(mapped),
        paired=len(pairs.get("landingYd", [])),
        metrics=metrics,
        rows=rows,
    )


def _write_csv(path, header, rows):
    with path.open("x", newline="", encoding="utf-8") as f:
        writer = csv.writer(f)
        writer.writerow(header)
        writer.writerows(rows)


def _write_json(path, value):
    path.write_text(
        json.dumps(value, allow_nan=False, indent=2) + "\n", encoding="utf-8"
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    plan = commands.add_parser("plan", help="freeze a clean-contact schedule")
    plan.add_argument("setup_id")
    plan.add_argument("date", help="capture date YYYY-MM-DD")
    plan.add_argument(
        "--arc",
        type=Path,
        default=os.environ.get("ARC_MATERIAL_CHECKOUT"),
        help="trusted Arc Lab checkout (defaults to ARC_MATERIAL_CHECKOUT)",
    )
    plan.add_argument("--seed", required=True, type=int)
    plan.add_argument("--approach-mps", required=True, type=float, nargs=2)
    plan.add_argument("--offset-mm", required=True, type=float)
    check = commands.add_parser("audit", help="reduce captured lab records")
    check.add_argument("plan", type=Path)
    check.add_argument("capture", type=Path)
    for sub in (plan, check):
        sub.add_argument("library", type=Path)
        sub.add_argument("output", type=Path, help="new directory")
        sub.add_argument("--after", type=Path, help="earlier pilot audit.json")
    score = commands.add_parser("compare", help="check paired club-only replay folders")
    for name in ("session", "control", "rotation", "output"):
        score.add_argument(name, type=Path)
    args = parser.parse_args(argv)
    out = args.output
    try:
        if args.action == "compare":
            result = compare(args.session, args.control, args.rotation)
            out.mkdir(mode=0o700, parents=True)
            _write_json(out / "paired.json", result)
            return
        pilot = json.loads(args.after.read_bytes()) if args.after else None
        library = args.library.read_bytes()
        if args.action == "plan":
            _preflight(args.arc, library)
            planned = make_plan(
                library,
                args.setup_id,
                args.date,
                args.seed,
                args.approach_mps,
                args.offset_mm,
                pilot,
            )
            out.mkdir(mode=0o700, parents=True)
            _write_json(out / "plan.json", planned)
            _write_json(out / "capture.json", template(planned))
            slots = planned["slots"]
            _write_csv(
                out / "schedule.csv", slots[0].keys(), [s.values() for s in slots]
            )
        else:
            report, rows = audit(
                library,
                json.loads(args.plan.read_bytes()),
                json.loads(args.capture.read_bytes()),
                pilot,
            )
            out.mkdir(mode=0o700, parents=True)
            _write_json(out / "audit.json", report)
            keys = ("source", "row", "setup_id")
            _write_csv(out / "control.csv", keys, [r[:3] for r in rows])
            _write_csv(
                out / "rotation.csv",
                (*keys, "normal_rad_s", "toe_rad_s", "up_rad_s"),
                rows,
            )
            print(
                " ".join(
                    f"{k}={report[k]}"
                    for k in ("planned", "incoming", "measured", "mapped")
                )
            )
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        ArithmeticError,
        subprocess.SubprocessError,
    ) as exc:
        parser.error(str(exc))


if __name__ == "__main__":
    main()

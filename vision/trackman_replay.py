"""Bake a private, review-only set of normalized range replays.

python -m vision.trackman_replay RELEASE ARC NEW_DIR EXPORT... [--club-corrections CSV] [--golf-study PROFILE] [--range-air JSON] [--impact-response JSON] [--setup-map CSV]
"""

import argparse
import csv
import json
import subprocess
from collections import Counter
from itertools import batched
from pathlib import Path

import numpy as np

from .equipment_study import assign, registry, setup_metadata
from .material_review import _calibration, read_calibration
from .omni_eval import RELEASE
from .review_output import review_output
from .trackman_compare import build_comparison
from .trackman_inputs import read_exports
from .trackman_range import build_range
from .trackman_stage import motion, verify_stage, write_stage


def forward(arc, records, profile):
    # Build separate requests. Delivery simulations see no ball measurements.
    setups = registry(profile.get("golfStudy"))
    records, _ = assign(records, setups)

    def request(record, mode):
        start = {mode: record[mode]}
        if setups:
            start["setupId"] = record["setupId"]
        return start

    requests = [request(r, "launch") for r in records]
    requests.extend(request(r, "delivery") for r in records if r["delivery"])
    payload = {"requests": requests}
    if "golfStudy" in profile:
        payload["study"] = profile["golfStudy"]
    for field in ("rangeAir", "impactResponse"):
        if field in profile:
            payload[field] = profile[field]
    output = subprocess.run(
        ["node", Path(__file__).with_name("trackman_forward.mjs"), arc],
        input=json.dumps(payload, allow_nan=False),
        text=True,
        stdout=subprocess.PIPE,
        check=True,
        timeout=90,
    )
    result = json.loads(output.stdout)
    sims = result["simulations"]
    if len(sims) != len(requests) or any(s and s["fps"] != 240 for s in sims):
        raise ValueError("Unexpected Arc Lab results")
    for req, sim in zip(requests, sims, strict=True):
        if setups and sim is not None and sim.get("setupId") != req["setupId"]:
            raise ValueError("Engine selected different equipment")
    clubs = iter(sims[len(records) :])
    return result["revision"], [
        (s, next(clubs) if r["delivery"] else None)
        for r, s in zip(records, sims[: len(records)], strict=True)
    ]


def columns(launch, target, total):
    return dict(
        speed_mph=launch["speed"],
        loft_deg=launch["loft"],
        direction_deg=launch["direction"],
        spin_rpm=launch["spin"],
        axis_deg=launch["axis"],
        forward_m=target["forward"],
        right_m=target["right"],
        peak_m=target["peak"],
        hang_s=target["hang"],
        descent_deg=target["descent"],
        total_forward_m=total["forward"] if total else None,
        total_right_m=total["right"] if total else None,
    )


def predicted(shot):
    e = next(ev for ev in shot["events"] if ev["kind"] == "ground")
    vx, vy, vz = e["incoming"]
    x, y, _ = e["position"]
    tx, ty, _ = shot["positions_m"][-1]
    return columns(
        shot["launch"],
        dict(
            forward=x,
            right=y,
            peak=shot["summary"]["apexM"],
            hang=e["time"],
            descent=np.degrees(np.arctan2(-vz, np.hypot(vx, vy))),
        ),
        dict(forward=tx, right=ty),
    )


def compare(record, launch, club):
    row = {key: record[key] for key in ("shot", "source", "row", "club")}
    row["club_status"] = (
        "available" if club else ("out_of_bounds" if record["delivery"] else "missing")
    )
    delivery = record["delivery"] or {}
    if "setupId" in record:
        row["setup_id"] = record["setupId"]
        row["face_frame"] = "strike"
        row["ball_radius_m"] = launch["properties"]["ball"]["radiusM"]
        for axis, value in zip(
            ("normal", "toe", "up"),
            delivery.get("headOmegaRadS", [None] * 3),
            strict=True,
        ):
            row[f"pre_{axis}_rad_s"] = value
    row.update(
        delivery_speed_mph=delivery.get("clubSpeed"),
        delivery_attack_deg=delivery.get("attack"),
        delivery_path_deg=delivery.get("path"),
        delivery_face_deg=delivery.get("face"),
        delivery_loft_deg=delivery.get("dynamicLoft"),
        delivery_offset_mm=delivery.get("side"),
        delivery_height_mm=delivery.get("height"),
        delivery_dynamic_lie_deg=delivery.get("dynamicLie"),
        delivery_swing_radius_m=delivery.get("swingRadius"),
    )
    ref = columns(record["launch"], record["target"], record["total"])
    for label, values in (
        ("tm", ref),
        ("launch", predicted(launch)),
        ("club", predicted(club) if club else {}),
    ):
        row.update({f"{label}_{k}": values.get(k) for k in ref})
    return row


def table(path, rows):
    with path.open("x", newline="", encoding="utf-8") as handle:
        writer = csv.DictWriter(handle, fieldnames=list(rows[0]))
        writer.writeheader()
        writer.writerows(rows)


def _correction_audit(records, rows):
    """Account for corrected selections even if the equipment study skips them."""
    status = {row["shot"]: row["club_status"] for row in rows}
    return [
        {
            "shot": r["shot"],
            "source": r["source"],
            "row": r["row"],
            **r["club_correction"],
            "club_status": r["reason"] or status[r["shot"]],
        }
        for r in records
        if "club_correction" in r
    ]


def bake(
    scenes,
    arc,
    output,
    records,
    study=None,
    setup_map=None,
    *,
    range_air=None,
    impact_response=None,
):
    accepted = [r for r in records if r["reason"] is None]
    if not accepted:
        raise ValueError("No eligible normalized range shots")
    output = Path(output).resolve()
    if output.is_relative_to(Path(scenes).resolve()):
        raise ValueError("Keep review files outside the release")
    profile = {"ball": "golf"}
    source = _calibration(profile, None, study)
    if range_air is not None:
        if study is None:
            raise ValueError("Range air requires an explicit golf study")
        profile["rangeAir"], source["range_air_sha256"] = read_calibration(range_air)
    if impact_response is not None:
        if study is None:
            raise ValueError("Impact response requires an explicit golf study")
        profile["impactResponse"], source["impact_response_sha256"] = read_calibration(
            impact_response
        )
    setups = registry(profile.get("golfStudy"))
    records, digest = assign(records, setups, setup_map, subset=True)
    if setups:
        accepted = [r for r in records if r["reason"] is None]
        if not accepted:
            raise ValueError("No eligible shots with matching equipment")
        if digest:
            source["setup_map_sha256"] = digest
    with review_output(output) as staging:
        return _write_reviews(
            scenes, arc, staging, records, accepted, profile, source, setups
        )


def _write_reviews(scenes, arc, output, records, accepted, profile, source, setups):
    mat = None
    radii = set()
    counts = Counter()
    rows = []
    contacts = {}
    for batch in batched(accepted, 12):
        revision, results = forward(arc, batch, profile)
        # Positions are relative to the initial ball centre. Keep every path
        # tangent to the same mat using the engine's resolved ball properties.
        if mat is None:
            mat = build_range(scenes, output, 0)
        for record, (launch, club) in zip(batch, results, strict=True):
            radius = launch["properties"]["ball"]["radiusM"]
            radii.add(radius)
            if len(radii) > 1 and not setups:
                raise ValueError("Inconsistent ball radius across TrackMan paths")
            origin = mat + [0, 0, radius]
            row = compare(record, launch, club)
            if club and setups:
                contacts[str(record["shot"])] = {
                    "setupId": record["setupId"],
                    "event": club["events"][0],
                }
            elif club and "contactStudy" in club["events"][0]:
                contacts[str(record["shot"])] = club["events"][0]["contactStudy"]
            modes = []
            for mode, sim in (("Matched", launch), ("Launch", launch), ("Club", club)):
                if sim is None:
                    continue
                if sim["properties"]["ball"]["radiusM"] != radius:
                    raise ValueError("Inconsistent ball radius across TrackMan paths")
                times, points = motion(
                    sim, origin, record["target"] if mode == "Matched" else None
                )
                folder = output / mode
                folder.mkdir(exist_ok=True)
                path = folder / f"{record['shot']:04d}.usdc"
                write_stage(path, mode, times, points, radius)
                counts["verified_keys"] += verify_stage(path, times, points, radius)
                counts[mode] += 1
                modes.append(mode)
            compare_dir = output / "Compare"
            compare_dir.mkdir(exist_ok=True)
            build_comparison(compare_dir / path.name, modes, origin, record["total"])
            counts["Compare"] += 1
            rows.append(row)
    table(output / "Replay.csv", rows)
    contact_note = ""
    if "rangeAir" in profile:
        source["range_air_version"] = profile["rangeAir"]["version"]
        contact_note = (
            f"Optional {source['range_air_version']} adjusts air using each path's own launch. "
            "It models normalized range outputs only.\n"
        )
    if "impactResponse" in profile:
        source["impact_response_version"] = profile["impactResponse"]["version"]
        contact_note += (
            "Club uses a bounded delivery-dependent calibration before contact. "
            "Launch and Matched bypass this calibration.\n"
        )
    if contacts:
        counts["ClubContact"] = len(contacts)
        (output / "ClubContact.json").write_text(
            json.dumps(contacts, indent=2, allow_nan=False) + "\n"
        )
        contact_note += (
            "ClubContact.json maps Replay.csv shots to simulated contact diagnostics.\n"
        )
    if len(accepted) < len(records):
        table(
            output / "Excluded.csv",
            [
                {k: r[k] for k in ("shot", "source", "row", "reason")}
                for r in records
                if r["reason"]
            ],
        )
    report = dict(
        review_only=True,
        base=RELEASE,
        engine_sha256=revision,
        ball_radius_m=radius if len(radii) == 1 else None,
        profile=source,
        counts=counts,
        excluded=Counter(r["reason"] for r in records if r["reason"]),
        club_status=Counter(row["club_status"] for row in rows),
    )
    changes = _correction_audit(records, rows)
    if changes:
        table(output / "ClubCorrections.csv", changes)
        report["club_corrections"] = {
            "count": len(changes),
            "club_status": Counter(r["club_status"] for r in changes),
            "evidence": Counter(r["evidence"] for r in changes),
            "map_sha256": sorted({r["map_sha256"] for r in changes}),
        }
        contact_note += (
            "Replay.csv uses the corrected clubs. ClubCorrections.csv preserves "
            "the original selections, evidence categories and replay status.\n"
        )
    if setups:
        used = Counter(row["setup_id"] for row in rows)
        report["equipment"] = {
            key: {
                **setup_metadata(setups[key]),
                "shots": n,
                "ball_radius_m": setups[key]["ball"]["radiusM"],
            }
            for key, n in used.items()
        }
        report["face_frame"] = "strike"
        contact_note += (
            "Replay.csv setup_id identifies the equipment in Review.json. Evidence labels are user-supplied.\n"
            "TrackMan face and loft refer to the strike. The setup uses this frame regardless of its original setting.\n"
        )
    size = (
        f"Simulated ball diameter is {radius * 2000:g} mm."
        if len(radii) == 1
        else "See ball_radius_m in Replay.csv for each simulated ball."
    )
    (output / "Review.json").write_text(json.dumps(report, indent=2) + "\n")
    (output / "README.txt").write_text(
        "Private range review. Extract the whole directory before opening a stage.\n"
        "Pick a shot number from Replay.csv. Open Matched/NNNN.usdc in Omniverse,\n"
        "choose /World/Follow and play from zero in real time (240 time codes/s).\n"
        "Open Compare/NNNN.usdc with /World/Overview to compare the paths.\n"
        "White is Matched, cyan is Launch, orange is Club when available.\n"
        "White and gold rings show the reported landing and final position when known.\n"
        f"Only the overview uses enlarged markers. {size}\n"
        "Matched uses normalized launch, peak, hang, descent and first landing.\n"
        "Apex time and intermediate positions are inferred. Playback stops at landing.\n"
        "Launch starts from normalized ball data. Club uses raw delivery alone when\n"
        "available. Both simulate through rest with the same Arc Lab material engine.\n"
        "They assume a flat fairway. No measured bounce timing or actual swing is supplied.\n"
        "The file stores positions. Leave dynamic rigid body simulation off.\n"
        "Right is positive in CSV and negative Y in USD. Heights are above launch.\n"
        "Results can overlap calibration data. Keep all layers out of training and evaluation.\n"
        f"{contact_note}"
        "See venue/SOURCES.md for material credits and Review.json for provenance.\n"
    )
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("scenes", "arc", "output"):
        parser.add_argument(key, type=Path)
    parser.add_argument("exports", nargs="+", type=Path)
    parser.add_argument("--golf-study", type=Path)
    parser.add_argument(
        "--range-air", type=Path, help="Private normalized-range air response"
    )
    parser.add_argument(
        "--impact-response", type=Path, help="Private single-setup contact response"
    )
    parser.add_argument(
        "--club-corrections",
        type=Path,
        help="Private club selection CSV, see docs/TRACKMAN-CLUB-CORRECTIONS.md",
    )
    parser.add_argument(
        "--setup-map", type=Path, help="Private source,row,setup_id CSV"
    )
    args = parser.parse_args()
    if args.setup_map and not args.golf_study:
        parser.error("--setup-map requires --golf-study")
    print(
        json.dumps(
            bake(
                args.scenes,
                args.arc,
                args.output,
                read_exports(args.exports, club_corrections=args.club_corrections),
                args.golf_study,
                args.setup_map,
                range_air=args.range_air,
                impact_response=args.impact_response,
            ),
            indent=2,
        )
    )


if __name__ == "__main__":
    main()

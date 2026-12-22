"""Pool audited, tracer-free RTX strike windows with the optical training set.

Pass hashes recorded at transfer, independently of the working render folders.
The rendered actor's entire motion family belongs to training in this study.
Neither the old Fairway footage nor any phone pixels are read by this trainer.
"""

import argparse
import hashlib
import io
import json
from pathlib import Path

import numpy as np

from . import flight_observations as detector
from . import flight_reference, flight_score, flight_study, omni_eval
from .flight_optics import REST, TICKS, VIEWS, project
from .flight_study import write
from .measurement_splits import check

CLUB = dict(iron_a="7i", iron_b="7i", wedge_a="PW", wedge_b="PW")
LIGHTS = ("day", "dim", "dark")
# Exclude any shutter touching the indoor barrier, including a partial exposure.
HALF_SHUTTER = 0.001 * 240 / 2


def _bytes(path, sha):
    if path.resolve() != path.absolute() or not path.is_file():
        raise ValueError(f"Missing or indirect input {path.name}")
    raw = path.read_bytes()
    if hashlib.sha256(raw).hexdigest() != sha:
        raise ValueError(f"Input hash mismatch for {path.name}")
    return raw


def _frames(folder, clip):
    raw = _bytes(folder / clip["file"], clip["sha256"])
    with np.load(io.BytesIO(raw), allow_pickle=False) as bundle:
        if bundle.files != ["frames"]:
            raise ValueError("Expected a single luma array")
        frames = bundle["frames"]
    if frames.shape != (27, 540, 960) or frames.dtype != np.uint8:
        raise ValueError("Expected 27 native uint8 exposures")
    if any(np.array_equal(a, b) for a, b in zip(frames, frames[1:])):
        raise ValueError("Repeated frame in RTX capture")
    return frames


def _validate(clip):
    venue, view, ident = clip["venue"], clip["view"], clip["id"]
    fields = {
        "id",
        "club",
        "venue",
        "view",
        "light",
        "file",
        "sha256",
        "camera",
        "centers_m",
        "first_contact_tick",
    }
    if (
        set(clip) != fields
        or venue not in omni_eval.VENUES
        or view not in VIEWS
        or ident not in CLUB
        or clip["club"] != CLUB[ident]
        or clip["light"] not in LIGHTS
        or clip["file"] != f"{venue}-{ident}-{view}.npz"
    ):
        raise ValueError("Unexpected RTX capture identity or file")
    cam = clip["camera"]
    if (
        (cam["width"], cam["height"]) != (960, 540)
        or not 0 < cam["focal"] < 5000
        or detector.mount("", cam, [])["rest"][2] <= 0
    ):
        raise ValueError("Expected a visible address at native sensor scale")
    xyz = np.asarray(clip["centers_m"], float)
    tick = clip["first_contact_tick"]
    if (
        xyz.shape != (27, 3)
        or not np.isfinite(xyz).all()
        or not np.allclose(xyz[:3], REST, atol=1e-6)
        or xyz[3, 0] <= 0
        or (venue in ("Home", "Bay")) != (tick is not None)
        or (tick is not None and not 1 < tick < 240)
    ):
        raise ValueError("Unexpected launch geometry or contact timing")


def verify_plan(path):
    path = path.absolute()
    plan = json.loads(path.read_bytes())
    omni_eval.require_receipt(plan["scene"])
    assets = [f for f in path.parent.iterdir() if f != path and f.name != ".DS_Store"]
    if (
        omni_eval.fingerprint(path.parent, assets) != plan["files"]
        or {r["id"]: r["club"] for r in plan["shots"]} != CLUB
        or len(plan["shots"]) != len(CLUB)
    ):
        raise ValueError("Changed synthetic motion assets or club assignments")
    return plan


def _check_path(clip, folder, shots):
    ident = clip["id"]
    expected = shots[ident]["indoor"].get(clip["venue"])
    stop = clip["first_contact_tick"]
    if expected and (stop is None or abs(stop - expected["wall_ms"] * 0.24) > 1e-5):
        raise ValueError("Indoor contact disagrees with the plan")
    # Outside the screen collision window, use the free-flight displacement
    # in launch axes. The screen return has no supervision in this experiment.
    arc = json.loads((folder / f"{ident}-flight.json").read_bytes())
    reference = REST + np.asarray(arc["positions_m"][322:349])
    valid = TICKS + HALF_SHUTTER < stop if stop is not None else slice(None)
    if not np.allclose(
        np.asarray(clip["centers_m"])[valid], reference[valid], rtol=0, atol=1e-6
    ):
        raise ValueError("Flight centers disagree with the plan")


def load_renders(renders, plan, cameras):
    """Check the trusted render manifests, then require consistent, complete triplets."""
    clips = []
    shots = {r["id"]: r for r in verify_plan(plan)["shots"]}
    fingerprint = flight_study.digest(plan)
    for path, sha in renders:
        folder = Path(path)
        meta = json.loads(_bytes(folder / "complete.json", sha))
        omni_eval.require_receipt(meta["scene"])
        if (
            meta["schema"] != "dimple-rtx-expansion-v1"
            or meta["expansion_sha256"] != fingerprint
            or meta["probe"] is not False
            or meta["renderer"] != "PathTracing"
            or not 1 <= meta["spp"] <= 128
            or meta["clock_hz"] != 240
            or meta["exposure_s"] != 0.001
            or meta["readout_s"] != 0
            or meta["shutter_samples"] != 3
            or not meta["clips"]
        ):
            raise ValueError("Expected a complete RTX expansion, not a probe")
        for clip in meta["clips"]:
            _validate(clip)
            if clip["camera"] != cameras[clip["view"]]:
                raise ValueError("Capture camera differs from the verified release")
            _check_path(clip, plan.parent, shots)
            clips.append((folder, clip))
    if (
        {c["venue"] for _, c in clips} != set(omni_eval.VENUES)
        or {c["club"] for _, c in clips} != set(CLUB.values())
        or len({c["light"] for _, c in clips}) < 2
    ):
        raise ValueError("Expected all venues, both clubs and varied lighting")
    return sorted(clips, key=lambda pair: (pair[1]["file"], pair[1]["light"]))


def _seed(clip):
    # The programmed motion is deterministic. This seed controls sampling
    # of background candidates, with separate streams per camera and light.
    return 24506000 + list(CLUB).index(clip["id"])


def inventory(clips, field):
    rows = [r for r in flight_study.inventory() if r["dataset"] != "divot"]
    for _, clip in clips:
        rows.append(
            dict(
                dataset="rtx-expansion",
                version="v1",
                family_id=omni_eval.RELEASE,
                event_id=f"expansion-{clip['id']}",
                seed=_seed(clip),
                modality="rendered",
                view=clip["view"],
                split="train",
                variant=f"{clip['venue']}-{clip['light']}",
                asset_sha256=clip["sha256"],
            )
        )
    rendered = check(rows, three_views=True)
    field_rows = [json.loads(line) for line in field.read_text().splitlines()]
    if not any(r["modality"] == "phone" for r in field_rows) or any(
        r["split"] != "dev" or r["modality"] not in ("phone", "monitor")
        for r in field_rows
    ):
        raise ValueError("Only field development inventories are allowed")
    rows.extend(field_rows)
    return rows, dict(check(rows), three_view_groups=rendered["three_view_groups"])


def examples(clip, frames):
    """Extract full-frame candidates before using the projected centers as labels."""
    cam = clip["camera"]
    offers, arm = detector.candidates(cam, TICKS, frames)
    projected = project(cam, clip["centers_m"])
    stop = clip["first_contact_tick"]
    rows = []
    negatives = {}
    for tick, x, y, d, attrs in offers:
        if stop is not None and tick + HALF_SHUTTER >= stop:
            continue
        cx, cy, size = projected[tick + 2]
        error = np.hypot(x - cx, y - cy)
        if error <= min(3, 0.29 * size) and 0 <= cx < 960 and 0 <= cy < 540:
            rows.append((attrs, [cx - x, cy - y, size / d]))
        elif error > 0.75 * size:
            negatives.setdefault(tick, []).append((attrs, None))
    # Bound influence of busy backgrounds and Monte Carlo noise per exposure.
    rng = np.random.default_rng(
        [
            _seed(clip),
            VIEWS.index(clip["view"]),
            omni_eval.VENUES.index(clip["venue"]),
            LIGHTS.index(clip["light"]),
        ]
    )
    for pool in negatives.values():
        rng.shuffle(pool)
        rows.extend(pool[:4])
    return arm, rows


def run(scenes, binary, field, out, render, plan, replay=False):
    import cv2

    cv2.setNumThreads(1)
    receipt = omni_eval.preflight(scenes)
    raw = json.loads((scenes / "venues.json").read_bytes())["cameras"]
    cameras = {v: flight_reference._native(v.title(), raw[v]) for v in VIEWS}
    clips = load_renders(render, plan, cameras)
    rows, audit = inventory(clips, field)
    out.mkdir(exist_ok=False, parents=True)
    write(out / "split.json", audit)
    write(out / "release.json", receipt)
    with (out / "inventory.jsonl").open("x") as f:
        for row in rows:
            print(json.dumps(row, sort_keys=True), file=f)
    # Decode only bytes that match the pinned manifests. No fit is started
    # until even the last batch has passed the frame and split checks.
    extra = {"day": [], "mixed": []}
    stats = []
    for folder, clip in clips:
        arm, items = examples(clip, _frames(folder, clip))
        extra[arm].extend(items)
        stats.append(
            dict(
                file=clip["file"],
                light=clip["light"],
                arm=arm,
                candidates=len(items),
                disks=sum(t is not None for _, t in items),
            )
        )
    if not any(s["disks"] for s in stats):
        raise ValueError("No moving disk proposals matched the renderer")
    write(
        out / "renders.json",
        dict(
            plan=flight_study.digest(plan),
            manifests=sorted(sha for _, sha in render),
            clips=stats,
        ),
    )
    print(
        "RTX windows",
        len(stats),
        "matched disks",
        sum(s["disks"] for s in stats),
        flush=True,
    )
    groups = detector.optical_groups(flight_study.DETECTOR)
    for arm in groups:
        groups[arm].extend(extra[arm])
    models, correction = flight_study.freeze(
        out,
        binary,
        detector.fit_groups(groups),
        extra_sources=(
            "expansion_fit",
            "expansion_rtx",
            "measurement_splits",
            "omni_eval",
            "flight_score",
        ),
        extra_artifacts=("renders.json", "split.json", "release.json"),
    )
    if replay:
        print("Frozen. Replaying independent optical families", flush=True)
        dev = [
            r for r in rows if r["dataset"] == "sensor" and r["modality"] == "rendered"
        ]
        results = flight_study.measured(binary, dev, {}, models)
        flight_study.write_predictions(out, results, correction)
        write(out / "score.json", flight_score.report(out, sensor_only=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("scenes", "binary", "field", "out"):
        parser.add_argument(arg, type=Path)
    parser.add_argument("--plan", type=Path, required=True)
    parser.add_argument(
        "--render",
        action="append",
        nargs=2,
        required=True,
        metavar=("DIRECTORY", "MANIFEST_SHA256"),
    )
    parser.add_argument(
        "--replay",
        action="store_true",
        help="Replay paired optical development shots after fitting",
    )
    run(**vars(parser.parse_args()))

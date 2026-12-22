"""Validate the packed RTX sweep before fitting native detector checkpoints.

Keep the complete rig in a common family. Phase 3 supplies a related-motion
diagnostic only. Selection uses independent optical development scenes. The
comparison command accepts no footage, launch monitor data or sealed scores.
"""

import argparse
import io
import json
import re
import shutil
from collections import Counter
from pathlib import Path

import numpy as np

from . import expansion_fit, flight_study, omni_eval, sweep_rtx
from . import native_detector as native
from . import native_detector_eval as replay
from . import native_detector_pack as pack
from .flight_optics import LIGHTS, REST, TICKS, VIEWS
from .flight_study import digest, write
from .measurement_splits import check

# Fresh launch families for the final run after model selection. This is
# independent of detector fitting and the previously seen optical seed range.
SEALED = range(24668000, 24668050)
SWEEP_LIMIT = 60000


def batches(data):
    """Take one atomic snapshot of the paired renderer/feature transfer receipts."""
    records = {}
    for row in (data / "SHA256SUMS").read_text().splitlines():
        m = re.fullmatch(
            r"([0-9a-f]{64})\s+((?:Home|Bay|Range|Fairway)-[0-9]{6})/(complete\.json|rows\.npz)",
            row,
        )
        if not m:
            raise ValueError("Invalid RTX transfer receipt")
        digest_value, folder, file = m.groups()
        before = records.setdefault(folder, {}).setdefault(file, digest_value)
        if before != digest_value:
            raise ValueError("Render receipt changed during transfer")
    if not records or any(len(row) != 2 for row in records.values()):
        raise ValueError("Missing paired RTX manifest or packed observations")
    return records


def check_trajectory(clip, shot, variants):
    positions = np.asarray(clip["centers_m"], float)
    rest = REST + [0, 0, shot["tee_m"]]
    if positions.shape != (27, 3) or not np.isfinite(positions).all():
        raise ValueError("Invalid trajectory")
    stop = clip["first_contact_tick"]
    if clip["stationary"]:
        if stop is not None or not np.allclose(positions, rest, atol=1e-6):
            raise ValueError("Expected stationary control")
        return
    room = shot["indoor"].get(clip["venue"])
    if (room is not None) != (stop is not None) or (
        room and abs(0.24 * room["wall_ms"] - stop) > 1e-5
    ):
        raise ValueError("Unexpected barrier timing")
    flight = json.loads((variants / (shot["id"] + "-flight.json")).read_bytes())
    centers = rest + np.asarray(flight["positions_m"][322:349])
    mask = TICKS < stop if stop is not None else slice(None)
    if not np.allclose(positions[mask], centers[mask], rtol=0, atol=1e-6):
        raise ValueError("Incorrect RTX motion or tee position")


def same_parameter(key, value, expected):
    # NumPy's uniform scaling may differ by a final rounding step on ARM
    # and x86. Keep counts, seeds, timings, IDs and file names exact.
    if key in {"level", "read_noise", "shot_noise"}:
        return (
            type(value) in (int, float)
            and np.isfinite(value)
            and abs(value - expected) <= 1e-14
        )
    return value == expected


def manifest(data, folder, receipt, checked, variants):
    records = json.loads(
        expansion_fit._bytes(data / folder / "complete.json", receipt["complete.json"])
    )
    scene, plan, shots = checked
    clips = records["clips"]
    if (
        records["scene"] != scene
        or records["expansion_sha256"] != plan
        or records["schema"] != sweep_rtx.SCHEMA
        or records["clock_hz"] != 240
        or records["renderer"] != "PathTracing"
        or records["probe"] is not False
        or not 1 <= records["spp"] <= 128
        or not clips
        or len(clips) % 3
    ):
        raise ValueError("Unexpected camera sweep manifest")
    venue, first = folder.split("-")
    for index in range(0, len(clips), 3):
        shot, metadata = sweep_rtx.scenario(venue, int(first) + index // 3, shots)
        cameras = metadata.pop("cameras")
        for view, c in zip(VIEWS, clips[index : index + 3], strict=True):
            name = f"{venue}-{shot['id']}-take{metadata['seed']:06}-{view}.npz"
            required = dict(
                **metadata,
                id=shot["id"],
                club=shot["club"],
                venue=venue,
                view=view,
                tee_m=shot["tee_m"],
                file=name,
            )
            if (
                any(
                    not same_parameter(key, c[key], value)
                    for key, value in required.items()
                )
                or not re.fullmatch("[0-9a-f]{64}", c["sha256"])
                or any(
                    not np.allclose(c["camera"][key], val, rtol=0, atol=1e-8)
                    for key, val in cameras[view].items()
                )
            ):
                raise ValueError(
                    "Camera or delivery does not match the registered scenario"
                )
            check_trajectory(c, shot, variants)
    return clips


def packed(data, folder, receipt, clips):
    blob = expansion_fit._bytes(data / folder / "rows.npz", receipt["rows.npz"])
    with np.load(io.BytesIO(blob), allow_pickle=False) as table:
        if (
            set(table.files) != {"schema", "manifest", "rows", "offsets"}
            or table["schema"].item() != pack.SCHEMA
            or table["manifest"].item() != receipt["complete.json"]
        ):
            raise ValueError("Feature receipt differs from render")
        rows = table["rows"]
        offsets = table["offsets"]
    if (
        rows.dtype != np.float32
        or rows.ndim != 2
        or rows.shape[1] != native.FEATURES + 4
        or not np.isfinite(rows).all()
        or offsets.dtype != np.int32
        or offsets.shape != (len(clips) + 1,)
        or offsets[0] != 0
        or offsets[-1] != len(rows)
        or np.any(np.diff(offsets) < 0)
    ):
        raise ValueError("Invalid packed observation layout")
    for c, a, b in zip(clips, offsets[:-1], offsets[1:], strict=True):
        part = rows[a:b]
        times = part[:, 0]
        detected = part[:, -1] != 0
        stop = c["first_contact_tick"]
        limit = max(
            120 * (c["exposure_s"] + abs(c["readout_s"])), 1 if c["readout_s"] else 0
        )
        if (
            not np.isin(times, np.r_[-1, 1:25]).all()
            or (stop is not None and np.any(times + limit >= stop))
            or np.any(detected & ((times <= 0) | c["stationary"]))
            or np.any(abs(part[:, -3:-1]) > 3.001)
            or np.any((part[detected, -1] < 0.38) | (part[detected, -1] > 2.6))
            or np.any(part[~detected, -3:] != 0)
        ):
            raise ValueError("Untrustworthy motion labels")
        yield c, part


def inventory(initial, extra, field):
    rows = [r for r in flight_study.inventory() if r["dataset"] in ("patch", "sensor")]
    for seed in SEALED:
        for view in VIEWS:
            for light in LIGHTS:
                ident = f"optical-{seed}"
                rows.append(
                    dict(
                        dataset="sensor",
                        version="v2",
                        family_id=ident,
                        event_id=ident,
                        split="test",
                        modality="rendered",
                        view=view,
                        seed=seed,
                        variant=light,
                    )
                )
    for c in initial:
        rows.append(
            dict(
                dataset="rtx-expansion",
                version="v1",
                family_id=omni_eval.RELEASE,
                event_id="expansion-" + c["id"],
                split="train",
                modality="rendered",
                view=c["view"],
                seed=expansion_fit._seed(c),
                asset_sha256=c["sha256"],
                variant=c["venue"] + "-" + c["light"],
            )
        )
    for c in extra:
        rows.append(
            dict(
                dataset="rtx-sweep",
                version="v1",
                family_id=omni_eval.RELEASE,
                event_id="sweep-" + c["id"],
                split="train",
                modality="rendered",
                view=c["view"],
                seed=24700000 + c["seed"],
                asset_sha256=c["sha256"],
                variant=str(c["seed"]),
            )
        )
    optical = check(rows, three_views=True)
    phone = [json.loads(line) for line in field.read_text().splitlines()]
    if not phone or any(r["split"] != "dev" or r["modality"] != "phone" for r in phone):
        raise ValueError("Only development phone metadata may be registered")
    rows.extend(phone)
    return rows, dict(check(rows), three_view_groups=optical["three_view_groups"])


def sample(groups):
    """Sample evenly across bursts before applying an absolute memory bound."""
    rng = np.random.default_rng(1816)
    training, diagnostic = [], []
    for c, part in groups:
        kept = part[rng.choice(len(part), min(36, len(part)), replace=False)]
        (diagnostic if c["id"].endswith("_3") else training).append(kept)

    def combine(pieces, limit):
        if not pieces:
            return np.empty((0, native.FEATURES + 4), np.float32)
        result = np.concatenate(pieces)
        if len(result) > limit:
            result = result[rng.choice(len(result), limit, replace=False)]
        return result

    return combine(training, SWEEP_LIMIT), combine(diagnostic, 12000)


def balanced(groups):
    """Keep every training proposal and allocate unit mass per nonempty burst.

    Phase three remains diagnostic only. Refuse oversized sweeps explicitly
    rather than silently discarding the last batches.
    """
    train, counts, diagnostic = [], [], []
    total = 0
    for clip, part in groups:
        if clip["id"].endswith("_3"):
            diagnostic.append((clip, part))
        elif len(part):
            total += len(part)
            if total > 1_500_000:
                raise ValueError("Split the sweep before fitting over 1.5M components")
            train.append(part)
            counts.append(len(part))
    if not counts:
        raise ValueError("Missing training bursts")
    _, hold = sample(diagnostic)
    fractions = np.repeat(1 / np.asarray(counts, dtype=np.float64), counts)
    return np.concatenate(train), hold, fractions


def diagnostic(model, rows):
    """Phase-three classification only, never used to choose a winner."""
    if not len(rows):
        return {}
    predicted = np.zeros(len(rows))
    features = rows[:, 1:-3]
    for tree in model["detector"]:
        indices = np.zeros(len(rows), int)
        attrs, left, right, threshold, value = (
            np.asarray(tree[key])
            for key in ("feature", "left", "right", "threshold", "value")
        )
        for _ in range(12):
            ids = np.flatnonzero(attrs[indices] != -1)
            if not len(ids):
                break
            cur = indices[ids]
            indices[ids] = np.where(
                features[ids, attrs[cur]] <= threshold[cur], left[cur], right[cur]
            )
        predicted += value[indices]
    keep = predicted / len(model["detector"]) >= 0.35
    positive = rows[:, -1] > 0
    return dict(
        components=len(rows),
        disks=int(positive.sum()),
        disk_hits=int((keep & positive).sum()),
        false_candidates=int((keep & ~positive).sum()),
    )


def checkpoint(binary, base, package, data, out, *, all_components=False):
    # Re-use the initial, verified 48-burst expansion. Keep all other RTX
    # families and the pre-existing field panel together in one audit.
    base, package, data = base.resolve(), package.resolve(), data.resolve()
    original = []
    for line in (base / "manifest-digests.txt").read_text().splitlines():
        status, venue, sha = line.split()
        if status != "DONE" or venue not in omni_eval.VENUES:
            raise ValueError("Unexpected base inputs")
        original.append((base / "batch" / venue, sha))
    if len(original) != 4 or len({p for p, _ in original}) != 4:
        raise ValueError("Incomplete base")
    first = [c for p, s in original for c in native.manifest(p, s)["clips"]]
    if len(first) != 48:
        raise ValueError("Expected complete initial batch")
    checked = sweep_rtx.checked(package)
    receipts = batches(data)
    current = {
        key: manifest(data, key, value, checked, package / "Variants")
        for key, value in sorted(receipts.items())
    }
    clips = [c for group in current.values() for c in group]
    rows, audit = inventory(first, clips, base / "Field/inventory.jsonl")
    groups = (
        pair
        for key, group in current.items()
        for pair in packed(data, key, receipts[key], group)
    )
    fractions = None
    if all_components:
        train, hold, fractions = balanced(groups)
    else:
        train, hold = sample(groups)
    if not len(train) or not np.any(train[:, -1] > 0):
        raise ValueError("No supervised launches in the sweep yet")
    extra = [(r[1:-3], r[-3:] if r[-1] else None) for r in train]
    native.train(binary, original, out, supplement=extra, fractions=fractions)
    config = json.loads((out / "FlightDetector.json").read_bytes())
    with (out / "inventory.jsonl").open("x") as f:
        for row in rows:
            print(json.dumps(row, sort_keys=True), file=f)
    write(
        out / "sweep.json",
        dict(
            plan=checked[1],
            receipts=receipts,
            audit=audit,
            selected=len(train),
            sampling="all-balanced" if all_components else "capped",
            selected_disks=int((train[:, -1] > 0).sum()),
            diagnostic=diagnostic(config, hold),
            clips=len(clips),
            training_clips=sum(not c["id"].endswith("_3") for c in clips),
            coverage={
                k: dict(Counter(c[k] for c in clips))
                for k in (
                    "id",
                    "club",
                    "venue",
                    "view",
                    "light",
                    "stationary",
                    "exposure_s",
                )
            },
        ),
    )


def ranking(scores):
    if scores["controls"]["attempts"] != 144 or scores["all"]["attempts"] != 576:
        raise ValueError("Incomplete synthetic development comparison")
    overall = scores["all"]
    return (
        -scores["controls"]["resolved"],
        overall["native"]["within_all_limits"],
        min(scores[view]["native"]["within_all_limits"] for view in VIEWS),
        overall["hits"],
    )


def select(candidates, out):
    """Check the complete fixture panel and restrict selection to synthetic development."""
    runs = []
    expected = {
        (s, v, light)
        for s in flight_study.DEVELOPMENT
        for v in VIEWS
        for light in LIGHTS
    }
    for model, folder in candidates:
        model, folder = Path(model), Path(folder)
        seal = json.loads((folder / "freeze.json").read_bytes())
        rows = json.loads((folder / "predictions.json").read_bytes())
        if (
            len(rows) != len(expected)
            or {(r["seed"], r["view"], r["light"]) for r in rows} != expected
            or any(r["control"] != (r["seed"] % 5 == 0) for r in rows)
            or digest(model) != seal["model"]
            or digest(folder / "predictions.json") != seal["predictions"]
        ):
            raise ValueError("Expected a complete frozen optical development run")
        scores, _ = replay.statistics(rows)
        if scores != json.loads((folder / "score.json").read_bytes()):
            raise ValueError("Scores changed since native replay")
        runs.append((ranking(scores), model, seal))
    if not runs or len({(r["solver"], r["detector"]) for _, _, r in runs}) != 1:
        raise ValueError("Inconsistent scoring tools")
    best, model, _ = max(runs, key=lambda r: r[0])
    if best[0] != 0:
        raise ValueError("No candidate rejected all stationary controls")
    out.mkdir(parents=True)
    shutil.copyfile(model, out / "FlightDetector.json")
    write(
        out / "selection.json",
        dict(model=digest(model), candidates=[dict(r, rank=k) for k, _, r in runs]),
    )


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    commands = ap.add_subparsers(dest="mode", required=True)
    fit = commands.add_parser("train")
    for key in ("detector", "base", "package", "data", "output"):
        fit.add_argument(key, type=Path)
    fit.add_argument(
        "--all-components",
        action="store_true",
        help="Use all eligible components, weighting each burst equally",
    )
    pick = commands.add_parser("select")
    pick.add_argument("output", type=Path)
    pick.add_argument(
        "--candidate",
        nargs=2,
        action="append",
        required=True,
        metavar=("WEIGHTS", "OPTICAL"),
    )
    test = commands.add_parser("test")
    for key in ("selected", "detector", "solver", "output"):
        test.add_argument(key, type=Path)
    args = ap.parse_args()
    if args.mode == "train":
        checkpoint(
            args.detector,
            args.base,
            args.package,
            args.data,
            args.output,
            all_components=args.all_components,
        )
    elif args.mode == "select":
        select(args.candidate, args.output)
    else:
        seal = json.loads((args.selected / "selection.json").read_bytes())
        model = args.selected / "FlightDetector.json"
        if seal["model"] != digest(model) or any(
            entry["detector"] != digest(args.detector)
            or entry["solver"] != digest(args.solver)
            for entry in seal["candidates"]
        ):
            raise ValueError("Model or native tool changed after selection")
        replay.evaluate(
            model,
            args.detector,
            args.solver,
            args.output,
            replay.synthetic(len(SEALED), seeds=SEALED),
        )
        replay.score(args.output)

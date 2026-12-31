"""Deprecated archive. Audit paired launches and camera schedules. Optionally verify rendered datasets."""

import argparse
import csv
import json
from collections import Counter
from pathlib import Path

import numpy as np

from vision.curriculum import (
    BAG,
    KINDS,
    MIN_PAIRS,
    MIN_VIDEO,
    PAIRS,
    VERSION,
    VIDEO,
    block,
    check_cache,
    scenario,
    verify_clip,
)
from vision.paired_impact import generate, pairs


def soft_region(a):
    speed, angle = a["observation"].T[:2]
    return (
        (a["material"] == 1)
        & (abs(a["grams"] - 7) <= 1)
        & (speed >= 50)
        & (speed <= 65)
        & (angle >= 28)
        & (angle <= 36)
    )


def counts(a, images):
    cells = Counter(zip(a["club"], a["kind"], a["foam"], strict=True))
    summary = dict(
        rows=len(a["club"]), cells=len(cells), minimum_per_cell=min(cells.values())
    )
    if not images:
        region = soft_region(a)
        summary["soft_iron_EVA"] = {
            k: int(np.count_nonzero(region & (a["club"] == k)))
            for k, v in BAG.items()
            if v.family == "iron"
        }
    return summary


def write_rows(path, rows):
    with path.open("w", newline="") as f:
        writer = csv.DictWriter(f, list(rows[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def csv_value(value):
    # Different CPU math libraries can round a sample differently at the
    # last bit. Only the published examples use this display precision.
    return round(value, 6) if isinstance(value, float) else value


def examples(a):
    from flight import FoamAir, simulate

    # Project the same delivery in still air without a net. Keep landing
    # labels separate from the noisy launch features used for training.
    block = slice(MIN_PAIRS)
    foam = FoamAir(
        a["grams"][block],
        a["diameter"][block],
        a["texture"][block],
        decay=a["decay"][block],
    )
    tee = a["tee"][block]
    practice = simulate(a["practice"][block], foam, dt=1 / 240, tee_m=tee)
    regulation = simulate(a["regulation"][block], dt=1 / 240, tee_m=tee)
    for i in range(MIN_PAIRS):
        row = {
            key: csv_value(a[key][i].item())
            for key in (
                "club",
                "kind",
                "nominal",
                "backswing",
                "downswing",
                "speed",
                "loss",
                "attack",
                "path",
                "face",
                "loft",
                "contact",
                "material",
                "grams",
                "diameter",
                "tee",
                "rebound",
                "stiffness",
                "recovery",
                "damping",
                "strain",
                "absorbed_j",
                "texture",
                "decay",
                "air_forward",
                "air_right",
            )
        }
        for key in ("observation", "practice", "regulation"):
            for name, value in zip(
                ("mph", "launch", "azimuth", "rpm", "tilt"), a[key][i], strict=True
            ):
                row[key + "_" + name] = round(float(value), 6)
        row["practice_still_yd"] = round(float(practice[i, 0]), 4)
        row["regulation_still_yd"] = round(float(regulation[i, 0]), 4)
        yield row


def scene_rows(split):
    for seed in range(VIDEO[split], VIDEO[split] + MIN_VIDEO):
        r = scenario(split, seed)
        yield {
            k: csv_value(r[k])
            for k in (
                "seed",
                "club",
                "kind",
                "foam",
                "backswing",
                "tempo",
                "venue",
                "net",
                "ground",
                "light",
                "clutter",
                "color",
            )
        }


def report(out):
    from vision.scene_policy import deprecated

    deprecated("coverage_report.report")


def _report_archived(out):
    out.mkdir(exist_ok=True, parents=True)
    numeric = {}
    for split, (n, seed, extended) in PAIRS.items():
        a = generate(
            n, seed, extended=extended, short_game=split.startswith("delivery-")
        )
        numeric[split] = dict(seed=seed, extended=extended, **counts(a, False))
        if split in ("foam-train", "foam-eval"):
            write_rows(out / (split + ".csv"), list(examples(a)))
    schedules = {}
    for split, start in VIDEO.items():
        a = block(split, 0)
        schedules[split] = dict(start=start, **counts(a, True))
        if split in ("field-train", "field-test"):
            write_rows(out / (split + ".csv"), list(scene_rows(split)))
    return dict(
        curriculum=VERSION,
        lofts={k: v.loft for k, v in BAG.items()},
        shots=KINDS,
        paired_sets=numeric,
        first_camera_blocks=schedules,
    )


def clips(folder, split, full):
    paths = sorted(folder.glob("*.npz"))
    if len(paths) < MIN_VIDEO or [int(p.stem) for p in paths] != list(
        range(VIDEO[split], VIDEO[split] + len(paths))
    ):
        raise ValueError(f"Incomplete {split} clips")
    for path in paths:
        verify_clip(path, split, full=full)
    return len(paths)


def shards(folder, expected):
    seeds = []
    count = 0
    for path in sorted(folder.glob("*.npz"), key=lambda f: int(f.stem)):
        with np.load(path, allow_pickle=False) as data:
            check_cache(data)
            seeds.extend(data["seeds"])
            count += int(data["counts"].sum())
    if expected != seeds:
        raise ValueError(f"Missing or mixed training clips in {folder}")
    return count


def rendered(field=None, trajectory=None, motion=None):
    result = {}
    if field:
        for split in ("train", "test"):
            result["field-" + split] = clips(
                field / split, "field-" + split, split == "test"
            )
        start = VIDEO["field-train"]
        result["field_samples"] = shards(
            field / "crops", list(range(start, start + result["field-train"]))
        )
    if trajectory:
        from vision.trajectory_data import RANGES

        seeds = []
        for split, (start, n) in RANGES.items():
            result[split] = clips(trajectory / split, split, split != "crop")
            if result[split] != n:
                raise ValueError(f"Incorrect size for {split}")
            if split in ("crop", "training"):
                seeds.extend(range(start, start + n))
        for name in ("patches", "detail"):
            result[name] = shards(trajectory / name, seeds)
    if motion:
        from vision.motion_data import checked_bursts

        for split in ("train", "dev", "test"):
            for name in ("club", "spin"):
                paths = checked_bursts(motion / split, name, training=split == "train")
                result[f"{name}-{split}"] = len(paths)
    return result


def compare_transfer(paths):
    from vision.scene_policy import deprecated

    deprecated("coverage_report.compare_transfer")


def _compare_transfer_archived(paths):
    """Use one unseen delivery panel, one flight model and no optical spin."""
    from flight import INITIAL, simulate
    from vision.models.deprecated.foam import estimate

    n, seed, extended = PAIRS["transfer-test"]
    a = generate(n, seed, extended=extended)
    obs, target, grams, mm, material = pairs(a)
    reference = simulate(target, INITIAL, dt=0.025)[:, 0]
    results = []
    groups = {}

    def record(name, version, pred, valid):
        error = np.full(n, np.inf)
        if valid.any():
            error[valid] = abs(
                simulate(pred[valid], INITIAL, dt=0.025)[:, 0] - reference[valid]
            )

        def stats(mask):
            e = error[mask & valid]
            return dict(
                attempts=int(mask.sum()),
                returned=len(e),
                within_10yd=int((e <= 10).sum()),
                mae_yd=round(float(e.mean()), 2) if len(e) else None,
            )

        results.append(
            dict(
                model=name,
                curriculum=version,
                all=stats(np.ones(n, bool)),
                club={k: stats(a["club"] == k) for k in BAG},
                shot={k: stats(a["kind"] == k) for k in KINDS},
                soft_EVA_7i=stats(soft_region(a) & (a["club"] == "7i")),
            )
        )

    for path in paths:
        payload = json.loads(path.read_text())
        version = payload.get("curriculum", "legacy")
        pred, valid = estimate(payload, obs, grams, mm, material, False)
        record(path.stem, version, pred, valid)
        group = groups.setdefault(version, {})
        if payload["version"] in group:
            raise ValueError(
                "Supply one standard and one extended export per generation"
            )
        group[payload["version"]] = (payload, pred, valid)
    for version, group in groups.items():
        if set(group) == {1, 2}:
            base, pred, valid = group[1]
            _, wide, accepted = group[2]
            # Match FoamFlight.swift. Only out-of-domain inputs take the fallback.
            outside = np.any(
                (obs[:, :3] < base["lower"]) | (obs[:, :3] > base["upper"]), axis=1
            )
            record(
                "standard_with_fallback",
                version,
                np.where(outside[:, None], wide, pred),
                np.where(outside, accepted, valid),
            )
    return dict(
        seed=seed, synthetic=True, optical=False, flight="INITIAL", results=results
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("out", type=Path)
    for key in ("field", "trajectory", "motion"):
        p.add_argument("--" + key, type=Path)
    p.add_argument("--compare-transfer", type=Path, nargs="+")
    args = p.parse_args()
    if args.compare_transfer or not any((args.field, args.trajectory, args.motion)):
        from vision.scene_policy import deprecated

        deprecated("paired example generation and foam transfer")
    data = dict(
        status="deprecated archive",
        verified_files=rendered(args.field, args.trajectory, args.motion),
    )
    args.out.mkdir(exist_ok=True, parents=True)
    (args.out / "coverage.json").write_text(
        json.dumps(data, indent=2, ensure_ascii=False, allow_nan=False) + "\n"
    )
    print(VERSION, len(BAG), "clubs", len(KINDS), "shots", data["verified_files"])

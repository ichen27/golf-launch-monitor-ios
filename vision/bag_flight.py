"""Offline picker-39 impact/flight reconstruction from simulated club tracks.

Run once in a new private directory. The test comparison is committed before
reading its references. This is neither a camera test nor a launch-v1 score.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import csv
import hashlib
import json
import os
import platform
import subprocess
from pathlib import Path

import numpy as np

from vision.measurement_splits import check, read_rows
from vision.shared_data import VIEWS, _observe

ROOT = Path(__file__).resolve().parents[1]
VERSION = "bag-numeric-v1"
SPLITS = {"train": (820_000_000, 4), "dev": (821_000_000, 1), "test": (822_000_000, 1)}
CLUBS = 39
HEIGHTS = 103
VIRTUAL = (
    "club_mph",
    "path_deg",
    "attack_deg",
    "face_deg",
    "loft_deg",
    "side_mm",
    "height_mm",
)
TARGETS = ("ball_mph", "spin_rpm", "carry_yd")
COLUMNS = ("seed", "club", "tee_mm", *VIRTUAL, *TARGETS)
BANDS = ((0, 0), (1, 15), (16, 35), (36, 60), (61, 80), (81, 102))
RIDGE = 12.0
SOURCES = (
    "vision/bag_flight.py",
    "vision/shared_data.py",
    "vision/measurement_splits.py",
    "course/bag_sample.mjs",
    "course/bag_events.mjs",
    "course/package.json",
    "course/scale.js",
    "course/physics.js",
    "course/engine/model.js",
    "course/engine/trainingBag.js",
    "course/engine/downswing.js",
    "course/engine/mechanics.js",
    "course/engine/flight.js",
    "course/range/freeHead.js",
    "course/range/impact.js",
)


def require(ok, text):
    if not ok:
        raise ValueError(text)


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def write(path, data):
    with path.open("x") as f:
        json.dump(data, f, sort_keys=True, indent=2, allow_nan=False)
        f.write("\n")


def save(path, arrays):
    with path.open("xb") as f:
        np.savez_compressed(f, **arrays)


def arrays(path):
    with np.load(path, allow_pickle=False) as f:
        return {name: f[name] for name in f.files}


def generate(split):
    start, repeats = SPLITS[split]
    wire = subprocess.check_output(
        ["node", "course/bag_sample.mjs", split, str(start), str(repeats)], cwd=ROOT
    )
    header, data = wire.split(b"\n", 1)
    meta = json.loads(header)
    labels = meta["labels"]
    require(len(set(labels)) == len(labels) == CLUBS, "expected all picker labels")
    require(tuple(meta["fields"]) == COLUMNS, "unexpected numerical fields")
    rows = np.frombuffer(data, dtype="<f8").reshape(-1, len(COLUMNS))
    ix = np.arange(CLUBS * HEIGHTS * repeats)
    require(
        np.isfinite(rows).all()
        and len(rows) == len(ix)
        and np.array_equal(rows[:, 0], start + ix)
        and np.array_equal(rows[:, 1], ix // HEIGHTS % CLUBS)
        and np.array_equal(rows[:, 2], ix % HEIGHTS),
        "bad shot schedule",
    )
    return labels, rows


def observe(start, club, tee, delivery):
    """No ball readings, launch, spin or flight inputs. One unlinked view at a time."""
    event = np.repeat(np.arange(len(club)), 3)
    view = np.tile(np.arange(3), len(club))
    # The v2 simulator shares lighting between views. Supply zero placeholders
    # to the three ball channels. Remove them and any inferred fields entirely.
    physical = np.column_stack((np.zeros((len(club), 3)), delivery))
    values, sigma, source, quality = _observe(
        start, event, view, physical, np.zeros(len(view), dtype=bool), with_quality=True
    )
    observed = np.isin(source[:, 3:], ("tracked", "estimated", "projected"))
    return dict(
        club=club[event].astype(int),
        gap=tee[event].astype(int),
        view=view,
        values=np.where(observed, values[:, 3:], np.nan),
        sigma=np.where(observed, sigma[:, 3:], np.nan),
        quality=np.where(observed, quality[:, 3:], np.nan),
    )


def prepare(out):
    seen = set()
    names = None
    with (out / "inventory.jsonl").open("x") as f:
        for split, (start, _) in SPLITS.items():
            labels, rows = generate(split)
            require(names is None or names == labels, "club catalog changed")
            names = labels
            obs = observe(start, rows[:, 1], rows[:, 2], rows[:, 3:10])
            save(out / "inputs" / f"{split}.npz", obs)
            save(out / "keys" / f"{split}.npz", dict(events=rows))
            for row in rows:
                # Ignore club, clearance, seed, outputs and split when comparing
                # physical deliveries. Keep all camera variants in a single family.
                key = hashlib.sha256(row[3:10].tobytes()).hexdigest()
                require(key not in seen, "repeated physical delivery")
                seen.add(key)
                seed = int(row[0])
                for view in VIEWS[:3]:
                    record = dict(
                        dataset="picker-39",
                        version=VERSION,
                        modality="numeric",
                        split=split,
                        event_id=f"event-{seed}",
                        seed=seed,
                        family_id=key,
                        variant=view,
                    )
                    f.write(json.dumps(record, separators=(",", ":")) + "\n")
            print(f"{split} complete: {len(rows)} independent deliveries", flush=True)
    audit = check(read_rows([out / "inventory.jsonl"]))
    require(
        audit["events"] == audit["families"] == len(seen) == 24102
        and audit["splits"] == {"train": 48204, "dev": 12051, "test": 12051},
        "failed full three-view inventory",
    )
    write(
        out / "inventory.json",
        dict(labels=names, columns=COLUMNS, duplicates=0, **audit),
    )
    return names


def design(data, centers):
    """Fixed sensor scales. No family, seed, frame, outcome or paired-view features."""
    club = data["club"]
    raw = data["values"]
    available = np.isfinite(raw)
    centered = np.where(available, raw - centers[club], 0) / [12, 4, 3, 4, 5, 10, 6]
    speed, _, attack, _, loft, side, height = centered.T
    view = np.eye(3)[data["view"]]
    identity = np.eye(CLUBS)[club]
    gap = data["gap"] / 102
    trust = np.nan_to_num(data["quality"], nan=0.5) - 0.5
    uncertainty = np.nan_to_num(data["sigma"][:, :3]) / 5
    # Club-specific speed slopes distinguish a wedge from a driver. Nonlinear
    # offsets capture some of the reduction in speed on an off-center strike.
    return np.column_stack(
        (
            identity,
            identity * speed[:, None],
            view,
            gap,
            np.minimum(gap * 4, 1),
            centered,
            centered**2,
            available,
            trust,
            centered * trust,
            uncertainty,
            speed * loft,
            attack * loft,
            side * height,
            view * speed[:, None],
        )
    )


def train(data, targets):
    from vision.scene_policy import deprecated

    deprecated("bag_flight.train")


def _train_archived(data, targets):
    """Fit one shared multivariate ridge model on training only."""
    clubs = data["club"]
    require(targets.shape == (len(clubs), len(TARGETS)), "unaligned training targets")
    centers = np.zeros((CLUBS, len(VIRTUAL)))
    prior = np.empty((CLUBS, len(TARGETS)))
    for i in range(CLUBS):
        group = clubs == i
        require(group.any(), "missing training club")
        prior[i] = np.median(targets[group], axis=0)
        values = data["values"][group]
        counts = np.isfinite(values).sum(axis=0)
        centers[i] = np.nansum(values, axis=0) / np.maximum(1, counts)
    keep = np.isfinite(data["values"][:, 0])
    require(
        set(clubs[keep]) == set(range(CLUBS)), "a club has no readable training shots"
    )
    x = design(data, centers)[keep]
    y = targets[keep] - prior[clubs[keep]]
    w = np.linalg.solve(x.T @ x + RIDGE * np.eye(x.shape[1]), x.T @ y)
    require(np.isfinite(w).all(), "invalid fitted weights")
    return dict(weights=w, centers=centers, prior=prior)


def predict(data, model):
    baseline = model["prior"][data["club"]].copy()
    estimate = baseline + design(data, model["centers"]) @ model["weights"]
    require(np.isfinite(estimate).all(), "invalid prediction")
    missing = ~np.isfinite(data["values"][:, 0])
    # Identical gate for paired MAE. Also report the always-on club prior.
    estimate[missing] = np.nan
    return dict(estimate=np.maximum(0, estimate), baseline=baseline)


def metrics(truth, pred, prior):
    read = np.isfinite(pred[:, 0])
    require(
        np.array_equal(np.isfinite(pred), np.broadcast_to(read[:, None], pred.shape)),
        "partial read",
    )
    n = int(read.sum())
    result = dict(
        attempts=len(read),
        reads=n,
        no_reads=int((~read).sum()),
        coverage_pct=100 * n / len(read),
    )
    for i, key in enumerate(TARGETS):
        model_error = np.abs(pred[:, i] - truth[:, i])
        prior_error = np.abs(prior[:, i] - truth[:, i])
        result[f"{key}_mae"] = float(model_error[read].mean()) if n else None
        result[f"{key}_prior_same_reads_mae"] = (
            float(prior_error[read].mean()) if n else None
        )
        result[f"{key}_prior_all_mae"] = float(prior_error.mean())
    return result


def report(out, split, names):
    # Read only completed, frozen predictions. Never regenerate a missing row.
    result = arrays(out / f"{split}-predictions.npz")
    keys = arrays(out / "keys" / f"{split}.npz")["events"]
    y = np.repeat(keys[:, -3:], 3, axis=0)
    pred, prior = result["estimate"], result["baseline"]
    require(y.shape == pred.shape == prior.shape, "misaligned score vectors")
    clubs = np.repeat(keys[:, 1], 3)
    gaps = np.repeat(keys[:, 2], 3)
    cameras = np.tile(VIEWS[:3], len(keys))
    all_rows = np.ones(len(y), dtype=bool)
    panels = []
    for view in ("all", *VIEWS[:3]):
        for i, label in enumerate(["all", *names], -1):
            selected = all_rows if i == -1 else clubs == i
            if view != "all":
                selected = selected & (cameras == view)
            for lo, hi in [(0, 102), *BANDS]:
                ix = selected & (gaps >= lo) & (gaps <= hi)
                panels.append(
                    dict(
                        view=view,
                        club=label,
                        gap_mm=f"{lo}-{hi}",
                        families=int(ix.sum()) // (3 if view == "all" else 1),
                        **metrics(y[ix], pred[ix], prior[ix]),
                    )
                )
    with (out / f"{split}-metrics.csv").open("x", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(panels[0]))
        writer.writeheader()
        writer.writerows(panels)
    # Resample the three views jointly, preserving the no-read pattern.
    rng = np.random.default_rng(703)
    valid = np.isfinite(pred[:, 0]).reshape(-1, 3).sum(axis=1)
    errors = np.abs(pred - y) - np.abs(prior - y)
    sums = np.nansum(errors.reshape(-1, 3, 3), axis=1)
    draws = []
    for _ in range(500):
        ids = rng.integers(len(keys), size=len(keys))
        draws.append(sums[ids].sum(axis=0) / valid[ids].sum())
    ci = np.percentile(draws, [2.5, 97.5], axis=0)
    summary = dict(
        panels=[
            p
            for p in panels
            if p["club"] == "all" and (p["gap_mm"] == "0-102" or p["view"] == "all")
        ],
        family_bootstrap_95pct_mae_minus_same_reads_prior={
            name: ci[:, i].tolist() for i, name in enumerate(TARGETS)
        },
    )
    write(out / f"{split}-summary.json", summary)
    return summary["panels"][0]


def hashes(out):
    return {
        str(p.relative_to(out)): sha(p) for p in sorted(out.rglob("*")) if p.is_file()
    }


def sources():
    return {p: sha(ROOT / p) for p in SOURCES}


def run(out):
    os.umask(0o077)
    out.mkdir(parents=True, exist_ok=False)
    for d in ("inputs", "keys"):
        (out / d).mkdir()
    write(
        out / "protocol.json",
        dict(
            version=VERSION,
            rng_start_and_replicates=SPLITS,
            sensor="shared_data._observe v2",
            sources=sources(),
            python=platform.python_version(),
            numpy=np.__version__,
            node=subprocess.check_output(["node", "-v"], text=True).strip(),
            club_count=CLUBS,
            tee_mm_inclusive=[0, 102],
            bands=BANDS,
            views=VIEWS[:3],
            scope="Regulation, clean contacts, prescribed swing, level fairway, still air. No controls or real recordings.",
            inputs="Picker club, supplied gap, single simulated club track with uncertainty, quality and missingness. No ball fields.",
            limitations="Assumed equipment, swing and sensor distributions. No images, tee detection, real-world or launch-v1 claims.",
            outputs=TARGETS,
            prior="Train-only per-club median, on common reads and on all attempts",
            model="Closed-form multi-output ridge on centered noisy club features, residual to the median",
            penalty=RIDGE,
            abstention="No valid club speed. MAE uses shared reads. Count all attempts.",
            selection="One fixed fit. No tuning on dev or test. One frozen prediction pass on each.",
            endpoint="MAE in mph, rpm and yd. Report every view/club/band and paired family-bootstrap 95% intervals.",
        ),
    )
    labels = prepare(out)
    features = arrays(out / "inputs/train.npz")
    y = arrays(out / "keys/train.npz")["events"][:, -3:]
    model = train(features, np.repeat(y, 3, axis=0))
    save(out / "model.npz", model)
    del model, features
    write(out / "freeze.json", hashes(out))
    for split in ("dev", "test"):
        frozen = json.loads((out / "freeze.json").read_text())
        require(
            all(sha(out / k) == v for k, v in frozen.items())
            and sources() == json.loads((out / "protocol.json").read_text())["sources"],
            "predeclared inputs, source or model changed",
        )
        # Exclusive marker precedes inference. Only the scorer loads this split's labels.
        write(out / f"{split}-started.json", dict(freeze=sha(out / "freeze.json")))
        preds = predict(
            arrays(out / "inputs" / f"{split}.npz"), arrays(out / "model.npz")
        )
        save(out / f"{split}-predictions.npz", preds)
        score = report(out, split, labels)
        print(split, json.dumps(score, allow_nan=False), flush=True)
    write(out / "sha256.json", hashes(out))
    for file in out.rglob("*"):
        file.chmod(0o500 if file.is_dir() else 0o400)
    out.chmod(0o500)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--out", type=Path, required=True, help="New private output directory"
    )
    run(parser.parse_args().out)

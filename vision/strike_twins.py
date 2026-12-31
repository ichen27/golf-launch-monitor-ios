"""Paired Strike experiment: same core deliveries with and without optical dots.

One long-lived copy of the same audit executable per model receives the exact
same header and pixel buffers. No seed, reference data or marking flag is sent
to inference. Optical spin is disabled for both to isolate the marks' effect.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import os
import struct
import subprocess
from contextlib import ExitStack, contextmanager
from dataclasses import asdict, replace
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.strike_benchmark import scores
from vision.strike_comparison import error, passed
from vision.strike_scene import FPS, FRAMES, make_shot, render

SPLITS = {"dev": (30_206_000, 4000), "heldout": (30_600_000, 10000)}
SYSTEMS = ("v2", "candidate")
MARKINGS = ("plain", "marked")
TILT = 58
SHUTTER = 6000


def seeds(split, count, offset=0):
    start, limit = SPLITS[split]
    if count < 1 or offset < 0 or offset + count > limit:
        raise ValueError("Requested shots outside the paired split")
    return range(start + offset, start + offset + count)


@contextmanager
def _audit(exe, fit, networks):
    if not fit.is_file() or not any(networks.glob("*.json")):
        raise ValueError("Missing Strike fit or network files")
    env = dict(
        os.environ,
        STRIKE_FIT=str(fit.resolve()),
        STRIKE_NETWORK_DIR=str(networks.resolve()),
        STRIKE_OPTICAL="0",
        STRIKE_EXPOSURE_SECONDS=str(1 / SHUTTER),
    )
    with subprocess.Popen(
        [exe.resolve(strict=True)],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        env=env,
    ) as process:
        try:
            yield process
        finally:
            process.stdin.close()
    if process.returncode:
        raise RuntimeError(f"Audit failed for {networks}")


def predict(models, shot):
    fov, x, y, frames = render(shot, TILT, 1 / SHUTTER)
    header = struct.pack("<6d", FRAMES, FPS, fov, TILT, x, y)
    for model in models.values():
        model.stdin.write(header)
    count = 0
    for frame in frames:
        if count >= FRAMES or frame.shape != (540, 960) or frame.dtype != np.uint8:
            raise ValueError("Unexpected luma frame")
        pixels = np.ascontiguousarray(frame)
        for model in models.values():
            model.stdin.write(pixels)
        count += 1
    if count != FRAMES:
        raise ValueError("Incomplete trial")
    result = {}
    for name, model in models.items():
        model.stdin.flush()
        line = model.stdout.readline()
        if not line:
            raise RuntimeError(f"No audit response for {name}")
        result[name] = json.loads(line)
    return result


def rows(models, split, count, offset=0):
    for seed in seeds(split, count, offset):
        delivery = make_shot(seed, "core")
        for marking in MARKINGS:
            shot = replace(delivery, marked=marking == "marked")
            for name, pred in predict(models, shot).items():
                yield (
                    (name, marking),
                    dict(
                        split=split,
                        tilt=TILT,
                        shutter=SHUTTER,
                        optical=False,
                        ref=asdict(shot),
                        pred=pred,
                    ),
                )


def paths(root):
    return {(s, m): root / f"{s}-{m}.jsonl" for s in SYSTEMS for m in MARKINGS}


def run(args):
    import cv2

    cv2.setNumThreads(1)
    seeds(args.split, args.count, args.offset)
    out = args.output
    out.mkdir(parents=True, exist_ok=True)
    targets = paths(out)
    if any(p.exists() for p in targets.values()):
        raise FileExistsError("Use a fresh output directory")
    # An interrupted audit must not appear as four complete paired result files.
    with TemporaryDirectory(dir=out) as work:
        staged = paths(Path(work))
        with ExitStack() as stack:
            streams = {k: stack.enter_context(p.open("x")) for k, p in staged.items()}
            models = {
                name: stack.enter_context(
                    _audit(args.exe, args.fit, getattr(args, name))
                )
                for name in SYSTEMS
            }
            for key, row in rows(models, args.split, args.count, args.offset):
                print(json.dumps(row, allow_nan=False), file=streams[key])
        for key, path in staged.items():
            os.link(path, targets[key])


def _read(path, marked):
    by_seed = {}
    with path.open() as source:
        for line in source:
            row = json.loads(line)
            ref = row["ref"]
            seed = ref["seed"]
            split = row["split"]
            if (
                split not in SPLITS
                or seed not in seeds(split, SPLITS[split][1])
                or seed in by_seed
                or ref["panel"] != "core"
                or ref["marked"] is not marked
                or row["optical"] is not False
                or row["tilt"] != TILT
                or row["shutter"] != SHUTTER
                or "optical_rpm" in row["pred"]
            ):
                raise ValueError("Unexpected or duplicate paired audit row")
            by_seed[seed] = row
    return by_seed


def _interval(delta):
    """Resample whole matched shots. Batch draws to bound memory on long runs."""
    rng = np.random.default_rng(1216)
    draws = np.concatenate(
        [rng.choice(delta, (100, len(delta))).mean(axis=1) for _ in range(50)]
    )
    return np.quantile(draws, [0.025, 0.975]).round(3).tolist()


def _pair(before, after, keys):
    # Positive pass deltas are improvements. Negative changes in absolute
    # error are improvements. Every metric reports its own common denominator.
    transitions = [(passed(before[k]), passed(after[k])) for k in keys]
    result = dict(
        attempts=len(keys),
        common_reads=sum(
            "speed_mps" in before[k]["pred"] and "speed_mps" in after[k]["pred"]
            for k in keys
        ),
        before_passes=sum(a for a, b in transitions),
        after_passes=sum(b for a, b in transitions),
        gained=sum(not a and b for a, b in transitions),
        lost=sum(a and not b for a, b in transitions),
    )
    if keys:
        change = np.array([100 * (int(b) - int(a)) for a, b in transitions])
        result.update(
            delta_pass_pp=round(float(change.mean()), 3),
            interval95_pp=_interval(change),
        )
    for metric in ("carry_yd", "side_yd", "spin_rpm", "axis_deg"):
        common = [
            k
            for k in keys
            if metric in before[k]["ref"]
            and metric in before[k]["pred"]
            and metric in after[k]["pred"]
        ]
        result[metric] = {"n": len(common)}
        if common:
            a, b = [
                np.array([error(system[k], metric, metric) for k in common])
                for system in (before, after)
            ]
            result[metric].update(
                before_mae=round(float(a.mean()), 3),
                after_mae=round(float(b.mean()), 3),
                delta_mae=round(float((b - a).mean()), 3),
                interval95=_interval(b - a),
            )
    return result


def score(root):
    data = {k: _read(p, k[1] == "marked") for k, p in paths(root).items()}
    first = data["v2", "plain"]
    if not first or any(d.keys() != first.keys() for d in data.values()):
        raise ValueError("Unpaired attempts")
    split = next(iter(first.values()))["split"]
    for d in data.values():
        for k, r in d.items():
            if r["split"] != split or dict(r["ref"], marked=False) != first[k]["ref"]:
                raise ValueError("Unmatched delivery")
    # The benchmark adds the same simulated landing references to each arm.
    summary = {
        f"{s}-{m}": scores(list(d.values()))["core"] for (s, m), d in data.items()
    }

    def group(keys):
        return {
            **{
                f"v2_to_candidate_{m}": _pair(data["v2", m], data["candidate", m], keys)
                for m in MARKINGS
            },
            **{
                f"plain_to_marked_{s}": _pair(data[s, "plain"], data[s, "marked"], keys)
                for s in SYSTEMS
            },
        }

    drivers = [k for k in first if first[k]["ref"]["club"] == "driver"]
    irons = [k for k in first if first[k]["ref"]["club"] != "driver"]
    return dict(
        split=split,
        systems=summary,
        all=group(list(first)),
        drivers=group(drivers),
        non_drivers=group(irons),
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    trial = commands.add_parser("run")
    trial.add_argument("exe", type=Path)
    trial.add_argument("output", type=Path)
    trial.add_argument("--fit", type=Path, required=True)
    trial.add_argument("--v2", type=Path, required=True)
    trial.add_argument("--candidate", type=Path, required=True)
    trial.add_argument("--split", choices=SPLITS, required=True)
    trial.add_argument("--count", type=int, required=True)
    trial.add_argument("--offset", type=int, default=0)
    commands.add_parser("score").add_argument("output", type=Path)
    args = parser.parse_args()
    if args.action == "run":
        run(args)
    else:
        print(json.dumps(score(args.output), indent=2, allow_nan=False))


if __name__ == "__main__":
    main()

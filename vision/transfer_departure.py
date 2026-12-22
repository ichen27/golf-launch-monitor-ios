"""Deprecated archive. Time sustained loss of the detected ball. No strike labels or trigger times."""

import argparse
import json
import subprocess
from pathlib import Path

import numpy as np

from .transfer_detector import accepted
from .transfer_study import ARMS, digest

ANCHOR = {"behind": 380, "trail": 60, "lead": 0}


def onset(core, ground):
    """First persistent drop, allowing short occlusions that resolve."""
    if len(core) < 12:
        return None
    core = np.asarray(core)
    n = min(40, max(5, len(core) // 4))
    base = np.percentile(core[:n], 85)
    contrast = base - np.median(ground[:n])
    if contrast < 15:
        return None
    lost = core < base - max(15, 0.35 * contrast)
    for i in np.flatnonzero(lost):
        if (
            i > 0
            and i + 10 <= len(core)
            and lost[i : i + 10].mean() >= 0.8
            and lost[i : i + 45].mean() >= 0.75
        ):
            return int(i)
    return None


def frames(path, view):
    if view == "lead":
        yield from np.memmap(path, dtype=np.uint8, mode="r").reshape(-1, 540, 960)
        return
    cmd = [
        "ffmpeg",
        "-nostdin",
        "-v",
        "error",
        "-threads",
        "2",
        "-noautorotate",
        "-i",
        str(path),
        "-an",
        "-filter_threads",
        "1",
        "-vf",
        f"trim=start_frame={ANCHOR[view]},scale=960:540:flags=area",
        "-fps_mode",
        "passthrough",
        "-pix_fmt",
        "gray",
        "-threads",
        "1",
        "-f",
        "rawvideo",
        "pipe:1",
    ]
    with subprocess.Popen(cmd, stdout=subprocess.PIPE) as proc:
        while data := proc.stdout.read(540 * 960):
            gray = np.frombuffer(data, np.uint8).reshape(540, 960)
            yield np.rot90(gray, -1) if view == "behind" else gray
        if proc.wait():
            raise ValueError("Invalid movie")


def times(stream, predictions, anchor):
    points = {
        arm: tuple(map(round, predictions[arm]["point"]))
        for arm in ARMS
        if accepted(predictions[arm])
    }
    traces = {p: ([], []) for p in points.values()}
    if traces:
        y, x = np.mgrid[-20:21, -20:21]
        d2 = x * x + y * y
        core = d2 <= 9
        ring = (d2 >= 225) & (d2 <= 400)
        for frame in stream:
            for (a, b), (c, g) in traces.items():
                if not (0 <= a < frame.shape[1] and 0 <= b < frame.shape[0]):
                    raise ValueError("Point outside movie")
                src = (
                    frame
                    if min(a, b, frame.shape[1] - a - 1, frame.shape[0] - b - 1) >= 20
                    else np.pad(frame, 20, mode="reflect")
                )
                if src is not frame:
                    a, b = a + 20, b + 20
                patch = src[b - 20 : b + 21, a - 20 : a + 21]
                c.append(float(np.median(patch[core])))
                if len(g) < 40:
                    g.append(float(np.median(patch[ring])))
    found = {p: onset(*t) for p, t in traces.items()}
    return {
        a: None if found.get(points.get(a)) is None else anchor + found[points[a]]
        for a in ARMS
    }


def run(roster, models, output):
    source = models / "blind-predictions.json"
    if digest(source) != json.loads((models / "freeze.json").read_text())[source.name]:
        raise ValueError("Predictions changed")
    predictions = json.loads(source.read_text())
    results = {}
    for row in json.loads(roster.read_text()):
        if set(row) != {"sequence", "view", "date", "path"}:
            raise ValueError("Blind replay roster only")
        view = row["view"]
        key = f"{view}-{row['sequence']:03d}"
        if key in results:
            raise ValueError("Repeated clip")
        results[key] = times(
            frames(Path(row["path"]), view), predictions[key], ANCHOR[view]
        )
        if len(results) % 10 == 0:
            print("Processed", len(results), flush=True)
    with output.open("x") as f:
        json.dump(results, f)


def freeze(study):
    names = (
        "models/blind-predictions.json",
        "models/freeze.json",
        "models/inputs.json",
        "RUN.md",
        "inventory.jsonl",
        "blind.json",
        "departure/timed.json",
        "departure/sensitivity.json",
        "departure/sensitivity-roster.json",
    )
    hashes = {name: digest(study / name) for name in names}
    with (study / "departure/lock.json").open("x") as f:
        json.dump(hashes, f, indent=2)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("roster", "models", "output"):
        parser.add_argument(name, type=Path)
    parser.add_argument("--freeze-study", type=Path)
    args = parser.parse_args()
    if args.freeze_study is not None:
        root = args.freeze_study.resolve()
        if (
            args.output.resolve() != root / "departure/timed.json"
            or args.models.resolve() != root / "models"
            or args.roster.resolve() != root / "blind.json"
        ):
            parser.error("All inputs and output must match the study to freeze")
    run(args.roster, args.models, args.output)
    if args.freeze_study is not None:
        freeze(args.freeze_study)

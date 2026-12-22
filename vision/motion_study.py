"""Score matched simulated pre-impact and spin bursts on unique held-out deliveries."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np
import torch

from vision.clubnet import ClubNet
from vision.motion_data import MODES, POSES, RATES, checked_bursts
from vision.spinnet import SpinNet

CLUB_KEYS = ("images", "times", "ball", "origin", "pose", "rate")
SPIN_KEYS = ("images", "times", "track", "angles", "pose", "rate", "scale")


def metrics(rows, baseline, limit):
    y = np.array([r["goal"] for r in rows])
    ok = np.array([r["prediction"] is not None for r in rows])
    delta = (
        abs(
            y[ok]
            - np.array([r["prediction"] for r in rows if r["prediction"] is not None])
        )
        if ok.any()
        else np.empty((0, y.shape[1]))
    )
    return dict(
        attempts=len(rows),
        reads=int(ok.sum()),
        passed=int(np.all(delta[:, : len(limit)] <= limit, axis=1).sum()),
        baseline_passed=int(
            np.all(abs(y - baseline)[:, : len(limit)] <= limit, axis=1).sum()
        ),
        baseline_mae=abs(y - baseline).mean(0).round(2).tolist(),
        mae=delta.mean(0).round(2).tolist() if len(delta) else None,
        median=np.median(delta, 0).round(2).tolist() if len(delta) else None,
        p90=np.percentile(delta, 90, 0).round(2).tolist() if len(delta) else None,
    )


def evaluate(folder, model, club):
    results = []
    for path in checked_bursts(folder, "club" if club else "spin", training=False):
        with np.load(path) as d:
            args = [d[k] for k in (CLUB_KEYS if club else SPIN_KEYS)]
            row = dict(
                name=path.stem,
                seed=int(d["seed"]),
                indoor=bool(d["indoor"]),
                pose=d["pose"].tolist(),
                rate=int(d["rate"]),
                us=round(float(d["shutter"]) * 1e6),
                goal=d["goal"].tolist(),
            )
            if club:
                pred, centers = model.predict(*args)
                row.update(centers=centers)
            else:
                pred, score, raw = model.predict(*args)
                row.update(
                    score=score,
                    raw=raw.tolist() if raw is not None else None,
                    scale=int(d["scale"]),
                    mode=MODES[int(d["mode"]) - 1],
                )
                if score < 0.7:
                    pred = None
            row["prediction"] = pred.tolist() if pred is not None else None
            results.append(row)
    if not results:
        raise ValueError("No evaluation bursts")
    return results


def report(rows, model, club):
    out = {}

    def group(name, subset):
        if not subset:
            return
        result = metrics(subset, model.baseline, [3] if club else [300, 5])
        if not club:
            result["raw_passed"] = int(
                sum(
                    r["raw"] is not None
                    and np.all(abs(np.array(r["raw"]) - r["goal"]) <= [300, 5])
                    for r in subset
                )
            )
        out[name] = result
        print(
            name,
            result["passed"],
            result["reads"],
            result["attempts"],
            result["mae"],
            result.get("raw_passed", ""),
        )

    group("all", rows)
    primary = [r for r in rows if r["pose"] == list(POSES[2]) and r["us"] == 200]
    for rate in RATES:
        matched = [r for r in primary if r["rate"] == rate]
        if club:
            group(str(rate), matched)
        else:
            for scale in (2, 4):
                for mode in MODES:
                    group(
                        f"{rate}/{540 * scale}/{mode}",
                        [
                            r
                            for r in matched
                            if r["mode"] == mode and r["scale"] == scale
                        ],
                    )
    standard = [
        r
        for r in rows
        if r["rate"] == 240 and (club or (r["mode"] == "dots" and r["scale"] == 2))
    ]
    for pose in POSES:
        for us in (200, 800):
            group(
                "/".join(map(str, (*pose, us))),
                [r for r in standard if r["pose"] == list(pose) and r["us"] == us],
            )
    for indoor in [True, False]:
        group(
            "indoor" if indoor else "outdoor",
            [
                r
                for r in standard
                if r["indoor"] == indoor
                and r["pose"] == list(POSES[2])
                and r["us"] == 200
            ],
        )
    return out


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("weights", type=Path)
    p.add_argument("output", type=Path)
    a = p.parse_args()
    torch.set_num_threads(1)
    results = {}
    for name, model in [
        ("club", ClubNet(a.weights / "club.pt")),
        ("spin", SpinNet(a.weights / "spin.pt")),
    ]:
        rows = evaluate(a.folder, model, name == "club")
        results[name] = report(rows, model, name == "club")
        (a.weights / f"{a.folder.name}-{name}.json").write_text(
            json.dumps(rows, allow_nan=False)
        )
    a.output.write_text(json.dumps(results, indent=2, allow_nan=False) + "\n")

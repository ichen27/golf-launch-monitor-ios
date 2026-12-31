"""Compare closer landscape mounts with the same strikes, optics and shutter timing."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import math
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

import numpy as np

from vision.impact_views import VIEWS, render, setup, trial
from vision.portrait_benchmark import paired_interval
from vision.view_score import errors, mae


def mount(back, across):
    return math.hypot(back, across), math.degrees(math.atan2(across, back)), 0.89


NEAR = mount(1.45, 0.70)
MOUNTS = {
    "range": VIEWS["range"],
    "mild": mount(1.65, 0.60),
    "close": (NEAR[0], 18, 0.89),
    "across": NEAR,
    "trail": (NEAR[0], 12, 0.89),
    "guide": VIEWS["guide"],
}
TRIALS = range(104, 130)
READINGS = Path(__file__).resolve().parents[1] / "examples/impact-views/horizontal.json"


def detail(swing, seed, placement, exposure):
    """Image scale at impact, plus projected head travel over one prior exposure."""
    cam, _ = setup(placement, swing, np.random.default_rng(seed + 900))
    face = swing.contact
    normal, toe, _ = swing.basis.T
    ends = cam.project([face - 0.005 * toe, face + 0.005 * toe])
    heads = cam.project([swing.head(-exposure)[0], swing.center])
    return (
        cam.project(swing.origin)[2],
        np.linalg.norm(ends[1, :2] - ends[0, :2]),
        np.linalg.norm(heads[1, :2] - heads[0, :2]),
        (cam.eye - face) @ normal > 0,
    )


def compact(result):
    fields = {
        "launch": ("mph", "elevation", "direction"),
        "spin": ("rpm", "axisDegrees", "source"),
    }
    row = {
        key: {
            k: round(v, 6) if isinstance(v, float) else v
            for k, v in result[key].items()
            if k in names
        }
        for key, names in fields.items()
        if key in result
    }

    if "launch" in row:
        if "club" in result:
            row["club_status"] = "delivery"
        elif result.get("clubError") in (
            "Club model unavailable.",
            "Experimental club model unavailable.",
        ):
            # Frozen ClubLab.estimate checks the model only after features succeeds.
            row["club_status"] = "model_unavailable"
        elif result.get("clubError", "").startswith("No clear clubhead path."):
            row["club_status"] = "no_path"
        else:
            raise ValueError(f"Unknown club status: {result.get('clubError')}")
    return row


def replay(binary):
    import cv2

    from vision.scene import Renderer

    cv2.setNumThreads(1)
    renderer = Renderer(1920, 1080, detailed=True)
    with subprocess.Popen(
        [binary.resolve()], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True
    ) as proc:
        for i in TRIALS:
            views = {}
            truth = None
            for name, mount in MOUNTS.items():
                with TemporaryDirectory() as folder:
                    path = Path(folder) / "clip"
                    spec = render(renderer, path, i, mount)
                    if truth is not None and truth != spec:
                        raise ValueError("Unpaired swings or exposures")
                    truth = spec
                    proc.stdin.write(str(path) + "\n")
                    proc.stdin.flush()
                    views[name] = compact(json.loads(proc.stdout.readline()))
            yield dict(trial=i, exposure=truth["exposure"], views=views)
        proc.stdin.close()
        if proc.wait():
            raise RuntimeError("Native replay failed")


def score(rows):
    if [r["trial"] for r in rows] != list(TRIALS) or any(
        set(r["views"]) != set(MOUNTS) for r in rows
    ):
        raise ValueError("Expected every trial in order at all six mounts")
    cases = [(r, *trial(r["trial"])) for r in rows]
    strikes = [(r, s, t) for r, s, t in cases if not t["miss"]]
    whiffs = [r for r, _, t in cases if t["miss"]]
    dim = np.array([r["exposure"] > 0.001 for r, _, _ in strikes])
    by_view = {
        name: np.stack([errors(t, r["views"][name]) for r, _, t in strikes])
        for name in MOUNTS
    }
    passed = {
        name: (e[:, :3] <= [3, 1.5, 1.5]).all(axis=1) for name, e in by_view.items()
    }
    statuses = {
        name: np.array([r["views"][name].get("club_status", "") for r, _, _ in strikes])
        for name in MOUNTS
    }
    tracked = {
        name: np.isin(status, ["delivery", "model_unavailable"])
        for name, status in statuses.items()
    }
    joint = {name: tracked[name] & passed[name] for name in MOUNTS}
    base = by_view["range"]
    summary = {}
    for name, e in by_view.items():
        ball, span, travel, front = np.array(
            [detail(s, t["seed"], MOUNTS[name], r["exposure"]) for r, s, t in strikes]
        ).T
        gained = int(sum(joint[name] & ~joint["range"]))
        lost = int(sum(~joint[name] & joint["range"]))
        shared = np.isfinite(e) & np.isfinite(base)
        fields = [8, 9]  # spin rate and wrapped axis
        summary[name] = dict(
            strikes=len(strikes),
            ball_px=round(float(np.median(ball)), 2),
            toe_10mm_px=round(float(np.median(span)), 2),
            travel_px=[round(float(np.median(travel[m])), 2) for m in (~dim, dim)],
            front=int(sum(front)),
            launches=int(np.isfinite(e[:, 0]).sum()),
            passes=int(sum(passed[name])),
            paths=int(sum(tracked[name])),
            paths_bright=int(sum(tracked[name] & ~dim)),
            model_unavailable=int(sum(statuses[name] == "model_unavailable")),
            both=int(sum(joint[name])),
            gained=gained,
            lost=lost,
            paired_interval=paired_interval(gained, lost, len(e)),
            shared_n=shared[:, fields].sum(axis=0).tolist(),
            range_mae=mae(np.where(shared, base, np.nan)[:, fields]),
            view_mae=mae(np.where(shared, e, np.nan)[:, fields]),
            spin=int(np.isfinite(e[:, 8]).sum()),
            optical=sum(
                r["views"][name].get("spin", {}).get("source") == "optical"
                for r, _, _ in strikes
            ),
            whiffs=len(whiffs),
            false_launch=sum("launch" in r["views"][name] for r in whiffs),
        )
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("rows", nargs="?", type=Path, default=READINGS)
    parser.add_argument(
        "--render", type=Path, help="Native replay binary. Supply a new rows path."
    )
    args = parser.parse_args()
    if args.render:
        with args.rows.open("x") as f:
            f.write(
                "[\n" + ",\n".join(json.dumps(r) for r in replay(args.render)) + "\n]\n"
            )
    print(json.dumps(score(json.loads(args.rows.read_text())), indent=2))


if __name__ == "__main__":
    main()

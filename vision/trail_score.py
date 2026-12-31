"""Score the frozen close model, including misses and matched launch controls."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
from pathlib import Path

import numpy as np

from vision.trail_fit import check, inputs, load, predict


def mean(errors):
    return round(float(np.mean(errors)), 3) if errors else None


def panel(rows, model):
    attempts = [r for r in rows if not r["ref"]["miss"]]
    whiffs = [r for r in rows if r["ref"]["miss"]]
    scores = dict(
        attempts=len(attempts),
        whiffs=len(whiffs),
        false_launches=sum("speed_mps" in r["pred"] for r in whiffs),
    )
    names = [
        "club_mph",
        "path_deg",
        "face_deg",
        "lateral_mm",
        "height_mm",
        "loft_deg",
        "spin_rpm",
        "axis_deg",
        "ball_mph",
        "elevation_deg",
        "azimuth_deg",
    ]
    results = [[] for _ in names]
    launch_contact_errors = {"lateral_mm": [], "height_mm": []}
    launch_pass = joint = spin = both = center = same_center = 0
    launch_only_contact = paired_spin = launch_only_spin = 0
    for row in attempts:
        r, p = row["ref"], row["pred"]
        y = np.array(
            [r[k] for k in ("speed", "path", "face", "side", "height", "loft")]
            + r["shot"][3:]
            + r["shot"][:3]
        )
        is_center = bool((abs(y[3:5]) <= 5).all())
        center += is_center
        if "speed_mps" not in p:
            if any(k in p for k in ("launch", "trail", "club_mps", *names[1:8])):
                raise ValueError("Close output without a ball launch")
            continue
        family = model["driver" if r["club"] == "Driver" else "iron"]
        prior = predict(family["simple"], inputs(p["launch"]))
        base = np.r_[prior, p["launch"][0] / 0.44704, p["launch"][1:]]
        actual = np.array(
            [p.get("club_mps", np.nan) / 0.44704]
            + [p.get(k, np.nan) for k in names[1:8]]
            + [p["speed_mps"] / 0.44704, p["elevation_deg"], p["azimuth_deg"]]
        )
        if "trail" in p:
            if not np.allclose(p["trail"][:3], p["launch"]):
                raise ValueError("Motion and control must share a launch")
            motion = predict(family["motion"], inputs(p["trail"]))
            expected = np.where(family["use"], motion, prior)
            valid = np.isfinite(actual[:8])
            if np.any(valid[3:5] & ~np.asarray(family["use"][3:5])):
                raise ValueError("Contact must not fall back to launch alone")
            if not np.allclose(expected[valid], actual[:8][valid], atol=1e-5):
                raise ValueError("Swift prediction disagrees with export")
        elif np.isfinite(actual[:8]).any():
            raise ValueError("Unsupported delivery or spin reading")
        if not np.allclose(base[8:] * [family["speedScale"], 1, 1], actual[8:]):
            raise ValueError("Wrong speed correction or launch angles")
        e = abs(actual - y)
        eb = abs(base - y)
        for v in (e, eb):
            v[7] = abs((v[7] + 180) % 360 - 180)
        # Keep the original center-strike control alongside the frozen
        # launch-only prediction on exactly the rows with each reading.
        for i, arr in enumerate(results):
            if np.isfinite(e[i]):
                control = eb[i]
                if names[i] in launch_contact_errors:
                    launch_contact_errors[names[i]].append(float(eb[i]))
                    control = abs(y[i])
                arr.append((float(e[i]), float(control)))
        a = bool((e[8:] <= [3, 1.5, 1.5]).all())
        c = bool((e[3:5] <= 5).all())
        if np.isfinite(e[3:5]).all():
            both += 1
            same_center += is_center
            launch_only_contact += bool((eb[3:5] <= 5).all())
        if np.isfinite(e[6:8]).all():
            paired_spin += 1
            launch_only_spin += bool((eb[6:8] <= [300, 5]).all())
        launch_pass += a
        joint += c
        spin += bool((e[6:8] <= [300, 5]).all())
    scores.update(
        launch_pass=launch_pass,
        paired_contact=both,
        contact_pass=joint,
        launch_only_contact_pass=launch_only_contact,
        center_matched=same_center,
        center_all=center,
        paired_spin=paired_spin,
        spin_pass=spin,
        launch_only_spin_pass=launch_only_spin,
    )
    scores["error"] = {
        k: dict(
            reads=len(arr),
            mae=mean([a for a, _ in arr]),
            control_mae=mean([b for _, b in arr]),
        )
        for k, arr in zip(names, results)
    }
    for key, errors in launch_contact_errors.items():
        scores["error"][key]["launch_only_mae"] = mean(errors)
    return scores


def summary(rows, model):
    check(rows, "test")
    return {
        k: panel([r for r in rows if k == "all" or r["ref"]["club"] == k], model)
        for k in ("all", "Driver", "7i")
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("test", type=Path)
    parser.add_argument("model", type=Path)
    args = parser.parse_args()
    print(
        json.dumps(
            summary(load(args.test), json.loads(args.model.read_text())),
            indent=2,
            allow_nan=False,
        )
    )


if __name__ == "__main__":
    main()

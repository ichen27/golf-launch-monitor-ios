"""Deprecated archive. Score two frozen Strike systems on identical high front-side renders."""

import argparse
import json
from pathlib import Path

import numpy as np

from vision.strike_benchmark import BASE, LAUNCH, LIMITS, PANELS, scores


def load(path):
    rows = {}
    split = None
    for line in path.read_text().splitlines():
        row = json.loads(line)
        ref = row["ref"]
        seed = ref["seed"]
        if split is None:
            split = row["split"]
        if split not in ("confirm", "approach", "replication"):
            raise ValueError("Expected a frozen confirmation split")
        first = BASE[split] + PANELS.index(ref["panel"]) * 10000
        if row["split"] != split or not first <= seed < first + 10000 or seed in rows:
            raise ValueError("Expected unique confirmation seeds")
        rows[seed] = row
    return rows


def passed(row):
    p, ref = row["pred"], row["ref"]
    return all(
        k in p and abs(p[k] - ref[k]) <= bound
        for k, bound in zip(LAUNCH, LIMITS, strict=True)
    )


def interval(delta):
    rng = np.random.default_rng(1216)
    sampled = rng.choice(delta, (5000, len(delta)), replace=True).mean(1)
    return [round(float(v), 3) for v in np.quantile(sampled, (0.025, 0.975))]


def error(row, column, reference):
    delta = row["pred"][column] - row["ref"][reference]
    if reference == "axis_deg":
        delta = (delta + 180) % 360 - 180
    return abs(delta)


def overview(rows):
    def metric(key, reference):
        values = [
            error(r, key, reference)
            for r in rows
            if key in r["pred"] and reference in r["ref"]
        ]
        if not values:
            return dict(n=0)
        return dict(
            n=len(values),
            mae=round(float(np.mean(values)), 3),
            p90=round(float(np.percentile(values, 90)), 3),
        )

    optical = [r for r in rows if "optical_rpm" in r["pred"]]
    identified = [r for r in rows if "woodProbability" in r["pred"]]
    return dict(
        attempts=len(rows),
        passes=sum(map(passed, rows)),
        speed=metric("speed_mps", "speed_mps"),
        axis=metric("axis_deg", "axis_deg"),
        rpm=metric("spin_rpm", "spin_rpm"),
        carry=metric("carry_yd", "carry_yd"),
        optical=len(optical),
        optical_accurate=sum(
            error(r, "optical_rpm", "spin_rpm") <= 250
            and error(r, "optical_axis", "axis_deg") <= 6
            for r in optical
        ),
        unmarked_optical=sum(not r["ref"]["marked"] for r in optical),
        # The default UX has the marks switch off. Record the independent
        # calculation for every eligible shot even when the audit found dots.
        calculated_rpm=metric("calculated_rpm", "spin_rpm"),
        calculated_axis=metric("calculated_axis", "axis_deg"),
        neural_spin=sum(
            r["pred"].get("calculated_source", "").startswith("Neural") for r in rows
        ),
        refined_ball_tracks=sum(r["pred"].get("ballRefinements", 0) > 0 for r in rows),
        family_reads=len(identified),
        family_correct=sum(
            (r["pred"]["woodProbability"] > 0.5) == (r["ref"]["club"] == "driver")
            for r in identified
        ),
    )


def paired_carry(prior, candidate, keys):
    common = [
        k
        for k in keys
        if "carry_yd" in prior[k]["ref"]
        and "carry_yd" in prior[k]["pred"]
        and "carry_yd" in candidate[k]["pred"]
    ]
    if not common:
        return {"n": 0}
    old, new = [
        np.array([error(system[k], "carry_yd", "carry_yd") for k in common])
        for system in (prior, candidate)
    ]
    return dict(
        n=len(common),
        prior=round(float(old.mean()), 3),
        candidate=round(float(new.mean()), 3),
        interval95=interval(new - old),
    )


def compare(prior, candidate):
    if prior.keys() != candidate.keys() or not prior:
        raise ValueError("Unpaired attempts")
    for key, a in prior.items():
        b = candidate[key]
        if a.get("optical", True) != b.get("optical", True) or any(
            a[k] != b[k] for k in ("ref", "shutter", "tilt")
        ):
            raise ValueError("Different trial inputs")
    # scores adds simulated landing labels only after both runs are complete.
    result = dict(
        prior=scores(list(prior.values())), candidate=scores(list(candidate.values()))
    )
    for panel in PANELS:
        keys = [k for k in sorted(prior) if prior[k]["ref"]["panel"] == panel]
        if not keys:
            raise ValueError("Missing panel")
        if panel == "whiff":
            continue
        before = [prior[k] for k in keys]
        after = [candidate[k] for k in keys]
        delta = np.array(
            [int(passed(candidate[k])) - int(passed(prior[k])) for k in keys]
        )
        paired = {}
        for column in [
            *LAUNCH,
            "club_mps",
            "path_deg",
            "face_deg",
            "lateral_mm",
            "spin_rpm",
            "axis_deg",
            "carry_yd",
            "side_yd",
        ]:
            common = [
                k
                for k in keys
                if column in prior[k]["pred"]
                and column in candidate[k]["pred"]
                and column in prior[k]["ref"]
            ]
            if not common:
                continue
            change = np.array(
                [
                    error(candidate[k], column, column)
                    - error(prior[k], column, column)
                    for k in common
                ]
            )
            paired[column] = dict(
                n=len(common),
                mae_delta=round(float(change.mean()), 4),
                interval95=interval(change),
            )
        result[panel] = dict(
            gained=int((delta == 1).sum()),
            lost=int((delta == -1).sum()),
            pass_change_pp=round(100 * float(delta.mean()), 3),
            interval95_pp=interval(100 * delta),
            paired=paired,
            groups={
                group: {
                    "paired_carry_yd": paired_carry(
                        prior, candidate, [k for k in keys if take(prior[k]["ref"])]
                    ),
                    **{
                        name: overview([r for r in rows if take(r["ref"])])
                        for name, rows in [("prior", before), ("candidate", after)]
                    },
                }
                for group, take in [
                    ("all", lambda r: True),
                    ("driver", lambda r: r["club"] == "driver"),
                    ("irons_wedges", lambda r: r["club"] != "driver"),
                    ("marked", lambda r: r["marked"]),
                    ("unmarked", lambda r: not r["marked"]),
                    ("dim", lambda r: r["dim"]),
                    ("bright", lambda r: not r["dim"]),
                ]
            },
        )
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("prior", type=Path)
    parser.add_argument("candidate", type=Path)
    args = parser.parse_args()
    print(
        json.dumps(
            compare(load(args.prior), load(args.candidate)), indent=2, allow_nan=False
        )
    )

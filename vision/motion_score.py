"""Compare saved predictions with a separate reference key. Include every attempt."""

import argparse
import json
from pathlib import Path

import numpy as np


def summarize(rows):
    active = [r for r in rows if not r["idle"]]

    if not active:
        raise ValueError("At least one strike is required for scoring")

    def errors(key, limit):
        truth = np.array([r["goal"][key] for r in active])
        ok = np.array([r[key] is not None for r in active])
        pred = np.array(
            [
                r[key] if r[key] is not None else [np.nan] * truth.shape[1]
                for r in active
            ]
        )
        delta = abs(pred - truth)
        good = np.all(delta[:, : len(limit)] <= limit, axis=1)
        return good, dict(
            reads=int(ok.sum()),
            passed=int(good.sum()),
            mae=delta[ok].mean(0).round(2).tolist() if ok.any() else None,
            p90=np.percentile(delta[ok], 90, axis=0).round(2).tolist()
            if ok.any()
            else None,
            worst=delta[ok].max(0).round(2).tolist() if ok.any() else None,
        )

    speed, club = errors("club", [3])
    spin_ok, spin = errors("spin", [300, 5])
    _, first = errors("first", [300, 5])
    _, pooled = errors("pooled", [300, 5])
    return dict(
        pooled=pooled,
        strikes=len(active),
        idle=len(rows) - len(active),
        false_triggers=sum(
            r["idle"] and (r["club"] is not None or r["spin"] is not None) for r in rows
        ),
        club=club,
        first_window=first,
        spin=spin,
        all_passed=int((speed & spin_ok).sum()),
    )


def score(key, pred):
    if set(key) != set(pred):
        raise ValueError("Every attempt needs one result, including misses")
    rows = []
    for name, y in key.items():
        r = pred[name]
        if not y["idle"] and r.get("last", -1) + 0.285 >= y["impact"]:
            raise ValueError("Club window could include contact")
        first = r.get("first")
        rows.append(
            dict(
                name=name,
                view=name.split("-", 1)[1],
                indoor=y["indoor"],
                idle=y["idle"],
                club=r["club"],
                spin=r["spin"],
                first=first,
                pooled=r.get("pooled"),
                goal=dict(
                    club=y["club"], spin=y["spin"], first=y["spin"], pooled=y["spin"]
                ),
            )
        )
    summary = {}
    for view in sorted({r["view"] for r in rows}):
        group = [r for r in rows if r["view"] == view]
        summary[view] = summarize(group)
        for indoor in [False, True]:
            part = [r for r in group if r["indoor"] == indoor]
            if any(not r["idle"] for r in part):
                summary[view + ("/indoor" if indoor else "/outdoor")] = summarize(part)
    return summary


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("labels", type=Path)
    p.add_argument("predictions", type=Path)
    p.add_argument("report", type=Path)
    a = p.parse_args()
    result = score(
        json.loads(a.labels.read_text()), json.loads(a.predictions.read_text())
    )
    a.report.write_text(json.dumps(result, indent=2, allow_nan=False) + "\n")
    for k, r in result.items():
        print(
            k,
            r["strikes"],
            r["club"]["passed"],
            r["first_window"]["passed"],
            r["spin"]["passed"],
            r["spin"]["reads"],
            r["all_passed"],
            r["spin"]["worst"],
        )

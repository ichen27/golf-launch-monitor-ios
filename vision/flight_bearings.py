"""Separate diagnostic using reviewed side-view centres instead of a detector.

Use the saved geometry and timestamps, with no diameter or measured launch
inputs. These centres are reviewed candidates, not independent pixel truth.
"""

import argparse
import csv
import json
from pathlib import Path

import numpy as np

from .flight_field import METRICS, TIMEBASE, angles, errors, paired
from .flight_study import digest, geometry, write


def requests(data, centers):
    rows = {r["id"]: r for r in data if r["view"] in ("lead", "trail") and "input" in r}
    result = {i: dict(row["input"], observations=[]) for i, row in rows.items()}
    seen = set()
    for c in centers:
        ident = int(c["sim_index"])
        frame = int(c["after_marker_frames"])
        xy = [float(c["x_960"]), float(c["y_540"])]
        if (
            ident not in rows
            or rows[ident]["view"] != c["angle"].lower()
            or not 1 <= frame <= 16
            or (ident, frame) in seen
            or not np.isfinite(xy).all()
        ):
            raise ValueError("Unknown, repeated or malformed centre")
        seen.add((ident, frame))
        t = rows[ident]["pts"][frame + 2] / TIMEBASE
        result[ident]["observations"].append([t, *xy, 0, 1])
    for request in result.values():
        request["observations"].sort()
    return result


def run(panel, centers, binary, matches, out):
    inputs = panel / "predictions.json"
    receipt = json.loads((panel / "freeze.json").read_bytes())
    if digest(binary) != receipt["bridge"] or digest(inputs) != receipt["predictions"]:
        raise ValueError("Changed solver or replay")
    data = json.loads(inputs.read_bytes())
    with centers.open() as stream:
        jobs = requests(data, csv.DictReader(stream))
    results = geometry(binary, list(jobs.values()))
    out.mkdir()
    write(out / "predictions.json", results)
    with matches.open() as stream:
        refs = {r["id"]: ref for r, ref in paired(data, list(csv.DictReader(stream)))}
    report = {}
    for view in ("trail", "lead"):
        rows = []
        for i, fit in zip(jobs, results, strict=True):
            row = refs[i]
            if row["camera"].lower() != view:
                continue
            r = dict(result=fit["result"])
            if r["result"] == "resolved":
                truth = [float(row[k]) for k in METRICS]
                delta = angles(fit["velocity"]) - truth
                delta[2] = (delta[2] + 180) % 360 - 180
                r["error"] = delta.tolist()
            rows.append(r)
        report[view] = dict(
            attempts=len(rows),
            resolved=sum(r["result"] == "resolved" for r in rows),
            tentative=sum(r["result"] == "tentative" for r in rows),
            errors=errors([r for r in rows if "error" in r], "error"),
        )
    write(
        out / "diagnostic.json",
        dict(
            panel=report,
            centers=digest(centers),
            matches=digest(matches),
            bridge=digest(binary),
            source=digest(inputs),
            predictions=digest(out / "predictions.json"),
        ),
    )
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("panel", "centers", "binary", "matches", "out"):
        parser.add_argument(key, type=Path)
    print(json.dumps(run(**vars(parser.parse_args())), indent=2))

"""Deprecated archive. Score all matched camera attempts, keeping labels outside the native runners."""

import argparse
import csv
import json
import math
from pathlib import Path

import numpy as np

VIEWS = ("Behind", "Trail", "Lead")
FIELDS = (
    "mph",
    "elevation_deg",
    "direction_deg",
    "club_mph",
    "loft_deg",
    "path_deg",
    "face_deg",
    "attack_deg",
    "toe_mm",
    "height_mm",
    "spin_rpm",
    "axis_deg",
)
LIMITS = (3, 1.5, 1.5)


def values(view, r):
    if view == "Behind":
        return r.get("values") or [None] * 12
    if view == "Trail":
        ball = r.get("launch") or {}
        club = r.get("club") or {}
        spin = r.get("spin") or {}
        return [
            ball.get("mph"),
            ball.get("elevation"),
            ball.get("direction"),
            club.get("speed"),
            None,
            club.get("path"),
            None,
            club.get("attack"),
            None,
            None,
            spin.get("rpm"),
            spin.get("axisDegrees"),
        ]
    if view != "Lead":
        raise ValueError("Unknown camera")

    def mph(key):
        return r[key] / 0.44704 if key in r else None

    # A leading edge is a projection with a different origin from the face center.
    return [
        mph("speed_mps"),
        r.get("elevation_deg"),
        r.get("azimuth_deg"),
        mph("club_mps"),
        None,
        r.get("path_deg"),
        None,
        None,
        None,
        None,
        r.get("spin_rpm"),
        r.get("axis_deg"),
    ]


def classify(ref, v):
    read = all(x is not None and math.isfinite(x) for x in v[:3])
    if ref is None:
        return "false launch" if read else "quiet"
    if not read:
        return "no read"
    return (
        "pass"
        if all(abs(a - b) <= lim for a, b, lim in zip(ref, v, LIMITS))
        else "outside"
    )


def delta(key, a, b):
    if a is None or b is None:
        return None
    if not math.isfinite(a) or not math.isfinite(b):
        raise ValueError("Invalid measurement")
    return (a - b + 180) % 360 - 180 if key == "axis_deg" else a - b


def read(path):
    return json.loads(path.read_bytes())


def rows(render, results):
    roster = read(render / "roster.json")
    if (
        len(roster) != 550
        or len({r["id"] for r in roster}) != 550
        or sum(r["group"] == "control" for r in roster) != 50
    ):
        raise ValueError("Incomplete or duplicate roster")
    for i, case in enumerate(roster):
        key = f"{i:03d}"
        t = read(render / "data" / key / "truth.json")
        if t["trial"]["key"] != case["id"] or t["trial"]["family"] != case["family"]:
            raise ValueError("Mismatched event")
        spec = t["spec"]
        ref = (
            None
            if spec["miss"]
            else spec["shot"][:3]
            + [
                spec[k]
                for k in ("speed", "loft", "path", "face", "attack", "side", "height")
            ]
            + spec["shot"][3:]
        )
        if (ref is None) != (case["group"] == "control") or (
            ref and ref[:3] != case["reference"]
        ):
            raise ValueError("Invalid reference")
        for view in VIEWS:
            r = read(results / f"{key}-{view}.json")
            v = values(view, r)
            if len(v) != len(FIELDS):
                raise ValueError("Invalid reading")
            row = dict(
                case=i,
                family=case["family"],
                view=view,
                club=case["club"],
                shape=case["kind"],
                scene=case["environment"],
                exposure_ms=case["exposure_ms"],
                scan_ms=t["trial"]["scan"] * 1000,
                status=classify(ref, v),
            )
            row["points"] = (
                r.get("positions")
                if view == "Lead"
                else len(r["track"])
                if "track" in r
                else None
            )
            row["reason"] = ""
            if row["status"] == "no read":
                row["reason"] = "no saved launch"
                if view == "Lead":
                    n = r.get("positions")
                    row["reason"] = (
                        "no burst"
                        if n is None
                        else "rest only"
                        if n == 0
                        else "short track"
                        if n < 4
                        else "fit rejected"
                    )
            row["club_error"] = r.get("clubError")
            row["projected_face_deg"] = r.get("face_deg")
            row["edge_mm"] = r.get("lateral_mm")
            for k, a, b in zip(FIELDS, v, ref or [None] * len(v), strict=True):
                row[k] = a
                row["ref_" + k] = b
                row["error_" + k] = delta(k, a, b)
            yield row


def summary(rows):
    stats = {}
    for view in VIEWS:
        group = [r for r in rows if r["view"] == view]
        counts = {
            s: sum(r["status"] == s for r in group)
            for s in ("pass", "outside", "no read", "quiet", "false launch")
        }
        stats[view] = dict(counts=counts)
        for k in FIELDS:
            x = np.asarray(
                [r["error_" + k] for r in group if r["error_" + k] is not None]
            )
            stats[view][k] = (
                dict(
                    n=len(x),
                    bias=float(x.mean()),
                    mae=float(abs(x).mean()),
                    p95=float(np.percentile(abs(x), 95)),
                )
                if len(x)
                else dict(n=0)
            )
    return stats


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("render", "results", "report"):
        p.add_argument(name, type=Path)
    a = p.parse_args()
    data = list(rows(a.render, a.results))
    a.report.mkdir(parents=True, exist_ok=True)
    with (a.report / "attempts.csv").open("x", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(data[0]))
        writer.writeheader()
        writer.writerows(data)
    (a.report / "metrics.json").write_text(
        json.dumps(summary(data), allow_nan=False, indent=2) + "\n"
    )


if __name__ == "__main__":
    main()

"""Join a prelogged attempt roster to local iPhone records. Never infer pairings."""

import argparse
import csv
import json
import math
from collections import defaultdict
from pathlib import Path

import numpy as np

LIMITS = {
    "mph": 2,
    "elevation": 1,
    "direction": 1,
    "optical_rpm": 300,
    "regulation_carry_yd": 5,
    "foam_transfer_yd": 10,
}
COLUMNS = "attempt split player venue environment ball outcome capture monitor mph elevation direction measured_rpm landing_yd matched_delivery surface roll_yd".split()


def number(value, lo, hi):
    if value in ("", None):
        return None
    result = float(value)
    if not math.isfinite(result) or not lo <= result <= hi:
        raise ValueError("Invalid measurement")
    return result


def join(roster, records):
    if not roster:
        raise ValueError("Empty attempt log")
    seen = defaultdict(set)
    partitions = defaultdict(set)
    joined = []
    for row in roster:
        if (
            set(row) != set(COLUMNS)
            or any(v is None or v != v.strip() for v in row.values())
            or any(not row[k] for k in COLUMNS[:7])
        ):
            raise ValueError("Check attempt columns and required fields")
        for k in ("attempt", "capture", "monitor", "matched_delivery"):
            if row[k] and row[k] in seen[k]:
                raise ValueError(f"Duplicate {k}")
            seen[k].add(row[k])
        for k, allowed in dict(
            split=("development", "holdout"),
            environment=("indoor", "outdoor"),
            ball=("foam", "regulation"),
            outcome=("strike", "control"),
        ).items():
            if row[k] not in allowed:
                raise ValueError(f"Invalid {k}")
        for k in ("player", "venue"):
            partitions[(k, row[k])].add(row["split"])
        key = row["capture"]
        if key and key not in records:
            raise ValueError("Missing shot export")
        saved = records[key] if key else None
        if saved:
            if (
                saved["capture"]["demo"]
                or saved.get("game", {}).get("source", "capture") != "capture"
            ):
                raise ValueError("No replay or virtual shots")
            if bool(saved["calibration"].get("foam")) != (row["ball"] == "foam"):
                raise ValueError("Wrong ball profile")
            paired = saved.get("reference", {}).get("monitorID", "")
            if paired and paired != row["monitor"]:
                raise ValueError("Conflicting monitor reference")
        a = (saved or {}).get("analysis") or {}
        hit = a.get("launch")
        spin = a.get("spin") or {}
        refs = {
            k: number(row[k], lo, hi)
            for k, lo, hi in [
                ("mph", 0, 230),
                ("elevation", -30, 90),
                ("direction", -90, 90),
                ("measured_rpm", 0, 20000),
            ]
        }
        if any(v is not None for v in refs.values()) and not row["monitor"]:
            raise ValueError("Missing reference ID")
        if row["outcome"] == "control" and any(row[k] for k in COLUMNS[8:]):
            raise ValueError("Controls must have no reference strike")
        errors = {}
        for k in ("mph", "elevation", "direction"):
            if hit and refs[k] is not None:
                errors[k] = number(hit[k], -360, 360) - refs[k]
        if hit and spin.get("source") == "optical" and refs["measured_rpm"] is not None:
            errors["optical_rpm"] = number(spin["rpm"], 0, 20000) - refs["measured_rpm"]
        foam = row["ball"] == "foam"
        landing = number(row["landing_yd"], 0, 600)
        if bool(row["matched_delivery"]) != (foam and landing is not None):
            raise ValueError(
                "Foam transfer needs independently matched regulation delivery"
            )
        flight = (
            a.get("regulationProjection") if foam else (saved or {}).get("rangeFlight")
        )
        if hit and flight and landing is not None:
            errors["foam_transfer_yd" if foam else "regulation_carry_yd"] = (
                number(flight["carryYards"], 0, 1000) - landing
            )
        rollout = number(row["roll_yd"], -100, 200)
        surface = row["surface"]
        if surface and surface not in ("green", "fairway", "rough", "bunker", "tee"):
            raise ValueError("Invalid surface")
        if rollout is not None:
            if not surface or landing is None or foam:
                raise ValueError(
                    "Roll needs a regulation strike, landing and matched surface"
                )
            game = (saved or {}).get("game")
            if hit and game and game["land"] == surface:
                errors["roll_yd"] = (game["total"] - game["carry"]) / 0.9144 - rollout
        joined.append(
            dict(
                surface=surface,
                split=row["split"],
                environment=row["environment"],
                ball=row["ball"],
                strike=row["outcome"] == "strike",
                captured=bool(saved),
                read=bool(hit),
                paired=all(
                    refs[k] is not None for k in ("mph", "elevation", "direction")
                ),
                errors=errors,
            )
        )
    if any(len(v) > 1 for v in partitions.values()):
        raise ValueError("Player or venue crosses development and holdout")
    if set(records) - seen["capture"]:
        raise ValueError(
            "Unmatched exports. Use a dedicated folder and include false triggers"
        )
    return joined


def summarize(rows):
    strikes = [r for r in rows if r["strike"]]
    controls = [r for r in rows if not r["strike"]]
    reads = sum(r["read"] for r in strikes)
    stats = {}
    for key, limit in {**LIMITS, "roll_yd": None}.items():
        delta = np.array([r["errors"][key] for r in strikes if key in r["errors"]])
        stats[key] = None
        if delta.size:
            error = abs(delta)
            stats[key] = dict(
                n=len(delta),
                mae=float(error.mean()),
                bias=float(delta.mean()),
                p90=float(np.percentile(error, 90)),
                worst=float(error.max()),
                target=limit,
                within_mean_target=None
                if limit is None
                else bool(error.mean() <= limit),
            )
    rate = reads / len(strikes) if strikes else None
    return dict(
        strikes=len(strikes),
        untriggered=sum(not r["captured"] for r in strikes),
        reads=reads,
        no_reads=len(strikes) - reads,
        coverage=rate,
        coverage_target=0.98,
        paired=sum(r["paired"] and r["captured"] for r in strikes),
        controls=len(controls),
        false_triggers=sum(r["captured"] for r in controls),
        false_launches=sum(r["read"] for r in controls),
        errors=stats,
    )


def report(roster, records):
    groups = defaultdict(list)
    for r in join(roster, records):
        for key in (r["split"], f"{r['split']}/{r['environment']}/{r['ball']}"):
            groups[key].append(r)
        if r["surface"]:
            groups[f"{r['split']}/surface/{r['surface']}"].append(r)
    return {key: summarize(rows) for key, rows in groups.items()}


def load(folder):
    records = {}
    for path in folder.rglob("shot.json"):
        s = json.loads(path.read_text())
        if s["id"] in records:
            raise ValueError("Duplicate shot export")
        records[s["id"]] = s
    return records


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("roster", type=Path)
    p.add_argument("folder", type=Path)
    p.add_argument("output", type=Path)
    a = p.parse_args()
    with a.roster.open(encoding="utf-8-sig", newline="") as f:
        result = report(list(csv.DictReader(f)), load(a.folder))
    with a.output.open("x") as f:
        json.dump(result, f, indent=2, allow_nan=False)
        f.write("\n")

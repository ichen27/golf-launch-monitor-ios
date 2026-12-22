"""Deprecated archive. Join immutable predictions to the independent roster only after inference."""

import argparse
from pathlib import Path

import numpy as np

from vision.temporal_benchmark import summarize
from vision.temporal_infer import fingerprint
from vision.temporal_model import MODELS
from vision.temporal_sequences import PANELS
from vision.temporal_stream import checksum, read, write


def match(alarms, kind, lo, hi, seconds, times=None):
    """Return timing against an exact synthetic instant or a real optical bracket."""

    def tick(frame):
        if times is None:
            return float(frame)
        return float(np.interp(frame, np.arange(len(times)), times) * 240)

    hit = kind == "strike"
    if hit:
        lo, hi = tick(lo), tick(hi)
        found = [a for a in alarms if lo - 2 <= tick(a["trigger"]) <= hi + 32]
    else:
        found = alarms
    candidate = found[0] if found else None
    error = None
    lag = None
    if hit and candidate:
        lag = tick(candidate["trigger"]) - hi
        if candidate["accepted"]:
            est = tick(candidate["frame"])
            error = est - min(hi, max(lo, est))
    return dict(
        kind=kind,
        detected=bool(found),
        extra=len(alarms) - int(bool(found)),
        frame_error=error,
        duration_s=seconds,
        trigger_lag=lag,
        false_timing_accepts=sum(
            1
            for item in alarms
            if item["accepted"] and (not hit or item is not candidate)
        ),
        timing_reason=candidate["reason"] if candidate else "none",
    )


def synthetic(root, role, results, model):
    inventory = read(root / "protocol/streams.json")
    expected = {k for k, v in inventory.items() if v["split"] == role}
    if set(results) != expected:
        raise ValueError("Predictions missing or repeated")
    rows = []
    for code, arms in results.items():
        s = inventory[code]
        actions = read(root / "keys" / role / (s["family"] + ".json"))
        first = 0
        for a in actions:
            end = first + a["frames"]
            events = [x for x in arms[model] if first <= x["trigger"] < end]
            ref = first + a["frame"]
            rows.append(
                dict(
                    event_id=a["id"],
                    family_id=a["family"],
                    club=a["club"],
                    view=s["view"],
                    tee_mm=a["teeMM"],
                    **match(events, a["kind"], ref, ref, a["frames"] / 240),
                )
            )
            first = end
        if first != s["frames"] or any(
            not 0 <= x["trigger"] < first for x in arms[model]
        ):
            raise ValueError("Prediction outside stream")
    return rows


def phone(path, results, model):
    roster = read(path)
    if len(roster) != len(results) or {r["file"] for r in roster} != set(results):
        raise ValueError("Wrong phone inventory")
    rows = []
    for rec in roster:
        item = results[rec["file"]]
        times = item["times"]
        if checksum(path.parent / "inputs" / rec["file"]) != item["sha256"]:
            raise ValueError("Changed recording")
        rows.append(
            dict(
                event_id=rec["family"],
                family_id=rec["family"],
                club=rec["club"],
                view=rec["view"],
                tee_mm=rec["tee_mm"],
                **match(
                    item["results"][model],
                    "strike" if rec["strike"] else "control",
                    rec["last_rest"],
                    rec["first_departure"],
                    times[-1] - times[0],
                    times,
                ),
            )
        )
    return rows


def score(root, role, truth=None):
    if read(root / "frozen.json") != fingerprint(root):
        raise ValueError("Changed frozen submission")
    keys = read(root / "protocol/references.json")
    if role == "real":
        if not truth or checksum(truth) != keys["phone"]:
            raise ValueError("Unsealed replay reference")
    else:
        for p, digest in keys["keys"].items():
            if p.startswith("keys/" + role + "/") and checksum(root / p) != digest:
                raise ValueError("Changed reference")
    source = root / "returns" / role
    dest = root / "scores" / role
    dest.mkdir(parents=True, exist_ok=False)
    replay = role == "real"
    receipt = read(source / "receipt.json")
    for panel in ("replay",) if replay else PANELS:
        f = source / (panel + ".json")
        if checksum(f) != receipt[panel]:
            raise ValueError("Changed predictions")
        results = read(f)
        for name in MODELS:
            rows = (
                phone(truth, results, name)
                if replay
                else synthetic(root, role, results, name)
            )
            report = summarize(
                rows,
                mode="replay" if replay else "rendered",
                split="dev" if replay else role,
            )
            write(dest / (panel + "-" + name + "-rows.json"), rows)
            write(dest / (panel + "-" + name + ".json"), report)
            for cam, p in report["by_view"].items():
                print(
                    panel,
                    name,
                    cam,
                    p["detected"],
                    p["strikes"],
                    p["false_triggers"],
                    p["timing"]["n"],
                    p["timing"]["within_one"],
                    p["timing"]["mae"],
                )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("role", choices=("real", "dev", "test"))
    parser.add_argument("--truth", type=Path)
    args = parser.parse_args()
    score(args.root, args.role, args.truth)

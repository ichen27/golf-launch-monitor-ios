"""Compare frozen field predictions on matching pixels and show plain RTX inputs."""

import argparse
import json
from pathlib import Path

import numpy as np

from . import expansion_fit, expansion_rtx, flight_field, flight_study, omni_eval


def read(path):
    return json.loads(path.read_bytes())


def field(folder, weights):
    """Check both the frozen model and the per-clip prediction receipt."""
    receipt = read(folder / "freeze.json")
    if receipt["model"] != flight_study.digest(weights / "freeze.json") or receipt[
        "predictions"
    ] != flight_study.digest(folder / "predictions.json"):
        raise ValueError("Field run differs from the model or predictions")
    rows = read(folder / "predictions.json")
    scores = read(folder / "score.json")
    details = read(folder / "details.json")
    if (
        scores["predictions"] != receipt["predictions"]
        or flight_field.summarize(details) != scores["combined"]
        or [r["id"] for r in details] != sorted(r["id"] for r in rows)
    ):
        raise ValueError("Field scores do not reconcile")
    return rows, scores, details


def paired(left, right):
    a, b = left[1], right[1]
    if any(a[k] != b[k] for k in ("matches", "centers", "attempts", "unfilmed")):
        raise ValueError("Different reference panels")

    def samples(run):
        return {
            r["id"]: {
                k: r.get(k)
                for k in (
                    "view",
                    "marker",
                    "x",
                    "y",
                    "setup_sha256",
                    "luma_sha256",
                    "pts",
                    "tee_mm",
                )
            }
            for r in run[0]
        }

    if samples(left) != samples(right):
        raise ValueError("Camera windows differ")
    data = {}
    for view in ("all", *expansion_rtx.VIEWS):
        panels = [
            {r["id"]: r for r in run[2] if r["view"] == view or view == "all"}
            for run in (left, right)
        ]
        if panels[0].keys() != panels[1].keys():
            raise ValueError("Position pairing changed")
        passed = [
            {i for i, r in rows.items() if r["result"] == "resolved"} for rows in panels
        ]
        shared = sorted(passed[0] & passed[1])
        data[view] = dict(
            totals=[flight_field.summarize(list(rows.values())) for rows in panels],
            common=[
                flight_field.summarize([rows[i] for i in shared]) for rows in panels
            ],
            gained=len(passed[1] - passed[0]),
            lost=len(passed[0] - passed[1]),
        )
    return data


def images(root, out, model):
    stats = read(model / "renders.json")
    folders = [root / v for v in omni_eval.VENUES]
    if (
        sorted(flight_study.digest(d / "complete.json") for d in folders)
        != stats["manifests"]
    ):
        raise ValueError("Expected the exact training captures")
    import cv2

    records = []
    out.mkdir()
    for d in folders:
        for clip in read(d / "complete.json")["clips"]:
            expansion_fit._validate(clip)
            raw = expansion_fit._frames(d, clip)
            # Lossless stills in playback orientation. Keep all drawing away
            # from the model inputs and show even the post-contact frames.
            stem = Path(clip["file"]).stem
            for i, frame in enumerate(raw):
                if clip["view"] == "behind":
                    frame = np.rot90(frame, -1)
                if not cv2.imwrite(
                    str(out / f"{stem}-{i}.png"),
                    frame,
                    [cv2.IMWRITE_PNG_COMPRESSION, 1],
                ):
                    raise OSError("Frame export failed")
            records.append(
                {
                    k: clip[k]
                    for k in ("venue", "id", "view", "light", "first_contact_tick")
                }
            )
    return records


def build(root, baseline, out):
    before = field(root / "Field/v2-paired", baseline)
    after = field(root / "Field/expanded", root / "Model")
    summary = paired(before, after)
    both = [read(d / "score.json") for d in (baseline, root / "Model")]
    out.mkdir()
    records = images(root / "batch", out / "frames", root / "Model")
    if len(records) != 48:
        raise ValueError("Expected the complete 48-view experiment")
    result = dict(
        phone=summary,
        attempts=before[1]["attempts"],
        missing=before[1]["unfilmed"],
        clips=records,
        optical=[
            {
                k: r
                for k, r in scores.items()
                if k.startswith("sensor/") and k.endswith("/auto")
            }
            for scores in both
        ],
    )
    flight_study.write(out / "summary.json", result)
    template = Path(__file__).with_suffix(".html").read_text()
    text = json.dumps(result, allow_nan=False).replace("<", "\\u003c")
    (out / "index.html").write_text(template.replace("__STUDY__", text))


if __name__ == "__main__":
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("study", type=Path)
    ap.add_argument("baseline", type=Path)
    ap.add_argument("out", type=Path)
    args = ap.parse_args()
    build(args.study, args.baseline, args.out)

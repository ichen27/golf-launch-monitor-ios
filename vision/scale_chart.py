"""Draw a self-contained comparison directly from the paired synthetic reports."""

import argparse
import json
from pathlib import Path
from xml.sax.saxutils import escape

LABELS = {
    "baseline": "BallNet",
    "A": "A · Multiscale",
    "B": "B · Residual",
    "C1": "C1 · Repeated",
    "C": "C · Five frames",
    "D": "D · Hybrid",
    "E": "E · Transformer",
    "F": "F · Transformer",
    "ensemble": "Ensemble",
    "student": "Student",
}


def render(results, training, benchmark):
    total = results["baseline"]["summary"]["total"]
    ink, muted, green, amber, gray = (
        "#163332",
        "#496362",
        "#08786b",
        "#d79436",
        "#cedcdb",
    )
    out = [
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1120 688" role="img">',
        "<title>Launch accuracy on fresh synthetic regulation strikes</title>",
        '<rect width="1120" height="688" fill="#fcfdfb"/>',
        '<g font-family="Arial, sans-serif" font-size="16">',
    ]

    def text(x, y, label, color=ink, size=16, anchor="start", weight=400):
        out.append(
            f'<text x="{x}" y="{y}" fill="{color}" font-size="{size}" text-anchor="{anchor}" font-weight="{weight}">{escape(str(label))}</text>'
        )

    def rect(x, y, w, h, fill):
        out.append(
            f'<rect x="{x:.2f}" y="{y}" width="{w:.2f}" height="{h}" fill="{fill}"/>'
        )

    text(32, 42, "Launch accuracy on fresh synthetic shots", size=28, weight=700)
    text(
        32,
        73,
        f"{total} regulation strikes   /   Limits are ±3 mph in speed and ±1.5° in each launch angle.",
        muted,
    )
    for x, color, label in [
        (32, green, "Within limits"),
        (190, amber, "Outside limits"),
        (360, gray, "No reading"),
    ]:
        rect(x, 98, 14, 14, color)
        text(x + 22, 111, label)
    text(32, 156, "Model", muted, 15, weight=700)
    for x, label in [
        (264, "Added params"),
        (713, "Pass"),
        (804, "Missed"),
        (942, "P90 mph"),
        (1080, "Time, ms"),
    ]:
        text(x, 156, label, muted, 15, "end", 700)
    rect(32, 167, 1050, 1, gray)
    for i, (name, label) in enumerate(LABELS.items()):
        r = results[name]["summary"]
        if r["total"] != total or r["passed"] + r["no_read"] > total:
            raise ValueError("Mismatched shot count")
        y = 196 + 42 * i
        if name in ("A", "ensemble"):
            rect(32, y - 27, 1050, 1, gray)
        text(32, y, label, weight=600)
        members = training["student"]["teachers"] if name == "ensemble" else [name]
        params = (
            sum(training[m]["parameters"] for m in members) if name != "baseline" else 0
        )
        text(264, y, f"{params / 1e6:.1f}M" if params else "—", muted, 16, "end")
        start = 292
        for n, color in [
            (r["passed"], green),
            (total - r["passed"] - r["no_read"], amber),
            (r["no_read"], gray),
        ]:
            width = n * 337 / total
            rect(start, y - 15, width, 17, color)
            start += width
        text(713, y, f"{r['passed'] / total:.1%}", green, 17, "end", 700)
        text(804, y, r["no_read"], ink, 16, "end")
        text(942, y, format(r["speed_percentiles"][1], ".2f"), ink, 16, "end")
        ms = benchmark.get(name, {}).get("median_ms")
        text(1080, y, format(ms, ".2f") if ms is not None else "—", ink, 16, "end")
    rect(32, 594, 1050, 1, gray)
    text(
        32,
        625,
        "Missed shots had no reading. P90 is the 90th percentile of absolute speed error among returned readings.",
        muted,
        15,
    )
    text(
        32,
        651,
        "Time is median added inference for 20 crops on an M4. It excludes detection, tracking, video decoding and network time.",
        muted,
        15,
    )
    return "\n".join(out + ["</g></svg>", ""])


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    root = p.parse_args().folder
    fresh, training, benchmark = (
        json.loads((root / f"{key}.json").read_text())
        for key in ("fresh", "training", "benchmark")
    )
    (root / "comparison.svg").write_text(render(fresh["results"], training, benchmark))

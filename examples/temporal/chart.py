"""Draw paired changes in the core launch pass rate from the test report."""

import json
import math
from pathlib import Path

ROOT = Path(__file__).parent


def comparisons(report):
    for title, other in (
        ("Transformer · 4k", "transformer-4000"),
        ("CNN baseline", None),
        ("TCN · 96k", "tcn-96000"),
        ("Hybrid · 96k", "hybrid-96000"),
    ):
        for seed in (417, 819):
            model = f"transformer-96000-{seed}"
            if other:
                row = report["paired"][f"{model} vs {other}-{seed}"]["core"]
            else:
                row = report["scores"][model]["core"]["paired_success"]
            yield title, seed, [100 * v for v in (row["delta"], *row["paired95"])]


def chart(report):
    rows = list(comparisons(report))
    limit = max(1, math.ceil(max(abs(v) for _, _, values in rows for v in values)))
    out = [
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 518" role="img">',
        "<title>96k transformer minus each comparison model, percentage points</title>",
        '<rect width="1000" height="518" fill="#f7f9fa"/>',
        '<g font-family="Helvetica, Arial, sans-serif" fill="#142d3b">',
    ]

    def text(x, y, s, size=16, anchor="start", weight=400):
        out.append(
            f'<text x="{x}" y="{y}" text-anchor="{anchor}" font-size="{size}" font-weight="{weight}">{s}</text>'
        )

    def x(v):
        return round(550 + 210 * v / limit, 2)

    text(28, 39, "Does the 96k transformer pass more shots?", 26, weight=700)
    text(
        28,
        69,
        "Difference in pass rate on the same 1,200 synthetic regulation launches, in percentage points.",
        18,
    )
    text(28, 112, "Comparison model", 16, weight=700)
    text(263, 112, "Seed", 16, "middle", 700)
    text(880, 112, "Change  [95% interval]", 16, "middle", 700)
    for i in (0, 2):
        out.append(
            f'<rect x="16" y="{130 + 80 * i}" width="968" height="80" fill="#eaf0f3"/>'
        )
    for tick in range(-limit, limit + 1):
        color = "#526b76" if tick == 0 else "#ccd8dc"
        out.append(
            f'<path d="M{x(tick)} 125v328" stroke="{color}" stroke-width="{2 if tick == 0 else 1}"/>'
        )
        text(x(tick), 112, f"{tick:+}" if tick else "0", 16, "middle")
    for i, (title, seed, (delta, lo, hi)) in enumerate(rows):
        y = 152 + (i // 2) * 80 + 36 * (i % 2)
        if i % 2 == 0:
            text(28, y + 24, title, 18, weight=600)
        text(263, y + 6, seed, 17, "middle")
        color = "#007965" if i % 2 == 0 else "#4056ad"
        out.append(
            f'<path d="M{x(lo)} {y}H{x(hi)}" stroke="{color}" stroke-width="4" stroke-linecap="round"/>'
        )
        out.append(
            f'<circle cx="{x(delta)}" cy="{y}" r="7" fill="{color}" stroke="white" stroke-width="1.5"/>'
        )
        text(880, y + 6, f"{delta:+.2f}  [{lo:+.2f}, {hi:+.2f}]", 17, "middle")
    text(
        28,
        492,
        "Right of zero favors the 96k transformer. Intervals use 10,000 paired draws within shot and setting groups.",
        16,
    )
    out.append("</g></svg>")
    return "\n".join(out) + "\n"


if __name__ == "__main__":
    (ROOT / "paired.svg").write_text(
        chart(json.loads((ROOT / "test.json").read_text()))
    )

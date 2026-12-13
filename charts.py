"""Build the GitHub benchmark figures from versioned result files."""

import json
from html import escape
from pathlib import Path

ROOT = Path(__file__).parent / "examples"
OUT = ROOT / "analytics"
MINT = "#abeb67"
BLUE = "#72d8d4"
MUTED = "#a3b9bc"
WHITE = "#f1f8f5"
BG = "#0b191d"


def load(name):
    return json.loads((ROOT / name).read_text())


class Figure:
    def __init__(self, title, subtitle, height):
        self.parts = [
            f'<svg xmlns="http://www.w3.org/2000/svg" width="1040" height="{height}" viewBox="0 0 1040 {height}" role="img"><title>{escape(title)}</title><desc>{escape(subtitle)}</desc>',
            f'<rect width="1040" height="{height}" rx="18" fill="{BG}"/>',
        ]
        self.text(38, 48, title, 29, WHITE, 700)
        self.text(38, 81, subtitle, 18, MUTED)

    def text(self, x, y, label, size=18, color=WHITE, weight=400, align="start"):
        self.parts.append(
            f'<text x="{x}" y="{y}" font-family="Helvetica, Arial, sans-serif" font-size="{size}" font-weight="{weight}" fill="{color}" text-anchor="{align}">{escape(str(label))}</text>'
        )

    def box(self, x, y, w, h, color):
        self.parts.append(
            f'<rect x="{x}" y="{y}" width="{w:.2f}" height="{h}" rx="5" fill="{color}"/>'
        )

    def bars(self, y, heading, rows, limit):
        self.text(38, y, heading, 17, BLUE, 700)
        for i, (label, n, amount, color) in enumerate(rows, 1):
            cy = y + i * 35
            self.text(38, cy, label)
            self.box(354, cy - 14, 519, 14, "#21353a")
            self.box(354, cy - 14, 519 * n / limit, 14, color)
            self.text(999, cy, amount, 18, WHITE, 700, "end")

    def finish(self):
        return "\n".join(self.parts + ["</svg>", ""])


def placement():
    grid = load("placement/grid.summary.json")
    fig = Figure(
        "Where does the camera see launch best?",
        "Synthetic strikes within 3 mph and 1.5° on both angles. Missed readings count against each view.",
        800,
    )
    fig.text(38, 129, "GRID    /    Passes per 54 strikes", 17, BLUE, 700)
    fig.text(999, 129, "Angle from directly behind", 17, MUTED, 400, "end")
    heights = sorted({r["cm"] for r in grid})
    angles = sorted({r["angle"] for r in grid})
    for i, h in enumerate(heights):
        fig.text(38, 204 + 44 * i, f"{h} cm", 18, WHITE, 600)
    for j, a in enumerate(angles):
        fig.text(209 + 144 * j, 164, f"{a}°", 18, WHITE, 600, "middle")
    for r in grid:
        x = 144 + 144 * angles.index(r["angle"])
        y = 179 + 44 * heights.index(r["cm"])
        n = r["all"]["within_all"]
        color = ("#244047", "#30635d", "#408168", "#76bd78", "#abe776")[
            sum(n >= t for t in [30, 40, 48, 52])
        ]
        fig.box(x, y, 130, 37, color)
        fig.text(x + 65, y + 25, n, 19, BG if n >= 48 else WHITE, 700, "middle")
    rows = []
    for r in sorted(
        load("placement/confirm.summary.json"),
        key=lambda x: (-x["all"]["within_all"], x["angle"]),
    ):
        n = r["all"]["within_all"]
        rows.append(
            (
                f"{r['cm']} cm   /   {r['angle']}°",
                n,
                f"{n} / 126",
                MINT if r["angle"] == 45 else BLUE,
            )
        )
    fig.bars(
        490, "CONFIRMATION    /    Seven positions tested on 126 new strikes", rows, 126
    )
    fig.text(
        38,
        774,
        "Each position saw the same shots within its study. One extra pass does not establish a better height.",
        17,
        MUTED,
    )
    return fig.finish()


def results():
    flight = load("analytics/flight.json")
    foam = load("motion/foam.json")["tests"]
    fig = Figure(
        "How far off is the carry estimate?",
        "Mean absolute error in yards. Shorter bars are better. The two studies use different reference targets.",
        556,
    )
    rows = []
    for label, k in [
        ("Original flight · recorded spin", "initial"),
        ("Fitted flight · recorded spin", "calibrated"),
        ("Fitted flight · estimated spin", "estimated_spin"),
        ("Fitted flight · median spin", "median_spin"),
    ]:
        n = flight["pooled"][k]["carry_yd"]["mean_abs"]
        rows.append((label, n, f"{n:.2f} yd", BLUE))
    fig.bars(
        133,
        f"REGULATION    /    {flight['shots']} normalized launches held out by date",
        rows,
        22,
    )
    rows = []
    for shift in ["0", "0.15"]:
        for key, label in [("plain", "Plain"), ("optical", "With spin")]:
            s = foam[f"{key}_rebound_shift_{shift}"]
            n = s["mae"][5]
            rows.append(
                (
                    label + (" · higher rebound" if shift != "0" else ""),
                    n,
                    f"{n:.2f} yd",
                    MINT if shift == "0" else "#ffb868",
                )
            )
    fig.bars(
        337,
        "FOAM TO REGULATION    /    4,000 synthetic deliveries per condition",
        rows,
        22,
    )
    fig.text(
        38,
        522,
        "Foam errors cover returned estimates only. Higher rebound adds 0.15 to the assumed restitution coefficient.",
        17,
        MUTED,
    )
    return fig.finish()


def spin():
    fig = Figure(
        "What makes rotation visible?",
        "Synthetic dots on the same 120 deliveries per design. A pass requires both ±300 rpm and ±5° axis tilt.",
        618,
    )
    rows = []
    for key, data in load("motion/markers.json").items():
        n = data["passed"]
        rows.append((key.capitalize(), n, f"{n} / 120", BLUE))
    fig.bars(
        132,
        "SINGLE WINDOW    /    1080p at 240 fps with simulated tracking error",
        rows,
        120,
    )
    m = load("motion/varied.json")["varied"]
    rows = []
    for name, n in [
        ("Clubhead speed within 3 mph", m["club"]["passed"]),
        ("Spin rate and axis", m["spin"]["passed"]),
        ("All three measures", m["all_passed"]),
    ]:
        rows.append((name, n, f"{n} / {m['strikes']}", MINT))
    fig.bars(
        406,
        "FULL FRAMES    /    Separate dotted-ball test with automatic tracking",
        rows,
        m["strikes"],
    )
    fig.text(
        38,
        565,
        "A missed reading counts as a failure. This comparison uses rendered markings and short exposures.",
        17,
        MUTED,
    )
    fig.text(
        38,
        591,
        "Real marker ink and physical phone footage still need testing.",
        17,
        MUTED,
    )
    return fig.finish()


def figures():
    return {"placement.svg": placement(), "carry.svg": results(), "spin.svg": spin()}


if __name__ == "__main__":
    for name, svg in figures().items():
        (OUT / name).write_text(svg)

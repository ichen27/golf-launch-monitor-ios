"""Render actual foam evaluation examples and paired track counts."""

import argparse
import json
from pathlib import Path

from PIL import Image, ImageDraw

from vision.color_scenes import COLORS, LIGHT
from vision.dataset import read
from vision.replay import BG, GOLD, MINT, MUTED, PANEL, WHITE, font


def sheet(root, summary, out):
    counts = summary["confirm"]
    page = Image.new("RGB", (1192, 994), BG)
    draw = ImageDraw.Draw(page)

    def title(x, y, text, size, color=WHITE, bold=False, anchor="lm"):
        draw.text((x, y), text, font=font(size, bold), fill=color, anchor=anchor)

    title(44, 42, "SWINGSCOPE     /     SYNTHETIC CAMERA TEST", 19, MINT, True)
    title(43, 94, "Tracking foam balls across six lighting conditions", 38, WHITE, True)
    total = counts["all"]
    title(
        44,
        143,
        f"{total['tracked']} of {total['strikes']} shots tracked     •     9 g foam     •     Indoor and outdoor scenes",
        23,
        MUTED,
    )
    start = 176
    step = 128
    for i, light in enumerate(LIGHT):
        x = start + i * step + 60
        title(x, 203, light.title(), 21, WHITE, True, "mm")
    title(1043, 203, "Tracked", 21, MINT, True, "mm")
    for i, color in enumerate(COLORS):
        y = 231 + i * 109
        draw.rounded_rectangle((34, y, 1158, y + 102), radius=9, fill=PANEL)
        title(53, y + 50, color.title(), 22, WHITE, True)
        for j, light in enumerate(LIGHT):
            # Display the first replicate, alternating indoor and outdoor, without
            # selecting on detector success. Labels only locate the resting crop.
            seed = 3500000 + (i * len(LIGHT) + j) * 2 + (i + j) % 2
            frames, _, truth, info = read(root / "confirm" / f"{seed}.npz")
            if (info["color"], info["light"]) != (color, light):
                raise ValueError("Unexpected evaluation layout")
            cx, cy = map(round, truth[0, :2])
            crop = frames[0][cy - 23 : cy + 23, cx - 30 : cx + 30]
            page.paste(
                Image.fromarray(crop).resize((120, 92), Image.Resampling.NEAREST),
                (start + j * step, y + 5),
            )
        stat = counts["color"][color]
        title(
            1043, y + 50, f"{stat['tracked']} / {stat['strikes']}", 26, MINT, True, "mm"
        )
    title(53, 912, "Tracked", 20, GOLD, True)
    for j, light in enumerate(LIGHT):
        stat = counts["light"][light]
        title(
            start + j * step + 60,
            912,
            f"{stat['tracked']} / {stat['strikes']}",
            21,
            GOLD,
            True,
            "mm",
        )
    title(
        44,
        961,
        "Each crop shows one resting ball. A track requires five flight centers within 3 pixels of the simulated path.",
        19,
        MUTED,
    )
    page.save(out)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("report", type=Path)
    parser.add_argument("out", type=Path)
    args = parser.parse_args()
    sheet(args.root, json.loads(args.report.read_text())["summary"], args.out)

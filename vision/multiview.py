"""Four synchronized 960x540 views from each synthetic placement burst."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json
import subprocess
from pathlib import Path

from PIL import Image, ImageDraw

from vision.compare import passed
from vision.dataset import read
from vision.replay import BG, GOLD, MINT, MUTED, WHITE, font

VIEWS = [(10, 0), (10, 45), (90, 0), (90, 45)]


def movie(root, out):
    scores = {row["clip"]: row for row in json.loads((root / "grid.json").read_text())}
    cmd = [
        "ffmpeg",
        "-v",
        "error",
        "-n",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgb24",
        "-s",
        "1920x1200",
        "-r",
        "6",
        "-i",
        "-",
        "-vf",
        "fps=30",
        "-pix_fmt",
        "yuv420p",
        "-c:v",
        "libx264",
        "-preset",
        "fast",
        "-crf",
        "21",
        "-movflags",
        "+faststart",
        str(out),
    ]
    with subprocess.Popen(cmd, stdin=subprocess.PIPE) as proc:
        for index in (0, 1, 2, 3, 4, 5, 18):
            panels = []
            for h, a in VIEWS:
                path = root / "grid" / f"{index:04d}-{h:02d}-{a:02d}.npz"
                frames, _, _, info = read(path)
                if info["empirical"] or info["seed"] != 902000 + index:
                    raise ValueError("Expected synthetic grid replay")
                panels.append((frames, scores[path.name]))
            desc = "Indoor net" if info["inside"] else "Outdoor range"
            speed, angle, direction = info["shot"][:3]
            detail = (
                "Practice swing"
                if info["miss"]
                else f"{speed:.1f} mph    /    {angle:.1f}° launch    /    {direction:+.1f}° direction"
            )
            n = min(len(frames) for frames, _ in panels)
            for i in range(n):
                page = Image.new("RGB", (1920, 1200), BG)
                draw = ImageDraw.Draw(page)

                def text(x, y, value, color=WHITE, size=25, bold=False):
                    draw.text(
                        (x, y), value, fill=color, font=font(size, bold), anchor="lm"
                    )

                text(27, 30, "SWINGSCOPE     /     SIMULATION", MINT, 23, True)
                text(480, 30, desc + "    ·    " + info["club"], WHITE, 26, True)
                text(970, 30, detail)
                ms = (i + info["offset"] + info["start"]) * 1000 / 240
                text(1740, 30, f"{ms:+.1f} ms", GOLD, 27, True)
                for j, (frames, row) in enumerate(panels):
                    x, y = 960 * (j % 2), 60 + 540 * (j // 2)
                    page.paste(Image.fromarray(frames[i]), (x, y))
                    draw.rounded_rectangle(
                        (x + 16, y + 16, x + 330, y + 65), radius=8, fill=BG
                    )
                    text(
                        x + 32,
                        y + 40,
                        f"{row['cm']} cm     /     "
                        + ("Behind" if row["angle"] == 0 else "45° offset"),
                        WHITE,
                        24,
                        True,
                    )
                    for k, u, v, d in row["tracks"]:
                        if k <= i:
                            r = d / 2 + 6 if k == i else 3
                            draw.ellipse(
                                (x + u - r, y + v - r, x + u + r, y + v + r),
                                outline=GOLD,
                                width=3,
                            )
                    if i == n - 1:
                        est = row["estimate"]
                        msg = (
                            f"{est[0]:.1f} mph   /   {est[1]:.1f}°   /   {est[2]:+.1f}°"
                            if est
                            else "No reading"
                        )
                        draw.rounded_rectangle(
                            (x + 16, y + 469, x + 442, y + 524), radius=8, fill=BG
                        )
                        text(
                            x + 32,
                            y + 496,
                            msg,
                            MINT if passed(row) or (row["miss"] and not est) else GOLD,
                            25,
                            True,
                        )
                text(26, 1170, "40× slower     /     240 fps capture", MUTED, 23)
                text(
                    553,
                    1170,
                    "Gold circles show tracked centers. Final estimates show speed, launch and direction.",
                    WHITE,
                    23,
                )
                text(
                    1810,
                    1170,
                    f"{(0, 1, 2, 3, 4, 5, 18).index(index) + 1} / 7",
                    MINT,
                    24,
                    True,
                )
                for _ in range(8 if i == n - 1 else 1):
                    proc.stdin.write(page.tobytes())
    if proc.returncode:
        raise RuntimeError("Video encoding failed")


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("root", type=Path)
    p.add_argument("out", type=Path)
    a = p.parse_args()
    movie(a.root, a.out)

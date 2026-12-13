"""Bundle actual synthetic frames, frozen predictions and holdout counts for offline review."""

import argparse
import base64
import json
from pathlib import Path

import cv2


def image(frame, quality=83):
    ok, buf = cv2.imencode(".webp", frame, [cv2.IMWRITE_WEBP_QUALITY, quality])
    if not ok:
        raise ValueError("Could not encode frame")
    return "data:image/webp;base64," + base64.b64encode(buf).decode()


def build(folder, out):
    def read(p):
        return json.loads(p.read_text())

    labels = read(folder / "confirm/labels.json")
    results = read(folder / "final.json")
    examples = {}
    for name, result in results.items():
        if int(name[:3]) not in (1, 5, 7, 36):
            continue
        frames = []
        detail = {}
        track = {i: (x, y, d) for i, x, y, d in result["track"]}
        for i, path in enumerate(sorted((folder / "confirm" / name).glob("*.jpg"))):
            frame = cv2.imread(str(path))
            frames.append(
                image(cv2.resize(frame, (640, 360), interpolation=cv2.INTER_AREA), 73)
            )
            if i in track:
                x, y, d = track[i]
                detail[i] = image(
                    cv2.getRectSubPix(frame, (52, 52), (2 * x + 0.5, 2 * y + 0.5)), 100
                )
        examples[name] = dict(
            frames=frames, detail=detail, truth=labels[name], result=result
        )
    data = dict(
        examples=examples,
        counts=read(out / "results.json"),
        varied=read(out / "varied.json"),
        optics=read(out / "optics.json"),
    )
    template = Path(__file__).with_name("motion.html").read_text()
    (out / "index.html").write_text(
        template.replace(
            "/*DATA*/", json.dumps(data, separators=(",", ":"), allow_nan=False)
        )
    )


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("folder", type=Path)
    p.add_argument("out", type=Path)
    a = p.parse_args()
    build(a.folder, a.out)

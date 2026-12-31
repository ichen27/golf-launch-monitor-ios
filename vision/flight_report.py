"""Export the private offline report. It reads frozen results, never model weights."""

import argparse
import base64
import json
from pathlib import Path

import numpy as np

from .flight_optics import VIEWS, sensor
from .flight_reference import reference
from .flight_score import report
from .flight_study import ORIGINAL


def build(scenes, frames, folder, visibility, destination):
    import cv2

    scores = report(folder)
    evidence = json.loads(visibility.read_text())
    if (
        evidence["release"]
        != json.loads((folder / "release.json").read_text())["release"]
    ):
        raise ValueError("Visibility and camera results disagree on source")
    controlled = evidence["controlled_light"]["venues"]
    totals = {}
    for light in ("day", "dim", "lit", "half_lit"):
        summaries = [v["summary"][light] for v in controlled.values()]
        totals[light] = [sum(s[k] for s in summaries) for k in ("hits", "frames")]
    pictures = {}
    for view, (_, ticks, images, _) in reference(scenes, frames).items():
        for light in ("original", "dim", "dark"):
            rng = np.random.default_rng([ORIGINAL, VIEWS.index(view)])
            for t, image in zip(ticks, images, strict=True):
                sample = image if light == "original" else sensor(image, light, rng)
                if t == 5:
                    if view == "behind":
                        sample = cv2.rotate(sample, cv2.ROTATE_90_CLOCKWISE)
                    ok, jpg = cv2.imencode(
                        ".jpg", sample, [cv2.IMWRITE_JPEG_QUALITY, 94]
                    )
                    if not ok:
                        raise ValueError("Failed to encode review frame")
                    pictures[view + "/" + light] = base64.b64encode(jpg).decode()
                    break
    data = json.dumps(
        dict(scores=scores, light=totals, frames=pictures), allow_nan=False
    )
    template = Path(__file__).with_name("flight_report.html").read_text()
    with destination.open("x") as f:
        f.write(template.replace("/*DATA*/null", data))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("scenes", "frames", "folder", "visibility", "destination"):
        parser.add_argument(name, type=Path)
    build(**vars(parser.parse_args()))

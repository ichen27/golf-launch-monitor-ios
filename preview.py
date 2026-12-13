"""Export a self-contained flight chart from a locally calibrated model."""

import argparse
import json
from pathlib import Path

from flight import simulate


def export(model, output):
    document = json.loads(model.read_text())
    coefficients = [float(n) for n in document["coefficients"]]
    simulate([125, 15, 0, 3200, 8], coefficients)
    html = (Path(__file__).parent / "examples/flight.html").read_text()
    token = "const coeff = [0.21,0.18,0.10,1.6,3.0];"
    if html.count(token) != 1:
        raise ValueError("Missing default coefficient block")
    html = html.replace(token, f"const coeff = {json.dumps(coefficients)};")
    html = html.replace(
        "Illustrative coefficients",
        f"Calibrated on {int(document['shots'])} normalized shots across {len(document['folds'])} dates",
    )
    html = html.replace(
        "No camera measurements.",
        "Agreement with normalized TrackMan results does not establish outdoor accuracy.",
    )
    with output.open("x", encoding="utf-8") as target:
        target.write(html)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("model", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    export(args.model, args.output)

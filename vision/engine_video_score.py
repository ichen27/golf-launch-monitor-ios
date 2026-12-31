"""Deprecated archive. Score blind Dimple replay JSON against a single engine-video answer split."""

import argparse
import json
import math
from collections import Counter, defaultdict
from pathlib import Path
from statistics import median


def score(answers, predictions):
    expected = {a["id"] for a in answers}
    if len(expected) != len(answers) or not expected or set(predictions) != expected:
        raise ValueError("Expected one replay JSON per input including abstentions")
    hits = reads = passing = false_positives = 0
    errors = defaultdict(list)
    spin_sources = Counter()

    def error(metric, actual, truth):
        if actual is None:
            return math.inf
        if not math.isfinite(actual):
            raise ValueError("Non-finite prediction")
        diff = abs(actual - truth)
        errors[metric].append(diff)
        return diff

    for a in answers:
        pred = predictions[a["id"]]
        launch = pred.get("launch")
        if a["miss"]:
            false_positives += int(bool(launch))
            continue
        hits += 1
        if not launch:
            continue
        reads += 1
        truth = a["launch"]
        speed = error("speedMph", launch["mph"], truth["speed"])
        loft = error("elevationDeg", launch["elevation"], truth["loft"])
        direction = error("directionDeg", launch["direction"], truth["direction"])
        error("impactMs", 1000 * launch["impactSeconds"], 1000 * a["impactSeconds"])
        passing += int(speed <= 3 and loft <= 1.5 and direction <= 1.5)
        if club := pred.get("club"):
            for field, source, metric in (
                ("speed", "clubSpeed", "clubMph"),
                ("path", "path", "pathDeg"),
                ("attack", "attack", "attackDeg"),
            ):
                error(metric, club[field], a["delivery"][source])
        spin = pred.get("spin") or {}
        source = spin.get("source", "unavailable")
        spin_sources[source] += 1
        if source in ("estimated", "optical"):
            error(source + "Rpm", spin.get("rpm"), truth["spin"])
            error(source + "AxisDeg", spin.get("axisDegrees"), truth["axis"])
    return dict(
        domain="synthetic",
        shots=hits,
        launchReads=reads,
        launchWithinLimits=passing,
        whiffs=len(answers) - hits,
        falseLaunches=false_positives,
        spinSourceOnRead=dict(spin_sources),
        absoluteError={
            key: dict(n=len(values), median=median(values), worst=max(values))
            for key, values in sorted(errors.items())
        },
    )


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("answers", type=Path)
    p.add_argument("predictions", type=Path)
    args = p.parse_args()
    answers = [json.loads(line) for line in args.answers.read_text().splitlines()]
    predictions = {
        path.stem: json.loads(path.read_text())
        for path in args.predictions.glob("*.json")
    }
    print(json.dumps(score(answers, predictions), indent=2, allow_nan=False))


if __name__ == "__main__":
    main()

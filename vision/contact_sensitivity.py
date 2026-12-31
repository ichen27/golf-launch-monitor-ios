"""Refit the free-head network with selected input errors removed.

This is a measurement sensitivity study conditional on one simulated world.
Each condition changes the same columns in training and evaluation.
"""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import argparse
import json

from vision.contact_transfer import SpinModel, measure, panels, perturb

EXACT = {
    "noisy": (),
    "launch": (0, 1, 2),
    "motion": (3, 4, 5),
    "strike": (6, 7),
    "pose": (3, 4, 5, 6, 7),
    "all": tuple(range(8)),
    "speed": (3,),
    "attack": (4,),
    "path": (5,),
    "offset": (6,),
    "height": (7,),
}


def inputs(rows, seed, exact):
    x = perturb(rows, seed)
    x[:, exact] = rows[:, exact]
    return x


def sensitivity(directory):
    train = panels(directory, "train")["free"]
    test = panels(directory, "test")["free"]
    result = {}
    for name, exact in EXACT.items():
        model = SpinModel("net").fit(inputs(train, 5121, exact), train[:, 8:])
        result[name] = measure(model.predict(inputs(test, 7297, exact)), test[:, 8:])
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory")
    print(
        json.dumps(
            sensitivity(parser.parse_args().directory), allow_nan=False, indent=2
        )
    )

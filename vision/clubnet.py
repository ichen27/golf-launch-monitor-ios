"""Compatibility imports for vision.models.experimental.clubnet."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

from vision.models.experimental.clubnet import (
    CENTER,
    SPREAD,
    ClubNet,
    features,
    inputs,
    locator,
    main,
    peaks,
    regressor,
    train,
    training_data,
)

__all__ = [
    "CENTER",
    "SPREAD",
    "locator",
    "regressor",
    "inputs",
    "peaks",
    "features",
    "training_data",
    "train",
    "ClubNet",
]

if __name__ == "__main__":
    main()

"""Compatibility imports for vision.models.active.foam."""

from vision.models.active.foam import (
    MATERIALS,
    REBOUND,
    WEIGHT,
    audit,
    decode,
    direction,
    features,
    impact,
    launch_values,
    main,
    pairs,
    predict,
    train,
    unit,
)

__all__ = [
    "MATERIALS",
    "REBOUND",
    "WEIGHT",
    "unit",
    "direction",
    "impact",
    "launch_values",
    "pairs",
    "features",
    "decode",
    "predict",
    "train",
    "audit",
]

if __name__ == "__main__":
    main()

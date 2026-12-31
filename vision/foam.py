"""Compatibility imports for vision.models.deprecated.foam."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

from vision.models.deprecated.foam import (
    audit,
    decode,
    features,
    main,
    pairs,
    predict,
    train,
)
from vision.paired_contact import (
    MATERIALS,
    REBOUND,
    WEIGHT,
    direction,
    impact,
    launch_values,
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

"""Compatibility imports for vision.models.experimental.spinnet."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

from vision.models.experimental.spinnet import SpinNet, main, ranker, train

__all__ = ["ranker", "train", "SpinNet"]

if __name__ == "__main__":
    main()

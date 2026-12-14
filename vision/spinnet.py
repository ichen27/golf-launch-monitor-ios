"""Compatibility imports for vision.models.experimental.spinnet."""

from vision.models.experimental.spinnet import SpinNet, main, ranker, train

__all__ = ["ranker", "train", "SpinNet"]

if __name__ == "__main__":
    main()

"""Export a real-only launch prior. The v1 optical ranker is deprecated."""

from vision.models.active.ios_spin import export, main

__all__ = ["export"]

if __name__ == "__main__":
    main()

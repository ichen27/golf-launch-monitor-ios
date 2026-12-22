"""Pick three leaders plus low, rear and side-on controls before confirmation."""

if __name__ == "__main__":
    raise SystemExit("Deprecated. Use coupled-7i-1. See docs/ENVIRONMENTS.md.")

import json
import sys
from pathlib import Path


def shortlist(rows):
    ranked = sorted(
        rows,
        key=lambda r: (
            -r["all"]["within_all"],
            r["all"]["false_triggers"],
            -r["all"]["scaled_pass"],
            r["angle"],
            r["cm"],
        ),
    )
    leaders = [(r["cm"], r["angle"]) for r in ranked]
    return list(
        dict.fromkeys(
            [
                *leaders[:3],
                next(p for p in leaders if p[0] <= 20),
                next(p for p in leaders if p[1] == 90),
                next(p for p in leaders if p[1] == 0),
                (10, 0),
                (90, 0),
            ]
        )
    )


if __name__ == "__main__":
    print(
        " ".join(
            f"{h},{a}" for h, a in shortlist(json.loads(Path(sys.argv[1]).read_text()))
        )
    )

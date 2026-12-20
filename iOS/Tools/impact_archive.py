"""Historical Standard Trail recording order shared by both offline scorers."""

import json

# The archived experiment fixes its own view set even if the renderer changes.
GRID = {
    "range",
    "raised",
    "wide",
    "middle",
    "guide",
    "narrow",
    "far",
    "far25",
    "shutter",
}
REPEAT = {"range", "narrow", "shutter"}


def panel(root, name):
    start, views = {"rows": (0, GRID), "repeat-rows": (52, REPEAT)}[name]
    rows = json.loads((root / "impact-views" / f"{name}.json").read_bytes())
    if len(rows) != 52:
        raise ValueError(f"Incomplete {name} panel")
    records = []
    for index, row in enumerate(rows, start):
        if row["truth"]["seed"] != 14261000 + index or set(row["views"]) != views:
            raise ValueError(f"Incomplete or reordered {name} panel")
        # vision/impact_views.py alternates selected equipment before each capture.
        club = "Driver" if index % 2 == 0 else "7 iron"
        records.append((club, row["views"], row["truth"]))
    return records

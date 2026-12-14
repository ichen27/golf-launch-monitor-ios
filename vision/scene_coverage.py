"""Apply an assigned scene to the detailed camera renderer."""

from vision.curriculum import BAG, GROUNDS, VENUES


def configure(renderer, row, rng):
    from vision.color_scenes import appearance

    mat = appearance(renderer, row["color"], row["light"], rng)
    family = BAG[row["club"]].family
    for key, value in dict(
        venue=1 + VENUES.index(row["venue"]),
        surfaceKind=1 + GROUNDS.index(row["ground"]),
        netDistance=row["net"],
        clutterMode=2 if row["clutter"] else 1,
        shaftLength=row["length"],
        woodScale={"wood": 0.79, "hybrid": 0.67}.get(family, 1.0),
        putter=False,
    ).items():
        renderer.program[key].value = value
    return mat


def cutoff(swing, inside):
    if swing.net is None:
        return 2.5 if inside else float("inf")
    return swing.net or (5.1 if inside else float("inf"))

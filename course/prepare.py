"""Prepare the local UTM metre grid and vector layers. See docs/PEBBLE.md."""

import gzip
import json
from pathlib import Path

import numpy as np
import pyproj
import rasterio
from rasterio.windows import Window
from shapely.geometry import LineString, Point, Polygon, box
from shapely.ops import nearest_points, polygonize, unary_union

root = Path(__file__).parent
raw = root.parent / "private"
data = {
    (e["type"], e["id"]): e
    for name in ["map", "east"]
    for e in json.loads((raw / f"{name}.json").read_text())["elements"]
}
tr = pyproj.Transformer.from_crs(4326, 26910, always_xy=True)
west, north = 593800, 4048200
width, height = 2300, 2200
extent = box(0, 0, width, height)


def project(node):
    x, y = tr.transform(node["lon"], node["lat"])
    return round(x - west, 2), round(north - y, 2)


nodes = {i: project(e) for (k, i), e in data.items() if k == "node"}


def coords(e):
    return [nodes[i] for i in e["nodes"]]


def rings(e, role):
    return unary_union(
        list(
            polygonize(
                [
                    LineString(coords(data["way", m["ref"]]))
                    for m in e["members"]
                    if m["role"] == role and ("way", m["ref"]) in data
                ]
            )
        )
    )


def extract(e):
    if e["type"] == "way":
        return Polygon(coords(e)).buffer(0)
    return rings(e, "outer").difference(rings(e, "inner"))


holes = {}
layers = {k: [] for k in ["fairway", "tee", "bunker", "green"]}
for (kind, i), element in data.items():
    tag = element.get("tags", {})
    g = tag.get("golf")
    if g == "hole" and "dist:gold" in tag:
        holes[int(tag["ref"])] = coords(element)
    if g == "green;fairway":
        g = "fairway"
    if g in layers and kind in ("way", "relation"):
        shape = extract(element).intersection(extent)
        for poly in getattr(shape, "geoms", [shape]):
            if poly.area > 0.5:
                layers[g].append(
                    [list(r.coords) for r in [poly.exterior, *poly.interiors]]
                )
assert sorted(holes) == list(range(1, 19))
# Some OSM ways start at the championship boxes. Pick the closest playable
# point to the published blue yardage on a tee near the opening route.
blue = [
    378,
    509,
    397,
    333,
    189,
    498,
    107,
    416,
    483,
    444,
    370,
    202,
    401,
    559,
    393,
    400,
    182,
    541,
]
for i, path in holes.items():
    route = LineString(path)
    length = blue[i - 1] * 0.9144
    goal = route.interpolate(max(0, route.length - length))
    candidates = [Point(path[0])]
    for ringset in layers["tee"]:
        tee = Polygon(ringset[0], ringset[1:]).buffer(-0.6)
        if tee.is_empty or tee.distance(goal) > 23:
            continue
        candidates.extend([tee.representative_point(), nearest_points(goal, tee)[1]])

    def cost(pt):
        return abs(LineString([pt, *path[1:]]).length - length) + 0.05 * pt.distance(
            goal
        )

    best = min(candidates, key=cost)
    path[0] = (round(best.x, 2), round(best.y, 2))
(root / "layout.json").write_text(
    json.dumps(
        dict(
            width=width,
            height=height,
            paths=[holes[i] for i in sorted(holes)],
            layers=layers,
        ),
        separators=(",", ":"),
    )
    + "\n"
)
with rasterio.open(raw / "dem.tif") as dem:
    assert dem.crs.to_epsg() == 26910
    row, col = dem.index(west + 0.5, north - 0.5)
    z = dem.read(1, window=Window(col, row, width, height))
    # Ocean pixels include voids and a constant tidal surface.
    z = np.where(z < 1.32, 0, z)
    with gzip.GzipFile(root / "height.gz", "wb", mtime=0) as out:
        out.write(np.rint(z * 20).astype("<u2").tobytes())

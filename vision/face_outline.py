"""Compare an observed impact point with a registered, measured face perimeter."""

import math


def _mm(value):
    if type(value) not in (int, float) or not math.isfinite(value):
        raise ValueError("Expected a finite distance in mm")
    return value


def _cross(a, b, p):
    return (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])


def _distance(a, b, p):
    dx, dy = b[0] - a[0], b[1] - a[1]
    projection = dx * (p[0] - a[0]) + dy * (p[1] - a[1])
    if projection <= 0:
        return math.dist(p, a)
    if projection >= dx * dx + dy * dy:
        return math.dist(p, b)
    return abs(_cross(a, b, p)) / math.hypot(dx, dy)


def _perimeter(vertices):
    if not isinstance(vertices, (list, tuple)) or not all(
        isinstance(v, (list, tuple)) and len(v) == 2 for v in vertices
    ):
        raise ValueError("Expected ordered [toe, high] vertices in mm")
    points = [(_mm(x), _mm(y)) for x, y in vertices]
    if points and points[0] == points[-1]:
        points.pop()
    if len(points) < 3 or len(set(points)) != len(points):
        raise ValueError("Need at least three distinct vertices without repeats")
    edges = list(zip(points, points[1:] + points[:1]))
    # Reject boundary touches and backtracking as well as proper crossings.
    for i, (a, b) in enumerate(edges):
        for p in points:
            if p != a and p != b and _distance(a, b, p) == 0:
                raise ValueError("Vertex on another edge")
        for c, d in edges[:i]:
            if (
                _cross(a, b, c) * _cross(a, b, d) < 0
                and _cross(c, d, a) * _cross(c, d, b) < 0
            ):
                raise ValueError("Self-intersecting perimeter")
    return edges


def classify_strike(toe_mm, high_mm, *, head_id=None, outline=None):
    """Classify an observed point, never exclude a shot or change its location.

    Both inputs must already share the same origin and face plane (+toe, +up).
    Match a verified head ID, never a selected club label. The uncertainty band
    includes points on either side within uncertainty_mm of any edge or corner.
    """
    if head_id is None or outline is None or toe_mm is None or high_mm is None:
        return "unknown"
    if not isinstance(head_id, str) or not head_id.strip():
        raise ValueError("Expected a nonempty head ID")
    if not isinstance(outline, dict) or not all(
        isinstance(outline.get(k), str) and outline[k].strip()
        for k in ("head_id", "source")
    ):
        raise ValueError("Face outline requires a head ID and measurement source")
    band = _mm(outline.get("uncertainty_mm"))
    if band < 0:
        raise ValueError("Uncertainty must be nonnegative")
    p = (_mm(toe_mm), _mm(high_mm))
    edges = _perimeter(outline.get("vertices_mm"))
    if outline["head_id"] != head_id:
        return "unknown"
    inside = False
    for a, b in edges:
        if _distance(a, b, p) <= band:
            return "edge"
        # Count crossings to the right. Half-open edges count a vertex once.
        if (a[1] > high_mm) != (b[1] > high_mm) and (_cross(a, b, p) > 0) == (
            b[1] > a[1]
        ):
            inside = not inside
    return "inside" if inside else "outside"

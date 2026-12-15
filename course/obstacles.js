import { ballRadius, yard } from "./scale.js";

// A trunk is an approximate vertical cylinder, not the full width of its crown.
// Anchors and query segments use the same horizontal coordinates, in metres.
const maxRadius = 0.42 + ballRadius;

export function treeStops(anchors) {
  const trees = anchors.map(([x, y, height]) => ({
    x, y, height,
    radius: Math.min(0.42, Math.max(0.12, 0.03 * height)) + ballRadius,
  })).sort((a, b) => a.x - b.x);

  return function obstacle([x, y], [u, v], aboveFrom, aboveTo) {
    // Index once on the first axis. Most short integration steps miss every trunk.
    const left = Math.min(x, u) - maxRadius, right = Math.max(x, u) + maxRadius;
    let lo = 0, hi = trees.length;
    while (lo < hi) {
      const mid = (lo + hi) >>> 1;
      if (trees[mid].x < left) lo = mid + 1;
      else hi = mid;
    }
    const dx = u - x, dy = v - y;
    const length2 = dx * dx + dy * dy;
    let first = null;
    for (let i = lo; i < trees.length && trees[i].x <= right; i++) {
      const tree = trees[i];
      if (tree.y < Math.min(y, v) - tree.radius ||
          tree.y > Math.max(y, v) + tree.radius ||
          Math.min(aboveFrom, aboveTo) > tree.height) continue;

      const a = x - tree.x, b = y - tree.y;
      const outside = a * a + b * b - tree.radius * tree.radius;
      // A previous shot may finish exactly at contact. Let the next shot escape.
      if (outside <= 1e-8 && aboveFrom <= tree.height) continue;

      // Intersect the horizontal sweep interval with the part below the treetop.
      let entry = 0, exit = 1;
      if (length2 > 0) {
        const dot = a * dx + b * dy;
        const discriminant = dot * dot - length2 * outside;
        if (discriminant < 0) continue;
        const span = Math.sqrt(discriminant);
        entry = Math.max(entry, (-dot - span) / length2);
        exit = Math.min(exit, (-dot + span) / length2);
      } else if (outside > 0) continue;
      if (aboveFrom > tree.height) {
        entry = Math.max(entry, (aboveFrom - tree.height) / (aboveFrom - aboveTo));
      } else if (aboveTo > tree.height) {
        exit = Math.min(exit, (tree.height - aboveFrom) / (aboveTo - aboveFrom));
      }
      if (entry <= exit && (first === null || entry < first)) first = entry;
    }
    return first;
  };
}

// Mirror the per-hole grove bounds in Unity/Assets/PebbleWorld.cs.
export function courseTreeStops(anchors, path) {
  const east = path.map(p => p[0]), south = path.map(p => p[1]);
  const left = Math.min(...east) - 160, right = Math.max(...east) + 160;
  const top = Math.min(...south) - 160, bottom = Math.max(...south) + 160;
  return treeStops(anchors.filter(([x, y]) =>
    x >= left && x <= right && y >= top && y <= bottom));
}

// Range art is in right/downrange yards. Flight uses forward/right metres.
export function rangeTreeStops(trees) {
  return treeStops(trees.map(({x, z, h}) => [z * yard, x * yard, h * yard]));
}

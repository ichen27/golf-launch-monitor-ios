import { simulate } from "./physics.js";
import { ballRadius } from "./scale.js";

const range = { surface: () => "fairway", height: () => 0 };
export const settings = {
  wind: 0, bearing: 90, gravity: 9.80665, drag: 100, lift: 100,
  decay: 4, surface: "Fairway", engine: "Dimple",
};
const round = (value) => Number(value.toFixed(7));
export const schema = "arc-lab/test-v1";

export function pack(input, { trace, hang, aim = 0 }, speeds) {
  const path = [];
  const c = Math.cos(aim), s = Math.sin(aim);
  let first, apex = 0;
  for (const [i, [t, x, y, z]] of trace.entries()) {
    const prev = trace[i - 1];
    // A game record can repeat the last integration sample at rest.
    if (prev && t === prev[0] && x === prev[1] && y === prev[2] && z === prev[3]) continue;
    if (i ? round(t) <= path.at(-1)[0] : t !== 0 || x !== 0 || y !== 0)
      throw Error("Invalid trace origin or time");
    if (t === hang) first = path.length;
    // Old iOS traces have positions only. Use interval speed for those.
    const speed = speeds?.[i] ?? (prev
      ? Math.hypot(x - prev[1], y - prev[2], z - prev[3]) / (t - prev[0])
      : input.speed * 0.44704);
    const point = [t, x * c + y * s, y * c - x * s, z - ballRadius, speed].map(round);
    if (!point.every(Number.isFinite) || point[0] > 125 ||
        Math.abs(point[1]) > 20000 || Math.abs(point[2]) > 20000 ||
        point[3] < 0 || point[3] > 10000 || point[4] > 300)
      throw Error("Invalid range sample");
    if (t <= hang && point[3] > (path[apex]?.[3] ?? 0)) apex = path.length;
    path.push(point);
  }
  if (!first || path[0][3] || path[first][3] || path.at(-1)[3])
    throw Error("Expected a complete level range trace");
  if (first < path.length - 1) path.at(-1)[4] = 0;
  return { input, path, first, apex, profile: speeds ? "Dimple calibrated" : "Dimple saved" };
}

export function flight(launch, aero, profile = "Dimple calibrated") {
  const [speed, loft, direction, spin, axis] = launch;
  const input = { speed, loft, direction, spin, axis, ...settings };
  const speeds = [];
  const result = simulate(range, [0, 0], 0, { ...input, aero }, (v) => speeds.push(v));
  return { ...pack(input, result, speeds), profile };
}

// Reference-only prediction. Keep the launch labels out of the other solvers.
export function trackmanFlight({ speed, loft, direction, spin, axis }, aero) {
  return flight([speed, loft, direction, spin, axis], aero, aero ? "Dimple calibrated" : "Dimple range v1");
}

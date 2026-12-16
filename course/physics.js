// Map coordinates are east and south in metres. Flight coordinates are forward, right, up.
import { flight } from "./engine/flight.js";
import { ballRadius, cupRadius, yard, foot } from "./scale.js";
export { yard, foot };
export const rad = Math.PI / 180;
export const pars = [4, 5, 4, 4, 3, 5, 3, 4, 4, 4, 4, 3, 4, 5, 4, 4, 3, 5];
export const blue = [
  378, 509, 397, 333, 189, 498, 107, 416, 483, 444, 370, 202, 401, 559, 393,
  400, 182, 541,
];
export const dist = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1]);
export const angle = (a, b) => Math.atan2(b[1] - a[1], b[0] - a[0]);
export const move = (p, h, d) => [
  p[0] + Math.cos(h) * d,
  p[1] + Math.sin(h) * d,
];
export const inside = ([x, y], ring) => {
  let yes = false;
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    let [a, b] = ring[i],
      [c, d] = ring[j];
    if (b > y !== d > y && x < ((c - a) * (y - b)) / (d - b) + a) yes = !yes;
  }
  return yes;
};
export function makeCourse(data, grid) {
  const { width: w, height: h, paths, layers } = data;
  if (grid.length !== w * h) throw Error("Invalid elevation grid");
  function height([x, y]) {
    x -= 0.5;
    y -= 0.5;
    if (x < 0 || y < 0 || x >= w - 1 || y >= h - 1) return 0;
    let i = Math.floor(x) + Math.floor(y) * w,
      dx = x % 1,
      dy = y % 1;
    return (
      ((grid[i] * (1 - dx) + grid[i + 1] * dx) * (1 - dy) +
        (grid[i + w] * (1 - dx) + grid[i + w + 1] * dx) * dy) /
      20
    );
  }
  const areas = [];
  for (let [name, list] of Object.entries(layers))
    for (let rings of list) {
      let x = rings[0].map((p) => p[0]),
        y = rings[0].map((p) => p[1]);
      areas.unshift({
        name,
        rings,
        l: Math.min(...x),
        r: Math.max(...x),
        t: Math.min(...y),
        b: Math.max(...y),
      });
    }
  function surface(p) {
    let [x, y] = p;
    if (x < 1 || x > w - 2 || y < 1 || y > h - 2) return "out";
    if (height(p) < 1.05) return "water";
    for (let a of areas)
      if (
        x >= a.l &&
        x <= a.r &&
        y >= a.t &&
        y <= a.b &&
        inside(p, a.rings[0]) &&
        !a.rings.slice(1).some((r) => inside(p, r))
      )
        return a.name;
    return "rough";
  }
  return { height, surface, paths, layers, w, h, grid };
}
export function autoPutts(metres) {
  return metres < cupRadius
    ? 0
    : metres < 10 * foot
      ? 1
      : metres <= 65 * foot
        ? 2
        : 3;
}
export const bag = [
  ["Driver", 158, 12, 2650],
  ["3 wood", 145, 13, 3400],
  ["5 wood", 135, 15, 4200],
  ["4 iron", 129, 15, 4600],
  ["5 iron", 121, 16, 5100],
  ["6 iron", 115, 18, 5600],
  ["7 iron", 108, 20, 6300],
  ["8 iron", 101, 22, 7300],
  ["9 iron", 94, 25, 8100],
  ["PW", 86, 28, 8800],
  ["GW", 78, 31, 9100],
  ["SW", 70, 34, 9400],
  ["LW", 59, 38, 9100],
];
// Adapt the game map to the same local metres used by Physics Lab. Retain
// the exact lie for rules and scoring, even when two lies share a material.
const materials = {
  tee: "Fairway", fairway: "Fairway", green: "Green", rough: "Rough",
  bunker: "Bunker", sand: "Bunker",
};

export function simulate(course, start, aim, launch, observeSpeed) {
  const { speed, loft, direction, spin, axis, wind = 0, bearing = 0, altitude = 0, aero } = launch;
  if (
    ![speed, loft, direction, spin, axis, wind, bearing, aim, ...start].every(Number.isFinite) ||
    speed < 1 || speed > 230 || loft <= 0 || loft >= 90 ||
    Math.abs(direction) >= 90 || spin < 0 || spin > 16000 ||
    Math.abs(axis) > 180 || wind < 0 || wind > 50
  ) throw RangeError("Invalid launch conditions");

  const cos = Math.cos(aim), sin = Math.sin(aim);
  const world = (x, y) => [
    start[0] + x * cos - y * sin,
    start[1] + x * sin + y * cos,
  ];
  const base = course.height(start);
  const terrain = {
    height: (x, y) => course.height(world(x, y)) - base,
    surface(x, y) {
      const lie = course.surface(world(x, y));
      return Object.hasOwn(materials, lie) ? materials[lie] : null;
    },
    obstacle: course.obstacle && ((p, q, from, to) =>
      course.obstacle(world(p[0], p[1]), world(q[0], q[1]), from, to)),
  };
  // Wind in game records is an absolute map bearing in radians. The lab
  // uses degrees relative to the target. Never save a private air profile.
  const angle = bearing - aim;
  const options = { aero, wind, altitude, bearing: Math.atan2(Math.sin(angle), Math.cos(angle)) / rad };
  const shot = flight(launch, options, terrain);
  let peak = 0;
  const trace = shot.path.map(([t, x, y, clearance, velocity]) => {
    const point = world(x, y);
    const z = course.height(point) + clearance;
    peak = Math.max(peak, z - base);
    observeSpeed?.(velocity);
    return [t, ...point, z + ballRadius];
  });
  const first = trace[shot.first].slice(1, 3);
  const end = trace.at(-1).slice(1, 3);
  const lie = course.surface(end);
  return {
    engine: "Dimple engine v1", first, end, lie, land: course.surface(first),
    carry: dist(start, first), total: dist(start, end), peak,
    hang: shot.hang, trace, time: shot.rest, penalty: lie === "water" || lie === "out",
  };
}

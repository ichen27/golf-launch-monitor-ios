// Map coordinates are east and south in metres. Flight coordinates are forward, right, up.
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
// [first-hop restitution, horizontal retention, rolling deceleration (m/s²)].
// These are simulation presets. A virtual range cannot identify local turf.
const turf = {
  green: [0.06, 0.81, 1.22],
  fairway: [0.06, 0.8, 1.55],
  tee: [0.06, 0.78, 1.8],
  rough: [0.035, 0.45, 3.8],
  bunker: [0, 0.12, 7.5],
  sand: [0, 0.12, 7.5],
};

// Use speed relative to the local slope. The normal impulse and surviving
// backspin dissipate forward speed once, before the first hop.
export function firstBounce(type, horizontal, down, backspin) {
  const [elastic, retention] = turf[type];
  const tangent = Math.max(0.07 * horizontal, horizontal - 0.42 * down - 0.28 * backspin);
  return [elastic * down, retention * tangent];
}

export function simulate(
  course,
  start,
  aim,
  { speed, loft, direction, spin, axis, wind = 0, bearing = 0, aero = [0.21, 0.18, 0.1, 1.6, 3] },
  observeSpeed,
) {
  // Captures carry the local profile from Swift. Do not persist the private
  // fit in shared course assets or in shot records.
  const bounds = [[0.12, 0.38], [0, 0.55], [0, 0.35], [0.4, 3], [0.25, 10]];
  if (!Array.isArray(aero) || aero.length !== 5 ||
      bounds.some(([lo, hi], i) => !Number.isFinite(aero[i]) || aero[i] < lo || aero[i] > hi))
    throw Error("Invalid flight profile");
  if (
    ![speed, loft, direction, spin, axis, wind, bearing, aim, ...start].every(
      Number.isFinite,
    ) ||
    speed < 1 ||
    speed > 230 ||
    loft <= 0 ||
    loft >= 90 ||
    Math.abs(direction) >= 90 ||
    spin < 0 ||
    spin > 16000 ||
    Math.abs(axis) > 180 ||
    wind < 0 ||
    wind > 50
  )
    throw Error("Invalid launch conditions");
  let h = aim + direction * rad,
    ca = Math.cos(loft * rad),
    sa = Math.sin(loft * rad),
    cs = Math.cos(axis * rad),
    ss = Math.sin(axis * rad);
  let wx = wind * 0.44704 * Math.cos(bearing - h),
    wy = wind * 0.44704 * Math.sin(bearing - h);
  let p = [0, 0, course.height(start) + ballRadius],
    v = [speed * 0.44704 * ca, 0, speed * 0.44704 * sa],
    t = 0,
    dt = 0.01;
  const world = () => move(move(start, h, p[0]), h + Math.PI / 2, p[1]);
  const trace = [],
    base = p[2];
  let highest = base;
  const record = () => {
    trace.push([t, ...world(), p[2]]);
    // Keep the four-column game trace compatible with existing iOS saves.
    observeSpeed?.(Math.hypot(...v));
  };
  record();
  // SwingScope flight.py. Wind changes air-relative velocity.
  const k = (0.5 * 1.184 * Math.PI * ballRadius ** 2) / 0.04593;
  let a = -ss * sa,
    b = -cs,
    c = ss * ca;
  function accel([vx, vy, z], time) {
    let x = vx - wx,
      y = vy - wy,
      u = Math.max(1e-7, Math.hypot(x, y, z)),
      r = Math.min(
        0.6,
        (((spin * Math.PI) / 30) * ballRadius * Math.exp(-0.04 * time)) / u,
      );
    let drag = aero[0] + aero[1] * r + aero[2] / (1 + (u / 28) ** 6),
      lift = (aero[3] * r) / (1 + aero[4] * r);
    return [
      k * u * (lift * (b * z - c * y) - drag * x),
      k * u * (lift * (c * x - a * z) - drag * y),
      k * u * (lift * (a * y - b * x) - drag * z) - 9.80665,
    ];
  }
  const add = (a, b, s) => a.map((x, i) => x + b[i] * s);
  const gap = () => p[2] - course.height(world()) - ballRadius;
  let stopped = false;
  function obstruction(from, before, above, step) {
    if (!course.obstacle) return false;
    const fraction = course.obstacle(from, world(), above, Math.max(0, gap()));
    if (!Number.isFinite(fraction) || fraction < 0 || fraction > 1) return false;
    p = p.map((value, j) => before[j] + fraction * (value - before[j]));
    t += step * fraction;
    const bottom = course.height(world()) + ballRadius;
    // No sideways deflection model. Drop vertically from the contact.
    if (p[2] > bottom + 0.001) {
      record();
      t += Math.sqrt(2 * (p[2] - bottom) / 9.81);
    }
    p[2] = bottom;
    stopped = true;
    return true;
  }
  for (let i = 0; i < 2000; i++) {
    let old = p,
      from = course.obstacle && world(),
      above = gap(),
      mid = add(v, accel(v, t), dt / 2);
    p = add(p, mid, dt);
    v = add(v, accel(mid, t + dt / 2), dt);
    highest = Math.max(highest, p[2]);
    let g = gap();
    if (g <= 0) {
      let fraction = Math.max(0, above) / (Math.max(0, above) - g || 1);
      p = add(old, mid, dt * fraction);
      if (!obstruction(from, old, above, dt * fraction)) t += dt * fraction;
      record();
      break;
    }
    if (obstruction(from, old, above, dt)) {
      record();
      break;
    }
    t += dt;
    if (i % 3 === 0) record();
  }
  const first = world(),
    carry = dist(start, first),
    land = course.surface(first),
    hang = t;
  const backspin = (spin * Math.PI / 30) * ballRadius * Math.exp(-0.04 * hang) * cs;
  let bounced = false, rolling = false;
  for (let i = 0; i < 1600 && !stopped; i++) {
    const pos = world(), type = course.surface(pos);
    // Water and out preserve penalties. Deep rough, dense vegetation, bushes
    // and other non-playable ground stop the ball at the point of entry.
    if (!Object.hasOwn(turf, type)) break;
    const friction = turf[type][2];
    let slope = (theta) =>
      course.height(move(pos, theta, 0.5)) -
      course.height(move(pos, theta, -0.5));
    let sx = slope(h),
      sy = slope(h + Math.PI / 2);
    if (!rolling && gap() < 0.001 && v[2] <= sx * v[0] + sy * v[1]) {
      const horizontal = Math.hypot(v[0], v[1]);
      const down = sx * v[0] + sy * v[1] - v[2];
      const [up, tangent] = bounced
        ? [0, horizontal * 0.8]
        : firstBounce(type, horizontal, down, backspin);
      const factor = Math.min(1, tangent / Math.max(1e-9, horizontal));
      v[0] *= factor;
      v[1] *= factor;
      v[2] = up + sx * v[0] + sy * v[1];
      bounced = true;
      rolling = up < 0.65;
    }
    let step = 0.02;
    if (rolling) {
      v[0] -= sx * 6.5 * step;
      v[1] -= sy * 6.5 * step;
      let u = Math.hypot(v[0], v[1]);
      if (u < 0.12 + friction * step) break;
      let loss = Math.max(0, 1 - ((friction + 0.025 * u * u) * step) / u);
      v[0] *= loss;
      v[1] *= loss;
      v[2] = 0;
    } else v[2] -= 9.81 * step;
    const before = p, above = Math.max(0, gap());
    p = add(p, v, step);
    if (obstruction(pos, before, above, step)) break;
    t += step;
    let floor = course.height(world()) + ballRadius;
    p[2] = rolling ? floor : Math.max(p[2], floor);
    if (i % 2 === 0) record();
  }
  record();
  let end = world(),
    lie = course.surface(end);
  return {
    first,
    end,
    lie,
    land,
    carry,
    total: dist(start, end),
    peak: highest - base,
    hang,
    trace,
    time: t,
    penalty: ["water", "out"].includes(lie),
  };
}

// Right-handed shot inputs, forward / right / up in SI. This lab solver
// deliberately does not replace the scoring integrator in course/physics.js.
import { rad, yard } from "../physics.js";
import { ballRadius as R } from "../scale.js";

export const surfaces = ["Fairway", "Green", "Rough", "Bunker"];
// Normal restitution, impact friction, rolling resistance (m/s²).
const turf = [
  [0.24, 0.29, 1.55],
  [0.2, 0.35, 1.22],
  [0.12, 0.51, 3.8],
  [0.04, 0.68, 7.5],
];
const mass = 0.04593,
  inertia = 0.4 * mass * R * R,
  g = 9.80665;
export const weatherControls = [
  ["temperature", "Temperature", "°C", 0, 50, 1, 20],
  ["altitude", "Elevation", "m", -400, 4500, 50, 0],
  ["pressure", "Station pressure · 0 auto", "hPa", 0, 1100, 1, 0],
  ["humidity", "Humidity", "%", 0, 100, 1, 50],
  ["wind", "Wind at 10 m", "mph", 0, 35, 1, 0],
  ["bearing", "Wind toward", "°", -180, 180, 5, 90],
  ["shear", "Wind shear", "", 0, 0.5, 0.01, 0.14],
  ["drag", "Drag", "%", 30, 150, 1, 100],
  ["lift", "Lift", "%", 0, 150, 1, 100],
  ["decay", "Spin decay", "%/s", 0, 12, 0.1, 4],
  ["grade", "Uphill grade", "%", -8, 8, 0.1, 0],
  ["crossGrade", "Rise to right", "%", -8, 8, 0.1, 0],
  ["firmness", "Turf firmness", "%", 25, 175, 5, 100],
  ["wetness", "Turf water", "%", 0, 100, 5, 0],
].map(([key, label, unit, min, max, step, value]) => ({
  key,
  label,
  unit,
  min,
  max,
  step,
  default: value,
}));

export function normalize(controls, raw = {}) {
  const settings = {};
  for (const c of controls) {
    const v = raw[c.key] === undefined ? c.default : raw[c.key];
    if (!Number.isFinite(v) || v < c.min || v > c.max)
      throw RangeError("Check " + c.label);
    settings[c.key] = v;
  }
  return settings;
}

export function atmosphere(e) {
  if (e.pressure && e.pressure < 500)
    throw RangeError("Use 0 for automatic pressure or 500–1100 hPa.");
  const pressure =
    e.pressure || 1013.25 * (1 - 2.25577e-5 * e.altitude) ** 5.25588;
  const vapor =
    (6.108 *
      Math.exp((17.27 * e.temperature) / (e.temperature + 237.3)) *
      e.humidity) /
    100;
  const density =
    (100 * ((pressure - vapor) / 287.05 + vapor / 461.5)) /
    (273.15 + e.temperature);
  return { pressure, density };
}
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const add = (a, b, k = 1) => a.map((x, i) => x + k * b[i]);
const scale = (a, k) => a.map((x) => x * k);
const norm = (a) => Math.hypot(...a);
const cross = ([a, b, c], [x, y, z]) => [
  b * z - c * y,
  c * x - a * z,
  a * y - b * x,
];

// Integrate world velocity and spin. A signed plane defines contact and
// slope acceleration. The Unity replay consumes vertical clearance above grade.
export function flight(launch, options = {}) {
  const e = normalize(weatherControls, options);
  const surface = options.surface ?? "Fairway";
  const material = turf[surfaces.indexOf(surface)];
  if (!material) throw RangeError("Unknown surface");
  const { speed, loft, direction, spin, axis } = launch;
  if (
    ![speed, loft, direction, spin, axis].every(Number.isFinite) ||
    speed <= 0 ||
    speed > 300 ||
    loft <= 0 ||
    loft >= 90 ||
    Math.abs(direction) >= 90 ||
    spin < 0 ||
    spin > 30000 ||
    Math.abs(axis) > 180
  )
    throw RangeError("Launch outside the forward flight model");
  const air = atmosphere(e),
    c = Math.cos(direction * rad),
    s = Math.sin(direction * rad);
  const up = [-e.grade / 100, -e.crossGrade / 100, 1],
    normal = scale(up, 1 / norm(up));
  const height = (p) => dot(p, up);
  const u = loft * rad,
    a = axis * rad;
  const along = [c * Math.cos(u), s * Math.cos(u), Math.sin(u)];
  const right = [-s, c, 0];
  const spinDirection = add(
    scale(right, -Math.cos(a)),
    cross(along, right),
    Math.sin(a),
  );
  const wind = scale(
    [Math.cos(e.bearing * rad), Math.sin(e.bearing * rad), 0],
    e.wind * 0.44704,
  );
  const k = (0.5 * air.density * Math.PI * R * R) / mass;
  const gravity = [0, 0, -g],
    gravityPlane = add(gravity, normal, -dot(gravity, normal));
  const [bounce, mu, rolling] = material,
    water = e.wetness / 100;
  const dragRoll = rolling * (1 + 0.8 * water) * Math.sqrt(100 / e.firmness);
  const decay = e.decay / 100;
  function acceleration(v, p, w) {
    const rel = add(
      v,
      wind,
      -((Math.max(R, Math.min(100, height(p))) / 10) ** e.shear),
    );
    const speed = norm(rel),
      rotation = norm(w);
    const ratio = Math.min(0.6, (R * rotation) / Math.max(1e-7, speed));
    const cd =
      ((0.21 + 0.18 * ratio + 0.1 / (1 + (speed / 28) ** 6)) * e.drag) / 100;
    const cl = (((1.6 * ratio) / (1 + 3 * ratio)) * e.lift) / 100;
    const force = add(
      scale(rel, -cd),
      cross(w, rel),
      cl / Math.max(1e-8, rotation),
    );
    return add(gravity, force, k * speed);
  }
  let p = [0, 0, 0],
    v = scale(along, speed * 0.44704),
    w = scale(spinDirection, (spin * Math.PI) / 30),
    time = 0;
  if (dot(v, normal) <= 0)
    throw RangeError(
      "Launch intersects rising terrain. Reduce grade or increase loft.",
    );
  const path = [],
    contacts = [];
  let first = -1,
    apex = 0,
    mode = "flight";
  const record = () => {
    const z = height(p);
    const row = [time, p[0], p[1], Math.max(0, z), norm(v)];
    if (time === path.at(-1)?.[0]) path.pop();
    path.push(row);
    if (first < 0 && row[3] > path[apex][3]) apex = path.length - 1;
  };
  record();
  const energy = () => 0.5 * (mass * dot(v, v) + inertia * dot(w, w));
  const radius = scale(normal, -R);
  let rollStart;
  for (let i = 0; i < 9000; i++) {
    if (mode === "flight") {
      let dt = Math.min(0.005, time === 0 ? dot(v, normal) / g : 0.005);
      const half = add(v, acceleration(v, p, w), dt / 2);
      const acc = acceleration(
        half,
        add(p, v, dt / 2),
        scale(w, Math.exp((-decay * dt) / 2)),
      );
      const next = add(p, half, dt);
      const hit = height(next) <= 0;
      if (hit) dt *= height(p) / Math.max(1e-15, height(p) - height(next));
      p = add(p, half, dt);
      time += dt;
      v = add(v, acc, dt);
      w = scale(w, Math.exp(-decay * dt));
      if (!hit) {
        if (i % 2 === 0 || (v[2] <= 0 && v[2] - acc[2] * dt > 0)) record();
        continue;
      }
      p[2] -= height(p);
      record();
      path.at(-1)[3] = 0;
      if (first < 0) first = path.length - 1;
      const before = energy(),
        down = -dot(v, normal);
      if (down < 0) throw Error("Contact time did not converge");
      const restitution =
        bounce * Math.sqrt(e.firmness / 100) * (1 - 0.45 * water);
      const lift = down * restitution;
      const rebound = lift > 0.35 && contacts.length < 6 ? lift : 0;
      const jn = mass * (down + rebound);
      const slip = add(add(v, normal, down), cross(w, radius));
      const jt = scale(
        slip,
        -Math.min(
          mass / 3.5,
          (mu * (1 - 0.55 * water) * jn) / Math.max(1e-9, norm(slip)),
        ),
      );
      v = add(add(v, normal, jn / mass), jt, 1 / mass);
      w = add(w, cross(radius, jt), 1 / inertia);
      // Deformation of the landing patch removes translational energy.
      // Empirical loss, separate from the friction impulse that changes spin.
      const plough = !contacts.length
        ? Math.min(
            0.75,
            ((down * 0.018 * (1 + water * 0.5) * 100) / e.firmness) *
              [1, 1.25, 1.6, 2.5][surfaces.indexOf(surface)],
          )
        : 0;
      const tangent = add(v, normal, -dot(v, normal));
      v = add(v, tangent, -plough);
      contacts.push({
        ploughNs: mass * norm(tangent) * plough,
        time,
        normalNs: jn,
        shearNs: norm(jt),
        lostJ: before - energy(),
        spinRpm: (norm(w) * 30) / Math.PI,
      });
      if (rebound) continue;
      mode = "skid";
    } else {
      const dt = 0.01,
        old = v;
      v = add(v, gravityPlane, dt);
      if (mode === "skid") {
        const slip = add(v, cross(w, radius));
        const max = mass * mu * (1 - 0.55 * water) * g * dt;
        const needed = (norm(slip) * mass) / 3.5;
        const jt = scale(
          slip,
          -Math.min(max, needed) / Math.max(1e-12, norm(slip)),
        );
        v = add(v, jt, 1 / mass);
        w = add(w, cross(radius, jt), 1 / inertia);
        if (needed <= max) {
          mode = "roll";
          rollStart = time;
        }
      } else {
        v = add(v, gravityPlane, (-dt * 2) / 7);
        const speed = norm(v);
        v = scale(
          v,
          Math.max(
            0,
            1 -
              ((dragRoll + 0.025 * speed * speed) * dt) /
                Math.max(speed, 1e-10),
          ),
        );
        w = scale(cross(normal, v), 1 / R);
      }
      p = add(p, add(v, old), dt / 2);
      p[2] -= height(p);
      time += dt;
      if (mode === "roll" && norm(v) < 1e-5) {
        v = [0, 0, 0];
        record();
        break;
      }
      if (i % 3 === 0) record();
    }
  }
  if (first < 1 || norm(v) > 1e-5)
    throw RangeError(
      "No rest within simulation horizon. Reduce slope or wind.",
    );
  const distance = (q) => Math.hypot(q[1], q[2]) / yard;
  return {
    path,
    first,
    apex,
    contacts,
    air,
    carry: distance(path[first]),
    offline: path[first][2] / yard,
    total: distance(path.at(-1)),
    hang: path[first][0],
    rollStart,
    rest: time,
    peak: path[apex][3],
    elevation: p[2],
  };
}

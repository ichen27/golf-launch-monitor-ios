// Research only. SI in the local right-handed basis [face normal, left, up].
// Depth and principal moments are illustrative priors, not equipment data.
import { ballRadius } from "../scale.js";
import { rad } from "../physics.js";
import { profiles, validateDelivery } from "./impact.js";

export const heads = {
  Driver: { depth: 0.04, inertia: [0.00032, 0.00029, 0.00045] },
  "7 iron": { depth: 0.008, inertia: [0.00027, 0.00009, 0.00025] },
};
export const contactModel = {
  ballMass: 0.04593,
  ballRadius,
  restitution: 0.8,
  grip: 0.78,
  friction: 0.23,
};
const mph = 0.44704;
const dot = (a, b) => a.reduce((sum, x, i) => sum + x * b[i], 0);
const cross = ([x, y, z], [a, b, c]) => [
  y * c - z * b,
  z * a - x * c,
  x * b - y * a,
];
const times = (a, k) => a.map((x) => x * k);
const add = (a, b) => a.map((x, i) => x + b[i]);
const norm = (a) => Math.hypot(...a);
const dir = (yaw, pitch) => [
  Math.cos(pitch * rad) * Math.cos(yaw * rad),
  -Math.cos(pitch * rad) * Math.sin(yaw * rad),
  Math.sin(pitch * rad),
];
const triple = (a) =>
  Array.isArray(a) &&
  a.length === 3 &&
  [0, 1, 2].every((i) => Number.isFinite(a[i]));

// K maps an impulse on the ball to a decrease in relative contact velocity.
// Eliminate the normal component so clipping friction preserves restitution.
function impulse(g, K, { restitution, grip, friction }) {
  const [[a, b, c], [, d, e], [, , f]] = K;
  const j0 = ((1 + restitution) * g[0]) / a;
  const x = g[1] - b * j0,
    y = g[2] - c * j0;
  const A = d - (b * b) / a,
    B = e - (b * c) / a,
    C = f - (c * c) / a;
  const det = A * C - B * B;
  const l = (grip * (C * x - B * y)) / det,
    u = (grip * (A * y - B * x)) / det;
  const change = (b * l + c * u) / a;
  const length = Math.hypot(l, u);
  const capped = length > friction * (j0 - change);
  const k = capped ? (friction * j0) / (length + friction * change) : 1;
  return { j: [j0 - k * change, k * l, k * u], capped };
}

export function faceBasis(face, loft) {
  const normal = dir(face, loft),
    left = dir(face - 90, 0);
  return [normal, left, cross(normal, left)];
}

// Single instantaneous impact against a stationary, uniform sphere.
// omega is pre-impact head angular velocity in the local basis, rad/s.
export function freeHead(input, options = {}, catalog) {
  validateDelivery(input, catalog);
  // Additional clubs require an explicit mass, depth and three moments.
  if (!Object.hasOwn(heads, input.club) && options.mass === undefined)
    throw Error("Unsupported club");
  const {
    mass = profiles[input.club][0],
    depth,
    inertia,
    restitution,
    grip,
    friction,
    omega = [0, 0, 0],
  } = { ...heads[input.club], ...contactModel, ...options };
  if (
    !Number.isFinite(mass) ||
    mass <= 0 ||
    !Number.isFinite(depth) ||
    depth < 0 ||
    !triple(inertia) ||
    inertia.some(
      (i) => i <= 0 || 2 * i > inertia[0] + inertia[1] + inertia[2],
    ) ||
    ![restitution, grip].every((x) => Number.isFinite(x) && x >= 0 && x <= 1) ||
    !Number.isFinite(friction) ||
    friction < 0 ||
    !triple(omega)
  )
    throw Error("Invalid contact parameters");

  const { face, loft, path, attack, speed, side, height } = input;
  const basis = faceBasis(face, loft);
  const world = (v) => basis.map((axis, i) => times(axis, v[i])).reduce(add);
  const v = basis.map((axis) => speed * mph * dot(axis, dir(path, attack)));
  const h = [depth, -side / 1000, height / 1000],
    b = [-ballRadius, 0, 0];
  const m = mass,
    ball = contactModel.ballMass;
  const I = 0.4 * ball * ballRadius ** 2;
  const headSpin = (j) => cross(h, j).map((x, i) => x / inertia[i]);
  const ballSpin = (j) => times(cross(b, j), 1 / I);
  const relative = add(v, cross(omega, h));
  if (relative[0] <= 0) throw Error("Separating contact");
  const response = (j) =>
    add(
      times(j, 1 / m + 1 / ball),
      add(cross(headSpin(j), h), cross(ballSpin(j), b)),
    );
  // Symmetry makes each column of the response matrix its corresponding row.
  const K = [
    [1, 0, 0],
    [0, 1, 0],
    [0, 0, 1],
  ].map(response);
  const { j, capped } = impulse(relative, K, { restitution, grip, friction });
  const headV = add(v, times(j, -1 / m)),
    headW = add(omega, times(headSpin(j), -1));
  const ballV = times(j, 1 / ball),
    ballW = ballSpin(j);
  const angular = (w) => w.map((x, i) => x * inertia[i]);
  const headEnergy = (u, w) => (m * dot(u, u) + dot(w, angular(w))) / 2;
  const before = headEnergy(v, omega);
  const after =
    headEnergy(headV, headW) +
    (ball * dot(ballV, ballV) + I * dot(ballW, ballW)) / 2;
  // Compute conservation errors from the final states, about the contact point.
  const dp = times(add(headV, times(v, -1)), m),
    p = times(ballV, ball);
  const dL = add(angular(add(headW, times(omega, -1))), times(ballW, I));
  const separation = add(
    add(ballV, cross(ballW, b)),
    times(add(headV, cross(headW, h)), -1),
  );
  const balance = {
    before,
    after,
    loss: before - after,
    momentum: norm(add(dp, p)),
    angularMomentum: norm(add(dL, times(add(cross(h, dp), cross(b, p)), -1))),
    restitution: Math.abs(separation[0] - restitution * relative[0]),
  };
  if (
    !Object.values(balance).every(Number.isFinite) ||
    j[0] <= 0 ||
    balance.loss < -1e-8 ||
    balance.momentum > 1e-8 ||
    balance.angularMomentum > 1e-8 ||
    balance.restitution > 1e-8
  )
    throw Error("Invalid collision balance");

  const velocity = world(ballV),
    spin = world(ballW);
  const direction = Math.atan2(-velocity[1], velocity[0]) / rad;
  const lateral = dir(direction - 90, 0);
  const up = cross(times(velocity, 1 / norm(velocity)), lateral);
  const launch = {
    club: input.club,
    speed: norm(velocity) / mph,
    loft: Math.atan2(velocity[2], Math.hypot(...velocity.slice(0, 2))) / rad,
    direction,
    spin: (norm(spin) * 30) / Math.PI,
    axis:
      norm(spin) < 1e-8
        ? 0
        : Math.atan2(-dot(spin, up), -dot(spin, lateral)) / rad,
  };
  return {
    launch,
    balance,
    basis,
    impulse: j,
    capped,
    headArm: h,
    ballArm: b,
    incoming: { v, omega },
    head: { v: headV, omega: headW },
    ball: { v: ballV, omega: ballW },
  };
}

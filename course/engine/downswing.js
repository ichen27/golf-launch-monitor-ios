// A reduced downswing in a 60° plane. Absolute segment angles are measured
// from the downward radius. Joint torques act on adjacent bodies in pairs.
// All internal quantities are in SI, and radians are dimensionless.
const tau = 2 * Math.PI;
const gravity = 9.80665;
export const swingTilt = Math.PI / 3;
export const armLength = 0.67; // shoulder to grip
const pulse = (t, onset, duration) => {
  const u = (t - onset) / duration;
  return u > 0 && u < 1 ? Math.sin(Math.PI * u) ** 2 : 0;
};

function step(f, t, y, h) {
  const advance = (rate, dt) => y.map((v, i) => v + dt * rate[i]);
  const a = f(t, y);
  const b = f(t + h / 2, advance(a, h / 2));
  const c = f(t + h / 2, advance(b, h / 2));
  const d = f(t + h, advance(c, h));
  return y.map((v, i) => v + (h / 6) * (a[i] + 2 * b[i] + 2 * c[i] + d[i]));
}

export function downswing(
  options,
  equipment,
  chip = false,
  dt = 0.0005,
  record,
) {
  const { length: L, mass, shaftMass, inertia } = equipment;
  const {
    shaftHz,
    twistHz,
    damping,
    groundForce,
    trunkTorque,
    armTorque,
    wristTorque,
    release,
  } = options;
  const tilt = swingTilt,
    R = armLength;
  const IP = 1.1,
    IT = 1.9,
    IW = 0.035;
  const IA = 1.2 + (mass + shaftMass) * R ** 2;
  const IS = (mass + shaftMass / 3) * L ** 2 + inertia[1];
  const coupling = (mass + shaftMass / 2) * R * L;
  const gArm = (3.3 + mass + shaftMass) * R * gravity * Math.sin(tilt);
  const gHead = (mass + shaftMass / 2) * L * gravity * Math.sin(tilt);
  const shaftRate = tau * shaftHz;
  const kBend = IS * shaftRate ** 2,
    cBend = 2 * damping * IS * shaftRate;
  const torsion = tau * twistHz;
  const effort = chip ? 0.61 : 1;
  // A short chip reduces both the range of motion and active torque.
  const start = chip
    ? [-0.21, -0.42, -0.81, -1.18, -1.18]
    : [-0.68, -1.21, -1.95, -3.57, -3.57];
  const initial = [...start, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
  const footCouple = groundForce * 0.39 * effort;
  const duration = chip ? 0.79 : 1;
  function rates(t, y) {
    const [p, b, a, w, s, vp, vb, va, vw, vs, droop, vd, twist, vt] = y;
    const u = t / duration;
    const ground = footCouple * pulse(u, 0, 0.2);
    const spine =
      trunkTorque * effort * pulse(u, 0.034, 0.21) +
      84 * (p - b) -
      10 * (vb - vp);
    const shoulder =
      armTorque * effort * pulse(u, 0.085, 0.18) + 35 * (b - a) - 4 * (va - vb);
    const grip =
      wristTorque * effort * pulse(u, release / 1000, 0.14) +
      6 * (a - w) -
      0.35 * (vw - va);
    const bend = kBend * (w - s) + cBend * (vw - vs);
    // Solve both rows of M(q) q'' + C(q,q') + G(q) = applied moments.
    // The head and distributed shaft move with the grip as well as about it.
    const c = coupling * Math.cos(a - s);
    const h = coupling * Math.sin(a - s);
    const arm = shoulder - grip - gArm * Math.sin(a) - h * vs ** 2;
    const club = bend - gHead * Math.sin(s) + h * va ** 2;
    const determinant = IA * IS - c * c;
    const aa = (IS * arm - c * club) / determinant;
    const as = (IA * club - c * arm) / determinant;
    const ap = (ground - spine - 1.7 * vp) / IP;
    const ab = (spine - shoulder - 1.1 * vb) / IT;
    const aw = (grip - bend) / IW;
    // Small orthogonal responses on the primary motion. Centrifugal
    // stiffening resists droop. The offset head loads the shaft in twist.
    const lateral = gravity * Math.cos(tilt) + 0.1 * R * ab;
    const ad =
      lateral / L -
      (shaftRate ** 2 + vs ** 2) * droop -
      2 * damping * shaftRate * vd;
    const transverse =
      L * as + R * (aa * Math.cos(a - s) - va ** 2 * Math.sin(a - s));
    const at =
      (mass * 0.024 * transverse) / inertia[2] -
      torsion ** 2 * twist -
      2 * damping * torsion * vt;
    // Net work on the in-plane links; includes damping and passive torques.
    const power =
      ground * vp +
      spine * (vb - vp) +
      shoulder * (va - vb) +
      grip * (vw - va) +
      bend * (vs - vw) -
      1.7 * vp ** 2 -
      1.1 * vb ** 2;
    return [vp, vb, va, vw, vs, ap, ab, aa, aw, as, vd, ad, vt, at, power];
  }
  if (!Number.isFinite(dt) || dt < 0.00005 || dt > 0.001)
    throw RangeError("Invalid downswing timestep");
  let t = 0,
    y = initial;
  record?.(t, y.slice());
  while (t < 0.55) {
    const next = step(rates, t, y, dt);
    if (next[4] >= 0) {
      // Locate the downward shaft crossing, independent of the output clock.
      let lo = 0,
        hi = dt;
      for (let k = 0; k < 22; k++) {
        const mid = (lo + hi) / 2;
        if (step(rates, t, y, mid)[4] >= 0) hi = mid;
        else lo = mid;
      }
      y = step(rates, t, y, hi);
      t += hi;
      record?.(t, y.slice());
      break;
    }
    t += dt;
    y = next;
    record?.(t, y.slice());
  }
  if (!y.every(Number.isFinite) || y[4] < 0 || y[9] <= 0)
    throw Error(
      "Swing did not reach the ball. Increase drive or release sooner.",
    );
  const [, , a, w, s, vp, vb, va, vw, vs, droop, vd, twist, vt, work] = y;
  const energy =
    0.5 *
      (IP * vp ** 2 +
        IT * vb ** 2 +
        IA * va ** 2 +
        IW * vw ** 2 +
        IS * vs ** 2) +
    coupling * Math.cos(a - s) * va * vs +
    gArm * (Math.cos(start[2]) - Math.cos(a)) +
    gHead * (Math.cos(start[4]) - Math.cos(s));
  const forward = R * va * Math.cos(a) + L * vs;
  const rising = R * va * Math.sin(a);
  const normal = L * vd;
  const toDegrees = 360 / tau;
  const left = rising * Math.cos(tilt) + normal * Math.sin(tilt);
  return {
    speedMps: Math.hypot(forward, rising, normal),
    riseDeg:
      Math.atan2(
        rising * Math.sin(tilt) - normal * Math.cos(tilt),
        Math.hypot(forward, left),
      ) * toDegrees,
    pathDeg: Math.atan2(-left, forward) * toDegrees,
    leadDeg: (s - w) * toDegrees,
    droopDeg: droop * toDegrees,
    twistDeg: twist * toDegrees,
    twistRate: vt,
    swingMs: t * 1000,
    groundTorqueNm: footCouple,
    pelvisRadS: vp,
    trunkRadS: vb,
    armsRadS: va,
    wristRadS: vw,
    shaftRadS: vs,
    gripSpeedMps: R * Math.abs(va),
    leadMm: 1000 * L * Math.sin(s - w),
    droopMm: 1000 * L * droop,
    workJ: work,
    workErrorJ: Math.abs(energy - work),
  };
}

// Research model. Parameters are illustrative and use SI inside each stage.
import { profiles, validateDelivery } from "../range/impact.js";
import { freeHead, heads, contactModel, faceBasis } from "../range/freeHead.js";
import { rad } from "../physics.js";
import { armLength, downswing, swingTilt } from "./downswing.js";

const mph = 0.44704;
const parameter = (key, label, unit, min, max, step, value) => ({
  key,
  label,
  unit,
  min,
  max,
  step,
  default: value,
});
export const controls = [
  parameter("body", "Torque-driven swing", "", 0, 1, 1, 0),
  parameter("groundForce", "Foot shear per foot", "N", 450, 1200, 10, 950),
  parameter("trunkTorque", "Trunk torque", "N·m", 95, 330, 5, 255),
  parameter("armTorque", "Shoulder torque", "N·m", 75, 275, 5, 195),
  parameter("wristTorque", "Wrist torque", "N·m", 5, 65, 1, 47),
  parameter("release", "Wrist release onset", "ms", 70, 225, 5, 155),
  parameter("shaftHz", "Shaft bending", "Hz", 4, 11, 0.25, 7),
  parameter("twistHz", "Shaft torsion", "Hz", 35, 95, 1, 60),
  parameter("damping", "Shaft damping", "%", 3, 30, 1, 12),
  parameter("headMassScale", "Head mass", "%", 80, 120, 1, 100),
  parameter("moiScale", "Head inertia", "%", 60, 150, 1, 100),
  parameter("core", "Core stiffness", "%", 60, 150, 1, 100),
  parameter("cover", "Cover stiffness", "%", 60, 150, 1, 100),
  parameter("moisture", "Face moisture", "%", 0, 100, 1, 0),
  parameter("grass", "Grass in contact", "mm", 0, 30, 0.5, 0),
  parameter("depth", "Sole entry depth", "mm", 0, 18, 0.5, 0),
  parameter("bounce", "Sole bounce", "°", 0, 18, 0.5, 7),
];
export const defaults = Object.freeze(
  Object.fromEntries(controls.map((c) => [c.key, c.default])),
);

function settings(raw) {
  if (!raw || typeof raw !== "object" || Array.isArray(raw))
    throw TypeError("Expected mechanics options");
  for (const key of Object.keys(raw))
    if (!Object.hasOwn(defaults, key))
      throw Error("Unknown mechanics option: " + key);
  const o = { ...defaults, ...raw };
  for (const { key, label, min, max } of controls) {
    const x = o[key];
    if (
      !Number.isFinite(x) ||
      x < min ||
      x > max ||
      (key === "body" && !Number.isInteger(x))
    )
      throw RangeError("Check " + label);
  }
  return { ...o, damping: o.damping / 100 };
}
const aliases = {
  "Pitching wedge": "PW",
  "Gap wedge": "GW",
  "Sand wedge": "SW",
  "Lob wedge": "LW",
};
function profile(name, options) {
  if (typeof name !== "string") throw Error("Unknown club");
  const club = Object.hasOwn(aliases, name)
    ? aliases[name]
    : name.replace(" Iron", " iron").replace(" Wood", " wood");
  if (!Object.hasOwn(profiles, club)) throw Error("Unknown club");
  const driver = club === "Driver",
    wood = driver || club.endsWith("wood"),
    iron = club.endsWith("iron");
  const prior = wood ? heads.Driver : heads["7 iron"];
  const mass = (profiles[club][0] * options.headMassScale) / 100;
  const inertia = prior.inertia.map(
    (i) =>
      (i *
        (mass / profiles[wood ? "Driver" : "7 iron"][0]) *
        options.moiScale) /
      100,
  );
  const length = driver
    ? 1.05
    : wood
      ? club === "3 wood"
        ? 0.985
        : 0.965
      : iron
        ? 0.85 + (7 - Number(club[0])) * 0.0127
        : 0.8;
  return {
    club,
    mass,
    inertia,
    length,
    wood,
    depth: driver ? 0.04 : wood ? 0.03 : iron ? 0.008 : 0.006,
    shaftMass: wood ? 0.067 : iron ? 0.095 : 0.11,
    soleWidth: wood ? 0.04 : iron ? 0.022 : 0.026,
    groove: wood ? 0.18 : iron ? 0.55 : 0.75,
    faceStiffness: driver ? 7e6 : wood ? 9e6 : 16e6,
  };
}

const bulge = (side) => Math.atan(side / 310) / rad;
const roll = (height) => Math.atan(height / 330) / rad;

// Convert local monitor angles to simulator center angles. The local patch
// will be resolved exactly once when mechanics() processes the delivery.
export function centerFromLocal(delivery) {
  if (!profile(delivery.club, defaults).wood) return { ...delivery };
  return {
    ...delivery,
    face: delivery.face - bulge(delivery.side),
    dynamicLoft: delivery.dynamicLoft - roll(delivery.height),
  };
}

// Delivery models trained on local strike angles consume this conversion.
export function localFromCenter(delivery) {
  if (!profile(delivery.club, defaults).wood) return { ...delivery };
  return {
    ...delivery,
    face: delivery.face + bulge(delivery.side),
    dynamicLoft: delivery.dynamicLoft + roll(delivery.height),
  };
}
function check(d, club, catalog) {
  const raw = {
    club,
    speed: d.clubSpeed,
    loft: d.dynamicLoft,
    face: d.face,
    path: d.path,
    attack: d.attack,
    side: d.side,
    height: d.height,
  };
  validateDelivery(raw, catalog);
  return raw;
}

// Sole before ball. Integrate mean soil resistance over a short entry path.
// Bounce redirects part of the cutting load upward, at fixed residual energy.
function turf(d, o, head) {
  if (o.depth === 0 && o.grass === 0)
    return { delivery: { ...d }, turfLossJ: 0 };
  const v = d.clubSpeed * mph;
  const cut = o.depth / 1000;
  const lift = Math.sin(o.bounce * rad);
  const engaged = Math.max(0, cut - 0.5 * head.soleWidth * lift);
  const length = Math.min(
    0.08,
    cut / (0.15 + Math.abs(Math.sin(d.attack * rad))),
  );
  const drag = 11000 * engaged + 2600 * cut;
  const work = length * drag + o.grass * 0.028;
  const square = v * v - (2 * work) / head.mass;
  if (square <= 0) throw Error("Club stopped in the turf before impact");
  const deflect =
    ((16000 * lift * cut + 2400 * cut) * length) / (head.mass * v * v);
  const attack = d.attack + Math.atan(deflect) / rad;
  return {
    delivery: { ...d, clubSpeed: Math.sqrt(square) / mph, attack },
    turfLossJ: work,
  };
}

// Four series compliances store energy at a common load. The effective
// Kelvin–Voigt element separates when its normal force first reaches zero.
function compression(d, head, o, omega) {
  const side = d.side / 1000,
    height = d.height / 1000;
  const reduced =
    1 /
    (1 / head.mass +
      1 / contactModel.ballMass +
      side ** 2 / head.inertia[2] +
      height ** 2 / head.inertia[1]);
  const normal =
    d.speed *
      mph *
      (Math.cos((d.face - d.path) * rad) *
        Math.cos(d.attack * rad) *
        Math.cos(d.loft * rad) +
        Math.sin(d.attack * rad) * Math.sin(d.loft * rad)) +
    omega[1] * height +
    omega[2] * side;
  if (normal <= 0) throw Error("No approach to the club face");
  const compliance = [
    1 / ((2.5e6 * o.core) / 100),
    1 / 8e6,
    1 / ((10e6 * o.cover) / 100),
    1 / head.faceStiffness,
  ];
  const total = compliance.reduce((a, b) => a + b, 0);
  const rate = 1 / Math.sqrt(total * reduced);
  const losses = [0.053 + 0.00055 * normal, 0.055, 0.092, 0.032];
  const zeta = compliance.reduce((v, c, i) => v + c * losses[i], 0) / total;
  const peak = Math.acos(zeta) / (rate * Math.sqrt(1 - zeta ** 2));
  const restitution = Math.exp(-2 * zeta * rate * peak);
  const compressionMm = (1000 * normal * Math.sqrt(restitution)) / rate;
  const [coreMm, mantleMm, coverMm, faceMm] = compliance.map(
    (c) => (compressionMm * c) / total,
  );
  return {
    restitution,
    compressionMm,
    coreMm,
    mantleMm,
    coverMm,
    faceMm,
    contactUs: 2e6 * peak,
  };
}

function prepare(input, options, catalog) {
  const o = settings(options);
  // The camera study prescribes delivery directly. Its head priors do not
  // support the torque model, turf cutting or user-adjustable masses.
  let head;
  if (catalog) {
    if (typeof input.club !== "string" || !Object.hasOwn(catalog, input.club))
      throw Error("Unknown training club");
    if (o.body || o.depth || o.headMassScale !== 100 || o.moiScale !== 100)
      throw Error("Use a prescribed training delivery and unmodified head");
    head = catalog[input.club].head;
  } else {
    head = profile(input.club, o);
  }
  check(input, head.club, catalog);
  if (
    input.chip !== undefined &&
    (typeof input.chip !== "boolean" || (input.chip && head.club !== "SW"))
  )
    throw Error("Use the sand wedge chip preset");
  return { o, head };
}

// Trace of the reduced planar swing. Frame zero is at the top.
// Coordinates are in metres, forward and downward within the swing plane.
export function swingTrace(input, options = {}, stepSeconds = 0.0005) {
  const { o, head } = prepare(input, options);
  const samples = [];
  const diagnostics = downswing(o, head, input.chip, stepSeconds, (t, y) => {
    const [, , a, w, s] = y;
    const grip = [armLength * Math.sin(a), armLength * Math.cos(a)];
    samples.push({
      t,
      angles: y.slice(0, 5),
      rates: y.slice(5, 10),
      grip,
      head: [
        grip[0] + head.length * Math.sin(s),
        grip[1] + head.length * Math.cos(s),
      ],
      lead: s - w,
      droop: y[10],
      twist: y[12],
      workJ: y[14],
    });
  });
  return { samples, diagnostics };
}

// At the bottom the shaft extends out and down, while the swing axis
// points right and up. Project the two rates onto the face.
function contactRates(input, d, swing) {
  const [, left, up] = faceBasis(input.path, input.attack);
  const c = Math.cos(swingTilt),
    s = Math.sin(swingTilt);
  const omega = left.map(
    (l, i) =>
      swing.shaftRadS * (c * up[i] - s * l) -
      swing.twistRate * (c * l + s * up[i]),
  );
  return faceBasis(d.face, d.loft).map((axis) =>
    axis.reduce((sum, a, i) => sum + a * omega[i], 0),
  );
}

export function mechanics(input, options = {}, catalog) {
  const { o, head } = prepare(input, options, catalog);
  const swing = o.body ? downswing(o, head, input.chip) : null;
  const pre = swing
    ? {
        ...input,
        clubSpeed: swing.speedMps / mph,
        attack: input.attack + swing.riseDeg,
        path: input.path + swing.pathDeg,
        dynamicLoft: input.dynamicLoft + swing.leadDeg,
        face:
          input.face +
          swing.twistDeg -
          swing.droopDeg * Math.tan(input.dynamicLoft * rad),
      }
    : { ...input };
  const { delivery, turfLossJ } = turf(pre, o, head);
  // A convex wood changes its local normal across the face. Keep that
  // correction separate from the delivered face and loft in the record.
  const d = check(delivery, head.club, catalog);
  if (head.wood) {
    d.face += bulge(d.side);
    d.loft += roll(d.height);
  }
  const omega = swing ? contactRates(input, d, swing) : [0, 0, 0];
  const compressionState = compression(d, head, o, omega);
  const contamination =
    (1 - (1 - o.moisture / 100) * Math.exp(-o.grass / 12)) *
    (1 - 0.6 * head.groove);
  const grip =
    0.78 * (1 - 0.48 * contamination) * Math.pow(100 / o.cover, 0.13);
  const friction = 0.23 * (1 - 0.84 * contamination);
  const result = freeHead(d, {
    mass: head.mass,
    depth: head.depth,
    inertia: head.inertia,
    omega,
    restitution: compressionState.restitution,
    grip,
    friction,
  }, catalog);
  const { speed, loft, direction, spin, axis } = result.launch;
  const { balance } = result;
  const diagnostics = {
    ...swing,
    speedBeforeTurf: pre.clubSpeed,
    turfLossJ,
    headMassG: 1000 * head.mass,
    headMoiGcm2: head.inertia[2] * 1e7,
    ...compressionState,
    friction,
    sliding: Number(result.capped),
    impulseNs: result.impulse[0],
    energyLossJ: balance.loss,
    ballEnergyJ:
      0.5 *
      contactModel.ballMass *
      ((speed * mph) ** 2 +
        0.4 * ((contactModel.ballRadius * spin * Math.PI) / 30) ** 2),
    headTurnRadS: result.head.omega[2],
    momentumError: balance.momentum,
    angularMomentumError: balance.angularMomentum,
  };
  return {
    delivery,
    launch: { speed, loft, direction, spin, axis },
    diagnostics,
  };
}
export const diagnosticLabels = {
  speedMps: "Head speed (m/s)",
  riseDeg: "Attack correction (°)",
  pathDeg: "Path correction (°)",
  leadDeg: "Lead angle (°)",
  droopDeg: "Droop (°)",
  twistDeg: "Shaft twist (°)",
  twistRate: "Twist rate (rad/s)",
  swingMs: "Downswing (ms)",
  groundTorqueNm: "Peak foot couple (N·m)",
  pelvisRadS: "Pelvis (rad/s)",
  trunkRadS: "Trunk (rad/s)",
  armsRadS: "Arms (rad/s)",
  wristRadS: "Grip (rad/s)",
  shaftRadS: "Shaft (rad/s)",
  gripSpeedMps: "Hand speed (m/s)",
  leadMm: "Lead (mm)",
  droopMm: "Droop (mm)",
  workJ: "Net swing work (J)",
  workErrorJ: "Swing energy residual (J)",
  speedBeforeTurf: "Speed before turf (mph)",
  turfLossJ: "Turf loss (J)",
  headMassG: "Head mass (g)",
  headMoiGcm2: "Head yaw inertia (g·cm²)",
  restitution: "Restitution",
  compressionMm: "Peak deflection (mm)",
  coreMm: "Core (mm)",
  mantleMm: "Mantle (mm)",
  coverMm: "Cover (mm)",
  faceMm: "Face (mm)",
  contactUs: "Contact time (µs)",
  friction: "Friction coefficient",
  sliding: "Friction limited (0/1)",
  impulseNs: "Normal impulse (N·s)",
  energyLossJ: "Impact loss (J)",
  ballEnergyJ: "Ball energy (J)",
  headTurnRadS: "Head yaw rate (rad/s)",
  momentumError: "Linear residual (N·s)",
  angularMomentumError: "Angular residual (N·m·s)",
};

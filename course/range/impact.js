import { ballRadius } from "../scale.js";
// Deterministic regulation-ball version of vision/foam.py and vision/shot_matrix.py.
// Mass in kg, offsets in mm. The defaults describe delivery, not static club loft.
import { rad } from "../physics.js";

export const profiles = {
  // head mass, mph, dynamic loft, attack angle, horizontal gear effect (deg/mm)
  Driver: [0.203, 106, 15, 3, .5],
  "3 wood": [.216, 98, 17, 0, .5],
  "5 wood": [.222, 94, 19, -1, .5],
  "4 iron": [.245, 89, 18, -3, .12],
  "5 iron": [.252, 87, 20, -3, .12],
  "6 iron": [.259, 84, 22, -4, .12],
  "7 iron": [.266, 81, 25, -4, .12],
  "8 iron": [.273, 78, 28, -4, .12],
  "9 iron": [.280, 76, 31, -5, .12],
  PW: [.291, 74, 35, -5, .12],
  GW: [.291, 71, 38, -5, .12],
  SW: [.291, 68, 42, -5, .12],
  LW: [.291, 64, 47, -5, .12],
};

export const controls = {
  speed: ["Clubhead speed", 5, 150, 1],
  face: ["Face angle", -30, 30, .5],
  path: ["Club path", -20, 20, .5],
  loft: ["Dynamic loft", 4, 75, .5],
  attack: ["Attack angle", -15, 12, .5],
};

export function stock(club) {
  const [, speed, loft, attack] = profiles[club];
  return { club, speed, loft, attack, face: 0, path: 0, side: 0, height: 0 };
}

export const presets = {
  Straight: stock("Driver"),
  Draw: { ...stock("7 iron"), path: 5, face: 2 },
  Fade: { ...stock("7 iron"), path: -5, face: -2 },
  Hook: { ...stock("Driver"), path: 6, face: -1 },
  Slice: { ...stock("Driver"), path: -6, face: 1 },
  "Far left": { ...stock("Driver"), path: -16, face: -20 },
  "Far right": { ...stock("Driver"), path: 16, face: 20 },
  Stinger: { ...stock("4 iron"), loft: 8, attack: -2 },
  "High ball": { ...stock("5 iron"), loft: 34, attack: -2 },
  "Flighted wedge": { ...stock("SW"), speed: 62, loft: 26, attack: -7 },
  Flop: { ...stock("LW"), speed: 47, loft: 67, attack: -3 },
  Chip: { ...stock("PW"), speed: 19, loft: 28 },
};

export function contact(x, y) {
  // Keep the marker on the elliptical hitting area, including near the corners.
  const scale = Math.max(1, Math.hypot(x, y));
  return { side: Math.round(32 * x / scale), height: Math.round(17 * y / scale) };
}

const dot = (a,b) => a.reduce((sum, x, i) => sum + x * b[i], 0);
const cross = ([x,y,z],[a,b,c]) => [y*c-z*b, z*a-x*c, x*b-y*a];
const direction = (yaw, pitch) => [
  Math.cos(pitch*rad) * Math.cos(yaw*rad),
  Math.cos(pitch*rad) * Math.sin(yaw*rad),
  Math.sin(pitch*rad),
];

export function validateDelivery(input, catalog = profiles) {
  const { club, side, height } = input;
  if (!Object.hasOwn(catalog, club) ||
      ![side, height].every(Number.isFinite) || Math.hypot(side/32, height/17) > 1.04 ||
      Object.entries(controls).some(([key, [, min, max]]) =>
        !Number.isFinite(input[key]) || input[key] < min || input[key] > max))
    throw Error("Check the delivery settings.");
}

export function strike(input) {
  validateDelivery(input);
  const { club, speed, face, path, loft, attack, side, height } = input;
  const [mass, , , , gear] = profiles[club];
  const normal = direction(face, loft);
  const velocity = direction(path, attack).map(x => x * speed * .44704);
  const vn = dot(velocity, normal);
  if (vn <= 0) throw Error("No forward contact. Reduce loft or steepness.");
  const head = mass / (1 + (side / 50)**2 + (height / 38)**2);
  const ball = .04593, radius = ballRadius;
  const inv = 1 / ball + 1 / head;
  const jn = 1.8 * vn / inv;
  const tangent = velocity.map((v,i) => (v - vn * normal[i]) * .78 / (inv + 2.5 / ball));
  const slip = Math.min(1, .23 * jn / Math.max(1e-10, Math.hypot(...tangent)));
  const jt = tangent.map(x => x * slip);
  const v = normal.map((n,i) => (jn*n + jt[i]) / ball);
  const w = cross(jt, normal).map(x => x * 2.5 / (radius * ball));
  const magnitude = Math.hypot(...v);
  const yaw = Math.atan2(v[1], v[0]) / rad;
  const right = direction(yaw + 90, 0);
  const up = cross(v.map(x => x / magnitude), right);
  const rotation = Math.hypot(...w);
  const tilt = rotation < 1e-8 ? 0 : Math.atan2(dot(w, up), -dot(w, right)) / rad;
  const launch = {
    club, speed: magnitude / .44704, loft: Math.asin(v[2] / magnitude) / rad,
    direction: yaw, spin: Math.max(0, rotation * 30 / Math.PI - height * 35),
    axis: ((tilt - side * gear + 540) % 360) - 180,
  };
  if (launch.speed < 1 || launch.loft <= 0)
    throw Error("No airborne shot. Increase loft or speed.");
  if (launch.spin > 16000 || launch.speed > 230)
    throw Error("Beyond the flight model. Reduce clubhead speed.");
  return launch;
}

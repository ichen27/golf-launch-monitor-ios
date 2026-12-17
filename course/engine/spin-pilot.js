// Privileged research events. Only the renderer and evaluator may read these
// records. Never place launch labels or solver outputs in blind video inputs.
import { createHash } from "node:crypto";
import { closeSync, mkdirSync, openSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { surfaces } from "./flight.js";
import { localFromCenter } from "./mechanics.js";
import { bag, preset, shapes, solve } from "./model.js";

const version = "spin-pilot-v1";
export const counts = Object.freeze({ train: 5000, dev: 500, test: 500 });
const clubs = Object.keys(bag);
const hash = (key) =>
  createHash("sha256")
    .update(version + "/" + key)
    .digest();

// Disjoint keyed streams keep the balanced design independent of perturbations.
function stream(key) {
  let block = 0,
    offset = 0,
    bytes;
  return (min, max) => {
    if (!offset) bytes = hash(key + "/" + block++);
    const u = bytes.readUInt32LE(offset) / 2 ** 32;
    offset = (offset + 4) % 32;
    return min + u * (max - min);
  };
}

function pick(items, key, index) {
  const sample = stream(key + "/" + Math.floor(index / items.length));
  const order = [...items];
  for (let i = order.length - 1; i > 0; i--) {
    const j = Math.floor(sample(0, i + 1));
    [order[i], order[j]] = [order[j], order[i]];
  }
  return order[index % items.length];
}

export function plan(split, index) {
  if (
    !Object.hasOwn(counts, split) ||
    !Number.isSafeInteger(index) ||
    index < 0 ||
    index >= counts[split]
  )
    throw RangeError("Invalid pilot event key");
  return plannedStrike(split, index);
}

// A distinct seed namespace prevents reuse of any original split's random draws.
export function portraitEvent(split, index) {
  const n = split === "train" ? 100000 : split === "test" ? 1000 : 0;
  if (!Number.isSafeInteger(index) || index < 0 || index >= n)
    throw RangeError("Invalid portrait event key");
  const p = plannedStrike("trail-arm-v2/" + split, index);
  const result = solve(p.config);
  return {
    ...p,
    ...result,
    split,
    version: "trail-arm-v2",
    contact: localFromCenter(result.delivery),
  };
}

function plannedStrike(split, index) {
  const club = pick(clubs, split + "/clubs", index);
  // The chip preset forces a sand wedge. Include it only in that club's deck.
  const pairs = shapes
    .filter((shape) => shape !== "Chip" || club === "Sand wedge")
    .flatMap((shape) => [
      [shape, 0],
      [shape, 1],
    ]);
  const [shape, body] = pick(
    pairs,
    split + "/" + club,
    Math.floor(index / clubs.length),
  );
  const key = split + "/strike/" + index;
  const id = hash(key).toString("hex").slice(0, 24);
  const draw = stream(key);
  const config = preset(club, shape);
  const { delivery: d, settings: o } = config;
  d.clubSpeed *= draw(0.78, 1.12);
  d.dynamicLoft += draw(-3, 3);
  d.face += draw(-3, 3);
  d.path += draw(-3, 3);
  d.attack += draw(-2.5, 2.5);
  d.side += draw(-8, 8);
  d.height += draw(-8, 8);
  const effort = shape === "Partial" ? draw(0.58, 0.72) : draw(0.86, 1.09);
  const heavy = shape === "Heavy";
  Object.assign(o, {
    body,
    groundForce: effort * draw(880, 1010),
    trunkTorque: effort * draw(235, 275),
    armTorque: effort * draw(180, 210),
    wristTorque: effort * draw(42, 52),
    release: draw(140, 170),
    shaftHz: draw(6, 9),
    twistHz: draw(45, 80),
    damping: draw(8, 18),
    headMassScale: draw(95, 105),
    moiScale: draw(85, 115),
    core: draw(80, 120),
    cover: draw(75, 125),
    moisture: draw(0, 1) < 0.4 ? 0 : draw(0, 95),
    grass: heavy ? draw(4, 15) : draw(0, 1) < 0.6 ? 0 : draw(0, 6),
    depth: heavy ? draw(4, 10) : 0,
    bounce: draw(3, 14),
    wind: draw(0, 18),
    bearing: draw(-180, 180),
    shear: draw(0, 0.35),
    temperature: draw(4, 36),
    humidity: draw(10, 100),
    altitude: draw(0, 2200),
    grade: draw(-2, 2),
    crossGrade: draw(-2, 2),
    firmness: draw(65, 135),
    wetness: draw(0, 75),
    surface: surfaces[Math.floor(draw(0, surfaces.length))],
  });
  return { id, family: id, split, index, version, club, shape, config };
}

export function spinEvent(split, index) {
  const p = plan(split, index);
  const result = solve(p.config);
  return { ...p, ...result, contact: localFromCenter(result.delivery) };
}

// Match the video preflight's 7-decimal fingerprint even if IDs are renamed.
export function uniqueEvents() {
  const ids = new Set(),
    families = new Set(),
    strikes = new Set();
  return ({ id, family, club, delivery: d, launch: l }) => {
    const key = JSON.stringify([
      club,
      ...[
        d.clubSpeed,
        d.dynamicLoft,
        d.path,
        d.face,
        d.attack,
        d.side,
        d.height,
        l.speed,
        l.loft,
        l.direction,
        l.spin,
        l.axis,
      ].map((x) => Number(x.toFixed(7))),
    ]);
    if (ids.has(id) || families.has(family) || strikes.has(key))
      throw Error("Duplicate pilot ID, family or strike " + id);
    ids.add(id);
    families.add(family);
    strikes.add(key);
  };
}

export function writePilot(folder) {
  const check = uniqueEvents();
  mkdirSync(folder, { mode: 0o700 });
  const sha256 = {};
  for (const [split, n] of Object.entries(counts)) {
    const fd = openSync(join(folder, split + ".jsonl"), "wx", 0o600);
    const digest = createHash("sha256");
    try {
      for (let i = 0; i < n; i++) {
        const e = spinEvent(split, i);
        check(e);
        const line = JSON.stringify(e) + "\n";
        writeFileSync(fd, line);
        digest.update(line);
      }
    } finally {
      closeSync(fd);
    }
    sha256[split] = digest.digest("hex");
  }
  const manifest = { version, counts, sha256 };
  writeFileSync(
    join(folder, "manifest.json"),
    JSON.stringify(manifest, null, 2) + "\n",
    { flag: "wx", mode: 0o600 },
  );
  return manifest;
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  if (process.argv.length !== 3)
    throw Error("Supply a new private output directory");
  console.log(writePilot(process.argv[2]));
}

// A new namespace keeps all three camera-calibration partitions out of the
// original pilot and the numerical spin augmentation stream.
export function stationEvent(split, index) {
  if (!Object.hasOwn(counts, split) || !Number.isSafeInteger(index) ||
      index < 0 || index >= 10000) throw RangeError("Invalid station event key");
  const p = plannedStrike("portrait-station-v1/" + split, index);
  const result = solve(p.config);
  return { ...p, ...result, split, version: "portrait-station-v1" };
}

// Independent draws for fitting and checking camera calibration on native returns.
export function cameraEvent(split, index) {
  if (!["train", "test"].includes(split) || !Number.isSafeInteger(index) ||
      index < 0 || index >= 500) throw RangeError("Invalid calibration event key");
  const version = "camera-accuracy-v1";
  const p = plannedStrike(version + "/" + split, index);
  return { ...p, ...solve(p.config), split, version };
}

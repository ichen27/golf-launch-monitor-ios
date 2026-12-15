// Local development diagnostic. Inputs are measured deliveries and/or launches.
// Read one private session, emit aggregate errors only, never fit parameters.
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { solve, bag } from "./model.js";
import { flight } from "./flight.js";
import { centerFromLocal } from "./mechanics.js";
import { yard } from "../physics.js";

const clubs = new Map(
  Object.keys(bag).map((name) => [
    name.replace(" ", "").replace("wedge", "Wedge"),
    name,
  ]),
);
clubs.set("50Wedge", "Gap wedge");
clubs.set("60Wedge", "Lob wedge");
const mph = 0.44704;
const complete = (record, fields) =>
  fields.every((key) => Number.isFinite(record[key]));
const mean = (a) => a.reduce((x, y) => x + y, 0) / a.length;
const round = (x) => Math.round(x * 1000) / 1000;
function percentile(array, q) {
  const a = [...array].sort((x, y) => x - y);
  const k = q * (a.length - 1),
    i = Math.floor(k);
  return a[i] + (k - i) * (a[Math.ceil(k)] - a[i]);
}
function summary(errors) {
  if (!errors.length) return { n: 0 };
  const misses = errors.map((e) => e.missYd);
  const out = {
    n: errors.length,
    mae: {},
    bias: {},
    medianMissYd: round(percentile(misses, 0.5)),
    p90MissYd: round(percentile(misses, 0.9)),
  };
  for (const field of Object.keys(errors[0])) {
    const v = errors.map((e) => e[field]);
    out.mae[field] = round(mean(v.map(Math.abs)));
    if (field !== "missYd") out.bias[field] = round(mean(v));
  }
  return out;
}
function error(result, target) {
  const [, forward, right] = result.path[result.first];
  const x = Math.sqrt(Math.max(0, target.carry ** 2 - target.carrySide ** 2));
  return {
    carryYd: result.carry - target.carry / yard,
    sideYd: (right - target.carrySide) / yard,
    missYd: Math.hypot(forward - x, right - target.carrySide) / yard,
  };
}
function launchError(p, l) {
  return {
    speedMph: p.speed - l.speed,
    loftDeg: p.loft - l.loft,
    directionDeg: p.direction - l.direction,
    spinRpm: p.spin - l.spin,
    axisDeg: ((p.axis - l.axis + 540) % 360) - 180,
  };
}
// Common domain of the Arc Lab editor and the physical impact ellipse.
export function inBounds(d) {
  return (
    d.clubSpeed >= 15 &&
    d.clubSpeed <= 135 &&
    d.dynamicLoft >= 4 &&
    d.dynamicLoft <= 67 &&
    d.attack >= -15 &&
    d.attack <= 12 &&
    Math.abs(d.face) <= 20 &&
    Math.abs(d.path) <= 20 &&
    Math.abs(d.side) <= 32 &&
    Math.abs(d.height) <= 17 &&
    Math.hypot(d.side / 32, d.height / 17) <= 1.04
  );
}
function compare(rows) {
  return {
    delivery: summary(rows.map((r) => r.delivery)),
    monitorSpin: summary(rows.map((r) => r.monitorSpin)),
    monitorLaunch: summary(rows.map((r) => r.monitorLaunch)),
  };
}

export const monitorClub = (name) => clubs.get(name);
export function evaluate(session, settings = {}) {
  if (session?.kind !== "VIRTUAL_RANGE" || !Array.isArray(session.strokes))
    throw TypeError("Expected a virtual-range session");
  const seen = new Set(),
    rows = [],
    allLaunch = [],
    excluded = {};
  const skip = (key) => {
    excluded[key] = (excluded[key] ?? 0) + 1;
  };
  for (const stroke of session.strokes) {
    const m = stroke?.measurement;
    if (typeof m?.id !== "string" || !m.id.trim() || seen.has(m.id))
      throw Error("Missing or duplicate measurement ID");
    seen.add(m.id);
    if (
      m.kind !== "Measurement" ||
      m.playerDexterity !== "Right" ||
      !(
        m.reducedAccuracy === null ||
        (Array.isArray(m.reducedAccuracy) && !m.reducedAccuracy.length)
      )
    ) {
      skip("handOrFlag");
      continue;
    }
    if (
      !complete(m, [
        "ballSpeed",
        "launchAngle",
        "launchDirection",
        "spinRate",
        "spinAxis",
        "carry",
        "carrySide",
      ]) ||
      m.carry <= 0 ||
      Math.abs(m.carrySide) > m.carry
    ) {
      skip("missingOrInvalidLaunchOrLanding");
      continue;
    }
    const l = {
      speed: m.ballSpeed / mph,
      loft: m.launchAngle,
      direction: m.launchDirection,
      spin: m.spinRate,
      axis: m.spinAxis,
    };
    let monitorLaunch;
    try {
      monitorLaunch = error(flight(l, settings), m);
    } catch (e) {
      if (!(e instanceof RangeError)) throw e;
      skip("monitorLaunchOutsideFlight");
      continue;
    }
    allLaunch.push(monitorLaunch);
    const club = monitorClub(stroke.club);
    if (!club) {
      skip("unsupportedClub");
      continue;
    }
    if (
      !complete(m, [
        "clubSpeed",
        "dynamicLoft",
        "attackAngle",
        "faceAngle",
        "clubPath",
        "impactOffset",
        "impactHeight",
      ])
    ) {
      skip("missingDelivery");
      continue;
    }
    const d = {
      club,
      clubSpeed: m.clubSpeed / mph,
      dynamicLoft: m.dynamicLoft,
      attack: m.attackAngle,
      face: m.faceAngle,
      path: m.clubPath,
      side: m.impactOffset * 1000,
      height: m.impactHeight * 1000,
    };
    if (!inBounds(d)) {
      skip("outsideEditor");
      continue;
    }
    try {
      const result = solve({ delivery: centerFromLocal(d), settings });
      const hybrid = flight(
        { ...result.launch, spin: l.spin, axis: l.axis },
        settings,
      );
      rows.push({
        club,
        delivery: { ...launchError(result.launch, l), ...error(result, m) },
        monitorSpin: error(hybrid, m),
        monitorLaunch,
      });
    } catch (e) {
      if (
        !(e instanceof RangeError) &&
        ![
          "Check the delivery settings.",
          "No approach to the club face",
        ].includes(e.message)
      )
        throw e;
      skip("outsideSolver");
      continue;
    }
  }
  const byClub = {};
  for (const club of new Set(rows.map((r) => r.club)))
    byClub[club] = compare(rows.filter((r) => r.club === club));
  return {
    attempts: session.strokes.length,
    excluded,
    allMonitorLaunch: summary(allLaunch),
    paired: compare(rows),
    byClub,
  };
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  if (process.argv.length !== 3)
    throw Error("Supply one private virtual range JSON path");
  const session = JSON.parse(readFileSync(process.argv[2], "utf8"));
  console.log(JSON.stringify(evaluate(session), null, 2));
}

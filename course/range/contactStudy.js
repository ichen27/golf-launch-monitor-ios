// Controlled comparison. A reference is never part of the solver input.
import { flight, schema, trackmanFlight } from "../arc_trace.js";
import { yard } from "../scale.js";
import { stock, strike, validateDelivery } from "./impact.js";
import { freeHead, heads } from "./freeHead.js";

const mph = 0.44704;
const clubs = new Map([
  ["Driver", "Driver"],
  ["7Iron", "7 iron"],
]);
const fields = [
  "clubSpeed",
  "dynamicLoft",
  "attackAngle",
  "faceAngle",
  "clubPath",
  "impactOffset",
  "impactHeight",
];
const metrics = ["speed", "loft", "direction", "spin", "axis"];
const required = [
  "ballSpeed",
  "launchAngle",
  "launchDirection",
  "spinRate",
  "spinAxis",
];
const wrap = (deg) => (((deg % 360) + 540) % 360) - 180;
const mean = (values) => values.reduce((a, b) => a + b, 0) / values.length;

function record(delivery, launch, profile) {
  const { club, speed, loft, attack, path, face, side, height } = delivery;
  const shot = flight(
    metrics.map((k) => launch[k]),
    undefined,
    profile,
  );
  // Arc Lab can replay a wider domain than its interactive club controls.
  if (
    speed >= 15 &&
    speed <= 135 &&
    loft <= 67 &&
    Math.abs(face) <= 20 &&
    Math.abs(side) <= 32 &&
    Math.abs(height) <= 17
  ) {
    shot.delivery = {
      club: club === "Driver" ? club : "7 Iron",
      clubSpeed: speed,
      dynamicLoft: loft,
      attack,
      path,
      face,
      side,
      height,
    };
  }
  return shot;
}

function compare(delivery, name, synthetic) {
  const baseline = strike(delivery);
  const candidate = freeHead(delivery);
  const test = {
    schema,
    name,
    source: synthetic
      ? "Synthetic contact v1"
      : "TrackMan delivery · development",
    notes:
      "Blue (pinned) is the Dimple range model. Lime (current) is the free head experiment. Both predict launch from the same delivery in still air on a flat fairway. Head inertia and depth are assumed. Editing uses the standard Arc Lab model.",
    pinned: record(delivery, baseline, "Dimple range v1"),
    current: record(delivery, candidate.launch, "Free head v1"),
  };
  return { baseline, candidate, test };
}

export function syntheticStudy() {
  const cases = [
    ["Center", 0, 0],
    ["Heel", -12, 0],
    ["Toe", 12, 0],
    ["High", 0, 7],
    ["Low", 0, -7],
    ["High toe", 12, 7],
    ["Low heel", -12, -7],
  ];
  const rows = [],
    tests = [];
  for (const club of Object.keys(heads)) {
    for (const [label, side, height] of cases) {
      const delivery = { ...stock(club), side, height };
      const { baseline, candidate, test } = compare(
        delivery,
        "Impact · " + club + " · " + label,
        true,
      );
      rows.push({ name: test.name, delivery, baseline, candidate });
      tests.push(test);
    }
  }
  return { rows, tests };
}

function attempt(stroke, index, tests) {
  const m = stroke?.measurement;
  const club = clubs.get(stroke?.club);
  const row = { attempt: index + 1, club: club ?? "Other" };
  const skip = (reason, detail) => ({ ...row, reason, detail });
  if (m?.kind !== "Measurement" || m.playerDexterity !== "Right")
    return skip("Unsupported measurement");
  const missing = fields.filter((k) => !Number.isFinite(m[k]));
  row.complete = !missing.length;
  if (!club) return skip("Other club");
  if (missing.length) return skip("Missing delivery", missing);
  const d = (row.delivery = {
    club,
    speed: m.clubSpeed / mph,
    loft: m.dynamicLoft,
    attack: m.attackAngle,
    path: m.clubPath,
    face: m.faceAngle,
    side: m.impactOffset * 1000,
    height: m.impactHeight * 1000,
  });
  try {
    validateDelivery(d);
  } catch {
    return skip("Outside range controls");
  }
  const name = "Impact TM · " + club + " · #" + row.attempt;
  let result;
  try {
    result = compare(d, name, false);
  } catch (e) {
    // Instrumented balance failures and programming errors must abort the run.
    if (
      !/^(No forward contact\.|No airborne shot\.|Beyond the flight model\.|Invalid launch conditions|Separating contact)/.test(
        e.message,
      )
    )
      throw e;
    return skip("Unsupported launch", e.message);
  }
  const { baseline, candidate, test } = result;
  // Post-hoc sensitivity check. Keep this separate from either model score.
  const centeredSpeed = freeHead({ ...d, side: 0, height: 0 }).launch.speed;
  Object.assign(row, { name, baseline, candidate, centeredSpeed });
  if (!required.every((k) => Number.isFinite(m[k])))
    return skip("Missing launch label");
  const ref = (row.reference = {
    speed: m.ballSpeed / mph,
    loft: m.launchAngle,
    direction: m.launchDirection,
    spin: m.spinRate,
    axis: m.spinAxis,
  });
  if (
    ref.speed <= 0 ||
    ref.speed > 300 ||
    Math.abs(ref.loft) > 90 ||
    Math.abs(ref.direction) > 180 ||
    ref.spin < 0 ||
    ref.spin > 30000 ||
    Math.abs(ref.axis) > 180
  )
    return skip("Invalid launch label");
  const error = (shot) =>
    Object.fromEntries(
      metrics.map((k) => {
        const delta = shot.input[k] - ref[k];
        return [k, k === "axis" || k === "direction" ? wrap(delta) : delta];
      }),
    );
  row.errors = { baseline: error(test.pinned), candidate: error(test.current) };
  if (
    Number.isFinite(m.carry) &&
    Number.isFinite(m.carrySide) &&
    m.carry >= Math.abs(m.carrySide) &&
    m.carry / yard <= 2000
  ) {
    const x = Math.sqrt(m.carry ** 2 - m.carrySide ** 2);
    for (const [model, shot] of [
      ["baseline", test.pinned],
      ["candidate", test.current],
    ]) {
      const [, forward, right] = shot.path[shot.first];
      row.errors[model].miss =
        Math.hypot(forward - x, right - m.carrySide) / yard;
    }
    // The reference can exceed the flight solver domain. Retain the
    // comparison and marker in that case, without fabricating a third line.
    if (
      ref.speed >= 1 &&
      ref.speed <= 230 &&
      ref.loft > 0 &&
      ref.loft < 90 &&
      Math.abs(ref.direction) < 90 &&
      ref.spin <= 16000
    ) {
      test.trackman = trackmanFlight(ref);
    }
    test.reference = {
      ...ref,
      carry: m.carry / yard,
      offline: m.carrySide / yard,
    };
  }
  test.notes +=
    " TrackMan supplies delivery. Orange uses the full reference launch when available. All paths are simulated.";
  tests.push(test);
  return row;
}

function summarize(rows) {
  const report = {};
  for (const key of [...metrics, "miss"]) {
    const pairs = rows.filter((r) => r.errors?.baseline[key] !== undefined);
    if (!pairs.length) continue;
    const score = (model) => {
      const values = pairs.map((r) => r.errors[model][key]);
      return {
        mae: mean(values.map(Math.abs)),
        ...(key !== "miss" && { bias: mean(values) }),
      };
    };
    report[key] = {
      n: pairs.length,
      baseline: score("baseline"),
      candidate: score("candidate"),
      improved: pairs.filter(
        (r) =>
          Math.abs(r.errors.candidate[key]) < Math.abs(r.errors.baseline[key]),
      ).length,
    };
  }
  return report;
}

function speedSensitivity(rows) {
  const scored = rows.filter((r) => r.errors);
  if (!scored.length) return undefined;
  return {
    n: scored.length,
    centeredBias: mean(scored.map((r) => r.centeredSpeed - r.reference.speed)),
    offsetEffect: mean(
      scored.map((r) => r.candidate.launch.speed - r.centeredSpeed),
    ),
  };
}

export function trackmanStudy({ strokes }) {
  if (!Array.isArray(strokes) || !strokes.length)
    throw Error("Expected TrackMan strokes");
  const tests = [];
  const rows = strokes.map((s, i) => attempt(s, i, tests));
  const groups = {};
  for (const club of [...Object.keys(heads), "Other"]) {
    const subset = rows.filter((r) => r.club === club);
    const reasons = {};
    for (const { reason } of subset)
      if (reason) reasons[reason] = (reasons[reason] ?? 0) + 1;
    groups[club] = {
      attempts: subset.length,
      complete: subset.filter((r) => r.complete).length,
      scored: subset.filter((r) => r.errors).length,
      reasons,
      metrics: summarize(subset),
      speedSensitivity: speedSensitivity(subset),
    };
  }
  return { rows, tests, groups };
}

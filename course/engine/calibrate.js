// Offline two-parameter sensitivity experiment. Only the two aggregate
// scales are needed for an optional private replay.
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { yard } from "../physics.js";
import { flight } from "./flight.js";
import { evaluate, inBounds, monitorClub } from "./evaluate.js";

const columns = [
  "club_speed_mph",
  "dynamic_loft_deg",
  "attack_angle_deg",
  "face_angle_deg",
  "club_path_deg",
  "impact_offset_mm",
  "impact_height_mm",
  "ball_speed_mph",
  "launch_angle_deg",
  "launch_direction_deg",
  "spin_rate_rpm",
  "spin_axis_deg",
  "carry_yd",
  "carry_side_yd",
];
const csvReader = `
import csv, json, sys
with open(sys.argv[1], encoding="utf-8-sig", newline="") as f:
    rows = csv.DictReader(f)
    keys = sys.argv[2:]
    if not set(keys).issubset(rows.fieldnames or []):
        raise ValueError("Missing historical export columns")
    print(json.dumps([{k: row[k] for k in keys} for row in rows],allow_nan=False))
`;
function historicalCsv(path) {
  // Delegate quoted fields, multiline values and BOM handling to the standard library.
  const text = execFileSync(
    "python3",
    [
      "-c",
      csvReader,
      path,
      "shot_key",
      "activity_date_et",
      "activity",
      "club",
      "player_dexterity",
      "reduced_accuracy",
      ...columns,
    ],
    { encoding: "utf8", maxBuffer: 32 * 1024 * 1024 },
  );
  return JSON.parse(text);
}
function checkDate(day) {
  if (
    !/^\d{4}-\d{2}-\d{2}$/.test(day) ||
    new Date(day).toISOString().slice(0, 10) !== day
  )
    throw Error("Use YYYY-MM-DD dates");
}
export function historical(rows, before, requireDelivery = false) {
  checkDate(before);
  const seen = new Set(),
    dates = new Set(),
    training = [];
  for (const row of rows) {
    const key = row.shot_key;
    if (!key?.trim() || seen.has(key))
      throw Error("Missing or duplicate shot key");
    seen.add(key);
    const day = row.activity_date_et;
    checkDate(day);
    if (
      day >= before ||
      row.activity !== "Virtual range" ||
      row.player_dexterity !== "Right" ||
      !["", "[]"].includes(row.reduced_accuracy) ||
      (requireDelivery && !monitorClub(row.club))
    )
      continue;
    const numeric = columns.map((k) => (row[k]?.trim() ? Number(row[k]) : NaN));
    if (!numeric.slice(requireDelivery ? 0 : 7).every(Number.isFinite))
      continue;
    const [
      clubSpeed,
      dynamicLoft,
      attack,
      face,
      path,
      side,
      height,
      speed,
      loft,
      direction,
      spin,
      axis,
      carry,
      offline,
    ] = numeric;
    if (
      (requireDelivery &&
        !inBounds({
          clubSpeed,
          dynamicLoft,
          attack,
          face,
          path,
          side,
          height,
        })) ||
      speed <= 0 ||
      speed > 300 ||
      loft <= 0 ||
      loft >= 90 ||
      Math.abs(direction) >= 90 ||
      spin < 0 ||
      spin > 30000 ||
      Math.abs(axis) > 180 ||
      carry <= 0 ||
      Math.abs(offline) > carry
    )
      continue;
    training.push({
      launch: { speed, loft, direction, spin, axis },
      forward: Math.sqrt(carry ** 2 - offline ** 2),
      right: offline,
    });
    dates.add(day);
  }
  return { training, dates: dates.size };
}
export function checkSession(session, before) {
  checkDate(before);
  const eastern = new Intl.DateTimeFormat("sv-SE", {
    timeZone: "America/New_York",
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  });
  if (session?.kind !== "VIRTUAL_RANGE" || !session.strokes?.length)
    throw Error("Expected a later virtual-range session");
  for (const s of session.strokes) {
    if (
      !/(?:Z|[+-]\d\d:\d\d)$/i.test(s.time) ||
      eastern.format(new Date(s.time)) < before
    )
      throw Error("Evaluation overlaps training dates or lacks a timezone");
  }
}
function residual(row, settings) {
  const r = flight(row.launch, settings);
  const p = r.path[r.first];
  return [p[1] / yard - row.forward, p[2] / yard - row.right];
}
const dot = (a, b) => a[0] * b[0] + a[1] * b[1];
const round = (x) => Math.round(x * 1000) / 1000;
const bounded = (x) => Math.min(125, Math.max(75, x));
const meanMiss = (rows, s) =>
  round(
    rows.reduce((total, row) => total + Math.hypot(...residual(row, s)), 0) /
      rows.length,
  );

// Iteratively reweighted Gauss-Newton on the landing vector. Fixed choices
// before evaluation: 8-yard Huber threshold, 0.25 point forward differences,
// ±25 percentage points around the defaults, at most six updates.
export function fit(training) {
  if (training.length < 20) throw Error("Need at least 20 measured launches");
  const start = { drag: 100, lift: 100 };
  let settings = start;
  for (let i = 0; i < 6; i++) {
    const h = 0.25;
    let a = 0,
      b = 0,
      c = 0,
      x = 0,
      y = 0;
    for (const row of training) {
      const r = residual(row, settings);
      const column = (key) =>
        residual(row, { ...settings, [key]: settings[key] + h }).map(
          (v, j) => (v - r[j]) / h,
        );
      const u = column("drag"),
        v = column("lift");
      const w = Math.min(1, 8 / Math.max(1e-9, Math.hypot(...r)));
      a += w * dot(u, u);
      b += w * dot(u, v);
      c += w * dot(v, v);
      x -= w * dot(u, r);
      y -= w * dot(v, r);
    }
    const determinant = a * c - b * b;
    if (!(determinant > 1e-8 * a * c))
      throw Error("Insufficient flight diversity for calibration");
    // Drag and lift are coupled. At a bound solve the other coordinate
    // conditionally, then compare the quadratic objective on all four edges.
    const candidates = [
      [
        bounded(settings.drag + (c * x - b * y) / determinant),
        bounded(settings.lift + (a * y - b * x) / determinant),
      ],
    ];
    for (const edge of [75, 125]) {
      candidates.push([
        edge,
        bounded(settings.lift + (y - b * (edge - settings.drag)) / c),
      ]);
      candidates.push([
        bounded(settings.drag + (x - b * (edge - settings.lift)) / a),
        edge,
      ]);
    }
    const objective = ([drag, lift]) => {
      const u = drag - settings.drag,
        v = lift - settings.lift;
      return a * u * u + 2 * b * u * v + c * v * v - 2 * (x * u + y * v);
    };
    const [drag, lift] = candidates.sort(
      (u, v) => objective(u) - objective(v),
    )[0];
    const change = Math.hypot(drag - settings.drag, lift - settings.lift);
    settings = { drag, lift };
    if (change < 0.01) break;
  }
  const candidate = { drag: round(settings.drag), lift: round(settings.lift) };
  return {
    settings: candidate,
    baselineMeanMissYd: meanMiss(training, start),
    candidateMeanMissYd: meanMiss(training, candidate),
  };
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  if (
    process.argv.length !== 5 &&
    !(process.argv.length === 6 && process.argv[5] === "--complete-delivery")
  )
    throw Error(
      "Supply history.csv YYYY-MM-DD later-session.json [--complete-delivery]",
    );
  const [, , path, before, testPath] = process.argv;
  const rows = historicalCsv(path);
  const { training, dates } = historical(
    rows,
    before,
    process.argv[5] === "--complete-delivery",
  );
  if (dates < 3) throw Error("Need at least three training dates");
  const result = fit(training);
  // The later session is opened only after selecting both coefficients.
  const test = JSON.parse(readFileSync(testPath, "utf8"));
  checkSession(test, before);
  const report = (settings) => {
    const { attempts, excluded, allMonitorLaunch, paired } = evaluate(
      test,
      settings,
    );
    return { attempts, excluded, allMonitorLaunch, paired };
  };
  console.log(
    JSON.stringify(
      {
        training: { source: rows.length, n: training.length, dates, ...result },
        default: report({}),
        candidate: report(result.settings),
      },
      null,
      2,
    ),
  );
}

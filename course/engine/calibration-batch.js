// Offline only. The shared solver receives launch and air scales, never targets.
// Values are mph, degrees up, degrees right, rpm, axis degrees, drag %, lift %.
import { readFileSync } from "node:fs";
import { flight } from "./flight.js";
import { simulate, yard } from "../physics.js";

// Ten-value rows carry the five-coefficient game profile in place of the
// two scales. Keep the ground level and stop after the first landing.
const flat = { height: () => 0, surface: () => "out" };

function landing(row) {
  if (!Array.isArray(row) || ![7, 10].includes(row.length) || !row.every(Number.isFinite))
    return null;
  const [speed, loft, direction, spin, axis, drag, lift] = row;
  try {
    if (row.length === 10) {
      const result = simulate(flat, [0, 0], 0, {
        speed, loft, direction, spin, axis, aero: row.slice(5),
      });
      return [result.carry / yard, ...result.first.map((v) => v / yard)];
    }
    const result = flight(
      { speed, loft, direction, spin, axis },
      { drag, lift },
    );
    const [, forward, right] = result.path[result.first];
    const out = [result.carry, forward / yard, right / yard];
    return out.every(Number.isFinite) ? out : null;
  } catch (error) {
    if (error instanceof RangeError || error.message === "Invalid launch conditions")
      return null;
    throw error;
  }
}

let batch;
try {
  batch = JSON.parse(readFileSync(0, "utf8"));
} catch {
  // Never echo private shot values on malformed input.
}
if (!Array.isArray(batch)) {
  process.stderr.write("Expected launch and scale rows on stdin.\n");
  process.exitCode = 1;
} else {
  process.stdout.write(JSON.stringify(batch.map(landing)) + "\n");
}

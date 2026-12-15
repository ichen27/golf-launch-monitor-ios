// stdin: launch tuples [mph, degrees up, degrees right, rpm, axis degrees].
// stdout: first landing [carry yards, yards right] or null in each input slot.
import { readFileSync } from "node:fs";
import { flight } from "./flight.js";

function landing(row) {
  if (!Array.isArray(row) || row.length !== 5 || !row.every(Number.isFinite))
    return null;
  const [speed, loft, direction, spin, axis] = row;
  try {
    const { carry, offline } = flight({ speed, loft, direction, spin, axis });
    return [carry, offline].every(Number.isFinite) ? [carry, offline] : null;
  } catch {
    // Keep unsupported physical cases in the coverage denominator.
    return null;
  }
}

let batch;
try {
  batch = JSON.parse(readFileSync(0, "utf8"));
} catch {
  // Report only a fixed message, never private input lines.
}
if (!Array.isArray(batch)) {
  process.stderr.write("Expected a JSON array of launch tuples on stdin.\n");
  process.exitCode = 1;
} else {
  process.stdout.write(JSON.stringify(batch.map(landing)) + "\n");
}

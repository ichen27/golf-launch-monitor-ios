// Private research adapter. Never copy the fitted profile into the export.
import fs from "node:fs";
import { flight, trackmanFlight, pack, schema, settings } from "./arc_trace.js";

function compare({ name, launch, reference }, aero) {
  if (!Array.isArray(aero)) throw Error("Missing calibrated flight profile");
  return {
    schema,
    name,
    source: "Dimple replay",
    notes: "Pinned uses Dimple’s offline replay. Current replaces only spin rate and axis with TrackMan values. Orange uses TrackMan speed, launch angle, direction, spin rate and axis. All three are simulated in still air on a level fairway with the same calibrated model.",
    pinned: flight(launch, aero),
    current: flight([...launch.slice(0, 3), reference.spin, reference.axis], aero),
    trackman: trackmanFlight(reference, aero),
    reference,
  };
}

function savedRange(game, i) {
  const { speed, loft, direction, spin, axis } = game.launch;
  const surface = game.land === "green" ? "Green" : "Fairway";
  return {
    schema,
    name: `Range · #${i + 1}`,
    source: `Dimple ${game.source}`,
    notes: "Saved range simulation in the aim frame. Speed after launch is estimated from adjacent positions. The original flight profile is unavailable.",
    current: pack({ speed, loft, direction, spin, axis, ...settings, surface }, game),
  };
}

const { aero, pairs, saved } = JSON.parse(fs.readFileSync(0, "utf8"));
const tests = saved ? saved.map(savedRange) : pairs.map((pair) => compare(pair, aero));
process.stdout.write(JSON.stringify(tests));

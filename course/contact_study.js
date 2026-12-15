// Node-only research entry point. Keep raw studies and generated labels private.
import fs from "node:fs";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { parseArgs } from "node:util";
import { syntheticStudy, trackmanStudy } from "./range/contactStudy.js";
import { heads, contactModel } from "./range/freeHead.js";
import { profiles } from "./range/impact.js";

const {
  values: { out, trackman },
} = parseArgs({
  options: { out: { type: "string" }, trackman: { type: "string" } },
});
if (!out || trackman === "")
  throw Error("Use --out NEW_DIRECTORY [--trackman PRIVATE_FILE]");
const digest = (data) => createHash("sha256").update(data).digest("hex");
const files = [
  "contact_study.js",
  "range/contactStudy.js",
  "range/freeHead.js",
  "range/impact.js",
  "arc_trace.js",
  "scale.js",
  "physics.js",
];
const raw = trackman && fs.readFileSync(trackman);
const { rows, tests, groups } = raw
  ? trackmanStudy(JSON.parse(raw))
  : syntheticStudy();
const manifest = {
  version: "contact-study-v1",
  runtime: process.version,
  source: raw ? "TrackMan development" : "Synthetic",
  input: raw && digest(raw),
  code: Object.fromEntries(
    files.map((f) => [f, digest(fs.readFileSync(new URL(f, import.meta.url)))]),
  ),
  heads: Object.fromEntries(
    Object.entries(heads).map(([club, p]) => [
      club,
      { ...p, mass: profiles[club][0] },
    ]),
  ),
  contactModel,
  units: {
    speed: "mph",
    angles: "deg",
    spin: "rpm",
    strike: "mm",
    miss: "yd",
    contact: "SI, normal/left/up",
  },
  attempts: rows.length,
  comparisons: tests.length,
  groups,
};
fs.mkdirSync(out, { mode: 0o700 });
function write(name, value) {
  const data =
    JSON.stringify(value, null, name === "manifest.json" ? 2 : 0) + "\n";
  fs.writeFileSync(join(out, name), data, { flag: "wx", mode: 0o600 });
  return digest(data);
}
manifest.rows = write("rows.json", rows);
manifest.replays = tests.map((t, i) => {
  const file = "replay-" + String(i + 1).padStart(3, "0") + ".json";
  return { file, name: t.name, sha256: write(file, t) };
});
write("manifest.json", manifest);
console.log(
  JSON.stringify(
    { attempts: rows.length, comparisons: tests.length, groups },
    null,
    2,
  ),
);

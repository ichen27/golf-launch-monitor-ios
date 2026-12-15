// Stream compact training labels. The keyed sampler reconstructs the full
// physical event, including the flight path, without storing 100k movies.
import { createHash } from "node:crypto";
import { closeSync, mkdirSync, openSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { portraitEvent, spinEvent, uniqueEvents, counts } from "./spin-pilot.js";

const folder = process.argv[2];
if (!folder) throw Error("Supply a new private output directory");
mkdirSync(folder, { mode: 0o700 });
const check = uniqueEvents();
for (const [split, n] of Object.entries(counts))
  for (let i = 0; i < n; i++) check(spinEvent(split, i));
const manifest = {};
for (const [split, count] of [["train", 100000], ["test", 1000]]) {
  const fd = openSync(join(folder, split + ".jsonl"), "wx", 0o600);
  const digest = createHash("sha256");
  try {
    for (let i = 0; i < count; i++) {
      const e = portraitEvent(split, i);
      check(e);
      const { id, family, index, version, club, shape, delivery, launch, carry, offline } = e;
      const row = split === "train"
        ? { id, family, index, version, split, club, shape, delivery, launch, carry, offline }
        : e;
      const line = JSON.stringify(row) + "\n";
      writeFileSync(fd, line);
      digest.update(line);
      if (i % 5000 === 0) console.log(split, i);
    }
  } finally {
    closeSync(fd);
  }
  manifest[split] = { count, sha256: digest.digest("hex") };
}
writeFileSync(join(folder, "manifest.json"), JSON.stringify(manifest, null, 2), {
  flag: "wx", mode: 0o600,
});

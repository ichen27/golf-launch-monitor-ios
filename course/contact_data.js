// Numerical impact study. Keep both solver outputs together for a delivery.
// The fixed schedule uses separate seeds from the trajectory and camera panels.
import fs from "node:fs";
import { createHash } from "node:crypto";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";
import { freeHead, heads, contactModel } from "./range/freeHead.js";
import { stock, strike } from "./range/impact.js";

const version = "paired-contact-v2";
const splits = {
  train: [120_000_000, 100_000],
  dev: [121_000_000, 10_000],
  test: [122_000_000, 10_000],
};
const inputs = ["speed", "loft", "attack", "face", "path", "side", "height"];
const labels = ["ball", "elevation", "direction", "rpm", "axis"];
const columns = [
  "seed",
  "club",
  ...inputs,
  ...labels,
  ...labels.map((k) => "control_" + k),
];

export function delivery(seed) {
  // Independent per-delivery random stream. The strike is uniform in area
  // within one of two nested face ellipses, with all quadrants represented.
  const hash = createHash("sha256")
    .update(version + "/" + seed)
    .digest();
  let i = 0;
  const draw = () => (hash.readUInt16LE(2 * i++) + 0.5) / 65536;
  const centered = () => draw() + draw() - 1;
  const driver = seed % 2 === 1;
  const club = driver ? "Driver" : "7 iron";
  const nominal = stock(club);
  const radius = Math.sqrt(draw()) * (draw() < 0.4 ? 0.6 : 1);
  const theta = draw() * 2 * Math.PI;
  const speed = nominal.speed * (0.94 + 0.3 * centered());
  const attack = nominal.attack + 7 * centered();
  const loft = Math.max(
    attack + 4,
    nominal.loft + (driver ? 8 : 11) * centered(),
  );
  const path = 11 * centered();
  const face = path + (draw() < 0.15 ? 18 * (2 * draw() - 1) : 8 * centered());
  const side = 32 * radius * Math.cos(theta);
  const height = 17 * radius * Math.sin(theta);
  return { club, speed, loft, attack, face, path, side, height };
}

const outcome = (s) => [s.speed, s.loft, s.direction, s.spin, s.axis];
export function event(seed) {
  const d = delivery(seed);
  const row = [
    seed,
    Number(d.club === "Driver"),
    ...inputs.map((key) => d[key]),
    ...outcome(freeHead(d).launch),
    ...outcome(strike(d)),
  ];
  if (!row.every(Number.isFinite))
    throw Error("Invalid outcome for seed " + seed);
  return row;
}

function writeSplit(out, name, start, count) {
  const file = name + ".csv";
  const digest = createHash("sha256");
  const fd = fs.openSync(join(out, file), "wx", 0o600);
  const grid = [
    [0, 0, 0],
    [0, 0, 0],
    [0, 0, 0],
  ];
  const write = (text) => {
    fs.writeFileSync(fd, text);
    digest.update(text);
  };
  let batch = columns.join(",") + "\n";
  try {
    for (let j = 0; j < count; j++) {
      const row = event(start + j);
      const x = row[columns.indexOf("side")],
        h = row[columns.indexOf("height")];
      grid[h < -4 ? 0 : h > 4 ? 2 : 1][x < -6 ? 0 : x > 6 ? 2 : 1]++;
      batch += row.join(",") + "\n";
      if ((j + 1) % 512 === 0 || j + 1 === count) {
        write(batch);
        batch = "";
      }
    }
  } finally {
    fs.closeSync(fd);
  }
  return { file, start, count, grid, sha256: digest.digest("hex") };
}

export function generate(out, smoke = false) {
  // Never replace an earlier training set, including one partially generated.
  fs.mkdirSync(out, { mode: 0o700 });
  const source = [
    "contact_data.js",
    "range/impact.js",
    "range/freeHead.js",
    "physics.js",
    "scale.js",
  ];
  const manifest = {
    version,
    smoke,
    runtime: process.version,
    code: Object.fromEntries(
      source.map((file) => [
        file,
        createHash("sha256")
          .update(fs.readFileSync(new URL(file, import.meta.url)))
          .digest("hex"),
      ]),
    ),
    club: { 0: "7 iron", 1: "Driver" },
    inputs,
    labels,
    candidate: "Free head v1",
    control: "Dimple range v1 (control_ prefix)",
    heads,
    contactModel,
    units: {
      speed: "mph",
      ball: "mph",
      angles: "degrees",
      strike: "mm",
      rpm: "rpm",
    },
    rows: "low < -4 mm, middle, high > 4 mm",
    columns: "heel < -6 mm, center, toe > 6 mm",
    splits: {},
  };
  for (const [name, [start, count]] of Object.entries(splits))
    manifest.splits[name] = writeSplit(out, name, start, smoke ? 8 : count);
  fs.writeFileSync(
    join(out, "manifest.json"),
    JSON.stringify(manifest, null, 2) + "\n",
    { flag: "wx", mode: 0o600 },
  );
  return manifest;
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  const { values } = parseArgs({
    options: { out: { type: "string" }, smoke: { type: "boolean" } },
  });
  if (!values.out) throw Error("Use --out NEW_DIRECTORY [--smoke]");
  console.log(
    JSON.stringify(generate(values.out, values.smoke).splits, null, 2),
  );
}
